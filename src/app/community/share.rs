use super::along::Along;
use super::*;
use crate::export::{self, Edit, ExportSettings, Preset};
use crate::social::pictures::{fits, preview};
use crate::social::{KINDS, WHO, files};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const COVER_BYTES: u64 = 3 << 20;
pub(super) const CONFIG_BYTES: usize = 64 * 1024;
pub(super) const LONG_THEME: &str = "This theme is too long to post. The most is 64 KB.";
const TOO_BIG: &str = "That file is too big. Config files can be 64 KB.";
const CONFIG_ENDS: [&str; 10] = ["cfg", "con", "ini", "json", "mimiclip", "toml", "txt", "vdf", "xml", "yaml"];
const THEME_END: &str = "css";

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct More {
    talk: String,
    watch: bool,
    found: bool,
    matched: Vec<String>,
    people: Vec<Card>,
}

impl More {
    fn put(&self, body: &mut Json, clip: bool) {
        if !self.talk.is_empty() {
            body["talk"] = self.talk.clone().into();
        }
        if clip && self.watch {
            body["watch"] = true.into();
        }
        if clip && self.found && !self.matched.is_empty() {
            body["match"] = self.matched.clone().into();
        }
        if !self.people.is_empty() {
            body["people"] = self.people.iter().map(|p| p.key.clone()).collect::<Vec<_>>().into();
        }
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Words {
    pub title: String,
    pub text: String,
    pub game: String,
    pub who: String,
    pub more: More,
}

#[derive(Clone, PartialEq)]
pub(super) enum Goes {
    Post(Box<Words>),
    Chat { to: String, name: String, text: String, answers: Option<i64> },
}

pub(super) struct Parcel {
    pub along: Along,
    pub edit: Option<Edit>,
    pub goes: Goes,
    pub since: Instant,
    pub held: Option<u64>,
}

#[derive(Clone, Copy)]
pub(super) struct Fit {
    pub most_mb: u32,
    pub mbps: u32,
}

impl Fit {
    fn preset(self, secs: f64) -> Preset {
        Preset::About { mb: self.mb(secs), most: self.most() }
    }

    fn most(self) -> f64 {
        f64::from(self.most_mb) * 0.98
    }

    fn mb(self, secs: f64) -> f64 {
        if self.mbps == 0 { self.most() } else { self.most().min((secs * f64::from(self.mbps) / 8.0).max(1.0)) }
    }

    fn is_too_big(self, clip: &Clip) -> bool {
        clip.size > u64::from(self.most_mb) << 20
    }

    fn is_worth_it(self, clip: &Clip) -> bool {
        let (size, goal) = (clip.size as f64, self.mb(clip.duration()) * 1e6);
        self.mbps > 0 && size > goal * 1.25 && size - goal > 2e6
    }

    fn says(self, clip: &Clip) -> String {
        let goal = human_size((self.mb(clip.duration()) * 1e6) as u64);
        format!("It's {}, so a smaller copy of about {goal} goes instead.", human_size(clip.size))
    }
}

enum Stage {
    Ready,
    Fitting(export::Job),
    Sending { answer: Receiver<Result<Json, Trouble>>, done: Arc<AtomicU64>, size: u64 },
}

struct Active {
    parcel: Parcel,
    stage: Stage,
    cancel: Arc<AtomicBool>,
    temps: Vec<PathBuf>,
}

pub(super) struct Parcels {
    pub queue: VecDeque<Parcel>,
    active: Option<Active>,
    pub held: Vec<later::Held>,
}

impl Parcels {
    pub(super) fn new() -> Parcels {
        Parcels { queue: VecDeque::new(), active: None, held: later::load() }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.active.is_some() || !self.queue.is_empty()
    }

    pub(super) fn answers(&self, ask: i64) -> bool {
        let mut all = self.active.iter().map(|a| &a.parcel).chain(&self.queue);
        all.any(|p| matches!(p.goes, Goes::Chat { answers, .. } if answers == Some(ask)))
    }
}

impl Drop for Parcels {
    fn drop(&mut self) {
        if let Some(a) = &self.active {
            a.cancel.store(true, Ordering::Relaxed);
            if let Stage::Fitting(job) = &a.stage {
                job.cancel();
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum What {
    #[default]
    Clip,
    Theme,
    Setup,
    Config,
}

#[derive(Default)]
pub(super) struct Dialog {
    what: What,
    file: Option<PathBuf>,
    edit: Option<Edit>,
    title: String,
    text: String,
    game: String,
    who: String,
    config: String,
    more: More,
    waits: bool,
    sections: Vec<bool>,
    named: bool,
    trouble: Option<String>,
    said: String,
    pub theme: Option<String>,
    pub done: bool,
}

impl Dialog {
    pub fn take_words(&mut self, title: &str, text: &str) {
        if !self.named {
            self.title = title.chars().take(100).collect();
        }
        if self.text == self.said {
            self.said = text.into();
            self.text = self.said.clone();
        }
    }
}

fn copies() -> PathBuf {
    files::folder().join("sending")
}

pub(super) fn clear_copies() {
    let _ = std::fs::remove_dir_all(copies());
}

#[cfg(all(test, windows))]
pub(super) fn copies_left() -> usize {
    std::fs::read_dir(copies()).map_or(0, Iterator::count)
}

pub(super) fn fresh_copy(end: &str) -> Result<PathBuf, String> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(copies()).map_err(|e| format!("The copy couldn't be made: {e}"))?;
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    Ok(copies().join(format!("{stamp}-{n}.{end}")))
}

pub(super) fn copy_reason(clip: &Clip, fit: Fit) -> Option<String> {
    let probe = clip.meta.probe.as_ref()?;
    if fit.is_too_big(clip) {
        return Some(fit.says(clip));
    }
    if let Some(why) = clip.drawn_on() {
        return Some(why.into());
    }
    if probe.audio_streams > 1 {
        return Some("Its sound tracks are mixed into one, so everyone hears all of it.".into());
    }
    if probe.hdr.is_some() {
        return Some("It's HDR, so a copy with normal colours goes instead.".into());
    }
    let mp4 = clip.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) && !probe.odd;
    let played = matches!(probe.vcodec.as_str(), "h264" | "hevc" | "av1");
    if !mp4 || !played {
        return Some("Not everyone could play it as it is, so an H.264 copy goes instead.".into());
    }
    fit.is_worth_it(clip).then(|| fit.says(clip))
}

pub(super) fn too_long(seconds: f64, most_minutes: u32, ours: bool) -> Option<String> {
    let most = if most_minutes == 0 { 10 } else { most_minutes };
    let way = if ours { "Edit this one first, and keep" } else { "Import this one into MimiClip first, and cut out" };
    (seconds > f64::from(most) * 60.0).then(|| format!("Clips can be {most} minutes at most. {way} the part you like."))
}

fn worrying(text: &str) -> Option<&'static str> {
    let small = text.to_lowercase();
    let words =
        ["password", "rcon_", "sv_password", "token", "api_key", "apikey", "secret", "session_id", "@gmail", "@outlook", "@hotmail"];
    words.into_iter().find(|w| {
        small.lines().any(|l| {
            let l = l.trim();
            l.contains(w)
                && !l.starts_with("//")
                && !l.starts_with('#')
                && l.split(['"', '=', ':', ' ']).filter(|p| !p.trim().is_empty()).count() > 1
        })
    })
}

fn post_name(title: &str, end: &str) -> String {
    let kept: String = title.chars().map(|c| if c.is_alphanumeric() || " ._()-".contains(c) { c } else { ' ' }).collect();
    let words = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = words.trim_start_matches(|c: char| !c.is_alphanumeric()).chars().take(48).collect();
    let short = short.trim_end_matches(['.', ' ']);
    format!("{}.{end}", if short.is_empty() { "MimiClip" } else { short })
}

pub(super) fn config_name(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c)).take(60).collect();
    let end = name.rsplit_once('.').map(|(_, e)| e.to_lowercase())?;
    (CONFIG_ENDS.contains(&end.as_str()) || end == THEME_END).then_some(name)
}

impl App {
    pub(super) fn most_mb(&self) -> u32 {
        let most = self.accounts.about.as_ref().map_or(100, |a| (a.clip_bytes >> 20).max(1) as u32);
        self.cfg.account.post_mb.clamp(5, most)
    }

