use crate::config::{Config, Corner, WebcamLayer};
use crate::dnd::DragOut;
use crate::encoders::{self, Codec, Encoder};
use crate::export::{self, ExportSettings, Fps, Job, Plan, Preset, Res};
use crate::full::{self, Full};
use crate::hold::Hold;
use crate::icons::{self, Icon};
use crate::image_overlay::{self, ImageOverlay};
use crate::library::Clip;
use crate::media::{self, Deck, Glimpses, PlayRequest, Player, Probe, RgbaFrame, SAME, human_size};
use crate::theme::{self, *};
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2};
mod buttons;
mod captions;
mod fx;
mod history;
use crate::config::{GifDither, GifSettings, TrackKind};
use crate::export::{Duck, Look};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const STRIP_N: usize = 14;
const PREVIEW_W: u32 = 1280;
const TOO_FAR: f64 = 3.0;
const NEARER: f64 = 0.05;

#[derive(Clone, Copy)]
struct Shown {
    at: f64,
    sharp: bool,
}

#[derive(Clone, Copy)]
enum Drag {
    Playhead,
    Handle { seg: usize, start: bool },
}

#[derive(Clone, Copy)]
enum OverlayDrag {
    Move(usize),
    Resize(usize),
}

pub fn resize_handle(r: Rect) -> Rect {
    Rect::from_center_size(r.right_bottom(), Vec2::splat(18.0))
}

#[derive(Default)]
pub struct EditorOut {
    pub back: bool,
    pub toasts: Vec<(String, Color32)>,
    pub renamed: Option<(PathBuf, String)>,
    pub favorite: Option<bool>,
    pub exported: Option<PathBuf>,
    pub webcam: Option<WebcamLayer>,
    pub presses: Option<crate::config::PressLook>,
    pub captions: Option<crate::captions::Captions>,
    pub post: bool,
    pub save: bool,
    pub angles: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Finish {
    pub post: Option<&'static str>,
    pub back: &'static str,
    pub saving: Option<f32>,
}

pub struct Editor {
    pub clip: Clip,
    cam: Option<export::CamLayer>,
    cam_still: Arc<Mutex<Option<RgbaFrame>>>,
    cam_tex: Option<TextureHandle>,
    cam_drag: Option<Vec2>,
    noise_level: crate::config::NoiseLevel,
    analysis: Arc<Mutex<Option<Arc<media::Analysis>>>>,
    probe: Probe,
    segments: Vec<(f64, f64, media::Speed)>,
    selected: Option<usize>,
    playhead: f64,
    player: Option<Player>,
    next_player: Option<Player>,
    retiring: Option<(Player, std::time::Instant)>,
    frame_tex: Option<TextureHandle>,
    deck: Deck<PlayRequest>,
    glimpses: Glimpses,
    shown: Option<Shown>,
    strip: Vec<Option<(f64, TextureHandle)>>,
    volumes: Vec<f32>,
    muted: Vec<bool>,
    drag: Option<Drag>,
    title: String,
    favorite: bool,
    settings: ExportSettings,
    preset_ix: usize,
    custom_mb: f64,
    job: Option<Job>,
    result: Option<Result<(PathBuf, u64), String>>,
    share: Option<Share>,
    share_pending_drag: bool,
    dnd_ok: bool,
    overlay_tex: HashMap<PathBuf, Option<TextureHandle>>,
    overlay_sel: Option<usize>,
    overlay_drag: Option<OverlayDrag>,
    preset_name: String,
    preview_frame: Rect,
    fx_state: fx::FxState,
    history: history::History,
    buttons: buttons::Buttons,
    talk: captions::Talk,
    ducking: crate::config::Ducking,
    gif: GifSettings,
    gif_mode: bool,
    export_tab: bool,
    full: Full,
    held: bool,
    watching: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct ShareKey {
    segments: Vec<(f64, f64, media::Speed)>,
    gains: Vec<f32>,
    settings: ExportSettings,
    encoder: Option<String>,
}

struct Share {
    key: ShareKey,
    job: Option<Job>,
    ready: Option<(PathBuf, u64)>,
    error: Option<String>,
}

pub const SHARE_DIR: &str = ".share";

pub fn render_folder(clips_dir: &Path, what: &impl std::fmt::Debug) -> PathBuf {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&format!("{what:?}"), &mut h);
    clips_dir.join(SHARE_DIR).join(format!("{:016x}", std::hash::Hasher::finish(&h)))
}

pub fn clean_temp_files(clips_dir: &Path) {
    let day = std::time::Duration::from_secs(24 * 3600);
    let share = clips_dir.join(SHARE_DIR);
    if !share.is_symlink()
        && let Ok(rd) = std::fs::read_dir(share)
    {
        for e in rd.flatten() {
            let name = e.file_name();
            if !e.file_type().is_ok_and(|t| t.is_dir()) || name.len() != 16 || !name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit) {
                continue;
            }
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > day);
            clean_renders(&e.path(), old);
            if old {
                let _ = std::fs::remove_dir(e.path());
            }
        }
    }
    for file in crate::library::leftovers(clips_dir) {
        let _ = std::fs::remove_file(file);
    }
}

fn clean_renders(dir: &Path, expired: bool) {
    if !dir.is_symlink()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_file())
                && (export::is_partial(&p) || (expired && p.extension().is_some_and(|ext| ext == "mp4" || ext == "gif")))
            {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

#[test]
fn housekeeping_preserves_unrelated_folders_and_symlinks() {
    let home = std::env::temp_dir().join(format!("mimiclip-housekeeping-{}", std::process::id()));
    let (root, outside) = (home.join("clips"), home.join("outside"));
    let share = root.join(SHARE_DIR);
    let unrelated = share.join("personal");
    let render = share.join("0123456789abcdef");
    let game = root.join("Counter-Strike 2");
    for dir in [&unrelated, &outside, &render, &game] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(".mimiclip-1-0.partial.mp4"), b"test").unwrap();
        std::fs::write(dir.join("Ace.mp4"), b"test").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, share.join("fedcba9876543210")).unwrap();
    clean_temp_files(&root);
    assert!(unrelated.join(".mimiclip-1-0.partial.mp4").exists());
    assert!(outside.join(".mimiclip-1-0.partial.mp4").exists());
    assert!(!render.join(".mimiclip-1-0.partial.mp4").exists());
    assert!(!game.join(".mimiclip-1-0.partial.mp4").exists() && game.join("Ace.mp4").exists());
    std::fs::remove_dir_all(home).unwrap();
}

pub use buttons::look_controls;
pub use captions::caption_controls;
#[cfg(windows)]
pub use fx::{area_rect, paint_frame};

pub fn export_name(cfg: &Config, clip: &Clip) -> String {
    let title = clip.title();
    let name = cfg
        .export_name_template
        .replace("{title}", &title)
        .replace("{game}", clip.game())
        .replace("{date}", &jiff::ZonedDateTime::now().strftime("%Y-%m-%d").to_string());
    if name.trim().is_empty() { format!("{title} (edit)") } else { name }
}

pub fn preset_names() -> Vec<&'static str> {
    presets(25.0).into_iter().map(|(n, _, _)| n).collect()
}

pub fn presets(custom: f64) -> Vec<(&'static str, Preset, &'static str)> {
    vec![
        ("Original", Preset::Original, "Recording quality"),
        ("High", Preset::High, "Great for YouTube"),
        ("Medium", Preset::Medium, "Balanced"),
        ("Low", Preset::Low, "Small & quick"),
        ("Discord", Preset::Target(10.0), "Fits the free 10 MB limit"),
        ("Discord Nitro Basic", Preset::Target(50.0), "Up to 50 MB"),
        ("Discord Nitro", Preset::Target(500.0), "Up to 500 MB"),
        ("Custom size", Preset::Target(custom), "Pick a size"),
    ]
}

impl Editor {
    pub fn new(clip: Clip, probe: Probe, cfg: &Config, ctx: &egui::Context) -> Self {
        let n = probe.audio_streams;
        let mic = &cfg.mic_cleanup;
        let denoise = if mic.enabled { export::Denoise::new(mic.level, clip.tracks_of(TrackKind::Mic)) } else { None };
        let duck = if cfg.ducking.enabled { Duck::new(&cfg.ducking, &clip) } else { None };
        let glimpses = Glimpses::new(&clip.path, &probe, STRIP_N, ctx);
        let analysis: Arc<Mutex<Option<Arc<media::Analysis>>>> = Arc::new(Mutex::new(None));
        {
            let (a, path, p, c) = (analysis.clone(), clip.path.clone(), probe.clone(), ctx.clone());
            std::thread::spawn(move || {
                *a.hold() = Some(Arc::new(media::analyze(&path, &p)));
                c.request_repaint();
            });
        }
        let pressed = clip.meta.presses.clone().and_then(|look| {
            let log = Arc::new(crate::presses::PressLog::read(&clip.path)?);
            Some(export::PressLayer { log, look })
        });
        let cam = clip
            .meta
            .webcam
            .clone()
            .map(|layer| export::CamLayer { file: crate::webcam::sidecar(&clip.path), layer })
            .filter(|c| c.file.is_file());
        let cam_still: Arc<Mutex<Option<RgbaFrame>>> = Arc::default();
        if let Some(c) = &cam {
            let (slot, file, c) = (cam_still.clone(), c.file.clone(), ctx.clone());
            std::thread::spawn(move || {
                if let Some(p) = media::probe(&file)
                    && let Some(f) = media::frame_at(&file, (p.duration / 2.0).min(1.0), 320, &p)
                {
                    *slot.hold() = Some(f);
                    c.request_repaint();
                }
            });
        }
        let written = crate::captions::Captions::read(&clip.path);
        if cfg.captions.enabled {
            std::thread::spawn(crate::speech::can_listen);
        }
        let title = clip.title();
        let favorite = clip.meta.favorite;
        let codec = cfg.export_codec;
        let preset_list = presets(25.0);
        let preset_ix = cfg.export_preset.min(preset_list.len() - 1);
        let name = export_name(cfg, &clip);
        Editor {
            noise_level: cfg.mic_cleanup.level,
            segments: vec![(0.0, probe.duration, crate::media::Speed::Normal)],
            selected: Some(0),
            playhead: 0.0,
            player: None,
            next_player: None,
            retiring: None,
            frame_tex: None,
            deck: Deck::new(ctx),
            glimpses,
            shown: None,
            strip: vec![None; STRIP_N],
            analysis,
            volumes: vec![1.0; n],
            muted: vec![false; n],
            drag: None,
            title,
            favorite,
            settings: ExportSettings {
                look: Look {
                    denoise,
                    duck,
                    webcam: cam.clone().filter(|c| c.layer.show),
                    presses: pressed.clone().filter(|p| p.look.show),
                    overlays: cfg
                        .overlay_presets
                        .iter()
                        .filter(|p| p.auto_add && p.overlay.image.is_file())
                        .map(|p| p.overlay.clone())
                        .collect(),
                    captions: written.clone(),
                    ..Default::default()
                },
                gif: None,
                keep_hdr: cfg.hdr.keep_in_exports,
                gentle: false,
                exact: false,
                preset: preset_list[preset_ix].1,
                res: Res::Source,
                fps: Fps::Source,
                codec,
                encoder_key: cfg.export_encoder.clone(),
                audio_kbps: cfg.export_audio_kbps,
                name,
            },
            preset_ix,
            custom_mb: 25.0,
            job: None,
            result: None,
            share: None,
            share_pending_drag: false,
            dnd_ok: false,
            overlay_tex: HashMap::new(),
            overlay_sel: None,
            overlay_drag: None,
            preset_name: String::new(),
            preview_frame: Rect::NOTHING,
            fx_state: Default::default(),
            history: Default::default(),
            buttons: buttons::Buttons { saved: pressed, dragging: false },
            talk: captions::Talk::new(written),
            ducking: cfg.ducking.clone(),
            gif: cfg.gif.clone(),
            gif_mode: false,
            export_tab: false,
            full: Full::default(),
            held: false,
            watching: false,
            cam,
            cam_still,
            cam_tex: None,
            cam_drag: None,
            clip,
            probe,
        }
    }

    fn set_cam(&mut self, layer: WebcamLayer, keep: bool, out: &mut EditorOut) {
        let Some(c) = &mut self.cam else { return };
        c.layer = layer.clone();
        self.settings.look.webcam = Some(c.clone()).filter(|c| c.layer.show);
        if keep {
            out.webcam = Some(layer);
        }
    }

    fn cam_rect(&self, frame: Rect) -> Option<Rect> {
        let c = self.settings.look.webcam.as_ref()?;
        let (x, y, w, h) = export::CamLayer::placement(&c.layer, frame.width(), frame.height());
        Some(Rect::from_min_size(frame.min + Vec2::new(x, y), Vec2::new(w, h)))
    }

