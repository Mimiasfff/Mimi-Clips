use crate::config::{Config, Corner, WebcamLayer};
use crate::dnd::DragOut;
use crate::encoders::{self, Api, Codec, Encoder};
use crate::export::{self, ExportSettings, Fps, Job, Plan, Preset, Res};
use crate::icons::{self, Icon};
use crate::image_overlay::{self, ImageOverlay};
use crate::library::Clip;
use crate::media::{self, FrameWorker, PlayRequest, Player, Probe, RgbaFrame, human_size};
use crate::theme::{self, *};
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const STRIP_N: usize = 14;
const PREVIEW_W: u32 = 1280;

#[derive(Clone, Copy)]
enum Drag {
    Playhead,
    Handle { seg: usize, start: bool },
}

/// A picture being dragged in the preview: moved by its body or resized by its corner.
#[derive(Clone, Copy)]
enum OverlayDrag {
    Move(usize),
    Resize(usize),
}

/// The grab handle on a selected picture's bottom-right corner.
fn resize_handle(r: Rect) -> Rect {
    Rect::from_center_size(r.right_bottom(), Vec2::splat(18.0))
}

#[derive(Default)]
pub struct EditorOut {
    pub back: bool,
    pub toasts: Vec<(String, Color32)>,
    pub renamed: Option<(PathBuf, String)>,
    pub favorite: Option<bool>,
    pub exported: bool,
    pub exported_path: Option<PathBuf>,
    /// The clip's webcam was moved, resized, shown or hidden.
    pub webcam: Option<WebcamLayer>,
}

pub struct Editor {
    pub clip: Clip,
    /// The webcam saved with this clip, shown or not.
    cam: Option<export::CamLayer>,
    cam_still: Arc<Mutex<Option<RgbaFrame>>>,
    cam_tex: Option<TextureHandle>,
    /// Dragging the webcam: where it was grabbed, from its top left.
    cam_drag: Option<Vec2>,
    /// How hard noise comes out of a mic track that's cleaned.
    noise_level: crate::config::NoiseLevel,
    analysis: Arc<Mutex<Option<Arc<media::Analysis>>>>,
    probe: Probe,
    segments: Vec<(f64, f64, crate::media::Speed)>,
    selected: Option<usize>,
    playhead: f64,
    player: Option<Player>,
    next_player: Option<Player>,
    retiring: Option<(Player, std::time::Instant)>,
    frame_tex: Option<TextureHandle>,
    worker: FrameWorker,
    shown_t: f64,
    strip: Arc<Mutex<Vec<Option<RgbaFrame>>>>,
    strip_tex: Vec<Option<TextureHandle>>,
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
    /// Where the exported frame sat in the preview last time it was drawn.
    preview_frame: Rect,
}

struct Share {
    key: String,
    job: Option<Job>,
    ready: Option<(PathBuf, u64)>,
    error: Option<String>,
}

pub const SHARE_DIR: &str = ".share";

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
    clean_renders(&clips_dir.join(crate::library::EXPORTS_DIR), false);
}

fn clean_renders(dir: &Path, expired: bool) {
    if !dir.is_symlink()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_file())
                && (export::is_partial(&p) || (expired && p.extension().is_some_and(|ext| ext == "mp4")))
            {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

#[test]
fn housekeeping_preserves_unrelated_folders_and_symlinks() {
    let root = std::env::temp_dir().join(format!("mimiclip-housekeeping-{}", std::process::id()));
    let share = root.join(SHARE_DIR);
    let unrelated = share.join("personal");
    let outside = root.join("outside");
    let render = share.join("0123456789abcdef");
    for dir in [&unrelated, &outside, &render] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(".mimiclip-1-0.partial.mp4"), b"test").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, share.join("fedcba9876543210")).unwrap();
    clean_temp_files(&root);
    assert!(unrelated.join(".mimiclip-1-0.partial.mp4").exists());
    assert!(outside.join(".mimiclip-1-0.partial.mp4").exists());
    assert!(!render.join(".mimiclip-1-0.partial.mp4").exists());
    std::fs::remove_dir_all(root).unwrap();
}

pub fn preset_names() -> Vec<&'static str> {
    presets(25.0).into_iter().map(|(n, _, _)| n).collect()
}

