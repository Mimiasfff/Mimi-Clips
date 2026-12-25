use super::moments::Rank;
use super::settings::{card, hint};
use super::*;
use crate::config::{Act, Loudness, TrackKind};
use crate::loud::{Ears, Meter};
use std::sync::Arc;

const TITLE: &str = "Loud moment";
const QUIETEST: f32 = -72.0;
const BAR: Vec2 = Vec2::new(260.0, 8.0);

pub(super) struct LoudState {
    ears: Arc<Ears>,
    last: Option<Instant>,
    #[cfg(unix)]
    open: Vec<(TrackKind, String, Option<crate::loud::Listener>)>,
}

impl LoudState {
    pub(super) fn new(ears: Arc<Ears>) -> LoudState {
        LoudState {
            ears,
            last: None,
            #[cfg(unix)]
            open: vec![],
        }
    }
}

pub(super) fn bar(ui: &mut egui::Ui, now: f32, line: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(BAR.x.min(ui.available_width()), BAR.y + 6.0), Sense::hover());
    let bar = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), BAR.y));
    let at = |part: f32| bar.left() + bar.width() * part.clamp(0.0, 1.0);
    let p = ui.painter();
    p.rect_filled(bar, corner(4), BG3());
    let filled = Rect::from_min_max(bar.min, Pos2::new(at(now), bar.bottom()));
    p.rect_filled(filled, corner(4), if line.is_some_and(|line| now >= line) { PINK() } else { BLUE() });
    if let Some(line) = line {
        p.vline(at(line), rect.y_range(), Stroke::new(2.0, WHITE()));
    }
}

fn meter(ui: &mut egui::Ui, m: Option<Meter>) {
    let part = |db: f32| (db - QUIETEST) / -QUIETEST;
    bar(ui, m.map_or(0.0, |m| part(m.now)), m.and_then(|m| m.line).map(part));
}

impl App {
    #[cfg(unix)]
    fn open_ears(&mut self, loud: bool, words: bool) {
        let how = &self.cfg.moments.loud;
        let hears = |kind: TrackKind| (loud && how.listens_to(kind)) || (words && kind == TrackKind::Mic);
        let tracks = self.cfg.audio_tracks.iter().filter(|t| t.enabled && hears(t.kind));
        let wanted: Vec<(TrackKind, String)> = tracks.filter_map(|t| Some((t.kind, crate::recorder::pulse_source(t)?))).collect();
        let open = &mut self.loud.open;
        open.retain(|(kind, source, _)| wanted.iter().any(|(k, s)| k == kind && s == source));
        for (kind, source) in wanted {
            if !open.iter().any(|(k, ..)| *k == kind) {
                let listener = crate::loud::Listener::start(kind, &source, self.loud.ears.clone());
                if listener.is_err() {
                    log::warn("Moments", "Listening for loud voices couldn't start");
                }
                open.push((kind, source, listener.ok()));
            }
        }
    }

    pub(super) fn poll_ears(&mut self) {
        let (s, runs) = (&self.cfg.moments, self.rec.is_running());
        let loud = runs && s.enabled && s.loud.on;
        let words = runs && self.cfg.words.on && self.words.wants_sound();
        self.loud.ears.set(&s.loud, loud);
        self.loud.ears.words.set(words, self.cfg.words.sure);
        #[cfg(unix)]
        self.open_ears(loud, words);
        if let Some(at) = self.loud.ears.heard()
            && loud
        {
            self.loud_moment(at);
        }
        self.poll_words();
    }