    fn paint_cam(&mut self, ui: &egui::Ui, frame: Rect, rect: Rect) {
        if self.cam_tex.is_none()
            && let Some(f) = self.cam_still.hold().take()
        {
            let ci = f.image();
            self.cam_tex = Some(ui.ctx().load_texture("webcam", ci, egui::TextureOptions::LINEAR));
        }
        let painter = ui.painter().with_clip_rect(frame);
        match &self.cam_tex {
            Some(t) => {
                painter.image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                painter.rect_filled(rect, 0.0, BG2());
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Webcam", font_semi(12.0), DIM());
            }
        }
        if self.cam_drag.is_some() {
            theme::stroke_rect(&painter, rect, 0, Stroke::new(1.5, PINK()));
        }
    }

    fn webcam_panel(&mut self, ui: &mut egui::Ui, out: &mut EditorOut) {
        let Some(mut layer) = self.cam.as_ref().map(|c| c.layer.clone()) else { return };
        let before = layer.clone();
        let mut keep = false;
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, "Webcam");
            keep |= theme::switch(ui, &mut layer.show, "Show my webcam").changed();
            ui.add_enabled_ui(layer.show, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Corner");
                    egui::ComboBox::from_id_salt("cam-corner").width(130.0).selected_text(layer.corner.label()).show_ui(ui, |ui| {
                        for c in Corner::ALL {
                            keep |= ui.selectable_value(&mut layer.corner, c, c.label()).changed();
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label("Size");
                    let r =
                        ui.add(egui::Slider::new(&mut layer.size, 0.1..=0.5).custom_formatter(|v, _| format!("{:.0}% wide", v * 100.0)));
                    keep |= r.drag_stopped() || (r.changed() && !r.dragged());
                });
                ui.label(RichText::new("Drag it in the preview to another corner.").font(font(12.0)).color(DIM()));
            });
        });
        if layer != before || keep {
            self.set_cam(layer, keep, out);
        }
    }

    fn angles_panel(&self, ui: &mut egui::Ui) -> bool {
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            let about = "Did a friend record the same moment? Put both clips in one video.";
            let add = fx::fx_head(ui, "Other angles", Some(about), "Add angles…");
            if self.changed() {
                ui.label(RichText::new("It uses the clip without your changes here.").font(font(12.0)).color(PINK()));
            }
            add.clicked()
        })
        .inner
    }

    #[cfg(debug_assertions)]
    pub fn dev_demo(&mut self, export: bool) {
        self.export_tab = export;
        let d = self.dur();
        self.segments = vec![(d * 0.08, d * 0.45, media::Speed::Normal), (d * 0.55, d * 0.9, media::Speed::Four)];
        self.selected = Some(1);
        self.playhead = d * 0.3;
        if self.volumes.len() > 1 {
            self.volumes[1] = 0.6;
        }
        if self.muted.len() > 3 {
            self.muted[3] = true;
        }
        self.preset_ix = 4;
    }

    #[cfg(all(windows, debug_assertions))]
    pub fn dev_state(&self) -> (u8, usize, f64) {
        let picture = self.shown.map_or(0, |s| 1 + u8::from(s.sharp));
        (picture, self.strip.iter().flatten().count(), self.playhead)
    }

    fn dur(&self) -> f64 {
        self.probe.duration.max(0.05)
    }

    fn gains(&self) -> Vec<f32> {
        self.volumes.iter().zip(&self.muted).map(|(v, m)| if *m { 0.0 } else { *v }).collect()
    }

    fn kept(&self) -> f64 {
        export::length(&self.segments)
    }

    fn seg_at(&self, t: f64) -> Option<usize> {
        self.segments.iter().position(|(a, b, _)| t >= *a && t < *b)
    }

    pub fn hush(&mut self) {
        (self.player, self.next_player) = (None, None);
        self.deck.leave();
    }

    #[cfg(all(test, windows))]
    pub fn now(&self) -> (f64, usize, bool) {
        (self.playhead, self.segments.len(), self.is_playing())
    }

    #[cfg(all(test, windows))]
    pub fn paces(&self) -> Vec<f64> {
        self.segments.iter().map(|s| s.2.rate()).collect()
    }

    fn is_playing(&self) -> bool {
        self.player.is_some()
    }

    fn play_from(&mut self, t: f64) {
        (self.player, self.next_player) = (None, None);
        if let Some(cue) = self.cue(t) {
            self.playhead = cue.start;
            self.player = Some(self.deck.play(&cue, Player::start));
        }
    }

    fn cue(&self, t: f64) -> Option<PlayRequest> {
        match self.segments.iter().find(|(_, b, _)| t < *b - 0.05) {
            Some((a, b, _)) => self.request(t.max(*a), *b),
            None => self.segments.first().and_then(|(a, b, _)| self.request(*a, *b)),
        }
    }

    fn request(&self, start: f64, end: f64) -> Option<PlayRequest> {
        let gains = self.gains();
        let duck = self.settings.look.duck.clone().and_then(|mut d| {
            d.voices.retain(|v| gains.get(*v).is_some_and(|g| *g > 0.001));
            (!d.voices.is_empty()).then_some(d)
        });
        Some(PlayRequest {
            path: self.clip.path.clone(),
            start,
            end,
            speed: self.segments[self.seg_at(start)?].2,
            width: self.wide(),
            src: self.probe.clone(),
            fps: self.probe.fps,
            volumes: gains,
            duck,
        })
    }

    fn wide(&self) -> u32 {
        self.probe.width.min(if self.full.is_on() { full::WIDTH } else { PREVIEW_W })
    }

    fn flip_full(&mut self) {
        let before = self.wide();
        self.full.flip();
        self.sharpen(before);
    }

    pub fn watch(&mut self) {
        self.watching = true;
        self.full.flip();
        self.play_from(0.0);
    }

    fn sharpen(&mut self, before: u32) {
        self.select_picture(None);
        self.fx_state.pick = None;
        if self.wide() != before && self.is_playing() {
            self.play_from(self.playhead);
        }
    }

    fn full_view(&mut self, ctx: &egui::Context) {
        full::area(ctx).show(ctx, |ui| {
            let (screen, resp) = self.full.stage(ui);
            let aspect = self.probe.width as f32 / self.probe.height.max(1) as f32;
            let crop = self.settings.look.crop;
            let frame = full::fit(screen, if crop.is_some() { 9.0 / 16.0 } else { aspect });
            let video = crop.map_or(frame, |x| {
                let wide = frame.height() * aspect;
                Rect::from_min_size(frame.min - Vec2::new((wide - frame.width()).max(0.0) * x, 0.0), Vec2::new(wide, frame.height()))
            });
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(frame));
            inside.set_clip_rect(frame);
            if let Some(t) = &self.frame_tex {
                egui::Image::new(t).paint_at(&inside, video);
            }
            self.paint_zoomed(&inside, video, frame);
            if let Some(r) = self.cam_rect(frame) {
                self.paint_cam(&inside, frame, r);
            }
            self.paint_buttons(&inside, frame);
            let pictures = self.picture_rects(frame);
            self.paint_pictures(&inside, frame, &pictures);
            self.paint_captions(&inside, frame);
            if resp.clicked() {
                self.toggle_play();
            }
            if resp.double_clicked() {
                self.flip_full();
            }
            let Some(lit) = self.full.lit(ctx, !self.is_playing() && !self.held) else { return };
            full::words(&mut full::bar(ui, screen, lit, true), &self.clip.title(), "");
            self.full_controls(&mut full::bar(ui, screen, lit, false));
        });
    }

    fn full_controls(&mut self, ui: &mut egui::Ui) {
        let (ink, back) = (theme::on_dark(), Color32::from_black_alpha(90));
        let icon = if self.is_playing() { Icon::Pause } else { Icon::Play };
        if icons::button(ui, icon, "Play or pause (space)", 26.0, ink, back).clicked() {
            self.toggle_play();
        }
        let (dur, mut t) = (self.dur(), self.playhead);
        ui.label(RichText::new(format!("{} / {}", media::clock(t), media::clock(dur))).font(mono(12.0)).color(ink));
        let marks: Vec<f64> = self.clip.meta.marks.iter().map(|m| dur - m).filter(|m| (0.0..=dur).contains(m)).collect();
        let wide = ui.available_width() - 46.0;
        let r = theme::rail(ui, &mut t, dur, &marks, wide);
        if r.drag_started() {
            self.held = self.player.take().is_some();
        }
        if r.dragged() {
            self.playhead = t;
        } else if r.drag_stopped() && std::mem::take(&mut self.held) {
            self.play_from(t);
        } else if r.changed() {
            self.seek(t);
        }
        if icons::button(ui, Icon::Small, "Leave full screen (Esc)", 26.0, ink, back).clicked() {
            self.flip_full();
        }
    }

    fn picture_rects(&self, frame: Rect) -> Vec<Rect> {
        let place = |o: &image_overlay::ImageOverlay| {
            let (x, y, w, h) = image_overlay::placement(o, frame.width(), frame.height());
            Rect::from_min_size(frame.min + Vec2::new(x, y), Vec2::new(w, h))
        };
        self.settings.look.overlays.iter().map(place).collect()
    }

    fn toggle_play(&mut self) {
        if self.is_playing() {
            self.player = None;
        } else {
            self.play_from(self.goes_on_at());
        }
    }

    fn goes_on_at(&self) -> f64 {
        let at_end = self.segments.last().is_none_or(|(_, b, _)| self.playhead >= b - 0.1);
        if at_end { self.segments.first().map_or(0.0, |s| s.0) } else { self.playhead }
    }

    fn seek(&mut self, t: f64) {
        self.playhead = t.clamp(0.0, self.dur());
        if self.is_playing() {
            let p = self.playhead;
            self.play_from(p);
        }
    }

    fn split(&mut self) -> bool {
        let t = self.playhead;
        if let Some(i) = self.seg_at(t) {
            let (a, b, speed) = self.segments[i];
            if t - a > 0.2 && b - t > 0.2 {
                self.segments[i] = (a, t, speed);
                self.segments.insert(i + 1, (t, b, speed));
                self.selected = Some(i + 1);
                if self.is_playing() {
                    self.play_from(t);
                }
                return true;
            }
        }
        false
    }

    fn delete_selected(&mut self) -> bool {
        if self.segments.len() <= 1 {
            return false;
        }
        if let Some(i) = self.selected.filter(|i| *i < self.segments.len()) {
            self.player = None;
            self.next_player = None;
            self.drag = None;
            self.segments.remove(i);
            self.selected = None;
            return true;
        }
        false
    }

    fn update_frames(&mut self, ctx: &egui::Context) {
        let mut next_seg: Option<f64> = None;
        let mut stop = false;
        if let Some((at, f)) = self.player.as_ref().and_then(Player::take_frame) {
            self.playhead = at;
            self.set_frame(ctx, f, Shown { at, sharp: true }, false);
        }
        if self.player.is_none() {
            self.next_player = None;
        }
        if self.retiring.as_ref().is_some_and(|(_, t)| t.elapsed() > std::time::Duration::from_millis(300)) {
            self.retiring = None;
        }
        if let Some(p) = &self.player {
            let cur_end = self.segments.iter().find(|(a, b, _)| p.start_pos >= *a - 0.01 && p.start_pos < *b).map(|s| s.1);
            let next = cur_end.and_then(|e| self.segments.iter().find(|(a, _, _)| *a >= e - 0.01).copied());
            if self.next_player.is_none()
                && let (Some(e), Some((na, nb, _))) = (cur_end, next)
                && let Some(at) = p.wall_time_of(e)
                && at.saturating_duration_since(std::time::Instant::now()) < std::time::Duration::from_millis(crate::media::CUT_PREROLL_MS)
            {
                self.next_player = self.request(na, nb).map(|cue| Player::start(&cue, ctx));
                if let Some(n) = &self.next_player {
                    n.schedule(at);
                }
            }
            if p.is_finished() {
                if self.next_player.is_some() {
                    self.retiring = self.player.take().map(|p| (p, std::time::Instant::now()));
                    self.player = self.next_player.take();
                } else {
                    match next {
                        Some((n, _, _)) => next_seg = Some(n),
                        None => stop = true,
                    }
                }
            }
            ctx.request_repaint_after(self.player.as_ref().map_or_else(Default::default, crate::media::Player::next_change));
        }
        if let Some(t) = next_seg {
            self.play_from(t);
        } else if stop {
            self.player = None;
            if let Some((_, b, _)) = self.segments.last() {
                self.playhead = *b;
            }
        }

        if !self.is_playing() {
            self.rest(ctx);
            self.redraw_hidden(ctx);
        }
        for (i, (slot, t)) in self.strip.iter_mut().zip(media::places(STRIP_N, self.probe.duration)).enumerate() {
            let far = slot.as_ref().map_or(f64::INFINITY, |(at, _)| (at - t).abs());
            if let Some((at, f)) = self.glimpses.near(t, far) {
                *slot = Some((at, ctx.load_texture(format!("strip{i}"), f.image(), egui::TextureOptions::LINEAR)));
            }
        }
    }

    fn rest(&mut self, ctx: &egui::Context) {
        let (at, cue, far) = (self.playhead, self.cue(self.goes_on_at()), |t: f64| (t - self.playhead).abs());
        let still = media::still_at(&self.clip.path, at, self.wide(), &self.probe);
        if let Some((t, f)) = self.deck.rest(at, cue, Player::start, still)
            && (far(t) <= SAME || self.shown.is_none_or(|s| far(t) < far(s.at)))
        {
            return self.set_frame(ctx, f, Shown { at: t, sharp: true }, true);
        }
        let better = self.shown.map_or(TOO_FAR, |s| if s.sharp { far(s.at) - NEARER } else { far(s.at) });
        if let Some((t, f)) = self.glimpses.near(at, better.min(TOO_FAR)) {
            self.set_frame(ctx, f, Shown { at: t, sharp: false }, true);
        }
    }

    fn set_frame(&mut self, ctx: &egui::Context, mut f: RgbaFrame, shown: Shown, still: bool) {
        let effects = &self.settings.look.effects;
        self.shown = Some(shown);
        self.fx_state.raw = still.then(|| f.clone());
        if !effects.hides.is_empty() {
            effects.hide_in(&mut f, self.playhead, self.probe.fps);
        }
        self.fx_state.drawn.clone_from(&effects.hides);
        match &mut self.frame_tex {
            Some(t) if t.resolution() == [f.w, f.h] => t.set(f.image(), egui::TextureOptions::LINEAR),
            _ => self.frame_tex = Some(ctx.load_texture("preview", f.image(), egui::TextureOptions::LINEAR)),
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        encoders: &[Encoder],
        cfg: &mut Config,
        dnd: Option<&mut DragOut>,
        finish: Finish,
    ) -> EditorOut {
        let mut out = EditorOut::default();
        let ctx = ui.ctx().clone();
        let before = self.wide();
        if self.full.leaves(&ctx) {
            self.sharpen(before);
        }
        self.update_frames(&ctx);
        self.poll_job(&mut out);
        self.poll_talk(&ctx, &cfg.captions);
        if ctx.text_edit_focused() && ctx.input(|i| i.pointer.any_pressed()) {
            self.keep_captions(ui, true, &mut out);
            self.note_edit(ui, cfg.editor.undo_steps, true);
        }

        if !ctx.egui_wants_keyboard_input() {
            let (undo, redo) = ctx.input(|i| {
                let z = i.modifiers.command && i.key_pressed(egui::Key::Z);
                (z && !i.modifiers.shift, (z && i.modifiers.shift) || (i.modifiers.command && i.key_pressed(egui::Key::Y)))
            });
            let edits = !self.full.is_on();
            if edits && (undo || redo) {
                self.step_history(undo, &mut out);
            }
            let (space, s, del, left, right, shift, home, end) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Space),
                    i.key_pressed(egui::Key::S) && !i.modifiers.command,
                    i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                    i.modifiers.shift,
                    i.key_pressed(egui::Key::Home),
                    i.key_pressed(egui::Key::End),
                )
            });
            if space {
                self.toggle_play();
            }
            if full::pressed(&ctx, true) {
                self.flip_full();
            }
            if edits && s && !self.split() {
                out.toasts.push(("Move the playhead inside a section to split it".into(), PINK()));
            }
            if edits && del && self.valid_pick().is_some() {
                self.remove_picked();
            } else if edits && del && !self.delete_selected() {
                out.toasts.push(("Select a section to remove (at least one must stay)".into(), PINK()));
            }
            let step = if shift { 5.0 } else { 1.0 };
            if left {
                let t = self.playhead - step;
                self.seek(t);
            }
            if right {
                let t = self.playhead + step;
                self.seek(t);
            }
            if home {
                let t = self.segments.first().map_or(0.0, |s| s.0);
                self.seek(t);
            }
            if end {
                let t = self.segments.last().map_or(0.0, |s| s.1);
                self.seek(t);
            }
        }

        self.header(ui, finish.back, &mut out);
        ui.add_space(12.0);

        egui::Panel::right("export_panel")
            .exact_size(340.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 0, top: 0, bottom: 0 }))
            .show(ui, |ui| {
                self.sync_export();
                if cfg.editor.tabs {
                    self.panel_tabs(ui);
                    ui.add_space(4.0);
                }
                egui::Panel::bottom("export_button")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 0, top: 10, bottom: 0 }))
                    .show(ui, |ui| {
                        if cfg.editor.tabs && self.export_tab {
                            self.export_button(ui, encoders, cfg);
                        } else {
                            self.finish_buttons(ui, finish, &mut out);
                        }
                    });
                let (edit, export) = if cfg.editor.tabs { (!self.export_tab, self.export_tab) } else { (true, true) };
                theme::page(ui, egui::ScrollArea::vertical().id_salt(("editor-panel", edit, export)), |ui| {
                    self.share_chip(ui, encoders, cfg, &mut out, dnd);
                    ui.add_space(4.0);
                    if edit {
                        self.mixer(ui);
                        ui.add_space(4.0);
                        self.zoom_panel(ui, &cfg.editor);
                        ui.add_space(4.0);
                        self.hide_panel(ui, &cfg.editor);
                        ui.add_space(4.0);
                        if cfg.captions.enabled || !self.lines().is_empty() {
                            self.captions_panel(ui, &mut cfg.captions);
                            ui.add_space(4.0);
                        }
                        self.images_panel(ui, cfg, &mut out);
                        ui.add_space(4.0);
                        if self.cam.is_some() {
                            self.webcam_panel(ui, &mut out);
                            ui.add_space(4.0);
                        }
                        if self.buttons.saved.is_some() {
                            self.buttons_panel(ui, &mut out);
                            ui.add_space(4.0);
                        }
                        if cfg.mix.angles {
                            out.angles = self.angles_panel(ui);
                            ui.add_space(4.0);
                        }
                    }
                    if export {
                        self.export_panel(ui, encoders, cfg);
                    }
                });
            });

        egui::CentralPanel::no_frame().show(ui, |ui| {
            theme::click_ends_typing(ui);
            let timeline_h = 150.0 + self.lanes_height() + if self.lanes_height() > 0.0 { 6.0 } else { 0.0 };
            let avail = ui.available_size();
            let ph = (avail.y - timeline_h).max(160.0);
            let pw = avail.x;
            let aspect = self.probe.width as f32 / self.probe.height.max(1) as f32;
            let (vw, vh) = if pw / ph > aspect { (ph * aspect, ph) } else { (pw, pw / aspect) };
            let (area, resp) = ui.allocate_exact_size(Vec2::new(pw, vh), Sense::click_and_drag());
            let vrect = Rect::from_center_size(area.center(), Vec2::new(vw, vh));
            let frame = self.settings.look.crop.map_or(vrect, |x| {
                let width = vh * 9. / 16.;
                Rect::from_min_size(vrect.min + Vec2::new((vw - width).max(0.) * x, 0.), Vec2::new(width, vh))
            });
            let picture_rects = self.picture_rects(frame);
            let picture_at = |p: Pos2| picture_rects.iter().rposition(|r| r.contains(p));
            let cam_rect = self.cam_rect(frame);
            if resp.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = ui.input(|i| i.pointer.press_origin())
            {
                if self.fx_grab(p, vrect, frame) {
                    self.select_picture(None);
                }
                let taken = self.fx_state.frame_drag.is_some();
                let corner =
                    self.overlay_sel.filter(|_| !taken).filter(|&s| picture_rects.get(s).is_some_and(|r| resize_handle(*r).contains(p)));
                self.overlay_drag = corner.map(OverlayDrag::Resize).or_else(|| picture_at(p).filter(|_| !taken).map(OverlayDrag::Move));
                if let Some(OverlayDrag::Move(i) | OverlayDrag::Resize(i)) = self.overlay_drag {
                    self.select_picture(Some(i));
                } else if taken {
                } else if let Some(r) = cam_rect.filter(|r| r.contains(p)) {
                    self.cam_drag = Some(p - r.min);
                } else if self.buttons_rect(frame).is_some_and(|r| r.contains(p)) {
                    self.buttons.dragging = true;
                } else if self.captions_rect().is_some_and(|r| r.contains(p)) {
                    self.talk.dragging = true;
                } else if self.settings.look.crop.is_none() {
                    self.share_pending_drag = true;
                }
            }
            if self.fx_state.frame_drag.is_some() {
                self.fx_dragged(resp.drag_delta(), vrect, frame);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if resp.drag_stopped() || !resp.dragged() {
                    self.fx_state.frame_drag = None;
                }
            }
            self.drag_buttons(ui, &resp, frame, &mut out);
            self.drag_captions(ui, &resp, frame);
            if let Some(grab) = self.cam_drag {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if resp.drag_stopped() || !resp.dragged() {
                    self.cam_drag = None;
                    if let (Some(p), Some(r), Some(c)) = (ui.input(|i| i.pointer.latest_pos()), cam_rect, &self.cam) {
                        let middle = p - grab + r.size() / 2.0;
                        let corner = match (middle.y < frame.center().y, middle.x < frame.center().x) {
                            (true, true) => Corner::TopLeft,
                            (true, false) => Corner::TopRight,
                            (false, true) => Corner::BottomLeft,
                            (false, false) => Corner::BottomRight,
                        };
                        let layer = WebcamLayer { corner, ..c.layer.clone() };
                        self.set_cam(layer, true, &mut out);
                    }
                }
            }
            if let Some(drag) = self.overlay_drag {
                let d = resp.drag_delta();
                match drag {
                    OverlayDrag::Move(i) => {
                        if let Some(o) = self.settings.look.overlays.get_mut(i) {
                            o.x = (o.x + d.x / frame.width()).clamp(0., 1.);
                            o.y = (o.y + d.y / frame.height()).clamp(0., 1.);
                        }
                    }
                    OverlayDrag::Resize(i) => {
                        if let Some(o) = self.settings.look.overlays.get_mut(i) {
                            o.size = (o.size + d.x * 2. / frame.width()).clamp(image_overlay::MIN_SIZE, 1.);
                        }
                    }
                }
                ui.ctx().set_cursor_icon(match drag {
                    OverlayDrag::Move(_) => egui::CursorIcon::Grabbing,
                    OverlayDrag::Resize(_) => egui::CursorIcon::ResizeNwSe,
                });
                if resp.drag_stopped() || !resp.dragged() {
                    self.overlay_drag = None;
                }
            }
            ui.painter().rect_filled(vrect, theme::corner(R_LG), Color32::BLACK);
            if let Some(t) = &self.frame_tex {
                egui::Image::new(t).corner_radius(theme::corner(R_LG)).paint_at(ui, vrect);
            }
            theme::stroke_rect(ui.painter(), vrect, R_LG, Stroke::new(1.0, LINE()));
            self.paint_zoomed(ui, vrect, frame);
            if let Some(x) = &mut self.settings.look.crop {
                let width = vh * 9. / 16.;
                let travel = (vw - width).max(0.);
                if resp.dragged()
                    && travel > 0.
                    && self.overlay_drag.is_none()
                    && self.cam_drag.is_none()
                    && !self.buttons.dragging
                    && !self.talk.dragging
                    && self.fx_state.frame_drag.is_none()
                {
                    *x = (*x + resp.drag_delta().x / travel).clamp(0., 1.);
                }
                resp.clone().on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                let crop = Rect::from_min_size(vrect.min + Vec2::new(travel * *x, 0.), Vec2::new(width, vh));
                for mask in [Rect::from_min_max(vrect.min, crop.left_bottom()), Rect::from_min_max(crop.right_top(), vrect.max)] {
                    ui.painter().rect_filled(mask, 0., Color32::from_black_alpha(170));
                }
                theme::stroke_rect(ui.painter(), crop, 0, Stroke::new(2., theme::on_dark()));
            } else if !self.is_playing() && resp.hovered() && self.valid_pick().is_none() {
                ui.painter().circle_filled(vrect.center(), 32.0, Color32::from_black_alpha(160));
                icons::paint(ui.painter(), Icon::Play, vrect.center() + Vec2::new(3.0, 0.0), 26.0, theme::on_dark());
            }
            if self.settings.look.crop.is_none() && self.dnd_ok && resp.hovered() && self.valid_pick().is_none() {
                let g = ui.painter().layout_no_wrap("Drag the video into any app to share".into(), font_semi(12.0), theme::on_dark());
                let pr =
                    Rect::from_min_size(vrect.left_bottom() + Vec2::new(12.0, -12.0 - g.size().y - 10.0), g.size() + Vec2::new(34.0, 10.0));
                ui.painter().rect_filled(pr, theme::corner(255), Color32::from_black_alpha(190));
                icons::paint(ui.painter(), Icon::Share, pr.left_center() + Vec2::new(14.0, 0.0), 12.0, BLUE());
                ui.painter().galley(pr.min + Vec2::new(26.0, 5.0), g, theme::on_dark());
            }
            self.preview_frame = frame;
            if let Some(r) = self.cam_rect(frame) {
                let r = match (self.cam_drag, ui.input(|i| i.pointer.latest_pos())) {
                    (Some(grab), Some(p)) => Rect::from_min_size(p - grab, r.size()),
                    _ => r,
                };
                self.paint_cam(ui, frame, r);
            }
            self.paint_buttons(ui, frame);
            self.paint_pictures(ui, frame, &picture_rects);
            self.paint_captions(ui, frame);
            self.paint_fx_handles(ui, vrect, frame);
            let hover = resp.hover_pos();
            if self.overlay_drag.is_none()
                && self.fx_state.frame_drag.is_none()
                && self.cam_drag.is_none()
                && let Some(p) = hover
            {
                let on_corner = self.overlay_sel.and_then(|s| picture_rects.get(s)).is_some_and(|r| resize_handle(*r).contains(p));
                if let Some(icon) = self.fx_cursor(p, vrect, frame) {
                    ui.ctx().set_cursor_icon(icon);
                } else if on_corner {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                } else if picture_at(p).is_some()
                    || [cam_rect, self.buttons_rect(frame), self.captions_rect()].iter().flatten().any(|r| r.contains(p))
                {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
            if resp.clicked() {
                let at = resp.interact_pointer_pos();
                let picked = self.valid_pick();
                if let Some(i) = at.and_then(picture_at) {
                    self.fx_state.pick = None;
                    self.select_picture(Some(i));
                } else if let Some(hide) = at.and_then(|p| self.hide_under(p, vrect)) {
                    self.select_picture(None);
                    self.fx_state.pick = Some(hide);
                } else {
                    self.select_picture(None);
                    self.fx_state.pick = None;
                    if picked.is_none() || self.is_playing() {
                        self.toggle_play();
                    }
                    if resp.double_clicked() {
                        self.flip_full();
                    }
                }
            }
            ui.add_space(12.0);
            self.transport(ui);
            ui.add_space(8.0);
            self.timeline(ui);
            ui.add_space(6.0);
            self.effect_lanes(ui);
            self.tools(ui, &mut out);
        });
        if self.full.is_on() {
            self.full_view(&ctx);
        }
        out.back |= self.watching && !self.full.is_on();
        let leaving = out.back || out.post || out.save;
        self.keep_captions(ui, leaving, &mut out);
        self.note_edit(ui, cfg.editor.undo_steps, leaving);
        out
    }

    fn panel_tabs(&mut self, ui: &mut egui::Ui) {
        let export = match &self.job {
            Some(job) => format!("Export · {:.0}%", job.progress() * 100.0),
            None => "Export".into(),
        };
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
            for (tab, name) in [(false, "Edit".to_string()), (true, export)] {
                if theme::tab(ui, width, &name, self.export_tab == tab).clicked() {
                    self.export_tab = tab;
                }
            }
        });
    }

    fn sync_export(&mut self) {
        let list = presets(self.custom_mb);
        self.settings.gif = self.gif_mode.then(|| self.gif.clone());
        self.settings.preset = list[self.preset_ix.min(list.len() - 1)].1;
    }

    pub fn edit(&self) -> export::Edit {
        export::Edit { segments: self.segments.clone(), volumes: self.gains(), settings: self.settings.clone() }
    }

    pub fn changed(&self) -> bool {
        self.history.changed() || !self.settings.look.overlays.is_empty()
    }

    pub fn is_exporting(&self) -> bool {
        self.job.is_some() || self.share.as_ref().is_some_and(|s| s.job.is_some())
    }

    fn finish_buttons(&mut self, ui: &mut egui::Ui, how: Finish, out: &mut EditorOut) {
        if let Some(done) = how.saving {
            ui.label(RichText::new(format!("Saving your edit · {:.0} %", done * 100.0)).font(font(12.0)).color(DIM()));
            progress_bar(ui, done);
        }
        let ready = how.saving.is_none() && self.changed();
        let about = "Makes a new clip in your library. The one you started from stays as it is.";
        let Some(post) = how.post else {
            let save = theme::wide_button(ui, "Save as a clip", GREEN(), ready);
            out.save = save.on_hover_text(about).on_disabled_hover_text("Change something first").clicked();
            return;
        };
        ui.columns(2, |half| {
            half[0].spacing_mut().interact_size.y = theme::TALL;
            let save = theme::wide_ghost_if(&mut half[0], ready, "Save as a clip");
            out.save = save.on_hover_text(about).on_disabled_hover_text("Change something first").clicked();
            let post = theme::wide_button(&mut half[1], post, PINK(), true);
            out.post = post.on_hover_text("Goes with everything you changed here. The clip itself stays as it is.").clicked();
        });
    }

    fn header(&mut self, ui: &mut egui::Ui, back: &str, out: &mut EditorOut) {
        ui.horizontal(|ui| {
            if theme::ghost_button(ui, back).clicked() {
                out.back = true;
            }
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (star, color) = if self.favorite { ("★", PINK()) } else { ("☆", DIM()) };
                if theme::tinted_button(ui, star, color)
                    .on_hover_text(if self.favorite { "Remove from favourites" } else { "Add to favourites" })
                    .clicked()
                {
                    self.favorite = !self.favorite;
                    out.favorite = Some(self.favorite);
                }
                ui.label(
                    RichText::new(format!(
                        "{}×{} · {:.0} fps · {} · {}",
                        self.probe.width,
                        self.probe.height,
                        self.probe.fps,
                        self.probe.vcodec.to_uppercase(),
                        human_size(self.clip.size)
                    ))
                    .font(mono(12.0))
                    .color(DIM()),
                );
                if !self.clip.is_export {
                    theme::pill(ui, self.clip.game(), BG0(), BLUE());
                }
                let r = theme::title_field(ui, &mut self.title);
                if r.lost_focus() && self.title.trim() != self.clip.title() {
                    out.renamed = Some((self.clip.path.clone(), self.title.trim().to_string()));
                    self.clip.meta.title = self.title.trim().to_string();
                }
            });
        });
    }

    fn transport(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if theme::play_button(ui, self.is_playing()).clicked() {
                self.toggle_play();
            }
            ui.add_space(6.0);
            ui.label(RichText::new(format!("{} / {}", media::clock(self.playhead), media::clock(self.dur()))).font(mono(14.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icons::button(ui, Icon::Full, "Full screen (F11)", 30.0, DIM(), BG2()).clicked() {
                    self.flip_full();
                }
                ui.add_space(4.0);
                let kept = self.kept();
                ui.label(RichText::new(media::human_time(kept)).font(mono(14.0)).color(PINK()));
                ui.label(RichText::new("Clip length").color(DIM()));
            });
        });
    }

    fn timeline(&mut self, ui: &mut egui::Ui) {
        let h = 66.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click_and_drag());
        let dur = self.dur();
        let x_of = |t: f64| rect.left() + (t / dur) as f32 * rect.width();
        let t_of = |x: f32| (((x - rect.left()) / rect.width()) as f64 * dur).clamp(0.0, dur);
        let p = ui.painter_at(rect.expand(10.0));

        p.rect_filled(rect, theme::corner(R_MD), BG2());
        let sw = rect.width() / STRIP_N as f32;
        for (i, small) in self.strip.iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(rect.left() + sw * i as f32, rect.top()), Vec2::new(sw + 0.5, h));
            if let Some((_, t)) = small {
                let ts = t.resolution_vec2();
                let scale = (r.width() / ts.x).max(r.height() / ts.y);
                let shown = Vec2::new(r.width() / (ts.x * scale), r.height() / (ts.y * scale));
                let uv = Rect::from_center_size(Pos2::new(0.5, 0.5), shown);
                let mut cr = CornerRadius::ZERO;
                if i == 0 {
                    cr.nw = crate::themes::rounded(R_MD);
                    cr.sw = crate::themes::rounded(R_MD);
                }
                if i == STRIP_N - 1 {
                    cr.ne = crate::themes::rounded(R_MD);
                    cr.se = crate::themes::rounded(R_MD);
                }
                egui::Image::new(t).uv(uv).corner_radius(cr).paint_at(ui, r);
            }
        }

        let analysis = self.analysis.hold().clone();
        if let Some(a) = &analysis
            && a.peaks.iter().any(|p| !p.is_empty())
        {
            let band = 26.0;
            let wave = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - band), rect.max);
            theme::vgradient(&p, wave, Color32::TRANSPARENT, Color32::from_black_alpha(170));
            let gains = self.gains();
            let cols = (rect.width() / 2.0).max(1.0) as usize;
            for c in 0..cols {
                let b0 = c * media::WAVE_BUCKETS / cols;
                let b1 = ((c + 1) * media::WAVE_BUCKETS / cols).max(b0 + 1).min(media::WAVE_BUCKETS);
                let level: f32 = a
                    .peaks
                    .iter()
                    .zip(&gains)
                    .map(|(pk, g)| pk.get(b0..b1).map_or(0.0, |s| s.iter().cloned().fold(0.0, f32::max)) * g)
                    .sum::<f32>()
                    .min(1.0);
                let hgt = level.sqrt() * (band - 4.0);
                if hgt >= 0.5 {
                    let x = rect.left() + c as f32 * 2.0 + 1.0;
                    p.line_segment(
                        [Pos2::new(x, rect.bottom() - 2.0), Pos2::new(x, rect.bottom() - 2.0 - hgt)],
                        Stroke::new(1.4, theme::on_dark().gamma_multiply(0.75)),
                    );
                }
            }
        }

        let mut gaps = vec![];
        let mut cur = 0.0;
        for (a, b, _) in &self.segments {
            if *a > cur + 0.001 {
                gaps.push((cur, *a));
            }
            cur = *b;
        }
        if cur < dur - 0.001 {
            gaps.push((cur, dur));
        }
        for (a, b) in gaps {
            let r = Rect::from_x_y_ranges(x_of(a)..=x_of(b), rect.y_range());
            p.rect_filled(r, 0.0, Color32::from_black_alpha(200));
            let mut x = r.left() - h;
            while x < r.right() {
                let a = Pos2::new(x.max(r.left()), r.bottom() - (x.max(r.left()) - x));
                let bx = (x + h).min(r.right());
                let b = Pos2::new(bx, r.bottom() - (bx - x));
                p.line_segment([a, b], Stroke::new(1.0, Color32::from_white_alpha(14)));
                x += 9.0;
            }
        }

        let pointer = ui.input(|i| i.pointer.hover_pos());
        let mut near_handle = None;
        for (i, (a, b, speed)) in self.segments.iter().enumerate() {
            let r = Rect::from_x_y_ranges(x_of(*a)..=x_of(*b), rect.y_range());
            let sel = self.selected == Some(i);
            if *speed != media::Speed::Normal && r.width() > 60. {
                let words = p.layout_no_wrap(format!("{}×", speed.rate()), font_bold(14.), theme::on_dark());
                let back = Rect::from_center_size(r.center(), words.size() + Vec2::new(16.0, 6.0));
                p.rect_filled(back, theme::corner(255), Color32::from_black_alpha(170));
                p.galley(back.min + Vec2::new(8.0, 3.0), words, theme::on_dark());
            }
            p.rect_stroke(
                r,
                theme::corner(R_SM),
                Stroke::new(if sel { 2.5 } else { 1.5 }, if sel { WHITE() } else { BLUE().gamma_multiply(0.8) }),
                egui::StrokeKind::Inside,
            );
            for (start, x, col) in [(true, r.left(), BLUE()), (false, r.right(), PINK())] {
                let hr = if start {
                    Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(9.0, h))
                } else {
                    Rect::from_min_size(Pos2::new(x - 9.0, rect.top()), Vec2::new(9.0, h))
                };
                let cr = if start {
                    CornerRadius { ne: 0, se: 0, ..theme::corner(R_SM) }
                } else {
                    CornerRadius { nw: 0, sw: 0, ..theme::corner(R_SM) }
                };
                p.rect_filled(hr, cr, col);
                for k in [-6.0, 0.0, 6.0] {
                    p.line_segment([hr.center() + Vec2::new(0.0, k - 2.0), hr.center() + Vec2::new(0.0, k + 2.0)], Stroke::new(1.2, BG0()));
                }
                if let Some(pp) = pointer
                    && hr.expand2(Vec2::new(5.0, 0.0)).contains(pp)
                    && near_handle.is_none()
                {
                    near_handle = Some((i, start));
                }
            }
        }

        if let Some(a) = &analysis {
            let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.expand2(Vec2::new(0.0, 6.0)).contains(*p));
            for d in &a.drops {
                let r = Rect::from_x_y_ranges(x_of(d.start)..=x_of(d.end).max(x_of(d.start) + 3.0), rect.top()..=rect.top() + 4.0);
                p.rect_filled(r, theme::corner(2), RED().gamma_multiply(0.9));
                if let Some(h) = hover
                    && h.y < rect.top() + 14.0
                    && (r.left() - 3.0..=r.right() + 3.0).contains(&h.x)
                {
                    egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique("drop-tip"), egui::PopupAnchor::Pointer)
                        .show(|ui| {
                            ui.label(format!(
                                "Dropped frames: about {:.0} fps here instead of {:.0}.\nThe game or PC was running slow while recording.",
                                d.fps, self.probe.fps
                            ));
                        });
                }
            }
        }

        for m in &self.clip.meta.marks {
            let t = dur - m;
            if !(0.0..=dur).contains(&t) {
                continue;
            }
            let x = x_of(t);
            let mut y = rect.top() + 4.0;
            while y < rect.bottom() - 2.0 {
                p.line_segment(
                    [Pos2::new(x, y), Pos2::new(x, (y + 4.0).min(rect.bottom()))],
                    Stroke::new(1.5, theme::playhead().gamma_multiply(0.85)),
                );
                y += 7.0;
            }
            let c = Pos2::new(x, rect.bottom() + 1.0);
            let d = 5.0;
            p.add(egui::Shape::convex_polygon(
                vec![c + Vec2::new(0.0, -d), c + Vec2::new(d, 0.0), c + Vec2::new(0.0, d), c + Vec2::new(-d, 0.0)],
                theme::playhead(),
                Stroke::new(1.5, PINK()),
            ));
        }

        theme::draw_playhead(&p, x_of(self.playhead), rect.y_range());

        if near_handle.is_some() || matches!(self.drag, Some(Drag::Handle { .. })) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        if resp.drag_started() {
            self.drag = Some(match near_handle {
                Some((seg, start)) => {
                    self.player = None;
                    self.selected = Some(seg);
                    Drag::Handle { seg, start }
                }
                None => Drag::Playhead,
            });
        }
        if resp.dragged()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let t = t_of(pos.x);
            match self.drag {
                Some(Drag::Playhead) => {
                    self.player = None;
                    self.playhead = t;
                }
                Some(Drag::Handle { seg, start }) => {
                    let min_len = 0.2_f64.min(self.segments[seg].1 - self.segments[seg].0);
                    let lo = if seg > 0 { self.segments[seg - 1].1 } else { 0.0 };
                    let hi = if seg + 1 < self.segments.len() { self.segments[seg + 1].0 } else { dur };
                    let (a, b, _) = self.segments[seg];
                    if start {
                        self.segments[seg].0 = t.clamp(lo, (b - min_len).max(lo));
                        self.playhead = self.segments[seg].0;
                    } else {
                        self.segments[seg].1 = t.clamp((a + min_len).min(hi), hi);
                        self.playhead = self.segments[seg].1 - 0.02;
                    }
                }
                None => {}
            }
        }
        if resp.drag_stopped() {
            self.drag = None;
        }
        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let t = t_of(pos.x);
            self.selected = self.seg_at(t);
            self.seek(t);
        }

        let ruler = ui.allocate_exact_size(Vec2::new(rect.width(), 16.0), Sense::hover()).0;
        let steps = 8;
        for i in 0..=steps {
            let t = dur * i as f64 / steps as f64;
            let x = x_of(t);
            let align = if i == 0 {
                egui::Align2::LEFT_TOP
            } else if i == steps {
                egui::Align2::RIGHT_TOP
            } else {
                egui::Align2::CENTER_TOP
            };
            ui.painter().text(Pos2::new(x, ruler.top() + 2.0), align, media::clock(t), mono(10.5), FAINT());
        }
    }

    fn tools(&mut self, ui: &mut egui::Ui, out: &mut EditorOut) {
        ui.horizontal_wrapped(|ui| {
            for (label, hint, back, on) in [
                ("Undo", "Take back the last change (Ctrl+Z)", true, self.history.can_undo()),
                ("Redo", "Put it back (Ctrl+Y or Ctrl+Shift+Z)", false, self.history.can_redo()),
            ] {
                if theme::ghost_button_if(ui, on, label).on_hover_text(hint).clicked() {
                    self.step_history(back, out);
                }
            }
            if theme::ghost_button(ui, "Split  (S)").on_hover_text("Split the section under the playhead").clicked() && !self.split() {
                out.toasts.push(("Move the playhead inside a section to split it".into(), PINK()));
            }
            let can_del = self.segments.len() > 1 && self.selected.is_some();
            if theme::ghost_button_if(ui, can_del, "Remove section  (Del)").clicked() {
                self.delete_selected();
            }
            if theme::ghost_button(ui, "Reset").clicked() {
                self.player = None;
                self.next_player = None;
                self.segments = vec![(0.0, self.dur(), media::Speed::Normal)];
                self.selected = Some(0);
            }
            if let Some(i) = self.selected.or_else(|| self.seg_at(self.playhead)) {
                use media::Speed;
                let old = self.segments[i].2;
                egui::ComboBox::from_id_salt("section-speed").width(98.).selected_text(format!("Speed {}×", old.rate())).show_ui(
                    ui,
                    |ui| {
                        for speed in Speed::ALL {
                            ui.selectable_value(&mut self.segments[i].2, speed, format!("{}×", speed.rate()));
                        }
                    },
                );
                if old != self.segments[i].2 && self.is_playing() {
                    self.play_from(self.playhead);
                }
            }
            if ui.available_size_before_wrap().x > 140.0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("Space play · ←/→ seek").font(font(11.5)).color(FAINT()));
                });
            }
        });
    }

    fn remove_picked(&mut self) {
        match self.valid_pick() {
            Some(fx::Pick::Zoom(i)) => {
                self.settings.look.effects.zooms.remove(i);
            }
            Some(fx::Pick::Hide(i)) => {
                self.settings.look.effects.hides.remove(i);
            }
            Some(fx::Pick::Caption(i)) => self.drop_line(i),
            None => {}
        }
        self.fx_state.drop_pick();
    }

    fn duck_toggle(&mut self, ui: &mut egui::Ui) {
        let Some(duck) = Duck::new(&self.ducking, &self.clip) else { return };
        let names = |tracks: &[usize]| {
            let mut names: Vec<String> = tracks.iter().map(|t| self.clip.track_label(*t).to_lowercase()).collect();
            names.dedup();
            names.join(" and ")
        };
        let label = format!("Lower {} when someone talks", names(&duck.lowered));
        let hint = format!("Listens to {}. How much and how fast is set in Settings \u{203a} Audio.", names(&duck.voices));
        let mut on = self.settings.look.duck.is_some();
        if theme::switch(ui, &mut on, label).on_hover_text(hint).changed() {
            self.settings.look.duck = on.then_some(duck);
            if self.is_playing() {
                self.play_from(self.playhead);
            }
        }
    }

    fn mixer(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, "Audio mix");
            if self.volumes.is_empty() {
                ui.label(RichText::new("This clip has no audio.").color(DIM()));
                return;
            }
            ui.add_space(4.0);
            for i in 0..self.volumes.len() {
                if i > 0 {
                    ui.add_space(2.0);
                }
                let label = self.clip.track_label(i);
                let kind = self.clip.meta.tracks.get(i).copied();
                let col = kind.map_or(BLUE(), theme::track_color);
                ui.horizontal(|ui| {
                    let muted = self.muted[i];
                    let (r, _) = ui.allocate_exact_size(Vec2::new(4.0, 26.0), Sense::hover());
                    ui.painter().rect_filled(r, theme::corner(2), if muted { FAINT() } else { col });
                    let (r, name) = ui.allocate_exact_size(Vec2::new(58.0, 26.0), Sense::hover());
                    let color = if muted { DIM() } else { TEXT() };
                    ui.painter_at(r).text(r.left_center(), egui::Align2::LEFT_CENTER, &label, font_semi(13.0), color);
                    name.on_hover_text(&label);
                    ui.spacing_mut().slider_width = (ui.available_width() - 90.0).max(60.0);
                    ui.visuals_mut().selection.bg_fill = col.gamma_multiply(0.8);
                    let slider = ui.add_enabled(!muted, egui::Slider::new(&mut self.volumes[i], 0.0..=2.0).show_value(false));
                    if slider.on_hover_text("Double-click for 100%").double_clicked() {
                        self.volumes[i] = 1.0;
                    }
                    let (r, _) = ui.allocate_exact_size(Vec2::new(36.0, 26.0), Sense::hover());
                    let percent = format!("{:.0}%", self.volumes[i] * 100.0);
                    ui.painter().text(r.right_center(), egui::Align2::RIGHT_CENTER, percent, mono(12.0), DIM());
                    let (icon, color, tip) = if muted { (Icon::Muted, PINK(), "Unmute") } else { (Icon::Speaker, TEXT(), "Mute") };
                    if icons::button(ui, icon, tip, 28.0, color, BG2()).clicked() {
                        self.muted[i] = !muted;
                    }
                });
                if self.clip.track_kind(i) == Some(TrackKind::Mic) {
                    let mut on = self.settings.look.denoise.as_ref().is_some_and(|d| d.tracks.contains(&i));
                    let r = ui
                        .add_enabled(!self.muted[i], theme::Switch::new(&mut on, "Clean up background noise"))
                        .on_hover_text("Takes fan, hum and hiss out of this track when you export or share. How strongly is set in Settings \u{203a} Audio.");
                    if r.changed() {
                        let mut tracks = self.settings.look.denoise.take().map_or_default(|d| d.tracks);
                        tracks.retain(|t| *t != i);
                        if on {
                            tracks.push(i);
                            tracks.sort_unstable();
                        }
                        self.settings.look.denoise = export::Denoise::new(self.noise_level, tracks);
                    }
                }
            }
            self.duck_toggle(ui);
        });
        let gains = self.gains();
        for p in self.player.iter().chain(&self.next_player) {
            p.set_volumes(&gains);
        }
    }

    fn select_picture(&mut self, i: Option<usize>) {
        if i != self.overlay_sel {
            self.overlay_sel = i;
            self.preset_name = i.and_then(|i| self.settings.look.overlays.get(i)).map_or_default(|o| o.label.clone());
        }
    }

    fn picture_texture(&mut self, ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
        self.overlay_tex
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                let img = image::open(path).ok()?.to_rgba8();
                let ci = media::pixels(&img);
                Some(ctx.load_texture(format!("overlay:{}", path.display()), ci, egui::TextureOptions::LINEAR))
            })
            .clone()
    }

    fn paint_pictures(&mut self, ui: &egui::Ui, frame: Rect, rects: &[Rect]) {
        let painter = ui.painter().with_clip_rect(frame);
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        for (i, rect) in rects.iter().enumerate() {
            let (path, opacity) = (self.settings.look.overlays[i].image.clone(), self.settings.look.overlays[i].opacity);
            match self.picture_texture(ui.ctx(), &path) {
                Some(t) => {
                    painter.image(t.id(), *rect, uv, Color32::WHITE.gamma_multiply(opacity.clamp(0.0, 1.0)));
                }
                None => {
                    painter.rect_filled(*rect, 0.0, RED().gamma_multiply(0.4));
                }
            }
        }
        if let Some(rect) = self.overlay_sel.and_then(|s| rects.get(s)) {
            let p = ui.painter();
            theme::stroke_rect(p, *rect, 0, Stroke::new(1.5, PINK()));
            let handle = resize_handle(*rect);
            p.circle_filled(handle.center(), 6.0, theme::on_dark());
            p.circle_stroke(handle.center(), 6.0, Stroke::new(1.5, PINK()));
        }
    }

    fn images_panel(&mut self, ui: &mut egui::Ui, cfg: &mut Config, out: &mut EditorOut) {
        let ctx = ui.ctx().clone();
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            let about = self.settings.look.overlays.is_empty().then_some("Put a logo, watermark or sticker on your clip.");
            let add = fx::fx_head(ui, "Images", about, "Add image…");
            let mut remove = None;
            for i in 0..self.settings.look.overlays.len() {
                let sel = self.overlay_sel == Some(i);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
                theme::pick_row(ui, rect, sel, resp.hovered(), PINK().gamma_multiply(0.6));
                let thumb = Rect::from_min_size(rect.left_top() + Vec2::new(7.0, 7.0), Vec2::splat(30.0));
                let path = self.settings.look.overlays[i].image.clone();
                if let Some(t) = self.picture_texture(&ctx, &path) {
                    let [w, h] = t.resolution();
                    let fit = Rect::from_center_size(thumb.center(), egui::vec2(w as f32, h as f32) * (30.0 / w.max(h) as f32));
                    ui.painter().image(t.id(), fit, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                let label = &self.settings.look.overlays[i].label;
                ui.painter().text(rect.left_center() + Vec2::new(46.0, 0.0), egui::Align2::LEFT_CENTER, label, font_semi(13.0), TEXT());
                let remove_rect = Rect::from_center_size(rect.right_center() - Vec2::new(44.0, 0.0), Vec2::new(76.0, 26.0));
                if ui.put(remove_rect, |ui: &mut egui::Ui| theme::mini_button(ui, "Remove")).clicked() {
                    remove = Some(i);
                } else if resp.clicked() {
                    self.select_picture(if sel { None } else { Some(i) });
                }
                ui.add_space(2.0);
                if sel {
                    self.picture_controls(ui, i, cfg, out);
                }
            }
            if let Some(i) = remove {
                self.settings.look.overlays.remove(i);
                self.overlay_drag = None;
                self.select_picture(None);
            }

            if add.clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_title("Pick a picture to put on your clip")
                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
                    .set_directory(dirs::picture_dir().unwrap_or_default())
                    .pick_file()
            {
                match image_overlay::import(&path) {
                    Ok(o) => self.add_picture(o),
                    Err(e) => out.toasts.push((e, RED())),
                }
            }
            if !cfg.overlay_presets.is_empty() {
                let mut chosen = None;
                egui::ComboBox::from_id_salt("add-preset").width(150.0).selected_text("Add a saved image").show_ui(ui, |ui| {
                    for (ix, preset) in cfg.overlay_presets.iter().enumerate() {
                        if ui.selectable_label(false, &preset.name).clicked() {
                            chosen = Some(ix);
                        }
                    }
                });
                if let Some(preset) = chosen.map(|ix| &cfg.overlay_presets[ix]) {
                    if preset.overlay.image.is_file() {
                        self.add_picture(preset.overlay.clone());
                    } else {
                        out.toasts.push((
                            format!("The picture for \u{201c}{}\u{201d} is missing. Delete the preset and save it again.", preset.name),
                            RED(),
                        ));
                    }
                }
            }
            if !self.settings.look.overlays.is_empty() {
                ui.label(
                    RichText::new("Drag a picture in the preview to move it, or its corner to resize it.").font(font(11.5)).color(FAINT()),
                );
            }
            if !cfg.overlay_presets.is_empty() {
                egui::CollapsingHeader::new(RichText::new(format!("Saved images ({})", cfg.overlay_presets.len())).font(font_semi(13.0)))
                    .id_salt("saved-images")
                    .show(ui, |ui| self.manage_presets(ui, cfg));
            }
        });
    }

    fn add_picture(&mut self, overlay: ImageOverlay) {
        self.settings.look.overlays.push(overlay);
        let last = self.settings.look.overlays.len() - 1;
        self.select_picture(Some(last));
        self.preset_name = self.settings.look.overlays[last].label.clone();
    }

    fn picture_controls(&mut self, ui: &mut egui::Ui, i: usize, cfg: &mut Config, out: &mut EditorOut) {
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 4, top: 2, bottom: 8 }).show(ui, |ui| {
            let o = &mut self.settings.look.overlays[i];
            egui::Grid::new(("picture", i)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new("Size").font(font(12.0)).color(DIM()));
                ui.add(egui::Slider::new(&mut o.size, image_overlay::MIN_SIZE..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                ui.end_row();
                ui.label(RichText::new("Opacity").font(font(12.0)).color(DIM()));
                ui.add(egui::Slider::new(&mut o.opacity, 0.05..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let field =
                    egui::TextEdit::singleline(&mut self.preset_name).hint_text("Preset name").desired_width(ui.available_width() - 104.0);
                let entered = ui.add(field).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let name = self.preset_name.trim().to_string();
                let existing = cfg.overlay_presets.iter().position(|p| !name.is_empty() && p.name.eq_ignore_ascii_case(&name));
                let label = if existing.is_some() { "Update preset" } else { "Save preset" };
                if theme::ghost_button_if(ui, !name.is_empty(), label).clicked() || (entered && !name.is_empty()) {
                    let mut overlay = self.settings.look.overlays[i].clone();
                    match existing {
                        Some(ix) => {
                            overlay.label = cfg.overlay_presets[ix].name.clone();
                            cfg.overlay_presets[ix].overlay = overlay.clone();
                        }
                        None => {
                            overlay.label = image_overlay::free_name(&name, &cfg.overlay_presets, None);
                            cfg.overlay_presets.push(image_overlay::OverlayPreset {
                                name: overlay.label.clone(),
                                overlay: overlay.clone(),
                                auto_add: false,
                            });
                        }
                    }
                    self.preset_name = overlay.label.clone();
                    out.toasts.push((format!("Saved \u{201c}{}\u{201d}", overlay.label), GREEN()));
                    self.settings.look.overlays[i] = overlay;
                    cfg.save();
                }
            });
        });
    }

    fn manage_presets(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        let mut delete = None;
        let mut changed = false;
        for ix in 0..cfg.overlay_presets.len() {
            ui.horizontal(|ui| {
                let mut name = cfg.overlay_presets[ix].name.clone();
                let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(ui.available_width() - 78.0));
                if field.changed() {
                    cfg.overlay_presets[ix].name = name;
                }
                if field.lost_focus() {
                    let wanted = cfg.overlay_presets[ix].name.clone();
                    cfg.overlay_presets[ix].name = image_overlay::free_name(&wanted, &cfg.overlay_presets, Some(ix));
                    changed = true;
                }
                if theme::mini_button(ui, "Delete").clicked() {
                    delete = Some(ix);
                }
            });
            if theme::switch(ui, &mut cfg.overlay_presets[ix].auto_add, RichText::new("Add to every new edit").font(font(12.0))).changed() {
                changed = true;
            }
            ui.add_space(4.0);
        }
        if let Some(ix) = delete {
            let gone = cfg.overlay_presets.remove(ix);
            let in_use: Vec<&Path> = cfg
                .overlay_presets
                .iter()
                .map(|p| p.overlay.image.as_path())
                .chain(self.settings.look.overlays.iter().map(|o| o.image.as_path()))
                .collect();
            image_overlay::forget(&gone.overlay.image, &in_use);
            changed = true;
        }
        if changed {
            cfg.save();
        }
    }

    fn plan_for(&self, preset: Preset, codec_eff: f64) -> Plan {
        let mut s = self.settings.clone();
        s.preset = preset;
        export::plan(&s, &self.probe, self.clip.size, &self.segments, &self.gains(), codec_eff)
    }

    fn job_input(&self, out: PathBuf, plan: &Plan, encoder: Option<Encoder>, fallback: Option<Encoder>) -> export::JobInput {
        export::JobInput {
            src: self.clip.path.clone(),
            out,
            plan: plan.clone(),
            segments: self.segments.clone(),
            volumes: self.gains(),
            encoder,
            fallback,
        }
    }

    fn extension(&self) -> &'static str {
        if self.settings.gif.is_some() { "gif" } else { "mp4" }
    }

    fn gif_options(&mut self, ui: &mut egui::Ui, cfg: &mut Config) {
        gif_controls(ui, &mut self.gif, "editor-gif");
        if self.gif != cfg.gif && !ui.input(|i| i.pointer.any_down()) {
            cfg.gif.clone_from(&self.gif);
            cfg.save();
        }
        let kept = self.kept();
        if kept > 20.0 {
            ui.label(
                RichText::new(format!("This clip is {}. GIFs work best under 15 seconds.", media::human_time(kept)))
                    .font(font(11.5))
                    .color(PINK()),
            );
        }
    }

    fn export_panel(&mut self, ui: &mut egui::Ui, encoders: &[Encoder], cfg: &mut Config) {
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            if !cfg.editor.tabs {
                theme::card_title(ui, "Export");
                ui.add_space(4.0);
            }
            self.export_options(ui, encoders, cfg);
            if !cfg.editor.tabs {
                ui.add_space(8.0);
                self.export_button(ui, encoders, cfg);
            }
        });
    }

    fn export_options(&mut self, ui: &mut egui::Ui, encoders: &[Encoder], cfg: &mut Config) {
        let eff = self.settings.codec.efficiency();
        theme::segments(ui, |ui| {
            ui.selectable_value(&mut self.gif_mode, false, "Video");
            ui.selectable_value(&mut self.gif_mode, true, "GIF").on_hover_text("A short, silent picture that plays by itself in chats");
        });
        ui.add_space(4.0);
        if self.gif_mode {
            self.gif_options(ui, cfg);
        }
        self.sync_export();
        let list = presets(self.custom_mb);
        for (ix, (name, preset, hint)) in list.iter().enumerate().filter(|_| !self.gif_mode) {
            let plan = self.plan_for(*preset, eff);
            let sel = self.preset_ix == ix;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
            theme::pick_row(ui, rect, sel, resp.hovered(), BLUE().gamma_multiply(0.6));
            let p = ui.painter();
            if sel {
                theme::ribbon_bar(p, Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 10.0), Vec2::new(3.0, rect.height() - 20.0)));
            }
            p.text(
                rect.left_top() + Vec2::new(14.0, 6.0),
                egui::Align2::LEFT_TOP,
                *name,
                font_semi(13.5),
                if sel { WHITE() } else { TEXT() },
            );
            let sub = if sel || ix < 4 { plan.summary() } else { hint.to_string() };
            p.text(rect.left_top() + Vec2::new(14.0, 24.0), egui::Align2::LEFT_TOP, sub, font(11.5), DIM());
            let size_txt = match plan.limit_bytes {
                Some(_) => format!("≤ {}", human_size(plan.est_bytes)),
                None => format!("≈ {}", human_size(plan.est_bytes)),
            };
            p.text(
                rect.right_center() - Vec2::new(14.0, 0.0),
                egui::Align2::RIGHT_CENTER,
                size_txt,
                mono(13.0),
                if sel { PINK() } else { DIM() },
            );
            if resp.clicked() {
                self.preset_ix = ix;
                self.settings.preset = *preset;
            }
            ui.add_space(2.0);
        }
        if self.preset_ix == list.len() - 1 && !self.gif_mode {
            ui.horizontal(|ui| {
                ui.label("Target size");
                if ui.add(egui::DragValue::new(&mut self.custom_mb).range(1.0..=4000.0).speed(0.5).suffix(" MB")).changed() {
                    self.settings.preset = Preset::Target(self.custom_mb);
                }
            });
        }

        ui.add_space(6.0);
        let mut vertical = self.settings.look.crop.is_some();
        if ui
            .add_enabled(self.probe.width * 16 >= self.probe.height * 9, theme::Switch::new(&mut vertical, "Vertical 9:16 · 1080×1920"))
            .changed()
        {
            self.settings.look.crop = vertical.then_some(0.5);
        }
        if vertical {
            ui.small("Drag the preview sideways to frame your clip.");
        }
        if !self.gif_mode {
            egui::CollapsingHeader::new(RichText::new("Advanced").font(font_semi(13.0))).show(ui, |ui| {
                egui::Grid::new("adv").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                    if !vertical {
                        ui.label("Resolution");
                        egui::ComboBox::from_id_salt("res").width(170.0).selected_text(self.settings.res.label()).show_ui(ui, |ui| {
                            for r in Res::ALL {
                                ui.selectable_value(&mut self.settings.res, r, r.label());
                            }
                        });
                        ui.end_row();
                    }
                    ui.label("Frame rate");
                    egui::ComboBox::from_id_salt("fps").width(170.0).selected_text(self.settings.fps.label()).show_ui(ui, |ui| {
                        for f in Fps::ALL {
                            ui.selectable_value(&mut self.settings.fps, f, f.label());
                        }
                    });
                    ui.end_row();
                    ui.label("Codec");
                    egui::ComboBox::from_id_salt("codec").width(170.0).selected_text(self.settings.codec.label()).show_ui(ui, |ui| {
                        for c in Codec::ALL {
                            if encoders.iter().any(|e| e.codec == c) {
                                ui.selectable_value(&mut self.settings.codec, c, c.label());
                            }
                        }
                    });
                    ui.end_row();
                    if self.probe.hdr.is_some() {
                        ui.label("HDR");
                        theme::switch(ui, &mut self.settings.keep_hdr, "Keep HDR in the export");
                        ui.end_row();
                        if self.settings.keep_hdr && !self.settings.keeps_hdr(&self.probe) {
                            ui.label("");
                            let why =
                                "This export will look normal: HDR needs HEVC or AV1, and no pictures, webcam, zooms or hidden areas.";
                            ui.add(egui::Label::new(RichText::new(why).font(font(11.5)).color(DIM())).wrap());
                            ui.end_row();
                        }
                    }
                    ui.label("Encoder");
                    let (main, _) = encoders::for_export(encoders, &self.settings.encoder_key, self.settings.codec);
                    let auto_label =
                        format!("Auto · {}", encoders::best_for(encoders, self.settings.codec).map_or("none", |e| e.api.label()));
                    let cur = if self.settings.encoder_key == "auto" {
                        auto_label.clone()
                    } else {
                        main.as_ref().map_or_else(|| auto_label.clone(), super::encoders::Encoder::label)
                    };
                    egui::ComboBox::from_id_salt("encoder").width(170.0).selected_text(cur).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.settings.encoder_key, "auto".to_string(), auto_label);
                        for e in encoders.iter().filter(|e| e.codec == self.settings.codec) {
                            ui.selectable_value(&mut self.settings.encoder_key, e.key(), e.label());
                        }
                    });
                    ui.end_row();
                    ui.label("Audio");
                    egui::ComboBox::from_id_salt("abr")
                        .width(170.0)
                        .selected_text(format!("AAC {} kbps", self.settings.audio_kbps))
                        .show_ui(ui, |ui| {
                            for k in [96, 128, 160, 192, 256, 320] {
                                ui.selectable_value(&mut self.settings.audio_kbps, k, format!("AAC {k} kbps"));
                            }
                        });
                    ui.end_row();
                });
            });
        }

        ui.add_space(6.0);
        ui.label(RichText::new("File name").font(font(12.0)).color(DIM()));
        ui.add(egui::TextEdit::singleline(&mut self.settings.name).desired_width(f32::INFINITY));
    }

    fn export_button(&mut self, ui: &mut egui::Ui, encoders: &[Encoder], cfg: &mut Config) {
        let eff = self.settings.codec.efficiency();
        self.sync_export();
        let plan = self.plan_for(self.settings.preset, eff);
        let (main, fallback) = encoders::for_export(encoders, &self.settings.encoder_key, self.settings.codec);
        let enc_label = if plan.gif.is_some() {
            format!("{} colours", self.gif.colors)
        } else if plan.copy {
            "stream copy".to_string()
        } else {
            main.as_ref().map_or_else(|| "no encoder".into(), |e| e.api.label().to_string())
        };
        egui::Frame::new().fill(BG2()).corner_radius(theme::corner(R_MD)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(format!("{}×{} · {:.0} fps", plan.width, plan.height, plan.fps)).font(font_semi(12.5)));
                    ui.label(
                        RichText::new(format!(
                            "{} · {} · {}",
                            if plan.gif.is_some() {
                                "GIF".to_string()
                            } else if plan.copy {
                                self.probe.vcodec.to_uppercase()
                            } else {
                                self.settings.codec.label().to_string()
                            },
                            enc_label,
                            media::human_time(plan.duration)
                        ))
                        .font(font(11.5))
                        .color(DIM()),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(human_size(plan.est_bytes)).font(mono(18.0)).color(PINK()));
                });
            });
        });
        if plan.copy && self.segments[0].0 > 0.01 {
            let text = "A lossless cut can start up to 2 seconds early. Pick High for an exact one.";
            ui.label(RichText::new(text).font(font(11.5)).color(DIM()));
        }
        ui.add_space(8.0);

        if let Some(job) = &self.job {
            let st = job.status.hold().clone();
            progress_bar(ui, st.progress);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&st.stage).font(font(12.0)).color(DIM()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::mini_button(ui, "Cancel").clicked() {
                        job.cancel();
                    }
                    ui.label(RichText::new(format!("{:.0}%", st.progress * 100.0)).font(mono(12.0)));
                });
            });
            if let Some(n) = &st.note {
                ui.label(RichText::new(n).font(font(11.5)).color(PINK()));
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        } else {
            let can = plan.copy || plan.gif.is_some() || main.is_some();
            let label = if plan.gif.is_some() { "Export GIF" } else { "Export clip" };
            let clicked = theme::wide_button(ui, label, PINK(), can).clicked();
            let free = if clicked { crate::app::health::disk_space(&cfg.clips_dir).map(|d| d.0) } else { None };
            if let Some(f) = free.filter(|f| *f < plan.est_bytes + 200_000_000) {
                self.result = Some(Err(format!(
                    "Not enough space on the clips drive: {} free, this export needs about {}.",
                    human_size(f),
                    human_size(plan.est_bytes)
                )));
            } else if clicked {
                let outp = export::output_path(&cfg.clips_dir, &self.settings.name, self.extension());
                cfg.export_encoder = self.settings.encoder_key.clone();
                self.result = None;
                self.player = None;
                self.job = Some(export::start(self.job_input(outp, &plan, main, fallback), ui.ctx().clone()));
            }
            if !can {
                ui.label(RichText::new("No encoder for this codec – pick another in Advanced.").font(font(11.5)).color(RED()));
            }
        }

        if let Some(res) = &self.result {
            ui.add_space(8.0);
            match res {
                Ok((path, size)) => {
                    egui::Frame::new()
                        .fill(GREEN().gamma_multiply(0.12))
                        .stroke(Stroke::new(1.0, GREEN().gamma_multiply(0.5)))
                        .corner_radius(theme::corner(R_MD))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Exported").font(font_semi(13.5)).color(GREEN()));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(human_size(*size)).font(mono(14.0)).color(WHITE()));
                                });
                            });
                            ui.label(RichText::new(path.file_name().unwrap_or_default().to_string_lossy()).font(font(11.5)).color(DIM()));
                            ui.horizontal(|ui| {
                                if theme::mini_button(ui, "Show in folder").clicked() {
                                    crate::app::reveal(path);
                                }
                                if theme::mini_button(ui, "Play").clicked() {
                                    crate::app::open_external(path);
                                }
                                if theme::mini_button(ui, "Copy path").clicked() {
                                    ui.ctx().copy_text(path.display().to_string());
                                }
                            });
                        });
                }
                Err(e) => {
                    ui.label(RichText::new(crate::hide::text(e)).font(font(12.0)).color(RED()));
                }
            }
        }
    }

    fn untouched(&self) -> bool {
        let d = self.dur();
        self.segments.len() == 1
            && self.segments[0].0 <= 0.01
            && self.segments[0].1 >= d - 0.01
            && self.gains().iter().all(|g| (*g - 1.0).abs() < 1e-3)
    }

    fn share_chip(&mut self, ui: &mut egui::Ui, encoders: &[Encoder], cfg: &Config, out: &mut EditorOut, dnd: Option<&mut DragOut>) {
        let plan = &self.plan_for(self.settings.preset, self.settings.codec.efficiency());
        let (main, fallback) = encoders::for_export(encoders, &self.settings.encoder_key, self.settings.codec);
        let supported = dnd.as_ref().is_some_and(|d| d.supported());
        let why_not = dnd.as_ref().map_or_default(|d| d.why_not().to_string());
        self.dnd_ok = supported;
        let instant = plan.copy && self.untouched();
        let key = ShareKey {
            segments: self.segments.clone(),
            gains: self.gains(),
            settings: self.settings.clone(),
            encoder: main.as_ref().map(Encoder::key),
        };
        if self.share.as_ref().is_some_and(|s| s.key != key)
            && let Some(j) = self.share.take().and_then(|s| s.job)
        {
            j.cancel();
        }
        if instant && self.share.is_none() {
            self.share = Some(Share { key: key.clone(), job: None, ready: Some((self.clip.path.clone(), self.clip.size)), error: None });
        }
        if let Some(s) = &mut self.share {
            let done = s.job.as_ref().and_then(Job::done);
            if let Some(res) = done {
                match res {
                    Ok(r) => s.ready = Some(r),
                    Err(e) => s.error = Some(e),
                }
                s.job = None;
            }
        }

        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), if supported { Sense::click_and_drag() } else { Sense::hover() });
        let want = supported && (resp.hovered() || resp.drag_started() || self.share_pending_drag);
        if want && self.share.is_none() {
            if plan.copy || plan.gif.is_some() || main.is_some() {
                let dir = render_folder(&cfg.clips_dir, &key);
                let _ = std::fs::create_dir_all(&dir);
                let outp = crate::library::unique_path(&dir, &crate::game::sanitize(&self.settings.name), self.extension());
                let job = export::start(self.job_input(outp, plan, main, fallback), ui.ctx().clone());
                self.share = Some(Share { key, job: Some(job), ready: None, error: None });
            } else {
                self.share = Some(Share { key, job: None, ready: None, error: Some("No encoder for this codec".into()) });
            }
        }
        if resp.clicked() && self.share.as_ref().is_some_and(|s| s.error.is_some()) {
            self.share = None;
        }

        let ready = self.share.as_ref().and_then(|s| s.ready.clone());
        let progress = self.share.as_ref().and_then(|s| s.job.as_ref()).map(Job::progress);
        let error = self.share.as_ref().and_then(|s| s.error.clone());
        let dragging = dnd.as_ref().is_some_and(|d| d.active());

        if resp.drag_started() {
            self.share_pending_drag = true;
        }
        if self.share_pending_drag {
            if !ui.input(|i| i.pointer.primary_down()) {
                self.share_pending_drag = false;
            } else if let (Some((path, _)), Some(d)) = (&ready, dnd) {
                self.share_pending_drag = false;
                let icon = crate::dnd::drag_icon(&self.clip.thumb_path());
                if let Err(e) = d.start(std::slice::from_ref(path), icon.as_ref()) {
                    out.toasts.push((e, PINK()));
                }
            }
        }
        if progress.is_some() || self.share_pending_drag {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }

        let p = ui.painter();
        let hot = resp.hovered() || dragging || self.share_pending_drag;
        p.rect_filled(rect, theme::corner(R_MD), if hot && supported { BG3() } else { BG2() });
        let border = if !supported {
            Stroke::new(1.0, LINE())
        } else if ready.is_some() {
            Stroke::new(1.5, if hot { BLUE() } else { BLUE().gamma_multiply(0.55) })
        } else {
            Stroke::new(1.0, if hot { PINK().gamma_multiply(0.7) } else { LINE() })
        };
        theme::stroke_rect(p, rect, R_MD, border);
        if let Some(f) = progress {
            let bar = Rect::from_min_size(
                Pos2::new(rect.left() + 8.0, rect.bottom() - 5.0),
                Vec2::new((rect.width() - 16.0) * f.clamp(0.02, 1.0), 3.0),
            );
            theme::hgradient(&ui.painter_at(bar), bar, &[BLUE(), PINK(), WHITE()]);
        }
        let ic = rect.left_center() + Vec2::new(24.0, 0.0);
        p.circle_filled(ic, 16.0, if ready.is_some() && supported { BLUE() } else { BG1() });
        icons::paint(p, Icon::Share, ic, 15.0, if ready.is_some() && supported { BG0() } else { DIM() });
        let tx = rect.left() + 50.0;
        p.text(
            Pos2::new(tx, rect.top() + 11.0),
            egui::Align2::LEFT_TOP,
            "Drag to share",
            font_semi(13.5),
            if supported { WHITE() } else { DIM() },
        );
        let (sub, col) = if !supported {
            (why_not, DIM())
        } else if let Some(e) = &error {
            (format!("Couldn't prepare ({}) · click to retry", e.lines().next().unwrap_or("error")), RED())
        } else if dragging {
            ("Drop it into any app".to_string(), GREEN())
        } else if ready.is_some() {
            ("Ready · drag into any app".to_string(), GREEN())
        } else if let Some(f) = progress {
            (format!("Preparing… {:.0}%{}", f * 100.0, if self.share_pending_drag { " · keep holding" } else { "" }), DIM())
        } else {
            ("Hover to prepare".to_string(), DIM())
        };
        let sub_rect = Rect::from_min_max(Pos2::new(tx, rect.top() + 31.0), Pos2::new(rect.right() - 90.0, rect.bottom()));
        ui.painter_at(sub_rect).text(sub_rect.min, egui::Align2::LEFT_TOP, sub, font(11.5), col);
        let size = match &ready {
            Some((_, b)) => human_size(*b),
            None if plan.limit_bytes.is_some() => format!("≤ {}", human_size(plan.est_bytes)),
            None => format!("≈ {}", human_size(plan.est_bytes)),
        };
        p.text(
            rect.right_center() - Vec2::new(14.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            size,
            mono(13.0),
            if ready.is_some() { PINK() } else { DIM() },
        );
        if supported && !dragging {
            resp.clone().on_hover_text("Drag this (or the video) into Discord, a browser or a folder. It's rendered with the export settings below and isn't added to your library.");
        }
        if supported && resp.hovered() && !dragging {
            ui.ctx().set_cursor_icon(if ready.is_some() { egui::CursorIcon::Grab } else { egui::CursorIcon::Progress });
        }
    }

    fn poll_job(&mut self, out: &mut EditorOut) {
        let done = self.job.as_ref().and_then(Job::done);
        if let Some(res) = done {
            match &res {
                Ok((path, size)) => {
                    out.toasts.push((format!("Export finished · {}", human_size(*size)), GREEN()));
                    out.exported = Some(path.clone());
                }
                Err(e) => out.toasts.push((e.clone(), RED())),
            }
            self.result = Some(res);
            self.job = None;
        }
    }
}

