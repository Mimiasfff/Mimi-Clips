//! The clip editor: preview player, trim / split timeline, per-track audio
//! mixer (Game / Chat / Mic / Music), and the exporter panel.

use crate::config::Config;
use crate::dnd::DragOut;
use crate::encoders::{self, Api, Codec, Encoder};
use crate::export::{self, ExportSettings, Fps, Job, Plan, Preset, Res};
use crate::icons::{self, Icon};
use crate::library::Clip;
use crate::media::{self, FrameWorker, PlayRequest, Player, Probe, RgbaFrame, human_size};
use crate::theme::{self, *};
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const STRIP_N: usize = 14;
const PREVIEW_W: u32 = 1280;

#[derive(Clone, Copy)]
enum Drag {
    Playhead,
    Handle { seg: usize, start: bool },
}

#[derive(Default)]
pub struct EditorOut {
    pub back: bool,
    pub toasts: Vec<(String, Color32)>,
    pub renamed: Option<(PathBuf, String)>,
    pub favorite: Option<bool>,
    pub exported: bool,
    pub exported_path: Option<PathBuf>,
}

pub struct Editor {
    pub clip: Clip,
    /// Waveforms and dropped frames for the timeline, once worked out.
    analysis: Arc<Mutex<Option<Arc<media::Analysis>>>>,
    probe: Probe,
    segments: Vec<(f64, f64, crate::media::Speed)>,
    selected: Option<usize>,
    playhead: f64,
    player: Option<Player>,
    /// The next kept section, started just before a cut so it joins on
    /// without a pause.
    next_player: Option<Player>,
    /// The section that just ended, kept a moment so its last sound plays out.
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
    /// Throw-away render used for dragging the edit into another app.
    share: Option<Share>,
    /// The user started dragging before the render was ready.
    share_pending_drag: bool,
    /// Drag-out works in this session (set by the share chip each frame).
    dnd_ok: bool,
}

/// A drag-out render: lives in `<clips>/.share/`, never in the library, and
/// is cleaned up a day later.
struct Share {
    key: String,
    job: Option<Job>,
    ready: Option<(PathBuf, u64)>,
    error: Option<String>,
}

pub const SHARE_DIR: &str = ".share";

