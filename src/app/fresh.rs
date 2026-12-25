use super::find::{self, Entry};
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

const SINCE_0_2_1: &[&str] = &[
    "A year ago today",
    "After playing",
    "All angles in one video",
    "Ask for their angle",
    "Build a theme",
    "Captions",
    "Clip by voice",
    "Clips from my matches",
    "Highlight reels",
    "Likes, comments and tags",
    "Loud moments",
    "Make old clips smaller",
    "Montages",
    "Posting clips",
    "Recovery codes",
    "Seasons",
    "Send feedback",
    "Show likes and comments",
    "Streamer mode",
    "Switch accounts",
    #[cfg(windows)]
    "Things on screen",
    "Two-step sign-in",
    "Wait with posts until my game is closed",
    "Watch links",
];
const NOT_THERE: f64 = 4.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    known: BTreeSet<String>,
    shown: BTreeSet<String>,
}

#[derive(Default)]
struct Lamps {
    lit: Vec<&'static Entry>,
    drawn: Vec<&'static str>,
    touched: Vec<&'static str>,
    blinks: bool,
}

type Shared = Arc<Mutex<Lamps>>;

pub(super) struct Fresh {
    file: PathBuf,
    kept: Kept,
    waiting: Vec<&'static Entry>,
    lamps: Shared,
    page: Option<(SettingsPage, f64, f64)>,
    pub listed: bool,
}

fn slot() -> egui::Id {
    egui::Id::unique("new-settings")
}

impl Fresh {
    pub fn load(first_start: bool) -> Fresh {
        Self::at(config::data_dir().join("known-settings.json"), first_start)
    }

    fn at(file: PathBuf, first_start: bool) -> Fresh {
        let read = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Kept>(&b).ok());
        let missing = read.is_none();
        let kept = read.unwrap_or_else(|| {
            let known = find::ENTRIES.iter().filter(|e| first_start || !SINCE_0_2_1.contains(&e.name));
            Kept { known: known.map(|e| e.name.into()).collect(), shown: BTreeSet::new() }
        });
        let waiting = find::ENTRIES.iter().filter(|e| !kept.known.contains(e.name)).collect();
        let fresh = Fresh { file, kept, waiting, lamps: Arc::default(), page: None, listed: false };
        if missing {
            fresh.save();
        }
        fresh
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_vec(&self.kept) {
            let _ = crate::keep::put(&self.file, &text);
        }
    }

    pub fn all(&self) -> &[&'static Entry] {
        &self.waiting
    }

    pub fn is_on(&self, page: SettingsPage) -> bool {
        self.waiting.iter().any(|e| e.page == page)
    }

    pub fn calls(&self) -> bool {
        self.waiting.iter().any(|e| !self.kept.shown.contains(e.name))
    }

    fn know(&mut self, names: &[&'static str]) {
        if names.is_empty() {
            return;
        }
        self.kept.known.extend(names.iter().map(|n| n.to_string()));
        self.waiting.retain(|e| !names.contains(&e.name));
        self.listed &= !self.waiting.is_empty();
        self.save();
    }

    pub fn know_all(&mut self) {
        let names: Vec<_> = self.waiting.iter().map(|e| e.name).collect();
        self.know(&names);
    }

    pub fn begin(&mut self, ctx: &egui::Context, page: SettingsPage, on: bool, blinks: bool) {
        if self.calls() {
            self.kept.shown = self.waiting.iter().map(|e| e.name.into()).collect();
            self.save();
        }
        let lit = self.waiting.iter().copied().filter(|e| on && e.page == page).collect();
        *self.lamps.hold() = Lamps { lit, blinks, ..Default::default() };
        ctx.data_mut(|d| d.insert_temp(slot(), self.lamps.clone()));
    }

    pub fn end(&mut self, ctx: &egui::Context, page: SettingsPage) {
        let Lamps { lit, drawn, mut touched, .. } = std::mem::take(&mut *self.lamps.hold());
        let now = ctx.input(|i| i.time);
        let since = self.page.filter(|(p, _, last)| *p == page && now - last < 1.0).map_or(now, |(_, since, _)| since);
        self.page = Some((page, since, now));
        if now - since > NOT_THERE && page != SettingsPage::Themes {
            touched.extend(lit.iter().filter(|e| e.page == page && !drawn.contains(&e.name)).map(|e| e.name));
        }
        self.know(&touched);
    }
}

