use super::*;
use crate::config::DiscordChannel;
use crate::discord_post::{self as post, Hook};
use crate::export::{self, Preset};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

type Answer<T> = Arc<Mutex<Option<Result<T, String>>>>;

#[derive(Default)]
pub(super) struct PostState {
    queue: VecDeque<Request>,
    active: Option<Active>,
    dialog: Option<Dialog>,
    checking: Option<(Hook, Answer<post::Info>)>,
    link: String,
    error: Option<String>,
    confirm_remove: Option<String>,
    posted: Option<(String, Option<String>, Instant)>,
}

struct Request {
    path: PathBuf,
    hook: String,
    message: Option<String>,
    since: Instant,
}

struct Active {
    title: String,
    channel: String,
    guild: String,
    cancel: Arc<AtomicBool>,
    temp: Option<PathBuf>,
    stage: Stage,
}

enum Stage {
    Fitting { job: export::Job, hook: Hook, payload: String, name: String },
    Sending { answer: Answer<post::Posted>, started: Instant },
}

struct Dialog {
    path: PathBuf,
    title: String,
    hook: String,
    message: String,
    edited: bool,
}

pub(super) fn id_of(c: &DiscordChannel) -> String {
    Hook::parse(&c.url).map_or_default(|h| h.id)
}

fn copies_dir() -> PathBuf {
    crate::config::cache_dir().join("discord-posts")
}