/// Startup housekeeping: remove drag-out renders older than a day (the
/// receiving app has long since copied or uploaded them) and exports left
/// unfinished by a crash.
pub fn clean_temp_files(clips_dir: &Path) {
    let day = std::time::Duration::from_secs(24 * 3600);
    if let Ok(rd) = std::fs::read_dir(clips_dir.join(SHARE_DIR)) {
        for e in rd.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > day);
            if old {
                let _ = std::fs::remove_dir_all(e.path());
            } else if let Ok(files) = std::fs::read_dir(e.path()) {
                files.flatten().map(|f| f.path()).filter(|p| export::is_partial(p)).for_each(|p| drop(std::fs::remove_file(p)));
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(clips_dir.join(crate::library::EXPORTS_DIR)) {
        rd.flatten().map(|f| f.path()).filter(|p| export::is_partial(p)).for_each(|p| drop(std::fs::remove_file(p)));
    }
}

/// Preset names, in the order the export panel lists them (for Settings).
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
        let worker = FrameWorker::new(ctx.clone());
        worker.request(&clip.path, 0.0, PREVIEW_W, probe.width, probe.height);

        // Timeline thumbnail strip, generated in the background.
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
        // Waveforms and dropped-frame stretches, also in the background.
        let analysis: Arc<Mutex<Option<Arc<media::Analysis>>>> = Arc::new(Mutex::new(None));
        {
            let (a, path, p, c) = (analysis.clone(), clip.path.clone(), probe.clone(), ctx.clone());
            std::thread::spawn(move || {
                *a.lock().unwrap() = Some(Arc::new(media::analyze(&path, &p)));
                c.request_repaint();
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
            .replace("{date}", &chrono::Local::now().format("%Y-%m-%d").to_string());
        let name = if name.trim().is_empty() { format!("{title} (edit)") } else { name };
        Editor {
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
                preset: preset_list[preset_ix].1,
                res: Res::Source,
                crop: None,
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
            clip,
            probe,
        }
    }

    /// Dev hook for screenshots: show a trimmed, split clip with a mix.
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
        // Jump into the next kept segment.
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
        // Playback frames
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
            // Nearing a cut: start the next section so it's decoded and
            // ready to take over on the exact frame the current one ends.
            if self.next_player.is_none()
                && let (Some(e), Some((na, nb, _))) = (cur_end, next)
                && let Some(at) = p.wall_time_of(e)
                && at.saturating_duration_since(std::time::Instant::now()) < std::time::Duration::from_millis(600)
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

        // Scrub frames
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

        // Strip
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

    // -----------------------------------------------------------------------

    pub fn ui(&mut self, ui: &mut egui::Ui, encoders: &[Encoder], cfg: &mut Config, dnd: Option<&mut DragOut>) -> EditorOut {
        let mut out = EditorOut::default();
        let ctx = ui.ctx().clone();
        self.update_frames(&ctx);
        self.poll_job(&mut out);

        // Shortcuts (when no text box has focus)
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
            // Dragging the preview itself shares the edit (picked up by the
            // share chip next frame, while the button is still held).
            if self.settings.crop.is_none() && resp.drag_started_by(egui::PointerButton::Primary) {
                self.share_pending_drag = true;
            }
            let vrect = Rect::from_center_size(area.center(), Vec2::new(vw, vh));
            ui.painter().rect_filled(vrect, CornerRadius::same(R_LG), Color32::BLACK);
            if let Some(t) = &self.frame_tex {
                egui::Image::new(t).corner_radius(CornerRadius::same(R_LG)).paint_at(ui, vrect);
            }
            theme::stroke_rect(ui.painter(), vrect, R_LG, Stroke::new(1.0, LINE()));
            if let Some(x) = &mut self.settings.crop {
                let width = vh * 9. / 16.;
                let travel = (vw - width).max(0.);
                if resp.dragged() && travel > 0. {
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
            if resp.clicked() {
                self.toggle_play();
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

        // Thumbnail strip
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
        // Waveform of the mix (at the mixer's volumes) along the bottom.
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
                // Square root so quiet sounds still show.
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

        // Cut-away regions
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
            // hatch
            let mut x = r.left() - h;
            while x < r.right() {
                let a = Pos2::new(x.max(r.left()), r.bottom() - (x.max(r.left()) - x));
                let bx = (x + h).min(r.right());
                let b = Pos2::new(bx, r.bottom() - (bx - x));
                p.line_segment([a, b], Stroke::new(1.0, Color32::from_white_alpha(14)));
                x += 9.0;
            }
        }

        // Segments + handles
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

        // Playhead
        // Where the recording dropped frames: a red line along the top.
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

        // Marks from the "mark this moment" hotkey.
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

        // Interaction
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

        // Ruler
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
                ui.add_space(2.0);
            }
        });
        // Volume and mute changes reach the playing sound live.
        let gains = self.gains();
        for p in self.player.iter().chain(&self.next_player) {
            p.set_volumes(&gains);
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

    /// Nothing cut, no volume changes: the original file can be dragged as is.
    fn untouched(&self) -> bool {
        let d = self.dur();
        self.segments.len() == 1
            && self.segments[0].0 <= 0.01
            && self.segments[0].1 >= d - 0.01
            && self.gains().iter().all(|g| (*g - 1.0).abs() < 1e-3)
    }

    /// "Drag to share": render the current edit to a throw-away file (on
    /// hover, so it's usually ready by the time you drag), then drag it into
    /// Discord, a browser, a folder… without adding it to the library.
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

        // Edits changed since the last render: drop it.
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
                let outp = dir.join(format!("{}.mp4", crate::game::sanitize(&self.settings.name)));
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
            self.share = None; // retry on next hover
        }

        let ready = self.share.as_ref().and_then(|s| s.ready.clone());
        let progress = self.share.as_ref().and_then(|s| s.job.as_ref()).map(|j| j.status.lock().unwrap().progress);
        let error = self.share.as_ref().and_then(|s| s.error.clone());
        let dragging = dnd.as_ref().is_some_and(|d| d.active());

        // Start the OS drag: right away if the file is ready, or as soon as it
        // is while the button is still held.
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

        // --- paint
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