    pub(super) fn fit(&self) -> Fit {
        Fit { most_mb: self.most_mb(), mbps: self.cfg.account.post_mbps }
    }

    pub(super) fn most_minutes(&self) -> u32 {
        self.accounts.about.as_ref().map_or(10, |a| a.clip_minutes)
    }

    pub(super) fn open_share(&mut self) {
        let newest = self.lib.clips.iter().find(|c| !c.is_export).map(|c| c.path.clone());
        self.share_file(newest);
    }

    pub(super) fn post_a_theme(&mut self, id: Option<&str>) {
        self.share_file(None);
        let Some(mut d) = self.community.sharing.take() else { return };
        d.what = What::Theme;
        self.choose_theme(&mut d, id);
        self.community.sharing = Some(d);
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_share(&mut self, which: &str) -> bool {
        match which {
            "theme" => self.post_a_theme(None),
            "waiting" => {
                self.games.pretend(Some("Rocket League"));
                let Some(clip) = self.lib.clips.first().cloned() else { return false };
                for title in ["Ace on the last round", "Triple save", "Two more", "And another"] {
                    self.hold(clip.path.clone(), false, None, Words { title: title.into(), ..Default::default() });
                }
                self.held_failed(2, "You can post 20 clips an hour. Try again later.");
            }
            "playing" => {
                self.games.pretend(Some("Rocket League"));
                return self.dev_share("clip");
            }
            "clip" => {
                let Some(clip) = self.lib.clips.iter().find(|c| c.meta.probe.is_some()).cloned() else { return false };
                self.lib.update_meta(&clip.path, |m| m.matched = vec!["ab".repeat(16)]);
                self.share_clip(&clip);
                if let Some(d) = &mut self.community.sharing {
                    d.who = "public".into();
                }
            }
            _ => {
                self.open_share();
                if let Some(d) = self.community.sharing.as_mut().filter(|_| which == "setup") {
                    d.what = What::Setup;
                }
            }
        }
        true
    }

    pub(in crate::app) fn share_clip(&mut self, clip: &Clip) {
        if self.account().is_none() {
            self.view = View::Community;
            return;
        }
        self.share_file(Some(clip.path.clone()));
    }

    pub(super) fn share_file(&mut self, file: Option<PathBuf>) {
        let known = WHO.iter().find(|(w, _)| *w == self.cfg.account.post_who);
        let who = known.unwrap_or(&WHO[0]).0.to_string();
        let a = &self.cfg.account;
        let more = More { talk: self.usual_talk(), watch: a.post_watch, found: a.post_found, ..Default::default() };
        let sections = vec![true; crate::setup::SECTIONS.len()];
        let mut d = Dialog { who, more, waits: a.post_waits, sections, ..Default::default() };
        self.choose(&mut d, file);
        self.community.sharing = Some(d);
    }

    pub(super) fn share_again(&mut self, file: PathBuf, edit: Option<Edit>, words: Words, why: &str) -> bool {
        let free = self.community.sharing.is_none() && self.community.aside.is_none();
        if free {
            self.share_file(Some(file));
            if let Some(d) = &mut self.community.sharing {
                (d.title, d.text, d.game, d.who, d.more, d.named) = (words.title, words.text, words.game, words.who, words.more, true);
                d.edit = edit;
                d.trouble = Some(why.to_string()).filter(|w| !w.is_empty());
            }
        }
        free
    }

    fn is_young(&self) -> bool {
        self.accounts.me.as_ref().is_some_and(|m| !m.adult)
    }

    fn usual_talk(&self) -> String {
        if !self.has_talk() {
            return String::new();
        }
        let all = watch::who_talks(self.is_young());
        all.iter().find(|(w, _)| *w == self.cfg.account.post_talk).unwrap_or(&all[0]).0.into()
    }

    fn choose(&self, d: &mut Dialog, file: Option<PathBuf>) {
        let clip = file.as_ref().and_then(|f| self.lib.clips.iter().find(|c| c.path == *f));
        if let Some(c) = clip {
            if !d.named {
                d.title = c.title().chars().take(100).collect();
            }
            d.game =
                if self.cfg.account.post_game && !c.meta.game.is_empty() { c.game().chars().take(60).collect() } else { String::new() };
        } else if file.is_some() {
            d.game.clear();
        }
        if d.file != file {
            d.edit = None;
        }
        d.file = file;
        d.trouble = None;
    }

    pub(in crate::app) fn might_post(&self) -> bool {
        self.community.sharing.is_some() || self.posts.is_asking() || (self.view == View::Community && self.window_focused)
    }

    pub(in crate::app) fn is_in_a_post(&self, clip: &Path) -> bool {
        [&self.community.sharing, &self.community.aside].into_iter().flatten().any(|d| d.file.as_deref() == Some(clip))
    }

    pub(in crate::app) fn post_waits(&self) -> bool {
        let waiting = self.community.aside.as_ref().and_then(|d| d.file.as_ref());
        waiting.is_some_and(|f| self.editor.as_ref().is_some_and(|e| e.clip.path == *f))
    }

    pub(in crate::app) fn back_to_post(&mut self) -> bool {
        let waits = self.post_waits();
        if waits {
            self.community.sharing = self.community.aside.take();
            self.view = View::Community;
            self.editor = None;
        }
        waits
    }

    pub(in crate::app) fn post_edit(&mut self) {
        let Some((file, edit)) = self.editor.as_ref().map(|e| (e.clip.path.clone(), e.changed().then(|| e.edit()))) else { return };
        if !self.back_to_post() {
            self.share_file(Some(file));
        }
        if let Some(d) = &mut self.community.sharing {
            d.edit = edit;
            d.trouble = None;
        }
    }

    fn edit_first(&mut self, d: Dialog) {
        let clip = d.file.as_ref().and_then(|f| self.lib.clips.iter().find(|c| c.path == *f)).cloned();
        let Some(clip) = clip else { return };
        let open = self.editor.as_ref().is_some_and(|e| e.clip.path == clip.path);
        if !open || d.edit.is_some() {
            let ctx = self.ctx.clone();
            self.open_editor(&clip, &ctx);
            if let (Some(editor), Some(edit)) = (&mut self.editor, &d.edit) {
                editor.resume(edit);
            }
        }
        self.view = View::Editor;
        self.community.aside = Some(d);
    }

    pub(super) fn send_parcel(&mut self, along: Along, edit: Option<Edit>, goes: Goes) {
        self.community.parcels.queue.push_back(Parcel { along, edit, goes, since: Instant::now(), held: None });
    }

    pub(super) fn poll_parcels(&mut self) {
        self.poll_held();
        enum Next {
            Send(PathBuf),
            Ended(Result<Json, Trouble>),
        }
        let next = self.community.parcels.active.as_mut().and_then(|a| match &a.stage {
            Stage::Fitting(job) => match job.done() {
                Some(Ok((path, _))) => {
                    a.temps.push(path.clone());
                    Some(Next::Send(path))
                }
                Some(Err(e)) => Some(Next::Ended(Err(Trouble::here(e)))),
                None => None,
            },
            Stage::Sending { answer, .. } => answer.try_recv().ok().map(Next::Ended),
            Stage::Ready => None,
        });
        match next {
            Some(Next::Send(path)) => self.send_now(path),
            Some(Next::Ended(r)) => self.parcel_ended(r),
            None => {}
        }
        if self.community.parcels.active.is_none() {
            self.next_parcel();
        }
        if self.community.parcels.active.is_some() || !self.community.parcels.queue.is_empty() {
            self.ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn next_parcel(&mut self) {
        let Some(parcel) = self.community.parcels.queue.pop_front() else { return };
        let ready = parcel.along.is_ready();
        if let Some(why) = parcel.along.trouble().cloned() {
            return self.not_sent(parcel, why);
        }
        if parcel.along.is_shot && ready {
            return self.send_as_it_is(parcel);
        }
        let clip = self.clip_along(&parcel.along).filter(|_| ready);
        let clip = clip.filter(|c| !self.cam.is_cutting(&c.path) && !self.buttons.is_waiting(&c.path));
        let Some(clip) = clip else {
            if parcel.since.elapsed() < Duration::from_secs(60) {
                self.community.parcels.queue.push_front(parcel);
            } else {
                self.not_sent(parcel, "Couldn't read that clip, so it wasn't sent".into());
            }
            return;
        };
        let edit = parcel.edit.clone();
        let secs = edit.as_ref().map_or(clip.duration(), Edit::seconds);
        if let Some(why) = too_long(secs, self.most_minutes(), !parcel.along.is_outside()) {
            return self.not_sent(parcel, why);
        }
        let fit = self.fit();
        if edit.is_none() && copy_reason(&clip, fit).is_none() {
            return self.send_as_it_is(parcel);
        }
        let Some(probe) = &clip.meta.probe else { return };
        let gentle = self.cfg.account.gentle && self.games.game_now().is_some();
        let plain = ExportSettings { gentle, ..self.copy_settings(&clip, fit.preset(secs), Codec::H264) };
        let edit = match edit {
            Some(e) => Edit { settings: ExportSettings { look: e.settings.look, ..plain }, ..e },
            None => Edit::whole(probe, plain),
        };
        let out = match fresh_copy("mp4") {
            Ok(o) => o,
            Err(e) => return self.not_sent(parcel, e),
        };
        let Some(job) = self.start_edit(&clip, edit, out.clone(), "the copy to post") else {
            return self.words_back(parcel, "The copy to post couldn't be made.");
        };
        self.community.parcels.active = Some(Active { parcel, stage: Stage::Fitting(job), cancel: Arc::default(), temps: vec![out] });
    }

    fn not_sent(&mut self, parcel: Parcel, why: String) {
        self.toast(why.clone(), RED());
        self.words_back(parcel, &why);
    }

    fn words_back(&mut self, mut parcel: Parcel, why: &str) {
        if let Some(id) = parcel.held {
            return self.held_failed(id, why);
        }
        match parcel.goes {
            Goes::Chat { answers: Some(_), .. } => {}
            Goes::Chat { to, text, .. } => {
                self.give_back(&to, &text);
                if parcel.along.trouble().is_none() {
                    parcel.along.checked = true;
                    self.attach(&to, along::Attach::File(parcel.along));
                }
            }
            Goes::Post(words) => _ = self.share_again(parcel.along.file.clone(), parcel.edit, *words, why),
        }
    }

    fn send_as_it_is(&mut self, parcel: Parcel) {
        let file = parcel.along.file.clone();
        self.community.parcels.active = Some(Active { parcel, stage: Stage::Ready, cancel: Arc::default(), temps: vec![] });
        self.send_now(file);
    }

    fn send_now(&mut self, file: PathBuf) {
        let Some(client) = self.client() else { return self.parcel_ended(Err("You're signed out".to_string().into())) };
        let picture_bytes = self.picture_limit();
        let Some(a) = &self.community.parcels.active else { return };
        let whole = || self.clip_along(&a.parcel.along).map_or(0.0, |c| c.duration());
        let duration = (!a.parcel.along.is_shot).then(|| a.parcel.edit.as_ref().map_or_else(whole, Edit::seconds));
        let Some(a) = &mut self.community.parcels.active else { return };
        let (tx, answer) = channel();
        let done = Arc::new(AtomicU64::new(0));
        let size = std::fs::metadata(&file).map_or(0, |m| m.len());
        a.stage = Stage::Sending { answer, done: done.clone(), size };
        let (cancel, goes, ctx) = (a.cancel.clone(), a.parcel.goes.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = deliver(&client, &file, duration, picture_bytes, &goes, &cancel, &done);
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }

    fn parcel_ended(&mut self, r: Result<Json, Trouble>) {
        let Some(a) = self.community.parcels.active.take() else { return };
        for t in &a.temps {
            let _ = std::fs::remove_file(t);
        }
        match r {
            Ok(v) => {
                log::info("Account", format!("Sent a {}", if a.parcel.along.is_shot { "picture" } else { "clip" }));
                match &a.parcel.goes {
                    Goes::Post(w) if a.parcel.held.is_some() => {
                        self.community.walls().into_iter().for_each(feed::Feed::again);
                        self.held_is_up(a.parcel.held, &w.title);
                    }
                    Goes::Post(w) => self.posted(v["id"].as_str().unwrap_or_default(), &w.who, v["watch"].as_str()),
                    Goes::Chat { .. } => {
                        if let Ok(m) = serde_json::from_value(v["message"].clone()) {
                            self.message_came(m);
                        }
                    }
                }
            }
            Err(_) if a.cancel.load(Ordering::Relaxed) => {
                self.toast("Stopped sending", DIM());
                if let Some(id) = a.parcel.held {
                    self.held_failed(id, "Stopped");
                }
            }
            Err(t) if a.parcel.held.is_some() && matches!(t.code.as_str(), "offline" | "server" | "busy" | "slow") => {
                self.held_waits(a.parcel.held);
            }
            Err(t) => {
                self.words_back(a.parcel, &t.message);
                self.refused("send", t);
            }
        }
    }

    fn posted(&mut self, id: &str, who: &str, watch: Option<&str>) {
        self.community.walls().into_iter().for_each(feed::Feed::again);
        if let Some(link) = watch.filter(|l| self.is_watch_link(l)) {
            self.ctx.copy_text(link.to_string());
            self.toast("Posted. Its watch link is copied, ready to paste.", GREEN());
        } else if who == "link" && social::valid_post(id) {
            self.ctx.copy_text(id.to_string());
            self.toast("Posted. Its code is copied: give it to the people who may see it.", GREEN());
        } else {
            self.toast("Posted", GREEN());
        }
    }

    pub(super) fn parcel_progress(&mut self, ui: &mut egui::Ui) {
        self.held_rows(ui);
        let Some(a) = &self.community.parcels.active else { return };
        let to = match &a.parcel.goes {
            Goes::Post(_) => "Posting".to_string(),
            Goes::Chat { name, .. } => format!("Sending to {name}"),
        };
        let text = match &a.stage {
            Stage::Ready => to,
            Stage::Fitting(job) => format!("{to} · making the copy · {:.0} %", job.progress() * 100.0),
            Stage::Sending { done, size, .. } => {
                let done = done.load(Ordering::Relaxed);
                format!("{to} · sending · {:.0} %", if *size == 0 { 0.0 } else { (done as f64 / *size as f64 * 100.0).min(100.0) })
            }
        };
        let mut stop = false;
        ui.horizontal(|ui| {
            theme::pill(ui, &text, BG0(), BLUE());
            if !self.community.parcels.queue.is_empty() {
                theme::pill(ui, &format!("{} more waiting", self.community.parcels.queue.len()), BG0(), DIM());
            }
            stop = theme::ghost_button(ui, "Stop").clicked();
        });
        ui.add_space(8.0);
        if stop && let Some(a) = &self.community.parcels.active {
            a.cancel.store(true, Ordering::Relaxed);
            if let Stage::Fitting(job) = &a.stage {
                job.cancel();
                self.parcel_ended(Err(Trouble::from(crate::net::STOPPED.to_string())));
            }
        }
    }

    pub(super) fn share_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.community.sharing.take() else { return };
        let (mut keep, mut send, mut edit) = (true, false, false);
        let mut kinds = vec![
            (What::Clip, "A clip or screenshot"),
            (What::Theme, "A theme"),
            (What::Setup, "Your setup"),
            (What::Config, "A game config"),
        ];
        kinds.retain(|k| k.0 != What::Theme || self.cant_post_themes().is_none());
        let shown = theme::dialog(ctx, "community-share", 520.0, |ui| {
            ui.label(RichText::new("Post something").font(font_bold(18.0)).color(WHITE()));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (what, label) in kinds {
                    if theme::choice(ui, label, d.what == what).clicked() && d.what != what {
                        d.take_words(if what == What::Setup { "My MimiClip setup" } else { "" }, "");
                        d.what = what;
                        d.config.clear();
                        (d.trouble, d.file, d.edit, d.theme) = (None, None, None, None);
                        if what == What::Theme {
                            self.choose_theme(&mut d, None);
                        }
                    }
                }
            });
            ui.add_space(8.0);
            match d.what {
                What::Clip => edit = self.pick_clip(ui, &mut d),
                What::Theme => self.pick_theme(ui, &mut d),
                What::Setup => self.pick_setup(ui, &mut d),
                What::Config => pick_config(ui, &mut d),
            }
            ui.add_space(8.0);
            let nothing = d.what == What::Theme && self.looks.themes().is_empty();
            if nothing {
                keep = !theme::ghost_button(ui, "Cancel").clicked();
                return;
            }
            egui::Grid::new("share-words").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                let title = egui::TextEdit::singleline(&mut d.title).char_limit(100).desired_width(380.0);
                d.named |= theme::field_row(ui, "Title", title).changed();
                let about =
                    egui::TextEdit::multiline(&mut d.text).char_limit(1000).desired_rows(2).desired_width(380.0).hint_text("Optional");
                theme::field_row(ui, "Description", about);
                if d.what != What::Theme {
                    let game = egui::TextEdit::singleline(&mut d.game).char_limit(60).desired_width(240.0).hint_text("Optional");
                    theme::field_row(ui, "Game", game);
                }
                ui.label("Who sees it");
                if let Some(who) = pick(ui, "share-who", 260.0, &WHO, &d.who) {
                    d.who = who.into();
                }
                ui.end_row();
                if !d.more.talk.is_empty() && d.who != "private" {
                    ui.label("Who can comment");
                    if let Some(talk) = pick(ui, "share-talk", 260.0, &watch::who_talks(self.is_young()), &d.more.talk) {
                        d.more.talk = talk.into();
                    }
                    ui.end_row();
                }
            });
            if d.who == "public" {
                note(ui, "Anyone with a MimiClip account can see this, and could save it.");
            }
            if d.what == What::Clip && d.who != "private" {
                self.share_more(ui, &mut d);
            }
            if let Some(game) = self.games.game_now().filter(|_| d.what == What::Clip && d.file.is_some()) {
                theme::switch(ui, &mut d.waits, format!("Wait until {game} is closed")).on_hover_text(
                    "Uploading can slow your game down. It goes up by itself afterwards, even if you turn your PC off first.",
                );
            }
            if let Some(t) = &d.trouble {
                ui.label(RichText::new(t).color(PINK()));
            }
            ui.add_space(8.0);
            let busy = self.community.working("/v1/posts");
            theme::button_row(ui, |ui| {
                let picked = match d.what {
                    What::Clip => d.file.is_some(),
                    What::Theme => d.theme.is_some(),
                    _ => true,
                };
                let ready = !busy && !d.title.trim().is_empty() && picked;
                send = theme::primary_button(ui, "Post", PINK(), ready).clicked();
                if theme::ghost_button(ui, "Cancel").clicked() {
                    keep = false;
                }
                if busy {
                    ui.spinner();
                }
            });
        });
        if edit {
            return self.edit_first(d);
        }
        if send {
            match self.send_share(&d) {
                Ok(()) => keep = d.what != What::Clip,
                Err(e) => d.trouble = Some(e),
            }
        }
        if keep && !d.done && !shown.should_close() {
            self.community.sharing = Some(d);
        }
    }

