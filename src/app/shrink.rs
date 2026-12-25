use super::community::some;
use super::settings::{card, hint, note, when};
use super::*;
use crate::config::ShrinkSettings;
use crate::export;
use crate::library::tidy::{self, Limits};
use crate::shrink::{Goal, Order};
use std::time::SystemTime;

const LOOK_EVERY: Duration = Duration::from_secs(3);
const LET_IT_SETTLE: Duration = Duration::from_secs(120);
const REST: Duration = Duration::from_secs(300);
const SPARE_ROOM: u64 = 1_000_000_000;
const TRIES: u8 = 3;

struct Running {
    clip: PathBuf,
    title: String,
    was: u64,
    mbps: u32,
    stopped: bool,
    job: export::Job,
}

#[derive(Default)]
struct Round {
    made: usize,
    saved: u64,
    failed: usize,
    trouble: String,
}

#[derive(Default)]
pub(super) struct Shrinker {
    running: Option<Running>,
    round: Round,
    left: usize,
    tries: HashMap<PathBuf, (u8, Instant)>,
    settings: Option<(ShrinkSettings, Instant)>,
    looked: Option<Instant>,
    now: bool,
    paused: bool,
    no_room: bool,
}

impl Shrinker {
    pub fn is_waiting(&self) -> bool {
        self.left > 0 && !self.paused
    }

    fn gave_up(&self, clip: &Path) -> bool {
        self.tries.get(clip).is_some_and(|(n, _)| *n >= TRIES)
    }

    fn rests(&self, clip: &Path) -> bool {
        self.tries.get(clip).is_some_and(|(_, last)| last.elapsed() < REST)
    }

    fn has_settled(&self) -> bool {
        self.settings.as_ref().is_some_and(|(_, since)| since.elapsed() >= LET_IT_SETTLE)
    }

    fn stop(&mut self) {
        if let Some(run) = &mut self.running {
            run.stopped = true;
            run.job.cancel();
        }
    }

    fn is_done(&self) -> bool {
        self.running.as_ref().is_none_or(|r| r.job.status.hold().done.is_some())
    }

    #[cfg(all(test, windows))]
    pub fn shown(&self) -> Option<&Path> {
        self.running.as_ref().map(|r| r.clip.as_path())
    }

    fn at(&self) -> Option<(usize, usize, f32)> {
        let progress = self.running.as_ref()?.job.progress();
        let before = self.round.made + self.round.failed;
        Some((before + 1, before + self.left.max(1), progress))
    }
}

impl App {
    fn cleanup_limits(&self) -> Option<Limits> {
        let c = &self.cfg;
        c.cleanup_enabled.then(|| Limits {
            bytes: (f64::from(c.cleanup_max_gb.max(0.0)) * 1e9) as u64,
            age: tidy::days(c.cleanup_max_days),
            keep_imported: c.import.keep_from_cleanup,
            keep_sessions: !c.cleanup_sessions,
        })
    }

    fn shrink_limits(&self) -> Limits {
        let s = &self.cfg.shrink;
        Limits { bytes: 0, age: tidy::days(s.days), keep_imported: self.cfg.import.keep_from_cleanup, keep_sessions: !s.sessions }
    }

    fn smaller(&self, clip: &Clip) -> Option<Goal> {
        let known = self.enc_rx.is_none().then_some(self.encoders.as_slice());
        crate::shrink::goal(clip, self.cfg.shrink.mbps, known).filter(|_| !self.shrink.gave_up(&clip.path))
    }

    pub(super) fn cleanup_list(&self) -> Vec<PathBuf> {
        let Some(limits) = self.cleanup_limits() else { return vec![] };
        let shrinks = self.cfg.shrink.enabled.then(|| self.shrink_limits());
        let soon = |c: &Clip| {
            let smaller = shrinks.filter(|l| !l.spares(c)).and_then(|_| self.smaller(c));
            smaller.map_or(c.size, |goal| goal.bytes)
        };
        let mut list = tidy::to_remove(&self.lib.clips, &limits, soon, SystemTime::now());
        list.retain(|p| !self.waits_to_be_posted(p) && !self.posts.waits(p));
        list
    }

    fn to_shrink(&self) -> Vec<(&Clip, u64)> {
        let small = |c: &Clip| self.smaller(c).map(|goal| goal.bytes);
        tidy::to_shrink(&self.lib.clips, &self.shrink_limits(), self.cleanup_limits().as_ref(), small, SystemTime::now())
    }

