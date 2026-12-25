mod account;
mod auto_record;
mod batch;
mod buttons;
mod cam;
mod community;
#[cfg(debug_assertions)]
mod dev;
mod evening;
#[cfg(windows)]
mod eyes;
mod feedback;
mod find;
mod fresh;
mod games;
#[cfg(windows)]
mod graphics;
pub(crate) mod health;
mod home;
mod importing;
mod keys;
mod looks;
mod loud;
mod matches;
mod memories;
mod mix;
mod moments;
mod pad;
mod phone_ui;
mod posting;
mod profiles;
mod screenshot;
mod session;
mod settings;
mod setups;
mod share;
mod shrink;
mod sorting;
mod speech;
mod streamer;
#[cfg(windows)]
mod teach;
mod terminal;
mod together;
mod undo;
mod welcome;
mod words;

use crate::config::{self, Backend, Config, GsrEncoder, HeaderSize, MaxRes, Quality, TrackKind};
use crate::diagnostics as log;
use crate::dnd::{self, DragEnd, DragOut};
use crate::editor::Editor;
use crate::encoders::{self, Codec, Encoder, GsrInfo};
use crate::hide;
use crate::hold::Hold;
use crate::hotkeys::{self, Command as HotCmd, PortalState};
use crate::icons::{self, Icon};
use crate::library::{Clip, ClipMeta, Library};
use crate::media::{self, human_size};
use crate::moments::Cause;
use crate::recorder::{RecEvent, RecState, Recorder};
use crate::theme::{self, *};
use crate::tray::{self, Tray};
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Library,
    Sorting,
    Screenshots,
    Editor,
    Angles,
    Montage,
    #[cfg(windows)]
    Teaching,
    Community,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Favorites,
    Exports,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Newest,
    Oldest,
    Largest,
    Longest,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsPage {
    General,
    Themes,
    Appearance,
    Recording,
    Games,
    Moments,
    Audio,
    Hotkeys,
    Storage,
    Import,
    Export,
    Sharing,
    Together,
    Account,
    Updates,
    Advanced,
    Uninstall,
    About,
}

struct Brand {
    kitty: TextureHandle,
    angel: TextureHandle,
    banner: TextureHandle,
    profile: TextureHandle,
}

const SETTLED: std::time::Duration = std::time::Duration::from_millis(400);
const TOAST: f32 = 4.5;
const LONG_TOAST: f32 = 12.0;

struct Toast {
    text: String,
    color: Color32,
    at: Instant,
    stays: f32,
    undo: Option<u64>,
}

impl Toast {
    fn new(text: impl Into<String>, color: Color32, stays: f32) -> Self {
        Self { text: text.into(), color, at: Instant::now(), stays, undo: None }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Away {
    #[default]
    No,
    Minimized,
    InTray,
}

pub struct App {
    terminal: Arc<Mutex<terminal::Terminal>>,
    cfg: Config,
    encoders: Vec<Encoder>,
    enc_rx: Option<Receiver<Vec<Encoder>>>,
    gsr: GsrInfo,
    gsr_rx: Option<Receiver<GsrInfo>>,
    audio_notice: Option<(String, String)>,
    #[cfg(windows)]
    audio_announced: HashSet<String>,
    rec: Recorder,
    lib: Library,
    cfg_changed: Option<Instant>,
    game_rules_at: Option<Instant>,
    view: View,
    page: View,
    tab: Tab,
    sort: Sort,
    search: String,
    game_filter: Option<String>,
    thumbs: HashMap<PathBuf, (TextureHandle, u64)>,
    thumb_missing: HashSet<PathBuf>,
    brand: Brand,
    editor: Option<Editor>,
    cmd_tx: Sender<HotCmd>,
    cmd_rx: Receiver<HotCmd>,
    tray: Option<Tray>,
    away: Away,
    portal: Arc<Mutex<PortalState>>,
    toasts: Vec<Toast>,
    undo: undo::Undo,
    full: bool,
    rename: Option<(PathBuf, String)>,
    confirm_trash: Option<Vec<PathBuf>>,
    last_shots: bool,
    hover: Option<HoverPreview>,
    viewer: Option<screenshot::Viewer>,
    selected: HashSet<PathBuf>,
    sel_anchor: Option<PathBuf>,
    select_all: bool,
    settings_page: SettingsPage,
    app_audio: Vec<String>,
    quitting: bool,
    icon_path: PathBuf,
    buffer_autostarted: bool,
    #[cfg(debug_assertions)]
    dev: dev::Dev,
    card_h: f32,
    dnd: Option<DragOut>,
    hero_tex: Option<(PathBuf, Option<TextureHandle>)>,
    bg_tex: Option<(PathBuf, Option<TextureHandle>)>,
    start_hidden: bool,
    pending_open: Option<PathBuf>,
    startup_jobs_done: bool,
    created: Instant,
    settings_ui: settings::SettingsUi,
    fresh: fresh::Fresh,
    health: health::Health,
    window_focused: bool,
    motion: crate::themes::Motion,
    ctx: egui::Context,
    copies: Vec<share::CopyJob>,
    marks: Vec<Instant>,
    #[cfg(unix)]
    save_req: Option<(Instant, u32, Cause)>,
    #[cfg(unix)]
    meter: crate::gpu::Meter,
    shot_tx: Sender<screenshot::ShotResult>,
    shot_rx: Receiver<screenshot::ShotResult>,
    games: crate::game::Watch,
    calm: crate::game::Calm,
    game_icons: HashMap<String, Option<TextureHandle>>,
    icon_gen: u64,
    icon_retry: Option<Instant>,
    folder_filter: Option<String>,
    edit: Option<games::Edit>,
    welcome: Option<welcome::Welcome>,
    presence: crate::presence::Presence,
    auto: auto_record::AutoRecord,
    controller: crate::controller::Controller,
    pad_capture: Option<crate::controller::Action>,
    imports: importing::ImportState,
    mix: mix::MixState,
    evening: evening::Evening,
    memories: memories::Memories,
    sorting: Option<sorting::Sorting>,
    shrink: shrink::Shrinker,
    streamer: streamer::Streamer,
    phone: Option<phone_ui::PhoneDialog>,
    posts: posting::PostState,
    batch: batch::BatchState,
    session: session::SessionState,
    buttons: buttons::ButtonState,
    setups: setups::SetupState,
    looks: looks::Looks,
    accounts: account::AccountState,
    feedback: feedback::FeedbackState,
    community: community::Community,
    together: together::TogetherState,
    moments: moments::MomentState,
    loud: loud::LoudState,
    #[cfg(windows)]
    eyes: eyes::EyeState,
    #[cfg(windows)]
    teaching: Option<teach::Teaching>,
    words: words::WordState,
    played: matches::Played,
    profiles: profiles::ProfileState,
    leftovers: Vec<PathBuf>,
    key_capture: Option<crate::controller::Action>,
    cam: cam::CamState,
}

struct NewClip {
    path: PathBuf,
    game: String,
    tracks: Vec<TrackKind>,
    len: u32,
    marks: Vec<f64>,
    at: cam::CamTime,
    cause: Cause,
}

const SPARE_THUMBS: usize = 32;

pub static START_IN_BACKGROUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn look_for_gsr(ctx: &egui::Context) -> Receiver<GsrInfo> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(encoders::gsr_info());
        ctx.request_repaint();
    });
    rx
}