    fn clip_of(&self, d: &Dialog) -> Option<&Clip> {
        let file = d.file.as_ref().filter(|_| d.what == What::Clip)?;
        self.lib.clips.iter().find(|c| c.path == *file && !c.is_shot)
    }

    fn share_more(&mut self, ui: &mut egui::Ui, d: &mut Dialog) {
        let about = self.accounts.about.clone().unwrap_or_default();
        let (clip, matched) = self.clip_of(d).map_or((false, false), |c| (true, !c.meta.matched.is_empty()));
        if clip && about.watch {
            theme::switch(ui, &mut d.more.watch, "Make a watch link")
                .on_hover_text("Anyone with the link can watch this clip, in a browser or right inside Discord, without an account.");
        }
        if matched && about.found && d.who == "public" {
            theme::switch(ui, &mut d.more.found, "Let people from this match find it").on_hover_text(
                "Players from this match who look for their own clips can see it there. Their name only shows on it if you both agree.",
            );
        }
        if about.talk && d.file.is_some() {
            let friends: Vec<Card> = self.friends().into_iter().filter(|f| !d.more.people.iter().any(|p| p.key == f.key)).collect();
            let any = !friends.is_empty() || !d.more.people.is_empty();
            let open = any.then(|| self.streamer.uncover(ui, "share-tags", "Tags are")).flatten();
            if open.is_some() {
                ui.horizontal_wrapped(|ui| {
                    d.more
                        .people
                        .retain(|p| !theme::chip(ui, &format!("{}  ✕", p.shown()), BLUE()).on_hover_text("Don't tag them").clicked());
                    if !friends.is_empty() && d.more.people.len() < 12 {
                        d.more.people.extend(talk::pick_friend(ui, &friends));
                    }
                });
            }
        }
        if clip && about.quiet_days > 0 {
            note(
                ui,
                &format!(
                    "If nobody opens, likes or comments on this clip within {} days, it's removed from Community. The file on your PC stays.",
                    about.quiet_days
                ),
            );
        }
    }