    fn loud_moment(&mut self, at: Instant) {
        let how = &self.cfg.moments.loud;
        if how.act == Act::Off || (how.in_games && !self.in_game()) {
            return;
        }
        let clips = how.act == Act::Clip;
        let gap = Duration::from_secs(u64::from(how.gap));
        let new = self.loud.last.is_none_or(|t| at.saturating_duration_since(t) >= gap);
        let goes_on = clips && self.moments.is_waiting();
        if !new && !goes_on {
            return;
        }
        self.loud.last = Some(at);
        if new {
            log::info("Moments", if clips { "A loud moment to clip" } else { "A loud moment to mark" });
            self.add_mark(at);
        }
        if clips {
            self.moments.wait_for(at, Rank::Loud, TITLE);
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_loud(&mut self, ctx: &egui::Context, talks: bool) {
        self.cfg.moments.enabled = true;
        self.cfg.moments.loud.on = true;
        self.rec.pretend(true);
        self.loud.ears.set(&self.cfg.moments.loud, true);
        for (kind, secs, db) in [(TrackKind::Mic, 12.0, -30.0), (TrackKind::Mic, 0.3, -14.0), (TrackKind::Chat, 7.0, -34.0)] {
            self.loud.ears.listen(&crate::loud::made_up_voice(if talks { secs } else { 1.0 }, db), &[kind]);
        }
        self.open_setting(ctx, SettingsPage::Moments, "Loud moments");
    }

    pub(super) fn loud_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Loud moments", |ui| {
            theme::switch(ui, &mut self.cfg.moments.loud.on, "Notice when someone shouts or laughs out loud");
            hint(
                ui,
                "Works in every game. MimiClip compares how loud voices are with how loud they normally are. It only measures this on your computer, and what it hears isn't kept or sent anywhere.",
            );
            if self.cfg.moments.loud.on {
                self.loud_options(ui);
            }
        });
    }

    fn loud_options(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        let how = &mut self.cfg.moments.loud;
        theme::rows(ui, "loud-options", |ui| {
            ui.label("When it gets loud");
            ui.horizontal(|ui| {
                for a in [Act::Mark, Act::Clip] {
                    ui.selectable_value(&mut how.act, a, a.label());
                }
            });
            ui.end_row();
            ui.label("What counts as loud");
            ui.horizontal(|ui| {
                for l in Loudness::ALL {
                    ui.selectable_value(&mut how.from, l, l.label());
                }
            });
            ui.end_row();
            ui.label("Rest after one");
            ui.add(egui::Slider::new(&mut how.gap, 10..=600).suffix(" s"));
            ui.end_row();
        });
        ui.add_space(4.0);
        self.voice(ui, TrackKind::Mic);
        self.voice(ui, TrackKind::Chat);
        theme::switch(ui, &mut self.cfg.moments.loud.in_games, "Only while a game is open");
        hint(ui, "If you play on speakers, your microphone hears the game too. Switch your microphone off here, or pick “Only screaming”.");
    }

    fn voice(&mut self, ui: &mut egui::Ui, kind: TrackKind) {
        let how = &mut self.cfg.moments.loud;
        let (on, name) = if kind == TrackKind::Mic { (&mut how.mic, "My microphone") } else { (&mut how.chat, "Friends in voice chat") };
        theme::switch(ui, on, name);
        if !*on || self.cannot_hear(ui, kind) || !self.rec.is_running() {
            return;
        }
        let m = self.loud.ears.meter(kind);
        meter(ui, m);
        hint(
            ui,
            match m.and_then(|m| m.line) {
                Some(_) => "Past the white line counts as loud. The line moves with how loud people normally talk.",
                None => "Getting to know how loud people normally talk. This takes a few seconds of talking.",
            },
        );
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }

    pub(super) fn cannot_hear(&mut self, ui: &mut egui::Ui, kind: TrackKind) -> bool {
        let track = self.cfg.audio_tracks.iter().find(|t| t.kind == kind && t.enabled);
        let missing = match track {
            None => Some(format!("{} isn't recorded, so MimiClip can't hear it. Turn it on in Settings › Audio.", kind.label())),
            #[cfg(unix)]
            Some(t) if crate::recorder::pulse_source(t).is_none() => {
                Some("On Linux this only works when the Chat track records a device. Pick one in Settings › Audio.".into())
            }
            Some(_) => None,
        };
        let Some(why) = missing else { return false };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(why).color(PINK()));
            if theme::mini_button(ui, "Open Audio").clicked() {
                let ctx = ui.ctx().clone();
                self.open_setting(&ctx, SettingsPage::Audio, "Audio channels");
            }
        });
        true
    }
}