fn load_user_image(ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
    let img = image::open(path).ok()?;
    let img = if img.width().max(img.height()) > 2560 { img.resize(2560, 2560, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    let ci = media::pixels(&rgba);
    Some(ctx.load_texture(format!("user:{}", path.display()), ci, egui::TextureOptions::LINEAR))
}

fn paint_cover(p: &egui::Painter, tex: &TextureHandle, rect: Rect, tint: Color32) {
    let ts = tex.resolution_vec2();
    let scale = (rect.width() / ts.x).max(rect.height() / ts.y);
    let shown = Vec2::new(rect.width() / (ts.x * scale), rect.height() / (ts.y * scale));
    let uv = Rect::from_center_size(Pos2::new(0.5, 0.5), shown);
    p.image(tex.id(), rect, uv, tint);
}

fn load_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let img = image::load_from_memory(bytes).map_or_else(|_| image::RgbaImage::new(1, 1), |i| i.to_rgba8());
    let ci = media::pixels(&img);
    ctx.load_texture(name, ci, egui::TextureOptions::LINEAR)
}

pub const KITTY_PNG: &[u8] = include_bytes!("../assets/brand/mimi-kitty.png");
const ANGEL_JPG: &[u8] = include_bytes!("../assets/brand/mimi-angel.jpg");
const BANNER_JPG: &[u8] = include_bytes!("../assets/brand/banner.jpg");
const PROFILE_JPG: &[u8] = include_bytes!("../assets/brand/profile.jpg");

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install(&ctx);
        let (mut cfg, cfg_warning) = Config::load();
        let was_in_group = !std::mem::take(&mut cfg.together.picked_before).is_empty();
        let now_together = was_in_group && !std::mem::replace(&mut cfg.together.enabled, true);
        let updated = crate::updater::outcome();
        let news = updated.as_ref().map(|u| match u {
            Ok(version) => {
                log::info("App", format!("Updated to {version}"));
                let lights = if cfg.point_out_new { "New settings have a blue light, and " } else { "" };
                (format!("MimiClip is now {version}. {lights}Settings › Updates lists what's new"), GREEN())
            }
            Err(why) => {
                log::error("App", "The last update didn't install");
                if cfg.notifications {
                    hotkeys::notify("MimiClip didn't update", why, None);
                }
                ("The update didn't install. Settings › Updates says why".into(), RED())
            }
        });
        let fresh = fresh::Fresh::load(!cfg.welcome_seen);
        let show_welcome = !cfg.welcome_seen;
        #[cfg(debug_assertions)]
        let dev = dev::Dev::new(&mut cfg);
        #[cfg(debug_assertions)]
        let show_welcome = show_welcome && dev.view.is_none();
        let games = crate::game::Watch::start(ctx.clone());
        let (shot_tx, shot_rx) = channel();
        let mut looks = looks::Looks::new(&ctx);
        looks.begin(&ctx, &mut cfg);
        ctx.set_zoom_factor(cfg.ui_scale.clamp(0.6, 2.0));
        crate::recorder::set_debug(cfg.debug_log);

        if cfg_warning.is_some() {
            log::warn("Settings", "Recovered invalid settings from defaults");
        }
        log::info(
            "Settings",
            format!(
                "Auto replay={} | {} fps | {:?} | {} s | {} | {:?}",
                cfg.autostart_buffer,
                cfg.fps,
                cfg.codec,
                cfg.replay_seconds,
                if cfg.replay_in_ram { "RAM" } else { "disk" },
                cfg.quality
            ),
        );
        let brand = Brand {
            kitty: load_texture(&ctx, "kitty", KITTY_PNG),
            angel: load_texture(&ctx, "angel", ANGEL_JPG),
            banner: load_texture(&ctx, "banner", BANNER_JPG),
            profile: load_texture(&ctx, "profile", PROFILE_JPG),
        };

        let (etx, erx) = channel();
        let c2 = ctx.clone();
        std::thread::spawn(move || {
            let _ = etx.send(encoders::detect_cached());
            c2.request_repaint();
        });

        let (ctx_tx, cmd_rx) = channel();
        hotkeys::listen(ctx_tx.clone(), ctx.clone());
        let controller = crate::controller::Controller::start(&cfg.controller, ctx_tx.clone(), ctx.clone());
        let buttons = buttons::ButtonState::new(&games, &controller);
        let portal = hotkeys::register_portal(ctx_tx.clone(), ctx.clone(), &cfg.hotkeys);
        let leftovers = session::leftovers(&cfg.clips_dir);

        let icon_path = config::cache_dir().join("mimiclip.png");
        if !icon_path.exists() {
            let _ = std::fs::create_dir_all(config::cache_dir());
            let _ = std::fs::write(&icon_path, KITTY_PNG);
        }

        crate::editor::clean_temp_files(&cfg.clips_dir);
        phone_ui::clear_copies();
        posting::clear_copies();
        community::clear_copies();
        let community = community::Community::new(&ctx, cfg.account.first_page, None);
        let rec = Recorder::new(ctx.clone());
        let lib = Library::new(cfg.clips_dir.clone(), ctx.clone());
        lib.drop_old_thumbs();
        App {
            terminal: Default::default(),
            streamer: streamer::Streamer::new(&ctx, cfg.streamer.when),
            cfg,
            encoders: vec![],
            enc_rx: Some(erx),
            gsr: GsrInfo::default(),
            gsr_rx: Some(look_for_gsr(&ctx)),
            audio_notice: None,
            #[cfg(windows)]
            audio_announced: HashSet::new(),
            loud: loud::LoudState::new(rec.ears.clone()),
            #[cfg(windows)]
            eyes: eyes::EyeState::new(rec.eyes.clone()),
            #[cfg(windows)]
            teaching: None,
            words: words::WordState::new(rec.ears.clone()),
            rec,
            lib,
            cfg_changed: None,
            game_rules_at: None,
            view: View::Library,
            page: View::Library,
            tab: Tab::All,
            sort: Sort::Newest,
            search: String::new(),
            game_filter: None,
            thumbs: HashMap::new(),
            thumb_missing: HashSet::new(),
            brand,
            editor: None,
            cmd_tx: ctx_tx,
            cmd_rx,
            tray: None,
            away: Away::No,
            portal,
            toasts: cfg_warning
                .iter()
                .map(|w| {
                    eprintln!("MimiClip: {w}");
                    hotkeys::notify("MimiClip settings", w, None);
                    Toast::new(w, RED(), LONG_TOAST)
                })
                .chain(news.map(|(text, color)| Toast::new(text, color, LONG_TOAST)))
                .chain(now_together.then(|| Toast::new(together::TURNED_ON, BLUE(), LONG_TOAST)))
                .chain(looks.fell_over.then(|| Toast::new(looks::FELL_OVER, PINK(), LONG_TOAST)))
                .collect(),
            undo: Default::default(),
            full: false,
            rename: None,
            confirm_trash: None,
            selected: HashSet::new(),
            last_shots: false,
            hover: None,
            viewer: None,
            sel_anchor: None,
            select_all: false,
            settings_page: SettingsPage::General,
            app_audio: vec![],
            quitting: false,
            icon_path,
            buffer_autostarted: false,
            #[cfg(debug_assertions)]
            dev,
            card_h: 190.0,
            dnd: None,
            hero_tex: None,
            bg_tex: None,
            start_hidden: START_IN_BACKGROUND.load(std::sync::atomic::Ordering::Relaxed),
            settings_ui: settings::SettingsUi::after(updated.and_then(Result::err)),
            fresh,
            health: Default::default(),
            window_focused: true,
            motion: Default::default(),
            ctx: cc.egui_ctx.clone(),
            copies: Vec::new(),
            marks: Vec::new(),
            #[cfg(unix)]
            save_req: None,
            #[cfg(unix)]
            meter: Default::default(),
            games,
            shot_tx,
            shot_rx,
            game_icons: HashMap::new(),
            icon_gen: 0,
            icon_retry: None,
            folder_filter: None,
            edit: None,
            welcome: show_welcome.then(|| welcome::Welcome::new(0.0)),
            presence: crate::presence::Presence::new(),
            auto: Default::default(),
            controller,
            pad_capture: None,
            imports: Default::default(),
            mix: mix::MixState::load(),
            evening: evening::Evening::load(),
            memories: memories::Memories::load(),
            sorting: None,
            shrink: Default::default(),
            phone: None,
            posts: posting::PostState::new(),
            calm: Default::default(),
            batch: Default::default(),
            session: Default::default(),
            buttons,
            setups: Default::default(),
            looks,
            accounts: account::AccountState::load(),
            feedback: feedback::FeedbackState::default(),
            community,
            together: Default::default(),
            moments: Default::default(),
            played: Default::default(),
            profiles: Default::default(),
            leftovers,
            key_capture: None,
            cam: Default::default(),
            pending_open: None,
            startup_jobs_done: false,
            created: Instant::now(),
        }
    }

    fn drag_out(&mut self, files: &[PathBuf], thumb: Option<PathBuf>) {
        let Some(d) = &mut self.dnd else { return };
        let icon = thumb.as_deref().and_then(dnd::drag_icon);
        if let Err(e) = d.start(files, icon.as_ref()) {
            self.toast(e, PINK());
        }
    }

    fn save_captions(&mut self, clip: &Path, captions: &crate::captions::Captions) {
        if let Err(e) = captions.write(clip) {
            self.toast(format!("The captions couldn't be saved: {e}"), PINK());
        }
        self.lib.update_meta(clip, |m| m.captions = captions.is_seen());
    }

    fn shutdown(&mut self) {
        self.tray = None;
        if let Some((clip, captions)) = self.editor.as_ref().and_then(|e| Some((e.clip.path.clone(), e.unsaved_captions()?))) {
            self.save_captions(&clip, &captions);
        }
        self.session = Default::default();
        self.together = Default::default();
        self.rec.stop_and_wait();
        self.finish_saves();
        self.finish_shrinking();
        self.finish_sorting();
        self.lib.save_changes();
        self.close_theme_editor();
        self.looks.settled();
        self.cfg.save();
        log::info("App", "Session closed");
        log::flush();
        #[cfg(unix)]
        let _ = std::fs::remove_file(hotkeys::socket_path());
    }

    fn test_encoders_again(&mut self) {
        log::info("Encoder", "Manual hardware re-test requested");
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(encoders::detect());
            ctx.request_repaint();
        });
        self.enc_rx = Some(rx);
    }

    fn save_settings_soon(&mut self, ctx: &egui::Context) {
        let Some(changed) = self.cfg_changed else { return };
        let left = SETTLED.saturating_sub(changed.elapsed());
        if left.is_zero() {
            self.cfg_changed = None;
            self.cfg.save();
        } else {
            ctx.request_repaint_after(left);
        }
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        let hidden = ctx.input(|i| i.viewport().minimized == Some(true) || !i.focused);
        if hidden {
            self.shutdown();
            std::process::exit(0);
        }
    }

    fn toast(&mut self, text: impl Into<String>, color: Color32) {
        self.toasts.push(Toast::new(text, color, TOAST));
    }

    fn engine_ready(&self) -> bool {
        match self.cfg.backend {
            Backend::Gsr => self.gsr.installed,
            Backend::Ffmpeg => !self.encoders.is_empty(),
        }
    }

    fn start_buffer(&mut self) {
        if !self.engine_ready() {
            log::warn("Recorder", "Cannot start before encoder detection completes");
            self.toast("The recording engine isn't ready yet – see Settings › Recording.", RED());
            return;
        }
        self.marks.clear();
        self.audio_notice = None;
        self.use_profile_now();
        let cfg = self.recording_cfg();
        #[cfg(unix)]
        self.rec.start(&cfg, &self.encoders, &self.gsr);
        #[cfg(windows)]
        self.rec.start(&cfg, &self.encoders);
        if let RecState::Failed(e) = &self.rec.state {
            let e = e.clone();
            if crate::recorder::debug() {
                eprintln!("[recorder] could not start: {e}");
            }
            self.toast(e, RED());
        }
    }

    fn toggle_buffer(&mut self) {
        self.reset_crashes();
        if self.rec.is_running() {
            self.stop_session();
            self.rec.stop();
            self.toast("Replay buffer stopped", DIM());
            self.buffer_toggled_by_hand(false);
        } else {
            self.start_buffer();
            self.buffer_toggled_by_hand(true);
        }
    }

    fn save_clip(&mut self, secs: Option<u32>) {
        if let Some(len) = self.queue_save(secs, Cause::Me) {
            self.tell_friends(len);
        }
    }

    fn queue_save(&mut self, secs: Option<u32>, cause: Cause) -> Option<u32> {
        if !self.rec.is_running() {
            log::warn("Clip", "Save skipped while replay inactive");
            self.toast("Start the replay buffer first", PINK());
            return None;
        }
        let whole = self.replay_secs();
        let secs = secs.filter(|s| *s < whole);
        let len = secs.unwrap_or(whole);
        if !self.has_room_for(self.save_estimate(len), "this clip") {
            return None;
        }
        let said = match &cause {
            Cause::Friend(f) => format!("{} saved a clip, saving yours too…", hide::name(f)),
            Cause::Moment(title) => format!("{title}! Saving the last {len} s…"),
            Cause::Me => format!("Saving the last {len} s…"),
        };
        #[cfg(unix)]
        let accepted = self.rec.save(secs);
        #[cfg(windows)]
        let accepted = self.rec.save(crate::recorder::SaveRequest {
            game: self.games.for_clip(),
            tracks: self.rec.tracks.clone(),
            seconds: len,
            marks: self.clip_marks(Instant::now(), len),
            started: None,
            cause,
        });
        if accepted {
            self.together.last_save = Some(Instant::now());
            log::info("Clip", format!("Replay save queued | {len} s"));
            #[cfg(unix)]
            {
                self.save_req = Some((Instant::now(), len, cause));
            }
            self.toast(said, BLUE());
        }
        accepted.then_some(len)
    }

    fn mark_moment(&mut self) {
        if !self.rec.is_running() {
            self.toast("Start the replay buffer first", PINK());
            return;
        }
        self.add_mark(Instant::now());
        self.toast("Moment marked", WHITE());
        self.announce("Moment marked", "It shows up on the timeline when you save the clip", true);
    }

    fn add_mark(&mut self, at: Instant) {
        self.mark_session(at);
        let keep = Duration::from_secs(u64::from(self.replay_secs()) + 5);
        self.marks.retain(|t| t.elapsed() < keep);
        self.marks.push(at);
    }

    fn clip_marks(&self, asked: Instant, len: u32) -> Vec<f64> {
        self.marks.iter().filter_map(|m| asked.checked_duration_since(*m)).map(|d| d.as_secs_f64()).filter(|d| *d <= len as f64).collect()
    }

    fn store_clip(&self, path: &Path, game: &str, suffix: &str) -> Option<(PathBuf, u64)> {
        let clean = crate::game::sanitize(game);
        let dir = if self.cfg.organize_by_game { self.cfg.clips_dir.join(&clean) } else { self.cfg.clips_dir.clone() };
        let _ = std::fs::create_dir_all(&dir);
        let ext = path.extension().map_or_else(|| "mp4".into(), |e| e.to_string_lossy().into_owned());
        let stamp = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H-%M-%S").to_string();
        let dest = crate::library::unique_path(&dir, &format!("{clean} {stamp}{suffix}"), &ext);
        let moved = std::fs::rename(path, &dest).is_ok() || (std::fs::copy(path, &dest).is_ok() && std::fs::remove_file(path).is_ok());
        let kept = if moved { dest } else { path.to_path_buf() };
        let size = std::fs::metadata(&kept).ok()?.len();
        Some((kept, size))
    }

    fn on_saved(&mut self, new: NewClip) {
        let NewClip { path, game, tracks, len, marks, at, cause } = new;
        if !path.exists() {
            return;
        }
        #[cfg(unix)]
        self.rec.mark_handled(&path);
        let Some((final_path, size)) = self.store_clip(&path, &game, "") else { return };
        log::info("Clip", format!("Clip saved | {} | {} tracks", human_size(size), tracks.len()));
        let moments = &self.cfg.moments;
        let (folder, title, post, sound) = match cause {
            Cause::Me => ("", "", true, true),
            Cause::Friend(_) => (self.cfg.together.folder.trim(), "", self.cfg.together.auto_post, true),
            Cause::Moment(ref title) => {
                (moments.folder.trim(), if moments.name_clips { &title[..] } else { "" }, moments.auto_post, moments.sound)
            }
        };
        let (folder, title) = (Some(folder.to_string()).filter(|f| !f.is_empty()), title.to_string());
        if let Some(f) = folder.as_ref().filter(|f| !self.cfg.folders.contains(f)) {
            self.cfg.folders.push(f.clone());
            self.cfg.save();
        }
        let folders = folder.into_iter().collect();
        let with = if self.cfg.together.ask { self.here_with_me() } else { vec![] };
        self.lib.add_new(&final_path, ClipMeta { title, game: game.clone(), tracks, marks, folders, with, ..Default::default() });
        self.note_match(&final_path, len.into());
        if post {
            self.auto_post(&final_path);
        }
        self.cut_cam_for(&final_path, at);
        self.save_buttons_for(&final_path, at);
        self.toast(format!("Clip saved · {game} · {}", human_size(size)), GREEN());
        self.announce("Clip saved", &format!("{game} · last {len} s · {}", human_size(size)), false);
        if self.cfg.save_sound && sound {
            settings::play_save_sound(&self.cfg);
        }
        self.run_cleanup();
        self.refresh_disk(true);
        if self.cfg.open_editor_after_save && cause == Cause::Me && self.view != View::Editor {
            self.pending_open = Some(final_path);
        }
    }

    fn finish(&self) -> crate::editor::Finish {
        let Some(clip) = self.editor.as_ref().map(|e| &e.clip.path) else { return Default::default() };
        let waiting = self.post_waits();
        crate::editor::Finish {
            post: self.account().map(|_| if waiting { "Use in your post" } else { "Post" }),
            back: if waiting { "‹  Your post" } else { "‹  Clips" },
            saving: self.saving_edit(clip),
        }
    }

    fn open_editor(&mut self, clip: &Clip, ctx: &egui::Context) {
        let Some(probe) = self.probe_of(clip) else { return };
        log::info("Editor", "Opened clip for editing");
        self.editor = Some(Editor::new(clip.clone(), probe, &self.cfg, ctx));
        self.view = View::Editor;
        self.community.drop_draft();
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.poll_streamer();
        while let Ok(r) = self.shot_rx.try_recv() {
            self.screenshot_done(r);
        }
        self.poll_account();
        self.poll_community();
        self.poll_together();
        self.poll_mix();
        self.poll_shrink();
        self.poll_evening();
        let waits = self.has_held_posts() || self.posts.has_kept() || self.shrink.is_waiting();
        self.games.set_active(self.rec.is_running() || self.games_only() || waits || self.might_post());
        self.calm.look(waits, self.games.game_now().is_some());
        if waits {
            ctx.request_repaint_after(Duration::from_secs(5));
        }
        if self.game_rules_at.is_none_or(|at| at.elapsed().as_secs() >= 3) {
            self.sync_game_rules();
        }
        let making = matches!(self.view, View::Angles | View::Montage);
        let activity = if making || (self.view == View::Editor && self.editor.is_some()) {
            crate::presence::Activity::Editing
        } else if self.rec.is_running() {
            crate::presence::Activity::Recording(self.games.clipping())
        } else {
            crate::presence::Activity::Browsing
        };
        self.presence.set(self.cfg.discord_status.then_some(activity));
        if !self.startup_jobs_done && self.created.elapsed().as_secs() >= 15 {
            self.startup_jobs_done = true;
            let leftovers = std::mem::take(&mut self.leftovers);
            self.recover_sessions(leftovers);
            self.run_cleanup();
            self.maybe_auto_update_check(ctx);
        } else if !self.startup_jobs_done {
            ctx.request_repaint_after(std::time::Duration::from_secs(16));
        }
        if let Some(p) = self.pending_open.clone() {
            match self.lib.clips.iter().find(|c| c.path == p) {
                Some(c) if c.meta.probe.is_some() => {
                    let c = c.clone();
                    self.pending_open = None;
                    self.open_editor(&c, ctx);
                }
                Some(_) => ctx.request_repaint_after(std::time::Duration::from_millis(300)),
                None => self.pending_open = None,
            }
        }
        if let Some(rx) = &self.enc_rx
            && let Ok(list) = rx.try_recv()
        {
            log::info("Encoder", format!("{} working encoder and codec combinations", list.len()));
            if list.is_empty() {
                log::error("Encoder", "No working encoders found");
            }
            for enc in &list {
                log::detail("Encoder", format!("Available  {}", enc.label()));
            }
            self.encoders = list;
            self.enc_rx = None;
        }
        if let Some(rx) = &self.gsr_rx
            && let Ok(info) = rx.try_recv()
        {
            self.gsr = info;
            self.gsr_rx = None;
        }
        let engine_known = match self.cfg.backend {
            Backend::Gsr => self.gsr_rx.is_none(),
            Backend::Ffmpeg => self.enc_rx.is_none(),
        };
        if !self.buffer_autostarted && engine_known {
            self.buffer_autostarted = true;
            if self.cfg.autostart_buffer && !self.games_only() && self.engine_ready() {
                self.start_buffer();
            }
        }
        self.poll_ears();
        #[cfg(windows)]
        self.poll_eyes();
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                HotCmd::Save => self.save_clip(None),
                HotCmd::SaveShort => self.save_clip(Some(self.short_secs())),
                HotCmd::Mark => self.mark_moment(),
                HotCmd::Screenshot => self.take_screenshot(ctx),
                HotCmd::Toggle => self.toggle_buffer(),
                HotCmd::Session => self.toggle_session(),
                HotCmd::Show(token) => {
                    self.away = Away::No;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    let raised = self.dnd.as_mut().is_some_and(|d| d.activate(token));
                    if !raised {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                }
                HotCmd::Quit => self.quit(ctx),
            }
        }
        self.sync_tray(ctx);
        let was = self.rec.state.clone();
        self.rec.poll();
        if let (RecState::Running { .. }, RecState::Failed(e)) = (&was, &self.rec.state) {
            let e = e.clone();
            if crate::recorder::debug() {
                eprintln!("[recorder] failed: {e}");
            }
            self.recorder_crashed(ctx, e.lines().last().unwrap_or(""));
        }
        self.poll_restart(ctx);
        self.auto_record(ctx);
        self.sync_profile(ctx);
        self.finish_saves();
        self.poll_moments(ctx);
        self.poll_session(ctx);
        self.poll_pad_capture(ctx);
        self.poll_key_capture(ctx);
        self.poll_import(ctx);
        self.poll_batch();
        self.poll_posts();
        self.sync_cam();
        self.sync_buttons();
        self.poll_copies();
        self.poll_undo();
        self.refresh_disk(false);
        crate::hdr::set_brightness(self.cfg.hdr.brightness);
        #[cfg(windows)]
        self.follow_hdr();
        if self.lib.poll() {
            ctx.request_repaint_after(crate::library::SAVE_EVERY);
        }
        self.save_settings_soon(ctx);
        self.poll_update_check();
        self.toasts.retain(|t| t.at.elapsed().as_secs_f32() < t.stays);
    }

    fn sync_tray(&mut self, ctx: &egui::Context) {
        let wanted = self.cfg.close_to_background && !self.quitting && !cfg!(test);
        if wanted != self.tray.is_some() {
            self.tray = wanted.then(|| Tray::start(self.cmd_tx.clone(), ctx.clone()));
        }
        let Some(tray) = &self.tray else { return };
        tray.say(match self.rec.is_running() {
            true => tray::State::On,
            false if self.games_only() => tray::State::Waiting,
            false => tray::State::Off,
        });
        match self.away {
            Away::Minimized if self.can_hide() && ctx.input(|i| i.viewport().minimized == Some(true)) => self.put_away(ctx),
            Away::InTray if !self.can_hide() => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                self.put_away(ctx);
            }
            _ => {}
        }
    }

    fn can_hide(&self) -> bool {
        tray::hides_windows() && self.tray.as_ref().is_some_and(Tray::there)
    }

    fn put_away(&mut self, ctx: &egui::Context) {
        if self.can_hide() {
            self.away = Away::InTray;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        } else {
            self.away = Away::Minimized;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    fn close_window(&mut self, ctx: &egui::Context) {
        let tray = self.tray.as_ref().is_some_and(Tray::there);
        if !tray && !self.rec.is_running() && !self.games_only() {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        self.put_away(ctx);
        self.hush(self.view);
        if !self.cfg.notifications || (tray && self.cfg.tray_told) {
            return;
        }
        let goes_on = if self.rec.is_running() { "The replay buffer keeps running." } else { "Recording starts when you open a game." };
        let (title, body) = if tray {
            self.cfg.tray_told = true;
            self.cfg_changed = Some(Instant::now());
            let goes_on = if self.rec.is_running() || self.games_only() { goes_on } else { "It's still open." };
            ("MimiClip is in the tray", format!("{goes_on} Click its icon by the clock to open it, or right-click the icon to quit."))
        } else {
            ("MimiClip keeps running", format!("{goes_on} To close it completely, use Quit in the sidebar."))
        };
        hotkeys::notify(title, &body, Some(&self.icon_path));
    }

    fn finish_saves(&mut self) {
        while let Ok(ev) = self.rec.rx.try_recv() {
            match ev {
                #[cfg(unix)]
                RecEvent::Saved(p) => {
                    let (asked, len, cause) = self.save_req.take().unwrap_or((Instant::now(), self.replay_secs(), Cause::Me));
                    let at = cam::CamTime::Asked(crate::webcam::now() - asked.elapsed().as_secs_f64());
                    let (game, tracks, marks) = (self.games.for_clip(), self.rec.tracks.clone(), self.clip_marks(asked, len));
                    self.on_saved(NewClip { path: p, game, tracks, len, marks, at, cause });
                }
                #[cfg(windows)]
                RecEvent::Saved(p, req) => {
                    let at = req.started.map_or_else(|| cam::CamTime::Asked(crate::webcam::now()), cam::CamTime::Started);
                    self.on_saved(NewClip {
                        path: p,
                        game: req.game,
                        tracks: req.tracks,
                        len: req.seconds,
                        marks: req.marks,
                        at,
                        cause: req.cause,
                    });
                }
                #[cfg(windows)]
                RecEvent::Resized => {
                    let (w, h) = self.rec.size().unwrap_or_default();
                    let limit = self.cfg.gpu_limit;
                    self.toast(format!("Recording at {w}×{h} now, to keep your graphics card under {limit} %"), BLUE());
                }
                #[cfg(windows)]
                RecEvent::Notice { title, body } => {
                    log::warn("Audio", "A source can't be recorded on its own track, so a notice was shown");
                    self.toast(format!("{title} · see Settings › Audio"), PINK());
                    if self.audio_announced.insert(title.clone()) {
                        self.announce(&title, &body, false);
                    }
                    self.audio_notice = Some((title, body));
                }
                RecEvent::Recorded(part) => self.on_recorded(part),
                RecEvent::SessionError(e) => self.session_failed(e),
                RecEvent::Error(e) => {
                    log::error("Clip", log::failure(&e));
                    if crate::recorder::debug() {
                        eprintln!("[recorder] {e}");
                    }
                    self.toast(e, RED());
                }
            }
        }
    }

    fn thumb(&mut self, ctx: &egui::Context, clip: &Clip, budget: &mut u32) -> Option<TextureHandle> {
        let tp = clip.thumb_path();
        let now = ctx.cumulative_frame_nr();
        if let Some((t, seen)) = self.thumbs.get_mut(&tp) {
            *seen = now;
            return Some(t.clone());
        }
        if *budget == 0 || self.thumb_missing.contains(&tp) {
            return None;
        }
        let bytes = std::fs::read(&tp).ok()?;
        *budget -= 1;
        match image::load_from_memory(&bytes) {
            Ok(img) => {
                let img = img.to_rgba8();
                let ci = media::pixels(&img);
                let t = ctx.load_texture(tp.to_string_lossy(), ci, egui::TextureOptions::LINEAR);
                self.thumbs.insert(tp, (t.clone(), now));
                Some(t)
            }
            Err(_) => {
                self.thumb_missing.insert(tp);
                None
            }
        }
    }

    fn drop_unseen_thumbs(&mut self, visible: usize) {
        if self.thumbs.len() > visible + 2 * SPARE_THUMBS {
            let mut seen: Vec<u64> = self.thumbs.values().map(|(_, seen)| *seen).collect();
            seen.sort_unstable_by(|a, b| b.cmp(a));
            let oldest = seen[visible + SPARE_THUMBS];
            self.thumbs.retain(|_, (_, seen)| *seen > oldest);
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        #[cfg(all(windows, debug_assertions))]
        if let Some(pace) = &mut self.dev.pace {
            pace.push(raw, ctx.input(|i| i.time));
        }
        if self.dnd.as_mut().is_some_and(super::dnd::DragOut::take_release) {
            let pos = ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
            raw.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            });
            raw.events.push(egui::Event::PointerGone);
        }
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let dnd = self.dnd.get_or_insert_with(|| DragOut::new(frame));
        #[cfg(unix)]
        dnd.pump(ctx);
        #[cfg(windows)]
        dnd.pump(ctx, frame);
        if dnd.take_ended() == Some(DragEnd::Dropped) {
            self.toast("Clip dropped", GREEN());
        }
        #[cfg(windows)]
        if self.full {
            crate::full::stay_a_window(frame);
        }
        self.poll(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        self.dev_full(ui.ctx());
        #[cfg(all(windows, debug_assertions))]
        if let Some(pace) = &mut self.dev.pace {
            let editor = self.dev.view.as_ref().is_some_and(|v| v.starts_with("editor")) || self.editor.is_some();
            pace.frame(ui.ctx(), _frame.info().cpu_usage, self.editor.as_ref().map(Editor::dev_state), editor);
        }
        let ctx = ui.ctx().clone();
        if self.away == Away::InTray {
            self.window_focused = false;
            self.streamer.cover();
            self.looks_asleep();
            self.terminal_window(&ctx);
            return;
        }
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            self.streamer.cover();
        }
        self.window_focused = ctx.input(|i| i.focused && i.viewport().minimized != Some(true));
        if self.window_focused {
            self.away = Away::No;
            #[cfg(windows)]
            crate::process::wanted("ffmpeg");
        }
        let (now, touched) = ctx.input(|i| (i.time, !i.events.is_empty()));
        self.motion.tick(now, self.window_focused, touched);
        self.poll_looks(&ctx);

        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.cfg.close_to_background {
            self.close_window(&ctx);
        }

        let skin = crate::themes::now();
        let (page, side) = (skin.dresses(Part::Window), skin.dresses(Part::Sidebar));
        if page || side {
            let (p, whole) = (ui.painter(), ctx.content_rect());
            p.rect_filled(whole, 0.0, BG0());
            theme::Coat::new(Part::Window, State::Plain, Color32::TRANSPARENT, Stroke::NONE, 0).paint(p, whole);
        }
        egui::Panel::left("sidebar")
            .exact_size(240.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(if side { Color32::TRANSPARENT } else { BG1() }).inner_margin(egui::Margin {
                left: 14,
                right: 14,
                top: 0,
                bottom: 14,
            }))
            .show(ui, |ui| {
                let r = Rect::from_min_max(ui.max_rect().min - Vec2::new(14.0, 0.0), ui.max_rect().max + Vec2::new(14.0, 14.0));
                if side {
                    let mut coat = theme::Coat::new(Part::Sidebar, State::Plain, BG1(), Stroke::NONE, 0);
                    let edge = std::mem::take(&mut coat.edge);
                    coat.paint(ui.painter(), r);
                    ui.painter().vline(r.right() - edge.width / 2.0, r.y_range(), edge);
                }
                self.decorate(ui, r, 0.07, 11);
                self.sidebar(ui);
            });

        self.ensure_user_images(&ctx);
        egui::CentralPanel::no_frame()
            .frame(
                egui::Frame::new()
                    .fill(if page || side { Color32::TRANSPARENT } else { BG0() })
                    .inner_margin(egui::Margin::symmetric(theme::EDGE as i8, 22)),
            )
            .show(ui, |ui| {
                let r = ui.max_rect().expand2(Vec2::new(theme::EDGE, 22.0));
                if let Some((_, Some(t))) = &self.bg_tex {
                    let p = ui.painter_at(r);
                    paint_cover(&p, t, r, Color32::WHITE.gamma_multiply(self.cfg.bg_opacity.clamp(0.0, 1.0)));
                }
                if matches!(self.view, View::Library | View::Screenshots) {
                    self.decorate(ui, r, 0.06, 29);
                }
                if let Some(h) = &mut self.hover {
                    h.visible = false;
                }
                self.main_view(ui);
                if self.hover.as_ref().is_some_and(|h| !h.visible) {
                    self.hover = None;
                }
            });

        self.overlays(&ctx);
        let left = std::mem::replace(&mut self.page, self.view);
        if left != self.view {
            self.hush(left);
        }
        self.streamer.end_frame();
        self.terminal_window(&ctx);

        if self.start_hidden {
            self.start_hidden = false;
            self.put_away(&ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}

impl App {
    fn decorate(&self, ui: &egui::Ui, rect: Rect, strength: f32, seed: u32) {
        if !self.cfg.decorations {
            return;
        }
        let skin = crate::themes::now();
        let animate = self.cfg.animations && crate::themes::has_motion(&skin.deco);
        let o = crate::themes::DecoOpts { time: self.motion.time as f32, animate, density: self.cfg.deco_density, strength };
        crate::themes::scatter(&ui.painter_at(rect), rect, &skin.deco, &o, seed);
        if animate && self.motion.on {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
        }
    }

    fn ensure_user_images(&mut self, ctx: &egui::Context) {
        for (want, slot) in [(&self.cfg.hero_image, &mut self.hero_tex), (&self.cfg.bg_image, &mut self.bg_tex)] {
            if slot.as_ref().map(|(p, _)| p) != want.as_ref() {
                *slot = want.as_ref().map(|p| (p.clone(), load_user_image(ctx, p)));
            }
        }
    }

    fn main_view(&mut self, ui: &mut egui::Ui) {
        match self.view {
            View::Library | View::Screenshots => {
                let shots = self.view == View::Screenshots;
                if shots != self.last_shots {
                    self.last_shots = shots;
                    self.selected.clear();
                    if shots && self.tab == Tab::Exports {
                        self.tab = Tab::All;
                    }
                }
                self.library_view(ui);
            }
            View::Editor => {
                let finish = self.finish();
                let (mut back, mut post, mut save, mut angles) = (true, false, false, None);
                let (mut msgs, mut captions) = (vec![], None);
                if let Some(ed) = &mut self.editor {
                    let out = ed.ui(ui, &self.encoders, &mut self.cfg, self.dnd.as_mut(), finish);
                    (back, post, save) = (out.back, out.post, out.save);
                    angles = out.angles.then(|| ed.clip.path.clone());
                    msgs = out.toasts;
                    if let Some((path, title)) = out.renamed {
                        self.lib.update_meta(&path, |m| m.title = title);
                    }
                    if let Some(fav) = out.favorite {
                        let p = ed.clip.path.clone();
                        self.lib.update_meta(&p, |m| m.favorite = fav);
                    }
                    if let Some(layer) = out.webcam {
                        let p = ed.clip.path.clone();
                        self.lib.update_meta(&p, |m| m.webcam = Some(layer));
                    }
                    if let Some(look) = out.presses {
                        let p = ed.clip.path.clone();
                        self.lib.update_meta(&p, |m| m.presses = Some(look));
                    }
                    captions = out.captions.map(|c| (ed.clip.path.clone(), c));
                    if let Some(p) = &out.exported {
                        self.lib.show_file(p);
                        if self.cfg.reveal_after_export {
                            reveal(p);
                        }
                    }
                }
                for (t, c) in msgs {
                    self.toast(t, c);
                }
                if let Some((clip, captions)) = captions {
                    self.save_captions(&clip, &captions);
                }
                if save {
                    self.save_edit();
                }
                if let Some(clip) = angles {
                    self.open_angles(&[clip]);
                }
                if post {
                    self.post_edit();
                } else if back && !self.back_to_post() {
                    self.editor = None;
                    self.view = View::Library;
                }
            }
            View::Sorting => self.sort_view(ui),
            View::Angles => self.angles_view(ui),
            View::Montage => self.montage_view(ui),
            #[cfg(windows)]
            View::Teaching => self.teach_view(ui),
            View::Community => self.community_view(ui),
            View::Settings => self.settings_view(ui),
        }
    }

    fn overlays(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        if self.cfg.flag_ribbon && crate::themes::now().band && !self.full {
            let ribbon = Rect::from_min_size(screen.min, Vec2::new(screen.width(), 7.0));
            theme::ribbon_bands(
                &ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("ribbon"))),
                ribbon,
                CornerRadius::ZERO,
            );
        }

        self.looks_overlays(ctx);
        self.viewer_overlay(ctx);
        self.dialogs(ctx);
        self.phone_dialog(ctx);
        self.post_dialog(ctx);
        self.batch_dialog(ctx);
        self.mix_dialogs(ctx);
        self.games_dialogs(ctx);
        self.community_dialogs(ctx);
        self.feedback_dialog(ctx);
        self.welcome_overlay(ctx);
        crate::full::follow(ctx, &mut self.full);
        self.draw_toasts(ctx);
        #[cfg(debug_assertions)]
        self.dev_hooks(ctx);

        if self.rec.save_pending() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        } else if self.rec.is_running() {
            let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
            ctx.request_repaint_after(std::time::Duration::from_millis(if focused { 1000 } else { 3000 }));
        }
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

impl App {
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        self.sidebar_profile(ui);
        ui.add_space(6.0);
        let roomy = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 4.0);

        let n_clips = self.lib.clips.iter().filter(|c| !c.is_shot && !c.is_export).count();
        let n_shots = self.lib.clips.iter().filter(|c| c.is_shot).count();
        for (view, label, icon, sub, count) in [
            (View::Library, "Clips", Icon::Grid, false, Some(n_clips)),
            (View::Screenshots, "Screenshots", Icon::Picture, true, Some(n_shots)),
            (View::Editor, "Editor", Icon::Scissors, false, None),
            (View::Angles, "All angles", Icon::Split, false, None),
            (View::Montage, "Montage", Icon::Film, false, None),
            (View::Community, "Community", Icon::People, false, Some(self.community_count()).filter(|n| *n > 0)),
            (View::Settings, "Settings", Icon::Gear, false, None),
        ] {
            let there = match view {
                View::Editor => self.editor.is_some(),
                View::Angles => self.mix.has_angles(),
                View::Montage => self.mix.has_montage() && self.cfg.mix.montages,
                View::Community => self.community_on(),
                _ => true,
            };
            if !there {
                continue;
            }
            let here = match self.view {
                View::Sorting => view == View::Library,
                #[cfg(windows)]
                View::Teaching => view == View::Settings,
                now => now == view,
            };
            let row = nav_item(ui, icon, label, here, sub, count);
            if view == View::Settings && self.view != view && self.cfg.point_out_new && self.fresh.calls() {
                theme::light(ui, row.rect.right_center() - Vec2::new(16.0, 0.0), self.cfg.animations);
            }
            if row.clicked() {
                log::detail("UI", format!("Opened {label}"));
                self.view = view;
            }
        }

        if self.cfg.log_in_sidebar {
            let showing_logs = self.terminal.hold().open;
            if nav_item(ui, Icon::Terminal, "Log terminal", showing_logs, false, None).clicked() {
                self.open_terminal(ui.ctx());
            }
        }
        ui.spacing_mut().item_spacing.y = roomy;
        ui.add_space(10.0);
        let games = self.lib.games(self.last_shots);
        let home = self.home_view();
        let ctx = ui.ctx().clone();
        let icons: Vec<Option<TextureHandle>> = games.iter().map(|(g, _)| self.game_icon(&ctx, g)).collect();
        let footer = 26.0;
        egui::ScrollArea::vertical()
            .max_height((ui.available_height() - self.card_h - footer - 24.0).max(60.0))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                self.sidebar_folders(ui);
                ui.add_space(12.0);
                theme::section_title(ui, "Games");
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                let total: usize = games.iter().map(|g| g.1).sum();
                if game_item(ui, "All games", total, self.game_filter.is_none(), None) {
                    self.game_filter = None;
                    self.view = home;
                }
                for ((g, n), icon) in games.iter().zip(&icons) {
                    let sel = self.game_filter.as_deref() == Some(g.as_str());
                    if game_item(ui, g, *n, sel, icon.as_ref()) {
                        self.game_filter = Some(g.clone());
                        self.tab = Tab::All;
                        self.view = home;
                    }
                }
            });

        let gap = ui.available_height() - self.card_h - footer;
        if gap > 0.0 {
            ui.add_space(gap);
        }
        let top = ui.cursor().top();
        self.recorder_card(ui);
        self.card_h = ui.cursor().top() - top;
        ui.horizontal(|ui| {
            ui.label(RichText::new(human_size(self.lib.total_size())).font(font(11.5)).color(FAINT()))
                .on_hover_text("How much space your saved clips take up. The replay buffer isn't part of it.");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::quiet_button(ui, RichText::new("Quit").font(font_semi(12.0))).clicked() {
                    self.quitting = true;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if self.cfg.feedback_button && theme::quiet_button(ui, RichText::new("Feedback").font(font_semi(12.0))).clicked() {
                    self.open_feedback();
                }
            });
        });
    }

    fn recorder_card(&mut self, ui: &mut egui::Ui) {
        let running = self.rec.is_running();
        let lively = self.cfg.decorations && self.cfg.animations;
        let frame = egui::Frame::new()
            .fill(BG2())
            .stroke(Stroke::new(1.0, if running { PINK().gamma_multiply(0.5) } else { LINE() }))
            .inner_margin(egui::Margin::same(12));
        theme::boxed(ui, Part::Box, R_LG, frame, |ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    if running && lively {
                        let pulse = (((self.motion.time * 2.2).sin() + 1.0) / 2.0) as f32;
                        ui.painter().circle_filled(r.center(), 4.0 + pulse * 3.0, PINK().gamma_multiply(0.25));
                        if self.motion.on {
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
                        }
                    }
                    ui.painter().circle_filled(r.center(), 4.0, if running { PINK() } else { FAINT() });
                    let label = match &self.rec.state {
                        RecState::Running { .. } => "Replay buffer on",
                        RecState::Idle if self.games_only() && self.engine_ready() => "Waiting for a game",
                        RecState::Idle => "Replay buffer off",
                        RecState::Failed(_) => "Recorder stopped",
                    };
                    ui.label(RichText::new(label).font(font_semi(13.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut on = running;
                        let tip = if running { "Stop the replay buffer" } else { "Start the replay buffer" };
                        if theme::switch(ui, &mut on, "").on_hover_text(tip).clicked() {
                            self.toggle_buffer();
                        }
                    });
                });
                let sub = match &self.rec.state {
                    RecState::Running { since } => {
                        format!("{} · {}", kept(since.elapsed().as_secs(), self.replay_secs()), self.recording_shape())
                    }
                    RecState::Failed(_) => "Check Settings › Recording".into(),
                    RecState::Idle if !self.engine_ready() && (self.gsr_rx.is_some() || self.enc_rx.is_some()) => {
                        "Checking your system…".into()
                    }
                    RecState::Idle if !self.engine_ready() => "Check Settings › Recording".into(),
                    RecState::Idle if self.games_only() => match &self.auto.held {
                        Some(g) => format!("Paused until {g} closes"),
                        None => "Records while a game runs".into(),
                    },
                    RecState::Idle => format!("Keeps the last {} seconds", self.cfg.replay_seconds),
                };
                let line = ui.label(RichText::new(sub).font(font(11.5)).color(DIM()));
                if let RecState::Running { since } = &self.rec.state {
                    line.on_hover_text(format!(
                        "On for {}. The oldest second is thrown away every second, so the buffer never holds more than {} s.",
                        media::clock(since.elapsed().as_secs_f64()),
                        self.replay_secs()
                    ));
                }
                self.now_playing(ui);
                ui.add_space(6.0);
                let (txt, color) = if running { ("Save clip", BLUE()) } else { ("Start buffer", WHITE()) };
                if theme::wide_button(ui, txt, color, true).clicked() {
                    if running {
                        self.save_clip(None);
                    } else {
                        self.toggle_buffer();
                    }
                }
                self.session_button(ui);
                if let Some(key) = self.save_key() {
                    ui.label(RichText::new(format!("{key} saves a clip")).font(font(11.5)).color(DIM()));
                } else {
                    let link = egui::Label::new(RichText::new("Set a key to save clips").font(font(11.5)).color(BLUE()));
                    if ui.add(link.sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.open_setting(ui.ctx(), SettingsPage::Hotkeys, "Global shortcuts");
                    }
                }
            });
        });
    }

    fn save_key(&self) -> Option<String> {
        let p = self.portal.hold();
        let named = |d: &str| d.starts_with("Save clip") || d == crate::controller::Action::Save.label();
        p.bound.iter().find(|(d, key)| named(d) && !key.is_empty()).map(|(_, key)| key.clone())
    }

    fn save_hint(&self) -> String {
        self.save_key().map_or_else(|| "No save key set · Settings › Hotkeys".into(), |key| format!("{key} saves a clip"))
    }
}