    fn is_used(&self, clip: &Path) -> bool {
        self.editor.as_ref().is_some_and(|e| e.clip.path == clip)
            || self.mix.uses(clip)
            || self.is_in_a_post(clip)
            || self.waits_to_be_posted(clip)
            || self.posts.waits(clip)
    }

    fn is_making(&self) -> bool {
        !self.copies.is_empty()
            || self.batch.is_busy()
            || self.community.is_posting()
            || self.posts.is_busy()
            || self.editor.as_ref().is_some_and(Editor::is_exporting)
    }

    pub(super) fn poll_shrink(&mut self) {
        if self.shrink.is_done() {
            self.shrink_ended();
        }
        let busy = self.in_game() || self.in_session();
        if let Some(run) = &self.shrink.running {
            if !run.stopped && (busy || self.shrink.paused || !self.cfg.shrink.enabled || self.is_used(&run.clip)) {
                self.shrink.stop();
            }
            return;
        }
        if self.shrink.looked.is_some_and(|t| t.elapsed() < LOOK_EVERY) {
            return;
        }
        self.shrink.looked = Some(Instant::now());
        if self.shrink.settings.as_ref().is_none_or(|(was, _)| *was != self.cfg.shrink) {
            self.shrink.settings = Some((self.cfg.shrink.clone(), Instant::now()));
        }
        if !self.cfg.shrink.enabled {
            self.shrink = Shrinker { tries: std::mem::take(&mut self.shrink.tries), ..Default::default() };
            return;
        }
        let list = self.to_shrink();
        let left = list.len();
        let next = list.into_iter().map(|(c, _)| c).find(|c| !self.is_used(&c.path) && !self.shrink.rests(&c.path)).cloned();
        self.shrink.left = left;
        let Some(clip) = next else { return self.shrink_round_over() };
        let looking = self.view == View::Settings && self.settings_page == SettingsPage::Storage;
        let asked = self.shrink.now || (self.calm.lasts() && self.shrink.has_settled() && !looking);
        if asked && !busy && !self.shrink.paused && self.enc_rx.is_none() && !self.is_making() {
            self.start_shrinking(&clip);
        }
    }

    fn start_shrinking(&mut self, clip: &Clip) {
        let Some(goal) = self.smaller(clip) else { return };
        self.refresh_disk(false);
        self.shrink.no_room = self.health.disk.is_some_and(|(free, _)| free < goal.bytes + SPARE_ROOM);
        if self.shrink.no_room {
            return;
        }
        let Some(order) = Order::new(clip, goal, &self.encoders, &self.cfg.export_encoder) else { return };
        self.shrink.running = Some(Running {
            clip: clip.path.clone(),
            title: clip.title(),
            was: clip.size,
            mbps: self.cfg.shrink.mbps,
            stopped: false,
            job: crate::shrink::start(order, self.ctx.clone()),
        });
    }

    fn shrink_ended(&mut self) {
        let Some(run) = self.shrink.running.take() else { return };
        let Some(result) = run.job.status.hold().done.take() else { return };
        self.shrink.looked = None;
        match result {
            Ok((path, bytes)) => {
                self.lib.update_meta(&path, |m| m.shrunk = Some(run.mbps));
                if bytes < run.was {
                    self.shrink.round.made += 1;
                    self.shrink.round.saved += run.was - bytes;
                    self.lib.show_file(&path);
                    self.lib.look_again();
                }
            }
            Err(_) if run.stopped => {}
            Err(e) => {
                let before = self.shrink.tries.get(&run.clip).map_or(0, |(n, _)| *n);
                self.shrink.tries.insert(run.clip, (before + 1, Instant::now()));
                self.shrink.round.failed += 1;
                self.shrink.round.trouble = e;
            }
        }
    }

    fn shrink_round_over(&mut self) {
        self.shrink.now = false;
        let Round { made, saved, failed, trouble } = std::mem::take(&mut self.shrink.round);
        if made > 0 {
            let (what, saved) = (some(made, "old clip", "old clips"), human_size(saved));
            self.toast(format!("Made {what} smaller and saved {saved}. The originals are in your trash."), GREEN());
        }
        if failed > 0 {
            self.toast(format!("Couldn't make {} smaller. {trouble}", some(failed, "old clip", "old clips")), PINK());
        }
    }

