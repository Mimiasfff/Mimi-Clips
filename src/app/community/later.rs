use super::along::Along;
use super::share::{Goes, Parcel, Words};
use super::*;
use crate::export::Edit;
use crate::keep;
use serde::{Deserialize, Serialize};

const FILE: &str = "waiting-posts";
const AGAIN: Duration = Duration::from_secs(180);
const SHOWN: usize = 3;

#[derive(Clone, Copy, Default, PartialEq)]
enum Now {
    #[default]
    Waits,
    Goes,
    Rests(Instant),
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Held {
    id: u64,
    server: String,
    name: String,
    file: PathBuf,
    is_shot: bool,
    edit: Option<Edit>,
    words: Words,
    #[serde(default)]
    trouble: String,
    #[serde(skip)]
    now: Now,
}

impl Held {
    fn may_go(&self, game_is_over: bool) -> bool {
        let rested = match self.now {
            Now::Waits => true,
            Now::Goes => false,
            Now::Rests(since) => since.elapsed() >= AGAIN,
        };
        rested && game_is_over && self.trouble.is_empty()
    }

    fn says(&self, game: Option<&str>) -> String {
        let why = match (&self.trouble, self.now, game) {
            (t, ..) if !t.is_empty() => t.clone(),
            (_, Now::Rests(_), _) => "It couldn't go up yet. It tries again by itself.".into(),
            (.., Some(g)) => format!("Goes up once {g} is closed"),
            _ => "Goes up in a moment".into(),
        };
        format!("{} · {why}", self.words.title)
    }
}

pub(super) fn load() -> Vec<Held> {
    keep::load(FILE)
}

impl App {
    fn keep_held(&self) {
        let held = &self.community.parcels.held;
        if held.is_empty() { keep::forget(FILE) } else { keep::save(FILE, held) }
    }

    fn held_here(&self) -> Vec<&Held> {
        let Some(a) = self.account() else { return vec![] };
        self.community.parcels.held.iter().filter(|h| a.is(&h.server, &h.name)).collect()
    }

    fn held(&mut self, id: u64) -> Option<&mut Held> {
        self.community.parcels.held.iter_mut().find(|h| h.id == id)
    }

    pub(in crate::app) fn has_held_posts(&self) -> bool {
        self.held_here().iter().any(|h| h.trouble.is_empty())
    }

    pub(in crate::app) fn waits_to_be_posted(&self, file: &Path) -> bool {
        self.community.parcels.held.iter().any(|h| h.file == file)
    }

    pub(in crate::app) fn forget_held_posts(&mut self, server: &str, name: &str) {
        self.community.parcels.held.retain(|h| h.server != server || h.name != name);
        self.keep_held();
    }

    pub(super) fn hold(&mut self, file: PathBuf, is_shot: bool, edit: Option<Edit>, words: Words) {
        let Some((server, name)) = self.account().map(|a| (a.server.clone(), a.name.clone())) else { return };
        let held = &mut self.community.parcels.held;
        let id = held.iter().map(|h| h.id).max().unwrap_or(0) + 1;
        held.push(Held { id, server, name, file, is_shot, edit, words, trouble: String::new(), now: Now::Waits });
        self.keep_held();
    }

    pub(super) fn poll_held(&mut self) {
        let stopped = self.accounts.me.as_ref().is_some_and(|m| m.on_hold().is_some());
        if stopped || self.client().is_none() {
            return;
        }
        let over = self.calm.lasts();
        let ready: Vec<u64> = self.held_here().iter().filter(|h| h.may_go(over)).map(|h| h.id).collect();
        for id in ready {
            self.send_held(id);
        }
    }

    fn send_held(&mut self, id: u64) {
        let Some(h) = self.held(id) else { return };
        h.now = Now::Goes;
        h.trouble.clear();
        let (along, edit) = (Along::plain(h.file.clone(), h.is_shot), h.edit.clone());
        let goes = Goes::Post(Box::new(h.words.clone()));
        self.community.parcels.queue.push_back(Parcel { along, edit, goes, since: Instant::now(), held: Some(id) });
        self.keep_held();
    }

    fn let_go(&mut self, id: u64) -> Option<Held> {
        let held = &mut self.community.parcels.held;
        let at = held.iter().position(|h| h.id == id)?;
        let gone = held.remove(at);
        self.keep_held();
        Some(gone)
    }