fn kept(up: u64, keep: u32) -> String {
    if up < u64::from(keep) { format!("{up} of {keep} s kept") } else { format!("Last {keep} s kept") }
}

fn nav_item(ui: &mut egui::Ui, icon: Icon, label: &str, selected: bool, sub: bool, count: Option<usize>) -> egui::Response {
    let full = ui.available_width();
    let indent = if sub { 18.0 } else { 0.0 };
    let (row, _) = ui.allocate_exact_size(Vec2::new(full, if sub { 34.0 } else { 38.0 }), Sense::hover());
    let rect = Rect::from_min_max(row.min + Vec2::new(indent, 0.0), row.max);
    let resp = ui.interact(rect, ui.scope_id().with(("nav", label)), Sense::click());
    theme::named(&resp, label);
    let p = ui.painter();
    if sub {
        let x = row.left() + 22.0;
        let st = Stroke::new(1.5, LINE());
        p.line_segment([Pos2::new(x, row.top() - 6.0), Pos2::new(x, row.center().y)], st);
        p.line_segment([Pos2::new(x, row.center().y), Pos2::new(rect.left() + 6.0, row.center().y)], st);
    }
    let coat = nav_coat(selected, resp.hovered(), R_MD);
    coat.paint(p, rect);
    if selected {
        theme::ribbon_bar(p, Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 8.0), Vec2::new(3.0, rect.height() - 16.0)));
    }
    if let Some(n) = count.filter(|n| *n > 0) {
        p.text(rect.right_center() - Vec2::new(12.0, 0.0), egui::Align2::RIGHT_CENTER, n.to_string(), mono(11.5), FAINT());
    }
    let col = coat.ink.unwrap_or(if selected { WHITE() } else { DIM() });
    let (isize, fsize) = if sub { (13.5, 13.5) } else { (15.0, 14.0) };
    icons::paint(p, icon, rect.left_center() + Vec2::new(22.0, 0.0), isize, if selected { coat.ink.unwrap_or(BLUE()) } else { col });
    p.text(rect.left_center() + Vec2::new(40.0, 0.0), egui::Align2::LEFT_CENTER, label, font_semi(fsize), col);
    resp
}