    fn send_share(&mut self, d: &Dialog) -> Result<(), String> {
        let (title, text, game) = (d.title.trim().to_string(), d.text.trim().to_string(), d.game.trim().to_string());
        self.cfg.account.post_who.clone_from(&d.who);
        if !d.more.talk.is_empty() {
            self.cfg.account.post_talk.clone_from(&d.more.talk);
        }
        self.cfg.save();
        let (private, public, clip) = (d.who == "private", d.who == "public", self.clip_of(d));
        let more = More {
            watch: d.more.watch && !private && clip.is_some(),
            matched: clip.filter(|_| public && d.more.found).map(|c| c.meta.matched.clone()).unwrap_or_default(),
            people: if private { vec![] } else { d.more.people.clone() },
            ..d.more.clone()
        };
        if d.what == What::Clip {
            let file = d.file.clone().ok_or("Pick a clip or a screenshot first.")?;
            let clip = self.lib.clips.iter().find(|c| c.path == file);
            let picture = crate::library::is_image(&file) || crate::library::is_gif(&file);
            let is_shot = clip.map_or(picture, |c| c.is_shot);
            if clip.is_none() && !picture {
                return Err("That file isn't in your library any more.".into());
            }
            let seconds = d.edit.as_ref().map(Edit::seconds).or(clip.map(Clip::duration)).unwrap_or_default();
            if let Some(why) = too_long(seconds, self.most_minutes(), true).filter(|_| !is_shot) {
                return Err(why);
            }
            let words = Words { title, text, game, who: d.who.clone(), more };
            self.sort_posted(&file);
            match self.games.game_now().filter(|_| d.waits) {
                Some(open) => {
                    self.hold(file, is_shot, d.edit.clone(), words);
                    self.toast(format!("It goes up once {open} is closed"), BLUE());
                }
                None => self.send_parcel(Along::plain(file, is_shot), d.edit.clone(), Goes::Post(Box::new(words))),
            }
            return Ok(());
        }
        let mut picture = None;
        let (name, config) = if d.what == What::Setup {
            let (config, _) = self.setup_text(&title, &d.sections)?;
            (post_name(&title, crate::setup::EXTENSION), config)
        } else if d.what == What::Theme {
            let gone = "That theme isn't in your themes folder any more.";
            let found = d.theme.as_ref().and_then(|id| self.looks.themes().iter().find(|f| f.id == *id)).ok_or(gone)?;
            picture = super::themes::along(found).picture.map(|(_, file)| file);
            (post_name(&title, THEME_END), crate::themes::sheet::with_about(&found.text, "post", ""))
        } else {
            let name = d.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            (config_name(&name).ok_or("Pick a config file first.")?, d.config.clone())
        };
        if config.trim().is_empty() {
            return Err("There's nothing in it.".into());
        }
        if config.len() > CONFIG_BYTES {
            return Err(if d.what == What::Theme { LONG_THEME } else { TOO_BIG }.into());
        }
        let who = d.who.clone();
        let game = if d.what == What::Theme { String::new() } else { game };
        let mut body =
            json!({ "kind": "config", "title": title, "text": text, "game": game, "who": who, "config_name": name, "config": config });
        More { people: vec![], ..more }.put(&mut body, false);
        let most = self.picture_limit().min(super::themes::PICTURE_BYTES);
        self.ask(
            "/v1/posts",
            "",
            move |c| {
                if let Some(from) = picture {
                    let to = fresh_copy("jpg").map_err(Trouble::here)?;
                    let fit = fits(&from, &to, most).map_err(Trouble::here)?;
                    let sent = c.upload("shot", &fit, &AtomicBool::new(false), &AtomicU64::new(0));
                    if fit != from {
                        let _ = std::fs::remove_file(&fit);
                    }
                    body["file"] = sent?.into();
                }
                c.act("/v1/posts", body)
            },
            move |app, v| {
                app.community.sharing = None;
                app.posted(v["id"].as_str().unwrap_or_default(), &who, None);
            },
        );
        Ok(())
    }