pub fn gif_controls(ui: &mut egui::Ui, gif: &mut GifSettings, id: &str) {
    theme::rows(ui, id, |ui| {
        ui.label("Width");
        ui.add(egui::Slider::new(&mut gif.width, 160..=1280).step_by(20.0).suffix(" px"));
        ui.end_row();
        ui.label("Frame rate");
        egui::ComboBox::from_id_salt((id, "fps")).width(150.0).selected_text(format!("{} fps", gif.fps)).show_ui(ui, |ui| {
            for f in [10, 12, 15, 20, 25, 33, 50] {
                ui.selectable_value(&mut gif.fps, f, format!("{f} fps"));
            }
        });
        ui.end_row();
        ui.label("Colours");
        egui::ComboBox::from_id_salt((id, "colors")).width(150.0).selected_text(gif.colors.to_string()).show_ui(ui, |ui| {
            for c in [256, 128, 64, 32] {
                ui.selectable_value(&mut gif.colors, c, c.to_string());
            }
        });
        ui.end_row();
        ui.label("Shading");
        egui::ComboBox::from_id_salt((id, "dither")).width(150.0).selected_text(gif.dither.label()).show_ui(ui, |ui| {
            for d in GifDither::ALL {
                ui.selectable_value(&mut gif.dither, d, d.label());
            }
        });
        ui.end_row();
        ui.label("Size limit");
        let limit = |mb: u32| if mb == 0 { "No limit".to_string() } else { format!("{mb} MB") };
        egui::ComboBox::from_id_salt((id, "limit")).width(150.0).selected_text(limit(gif.limit_mb)).show_ui(ui, |ui| {
            for mb in [0, 5, 8, 10, 15, 20, 50] {
                ui.selectable_value(&mut gif.limit_mb, mb, limit(mb));
            }
        });
        ui.end_row();
        ui.label("Repeat");
        theme::switch(ui, &mut gif.repeat, "Play it over and over");
        ui.end_row();
    });
}