fn nav_coat(selected: bool, hovered: bool, round: u8) -> theme::Coat {
    let (state, fill) = match (selected, hovered) {
        (true, _) => (State::On, BG3()),
        (_, true) => (State::Hot, BG2()),
        _ => (State::Plain, Color32::TRANSPARENT),
    };
    theme::Coat::new(Part::Nav, state, fill, Stroke::NONE, round)
}

fn game_item(ui: &mut egui::Ui, label: &str, n: usize, selected: bool, icon: Option<&TextureHandle>) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    theme::named(&resp, label);
    let p = ui.painter();
    let coat = nav_coat(selected, resp.hovered(), R_SM);
    coat.paint(p, rect);
    let ink = coat.ink.unwrap_or(if selected { WHITE() } else { TEXT() });
    match icon {
        Some(t) => {
            let r = Rect::from_center_size(rect.left_center() + Vec2::new(12.0, 0.0), Vec2::splat(16.0));
            egui::Image::new(t).corner_radius(theme::corner(3)).paint_at(ui, r);
        }
        None => {
            p.circle_filled(rect.left_center() + Vec2::new(12.0, 0.0), 3.0, if selected { PINK() } else { FAINT() });
        }
    }
    let max_w = rect.width() - 60.0;
    let galley = ui.painter().layout(label.to_string(), font(13.0), ink, max_w);
    let galley = if galley.size().x > max_w {
        let mut s: String = label.chars().take(22).collect();
        s.push('…');
        ui.painter().layout_no_wrap(s, font(13.0), ink)
    } else {
        galley
    };
    ui.painter().galley(rect.left_center() + Vec2::new(24.0, -galley.size().y / 2.0), galley, ink);
    ui.painter().text(rect.right_center() - Vec2::new(8.0, 0.0), egui::Align2::RIGHT_CENTER, n.to_string(), mono(11.5), FAINT());
    resp.clicked()
}

impl App {
    fn library_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        match self.cfg.header {
            HeaderSize::Off => {}
            HeaderSize::Small => {
                self.small_header(ui);
                ui.add_space(12.0);
            }
            HeaderSize::Large => {
                self.hero(ui);
                ui.add_space(16.0);
            }
        }
        self.recording_choices(ui);
        #[cfg(windows)]
        self.size_banner(ui);
        self.low_space_banner(ui);
        self.look_back();
        let crowded = self.evening_banner(ui) & self.import_banner(ui);
        if !crowded {
            self.memories_banner(ui);
        }
        self.copy_progress(ui);
        self.post_progress(ui);
        self.batch_progress(ui);