fn presets(custom: f64) -> Vec<(&'static str, Preset, &'static str)> {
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
        let denoise = if mic.enabled { export::Denoise::new(mic.level, clip.mic_tracks()) } else { None };
        let worker = FrameWorker::new(ctx.clone());
        worker.request(&clip.path, 0.0, PREVIEW_W, probe.width, probe.height);

        let strip: Arc<Mutex<Vec<Option<RgbaFrame>>>> = Arc::new(Mutex::new((0..STRIP_N).map(|_| None).collect()));
        {
            let (s, path, p, c) = (strip.clone(), clip.path.clone(), probe.clone(), ctx.clone());
            std::thread::spawn(move || {
                for i in 0..STRIP_N {
                    let t = p.duration * (i as f64 + 0.5) / STRIP_N as f64;
                    if let Some(f) = media::frame_at(&path, t, 192, p.width, p.height) {
                        s.lock().unwrap()[i] = Some(f);
                        c.request_repaint();
                    }
                }
            });
        }
        let analysis: Arc<Mutex<Option<Arc<media::Analysis>>>> = Arc::new(Mutex::new(None));
        {
            let (a, path, p, c) = (analysis.clone(), clip.path.clone(), probe.clone(), ctx.clone());
            std::thread::spawn(move || {
                *a.lock().unwrap() = Some(Arc::new(media::analyze(&path, &p)));
                c.request_repaint();
            });
        }
        let cam = clip
            .meta
            .webcam
            .clone()
            .map(|layer| export::CamLayer { file: crate::webcam::sidecar(&clip.path), layer })
            .filter(|c| c.file.is_file());
        let cam_still: Arc<Mutex<Option<RgbaFrame>>> = Arc::default();
        if let Some(c) = &cam {
            // One picture of the camera, to show where it goes.
            let (slot, file, c) = (cam_still.clone(), c.file.clone(), ctx.clone());
            std::thread::spawn(move || {
                if let Some(p) = media::probe(&file)
                    && let Some(f) = media::frame_at(&file, (p.duration / 2.0).min(1.0), 320, p.width, p.height)
                {
                    *slot.lock().unwrap() = Some(f);
                    c.request_repaint();
                }
            });
        }
        let title = clip.title();
        let favorite = clip.meta.favorite;
        let codec = cfg.export_codec;
        let preset_list = presets(25.0);
        let preset_ix = cfg.export_preset.min(preset_list.len() - 1);
        let name = cfg
            .export_name_template
            .replace("{title}", &title)
            .replace("{game}", clip.game())
            .replace("{date}", &jiff::ZonedDateTime::now().strftime("%Y-%m-%d").to_string());
        let name = if name.trim().is_empty() { format!("{title} (edit)") } else { name };
        Editor {
            noise_level: cfg.mic_cleanup.level,
            segments: vec![(0.0, probe.duration, crate::media::Speed::Normal)],
            selected: Some(0),
            playhead: 0.0,
            player: None,
            next_player: None,
            retiring: None,
            frame_tex: None,
            worker,
            shown_t: -1.0,
            strip,
            strip_tex: (0..STRIP_N).map(|_| None).collect(),
            analysis,
            volumes: vec![1.0; n],
            muted: vec![false; n],
            drag: None,
            title,
            favorite,
            settings: ExportSettings {
                denoise,
                webcam: cam.clone().filter(|c| c.layer.show),
                preset: preset_list[preset_ix].1,
                res: Res::Source,
                crop: None,
                overlays: cfg
                    .overlay_presets
                    .iter()
                    .filter(|p| p.auto_add && p.overlay.image.is_file())
                    .map(|p| p.overlay.clone())
                    .collect(),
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
            cam,
            cam_still,
            cam_tex: None,
            cam_drag: None,
            clip,
            probe,
        }
    }

    /// Changes the clip's webcam; `keep` also saves it with the clip.
    fn set_cam(&mut self, layer: WebcamLayer, keep: bool, out: &mut EditorOut) {
        let Some(c) = &mut self.cam else { return };
        c.layer = layer.clone();
        self.settings.webcam = Some(c.clone()).filter(|c| c.layer.show);
        if keep {
            out.webcam = Some(layer);
        }
    }

    /// The webcam's place in the exported frame, when it shows.
    fn cam_rect(&self, frame: Rect) -> Option<Rect> {
        let c = self.settings.webcam.as_ref()?;
        let (x, y, w, h) = export::CamLayer::placement(&c.layer, frame.width(), frame.height());
        Some(Rect::from_min_size(frame.min + Vec2::new(x, y), Vec2::new(w, h)))
    }

    fn paint_cam(&mut self, ui: &egui::Ui, frame: Rect, rect: Rect) {
        if self.cam_tex.is_none()
            && let Some(f) = self.cam_still.lock().unwrap().take()
        {
            let ci = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.data);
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
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Webcam");
            keep |= ui.checkbox(&mut layer.show, "Show my webcam").changed();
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

    pub fn dev_demo(&mut self) {
        let d = self.dur();
        self.segments = vec![(d * 0.08, d * 0.45, media::Speed::Normal), (d * 0.55, d * 0.9, media::Speed::Normal)];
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

    fn dur(&self) -> f64 {
        self.probe.duration.max(0.05)
    }

    fn gains(&self) -> Vec<f32> {
        self.volumes.iter().zip(&self.muted).map(|(v, m)| if *m { 0.0 } else { *v }).collect()
    }

    fn kept(&self) -> f64 {
        self.segments.iter().map(|(a, b, s)| (b - a) / s.rate()).sum()
    }

    fn seg_at(&self, t: f64) -> Option<usize> {
        self.segments.iter().position(|(a, b, _)| t >= *a && t < *b)
    }

    fn is_playing(&self) -> bool {
        self.player.is_some()
    }

    fn play_from(&mut self, t: f64) {
        self.player = None;
        let (t, end) = match self.segments.iter().find(|(_, b, _)| t < *b - 0.05) {
            Some((a, b, _)) => (t.max(*a), *b),
            None => match self.segments.first() {
                Some((a, b, _)) => (*a, *b),
                None => return,
            },
        };
        self.playhead = t;
        self.next_player = None;
        self.player = self.start_player(t, end);
    }

    fn start_player(&self, start: f64, end: f64) -> Option<Player> {
        Player::start(PlayRequest {
            speed: self.segments[self.seg_at(start)?].2,
            path: &self.clip.path,
            start,
            end,
            width: PREVIEW_W,
            src_w: self.probe.width,
            src_h: self.probe.height,
            fps: self.probe.fps,
            volumes: self.gains(),
        })
    }

    fn toggle_play(&mut self) {
        if self.is_playing() {
            self.player = None;
        } else {
            let at_end = self.segments.last().is_none_or(|(_, b, _)| self.playhead >= b - 0.1);
            let t = if at_end { self.segments.first().map_or(0.0, |s| s.0) } else { self.playhead };
            self.play_from(t);
        }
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
            self.segments.remove(i);
            self.selected = None;
            return true;
        }
        false
    }

    fn update_frames(&mut self, ctx: &egui::Context) {
        let mut next_seg: Option<f64> = None;
        let mut stop = false;
        let frame = self.player.as_ref().and_then(super::media::Player::take_frame);
        if let Some((pts, f)) = frame {
            self.playhead = pts;
            self.set_frame(ctx, f);
            self.shown_t = pts;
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
                self.next_player = self.start_player(na, nb);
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
            ctx.request_repaint();
        }
        if let Some(t) = next_seg {
            self.play_from(t);
        } else if stop {
            self.player = None;
            if let Some((_, b, _)) = self.segments.last() {
                self.playhead = *b;
            }
        }

        if !self.is_playing() && (self.playhead - self.shown_t).abs() > 0.02 {
            self.worker.request(&self.clip.path, self.playhead, PREVIEW_W, self.probe.width, self.probe.height);
            self.shown_t = self.playhead;
        }
        let scrub = self.worker.result.lock().unwrap().take();
        if let Some((_, f)) = scrub
            && !self.is_playing()
        {
            self.set_frame(ctx, f);
        }

        let mut s = self.strip.lock().unwrap();
        for (i, slot) in s.iter_mut().enumerate() {
            if let Some(f) = slot.take() {
                let ci = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.data);
                self.strip_tex[i] = Some(ctx.load_texture(format!("strip{i}"), ci, egui::TextureOptions::LINEAR));
            }
        }
    }

    fn set_frame(&mut self, ctx: &egui::Context, f: RgbaFrame) {
        let ci = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.data);
        match &mut self.frame_tex {
            Some(t) if t.resolution() == [f.w, f.h] => t.set(ci, egui::TextureOptions::LINEAR),
            _ => self.frame_tex = Some(ctx.load_texture("preview", ci, egui::TextureOptions::LINEAR)),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, encoders: &[Encoder], cfg: &mut Config, dnd: Option<&mut DragOut>) -> EditorOut {
        let mut out = EditorOut::default();
        let ctx = ui.ctx().clone();
        self.update_frames(&ctx);
        self.poll_job(&mut out);

        if !ctx.egui_wants_keyboard_input() {
            let (space, s, del, left, right, shift, home, end) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Space),
                    i.key_pressed(egui::Key::S),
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
            if s && !self.split() {
                out.toasts.push(("Move the playhead inside a section to split it".into(), PINK()));
            }
            if del && !self.delete_selected() {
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

        self.header(ui, &mut out);
        ui.add_space(12.0);

        egui::Panel::right("export_panel")
            .exact_size(340.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 16, right: 0, top: 0, bottom: 0 }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    self.share_chip(ui, encoders, cfg, &mut out, dnd);
                    ui.add_space(12.0);
                    self.mixer(ui);
                    ui.add_space(12.0);
                    self.images_panel(ui, cfg, &mut out);
                    ui.add_space(12.0);
                    if self.cam.is_some() {
                        self.webcam_panel(ui, &mut out);
                        ui.add_space(12.0);
                    }
                    self.export_panel(ui, encoders, cfg, &mut out);
                });
            });

        egui::CentralPanel::no_frame().show(ui, |ui| {
            let timeline_h = 150.0;
            let avail = ui.available_size();
            let ph = (avail.y - timeline_h).max(160.0);
            let pw = avail.x;
            let aspect = self.probe.width as f32 / self.probe.height.max(1) as f32;
            let (vw, vh) = if pw / ph > aspect { (ph * aspect, ph) } else { (pw, pw / aspect) };
            let (area, resp) = ui.allocate_exact_size(Vec2::new(pw, vh), Sense::click_and_drag());
            let vrect = Rect::from_center_size(area.center(), Vec2::new(vw, vh));
            // The exported frame: the 9:16 window when cropping, otherwise the whole video.
            let frame = self.settings.crop.map_or(vrect, |x| {
                let width = vh * 9. / 16.;
                Rect::from_min_size(vrect.min + Vec2::new((vw - width).max(0.) * x, 0.), Vec2::new(width, vh))
            });
            let picture_rects: Vec<Rect> = self
                .settings
                .overlays
                .iter()
                .map(|o| {
                    let (x, y, w, h) = image_overlay::placement(o, frame.width(), frame.height());
                    Rect::from_min_size(frame.min + Vec2::new(x, y), Vec2::new(w, h))
                })
                .collect();
            let picture_at = |p: Pos2| picture_rects.iter().rposition(|r| r.contains(p));
            let cam_rect = self.cam_rect(frame);
            if resp.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = ui.input(|i| i.pointer.press_origin())
            {
                let corner = self.overlay_sel.filter(|&s| picture_rects.get(s).is_some_and(|r| resize_handle(*r).contains(p)));
                self.overlay_drag = corner.map(OverlayDrag::Resize).or_else(|| picture_at(p).map(OverlayDrag::Move));
                if let Some(OverlayDrag::Move(i) | OverlayDrag::Resize(i)) = self.overlay_drag {
                    self.select_picture(Some(i));
                } else if let Some(r) = cam_rect.filter(|r| r.contains(p)) {
                    self.cam_drag = Some(p - r.min);
                } else if self.settings.crop.is_none() {
                    self.share_pending_drag = true;
                }
            }
            if let Some(grab) = self.cam_drag {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if resp.drag_stopped() || !resp.dragged() {
                    self.cam_drag = None;
                    // It goes to the corner nearest where it was let go.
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
                        if let Some(o) = self.settings.overlays.get_mut(i) {
                            o.x = (o.x + d.x / frame.width()).clamp(0., 1.);
                            o.y = (o.y + d.y / frame.height()).clamp(0., 1.);
                        }
                    }
                    OverlayDrag::Resize(i) => {
                        if let Some(o) = self.settings.overlays.get_mut(i) {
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
            ui.painter().rect_filled(vrect, CornerRadius::same(R_LG), Color32::BLACK);
            if let Some(t) = &self.frame_tex {
                egui::Image::new(t).corner_radius(CornerRadius::same(R_LG)).paint_at(ui, vrect);
            }
            theme::stroke_rect(ui.painter(), vrect, R_LG, Stroke::new(1.0, LINE()));
            if let Some(x) = &mut self.settings.crop {
                let width = vh * 9. / 16.;
                let travel = (vw - width).max(0.);
                if resp.dragged() && travel > 0. && self.overlay_drag.is_none() && self.cam_drag.is_none() {
                    *x = (*x + resp.drag_delta().x / travel).clamp(0., 1.);
                }
                resp.clone().on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                let crop = Rect::from_min_size(vrect.min + Vec2::new(travel * *x, 0.), Vec2::new(width, vh));
                for mask in [Rect::from_min_max(vrect.min, crop.left_bottom()), Rect::from_min_max(crop.right_top(), vrect.max)] {
                    ui.painter().rect_filled(mask, 0., Color32::from_black_alpha(170));
                }
                theme::stroke_rect(ui.painter(), crop, 0, Stroke::new(2., WHITE()));
            } else if !self.is_playing() && resp.hovered() {
                ui.painter().circle_filled(vrect.center(), 32.0, Color32::from_black_alpha(160));
                icons::paint(ui.painter(), Icon::Play, vrect.center() + Vec2::new(3.0, 0.0), 26.0, WHITE());
            }
            if self.settings.crop.is_none() && self.dnd_ok && resp.hovered() {
                let g = ui.painter().layout_no_wrap("Drag the video into any app to share".into(), font_semi(12.0), WHITE());
                let pr =
                    Rect::from_min_size(vrect.left_bottom() + Vec2::new(12.0, -12.0 - g.size().y - 10.0), g.size() + Vec2::new(34.0, 10.0));
                ui.painter().rect_filled(pr, CornerRadius::same(255), Color32::from_black_alpha(190));
                icons::paint(ui.painter(), Icon::Share, pr.left_center() + Vec2::new(14.0, 0.0), 12.0, BLUE());
                ui.painter().galley(pr.min + Vec2::new(26.0, 5.0), g, WHITE());
            }
            self.preview_frame = frame;
            // The webcam sits under the pictures, as in the export; while it's
            // dragged it follows the pointer.
            if let Some(r) = self.cam_rect(frame) {
                let r = match (self.cam_drag, ui.input(|i| i.pointer.latest_pos())) {
                    (Some(grab), Some(p)) => Rect::from_min_size(p - grab, r.size()),
                    _ => r,
                };
                self.paint_cam(ui, frame, r);
            }
            self.paint_pictures(ui, frame, &picture_rects);
            let hover = resp.hover_pos();
            if self.overlay_drag.is_none()
                && self.cam_drag.is_none()
                && let Some(p) = hover
            {
                let on_corner = self.overlay_sel.and_then(|s| picture_rects.get(s)).is_some_and(|r| resize_handle(*r).contains(p));
                if on_corner {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                } else if picture_at(p).is_some() || cam_rect.is_some_and(|r| r.contains(p)) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
            if resp.clicked() {
                match resp.interact_pointer_pos().and_then(picture_at) {
                    Some(i) => self.select_picture(Some(i)),
                    None => {
                        self.select_picture(None);
                        self.toggle_play();
                    }
                }
            }
            ui.add_space(12.0);
            self.transport(ui);
            ui.add_space(8.0);
            self.timeline(ui);
            ui.add_space(6.0);
            self.tools(ui, &mut out);
        });
        out
    }

    fn header(&mut self, ui: &mut egui::Ui, out: &mut EditorOut) {
        ui.horizontal(|ui| {
            if theme::ghost_button(ui, "‹  Clips").clicked() {
                out.back = true;
            }
            ui.add_space(6.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.title)
                    .font(font_bold(20.0))
                    .frame(egui::Frame::NONE)
                    .desired_width(ui.available_width() - 420.0),
            );
            if r.lost_focus() && self.title.trim() != self.clip.title() {
                out.renamed = Some((self.clip.path.clone(), self.title.trim().to_string()));
                self.clip.meta.title = self.title.trim().to_string();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let star =
                    egui::Button::new(RichText::new(if self.favorite { "★" } else { "☆" }).font(font(18.0)).color(if self.favorite {
                        PINK()
                    } else {
                        DIM()
                    }))
                    .fill(BG2())
                    .corner_radius(CornerRadius::same(R_SM));
                if ui.add(star).on_hover_text("Favorite").clicked() {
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
            });
        });
    }

    fn transport(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
            ui.painter().circle_filled(r.center(), 20.0, if resp.hovered() { WHITE() } else { BLUE() });
            let icon = if self.is_playing() { Icon::Pause } else { Icon::Play };
            icons::paint(ui.painter(), icon, r.center() + Vec2::new(if self.is_playing() { 0.0 } else { 1.5 }, 0.0), 16.0, BG0());
            if resp.clicked() {
                self.toggle_play();
            }
            ui.add_space(6.0);
            ui.label(RichText::new(format!("{} / {}", media::clock(self.playhead), media::clock(self.dur()))).font(mono(14.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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

        p.rect_filled(rect, CornerRadius::same(R_MD), BG2());
        let sw = rect.width() / STRIP_N as f32;
        for (i, t) in self.strip_tex.iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(rect.left() + sw * i as f32, rect.top()), Vec2::new(sw + 0.5, h));
            if let Some(t) = t {
                let ts = t.resolution_vec2();
                let scale = (r.width() / ts.x).max(r.height() / ts.y);
                let shown = Vec2::new(r.width() / (ts.x * scale), r.height() / (ts.y * scale));
                let uv = Rect::from_center_size(Pos2::new(0.5, 0.5), shown);
                let mut cr = CornerRadius::ZERO;
                if i == 0 {
                    cr.nw = R_MD;
                    cr.sw = R_MD;
                }
                if i == STRIP_N - 1 {
                    cr.ne = R_MD;
                    cr.se = R_MD;
                }
                egui::Image::new(t).uv(uv).corner_radius(cr).paint_at(ui, r);
            }
        }

        let analysis = self.analysis.lock().unwrap().clone();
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
                        Stroke::new(1.4, WHITE().gamma_multiply(0.75)),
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
            if *speed != media::Speed::Normal && r.width() > 68. {
                p.text(r.center(), egui::Align2::CENTER_CENTER, format!("{}×", speed.rate()), font_bold(14.), WHITE());
            }
            p.rect_stroke(
                r,
                CornerRadius::same(R_SM),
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
                    CornerRadius { nw: R_SM, sw: R_SM, ne: 0, se: 0 }
                } else {
                    CornerRadius { ne: R_SM, se: R_SM, nw: 0, sw: 0 }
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
                p.rect_filled(r, CornerRadius::same(2), RED().gamma_multiply(0.9));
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
                    Stroke::new(1.5, WHITE().gamma_multiply(0.85)),
                );
                y += 7.0;
            }
            let c = Pos2::new(x, rect.bottom() + 1.0);
            let d = 5.0;
            p.add(egui::Shape::convex_polygon(
                vec![c + Vec2::new(0.0, -d), c + Vec2::new(d, 0.0), c + Vec2::new(0.0, d), c + Vec2::new(-d, 0.0)],
                WHITE(),
                Stroke::new(1.5, PINK()),
            ));
        }

        let px = x_of(self.playhead);
        p.line_segment([Pos2::new(px, rect.top() - 6.0), Pos2::new(px, rect.bottom() + 6.0)], Stroke::new(2.0, WHITE()));
        p.circle_filled(Pos2::new(px, rect.top() - 6.0), 5.0, WHITE());
        p.circle_stroke(Pos2::new(px, rect.top() - 6.0), 5.0, Stroke::new(1.5, PINK()));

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
        ui.horizontal(|ui| {
            if theme::ghost_button(ui, "Split  (S)").on_hover_text("Split the section under the playhead").clicked() && !self.split() {
                out.toasts.push(("Move the playhead inside a section to split it".into(), PINK()));
            }
            let can_del = self.segments.len() > 1 && self.selected.is_some();
            if ui
                .add_enabled(
                    can_del,
                    egui::Button::new(RichText::new("Remove section  (Del)").font(font_semi(13.0)))
                        .fill(BG2())
                        .stroke(Stroke::new(1.0, LINE()))
                        .corner_radius(CornerRadius::same(R_SM)),
                )
                .clicked()
            {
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
                        for speed in [Speed::Normal, Speed::Half, Speed::Quarter] {
                            ui.selectable_value(&mut self.segments[i].2, speed, format!("{}×", speed.rate()));
                        }
                    },
                );
                if old != self.segments[i].2 && self.is_playing() {
                    self.play_from(self.playhead);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("Space play · ←/→ seek").font(font(11.5)).color(FAINT()));
            });
        });
    }

    fn mixer(&mut self, ui: &mut egui::Ui) {
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Audio mix");
            if self.volumes.is_empty() {
                ui.label(RichText::new("This clip has no audio.").color(DIM()));
                return;
            }
            ui.add_space(4.0);
            for i in 0..self.volumes.len() {
                let label = self.clip.track_label(i);
                let kind = self.clip.meta.tracks.get(i).copied();
                let col = kind.map_or(BLUE(), theme::track_color);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(4.0, 26.0), Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(2), if self.muted[i] { FAINT() } else { col });
                    ui.label(RichText::new(&label).font(font_semi(13.5)).color(if self.muted[i] { DIM() } else { TEXT() }));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ic = if self.muted[i] { Icon::Muted } else { Icon::Speaker };
                        if icons::button(ui, ic, 28.0, if self.muted[i] { PINK() } else { TEXT() }, BG2())
                            .on_hover_text(if self.muted[i] { "Unmute" } else { "Mute" })
                            .clicked()
                        {
                            self.muted[i] = !self.muted[i];
                        }
                        ui.label(RichText::new(format!("{:>3.0}%", self.volumes[i] * 100.0)).font(mono(12.0)).color(DIM()));
                    });
                });
                ui.spacing_mut().slider_width = ui.available_width() - 12.0;
                ui.visuals_mut().selection.bg_fill = col.gamma_multiply(0.8);
                let r = ui.add_enabled(!self.muted[i], egui::Slider::new(&mut self.volumes[i], 0.0..=2.0).show_value(false));
                if r.double_clicked() {
                    self.volumes[i] = 1.0;
                }
                if self.clip.mic_tracks().contains(&i) {
                    let mut on = self.settings.denoise.as_ref().is_some_and(|d| d.tracks.contains(&i));
                    let r = ui
                        .add_enabled(!self.muted[i], egui::Checkbox::new(&mut on, "Clean up background noise"))
                        .on_hover_text("Takes fan, hum and hiss out of this track when you export or share. How strongly is set in Settings \u{203a} Audio.");
                    if r.changed() {
                        let mut tracks = self.settings.denoise.take().map(|d| d.tracks).unwrap_or_default();
                        tracks.retain(|t| *t != i);
                        if on {
                            tracks.push(i);
                            tracks.sort_unstable();
                        }
                        self.settings.denoise = export::Denoise::new(self.noise_level, tracks);
                    }
                }
                ui.add_space(2.0);
            }
        });
        let gains = self.gains();
        for p in self.player.iter().chain(&self.next_player) {
            p.set_volumes(&gains);
        }
    }

    fn select_picture(&mut self, i: Option<usize>) {
        if i != self.overlay_sel {
            self.overlay_sel = i;
            self.preset_name = i.and_then(|i| self.settings.overlays.get(i)).map(|o| o.label.clone()).unwrap_or_default();
        }
    }

    /// The picture's texture, loaded once. None if the file can't be read.
    fn picture_texture(&mut self, ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
        self.overlay_tex
            .entry(path.to_path_buf())
            .or_insert_with(|| {
                let img = image::open(path).ok()?.to_rgba8();
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                Some(ctx.load_texture(format!("overlay:{}", path.display()), ci, egui::TextureOptions::LINEAR))
            })
            .clone()
    }

    fn paint_pictures(&mut self, ui: &egui::Ui, frame: Rect, rects: &[Rect]) {
        let painter = ui.painter().with_clip_rect(frame);
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        for (i, rect) in rects.iter().enumerate() {
            let (path, opacity) = (self.settings.overlays[i].image.clone(), self.settings.overlays[i].opacity);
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
            p.circle_filled(handle.center(), 6.0, WHITE());
            p.circle_stroke(handle.center(), 6.0, Stroke::new(1.5, PINK()));
        }
    }

    fn images_panel(&mut self, ui: &mut egui::Ui, cfg: &mut Config, out: &mut EditorOut) {
        let ctx = ui.ctx().clone();
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Images");
            if self.settings.overlays.is_empty() {
                ui.label(RichText::new("Put a logo, watermark or sticker on your clip.").font(font(12.0)).color(DIM()));
            }
            ui.add_space(4.0);
            let mut remove = None;
            for i in 0..self.settings.overlays.len() {
                let sel = self.overlay_sel == Some(i);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
                let p = ui.painter();
                p.rect_filled(
                    rect,
                    CornerRadius::same(R_MD),
                    if sel {
                        BG3()
                    } else if resp.hovered() {
                        BG2()
                    } else {
                        BG1()
                    },
                );
                if sel {
                    theme::stroke_rect(p, rect, R_MD, Stroke::new(1.0, PINK().gamma_multiply(0.6)));
                }
                let thumb = Rect::from_min_size(rect.left_top() + Vec2::new(7.0, 7.0), Vec2::splat(30.0));
                let path = self.settings.overlays[i].image.clone();
                if let Some(t) = self.picture_texture(&ctx, &path) {
                    let [w, h] = t.resolution();
                    let fit = Rect::from_center_size(thumb.center(), egui::vec2(w as f32, h as f32) * (30.0 / w.max(h) as f32));
                    ui.painter().image(t.id(), fit, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                let label = &self.settings.overlays[i].label;
                ui.painter().text(rect.left_center() + Vec2::new(46.0, 0.0), egui::Align2::LEFT_CENTER, label, font_semi(13.0), TEXT());
                let remove_rect = Rect::from_center_size(rect.right_center() - Vec2::new(44.0, 0.0), Vec2::new(76.0, 26.0));
                if ui
                    .put(remove_rect, egui::Button::new(RichText::new("Remove").font(font(12.0))).wrap_mode(egui::TextWrapMode::Extend))
                    .clicked()
                {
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
                self.settings.overlays.remove(i);
                self.overlay_drag = None;
                self.select_picture(None);
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Add image…").clicked()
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
            });
            if !self.settings.overlays.is_empty() {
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
        self.settings.overlays.push(overlay);
        let last = self.settings.overlays.len() - 1;
        self.select_picture(Some(last));
        self.preset_name = self.settings.overlays[last].label.clone();
    }

    /// Size, opacity and "save as preset" for the selected picture.
    fn picture_controls(&mut self, ui: &mut egui::Ui, i: usize, cfg: &mut Config, out: &mut EditorOut) {
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 4, top: 2, bottom: 8 }).show(ui, |ui| {
            let o = &mut self.settings.overlays[i];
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
                if ui.add_enabled(!name.is_empty(), egui::Button::new(label)).clicked() || (entered && !name.is_empty()) {
                    let mut overlay = self.settings.overlays[i].clone();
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
                    self.settings.overlays[i] = overlay;
                    cfg.save();
                }
            });
        });
    }

    /// Rename, auto-add and delete saved images.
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
                if ui.small_button("Delete").clicked() {
                    delete = Some(ix);
                }
            });
            if ui.checkbox(&mut cfg.overlay_presets[ix].auto_add, RichText::new("Add to every new edit").font(font(12.0))).changed() {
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
                .chain(self.settings.overlays.iter().map(|o| o.image.as_path()))
                .collect();
            image_overlay::forget(&gone.overlay.image, &in_use);
            changed = true;
        }
        if changed {
            cfg.save();
        }
    }

    fn resolve_encoders(&self, encoders: &[Encoder]) -> (Option<Encoder>, Option<Encoder>) {
        let main = crate::recorder::pick_encoder(encoders, &self.settings.encoder_key, self.settings.codec)
            .filter(|e| e.codec == self.settings.codec)
            .or_else(|| encoders::best_for(encoders, self.settings.codec).cloned());
        let fallback = encoders
            .iter()
            .find(|e| e.api == Api::Software && e.codec == self.settings.codec)
            .or_else(|| encoders.iter().find(|e| e.name == "libx264"))
            .cloned();
        (main, fallback)
    }

    fn plan_for(&self, preset: Preset, codec_eff: f64) -> Plan {
        let mut s = self.settings.clone();
        s.preset = preset;
        export::plan(&s, &self.probe, self.clip.size, &self.segments, &self.gains(), codec_eff)
    }

    fn export_panel(&mut self, ui: &mut egui::Ui, encoders: &[Encoder], cfg: &mut Config, out: &mut EditorOut) {
        let eff = self.settings.codec.efficiency();
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Export");
            ui.add_space(4.0);
            let list = presets(self.custom_mb);
            for (ix, (name, preset, hint)) in list.iter().enumerate() {
                let plan = self.plan_for(*preset, eff);
                let sel = self.preset_ix == ix;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::click());
                let p = ui.painter();
                p.rect_filled(
                    rect,
                    CornerRadius::same(R_MD),
                    if sel {
                        BG3()
                    } else if resp.hovered() {
                        BG2()
                    } else {
                        BG1()
                    },
                );
                if sel {
                    theme::flag_bar(p, Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 10.0), Vec2::new(3.0, rect.height() - 20.0)));
                    theme::stroke_rect(p, rect, R_MD, Stroke::new(1.0, BLUE().gamma_multiply(0.6)));
                }
                p.text(
                    rect.left_top() + Vec2::new(14.0, 9.0),
                    egui::Align2::LEFT_TOP,
                    *name,
                    font_semi(13.5),
                    if sel { WHITE() } else { TEXT() },
                );
                let sub = if sel || ix < 4 { plan.summary() } else { hint.to_string() };
                p.text(rect.left_top() + Vec2::new(14.0, 29.0), egui::Align2::LEFT_TOP, sub, font(11.5), DIM());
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
            if self.preset_ix == list.len() - 1 {
                ui.horizontal(|ui| {
                    ui.label("Target size");
                    if ui.add(egui::DragValue::new(&mut self.custom_mb).range(1.0..=4000.0).speed(0.5).suffix(" MB")).changed() {
                        self.settings.preset = Preset::Target(self.custom_mb);
                    }
                });
            }

            ui.add_space(6.0);
            let mut vertical = self.settings.crop.is_some();
            if ui
                .add_enabled(
                    self.probe.width * 16 >= self.probe.height * 9,
                    egui::Checkbox::new(&mut vertical, "Vertical 9:16 · 1080×1920"),
                )
                .changed()
            {
                self.settings.crop = vertical.then_some(0.5);
            }
            if vertical {
                ui.small("Drag the preview sideways to frame your clip.");
            }
            egui::CollapsingHeader::new(RichText::new("Advanced").font(font_semi(13.0))).show(ui, |ui| {
                egui::Grid::new("adv").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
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
                    ui.label("Encoder");
                    let (main, _) = self.resolve_encoders(encoders);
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

            ui.add_space(6.0);
            ui.label(RichText::new("File name").font(font(12.0)).color(DIM()));
            ui.add(egui::TextEdit::singleline(&mut self.settings.name).desired_width(f32::INFINITY));
            ui.add_space(8.0);

            let preset = list[self.preset_ix.min(list.len() - 1)].1;
            self.settings.preset = preset;
            let plan = self.plan_for(preset, eff);
            let (main, fallback) = self.resolve_encoders(encoders);
            let enc_label = if plan.copy {
                "stream copy".to_string()
            } else {
                main.as_ref().map_or_else(|| "no encoder".into(), |e| e.api.label().to_string())
            };
            egui::Frame::new().fill(BG2()).corner_radius(CornerRadius::same(R_MD)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(format!("{}×{} · {:.0} fps", plan.width, plan.height, plan.fps)).font(font_semi(12.5)));
                        ui.label(
                            RichText::new(format!(
                                "{} · {} · {}",
                                if plan.copy { self.probe.vcodec.to_uppercase() } else { self.settings.codec.label().to_string() },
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
            ui.add_space(8.0);

            if let Some(job) = &self.job {
                let st = job.status.lock().unwrap().clone();
                progress_bar(ui, st.progress);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&st.stage).font(font(12.0)).color(DIM()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Cancel").clicked() {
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
                let can = plan.copy || main.is_some();
                let w = ui.available_width();
                let btn = egui::Button::new(RichText::new("Export clip").font(font_bold(15.0)).color(BG0()))
                    .fill(if can { BLUE() } else { BG3() })
                    .corner_radius(CornerRadius::same(R_MD));
                let clicked = ui.add_enabled(can, btn.min_size(Vec2::new(w, 42.0))).clicked();
                let free = if clicked { crate::app::health::disk_space(&cfg.clips_dir).map(|d| d.0) } else { None };
                if let Some(f) = free.filter(|f| *f < plan.est_bytes + 200_000_000) {
                    self.result = Some(Err(format!(
                        "Not enough space on the clips drive: {} free, this export needs about {}.",
                        human_size(f),
                        human_size(plan.est_bytes)
                    )));
                } else if clicked {
                    let outp = export::output_path(&cfg.clips_dir, &self.settings.name);
                    cfg.export_encoder = self.settings.encoder_key.clone();
                    self.result = None;
                    self.player = None;
                    self.job = Some(export::start(
                        export::JobInput {
                            src: self.clip.path.clone(),
                            out: outp,
                            plan: plan.clone(),
                            segments: self.segments.clone(),
                            volumes: self.gains(),
                            encoder: main,
                            fallback,
                        },
                        ui.ctx().clone(),
                    ));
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
                            .corner_radius(CornerRadius::same(R_MD))
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Exported").font(font_semi(13.5)).color(GREEN()));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(RichText::new(human_size(*size)).font(mono(14.0)).color(WHITE()));
                                    });
                                });
                                ui.label(
                                    RichText::new(path.file_name().unwrap_or_default().to_string_lossy()).font(font(11.5)).color(DIM()),
                                );
                                ui.horizontal(|ui| {
                                    if ui.small_button("Show in folder").clicked() {
                                        crate::app::reveal(path);
                                    }
                                    if ui.small_button("Play").clicked() {
                                        crate::app::open_external(path);
                                    }
                                    if ui.small_button("Copy path").clicked() {
                                        ui.ctx().copy_text(path.display().to_string());
                                    }
                                });
                            });
                    }
                    Err(e) => {
                        ui.label(RichText::new(e).font(font(12.0)).color(RED()));
                    }
                }
            }
        });
        let _ = out;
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
        let (main, fallback) = self.resolve_encoders(encoders);
        let supported = dnd.as_ref().is_some_and(|d| d.supported());
        let why_not = dnd.as_ref().map_or_default(|d| d.why_not().to_string());
        self.dnd_ok = supported;
        let instant = plan.copy && self.untouched();
        let key = format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}",
            self.segments,
            self.gains(),
            self.settings,
            plan,
            main.as_ref().map(super::encoders::Encoder::key)
        );

        if self.share.as_ref().is_some_and(|s| s.key != key)
            && let Some(j) = self.share.take().and_then(|s| s.job)
        {
            j.cancel();
        }
        if instant && self.share.is_none() {
            self.share = Some(Share { key: key.clone(), job: None, ready: Some((self.clip.path.clone(), self.clip.size)), error: None });
        }
        if let Some(s) = &mut self.share {
            let done = s.job.as_ref().and_then(|j| j.status.lock().unwrap().done.clone());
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
            if plan.copy || main.is_some() {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                std::hash::Hash::hash(&key, &mut h);
                let dir = cfg.clips_dir.join(SHARE_DIR).join(format!("{:016x}", std::hash::Hasher::finish(&h)));
                let _ = std::fs::create_dir_all(&dir);
                let outp = crate::library::unique_path(&dir, &crate::game::sanitize(&self.settings.name), "mp4");
                let job = export::start(
                    export::JobInput {
                        src: self.clip.path.clone(),
                        out: outp,
                        plan: plan.clone(),
                        segments: self.segments.clone(),
                        volumes: self.gains(),
                        encoder: main,
                        fallback,
                    },
                    ui.ctx().clone(),
                );
                self.share = Some(Share { key: key.clone(), job: Some(job), ready: None, error: None });
            } else {
                self.share = Some(Share { key, job: None, ready: None, error: Some("No encoder for this codec".into()) });
            }
        }
        if resp.clicked() && self.share.as_ref().is_some_and(|s| s.error.is_some()) {
            self.share = None;
        }

        let ready = self.share.as_ref().and_then(|s| s.ready.clone());
        let progress = self.share.as_ref().and_then(|s| s.job.as_ref()).map(|j| j.status.lock().unwrap().progress);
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
        p.rect_filled(rect, CornerRadius::same(R_MD), if hot && supported { BG3() } else { BG2() });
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
        let done = self.job.as_ref().and_then(|j| j.status.lock().unwrap().done.clone());
        if let Some(res) = done {
            match &res {
                Ok((path, size)) => {
                    out.toasts.push((format!("Export finished · {}", human_size(*size)), GREEN()));
                    out.exported = true;
                    out.exported_path = Some(path.clone());
                }
                Err(e) => out.toasts.push((e.clone(), RED())),
            }
            self.result = Some(res);
            self.job = None;
        }
    }
}