pub fn progress_bar(ui: &mut egui::Ui, frac: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, theme::corner(5), BG3());
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * f, rect.height()));
        let clip = ui.painter_at(fill);
        theme::hgradient(&clip, rect, &[BLUE(), PINK(), WHITE()]);
    }
}

#[cfg(test)]
mod picture_tests {
    use super::*;

    struct Harness {
        ctx: egui::Context,
        editor: Editor,
        cfg: Config,
        time: f64,
        kept: Option<crate::captions::Captions>,
    }

    impl Harness {
        fn new() -> Self {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let probe = Probe { width: 1920, height: 1080, fps: 60.0, duration: 5.0, ..Default::default() };
            let clip = Clip {
                path: std::env::temp_dir().join("mimiclip-no-such-clip.mp4"),
                size: 1,
                modified: std::time::SystemTime::now(),
                is_export: false,
                is_shot: false,
                dims: None,
                meta: Default::default(),
            };
            let cfg = Config::default();
            let mut editor = Editor::new(clip, probe, &cfg, &ctx);
            editor.settings.look.overlays = vec![ImageOverlay {
                label: "Logo".into(),
                image: "no-such-picture.png".into(),
                x: 0.5,
                y: 0.5,
                size: 0.2,
                ..Default::default()
            }];
            let mut h = Harness { ctx, editor, cfg, time: 0.0, kept: None };
            h.frame(vec![]);
            h
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 1.0 / 60.0;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (editor, cfg, kept) = (&mut self.editor, &mut self.cfg, &mut self.kept);
            let mut output = self.ctx.run_ui(input, |ui| {
                let out = editor.ui(ui, &[], cfg, None, Finish::default());
                *kept = out.captions.or(kept.take());
            });
            output.textures_delta.clear();
        }