        let shots = self.view == View::Screenshots;
        let mut select_all = std::mem::take(&mut self.select_all);
        ui.horizontal(|ui| {
            let tabs: &[(Tab, &str)] = if shots {
                &[(Tab::All, "All screenshots"), (Tab::Favorites, "Favourites")]
            } else {
                &[(Tab::All, "All clips"), (Tab::Favorites, "Favourites"), (Tab::Exports, "Exports")]
            };
            for &(tab, label) in tabs {
                if theme::choice(ui, label, self.tab == tab).clicked() {
                    self.tab = tab;
                }
            }
            if let Some(g) = &self.game_filter
                && theme::chip(ui, &format!("{g}  ✕"), PINK()).on_hover_text("Clear game filter").clicked()
            {
                self.game_filter = None;
            }
            if self.memories.only
                && theme::chip(ui, &format!("{}  ✕", self.memories.name()), PINK()).on_hover_text("Show all clips again").clicked()
            {
                self.memories.only = false;
            }
            if let Some(f) = self.folder_filter.clone() {
                let color = games::folder_color(&self.cfg.folders, &f);
                if theme::chip(ui, &format!("{f}  ✕"), color).on_hover_text("Clear folder filter").clicked() {
                    self.folder_filter = None;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::ComboBox::from_id_salt("sort")
                    .width(120.0)
                    .selected_text(match self.sort {
                        Sort::Newest => "Newest",
                        Sort::Oldest => "Oldest",
                        Sort::Largest => "Largest",
                        Sort::Longest => "Longest",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.sort, Sort::Newest, "Newest");
                        ui.selectable_value(&mut self.sort, Sort::Oldest, "Oldest");
                        ui.selectable_value(&mut self.sort, Sort::Largest, "Largest");
                        if !shots {
                            ui.selectable_value(&mut self.sort, Sort::Longest, "Longest");
                        }
                    });
                let hint = if shots { "Search screenshots…" } else { "Search clips…" };
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(hint).desired_width(220.0));
                if icons::button(ui, Icon::Refresh, "Rescan clips folder", 30.0, DIM(), BG2()).clicked() {
                    self.lib.rescan();
                    self.thumb_missing.clear();
                }
            });
        });
        ui.add_space(12.0);

        let q = self.search.to_lowercase();
        let all = &self.lib.clips;
        let mut order: Vec<usize> = (0..all.len())
            .filter(|i| all[*i].is_shot == shots)
            .filter(|i| match self.tab {
                Tab::All => !all[*i].is_export,
                Tab::Favorites => all[*i].meta.favorite,
                Tab::Exports => all[*i].is_export,
            })
            .filter(|i| self.game_filter.as_deref().is_none_or(|g| all[*i].game() == g) || self.tab == Tab::Exports)
            .filter(|i| self.folder_filter.as_ref().is_none_or(|f| all[*i].meta.folders.contains(f)))
            .filter(|i| !self.memories.only || self.memories.has(&all[*i].path))
            .filter(|i| {
                let c = &all[*i];
                q.is_empty()
                    || c.title().to_lowercase().contains(&q)
                    || c.game().to_lowercase().contains(&q)
                    || c.meta.folders.iter().any(|f| f.to_lowercase().contains(&q))
            })
            .collect();
        match self.sort {
            Sort::Newest => {}
            Sort::Oldest => order.reverse(),
            Sort::Largest => order.sort_by_key(|i| std::cmp::Reverse(all[*i].size)),
            Sort::Longest => order.sort_by(|a, b| all[*b].duration().total_cmp(&all[*a].duration())),
        }

        if !self.selected.is_empty() {
            let present: HashSet<&PathBuf> = self.lib.clips.iter().map(|c| &c.path).collect();
            self.selected.retain(|p| present.contains(p));
        }
        let typing = ctx.egui_wants_keyboard_input();
        let (ctrl_a, esc, del) = ctx.input(|i| {
            (i.modifiers.command && i.key_pressed(egui::Key::A), i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Delete))
        });
        let ctrl_z = ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z));
        let ctrl_c = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        let mut copy: Option<Vec<PathBuf>> = None;
        let mut discord: Option<Clip> = None;
        let mut to_phone: Option<Clip> = None;
        let mut to_post: Option<Clip> = None;
        let mut to_community: Option<Clip> = None;
        let mut to_mix: Option<(PathBuf, bool)> = None;
        if !typing && self.confirm_trash.is_none() && self.edit.is_none() && self.viewer.is_none() {
            if ctrl_a {
                select_all = true;
            }
            if esc {
                self.selected.clear();
            }
            if del && !self.selected.is_empty() {
                self.ask_trash(self.selected_paths());
            }
            if ctrl_z {
                self.undo_last_trash();
            }
            if ctrl_c && !self.selected.is_empty() {
                copy = Some(self.selected_paths());
            }
        }
        if select_all {
            self.selected.extend(order.iter().map(|i| self.lib.clips[*i].path.clone()));
        }
        if !self.selected.is_empty() {
            self.selection_bar(ui);
            ui.add_space(10.0);
        }

        if order.is_empty() {
            self.empty_state(ui);
            return;
        }
        let modifiers = ctx.input(|i| i.modifiers);
        let selecting = !self.selected.is_empty();
        let mut pick: Option<(usize, bool)> = None;

        let (mut open, mut watch): (Option<Clip>, bool) = (None, false);
        let mut view_shot: Option<(PathBuf, Vec<PathBuf>)> = None;

        let mut drag: Option<Clip> = None;
        let mut trash_now: Option<PathBuf> = None;
        theme::beside_bar(ui, |ui, width| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_viewport(ui, |ui, seen| {
                let grid = Grid::fit(width, self.cfg.card_size.min_width());
                ui.set_height(grid.height(order.len()));
                let visible = grid.visible(seen.y_range(), order.len());
                let start = ui.max_rect().min;
                let mut budget = 4u32;
                let asks = self.can_ask();
                for (at, i) in visible.clone().map(|at| (at, order[at])) {
                    let clip = self.lib.clips[i].clone();
                    let sign = self.angle_sign(&clip).filter(|_| asks);
                    let tex = self.thumb(&ctx, &clip, &mut budget);
                    let icon = if clip.is_export { None } else { self.game_icon(&ctx, clip.game()) };
                    let sel = (selecting || modifiers.command || modifiers.shift).then(|| self.selected.contains(&clip.path));
                    let preview = self.hover.as_ref().filter(|h| h.path == clip.path).and_then(|h| h.texture.as_ref());
                    let action = clip_card(
                        ui,
                        &clip,
                        (tex.as_ref(), preview),
                        icon.as_ref(),
                        &CardMenu {
                            folders: &self.cfg.folders,
                            phone: self.cfg.phone.enabled,
                            post: self.cfg.post.enabled,
                            community: self.community_on(),
                            angles: self.cfg.mix.angles,
                            montages: self.cfg.mix.montages,
                            asks: asks && self.can_ask_about(&clip),
                            sign,
                        },
                        sel,
                        grid.card(at).translate(start.to_vec2()),
                    );
                    match action {
                        CardAction::Hover if self.window_focused && self.viewer.is_none() => {
                            HoverPreview::update(&mut self.hover, &ctx, &clip);
                        }
                        CardAction::None | CardAction::Hover => {}
                        CardAction::Select => pick = Some((at, modifiers.shift)),
                        CardAction::Open if modifiers.shift || modifiers.command || selecting => pick = Some((at, modifiers.shift)),
                        CardAction::Open if clip.is_shot => {
                            view_shot = Some((clip.path, order.iter().map(|i| self.lib.clips[*i].path.clone()).collect()));
                        }
                        CardAction::Open => open = Some(clip),
                        CardAction::Watch => (open, watch) = (Some(clip), true),
                        CardAction::Favorite => self.lib.update_meta(&clip.path, |m| m.favorite = !m.favorite),
                        CardAction::Rename => self.rename = Some((clip.path.clone(), clip.title())),
                        CardAction::Reveal => reveal(&clip.path),
                        CardAction::Play => open_external(&clip.path),
                        CardAction::Trash => {
                            if self.cfg.confirm_trash {
                                self.confirm_trash = Some(vec![clip.path]);
                            } else {
                                trash_now = Some(clip.path);
                            }
                        }
                        CardAction::DragOut => drag = Some(clip),
                        CardAction::Copy => copy = Some(vec![clip.path]),
                        CardAction::Discord => discord = Some(clip),
                        CardAction::Phone => to_phone = Some(clip),
                        CardAction::Post => to_post = Some(clip),
                        CardAction::Community => to_community = Some(clip),
                        CardAction::Angles => to_mix = Some((clip.path, true)),
                        CardAction::Ask => self.open_asking(&clip),
                        CardAction::Sign => self.sign_clicked(&clip),
                        CardAction::Montage => to_mix = Some((clip.path, false)),
                        CardAction::ToggleFolder(f) => self.toggle_folder(&clip.path, &f),
                        CardAction::NewFolder => self.edit = Some(games::Edit::Folder(None, String::new())),
                        CardAction::ChangeGame => self.edit = Some(games::Edit::Game(vec![clip.path], clip.meta.game)),
                    }
                }
                self.drop_unseen_thumbs(visible.len());
                if budget == 0 {
                    ctx.request_repaint();
                }
            })
        });
        if let Some(files) = copy {
            self.copy_files(&files);
        }
        if let Some(c) = discord {
            self.start_discord_copy(&c);
        }
        if let Some(c) = to_phone {
            self.send_to_phone(&c);
        }
        if let Some(c) = to_post {
            self.open_post(&c);
        }
        if let Some(c) = to_community {
            self.share_clip(&c);
        }
        match to_mix {
            Some((path, true)) => self.open_angles(&[path]),
            Some((path, false)) => self.open_montage(&[path]),
            None => {}
        }
        if let Some((i, range)) = pick {
            let path_of = |i: &usize| &self.lib.clips[*i].path;
            let path = path_of(&order[i]).clone();
            let anchor = self.sel_anchor.as_ref().and_then(|a| order.iter().position(|i| path_of(i) == a));
            match anchor {
                Some(a) if range => self.selected.extend(order[a.min(i)..=a.max(i)].iter().map(path_of).cloned()),
                _ => {
                    if !self.selected.remove(&path) {
                        self.selected.insert(path.clone());
                    }
                }
            }
            self.sel_anchor = Some(path);
        }
        if let Some(c) = open {
            self.open_editor(&c, &ctx);
            if watch && self.view == View::Editor {
                self.editor.iter_mut().for_each(Editor::watch);
            }
        }
        if let Some((p, list)) = view_shot {
            self.open_viewer(p, list);
        }
        if let Some(p) = trash_now {
            self.trash_clips(&[p]);
        }
        if let Some(c) = drag {
            if self.selected.len() > 1 && self.selected.contains(&c.path) {
                let paths = self.selected_paths();
                self.drag_out(&paths, Some(c.thumb_path()));
            } else {
                self.drag_out(std::slice::from_ref(&c.path), Some(c.thumb_path()));
            }
        }
    }

    fn small_header(&mut self, ui: &mut egui::Ui) {
        let (rect, p) = self.header_art(ui, 92.0);
        let (title, count) = self.header_text();
        let at = rect.left_top() + Vec2::new(22.0, 24.0);
        p.text(at, egui::Align2::LEFT_TOP, title, font_bold(21.0), theme::title_ink());
        let extra = self.shot_key().filter(|_| self.view == View::Screenshots).map_or_default(|key| format!(" · {key} takes one"));
        p.text(at + Vec2::new(0.0, 29.0), egui::Align2::LEFT_TOP, format!("{count}{extra}"), font(13.0), DIM());
    }

    fn header_text(&self) -> (&'static str, String) {
        let shots = self.view == View::Screenshots;
        let n = self.lib.clips.iter().filter(|c| !c.is_export && c.is_shot == shots).count();
        let (title, what) = if shots { ("Your screenshots", "screenshot") } else { ("Your moments", "clip") };
        (title, format!("{n} {what}{} · {}", if n == 1 { "" } else { "s" }, human_size(self.lib.section_size(shots))))
    }

    fn header_art(&self, ui: &mut egui::Ui, h: f32) -> (Rect, egui::Painter) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
        let p = ui.painter_at(rect);
        let coat = theme::Coat::new(Part::Header, State::Plain, BG1(), Stroke::new(1.0, LINE()), R_LG);
        coat.under(ui.painter(), rect);
        if self.cfg.decorations {
            let skin = crate::themes::now();
            let o = crate::themes::DecoOpts {
                time: self.motion.time as f32,
                animate: self.cfg.animations,
                density: self.cfg.deco_density * 1.4,
                strength: 0.22,
            };
            let left = Rect::from_min_max(rect.min, Pos2::new(rect.right() - rect.width() * 0.3, rect.bottom()));
            let pl = ui.painter_at(left.shrink(1.0));
            crate::themes::header_art(&pl, left, &skin.deco, &skin.ribbon, &skin.pal, &o);
            crate::themes::scatter(&pl, left, &skin.deco, &o, 3);
        }
        let tex = match &self.hero_tex {
            Some((_, Some(t))) => t,
            _ if coat.has_picture() => {
                coat.over(&p, rect);
                return (rect, p);
            }
            _ => &self.brand.banner,
        };
        let ts = tex.resolution_vec2();
        let aw = (h * ts.x / ts.y).min(rect.width() * 0.62);
        let art = Rect::from_min_size(Pos2::new(rect.right() - aw, rect.top()), Vec2::new(aw, h));
        let uvw = (aw / (h * ts.x / ts.y)).min(1.0);
        let uv = Rect::from_min_max(Pos2::new(1.0 - uvw, 0.0), Pos2::new(1.0, 1.0));
        egui::Image::new(tex).uv(uv).corner_radius(CornerRadius { nw: 0, sw: 0, ..coat.round }).paint_at(ui, art);
        let fade = Rect::from_min_size(art.min, Vec2::new(aw * 0.45, h));
        let back = coat.solid();
        theme::hgradient(&p, fade, &[back, back.gamma_multiply(0.6), Color32::TRANSPARENT]);
        coat.over(&p, rect);
        (rect, p)
    }

    fn hero(&mut self, ui: &mut egui::Ui) {
        let (rect, p) = self.header_art(ui, 196.0);
        theme::ribbon_bands(&p, Rect::from_min_size(rect.left_top() + Vec2::new(28.0, 32.0), Vec2::new(36.0, 10.0)), theme::corner(2));

        let shots = self.view == View::Screenshots;
        let title_pos = rect.left_top() + Vec2::new(28.0, 54.0);
        let (title, count) = self.header_text();
        p.text(title_pos, egui::Align2::LEFT_TOP, title, font_bold(28.0), theme::title_ink());
        p.text(title_pos + Vec2::new(0.0, 42.0), egui::Align2::LEFT_TOP, count, font(14.0), DIM());
        let status = match &self.rec.state {
            _ if shots => (self.shot_hint(), BLUE()),
            RecState::Running { .. } => (format!("Recording · {}", self.save_hint()), PINK()),
            RecState::Failed(_) => ("Recorder stopped – see Settings".to_string(), RED()),
            RecState::Idle if self.gsr_rx.is_some() || self.enc_rx.is_some() => ("Checking your system…".to_string(), DIM()),
            RecState::Idle if !self.engine_ready() => ("Recording engine not installed – see Settings".to_string(), PINK()),
            RecState::Idle => ("Replay buffer is off".to_string(), DIM()),
        };
        let sp = title_pos + Vec2::new(0.0, 96.0);
        p.circle_filled(sp + Vec2::new(5.0, 0.0), 4.0, status.1);
        p.text(sp + Vec2::new(16.0, 0.0), egui::Align2::LEFT_CENTER, status.0, font_semi(13.0), status.1);
        if !self.lib.clips.is_empty() && self.dnd.as_ref().is_some_and(super::dnd::DragOut::supported) {
            p.text(
                sp + Vec2::new(0.0, 24.0),
                egui::Align2::LEFT_CENTER,
                if shots {
                    "Drag a screenshot into Discord, a browser or a folder to share it"
                } else {
                    "Drag a clip into Discord, a browser or a folder to share it"
                },
                font(12.0),
                FAINT(),
            );
        }
    }

    fn empty_state(&mut self, ui: &mut egui::Ui) {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(150.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 75.0, WHITE());
            egui::Image::new(&self.brand.angel).corner_radius(theme::corner(75)).paint_at(ui, r);
            ui.painter().circle_stroke(r.center(), 76.0, Stroke::new(3.0, BLUE()));
            ui.painter().circle_stroke(r.center(), 81.0, Stroke::new(2.0, PINK().gamma_multiply(0.7)));
            ui.add_space(18.0);
            let shots = self.view == View::Screenshots;
            let filtered = self.game_filter.is_some() || self.folder_filter.is_some() || self.memories.only;
            let (title, body) = match self.tab {
                _ if !self.search.is_empty() || (filtered && self.tab == Tab::All) => {
                    ("Nothing matches", "Try a different search or filter.")
                }
                Tab::Favorites if shots => ("No favourites yet", "Star a screenshot to keep it here."),
                Tab::All if shots => ("No screenshots yet", "Press the screenshot key in a game to grab the screen."),
                Tab::Favorites => ("No favourites yet", "Star a clip to keep it here."),
                Tab::Exports => ("No exports yet", "Open a clip in the editor and hit Export."),
                Tab::All => ("No clips yet", "Play something cool, then press your hotkey to save the last moments."),
            };
            ui.label(RichText::new(title).font(font_bold(20.0)));
            ui.label(RichText::new(body).color(DIM()));
            if self.tab == Tab::All && self.search.is_empty() && !filtered {
                ui.add_space(4.0);
                let hint = if shots { self.shot_hint() } else { self.save_hint() };
                ui.label(RichText::new(hint).font(font_semi(13.0)).color(BLUE()));
            }
        });
    }
}

#[derive(Debug)]
struct Grid {
    cols: usize,
    card: Vec2,
    pitch: f32,
}

impl Grid {
    const GAP: f32 = theme::GAP;

    fn fit(room: f32, least: f32) -> Grid {
        let cols = ((room + Self::GAP) / (least + Self::GAP)).floor().max(1.0);
        let w = (room - Self::GAP * (cols - 1.0)) / cols;
        let card = Vec2::new(w, w * 9.0 / 16.0 + 62.0);
        Grid { cols: cols as usize, card, pitch: card.y + Self::GAP }
    }

    fn height(&self, cards: usize) -> f32 {
        cards.div_ceil(self.cols) as f32 * self.pitch
    }

    fn visible(&self, seen: egui::Rangef, cards: usize) -> std::ops::Range<usize> {
        let first = (seen.min / self.pitch).floor().max(0.0) as usize * self.cols;
        let last = (seen.max / self.pitch).ceil().max(0.0) as usize * self.cols;
        first.min(cards)..last.min(cards)
    }

    fn card(&self, at: usize) -> Rect {
        let (row, col) = (at / self.cols, at % self.cols);
        Rect::from_min_size(Pos2::new(col as f32 * (self.card.x + Self::GAP), row as f32 * self.pitch), self.card)
    }
}

struct HoverPreview {
    path: PathBuf,
    since: Instant,
    visible: bool,
    player: Option<media::Player>,
    texture: Option<TextureHandle>,
}

impl HoverPreview {
    fn update(slot: &mut Option<Self>, ctx: &egui::Context, clip: &Clip) {
        let Some(probe) = &clip.meta.probe else { return };
        if slot.as_ref().is_none_or(|h| h.path != clip.path) {
            *slot = Some(Self { path: clip.path.clone(), since: Instant::now(), visible: true, player: None, texture: None });
        }
        let Some(h) = slot else { return };
        h.visible = true;
        let delay = Duration::from_millis(300);
        if h.since.elapsed() < delay {
            ctx.request_repaint_after(delay.saturating_sub(h.since.elapsed()));
            return;
        }
        let player = h.player.get_or_insert_with(|| {
            let whole = media::PlayRequest {
                path: clip.path.clone(),
                start: 0.,
                end: probe.duration,
                speed: media::Speed::Normal,
                width: 480,
                src: probe.clone(),
                fps: probe.fps.min(30.),
                volumes: vec![],
                duck: None,
            };
            media::Player::start(&whole, ctx)
        });
        if let Some((_, frame)) = player.take_frame() {
            let image = frame.image();
            match &mut h.texture {
                Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
                None => h.texture = Some(ctx.load_texture("hover-preview", image, egui::TextureOptions::LINEAR)),
            }
        }
        if !player.is_finished() {
            ctx.request_repaint_after(player.next_change());
        }
    }
}

enum CardAction {
    Hover,
    None,
    Open,
    Watch,
    Select,
    Favorite,
    Rename,
    Reveal,
    Play,
    Trash,
    DragOut,
    Copy,
    Discord,
    Phone,
    Post,
    Community,
    Angles,
    Ask,
    Sign,
    Montage,
    ToggleFolder(String),
    NewFolder,
    ChangeGame,
}

struct CardMenu<'a> {
    folders: &'a [String],
    phone: bool,
    post: bool,
    community: bool,
    angles: bool,
    montages: bool,
    asks: bool,
    sign: Option<community::Sign>,
}

