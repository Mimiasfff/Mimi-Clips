use super::along::Along;
use super::*;
use crate::export::{self, Edit, ExportSettings, Preset};
use crate::social::pictures::{fits, preview};
use crate::social::{KINDS, WHO, files};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const COVER_BYTES: u64 = 3 << 20;
const CONFIG_BYTES: usize = 64 * 1024;
const TOO_BIG: &str = "That file is too big. Config files can be 64 KB.";
const CONFIG_ENDS: [&str; 10] = ["cfg", "con", "ini", "json", "mimiclip", "toml", "txt", "vdf", "xml", "yaml"];

#[derive(Clone, PartialEq)]
pub(super) enum Goes {
    Post { title: String, text: String, game: String, who: String },
    Chat { to: String, name: String, text: String },
}

pub(super) struct Parcel {
    along: Along,
    edit: Option<Edit>,
    goes: Goes,
    since: Instant,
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

#[derive(Default)]
pub(super) struct Parcels {
    queue: VecDeque<Parcel>,
    active: Option<Active>,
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
    sections: Vec<bool>,
    named: bool,
    trouble: Option<String>,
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

pub(super) fn copy_reason(clip: &Clip, most_mb: u32) -> Option<String> {
    let probe = clip.meta.probe.as_ref()?;
    let shown = |on: Option<bool>| on.unwrap_or(false);
    if clip.size > u64::from(most_mb) << 20 {
        return Some(format!("It's {}, so a copy of {most_mb} MB or less goes instead.", human_size(clip.size)));
    }
    if shown(clip.meta.webcam.as_ref().map(|l| l.show)) || shown(clip.meta.presses.as_ref().map(|l| l.show)) {
        return Some("Your webcam or buttons are shown on this clip, so a copy with them on it goes instead.".into());
    }
    if probe.audio_streams > 1 {
        return Some("Its sound tracks are mixed into one, so everyone hears all of it.".into());
    }
    if probe.hdr.is_some() {
        return Some("It's HDR, so a copy with normal colours goes instead.".into());
    }
    let mp4 = clip.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) && !probe.odd;
    let played = matches!(probe.vcodec.as_str(), "h264" | "hevc" | "av1");
    (!mp4 || !played).then(|| "Not everyone could play it as it is, so an H.264 copy goes instead.".into())
}

pub(super) fn too_long(seconds: f64, most_minutes: u32, ours: bool) -> Option<String> {
    let most = if most_minutes == 0 { 10 } else { most_minutes };
    let way = if ours { "Edit this one first, and keep" } else { "Import this one into MimiClip first, and cut out" };
    (seconds > f64::from(most) * 60.0).then(|| format!("Clips can be {most} minutes at most. {way} the part you like."))
}

pub(super) fn worrying(text: &str) -> Option<&'static str> {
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

pub(super) fn config_name(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c)).take(60).collect();
    let end = name.rsplit_once('.').map(|(_, e)| e.to_lowercase())?;
    CONFIG_ENDS.contains(&end.as_str()).then_some(name)
}

impl App {
    pub(super) fn most_mb(&self) -> u32 {
        let most = self.accounts.about.as_ref().map_or(100, |a| (a.clip_bytes >> 20).max(1) as u32);
        self.cfg.account.post_mb.clamp(5, most)
    }

    pub(super) fn most_minutes(&self) -> u32 {
        self.accounts.about.as_ref().map_or(10, |a| a.clip_minutes)
    }