    pub(super) fn finish_shrinking(&mut self) {
        self.shrink.stop();
        let since = Instant::now();
        while !self.shrink.is_done() && since.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        if self.shrink.is_done() {
            self.shrink_ended();
        }
    }

    pub(super) fn shrink_pill(&self) -> Option<String> {
        let (now, all, progress) = self.shrink.at()?;
        Some(format!("Making old clips smaller · {now} of {all} · {:.0} %", progress * 100.0))
    }

    pub(super) fn shrink_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Make old clips smaller", |ui| {
            let s = &mut self.cfg.shrink;
            fresh::spot(ui, "Make old clips smaller", |ui| theme::switch(ui, &mut s.enabled, "Make old clips smaller automatically"));
            when(ui, s.enabled, |ui| {
                theme::rows(ui, "shrink", |ui| {
                    ui.label("Clips older than");
                    let days = egui::DragValue::new(&mut s.days).range(1..=3650).speed(1.0);
                    ui.add(days.custom_formatter(|v, _| if v <= 1.0 { "1 day".into() } else { format!("{v:.0} days") }));
                    ui.end_row();
                    ui.label("They become");
                    ui.horizontal(|ui| {
                        for (mbps, label) in [(8, "Smaller"), (5, "Smallest")] {
                            if theme::choice(ui, label, s.mbps == mbps).clicked() {
                                s.mbps = mbps;
                            }
                        }
                    });
                    ui.end_row();
                });
                note(
                    ui,
                    if s.mbps <= 5 {
                        "About 0.6 MB for each second, and 1080p clips become 720p."
                    } else {
                        "About 1 MB for each second. They look almost the same, and 1440p clips become 1080p."
                    },
                );
                theme::switch(ui, &mut s.sessions, "Make full session recordings smaller too");
            });
            note(ui, "The originals go to your desktop's trash, so you get the space back once you empty it.");
            hint(
                ui,
                "Works in the background while no game is open. Titles, dates, markers and all sound tracks stay. Favourites (★), exports and screenshots are left alone.",
            );
            ui.add_space(4.0);
            self.shrink_state(ui);
        });
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_shrink(&mut self, ctx: &egui::Context, how: &str) {
        self.cfg.shrink.enabled = how != "off";
        self.shrink.now = how == "run";
        self.open_setting(ctx, SettingsPage::Storage, "Make old clips smaller");
    }

    fn shrink_state(&mut self, ui: &mut egui::Ui) {
        if let (Some((now, all, progress)), Some(run)) = (self.shrink.at(), &self.shrink.running) {
            let text = format!("{now} of {all} · {}", run.title);
            crate::editor::progress_bar(ui, progress);
            ui.horizontal(|ui| {
                self.shrink.paused |= theme::ghost_button(ui, "Stop").clicked();
                ui.add(egui::Label::new(RichText::new(text).color(DIM())).truncate());
            });
            return;
        }
        let (n, saves) = self.to_shrink().iter().fold((0, 0), |(n, saves), (c, small)| (n + 1, saves + c.size - small));
        if n == 0 {
            ui.label(RichText::new("Nothing to make smaller right now.").color(DIM()));
            return;
        }
        let (clips, saves) = (some(n, "clip", "clips"), human_size(saves));
        if !self.cfg.shrink.enabled {
            ui.label(RichText::new(format!("This would make {clips} smaller and save about {saves}.")).color(PINK()));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{clips} to go, that saves about {saves}.")).color(PINK()));
            if self.shrink.now && !self.shrink.paused {
                return;
            }
            let text = if self.shrink.paused { "Carry on" } else { "Start now" };
            if theme::ghost_button_if(ui, !self.in_game(), text).on_disabled_hover_text("Close your game first").clicked() {
                self.shrink.now = true;
                self.shrink.paused = false;
                self.shrink.looked = None;
            }
        });
        let why = match () {
            () if self.shrink.no_room => "There isn't enough free space on this drive for the smaller copies. Empty your trash first.",
            () if self.shrink.paused => "Stopped. It carries on the next time MimiClip starts, or when you say so.",
            () if self.in_game() => "It waits until your game is closed.",
            () if self.in_session() => "It waits until the full session recording is over.",
            () if self.shrink.now => "Starting…",
            () => "It starts by itself a few minutes after you leave this page.",
        };
        note(ui, why);
    }
}