        fn press(&mut self, key: egui::Key, shift: bool) {
            let modifiers = egui::Modifiers { ctrl: true, command: true, shift, ..Default::default() };
            let event = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
            self.frame(vec![egui::Event::ModifiersChanged(modifiers), event(true)]);
            self.frame(vec![event(false), egui::Event::ModifiersChanged(Default::default())]);
        }

        fn drag(&mut self, from: Pos2, to: Pos2) {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(vec![egui::Event::PointerMoved(from)]);
            self.frame(vec![button(from, true)]);
            for step in 1..=10 {
                self.frame(vec![egui::Event::PointerMoved(from + (to - from) * (step as f32 / 10.0))]);
            }
            self.frame(vec![button(to, false)]);
            self.frame(vec![]);
        }

        fn picture(&self) -> &ImageOverlay {
            &self.editor.settings.look.overlays[0]
        }

        fn picture_rect(&self) -> Rect {
            let f = self.editor.preview_frame;
            let (x, y, w, h) = image_overlay::placement(self.picture(), f.width(), f.height());
            Rect::from_min_size(f.min + Vec2::new(x, y), Vec2::new(w, h))
        }
    }

    #[test]
    fn pictures_move_and_resize_by_dragging() {
        let mut h = Harness::new();
        let frame = h.editor.preview_frame;
        assert!(frame.width() > 100.0, "the preview was laid out: {frame:?}");

        let start = h.picture_rect().center();
        h.drag(start, start + Vec2::new(-frame.width() * 0.25, frame.height() * 0.2));
        assert!((h.picture().x - 0.25).abs() < 0.01, "x {}", h.picture().x);
        assert!((h.picture().y - 0.7).abs() < 0.01, "y {}", h.picture().y);
        assert!((h.picture().size - 0.2).abs() < 1e-6, "moving keeps the size");
        assert_eq!(h.editor.overlay_sel, Some(0), "the dragged picture is selected");
        assert!(!h.editor.share_pending_drag, "dragging a picture doesn't start drag-to-share");

        let corner = h.picture_rect().right_bottom();
        h.drag(corner, corner + Vec2::new(frame.width() * 0.05, 0.0));
        assert!((h.picture().size - 0.3).abs() < 0.01, "size {}", h.picture().size);
        assert!((h.picture().x - 0.25).abs() < 0.01, "resizing keeps the position");

        let centre = h.picture_rect().center();
        h.drag(centre, centre + Vec2::new(-frame.width() * 2.0, -frame.height() * 2.0));
        assert_eq!((h.picture().x, h.picture().y), (0.0, 0.0));

        let before = h.picture().clone();
        let empty = frame.right_bottom() - Vec2::new(20.0, 20.0);
        h.drag(empty, empty - Vec2::new(200.0, 100.0));
        assert_eq!(h.picture(), &before);
    }