    pub(super) fn open_share(&mut self) {
        let newest = self.lib.clips.iter().find(|c| !c.is_export).map(|c| c.path.clone());
        self.share_file(newest);
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_share(&mut self, setup: bool) {
        self.open_share();
        if let Some(d) = self.community.sharing.as_mut().filter(|_| setup) {
            d.what = What::Setup;
        }
    }

    pub(in crate::app) fn share_clip(&mut self, clip: &Clip) {
        if self.account().is_none() {
            self.view = View::Community;
            return;
        }
        self.share_file(Some(clip.path.clone()));
    }

    fn share_file(&mut self, file: Option<PathBuf>) {
        let known = WHO.iter().find(|(w, _)| *w == self.cfg.account.post_who);
        let who = known.unwrap_or(&WHO[0]).0.to_string();
        let mut d = Dialog { who, sections: vec![true; crate::setup::SECTIONS.len()], ..Default::default() };
        self.choose(&mut d, file);
        self.community.sharing = Some(d);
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
        self.community.parcels.queue.push_back(Parcel { along, edit, goes, since: Instant::now() });
    }

    pub(super) fn poll_parcels(&mut self) {
        enum Next {
            Send(PathBuf),
            Ended(Result<Json, Trouble>),
        }
        let next = self.community.parcels.active.as_mut().and_then(|a| match &a.stage {
            Stage::Fitting(job) => match job.status.lock().ok().and_then(|s| s.done.clone()) {
                Some(Ok((path, _))) => {
                    a.temps.push(path.clone());
                    Some(Next::Send(path))
                }
                Some(Err(e)) => Some(Next::Ended(Err(Trouble::from(e)))),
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
        let most = self.most_mb();
        if edit.is_none() && copy_reason(&clip, most).is_none() {
            return self.send_as_it_is(parcel);
        }
        let Some(probe) = &clip.meta.probe else { return };
        let gentle = self.cfg.account.gentle && self.games.game_now().is_some();
        let plain = ExportSettings { gentle, ..self.copy_settings(&clip, Preset::Target(f64::from(most) * 0.98), Codec::H264) };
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
        match parcel.goes {
            Goes::Chat { to, text, .. } => {
                self.give_back(&to, &text);
                if parcel.along.trouble().is_none() {
                    parcel.along.checked = true;
                    self.attach(&to, along::Attach::File(parcel.along));
                }
            }
            Goes::Post { title, text, game, who } if self.community.sharing.is_none() && self.community.aside.is_none() => {
                self.share_file(Some(parcel.along.file.clone()));
                if let Some(d) = &mut self.community.sharing {
                    (d.title, d.text, d.game, d.who, d.named) = (title, text, game, who, true);
                    d.edit = parcel.edit;
                    d.trouble = Some(why.into());
                }
            }
            Goes::Post { .. } => {}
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
                    Goes::Post { who, .. } => {
                        self.posted(v["id"].as_str().unwrap_or_default(), who);
                    }
                    Goes::Chat { .. } => {
                        if let Ok(m) = serde_json::from_value(v["message"].clone()) {
                            self.message_came(m);
                        }
                    }
                }
            }
            Err(_) if a.cancel.load(Ordering::Relaxed) => self.toast("Stopped sending", DIM()),
            Err(t) => {
                self.words_back(a.parcel, &t.message);
                self.refused("send", t);
            }
        }
    }

    fn posted(&mut self, id: &str, who: &str) {
        self.community.feed.again();
        if who == "link" && social::valid_post(id) {
            self.ctx.copy_text(id.to_string());
            self.toast("Posted. Its code is copied: give it to the people who may see it.", GREEN());
        } else {
            self.toast("Posted", GREEN());
        }
    }

    pub(super) fn parcel_progress(&mut self, ui: &mut egui::Ui) {
        let Some(a) = &self.community.parcels.active else { return };
        let to = match &a.parcel.goes {
            Goes::Post { .. } => "Posting".to_string(),
            Goes::Chat { name, .. } => format!("Sending to {name}"),
        };
        let text = match &a.stage {
            Stage::Ready => to,
            Stage::Fitting(job) => format!("{to} · making the copy · {:.0} %", job.status.lock().map_or(0.0, |s| s.progress) * 100.0),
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
                self.parcel_ended(Err(Trouble::from("Stopped".to_string())));
            }
        }
    }

    pub(super) fn share_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.community.sharing.take() else { return };
        let (mut keep, mut send, mut edit) = (true, false, false);
        let shown = theme::dialog(ctx, "community-share", 520.0, |ui| {
            ui.label(RichText::new("Post something").font(font_bold(18.0)).color(WHITE()));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (what, label) in [(What::Clip, "A clip or screenshot"), (What::Setup, "Your setup"), (What::Config, "A game config")] {
                    if theme::choice(ui, label, d.what == what).clicked() && d.what != what {
                        d.what = what;
                        d.trouble = None;
                        d.config.clear();
                        (d.file, d.edit) = (None, None);
                        if !d.named {
                            d.title = if what == What::Setup { "My MimiClip setup".into() } else { String::new() };
                        }
                    }
                }
            });
            ui.add_space(8.0);
            match d.what {
                What::Clip => edit = self.pick_clip(ui, &mut d),
                What::Setup => self.pick_setup(ui, &mut d),
                What::Config => pick_config(ui, &mut d),
            }
            ui.add_space(8.0);
            egui::Grid::new("share-words").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                let title = egui::TextEdit::singleline(&mut d.title).char_limit(100).desired_width(380.0);
                d.named |= theme::field_row(ui, "Title", title).changed();
                let about =
                    egui::TextEdit::multiline(&mut d.text).char_limit(1000).desired_rows(2).desired_width(380.0).hint_text("Optional");
                theme::field_row(ui, "Description", about);
                let game = egui::TextEdit::singleline(&mut d.game).char_limit(60).desired_width(240.0).hint_text("Optional");
                theme::field_row(ui, "Game", game);
                ui.label("Who sees it");
                if let Some(who) = pick(ui, "share-who", 260.0, &WHO, &d.who) {
                    d.who = who.into();
                }
                ui.end_row();
            });
            if d.who == "public" {
                note(ui, "Anyone with a MimiClip account can see this, and could save it.");
            }
            if let Some(t) = &d.trouble {
                ui.label(RichText::new(t).color(PINK()));
            }
            ui.add_space(8.0);
            let busy = self.community.working("/v1/posts");
            theme::button_row(ui, |ui| {
                let ready = !busy && !d.title.trim().is_empty() && (d.what != What::Clip || d.file.is_some());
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
        if keep && !shown.should_close() {
            self.community.sharing = Some(d);
        }
    }

    fn send_share(&mut self, d: &Dialog) -> Result<(), String> {
        let (title, text, game) = (d.title.trim().to_string(), d.text.trim().to_string(), d.game.trim().to_string());
        self.cfg.account.post_who.clone_from(&d.who);
        self.cfg.save();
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
            self.send_parcel(Along::plain(file, is_shot), d.edit.clone(), Goes::Post { title, text, game, who: d.who.clone() });
            return Ok(());
        }
        let (name, config) = if d.what == What::Setup {
            let config = crate::setup::export(&self.cfg, &title, &d.sections)?;
            (format!("{}.{}", crate::game::sanitize(&title), crate::setup::EXTENSION), config)
        } else {
            let name = d.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            (config_name(&name).ok_or("Pick a config file first.")?, d.config.clone())
        };
        if config.trim().is_empty() {
            return Err("There's nothing in it.".into());
        }
        if config.len() > CONFIG_BYTES {
            return Err(TOO_BIG.into());
        }
        let who = d.who.clone();
        let body =
            json!({ "kind": "config", "title": title, "text": text, "game": game, "who": who, "config_name": name, "config": config });
        self.ask(
            "/v1/posts",
            "",
            move |c| c.act("/v1/posts", body),
            move |app, v| {
                app.community.sharing = None;
                app.posted(v["id"].as_str().unwrap_or_default(), &who);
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
                    ui.painter().rect_filled(r, CornerRadius::same(R_SM), BG3());
                    if let Some(t) = self.thumb(ui.ctx(), clip, &mut budget) {
                        egui::Image::new(&t).corner_radius(CornerRadius::same(R_SM)).paint_at(ui, r);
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
                        None => copy_reason(c, self.most_mb()).unwrap_or_else(|| format!("It goes as it is · {}", human_size(c.size))),
                    };
                    note(ui, &about);
                }
            },
            None => note(ui, "Pick one."),
        }
        edit
    }

    fn pick_setup(&self, ui: &mut egui::Ui, d: &mut Dialog) {
        ui.label("Which settings go along?");
        ui.horizontal_wrapped(|ui| {
            for (i, s) in crate::setup::SECTIONS.iter().enumerate() {
                ui.checkbox(&mut d.sections[i], s.name);
            }
        });
        hint(ui, "Folders, accounts, links and anything else that's only yours is never included.");
        egui::CollapsingHeader::new("See exactly what goes").id_salt("share-setup").show(ui, |ui| {
            let text = crate::setup::export(&self.cfg, d.title.trim(), &d.sections).unwrap_or_else(|why| why);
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
            let to = fresh_copy("jpg").map_err(Trouble::from)?;
            let fit = fits(file, &to, picture_bytes).map_err(Trouble::from)?;
            if fit != file {
                temps.push(fit.clone());
            }
            fit
        } else {
            file.to_path_buf()
        };
        let cover = fresh_copy("jpg").map_err(Trouble::from)?;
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
            Goes::Post { title, text, game, who } => client.act(
                "/v1/posts",
                json!({ "kind": what, "title": title, "text": text, "game": game, "who": who, "file": id, "cover": cover }),
            ),
            Goes::Chat { to, text, .. } => client.act("/v1/chat/send", json!({ "to": to, "text": text, "file": id, "cover": cover })),
        }
    })();
    for t in temps {
        let _ = std::fs::remove_file(t);
    }
    r
}

pub(super) fn kind_label(kind: &str) -> &'static str {
    KINDS.iter().find(|(k, _)| *k == kind).map_or("Post", |(_, l)| l.trim_end_matches('s'))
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
        assert!(copy_reason(&c, 50).is_none(), "a plain clip goes as it is");
        if let Some(p) = &mut c.meta.probe {
            p.odd = true;
        }
        assert!(copy_reason(&c, 50).is_some(), "extra tracks, sideways or in pieces");
        if let Some(p) = &mut c.meta.probe {
            p.odd = false;
        }
        if let Some(p) = &mut c.meta.probe {
            p.audio_streams = 3;
        }
        assert!(copy_reason(&c, 50).unwrap().contains("sound"));
    }
}