fn clip_card(
    ui: &mut egui::Ui,
    clip: &Clip,
    (tex, preview): (Option<&TextureHandle>, Option<&TextureHandle>),
    icon: Option<&TextureHandle>,
    menu: &CardMenu,
    selected: Option<bool>,
    rect: Rect,
) -> CardAction {
    let w = rect.width();
    let resp = ui.interact(rect, ui.scope_id().with(&clip.path), Sense::click_and_drag());
    theme::named(&resp, &clip.title());
    let mut action = CardAction::None;
    if resp.drag_started_by(egui::PointerButton::Primary) {
        action = CardAction::DragOut;
    }
    let hovered = resp.contains_pointer();
    let p = ui.painter_at(rect.expand(2.0));
    let edge = match selected {
        Some(true) => Stroke::new(2.5, BLUE()),
        _ if hovered => Stroke::new(1.5, BLUE().gamma_multiply(0.8)),
        _ => Stroke::new(1.0, LINE()),
    };
    let (state, fill) = if hovered { (State::Hot, BG2()) } else { (State::Plain, BG1()) };
    let mut coat = theme::Coat::new(Part::Clip, state, fill, edge, R_LG);
    if selected == Some(true) {
        coat.edge = edge;
    }
    coat.under(ui.painter(), rect);

    let trect = Rect::from_min_size(rect.min, Vec2::new(w, w * 9.0 / 16.0));
    let tr = coat.top();
    p.rect_filled(trect, tr, Color32::BLACK);
    let preview = preview.filter(|_| hovered);
    if let Some(t) = preview.or(tex) {
        let ts = t.resolution_vec2();
        let scale = (trect.width() / ts.x).max(trect.height() / ts.y);
        let shown = Vec2::new(trect.width() / (ts.x * scale), trect.height() / (ts.y * scale));
        let uv = Rect::from_center_size(Pos2::new(0.5, 0.5), shown);
        egui::Image::new(t).uv(uv).corner_radius(tr).paint_at(ui, trect);
    } else {
        p.text(trect.center(), egui::Align2::CENTER_CENTER, "…", font(18.0), FAINT());
    }
    if hovered && preview.is_none() {
        theme::vgradient(
            &p,
            Rect::from_min_max(trect.left_top(), trect.right_bottom()),
            Color32::TRANSPARENT,
            Color32::from_black_alpha(90),
        );
        if selected.is_none() {
            p.circle_filled(trect.center(), 22.0, Color32::from_black_alpha(150));
            if clip.is_shot {
                icons::paint(&p, Icon::Picture, trect.center(), 18.0, theme::on_dark());
            } else {
                icons::paint(&p, Icon::Play, trect.center() + Vec2::new(2.0, 0.0), 18.0, theme::on_dark());
            }
        }
    }
    match selected {
        Some(true) => {
            p.rect_filled(trect, tr, BLUE().gamma_multiply(0.28));
            p.circle_filled(trect.center(), 20.0, BLUE());
            let c = trect.center();
            p.line_segment([c + Vec2::new(-8.0, 0.5), c + Vec2::new(-2.5, 6.0)], Stroke::new(3.0, BG0()));
            p.line_segment([c + Vec2::new(-2.5, 6.0), c + Vec2::new(8.5, -5.5)], Stroke::new(3.0, BG0()));
        }
        Some(false) if hovered => {
            p.circle_filled(trect.center(), 20.0, Color32::from_black_alpha(150));
            p.circle_stroke(trect.center(), 18.0, Stroke::new(2.5, theme::on_dark()));
        }
        _ => {}
    }

    let dur = if clip.is_shot {
        clip.path.extension().map_or_default(|e| e.to_string_lossy().to_uppercase())
    } else {
        media::human_time(clip.duration())
    };
    let g = ui.painter().layout_no_wrap(dur, mono(11.5), theme::on_dark());
    let br = Rect::from_min_size(trect.right_bottom() - g.size() - Vec2::new(16.0, 12.0), g.size() + Vec2::new(10.0, 4.0));
    p.rect_filled(br, theme::corner(5), Color32::from_black_alpha(190));
    p.galley(br.min + Vec2::new(5.0, 2.0), g, theme::on_dark());

    if !clip.is_export {
        let gtxt = ui.painter().layout_no_wrap(clip.game().to_string(), font_semi(11.0), BG0());
        let lead = if icon.is_some() { 18.0 } else { 0.0 };
        let gw = gtxt.size().x.min(w - 104.0 - lead);
        let gr = Rect::from_min_size(trect.left_top() + Vec2::new(10.0, 10.0), Vec2::new(gw + 14.0 + lead, gtxt.size().y + 6.0));
        p.rect_filled(gr, theme::corner(255), BLUE());
        if let Some(t) = icon {
            let ir = Rect::from_center_size(gr.left_center() + Vec2::new(11.0, 0.0), Vec2::splat(gr.height() - 6.0));
            egui::Image::new(t).corner_radius(theme::corner(255)).paint_at(ui, ir);
        }
        let pc = ui.painter_at(gr.shrink2(Vec2::new(6.0, 0.0)));
        pc.galley(gr.min + Vec2::new(7.0 + lead, 3.0), gtxt, BG0());
    } else {
        let gr = Rect::from_min_size(trect.left_top() + Vec2::new(10.0, 10.0), Vec2::new(58.0, 20.0));
        p.rect_filled(gr, theme::corner(255), PINK());
        p.text(gr.center(), egui::Align2::CENTER_CENTER, "EXPORT", font_bold(10.5), BG0());
    }

    let mut sign_clicked = false;
    if let Some(sign) = menu.sign.as_ref().filter(|_| selected.is_none()) {
        let ink = if sign.here { BG0() } else { theme::on_dark() };
        let g = ui.painter().layout_no_wrap(sign.text.clone(), font_semi(11.0), ink);
        let r = Rect::from_min_size(trect.left_top() + Vec2::new(10.0, 36.0), g.size() + Vec2::new(27.0, 7.0));
        let on = ui.interact(r, resp.id.with("sign"), Sense::click()).on_hover_text(sign.tip);
        theme::named(&on, &sign.text);
        let dark = Color32::from_black_alpha(if on.hovered() { 235 } else { 185 });
        p.rect_filled(r, theme::corner(255), if sign.here { GREEN() } else { dark });
        icons::paint(&p, Icon::People, r.left_center() + Vec2::new(12.0, 0.0), 11.0, ink);
        p.galley(r.min + Vec2::new(20.0, 3.5), g, ink);
        sign_clicked = on.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        if sign_clicked {
            action = CardAction::Sign;
        }
    }

    let mut fx = trect.left() + 12.0;
    for f in clip.meta.folders.iter().filter(|f| menu.folders.contains(f)).take(4) {
        let colour = crate::app::games::folder_color(menu.folders, f);
        let ink = theme::words_on(colour);
        let g = ui.painter().layout_no_wrap(f.clone(), font_semi(10.5), ink);
        let fr = Rect::from_min_size(Pos2::new(fx, trect.bottom() - g.size().y - 14.0), g.size() + Vec2::new(12.0, 4.0));
        if fr.right() > trect.right() - 70.0 {
            break;
        }
        p.rect_filled(fr, theme::corner(255), colour);
        p.galley(fr.min + Vec2::new(6.0, 2.0), g, ink);
        fx = fr.right() + 5.0;
    }

    let star_r = Rect::from_center_size(trect.right_top() + Vec2::new(-22.0, 22.0), Vec2::splat(28.0));
    let star_resp = ui.interact(star_r, resp.id.with("star"), Sense::click());
    if clip.meta.favorite || hovered {
        p.circle_filled(star_r.center(), 14.0, Color32::from_black_alpha(150));
        let col = if clip.meta.favorite {
            PINK()
        } else if star_resp.hovered() {
            theme::on_dark()
        } else {
            theme::dim_on_dark()
        };
        p.text(star_r.center(), egui::Align2::CENTER_CENTER, if clip.meta.favorite { "★" } else { "☆" }, font(15.0), col);
    }
    if star_resp.clicked() {
        action = CardAction::Favorite;
    }
    let mut tick_clicked = false;
    if selected.is_none() {
        let tick_r = star_r.translate(Vec2::new(-34.0, 0.0));
        let tick = ui.interact(tick_r, resp.id.with("tick"), Sense::click()).on_hover_text("Select");
        if hovered || tick.hovered() {
            p.circle_filled(tick_r.center(), 14.0, Color32::from_black_alpha(150));
            let ink = if tick.hovered() { theme::on_dark() } else { theme::dim_on_dark() };
            p.circle_stroke(tick_r.center(), 7.0, Stroke::new(1.8, ink));
        }
        tick_clicked = tick.clicked();
        if tick_clicked {
            action = CardAction::Select;
        }
    }

    let tx = rect.left() + 14.0;
    let title_g = ui.painter().layout(clip.title(), font_semi(14.0), TEXT(), w - 28.0);
    let title_row = title_g.rows.first().map_or_default(|r| r.text());
    let title = if title_g.rows.len() > 1 { format!("{}…", title_row.trim_end()) } else { title_row };
    p.text(Pos2::new(tx, trect.bottom() + 12.0), egui::Align2::LEFT_TOP, title, font_semi(14.0), TEXT());
    let when = clip.local_time();
    let res = match clip.dims {
        Some((w, h)) => format!(" · {w}×{h}"),
        None => clip.meta.probe.as_ref().map_or_default(|p| format!(" · {}p{:.0}", p.height, p.fps)),
    };
    p.text(Pos2::new(tx, trect.bottom() + 34.0), egui::Align2::LEFT_TOP, format!("{when}{res}"), font(12.0), DIM());
    p.text(Pos2::new(rect.right() - 14.0, trect.bottom() + 34.0), egui::Align2::RIGHT_TOP, human_size(clip.size), font(12.0), DIM());

    coat.over(&p, rect);

    if resp.clicked() && !star_resp.clicked() && !tick_clicked && !sign_clicked {
        action = CardAction::Open;
    }
    resp.context_menu(|ui| {
        ui.set_min_width(170.0);
        if ui.button(if clip.is_shot { "View" } else { "Open in editor" }).clicked() {
            action = CardAction::Open;
            ui.close();
        }
        if !clip.is_shot && ui.button("Watch in full screen").clicked() {
            action = CardAction::Watch;
            ui.close();
        }
        if ui.button(if clip.is_shot { "Open in image viewer" } else { "Play in video player" }).clicked() {
            action = CardAction::Play;
            ui.close();
        }
        if ui.button(if clip.meta.favorite { "Remove from favourites" } else { "Add to favourites" }).clicked() {
            action = CardAction::Favorite;
            ui.close();
        }
        if ui.button("Select").on_hover_text("Pick several, then move, export or delete them together").clicked() {
            action = CardAction::Select;
            ui.close();
        }
        if ui.button("Rename…").clicked() {
            action = CardAction::Rename;
            ui.close();
        }
        if ui.button("Copy").on_hover_text("Paste it into Discord, a chat or a folder with Ctrl+V").clicked() {
            action = CardAction::Copy;
            ui.close();
        }
        if !clip.is_shot
            && ui.button("Make a Discord copy").on_hover_text("Shrinks it to fit Discord's upload limit, then copies it").clicked()
        {
            action = CardAction::Discord;
            ui.close();
        }
        let film = !clip.is_shot && !crate::library::is_gif(&clip.path);
        if menu.angles
            && film
            && ui.button("Add other angles…").on_hover_text("Puts your friends' clips of the same moment next to it").clicked()
        {
            action = CardAction::Angles;
            ui.close();
        }
        if menu.asks
            && ui.button("Ask for their angle…").on_hover_text("Friends get a button to send you their clip of this moment").clicked()
        {
            action = CardAction::Ask;
            ui.close();
        }
        if menu.montages && film && ui.button("Add to a montage").on_hover_text("Several clips in one video, with a song").clicked() {
            action = CardAction::Montage;
            ui.close();
        }
        if menu.phone
            && ui.button("Send to phone").on_hover_text("Shows a QR code: scan it with your phone to watch and save it there").clicked()
        {
            action = CardAction::Phone;
            ui.close();
        }
        if menu.post && ui.button("Post to Discord…").on_hover_text("Sends it to a Discord channel you set up, with a message").clicked()
        {
            action = CardAction::Post;
            ui.close();
        }
        if menu.community
            && !crate::library::is_gif(&clip.path)
            && ui.button("Post to community…").on_hover_text("Shares it with your MimiClip friends").clicked()
        {
            action = CardAction::Community;
            ui.close();
        }
        if !clip.is_export {
            ui.menu_button("Folders", |ui| {
                for f in menu.folders {
                    let mut on = clip.meta.folders.contains(f);
                    if ui.checkbox(&mut on, f).clicked() {
                        action = CardAction::ToggleFolder(f.clone());
                    }
                }
                if !menu.folders.is_empty() {
                    ui.separator();
                }
                if ui.button("New folder…").clicked() {
                    action = CardAction::NewFolder;
                    ui.close();
                }
            });
            if ui.button("Change game…").clicked() {
                action = CardAction::ChangeGame;
                ui.close();
            }
        }
        if ui.button("Show in folder").clicked() {
            action = CardAction::Reveal;
            ui.close();
        }
        ui.separator();
        if ui.button(RichText::new("Move to trash…").color(RED())).clicked() {
            action = CardAction::Trash;
            ui.close();
        }
    });
    if hovered && !clip.is_shot && selected.is_none() && matches!(action, CardAction::None) && !resp.context_menu_opened() {
        return CardAction::Hover;
    }
    action
}

#[cfg(windows)]
pub use crate::desktop::{open as open_external, reveal};
#[cfg(unix)]
pub fn reveal(path: &Path) {
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let ok = std::process::Command::new("dbus-send")
            .args([
                "--session",
                "--dest=org.freedesktop.FileManager1",
                "--type=method_call",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1.ShowItems",
                &format!("array:string:{}", crate::dnd::file_uri(&path)),
                "string:",
            ])
            .status()
            .is_ok_and(|s| s.success());
        if !ok && let Some(dir) = path.parent() {
            open_external(dir);
        }
    });
}

#[cfg(unix)]
pub fn open_external(target: impl AsRef<std::ffi::OsStr>) {
    crate::process::spawn_detached(std::process::Command::new("xdg-open").arg(target));
}

impl App {
    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some((path, mut name)) = self.rename.take() {
            let mut keep = true;
            let mut commit = false;
            theme::dialog(ctx, "rename", 380.0, |ui| {
                ui.label(RichText::new("Rename clip").font(font_bold(18.0)));
                ui.add_space(6.0);
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    commit = true;
                }
                ui.add_space(8.0);
                theme::button_row(ui, |ui| {
                    if theme::primary_button(ui, "Rename", GREEN(), !name.trim().is_empty()).clicked() {
                        commit = true;
                    }
                    if theme::ghost_button(ui, "Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        keep = false;
                    }
                });
            });
            if commit && !name.trim().is_empty() {
                match self.lib.rename(&path, name.trim()) {
                    Some(_) => self.toast("Renamed", GREEN()),
                    None => self.toast("Couldn't rename that file", RED()),
                }
            } else if keep {
                self.rename = Some((path, name));
            }
        }

        if let Some(paths) = self.confirm_trash.clone() {
            let mut close = false;
            theme::dialog(ctx, "trash", 380.0, |ui| {
                let title =
                    if paths.len() == 1 { "Move clip to trash?".to_string() } else { format!("Move {} clips to trash?", paths.len()) };
                ui.label(RichText::new(title).font(font_bold(18.0)));
                for p in paths.iter().take(5) {
                    ui.label(RichText::new(p.file_name().unwrap_or_default().to_string_lossy()).color(DIM()));
                }
                if paths.len() > 5 {
                    ui.label(RichText::new(format!("…and {} more", paths.len() - 5)).color(DIM()));
                }
                ui.label(RichText::new("You can undo this right after, or restore them from your desktop's trash later.").color(DIM()));
                ui.add_space(8.0);
                theme::button_row(ui, |ui| {
                    if theme::primary_button(ui, "Move to trash", RED(), true).clicked() {
                        self.trash_clips(&paths);
                        close = true;
                    }
                    if theme::ghost_button(ui, "Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close = true;
                    }
                });
            });
            if close {
                self.confirm_trash = None;
            }
        }
    }

    fn draw_toasts(&mut self, ctx: &egui::Context) {
        const UNDO: f32 = 66.0;
        let screen = ctx.content_rect();
        let mut y = screen.bottom() - 20.0;
        let mut undo = None;
        for (i, t) in self.toasts.iter().rev().enumerate() {
            let age = t.at.elapsed().as_secs_f32();
            let alpha = (age / 0.15).min((t.stays - age) / 0.5).clamp(0.0, 1.0);
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique(("toast", i))));
            let coat = theme::Coat::new(Part::Toast, State::Plain, BG2(), Stroke::new(1.0, LINE()), R_MD);
            let ink = coat.ink.unwrap_or(TEXT());
            let g = painter.layout(hide::text(&t.text).into_owned(), font_semi(13.0), ink, 380.0);
            let size = g.size() + Vec2::new(36.0 + if t.undo.is_some() { UNDO } else { 0.0 }, 20.0);
            let r = Rect::from_min_size(Pos2::new(screen.right() - size.x - 20.0, y - size.y), size);
            painter.extend(coat.shapes(r, alpha));
            painter.rect_filled(
                Rect::from_min_size(r.min + Vec2::new(10.0, 10.0), Vec2::new(4.0, r.height() - 20.0)),
                theme::corner(2),
                t.color.gamma_multiply(alpha),
            );
            painter.galley_with_override_text_color(r.min + Vec2::new(24.0, 10.0), g, ink.gamma_multiply(alpha));
            if let Some(n) = t.undo {
                let area = egui::Area::new(egui::Id::unique(("undo", n))).order(egui::Order::Tooltip).fade_in(false);
                area.fixed_pos(Pos2::new(r.right() - UNDO, r.center().y - 14.0)).show(ctx, |ui| {
                    ui.set_opacity(alpha);
                    let r = theme::word_button(ui, RichText::new("Undo").font(font_bold(13.0)), BLUE());
                    if r.on_hover_text("Bring back what went to the trash (Ctrl+Z)").clicked() {
                        undo = Some(n);
                    }
                });
            }
            y = r.top() - 10.0;
        }
        if let Some(n) = undo {
            self.bring_back(n);
        }
    }
}