    pub(super) fn held_is_up(&mut self, id: Option<u64>, title: &str) {
        id.and_then(|id| self.let_go(id));
        self.toast(format!("Posted: {title}"), GREEN());
        if !self.window_focused {
            self.announce("Posted to Community", &plain(title), false);
        }
    }

    pub(super) fn held_waits(&mut self, id: Option<u64>) {
        if let Some(h) = id.and_then(|id| self.held(id)) {
            h.now = Now::Rests(Instant::now());
        }
    }

    pub(super) fn held_failed(&mut self, id: u64, why: &str) {
        let Some(h) = self.held(id) else { return };
        (h.now, h.trouble) = (Now::Waits, why.into());
        let title = h.words.title.clone();
        self.keep_held();
        if !self.window_focused {
            self.announce("A post couldn't go up", &plain(&format!("{title}: {why}")), false);
        }
    }

    pub(super) fn held_rows(&mut self, ui: &mut egui::Ui) {
        let game = self.games.game_now();
        let rows: Vec<(u64, String, bool)> =
            self.held_here().iter().filter(|h| h.now != Now::Goes).map(|h| (h.id, h.says(game.as_deref()), h.trouble.is_empty())).collect();
        let (mut go, mut back) = (None, None);
        for (id, says, fine) in rows.iter().take(SHOWN) {
            ui.horizontal(|ui| {
                theme::pill(ui, says, BG0(), if *fine { BLUE() } else { RED() });
                if theme::ghost_button(ui, if *fine { "Post it now" } else { "Try again" }).clicked() {
                    go = Some(*id);
                }
                if theme::ghost_button(ui, "Take it back").on_hover_text("Change it, or don't post it after all").clicked() {
                    back = Some(*id);
                }
            });
            ui.add_space(6.0);
        }
        if rows.len() > SHOWN {
            hint(ui, &format!("{} waiting.", groups::some(rows.len() - SHOWN, "more post is", "more posts are")));
            ui.add_space(6.0);
        }
        if let Some(id) = go {
            self.send_held(id);
        }
        if let Some(h) = back.and_then(|id| self.held(id).cloned()) {
            if self.share_again(h.file, h.edit, h.words, &h.trouble) {
                self.let_go(h.id);
            } else {
                self.toast("Finish the post you're writing first", PINK());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(title: &str) -> Held {
        let words = Words { title: title.into(), ..Default::default() };
        let (server, name) = ("https://a.example".to_string(), "mimi".to_string());
        Held { id: 1, server, name, file: "a.mp4".into(), is_shot: false, edit: None, words, trouble: String::new(), now: Now::Waits }
    }

    #[test]
    fn posts_wait_for_the_game_and_never_go_twice() {
        let mut h = held("Clutch");
        assert!(!h.may_go(false) && h.may_go(true));
        assert_eq!(h.says(Some("Celeste")), "Clutch · Goes up once Celeste is closed");
        h.now = Now::Goes;
        assert!(!h.may_go(true));
        h.now = Now::Rests(Instant::now());
        assert!(!h.may_go(true) && h.says(None).contains("tries again by itself"));
        h.now = Now::Waits;
        h.trouble = "You're posting too fast".into();
        assert!(!h.may_go(true), "it waits for a click");
        assert_eq!(h.says(Some("Celeste")), "Clutch · You're posting too fast");
    }

    #[test]
    fn waiting_posts_survive_a_restart_with_their_edit() {
        use crate::export::{ExportSettings, Fps, Look, Preset, Res};
        let look = Look { crop: Some(0.5), ..Default::default() };
        let settings = ExportSettings {
            look,
            preset: Preset::Target(9.5),
            res: Res::Source,
            fps: Fps::Source,
            codec: Codec::H264,
            encoder_key: "auto".into(),
            audio_kbps: 160,
            name: "Clutch".into(),
            gif: None,
            keep_hdr: false,
            gentle: true,
            exact: false,
        };
        let edit = Edit { segments: vec![(1.5, 4.0, media::Speed::Half)], volumes: vec![1.0, 0.25], settings };
        let mut h = Held { edit: Some(edit.clone()), ..held("Clutch") };
        h.now = Now::Goes;
        let text = serde_json::to_string(&vec![h]).unwrap();
        let back: Vec<Held> = serde_json::from_str(&text).unwrap();
        assert_eq!(back[0].edit.as_ref(), Some(&edit));
        assert!(back[0].now == Now::Waits, "an upload that was cut off starts over");
        assert!(back[0].words.title == "Clutch");
    }
}