    #[test]
    fn captions_are_typed_dragged_and_undone() {
        let mut h = Harness::new();
        h.editor.settings.look.overlays.clear();
        h.frame(vec![]);
        h.editor.playhead = 2.0;
        h.editor.type_captions(&h.cfg.captions.look.clone());
        for _ in 0..3 {
            h.frame(vec![]);
        }
        for part in ["Did you ", "see that?"] {
            h.frame(vec![egui::Event::Text(part.into())]);
        }
        let line = h.editor.lines()[0].clone();
        assert_eq!((line.text.as_str(), line.start, line.end, line.friend), ("Did you see that?", 2.0, 4.0, false));
        assert_eq!(h.kept, None, "nothing is saved while typing");
        let (frame, place) = (h.editor.preview_frame, h.editor.captions_rect().unwrap());
        assert!(frame.contains_rect(place) && place.center().y > frame.center().y, "{place:?} in {frame:?}");

        let spot = place.center();
        h.drag(spot, spot - Vec2::new(30.0, frame.height() * 0.3));
        let look = |h: &Harness| h.editor.settings.look.captions.as_ref().unwrap().look.clone();
        assert!((look(&h).down - 0.63).abs() < 0.01, "{}", look(&h).down);
        assert!(!h.editor.share_pending_drag, "dragging captions doesn't start drag-to-share");
        assert_eq!(h.kept.take().unwrap().lines, std::slice::from_ref(&line), "leaving the text field saves it");
        assert_eq!(h.editor.captions_rect().unwrap().center().x, frame.center().x, "they stay in the middle");

        h.editor.settings.look.crop = Some(0.5);
        h.frame(vec![]);
        let tall = h.editor.preview_frame;
        let spot = h.editor.captions_rect().unwrap().center();
        assert!(tall.contains_rect(h.editor.captions_rect().unwrap()), "they fit a vertical video");
        h.drag(spot, spot - Vec2::new(0.0, tall.height() * 0.1));
        assert!((look(&h).down_tall - 0.64).abs() < 0.01 && (look(&h).down - 0.63).abs() < 0.01, "{:?}", look(&h));
        assert_eq!(h.editor.settings.look.crop, Some(0.5), "the picture behind them stays where it is");

        h.press(egui::Key::Z, false);
        assert!((look(&h).down_tall - 0.74).abs() < 0.01);
        h.editor.playhead = 0.5;
        h.frame(vec![]);
        assert_eq!(h.editor.captions_rect(), None, "nothing is said here");
        h.editor.type_captions(&h.cfg.captions.look.clone());
        h.frame(vec![]);
        assert_eq!(h.editor.lines().len(), 1);
        h.editor.remove_picked();
        h.frame(vec![]);
        assert!(h.editor.lines().is_empty());
    }