    fn pick_clip(&mut self, ui: &mut egui::Ui, d: &mut Dialog) -> bool {
        let recent: Vec<Clip> = self.lib.clips.iter().filter(|c| !crate::library::is_gif(&c.path)).take(12).cloned().collect();
        let mut budget = 2;
        let mut picked = None;
        if recent.is_empty() {
            note(ui, "You don't have any clips or screenshots yet. You can still post a picture from your computer.");
        }
        egui::ScrollArea::horizontal().id_salt("share-recent").show(ui, |ui| {
            ui.horizontal(|ui| {
                for clip in &recent {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(132.0, 74.0), Sense::click());
                    theme::named(&resp, &clip.title());
                    let on = d.file.as_ref() == Some(&clip.path);
                    ui.painter().rect_filled(r, theme::corner(R_SM), BG3());
                    if let Some(t) = self.thumb(ui.ctx(), clip, &mut budget) {
                        egui::Image::new(&t).corner_radius(theme::corner(R_SM)).paint_at(ui, r);
                    }
                    let edge = if on { Stroke::new(3.0, PINK()) } else { Stroke::new(1.0, LINE()) };
                    theme::stroke_rect(ui.painter(), r, R_SM, edge);
                    if resp.on_hover_text(clip.title()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        picked = Some(clip.path.clone());
                    }
                }
            });
        });
        if budget == 0 {
            ui.ctx().request_repaint();
        }
        if let Some(p) = picked {
            self.choose(d, Some(p));
        }
        let listed = d.file.as_ref().is_none_or(|f| recent.iter().any(|c| c.path == *f));
        let mut edit = false;
        ui.horizontal(|ui| {
            if theme::ghost_button(ui, "Choose a file…")
                .on_hover_text("An older clip or screenshot, or any picture on your computer")
                .clicked()
                && let Some((path, _, name)) = self.pick_media("Pick a clip or a picture to post")
            {
                self.choose(d, Some(path));
                if !d.named {
                    d.title = name.chars().take(100).collect();
                }
            }
            let clip = d.file.as_ref().and_then(|f| self.lib.clips.iter().find(|c| c.path == *f));
            if clip.is_some_and(|c| !c.is_shot && c.meta.probe.is_some()) {
                let label = if d.edit.is_some() { "Edit again" } else { "Edit first" };
                edit =
                    theme::ghost_button(ui, label).on_hover_text("Cut it, zoom, hide names and more. Then it comes back here.").clicked();
                if d.edit.is_some() && theme::ghost_button(ui, "Use the whole clip").clicked() {
                    d.edit = None;
                }
            }
            if let Some(name) = d.file.as_ref().filter(|_| !listed).and_then(|f| f.file_name()) {
                ui.label(RichText::new(name.to_string_lossy()).color(DIM()));
            }
        });
        let clip = d.file.as_ref().and_then(|f| self.lib.clips.iter().find(|c| c.path == *f));
        match clip {
            Some(c) if c.is_shot => {}
            None if d.file.is_some() => {}
            Some(c) => match too_long(d.edit.as_ref().map_or(c.duration(), Edit::seconds), self.most_minutes(), true) {
                Some(why) => _ = ui.label(RichText::new(why).color(PINK())),
                None => {
                    let about = match &d.edit {
                        Some(e) => format!("Your edit goes · {} · the clip itself stays as it is", media::human_time(e.seconds())),
                        None => copy_reason(c, self.fit()).unwrap_or_else(|| format!("It goes as it is · {}", human_size(c.size))),
                    };
                    note(ui, &about);
                }
            },
            None => note(ui, "Pick one."),
        }
        edit
    }

    fn setup_text(&self, name: &str, sections: &[bool]) -> Result<(String, bool), String> {
        let make = |themes| crate::setup::export(&self.cfg, name, sections, themes);
        let whole = make(Some(self.own_css()))?;
        if whole.len() <= CONFIG_BYTES { Ok((whole, true)) } else { Ok((make(None)?, false)) }
    }

    fn pick_setup(&self, ui: &mut egui::Ui, d: &mut Dialog) {
        ui.label("Which settings go along?");
        ui.horizontal_wrapped(|ui| {
            for (i, s) in crate::setup::SECTIONS.iter().enumerate() {
                ui.checkbox(&mut d.sections[i], s.name);
            }
        });
        hint(ui, "Folders, accounts, links and anything else that's only yours is never included.");
        let (text, whole) = self.setup_text(d.title.trim(), &d.sections).unwrap_or_else(|why| (why, true));
        if !whole {
            hint(ui, "Your own themes are too big to go along. You can post them in the Themes tab instead.");
        }
        egui::CollapsingHeader::new("See exactly what goes").id_salt("share-setup").show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(text).font(mono(11.5))).selectable(true));
            });
        });
    }
}