pub(super) fn clear_copies() {
    if let Ok(files) = std::fs::read_dir(copies_dir()) {
        for f in files.flatten() {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

fn message_for(template: &str, clip: &Clip) -> String {
    let (title, date) = (clip.title(), clip.local_time());
    post::fill(template, &post::Vars { game: clip.game(), title: &title, date: &date, seconds: clip.duration() })
}

fn needs_copy(clip: &Clip, ch: &DiscordChannel, compatible: bool) -> Option<String> {
    if clip.is_shot {
        return None;
    }
    let limit = u64::from(ch.limit_mb) * 1024 * 1024;
    if clip.size > limit {
        return Some(format!("It's {}, more than this channel takes, so a smaller copy goes instead.", human_size(clip.size)));
    }
    if crate::library::is_gif(&clip.path) {
        return None;
    }
    let probe = clip.meta.probe.as_ref()?;
    if clip.meta.webcam.as_ref().is_some_and(|l| l.show) || clip.meta.presses.as_ref().is_some_and(|l| l.show) {
        return Some("Your webcam or buttons are shown on this clip, so a copy with them on it goes instead.".into());
    }
    if probe.audio_streams > 1 {
        return Some("Discord plays only one audio track, so a copy with all of them mixed together goes instead.".into());
    }
    if compatible && probe.hdr.is_some() {
        return Some("Discord doesn't show HDR properly, so a copy with normal colours goes instead.".into());
    }
    let ext = clip.path.extension().map_or_default(|e| e.to_string_lossy().to_lowercase());
    let codec_ok = if compatible { probe.vcodec == "h264" } else { matches!(probe.vcodec.as_str(), "h264" | "hevc" | "vp9" | "av1") };
    if !codec_ok || !matches!(ext.as_str(), "mp4" | "mov" | "webm") {
        return Some("Not everyone could play it as it is, so an H.264 copy goes instead.".into());
    }
    None
}

impl App {
    pub(super) fn open_post(&mut self, clip: &Clip) {
        let chans = &self.cfg.post.channels;
        let hook = chans.iter().map(id_of).find(|id| *id == self.cfg.post.last).or_else(|| chans.first().map(id_of)).unwrap_or_default();
        let message = chans.iter().find(|c| id_of(c) == hook).map_or_default(|c| message_for(&c.message, clip));
        self.posts.error = None;
        self.posts.dialog = Some(Dialog { path: clip.path.clone(), title: clip.title(), hook, message, edited: false });
    }

    pub(super) fn queue_post(&mut self, path: PathBuf, hook: String, message: Option<String>) {
        if self.posts.queue.iter().any(|r| r.path == path && r.hook == hook) {
            return;
        }
        self.posts.queue.push_back(Request { path, hook, message, since: Instant::now() });
    }

    pub(super) fn auto_post(&mut self, path: &Path) {
        if !self.cfg.post.enabled {
            return;
        }
        let hooks: Vec<String> = self.cfg.post.channels.iter().filter(|c| c.auto_post).map(id_of).filter(|id| !id.is_empty()).collect();
        for hook in hooks {
            self.queue_post(path.to_path_buf(), hook, None);
        }
    }

    pub(super) fn poll_posts(&mut self) {
        let checked = self.posts.checking.as_ref().and_then(|(hook, a)| Some((hook.clone(), a.lock().ok()?.take()?)));
        if let Some((hook, r)) = checked {
            self.posts.checking = None;
            match r {
                Ok(info) => self.add_channel(hook, info),
                Err(e) => self.posts.error = Some(e),
            }
        }
        let mut result = None;
        let mut send = None;
        if let Some(a) = &mut self.posts.active {
            match &a.stage {
                Stage::Fitting { job, hook, payload, name } => match job.status.lock().ok().and_then(|s| s.done.clone()) {
                    Some(Ok((path, _))) => {
                        a.temp = Some(path.clone());
                        send = Some((hook.clone(), payload.clone(), path, name.clone()));
                    }
                    Some(Err(e)) => result = Some(Err(e)),
                    None => {}
                },
                Stage::Sending { answer, .. } => result = answer.lock().ok().and_then(|mut r| r.take()),
            }
        }
        if let Some((hook, payload, path, name)) = send {
            let answer = self.send_in_background(hook, payload, path, name);
            if let Some(a) = &mut self.posts.active {
                a.stage = Stage::Sending { answer, started: Instant::now() };
            }
        }
        if let Some(r) = result {
            self.finish_post(r);
        }
        if self.posts.active.is_none() {
            self.start_next_post();
        }
        if self.posts.active.is_some() || self.posts.checking.is_some() || !self.posts.queue.is_empty() {
            self.ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn send_in_background(&self, hook: Hook, payload: String, file: PathBuf, name: String) -> Answer<post::Posted> {
        let answer: Answer<post::Posted> = Arc::default();
        let cancel = self.posts.active.as_ref().map_or_default(|a| a.cancel.clone());
        let (slot, ctx) = (answer.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = post::post(&hook, &payload, Some((&file, &name)), &cancel);
            if let Ok(mut s) = slot.lock() {
                *s = Some(r);
            }
            ctx.request_repaint();
        });
        answer
    }

    fn start_next_post(&mut self) {
        let Some(req) = self.posts.queue.pop_front() else { return };
        let Some(ch) = self.cfg.post.channels.iter().find(|c| id_of(c) == req.hook).cloned() else {
            self.toast("That Discord channel was removed, so the clip wasn't posted", PINK());
            return;
        };
        let Some(hook) = Hook::parse(&ch.url) else { return };
        let clip = self.lib.clips.iter().find(|c| c.path == req.path && (c.is_shot || c.meta.probe.is_some())).cloned();
        let clip = clip.filter(|c| !self.cam.is_cutting(&c.path) && !self.buttons.is_waiting(&c.path));
        let Some(clip) = clip else {
            if req.since.elapsed() < Duration::from_secs(60) {
                self.posts.queue.push_front(req);
            } else {
                self.toast("Couldn't read that clip, so it wasn't posted", RED());
            }
            return;
        };
        let gentle = req.message.is_none() && self.cfg.post.gentle && self.games.game_now().is_some();
        let message = req.message.unwrap_or_else(|| message_for(&ch.message, &clip));
        let copy = needs_copy(&clip, &ch, self.cfg.post.compatible).is_some();
        let ext = if copy { "mp4".to_string() } else { clip.path.extension().map_or_default(|e| e.to_string_lossy().into_owned()) };
        let name = post::file_name(&clip.title(), &ext);
        let payload = post::payload(&message, &ch.username, Some(&name));
        let cancel = Arc::new(AtomicBool::new(false));
        let (title, channel, guild) = (clip.title(), ch.name.clone(), ch.guild_id.clone());
        log::info("Discord", format!("Posting a clip | {} | copy={copy}", human_size(clip.size)));
        if copy {
            let Some((job, out)) = self.fit_for_discord(&clip, ch.limit_mb, gentle) else { return };
            let stage = Stage::Fitting { job, hook, payload, name };
            self.posts.active = Some(Active { title, channel, guild, cancel, temp: Some(out), stage });
        } else {
            self.posts.active = Some(Active {
                title,
                channel,
                guild,
                cancel,
                temp: None,
                stage: Stage::Sending { answer: Arc::default(), started: Instant::now() },
            });
            let answer = self.send_in_background(hook, payload, clip.path.clone(), name);
            if let Some(a) = &mut self.posts.active {
                a.stage = Stage::Sending { answer, started: Instant::now() };
            }
        }
    }

    fn fit_for_discord(&mut self, clip: &Clip, mb: u32, gentle: bool) -> Option<(export::Job, PathBuf)> {
        let s = export::ExportSettings { gentle, ..self.copy_settings(clip, Preset::Target(f64::from(mb)), Codec::H264) };
        let _ = std::fs::create_dir_all(copies_dir());
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let out = copies_dir().join(format!("{stamp}.mp4"));
        let job = self.start_copy(clip, &s, out.clone(), "the copy for Discord")?;
        Some((job, out))
    }

    fn finish_post(&mut self, r: Result<post::Posted, String>) {
        let Some(a) = self.posts.active.take() else { return };
        if let Some(t) = &a.temp {
            let _ = std::fs::remove_file(t);
        }
        match r {
            Ok(p) => {
                log::info("Discord", "Posted the clip");
                self.toast(format!("Posted to {}", a.channel), GREEN());
                if !self.window_focused {
                    self.announce("Posted to Discord", &format!("{} · {}", a.title, a.channel), false);
                }
                let link = post::message_link(&a.guild, &p.channel_id, &p.message_id);
                self.posts.posted = Some((a.channel, link, Instant::now()));
            }
            Err(e) if e == "Stopped" => self.toast("Stopped posting", DIM()),
            Err(e) => {
                log::warn("Discord", format!("Posting failed: {e}"));
                self.toast(format!("Couldn't post to {}: {e}", a.channel), RED());
            }
        }
    }

    fn stop_post(&mut self) {
        if let Some(a) = &self.posts.active {
            a.cancel.store(true, Ordering::Relaxed);
            if let Stage::Fitting { job, .. } = &a.stage {
                job.cancel();
                self.finish_post(Err("Stopped".into()));
            }
        }
    }

    fn start_check(&mut self) {
        self.posts.error = None;
        let Some(hook) = Hook::parse(&self.posts.link) else {
            self.posts.error = Some("That isn't a Discord webhook link. Copy it in Discord as shown below.".into());
            return;
        };
        if self.cfg.post.channels.iter().any(|c| id_of(c) == hook.id) {
            self.posts.error = Some("That channel is already here.".into());
            return;
        }
        let answer: Answer<post::Info> = Arc::default();
        let (slot, h, ctx) = (answer.clone(), hook.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = post::check(&h);
            if let Ok(mut s) = slot.lock() {
                *s = Some(r);
            }
            ctx.request_repaint();
        });
        self.posts.checking = Some((hook, answer));
    }

    fn add_channel(&mut self, hook: Hook, info: post::Info) {
        let name = if info.name.trim().is_empty() { "Discord".to_string() } else { info.name.trim().to_string() };
        self.cfg.post.channels.push(DiscordChannel {
            name: name.clone(),
            url: hook.url(),
            guild_id: info.guild_id,
            channel_id: info.channel_id,
            ..Default::default()
        });
        self.cfg.save();
        self.posts.link.clear();
        log::info("Discord", "Added a Discord channel");
        self.toast(format!("Added {name}"), GREEN());
        let clip = self.posts.dialog.as_ref().and_then(|d| self.lib.clips.iter().find(|c| c.path == d.path).cloned());
        if let Some(d) = &mut self.posts.dialog
            && d.hook.is_empty()
        {
            d.hook = hook.id;
            if let Some(c) = clip {
                d.message = message_for(&DiscordChannel::default().message, &c);
            }
        }
    }

    fn add_channel_ui(&mut self, ui: &mut egui::Ui) {
        let busy = self.posts.checking.is_some();
        ui.horizontal(|ui| {
            let r = ui.add_enabled(
                !busy,
                egui::TextEdit::singleline(&mut self.posts.link).password(true).hint_text("Paste a webhook link").desired_width(280.0),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let label = if busy { "Checking…" } else { "Add channel" };
            if theme::primary_button(ui, label, BLUE(), !busy && !self.posts.link.trim().is_empty()).clicked() || enter {
                self.start_check();
            }
        });
        if let Some(e) = &self.posts.error {
            ui.label(RichText::new(e).color(RED()));
        }
        settings::note(
            ui,
            "In Discord: Server Settings › Integrations › Webhooks › New Webhook. Pick the channel, click Copy Webhook URL and paste it here. Anyone with that link can post in the channel, so keep it to yourself.",
        );
    }

    pub(super) fn discord_channels_card(&mut self, ui: &mut egui::Ui) {
        theme::switch(ui, &mut self.cfg.post.enabled, "Offer \u{201c}Post to Discord\u{201d} on clips");
        settings::when(ui, self.cfg.post.enabled, |ui| {
            let mut remove = None;
            for ch in &mut self.cfg.post.channels {
                let id = id_of(ch);
                ui.add_space(6.0);
                egui::Frame::new().fill(BG0()).corner_radius(CornerRadius::same(10)).inner_margin(12.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut ch.name).desired_width(200.0).font(font_semi(14.0)));
                        let masked = Hook::parse(&ch.url).map_or_else(|| "not a webhook link".into(), |h| h.masked());
                        ui.label(RichText::new(masked).font(mono(11.5)).color(FAINT()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.posts.confirm_remove.as_deref() == Some(id.as_str()) {
                                if theme::ghost_button(ui, "Keep").clicked() {
                                    self.posts.confirm_remove = None;
                                }
                                if theme::primary_button(ui, "Remove", RED(), true).clicked() {
                                    remove = Some(id.clone());
                                }
                            } else if theme::ghost_button(ui, "Remove").clicked() {
                                self.posts.confirm_remove = Some(id.clone());
                            }
                        });
                    });
                    ui.add_space(4.0);
                    egui::Grid::new(("post-channel", &id)).num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                        ui.label("Message");
                        ui.add(egui::TextEdit::singleline(&mut ch.message).desired_width(320.0).hint_text("No message, just the clip"));
                        ui.end_row();
                        ui.label("");
                        ui.label(RichText::new(format!("Fills in {}", post::PLACEHOLDERS)).color(DIM()).size(12.0));
                        ui.end_row();
                        ui.label("Post as");
                        ui.add(egui::TextEdit::singleline(&mut ch.username).desired_width(200.0).hint_text("The webhook's own name"));
                        ui.end_row();
                        ui.label("Files up to");
                        let label = |mb: u32| match mb {
                            10 => "10 MB",
                            20 => "20 MB (any server)",
                            50 => "50 MB (server Boost Level 2)",
                            _ => "100 MB (server Boost Level 3)",
                        };
                        egui::ComboBox::from_id_salt(("post-limit", &id)).width(240.0).selected_text(label(ch.limit_mb)).show_ui(
                            ui,
                            |ui| {
                                for mb in [10, 20, 50, 100] {
                                    ui.selectable_value(&mut ch.limit_mb, mb, label(mb));
                                }
                            },
                        );
                        ui.end_row();
                    });
                    theme::switch(ui, &mut ch.auto_post, "Post every new clip here automatically");
                });
            }
            if let Some(id) = remove {
                self.cfg.post.channels.retain(|c| id_of(c) != id);
                self.posts.queue.retain(|r| r.hook != id);
                self.posts.confirm_remove = None;
            }
            ui.add_space(8.0);
            self.add_channel_ui(ui);
            ui.add_space(4.0);
            theme::switch(ui, &mut self.cfg.post.compatible, "Make sure everyone can play it: send H.264 when a clip is in another format");
            theme::switch(
                ui,
                &mut self.cfg.post.gentle,
                "While a game is open, make copies for automatic posts slowly, so your game stays smooth",
            );
            settings::hint(
                ui,
                "Clips bigger than a channel takes go as a smaller copy, and separate audio tracks are mixed into one, since Discord plays only one. Copies are deleted once they're posted. Clips go straight to Discord and nowhere else.",
            );
        });
    }

    pub(super) fn post_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.posts.dialog.take() else { return };
        let clip = self.lib.clips.iter().find(|c| c.path == d.path).cloned();
        let (mut keep, mut send, mut manage) = (true, false, false);
        egui::Modal::new(egui::Id::unique("post-to-discord")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(RichText::new("Post to Discord").font(font_bold(18.0)));
            ui.add(egui::Label::new(RichText::new(&d.title).color(DIM())).truncate());
            ui.add_space(10.0);
            if self.cfg.post.channels.is_empty() {
                ui.label("First, add the channel to post in. You only need to do this once.");
                ui.add_space(4.0);
                self.add_channel_ui(ui);
            } else {
                egui::Grid::new("post-dialog").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label("Channel");
                    let current =
                        self.cfg.post.channels.iter().find(|c| id_of(c) == d.hook).map_or("Pick one".to_string(), |c| c.name.clone());
                    egui::ComboBox::from_id_salt("post-channel-pick").width(280.0).selected_text(current).show_ui(ui, |ui| {
                        for c in &self.cfg.post.channels {
                            let id = id_of(c);
                            if ui.selectable_label(d.hook == id, &c.name).clicked() && d.hook != id {
                                if !d.edited
                                    && let Some(clip) = &clip
                                {
                                    d.message = message_for(&c.message, clip);
                                }
                                d.hook = id;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Message");
                    let r = ui.add(
                        egui::TextEdit::multiline(&mut d.message)
                            .desired_rows(3)
                            .desired_width(280.0)
                            .hint_text("No message, just the clip"),
                    );
                    if r.changed() {
                        d.edited = true;
                    }
                    ui.end_row();
                });
                let ch = self.cfg.post.channels.iter().find(|c| id_of(c) == d.hook);
                if let (Some(clip), Some(ch)) = (&clip, ch) {
                    let note = needs_copy(clip, ch, self.cfg.post.compatible)
                        .unwrap_or_else(|| format!("It goes as it is · {}", human_size(clip.size)));
                    ui.add_space(4.0);
                    settings::hint(ui, &note);
                }
                if ch.is_some_and(|c| c.auto_post) {
                    settings::hint(ui, "New clips already go to this channel by themselves.");
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if theme::primary_button(ui, "Post", BLUE(), ch.is_some() && clip.is_some()).clicked() {
                        send = true;
                    }
                    if theme::ghost_button(ui, "Cancel").clicked() {
                        keep = false;
                    }
                    if theme::ghost_button(ui, "Channels…").clicked() {
                        manage = true;
                    }
                });
            }
            if self.cfg.post.channels.is_empty() {
                ui.add_space(8.0);
                if theme::ghost_button(ui, "Cancel").clicked() {
                    keep = false;
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                keep = false;
            }
        });
        if send {
            let name = self.cfg.post.channels.iter().find(|c| id_of(c) == d.hook).map_or_default(|c| c.name.clone());
            self.cfg.post.last = d.hook.clone();
            self.cfg.save();
            self.toast(format!("Posting to {name}…"), BLUE());
            self.queue_post(d.path, d.hook, Some(d.message.trim().to_string()));
        } else if manage {
            self.view = View::Settings;
            self.settings_page = SettingsPage::Sharing;
        } else if keep {
            self.posts.dialog = Some(d);
        }
    }

    pub(super) fn post_progress(&mut self, ui: &mut egui::Ui) {
        let (mut stop, mut open) = (false, None);
        if let Some(a) = &self.posts.active {
            let text = match &a.stage {
                Stage::Fitting { job, .. } => {
                    let p = job.status.lock().map_or(0.0, |s| s.progress);
                    format!("Posting to {} · making it fit · {:.0} %", a.channel, p * 100.0)
                }
                Stage::Sending { started, .. } => format!("Posting to {} · sending · {} s", a.channel, started.elapsed().as_secs()),
            };
            ui.horizontal(|ui| {
                theme::pill(ui, &text, BG0(), BLUE());
                if !self.posts.queue.is_empty() {
                    theme::pill(ui, &format!("{} more waiting", self.posts.queue.len()), BG0(), DIM());
                }
                if theme::ghost_button(ui, "Stop").clicked() {
                    stop = true;
                }
            });
            ui.add_space(10.0);
        } else if let Some((channel, link, at)) = &self.posts.posted
            && at.elapsed() < Duration::from_secs(30)
        {
            ui.horizontal(|ui| {
                theme::pill(ui, &format!("Posted to {channel}"), BG0(), GREEN());
                if let Some(link) = link
                    && theme::ghost_button(ui, "Open in Discord").clicked()
                {
                    open = Some(link.clone());
                }
            });
            ui.add_space(10.0);
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        if stop {
            self.stop_post();
        }
        if let Some(link) = open {
            open_external(link);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(name: &str, mb: u64, codec: &str, tracks: usize) -> Clip {
        let probe = crate::media::Probe {
            duration: 30.0,
            width: 1920,
            height: 1080,
            fps: 60.0,
            vcodec: codec.into(),
            bitrate: 0,
            audio_streams: tracks,
            audio_titles: vec![],
            hdr: None,
            only_changes: false,
            rev: 1,
        };
        Clip {
            path: PathBuf::from(name),
            size: mb * 1024 * 1024,
            modified: std::time::SystemTime::UNIX_EPOCH,
            is_export: false,
            is_shot: false,
            dims: None,
            meta: ClipMeta { probe: Some(probe), ..Default::default() },
        }
    }

    #[test]
    fn copies_only_when_discord_needs_one() {
        let ch = DiscordChannel::default();
        assert_eq!(needs_copy(&clip("a.mp4", 12, "h264", 1), &ch, true), None);
        assert!(needs_copy(&clip("a.mp4", 25, "h264", 1), &ch, true).unwrap().contains("smaller copy"));
        assert!(needs_copy(&clip("a.mp4", 12, "h264", 3), &ch, true).unwrap().contains("audio track"));
        assert!(needs_copy(&clip("a.mp4", 12, "hevc", 1), &ch, true).is_some());
        let mut faced = clip("a.mp4", 12, "h264", 1);
        faced.meta.webcam = Some(crate::config::WebcamLayer { show: true, ..Default::default() });
        assert!(needs_copy(&faced, &ch, true).unwrap().contains("webcam"), "the webcam has to be drawn on");
        faced.meta.webcam = Some(crate::config::WebcamLayer { show: false, ..Default::default() });
        assert_eq!(needs_copy(&faced, &ch, true), None, "a hidden webcam needs no copy");
        assert_eq!(needs_copy(&clip("a.mp4", 12, "hevc", 1), &ch, false), None, "HEVC goes as it is when the user says so");
        assert!(needs_copy(&clip("a.mkv", 12, "h264", 1), &ch, false).is_some(), "Discord doesn't play MKV");
        let boosted = DiscordChannel { limit_mb: 50, ..Default::default() };
        assert_eq!(needs_copy(&clip("a.mp4", 25, "h264", 1), &boosted, true), None);
        let mut shot = clip("a.png", 3, "", 0);
        shot.is_shot = true;
        assert_eq!(needs_copy(&shot, &ch, true), None);
    }
}