impl App {
    #[cfg(windows)]
    fn monitor_picker(&mut self, ui: &mut egui::Ui) {
        let monitors = crate::desktop::monitors();
        let label = |m: &crate::desktop::Monitor| format!("{}  ·  {} × {}", m.name.trim_start_matches(r"\\.\"), m.width, m.height);
        let current = monitors.iter().find(|m| m.name == self.cfg.monitor).map_or_else(|| "Primary monitor".to_string(), label);
        let picker = egui::ComboBox::from_id_salt("windows-monitor").width(ui.available_width().min(310.0)).truncate();
        picker.selected_text(current).show_ui(ui, |ui| {
            ui.selectable_value(&mut self.cfg.monitor, String::new(), "Primary monitor");
            for m in &monitors {
                ui.selectable_value(&mut self.cfg.monitor, m.name.clone(), label(m));
            }
        });
    }

    #[cfg(unix)]
    fn recording_engine(&mut self, ui: &mut egui::Ui) {
        theme::card_title(ui, "Recording engine");
        ui.add_space(4.0);
        theme::segments(ui, |ui| {
            ui.selectable_value(&mut self.cfg.backend, Backend::Gsr, "GPU Screen Recorder");
            ui.selectable_value(&mut self.cfg.backend, Backend::Ffmpeg, "FFmpeg (X11)");
        });
        match self.cfg.backend {
            Backend::Gsr => {
                if self.gsr_rx.is_some() {
                    ui.label(RichText::new("Checking…").color(DIM()));
                } else if self.gsr.installed {
                    ui.horizontal(|ui| {
                        theme::pill(ui, "Installed", BG0(), GREEN());
                        ui.label(RichText::new(&self.gsr.version).font(mono(12.0)).color(DIM()));
                    });
                    ui.label(RichText::new("Zero-copy capture through the desktop portal (Wayland) or X11. Encodes on NVIDIA (NVENC), AMD & Intel (VA-API), Vulkan Video or the CPU, and keeps Game / Chat / Mic / Music on separate tracks.").color(DIM()));
                } else {
                    ui.horizontal(|ui| theme::pill(ui, "Not installed", BG0(), PINK()));
                    ui.label(RichText::new("MimiClip records through gpu-screen-recorder. Install it, then press Re-check:").color(DIM()));
                    for (distro, cmd) in [
                        ("Arch / CachyOS / Manjaro", "sudo pacman -S gpu-screen-recorder"),
                        ("Other distros", "https://git.dec05eba.com/gpu-screen-recorder/about/"),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(distro).font(font_semi(12.5)));
                            ui.label(RichText::new(cmd).font(mono(12.0)).color(BLUE()));
                            if theme::mini_button(ui, "Copy").clicked() {
                                ui.ctx().copy_text(cmd.to_string());
                            }
                        });
                    }
                }
                if theme::ghost_button(ui, "Re-check").clicked() {
                    self.gsr_rx = Some(look_for_gsr(ui.ctx()));
                }
            }
            Backend::Ffmpeg => {
                ui.label(RichText::new("Pure FFmpeg ring buffer: writes 2-second segments to RAM and stitches the last N seconds when you save. Works on X11 only, and can use any encoder detected on this PC (NVENC, AMF, QSV, VA-API, Vulkan or CPU). Per-app Chat / Music tracks need GPU Screen Recorder.").color(DIM()));
                if config::is_wayland() {
                    ui.label(RichText::new("You're on Wayland, so this engine can't capture the screen here.").color(PINK()));
                }
            }
        }
    }

    fn hdr_rows(&mut self, ui: &mut egui::Ui) {
        use config::HdrMode;
        ui.label("HDR monitor");
        theme::segments(ui, |ui| {
            let mode = &mut self.cfg.hdr.mode;
            #[cfg(windows)]
            let normal = "Record normal colours so clips don't look washed out anywhere";
            #[cfg(unix)]
            let normal = "Record normal colours";
            ui.selectable_value(mode, HdrMode::Normal, "Make it look normal").on_hover_text(normal);
            ui.selectable_value(mode, HdrMode::Keep, "Keep HDR")
                .on_hover_text("Record real HDR video. Needs HEVC or AV1, and only looks right on screens and in apps that support HDR.");
            #[cfg(windows)]
            ui.selectable_value(mode, HdrMode::Off, "Off").on_hover_text("Record like before, with no HDR handling");
        });
        ui.end_row();
        if self.cfg.hdr.mode == HdrMode::Off {
            return;
        }
        ui.label("");
        ui.vertical(|ui| {
            if self.cfg.hdr.mode == HdrMode::Keep && self.cfg.codec == Codec::H264 {
                settings::hint(ui, "H.264 can't hold HDR, so clips are made to look normal. Pick HEVC or AV1 above to keep it.");
            }
            #[cfg(windows)]
            settings::hint(
                ui,
                match self.health.screen_white {
                    Some(_) => "Your monitor is in HDR right now.",
                    None => "Your monitor isn't in HDR right now, so this changes nothing.",
                },
            );
        });
        ui.end_row();
        ui.label("HDR brightness");
        ui.add(egui::Slider::new(&mut self.cfg.hdr.brightness, 25..=300).suffix(" %"))
            .on_hover_text("How bright HDR looks once it's made normal: in recordings, previews, thumbnails and exports");
        ui.end_row();
    }

    fn page_recording(&mut self, ui: &mut egui::Ui) {
        let running = self.rec.is_running();
        let mut restart = false;

        #[cfg(unix)]
        {
            settings::card(ui, "", |ui| {
                self.recording_engine(ui);
            });
        }

        settings::card(ui, "Video", |ui| {
            theme::rows(ui, "video", |ui| {
                #[cfg(windows)]
                {
                    ui.label("Monitor");
                    self.monitor_picker(ui);
                    ui.end_row();
                }
                if self.cfg.backend == Backend::Gsr {
                    ui.label("Capture");
                    let mut opts: Vec<(String, String)> = vec![
                        ("portal".into(), "Pick with desktop portal".into()),
                        ("screen".into(), "Whole screen".into()),
                        ("focused".into(), "Focused window (X11)".into()),
                    ];
                    for (k, v) in &self.gsr.capture_options {
                        if !opts.iter().any(|(a, _)| a == k) && k != "window" && k != "region" {
                            opts.push((k.clone(), if v.is_empty() { format!("Monitor {k}") } else { format!("Monitor {k} ({v})") }));
                        }
                    }
                    let cur =
                        opts.iter().find(|(k, _)| *k == self.cfg.gsr_capture).map(|o| o.1.clone()).unwrap_or(self.cfg.gsr_capture.clone());
                    egui::ComboBox::from_id_salt("capture").width(260.0).selected_text(cur).show_ui(ui, |ui| {
                        for (k, v) in &opts {
                            ui.selectable_value(&mut self.cfg.gsr_capture, k.clone(), v);
                        }
                    });
                    ui.end_row();
                }
                ui.label("Quality");
                theme::segments(ui, |ui| {
                    for q in Quality::ALL {
                        ui.selectable_value(&mut self.cfg.quality, q, q.label());
                    }
                });
                ui.end_row();

                #[cfg(windows)]
                self.size_rows(ui);

                ui.label("Frame rate");
                theme::segments(ui, |ui| {
                    for f in [30, 60, 120, 144, 165, 240] {
                        ui.selectable_value(&mut self.cfg.fps, f, f.to_string());
                    }
                });
                ui.end_row();

                ui.label("Replay length");
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.cfg.replay_seconds, 10..=600).suffix(" s").step_by(5.0));
                });
                ui.end_row();

                ui.label("Cursor");
                theme::switch(ui, &mut self.cfg.show_cursor, "Show mouse cursor");
                ui.end_row();
            });
            ui.add_space(4.0);
            settings::more(ui, "More video options", |ui| {
                theme::rows(ui, "cap", |ui| {
                    if self.cfg.backend == Backend::Gsr {
                        ui.label("Encoder");
                        theme::segments(ui, |ui| {
                            ui.selectable_value(&mut self.cfg.gsr_encoder, GsrEncoder::Gpu, "GPU")
                                .on_hover_text("NVENC on NVIDIA, VA-API on AMD / Intel");
                            ui.selectable_value(&mut self.cfg.gsr_encoder, GsrEncoder::Vulkan, "Vulkan Video");
                            ui.selectable_value(&mut self.cfg.gsr_encoder, GsrEncoder::Cpu, "CPU");
                        });
                        ui.end_row();
                    } else {
                        ui.label("Encoder");
                        let list: Vec<&Encoder> = self.encoders.iter().filter(|e| e.codec == self.cfg.codec).collect();
                        let cur = if self.cfg.ffmpeg_encoder == "auto" {
                            format!(
                                "Auto ({})",
                                encoders::best_for(&self.encoders, self.cfg.codec).map_or("none".into(), super::encoders::Encoder::label)
                            )
                        } else {
                            self.encoders
                                .iter()
                                .find(|e| e.key() == self.cfg.ffmpeg_encoder)
                                .map(super::encoders::Encoder::label)
                                .unwrap_or(self.cfg.ffmpeg_encoder.clone())
                        };
                        let picker = egui::ComboBox::from_id_salt("ffenc").width(ui.available_width().min(300.0)).truncate();
                        picker.selected_text(cur).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.cfg.ffmpeg_encoder, "auto".to_string(), "Auto (best hardware)");
                            for e in list {
                                ui.selectable_value(&mut self.cfg.ffmpeg_encoder, e.key(), e.label());
                            }
                        });
                        ui.end_row();
                    }

                    ui.label("Codec");
                    theme::segments(ui, |ui| {
                        for c in Codec::ALL {
                            let ok = match self.cfg.backend {
                                Backend::Gsr => {
                                    let name = if self.cfg.gsr_encoder == GsrEncoder::Vulkan {
                                        format!("{}_vulkan", c.gsr_name())
                                    } else {
                                        c.gsr_name().to_string()
                                    };
                                    self.gsr.supports(&name)
                                }
                                Backend::Ffmpeg => self.encoders.iter().any(|e| e.codec == c),
                            };
                            ui.add_enabled_ui(ok, |ui| {
                                if ui.selectable_value(&mut self.cfg.codec, c, c.label()).on_hover_text(c.about()).changed() {
                                    self.cfg.ffmpeg_encoder = "auto".into();
                                }
                            });
                        }
                    });
                    ui.end_row();

                    #[cfg(windows)]
                    self.effort_rows(ui);

                    ui.label("Buffer in");
                    theme::segments(ui, |ui| {
                        ui.selectable_value(&mut self.cfg.replay_in_ram, true, "RAM");
                        ui.selectable_value(&mut self.cfg.replay_in_ram, false, "Disk");
                    });
                    ui.end_row();

                    self.hdr_rows(ui);

                    if self.cfg.backend == Backend::Gsr {
                        ui.label("Resource saver");
                        theme::switch(ui, &mut self.cfg.resource_saver, "Use the lightest settings for this GPU")
                            .on_hover_text("Only encode frames that changed, cap the bitrate so the replay can't balloon in RAM, and use the GPU's low-power / fastest encoder mode.");
                        ui.end_row();

                        ui.label("Max resolution");
                        theme::segments(ui, |ui| {
                            for r in MaxRes::ALL {
                                ui.selectable_value(&mut self.cfg.max_res, r, r.label());
                            }
                        })
                        .response
                        .on_hover_text("Scaled down on the GPU before encoding: less encoder work and a smaller replay in RAM.");
                        ui.end_row();
                    }
                });
                #[cfg(windows)]
                {
                    theme::switch(ui, &mut self.cfg.compatibility_capture, "Compatibility mode (GDI)");
                    settings::hint(ui, "Turn this on if recording fails or the picture is black.");
                }
            });
            #[cfg(windows)]
            {
                self.graphics_line(ui);
                if self.enc_rx.is_none() && self.encoders.is_empty() {
                    ui.label(RichText::new("No encoder found. Install FFmpeg with ffprobe and restart MimiClip.").color(RED()));
                }
            }
            ui.add_space(4.0);
            let (w, h) = self.record_size();
            let mut avg_mb = (self.cfg.fps as f64 * w * h * self.cfg.quality.bpp() * self.cfg.codec.efficiency()) / 8.0 / 1e6;
            avg_mb *= self.cfg.replay_seconds as f64;
            ui.label(
                RichText::new(format!(
                    "Uses up to about {:.0} MB of {} to keep the last {} s at {}×{}",
                    avg_mb,
                    if self.cfg.replay_in_ram { "RAM" } else { "disk" },
                    self.cfg.replay_seconds,
                    w,
                    h
                ))
                .font(font(12.0))
                .color(FAINT()),
            );
            if running {
                ui.add_space(6.0);
                if theme::primary_button(ui, "Apply & restart buffer", PINK(), true).clicked() {
                    restart = true;
                }
            }
        });
        self.when_to_record_card(ui);
        self.session_card(ui);
        self.webcam_card(ui);
        self.buttons_card(ui);

        #[cfg(unix)]
        if self.cfg.backend == Backend::Gsr {
            self.usage_card(ui);
        }

        if let RecState::Failed(e) = &self.rec.state {
            settings::card(ui, "Last recorder error", |ui| {
                ui.label(RichText::new(hide::text(e)).font(mono(12.0)).color(RED()));
            });
        } else if running {
            let tail = self.rec.log_tail();
            if !tail.is_empty() {
                egui::CollapsingHeader::new("Recorder log").show(ui, |ui| {
                    for l in tail.iter().rev().take(20).rev() {
                        ui.label(RichText::new(hide::text(l)).font(mono(11.5)).color(DIM()));
                    }
                });
            }
        }
        if restart {
            self.cfg.save();
            self.rec.stop();
            self.start_buffer();
        }
    }

    #[cfg(unix)]
    fn record_size(&self) -> (f64, f64) {
        let parse = |v: &str| {
            let (w, h) = v.split_once('x')?;
            Some((w.trim().parse::<f64>().ok()?, h.trim().parse::<f64>().ok()?))
        };
        let monitors: Vec<(f64, f64)> = self.gsr.capture_options.iter().filter_map(|(_, v)| parse(v)).collect();
        let (mut w, mut h) = self
            .gsr
            .capture_options
            .iter()
            .find(|(k, _)| *k == self.cfg.gsr_capture)
            .and_then(|(_, v)| parse(v))
            .or_else(|| monitors.iter().copied().max_by(|a, b| (a.0 * a.1).total_cmp(&(b.0 * b.1))))
            .unwrap_or((1920.0, 1080.0));
        if let Some((mw, mh)) = self.cfg.max_res.gsr().and_then(parse) {
            let k = (mw / w).min(mh / h).min(1.0);
            (w, h) = ((w * k).round(), (h * k).round());
        }
        (w, h)
    }

    #[cfg(unix)]
    fn usage_card(&mut self, ui: &mut egui::Ui) {
        let gpu = self.gsr.gpu.clone();
        let u = self.meter.tick(ui.ctx(), self.rec.pid(), gpu.as_ref());
        settings::card(ui, "Resource usage", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Graphics card").color(DIM()));
                let label = gpu.as_ref().map_or("Not detected", |g| g.family.label());
                theme::pill(ui, label, BG0(), BLUE());
            });
            ui.add_space(6.0);
            let stat = |ui: &mut egui::Ui, name: &str, value: String| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(name).font(font_bold(11.0)).color(DIM()));
                    ui.label(RichText::new(value).font(font_bold(20.0)).color(WHITE()));
                });
                ui.add_space(22.0);
            };
            let or_dash = |v: Option<String>| v.unwrap_or_else(|| "–".into());
            ui.horizontal(|ui| {
                stat(ui, "RECORDER CPU", or_dash(u.rec_cpu.map(|c| format!("{c:.1}%"))));
                stat(ui, "RECORDER RAM", or_dash(u.rec_ram_mb.map(|m| format!("{m} MB"))));
                stat(ui, "MIMICLIP RAM", or_dash(u.app_ram_mb.map(|m| format!("{m} MB"))));
                stat(ui, "GPU (WHOLE CARD)", or_dash(u.gpu_busy.map(|g| format!("{g}%"))));
                if let Some(e) = u.enc_busy {
                    stat(ui, "VIDEO ENCODER", format!("{e}%"));
                }
            });
            ui.add_space(4.0);
            let running = self.rec.is_running();
            let note = if running {
                "CPU is a percentage of one core. The GPU figure includes your game; the recorder's share is the encoder, which has its own hardware block."
            } else {
                "Start the replay buffer to see what the recorder uses."
            };
            settings::hint(ui, note);
            if let Some(g) = &gpu {
                let tip = match g.family {
                    f if f.is_amd() => Some(if self.cfg.resource_saver {
                        "Resource saver on this AMD card: frames are only encoded when the picture changes, the bitrate is capped, and the GPU may clock down between frames. If clips ever stutter right after you've watched videos, turn the saver off."
                    } else {
                        "Turn on the resource saver to let this AMD card clock down while recording."
                    }),
                    crate::gpu::Family::Pascal if self.cfg.codec == Codec::Av1 => {
                        Some("GTX 10 cards have no AV1 encoder, so MimiClip records HEVC instead.")
                    }
                    f if f.is_nvidia() && crate::gpu::nvidia_driver_major().is_some_and(|v| v < 580) => Some(
                        "Your NVIDIA driver is older than 580: while recording, the card may lower its memory clock (the \"CUDA P2 state\"), which can cost frames in games. Driver 580 or newer avoids it, or pick Encoder › Vulkan Video.",
                    ),
                    _ => None,
                };
                if let Some(t) = tip {
                    settings::hint(ui, t);
                }
            }
        });
    }

    fn page_audio(&mut self, ui: &mut egui::Ui) {
        settings::card(ui, "Audio channels", |ui| {
            #[cfg(unix)]
            let gsr = self.cfg.backend == Backend::Gsr;
            settings::hint(
                ui,
                "Each channel is saved as its own track, so you can change its volume later in the editor. Chat and Music record the apps you list by name, and Game records every other app. To record everything that plays on a device, pick that device instead. Turn Chat and Music off to get all desktop sound on one track.",
            );
            ui.add_space(6.0);
            if let Some((title, body)) = &self.audio_notice {
                egui::Frame::new()
                    .fill(BG2())
                    .stroke(Stroke::new(1.0, PINK()))
                    .corner_radius(theme::corner(R_MD))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(title).font(font_semi(14.0)).color(PINK()));
                        ui.label(RichText::new(body).color(DIM()));
                    });
                ui.add_space(6.0);
            }
            let devices = self.gsr.audio_devices.clone();
            for (i, t) in self.cfg.audio_tracks.iter_mut().enumerate() {
                let kind = t.kind;
                egui::Frame::new().fill(BG2()).corner_radius(theme::corner(R_MD)).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(4.0, 22.0), Sense::hover());
                        ui.painter().rect_filled(r, theme::corner(2), theme::track_color(kind));
                        theme::switch(ui, &mut t.enabled, RichText::new(kind.label()).font(font_semi(14.0)));
                        let desc = match kind {
                            TrackKind::Game => "Everything not routed to Chat or Music",
                            TrackKind::Chat => "Voice chat apps",
                            TrackKind::Mic => "Your microphone",
                            TrackKind::Music => "Music players",
                        };
                        ui.label(RichText::new(desc).color(DIM()).font(font(12.5)));
                    });
                    if t.enabled {
                        settings::track_source(ui, i, t, &devices);
                    }
                    if t.enabled && t.records_apps() && matches!(kind, TrackKind::Chat | TrackKind::Music) {
                        #[cfg(unix)]
                        if !gsr {
                            ui.label(
                                RichText::new("Per-app capture needs GPU Screen Recorder. Pick a device to record instead.")
                                    .color(PINK())
                                    .font(font(12.0)),
                            );
                        }
                        let mut s = t.apps.join(", ");
                        if ui
                            .add(egui::TextEdit::singleline(&mut s).desired_width(f32::INFINITY).hint_text("app names, comma separated"))
                            .changed()
                        {
                            t.apps = s.split(',').map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).collect();
                        }
                    }
                });
                ui.add_space(6.0);
            }
            theme::switch(ui, &mut self.cfg.merge_audio, "Merge everything into one track (smaller files, no per-channel volume)");
            ui.add_space(4.0);
            if theme::ghost_button(ui, "Refresh devices").on_hover_text("Look again for headsets, speakers and microphones").clicked() {
                self.gsr_rx = Some(look_for_gsr(ui.ctx()));
            }
        });
        settings::card(ui, "Apps playing audio right now", |ui| {
            ui.label(RichText::new("Click an app to send it to Chat or Music.").color(DIM()));
            if theme::ghost_button(ui, "Refresh").clicked() {
                #[cfg(windows)]
                {
                    self.app_audio = crate::audio::apps();
                }
                #[cfg(unix)]
                {
                    self.app_audio =
                        std::process::Command::new("gpu-screen-recorder").arg("--list-application-audio").output().map_or_default(|o| {
                            String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
                        });
                }
                if self.app_audio.is_empty() {
                    self.app_audio = vec!["(no active audio sessions found)".into()];
                }
            }
            let apps = self.app_audio.clone();
            for app in apps {
                if app.starts_with('(') {
                    ui.label(RichText::new(app).color(DIM()));
                    continue;
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&app).font(mono(12.5)));
                    for kind in [TrackKind::Chat, TrackKind::Music] {
                        if theme::mini_button(ui, &format!("→ {}", kind.label())).clicked() {
                            let lower = app.to_lowercase();
                            for t in &mut self.cfg.audio_tracks {
                                t.apps.retain(|a| *a != lower);
                            }
                            if let Some(t) = self.cfg.audio_tracks.iter_mut().find(|t| t.kind == kind) {
                                t.apps.push(lower);
                            }
                        }
                    }
                });
            }
        });
        settings::card(ui, "Mic noise removal", |ui| {
            theme::switch(ui, &mut self.cfg.mic_cleanup.enabled, "Clean up background noise on the mic track when I export or share");
            settings::when(ui, self.cfg.mic_cleanup.enabled, |ui| {
                ui.add_space(4.0);
                for level in crate::config::NoiseLevel::ALL {
                    ui.radio_value(&mut self.cfg.mic_cleanup.level, level, level.label());
                }
            });
            ui.add_space(4.0);
            settings::hint(
                ui,
                "Takes out steady noise like fans, hum and hiss. Your clips keep their original sound: the cleaning happens in exports, Discord copies and posts, and phone copies, and you can switch it on or off for each clip in the editor's Audio mix. It needs the mic on its own track. Noise as loud as your voice can't be fully removed.",
            );
        });
        settings::ducking_card(ui, &mut self.cfg.ducking);
        if self.rec.is_running() {
            ui.add_space(8.0);
            ui.label(RichText::new("Changes apply the next time the replay buffer starts.").color(FAINT()));
        }
    }

    fn page_hotkeys(&mut self, ui: &mut egui::Ui) {
        let p = self.portal.hold().clone();
        settings::card(ui, "Global shortcuts", |ui| {
            ui.horizontal_wrapped(|ui| {
                if p.ok {
                    theme::pill(ui, "Active", BG0(), GREEN());
                } else if !p.bound.is_empty() {
                    theme::pill(ui, "Partly active", BG0(), PINK());
                } else {
                    theme::pill(ui, "Not available", BG0(), PINK());
                }
                ui.label(RichText::new(&p.status).color(DIM()));
            });
            ui.add_space(6.0);
            self.shortcut_rows(ui, &p);
        });
        self.words_card(ui);
        self.controller_card(ui);
        settings::card(ui, "Short clips and marks", |ui| {
            ui.horizontal(|ui| {
                ui.label("\u{201c}Save a short clip\u{201d} saves the last");
                let max = self.cfg.replay_seconds;
                egui::ComboBox::from_id_salt("short-save").width(90.0).selected_text(format!("{} s", self.cfg.short_save_seconds)).show_ui(
                    ui,
                    |ui| {
                        for s in [5, 10, 15, 20, 30, 45, 60, 90, 120].into_iter().filter(|s| *s < max) {
                            ui.selectable_value(&mut self.cfg.short_save_seconds, s, format!("{s} s"));
                        }
                    },
                );
            });
            settings::hint(
                ui,
                "\u{201c}Mark this moment\u{201d} drops a marker into the replay buffer. When you save, the marks inside the clip show up on its timeline in the editor.",
            );
        });
        self.screenshot_settings(ui);
        settings::card(ui, "Command line", |ui| {
            ui.label(RichText::new("Run these commands from the app folder or assign them to a shortcut.").color(DIM()));
            for (cmd, what) in [
                ("mimiclip save", "save a clip"),
                ("mimiclip save-short", "save a short clip"),
                ("mimiclip mark", "mark this moment"),
                ("mimiclip screenshot", "take a screenshot"),
                ("mimiclip toggle", "start / stop the buffer"),
                ("mimiclip session", "start / stop recording a session"),
                ("mimiclip show", "bring the window up"),
            ] {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(cmd).font(mono(13.0)).color(PINK()));
                    ui.label(RichText::new(what).color(DIM()));
                });
            }
        });
    }

    fn page_storage(&mut self, ui: &mut egui::Ui) {
        settings::card(ui, "Clips folder", |ui| {
            ui.label(RichText::new(hide::path(&self.cfg.clips_dir)).font(mono(12.5)));
            ui.horizontal(|ui| {
                if theme::ghost_button(ui, "Change…").clicked()
                    && let Some(dir) = rfd::FileDialog::new().set_directory(&self.cfg.clips_dir).pick_folder()
                {
                    self.cfg.clips_dir = dir.clone();
                    self.lib.set_root(dir);
                    self.thumbs.clear();
                    if self.rec.is_running() {
                        self.rec.stop();
                        self.start_buffer();
                    }
                }
                if theme::ghost_button(ui, "Open").clicked() {
                    open_external(&self.cfg.clips_dir);
                }
            });
            ui.add_space(6.0);
            theme::switch(ui, &mut self.cfg.organize_by_game, "Sort new clips into a folder per game");
            ui.add_space(6.0);
            let n = self.lib.clips.len();
            ui.label(
                RichText::new(format!("{n} file{} · {}", if n == 1 { "" } else { "s" }, human_size(self.lib.total_size()))).color(DIM()),
            );
            self.disk_line(ui);
        });
        self.evening_card(ui);
    }

    fn encoders_card(&mut self, ui: &mut egui::Ui) {
        settings::card(ui, "Encoders detected on this PC", |ui| {
            settings::hint(
                ui,
                "MimiClip tries every encoder FFmpeg offers with a tiny test and ticks the ones that work. They're used for exporting, and for recording with the FFmpeg engine.",
            );
            if self.enc_rx.is_some() {
                ui.label(RichText::new("Testing encoders…").color(DIM()));
            } else if self.encoders.is_empty() {
                ui.label(RichText::new("No working encoders found. Is ffmpeg installed?").color(RED()));
            }
            let apis = [
                crate::encoders::Api::Nvenc,
                crate::encoders::Api::Amf,
                crate::encoders::Api::Qsv,
                crate::encoders::Api::Vaapi,
                crate::encoders::Api::Vulkan,
                crate::encoders::Api::Software,
            ];
            egui::Grid::new("enc").num_columns(4).min_row_height(18.0).spacing(theme::GRID).show(ui, |ui| {
                ui.label(RichText::new("API").font(font_bold(12.0)).color(DIM()));
                for c in Codec::ALL {
                    ui.label(RichText::new(c.label()).font(font_bold(12.0)).color(DIM()));
                }
                ui.end_row();
                for api in apis {
                    ui.label(RichText::new(api.label()).font(font_semi(13.0)));
                    for c in Codec::ALL {
                        let list: Vec<&Encoder> = self.encoders.iter().filter(|e| e.api == api && e.codec == c).collect();
                        if list.is_empty() {
                            ui.label(RichText::new("—").color(FAINT()));
                        } else {
                            let devs: Vec<String> = list
                                .iter()
                                .filter_map(|e| {
                                    e.device.as_ref().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().replace("renderD", "GPU "))
                                })
                                .collect();
                            let t = if devs.is_empty() { "✓".to_string() } else { format!("✓ {}", devs.join(", ")) };
                            ui.label(RichText::new(t).color(GREEN()).font(font_semi(12.5)));
                        }
                    }
                    ui.end_row();
                }
            });
            ui.add_space(4.0);
            if theme::ghost_button(ui, "Test again").clicked() {
                self.test_encoders_again();
            }
        });
    }

    fn page_about(&mut self, ui: &mut egui::Ui) {
        settings::card(ui, "", |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(110.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 55.0, WHITE());
                egui::Image::new(&self.brand.angel).corner_radius(theme::corner(55)).paint_at(ui, r);
                ui.painter().circle_stroke(r.center(), 56.0, Stroke::new(3.0, BLUE()));
                ui.painter().circle_stroke(r.center(), 60.0, Stroke::new(2.0, PINK()));
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.add_space(14.0);
                    ui.label(RichText::new("MimiClip").font(font_bold(26.0)));
                    ui.label(RichText::new(format!("Version {} · GPL-3.0-or-later", env!("CARGO_PKG_VERSION"))).color(DIM()));
                    ui.label(RichText::new("A lightweight, open-source game clipper. Made by Mimi.").color(DIM()));
                    let (r, _) = ui.allocate_exact_size(Vec2::new(80.0, 12.0), Sense::hover());
                    theme::ribbon_bands(ui.painter(), r, theme::corner(3));
                    ui.add_space(10.0);
                    if theme::ghost_button(ui, "Watch the welcome tour again").clicked() {
                        self.open_welcome(ui.ctx());
                    }
                });
            });
        });
        settings::card(ui, "Feedback", |ui| self.feedback_card(ui));
    }
}