fn read_config(file: &Path) -> Result<String, &'static str> {
    let size = std::fs::metadata(file).map_err(|_| "That file can't be opened.")?.len();
    if size > CONFIG_BYTES as u64 {
        return Err(TOO_BIG);
    }
    let text = std::fs::read(file).ok().and_then(|b| String::from_utf8(b).ok());
    text.filter(|t| !t.contains('\0')).ok_or("That isn't a text file.")
}

fn pick_config(ui: &mut egui::Ui, d: &mut Dialog) {
    ui.horizontal(|ui| {
        if theme::ghost_button(ui, "Choose a file…").clicked()
            && let Some(file) = rfd::FileDialog::new().set_title("Pick a config file").add_filter("Config files", &CONFIG_ENDS).pick_file()
        {
            match read_config(&file) {
                Ok(text) => {
                    (d.config, d.trouble) = (text, None);
                    if !d.named {
                        d.title = file.file_stem().map_or_default(|s| s.to_string_lossy().chars().take(100).collect());
                    }
                    d.file = Some(file);
                }
                Err(why) => d.trouble = Some(why.into()),
            }
        }
        if let Some(name) = d.file.as_ref().and_then(|f| f.file_name()) {
            ui.label(RichText::new(name.to_string_lossy()).color(DIM()));
        }
    });
    if d.file.is_none() {
        note(
            ui,
            "Settings files games keep: .cfg, .con, .ini, .json, .txt, .vdf, .xml, .toml or .yaml. For your MimiClip settings, use Your setup.",
        );
        return;
    }
    if let Some(word) = worrying(&d.config) {
        ui.label(
            RichText::new(format!("One line has “{word}” in it. Make sure there's nothing private in here before you post it."))
                .color(PINK()),
        );
    }
    ui.label(RichText::new("You can change it before it goes:").font(font(12.5)).color(DIM()));
    egui::ScrollArea::vertical().id_salt("share-config").max_height(180.0).show(ui, |ui| {
        ui.add(egui::TextEdit::multiline(&mut d.config).font(mono(12.0)).desired_rows(8).desired_width(f32::INFINITY));
    });
}