fn progress_bar(ui: &mut egui::Ui, frac: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(5), BG3());
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * f, rect.height()));
        let clip = ui.painter_at(fill);
        theme::hgradient(&clip, rect, &[BLUE(), PINK(), WHITE()]);
    }
}

/// Drives the real editor UI with simulated mouse input, without a window.
#[cfg(test)]
mod picture_tests {
    use super::*;

    struct Harness {
        ctx: egui::Context,
        editor: Editor,
        cfg: Config,
        time: f64,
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
            editor.settings.overlays = vec![ImageOverlay {
                label: "Logo".into(),
                image: "no-such-picture.png".into(),
                x: 0.5,
                y: 0.5,
                size: 0.2,
                ..Default::default()
            }];
            let mut h = Harness { ctx, editor, cfg, time: 0.0 };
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
            let (editor, cfg) = (&mut self.editor, &mut self.cfg);
            let mut output = self.ctx.run_ui(input, |ui| {
                editor.ui(ui, &[], cfg, None);
            });
            // No renderer here, so drop the texture uploads on purpose.
            output.textures_delta.clear();
        }

        /// Presses at `from`, moves to `to` in small steps and lets go.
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
            &self.editor.settings.overlays[0]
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

        // Dragging the picture's body moves it by the same distance in the frame.
        let start = h.picture_rect().center();
        h.drag(start, start + Vec2::new(-frame.width() * 0.25, frame.height() * 0.2));
        assert!((h.picture().x - 0.25).abs() < 0.01, "x {}", h.picture().x);
        assert!((h.picture().y - 0.7).abs() < 0.01, "y {}", h.picture().y);
        assert!((h.picture().size - 0.2).abs() < 1e-6, "moving keeps the size");
        assert_eq!(h.editor.overlay_sel, Some(0), "the dragged picture is selected");
        assert!(!h.editor.share_pending_drag, "dragging a picture doesn't start drag-to-share");

        // Dragging the selected picture's corner resizes it around its centre.
        let corner = h.picture_rect().right_bottom();
        h.drag(corner, corner + Vec2::new(frame.width() * 0.05, 0.0));
        assert!((h.picture().size - 0.3).abs() < 0.01, "size {}", h.picture().size);
        assert!((h.picture().x - 0.25).abs() < 0.01, "resizing keeps the position");

        // It can't be dragged out of the frame entirely.
        let centre = h.picture_rect().center();
        h.drag(centre, centre + Vec2::new(-frame.width() * 2.0, -frame.height() * 2.0));
        assert_eq!((h.picture().x, h.picture().y), (0.0, 0.0));

        // Dragging empty video doesn't touch the picture.
        let before = h.picture().clone();
        let empty = frame.right_bottom() - Vec2::new(20.0, 20.0);
        h.drag(empty, empty - Vec2::new(200.0, 100.0));
        assert_eq!(h.picture(), &before);
    }
}
