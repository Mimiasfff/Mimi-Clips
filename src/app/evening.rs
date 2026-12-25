use super::*;
use crate::game::Calm;
use crate::keep;
use crate::mix::reel;
use crate::webcam::now as unix_now;
use serde::{Deserialize, Serialize};

const FILE: &str = "evening";
const LOOKS: Duration = Duration::from_secs(1);
const FEWEST: usize = 2;
const TOO_OLD: f64 = 3.0 * 86_400.0;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    sorted: f64,
    hidden: f64,
    reel: f64,
}

#[derive(Clone, Default)]
struct Found {
    new: Vec<PathBuf>,
    games: Vec<String>,
    ended: f64,
    moments: bool,
}

#[derive(Default)]
pub(super) struct Evening {
    kept: Kept,
    found: Option<(Instant, Found)>,
    began: Option<f64>,
    calm: Calm,
}

impl Evening {
    pub fn load() -> Evening {
        Evening { kept: keep::load(FILE), ..Default::default() }
    }

    fn is_done(&mut self, change: impl FnOnce(&mut Kept, f64)) {
        let ended = self.found.as_ref().map_or_else(unix_now, |f| f.1.ended);
        change(&mut self.kept, ended);
        keep::save(FILE, &self.kept);
        self.found = None;
    }

    pub fn reel_is_made(&mut self) {
        self.is_done(|k, ended| k.reel = ended);
    }

    pub fn sorted_until(&mut self, until: f64) {
        self.is_done(|k, _| k.sorted = k.sorted.max(until));
    }

    fn look(&self, clips: &[Clip]) -> Found {
        let films: Vec<(&Clip, (f64, f64))> = clips.iter().filter(|c| c.is_film()).filter_map(|c| Some((c, c.span()?))).collect();
        let Some((from, to)) = reel::evening(films.iter().map(|f| f.1).collect()) else { return Found::default() };
        let known = self.kept.sorted.max(self.kept.hidden);
        let mut new: Vec<&(&Clip, (f64, f64))> = films.iter().filter(|(_, s)| s.1 >= from && s.1 > known + 0.5).collect();
        new.sort_by(|a, b| a.1.1.total_cmp(&b.1.1));
        let mut games: Vec<String> = vec![];
        for (c, _) in &new {
            if !c.meta.game.is_empty() && !games.contains(&c.meta.game) {
                games.push(c.meta.game.clone());
            }
        }
        let moments = films.iter().any(|(c, s)| s.1 >= from && (!c.meta.session || !c.meta.marks.is_empty()));
        Found { new: new.iter().map(|(c, _)| c.path.clone()).collect(), games, ended: to, moments }
    }
}

pub(super) fn from(games: &[String]) -> String {
    match games {
        [] => String::new(),
        [a] => format!(" from {a}"),
        [a, b] => format!(" from {a} and {b}"),
        [a, rest @ ..] => format!(" from {a} and {} other games", rest.len()),
    }
}

fn says(n: usize, games: &[String]) -> String {
    format!("{n} new clip{}{}", if n == 1 { "" } else { "s" }, from(games))
}

impl App {
    fn tonight(&mut self) -> &Found {
        if self.evening.found.as_ref().is_none_or(|f| f.0.elapsed() > LOOKS) {
            let found = self.evening.look(&self.lib.clips);
            self.evening.found = Some((Instant::now(), found));
        }
        &self.evening.found.as_ref().unwrap().1
    }

    pub(super) fn poll_evening(&mut self) {
        if self.view != View::Sorting {
            self.finish_sorting();
        }
        let playing = self.in_game();
        self.evening.calm.look(self.evening.began.is_some(), playing);
        if playing {
            if self.evening.began.is_none() {
                self.evening.began = Some(unix_now());
                self.sorting.iter_mut().for_each(sorting::Sorting::hush);
            }
        } else if self.evening.calm.lasts()
            && let Some(began) = self.evening.began.take()
        {
            self.game_is_over(began);
        } else if self.evening.began.is_some() {
            self.ctx.request_repaint_after(Duration::from_secs(5));
        }
    }

    fn game_is_over(&mut self, began: f64) {
        self.evening.found = None;
        let n = self.lib.clips.iter().filter(|c| c.is_film() && c.span().is_some_and(|s| s.1 >= began)).count();
        let after = &self.cfg.after;
        if n == 0 || self.window_focused {
            return;
        }
        if after.sort {
            self.sort_new_clips();
            let _ = self.cmd_tx.send(HotCmd::Show(None));
        } else if after.offer && after.tell && n >= FEWEST {
            let body = "Open MimiClip to sort them or to make a highlight reel.";
            self.announce(&format!("{n} new clips"), body, false);
        }
    }

    pub(super) fn sort_new_clips(&mut self) {
        let new = self.tonight().new.clone();
        self.sort_clips(new, true);
    }

    pub(super) fn can_reel(&mut self) -> bool {
        let done = self.evening.kept.reel + 0.5;
        let there = self.cfg.mix.montages && self.cfg.mix.highlights;
        let found = self.tonight();
        there && found.moments && found.ended > done
    }

    pub(super) fn evening_card(&mut self, ui: &mut egui::Ui) {
        settings::card(ui, "After playing", |ui| {
            let a = &mut self.cfg.after;
            theme::switch(ui, &mut a.offer, "Show my new clips on top of the Clips page");
            settings::hint(
                ui,
                "From there you can sort them quickly or make a highlight reel. Sorting shows one clip after the other, and one key each keeps it, makes it a favourite, trashes it or posts it.",
            );
            settings::when(ui, a.offer && !a.sort, |ui| {
                theme::switch(ui, &mut a.tell, "Tell me when I close a game and there are new clips");
            });
            theme::switch(ui, &mut a.sort, "Open quick sort by itself when I close a game");
            settings::more(ui, "Quick sort", |ui| {
                theme::switch(ui, &mut a.plays, "Play every clip by itself");
                theme::switch(ui, &mut a.moment, "Start shortly before the moment");
                settings::note(ui, "8 seconds before the first marker, or 20 seconds before the end if a clip has none.");
            });
        });
    }

    pub(super) fn evening_banner(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.cfg.after.offer || self.view != View::Library || self.in_game() {
            return false;
        }
        let Found { new, games, ended, .. } = self.tonight().clone();
        if new.len() < FEWEST || unix_now() - ended > TOO_OLD {
            return false;
        }
        let reels = self.can_reel();
        let (mut hide, mut reel, mut sort) = (false, false, false);
        theme::banner(ui, &says(new.len(), &games), |ui| {
            hide = theme::ghost_button(ui, "Not now").on_hover_text("Comes back when you've made new clips").clicked();
            let tip = "Puts the best moments into one video. You can change everything about it.";
            reel = reels && theme::main_button(ui, "Highlight reel", PINK()).on_hover_text(tip).clicked();
            let tip = "Go through them one by one: keep, favourite, trash or post";
            sort = theme::ghost_button(ui, "Sort them").on_hover_text(tip).clicked();
        });
        if hide {
            self.evening.is_done(|k, ended| k.hidden = ended);
        } else if reel {
            self.open_reel();
        } else if sort {
            self.sort_new_clips();
        }
        true
    }
}