fn deliver(
    client: &Client,
    file: &Path,
    duration: Option<f64>,
    picture_bytes: u64,
    goes: &Goes,
    cancel: &AtomicBool,
    done: &AtomicU64,
) -> Result<Json, Trouble> {
    let mut temps: Vec<PathBuf> = vec![];
    let r = (|| {
        let is_shot = duration.is_none();
        let sent = if is_shot {
            let to = fresh_copy("jpg").map_err(Trouble::here)?;
            let fit = fits(file, &to, picture_bytes).map_err(Trouble::here)?;
            if fit != file {
                temps.push(fit.clone());
            }
            fit
        } else {
            file.to_path_buf()
        };
        let cover = fresh_copy("jpg").map_err(Trouble::here)?;
        let made = match duration {
            None => preview(file, &cover).is_some(),
            Some(d) => media::make_thumbnail(&sent, &cover, d, None),
        };
        temps.push(cover.clone());
        let what = if is_shot { "shot" } else { "clip" };
        let cover = if made && std::fs::metadata(&cover).is_ok_and(|m| m.len() <= COVER_BYTES) {
            Some(client.upload("cover", &cover, cancel, &AtomicU64::new(0))?)
        } else {
            None
        };
        let id = client.upload(what, &sent, cancel, done)?;
        match goes {
            Goes::Post(w) => {
                let mut body =
                    json!({ "kind": what, "title": w.title, "text": w.text, "game": w.game, "who": w.who, "file": id, "cover": cover });
                w.more.put(&mut body, !is_shot);
                client.act("/v1/posts", body)
            }
            Goes::Chat { to, text, answers, .. } => {
                let body = json!({ "to": to, "text": text, "file": id, "cover": cover, "answers": answers });
                client.act("/v1/chat/send", body)
            }
        }
    })();
    for t in temps {
        let _ = std::fs::remove_file(t);
    }
    r
}