#[cfg(test)]
mod grid_tests {
    use super::*;

    #[test]
    fn only_rows_on_screen_are_drawn() {
        let g = Grid::fit(1000.0, 230.0);
        assert_eq!(g.cols, 4);
        assert!((g.card(3).right() - 1000.0).abs() < 0.01, "the row fills the width");
        assert_eq!(g.visible(egui::Rangef::new(0.0, g.pitch * 2.5), 100), 0..12);
        assert_eq!(g.visible(egui::Rangef::new(g.pitch * 3.2, g.pitch * 4.8), 100), 12..20);
        assert_eq!(g.visible(egui::Rangef::new(g.pitch * 24.0, g.pitch * 30.0), 98), 96..98, "the last row can be short");
        assert_eq!(g.visible(egui::Rangef::new(-50.0, -10.0), 98), 0..0);
        assert_eq!(g.height(98), g.pitch * 25.0);
        for at in 0..98 {
            let c = g.card(at);
            assert!(g.visible(c.y_range(), 98).contains(&at), "card {at} is drawn whenever any of it can be seen");
        }
        assert_eq!(Grid::fit(100.0, 230.0).cols, 1);
    }

    #[test]
    fn the_buffer_says_how_much_it_holds() {
        assert_eq!(kept(0, 60), "0 of 60 s kept");
        assert_eq!(kept(59, 60), "59 of 60 s kept");
        assert_eq!(kept(60, 60), "Last 60 s kept");
        assert_eq!(kept(86_400, 60), "Last 60 s kept");
    }
}