    #[test]
    fn zooms_and_blurs_are_placed_by_dragging_and_undone() {
        let mut h = Harness::new();
        h.editor.settings.look.overlays.clear();
        h.frame(vec![]);
        h.editor.add_hide(&h.cfg.editor.clone());
        h.frame(vec![]);
        let frame = h.editor.preview_frame;
        let area = h.editor.settings.look.effects.hides[0].area;
        let at = |a: crate::effects::Area, x: f32, y: f32| {
            frame.min + Vec2::new((a.x + a.w * x) * frame.width(), (a.y + a.h * y) * frame.height())
        };
        h.drag(at(area, 0.5, 0.5), at(area, 0.5, 0.5) + Vec2::new(frame.width() * 0.1, -frame.height() * 0.2));
        let moved = h.editor.settings.look.effects.hides[0].area;
        assert!((moved.x - area.x - 0.1).abs() < 0.01 && (moved.y - area.y + 0.2).abs() < 0.01, "{moved:?}");
        h.drag(at(moved, 1.0, 1.0), at(moved, 1.0, 1.0) + Vec2::new(frame.width() * 0.1, frame.height() * 0.1));
        let resized = h.editor.settings.look.effects.hides[0].area;
        assert!((resized.w - moved.w - 0.1).abs() < 0.01 && (resized.h - moved.h - 0.1).abs() < 0.01, "{resized:?}");
        assert!((resized.x - moved.x).abs() < 1e-4, "resizing keeps the top left");

        h.press(egui::Key::Z, false);
        assert_eq!(h.editor.settings.look.effects.hides[0].area, moved);
        h.press(egui::Key::Z, false);
        assert_eq!(h.editor.settings.look.effects.hides[0].area, area);
        h.press(egui::Key::Z, true);
        h.press(egui::Key::Y, false);
        assert_eq!(h.editor.settings.look.effects.hides[0].area, resized);

        h.editor.playhead = 2.0;
        h.editor.add_zoom(&h.cfg.editor.clone());
        h.frame(vec![]);
        let zoom = h.editor.settings.look.effects.zooms[0].clone();
        let centre = frame.min + Vec2::new(zoom.x * frame.width(), zoom.y * frame.height());
        h.drag(centre, centre + Vec2::new(frame.width() * 0.1, 0.0));
        assert!((h.editor.settings.look.effects.zooms[0].x - zoom.x - 0.1).abs() < 0.01);
        h.press(egui::Key::Z, false);
        h.press(egui::Key::Z, false);
        assert!(h.editor.settings.look.effects.zooms.is_empty(), "undo takes the zoom away again");
        assert_eq!(h.editor.fx_state.pick, None);
    }
}