fn show(ui: &egui::Ui, lamps: &mut Lamps, names: &[&'static str], at: Pos2, whole: Rect) {
    let Some(first) = names.first() else { return };
    lamps.drawn.extend(names);
    theme::light(ui, at, lamps.blinks);
    let light = ui.interact(Rect::from_center_size(at, Vec2::splat(16.0)), ui.scope_id().with(("new", first)), Sense::hover());
    theme::named(&light, &format!("New: {first}"));
    light.on_hover_text("New since your last update");
    if ui.input(|i| i.pointer.primary_pressed()) && ui.rect_contains_pointer(whole) {
        lamps.touched.extend(names);
    }
}

fn with_lamps(ui: &egui::Ui, then: impl FnOnce(&mut Lamps)) {
    if let Some(lamps) = ui.data(|d| d.get_temp::<Shared>(slot())) {
        then(&mut lamps.hold());
    }
}

pub(super) fn card(ui: &egui::Ui, title: &str, head: Rect, whole: Rect) {
    with_lamps(ui, |lamps| {
        let names: Vec<_> = lamps.lit.iter().filter(|e| e.card == title && !lamps.drawn.contains(&e.name)).map(|e| e.name).collect();
        show(ui, lamps, &names, head.right_center() + Vec2::new(12.0, 0.0), whole);
    });
}

pub(super) fn spot<R>(ui: &mut egui::Ui, name: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    spots(ui, &[name], body)
}

pub(super) fn spots<R>(ui: &mut egui::Ui, those: &[&str], body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let r = ui.scope(body);
    let rect = r.response.rect;
    with_lamps(ui, |lamps| {
        let names: Vec<_> = lamps.lit.iter().filter(|e| those.contains(&e.name)).map(|e| e.name).collect();
        let down = if rect.height() < 40.0 { rect.height() / 2.0 } else { 11.0 };
        show(ui, lamps, &names, Pos2::new(rect.left() - 9.0, rect.top() + down), rect);
    });
    r.inner
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(f: &Fresh) -> Vec<&'static str> {
        f.waiting.iter().map(|e| e.name).collect()
    }

    #[test]
    fn only_what_an_update_brought_is_new() {
        let dir = std::env::temp_dir().join(format!("mimiclip-new-settings-{}", std::process::id()));
        let file = |name: &str| dir.join(name).join("known-settings.json");
        assert!(SINCE_0_2_1.iter().all(|n| find::ENTRIES.iter().any(|e| e.name == *n)));
        let unique: BTreeSet<&str> = find::ENTRIES.iter().map(|e| e.name).collect();
        assert_eq!(unique.len(), find::ENTRIES.len(), "settings are told apart by their names");

        let newcomer = Fresh::at(file("a"), true);
        assert!(newcomer.waiting.is_empty() && !newcomer.calls(), "everything is new to them anyway");
        assert!(Fresh::at(file("a"), false).waiting.is_empty(), "and it stays that way");

        let mut from_before = Fresh::at(file("b"), false);
        assert_eq!(names(&from_before).len(), SINCE_0_2_1.len());
        assert!(from_before.calls() && from_before.is_on(SettingsPage::Export) && !from_before.is_on(SettingsPage::Audio));
        from_before.know(&["Captions", "Montages"]);
        assert!(from_before.is_on(SettingsPage::Export), "one of them hasn't been used yet");
        from_before.know(&["All angles in one video", "Highlight reels"]);
        assert!(!from_before.is_on(SettingsPage::Export));
        let again = Fresh::at(file("b"), false);
        assert_eq!(names(&again), names(&from_before), "it's remembered");

        let mut known = again.kept;
        known.shown = known.known.clone();
        known.known.remove("Frame rate");
        known.known.extend(names(&from_before).iter().map(|n| n.to_string()));
        std::fs::write(file("b"), serde_json::to_vec(&known).unwrap()).unwrap();
        let mut updated = Fresh::at(file("b"), false);
        assert_eq!(names(&updated), ["Frame rate"], "the next update brought one more");
        assert!(!updated.calls(), "Settings was opened since");
        updated.kept.shown.clear();
        assert!(updated.calls());
        updated.know_all();
        assert!(updated.waiting.is_empty() && Fresh::at(file("b"), false).waiting.is_empty());
        std::fs::write(file("b"), "not json").unwrap();
        assert_eq!(names(&Fresh::at(file("b"), false)).len(), SINCE_0_2_1.len(), "a broken file starts over");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