pub(super) fn label(post: &Post) -> &'static str {
    let kind = KINDS.iter().find(|(k, _)| *k == post.kind).map_or("Post", |(_, l)| l.trim_end_matches('s'));
    if post.is_theme() { "Theme" } else { kind }
}

pub(super) fn title(post: &Post) -> &str {
    if post.title.is_empty() { label(post) } else { &post.title }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_lines_are_noticed() {
        assert_eq!(worrying("volume 0.5\nrcon_password \"hunter2\""), Some("password"));
        assert_eq!(worrying("// password goes here\nvolume 0.5"), None, "comments don't count");
        assert_eq!(worrying("cl_showfps 1\nsensitivity 1.2"), None);
        assert_eq!(worrying("token = abc123"), Some("token"));
    }

    #[test]
    fn config_names_are_checked() {
        assert_eq!(config_name("autoexec.cfg").as_deref(), Some("autoexec.cfg"));
        assert_eq!(config_name("a/b\\c:d.CFG").as_deref(), Some("abcd.CFG"));
        assert_eq!(config_name("game.exe"), None);
        assert_eq!(config_name("noend"), None);
        assert_eq!(config_name("Night sky.css").as_deref(), Some("Night sky.css"));
    }

    #[test]
    fn any_title_makes_a_file_name_the_server_takes() {
        for (title, name) in [
            ("My setup!", "My setup.css"),
            ("★ Night ★ sky", "Night sky.css"),
            ("../../up", "up.css"),
            ("ドット絵", "ドット絵.css"),
            ("💜💜", "MimiClip.css"),
            ("a.b. ", "a.b.css"),
        ] {
            assert_eq!(post_name(title, "css"), name, "{title}");
        }
        assert!(post_name(&"é".repeat(100), "mimiclip").chars().count() <= 57);
    }

    #[test]
    fn long_clips_are_refused() {
        let mut c = Clip {
            path: PathBuf::from("a.mp4"),
            size: 1,
            modified: std::time::SystemTime::UNIX_EPOCH,
            is_export: false,
            is_shot: false,
            dims: None,
            meta: crate::library::ClipMeta::default(),
        };
        c.meta.probe = Some(crate::media::Probe {
            duration: 700.0,
            width: 1920,
            height: 1080,
            fps: 60.0,
            vcodec: "h264".into(),
            bitrate: 0,
            audio_streams: 1,
            audio_titles: vec![],
            hdr: None,
            only_changes: false,
            odd: false,
            rev: 1,
        });
        assert!(too_long(c.duration(), 10, true).is_some_and(|w| w.contains("Edit")));
        assert!(too_long(c.duration(), 10, false).is_some_and(|w| w.contains("Import")));
        assert!(too_long(c.duration(), 15, true).is_none());
        let fit = Fit { most_mb: 50, mbps: 8 };
        assert!(copy_reason(&c, fit).is_none(), "a plain clip goes as it is");
        if let Some(p) = &mut c.meta.probe {
            p.odd = true;
        }
        assert!(copy_reason(&c, fit).is_some(), "extra tracks, sideways or in pieces");
        if let Some(p) = &mut c.meta.probe {
            p.odd = false;
        }
        if let Some(p) = &mut c.meta.probe {
            p.audio_streams = 3;
        }
        assert!(copy_reason(&c, fit).unwrap().contains("sound"));
        if let Some(p) = &mut c.meta.probe {
            (p.audio_streams, p.duration) = (1, 30.0);
        }
        c.size = 44_000_000;
        assert!(copy_reason(&c, fit).unwrap().contains("smaller copy of about"), "8 Mbit/s is about 30 MB");
        let as_recorded = Fit { mbps: 0, ..fit };
        assert!(copy_reason(&c, as_recorded).is_none(), "it goes as it is when people want that");
        c.size = 34_000_000;
        assert!(copy_reason(&c, fit).is_none(), "a copy that saves next to nothing isn't worth it");
        c.size = 80_000_000;
        assert!(copy_reason(&c, as_recorded).is_some(), "too big is too big");
    }

    #[test]
    fn copies_are_as_small_as_asked() {
        let mb = |mbps, secs| Fit { most_mb: 50, mbps }.mb(secs);
        assert_eq!(mb(8, 15.0), 15.0);
        assert_eq!(mb(8, 30.0), 30.0);
        assert_eq!(mb(8, 60.0), 49.0, "never more than the biggest clip");
        assert_eq!(mb(0, 15.0), 49.0);
        assert_eq!(mb(5, 32.0), 20.0);
        assert_eq!(mb(8, 0.2), 1.0);
    }
}
