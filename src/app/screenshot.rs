use super::*;
use crate::config::ShotFormat;

pub(super) type ShotResult = Result<(PathBuf, String, bool), String>;

#[cfg(windows)]
fn hdr_picture(m: &crate::desktop::Monitor, white: u32, path: &Path) -> bool {
    let grab = format!("gfxcapture=hmonitor={}:capture_cursor=0:output_fmt=16bit,hwdownload,format=rgbaf16le", m.handle);
    let done = crate::process::command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-n"])
        .args(crate::hdr::VULKAN)
        .args(["-f", "lavfi", "-i", &grab, "-vf", &crate::hdr::live_to_normal(white, "rgb24")])
        .args(["-frames:v", "1", "-update", "1", "-q:v", "2"])
        .arg(path)
        .output();
    let ok = done.is_ok_and(|o| o.status.success()) && path.exists();
    if !ok {
        let _ = std::fs::remove_file(path);
        log::warn("Screenshot", "HDR screenshot failed, taking a normal one");
    }
    ok
}

impl App {
    #[cfg(windows)]
    fn screenshot_target(&self) -> String {
        if self.cfg.screenshot_monitor == "auto" {
            if self.cfg.monitor.is_empty() { "screen".into() } else { self.cfg.monitor.clone() }
        } else {
            self.cfg.screenshot_monitor.clone()
        }
    }

    #[cfg(unix)]
    fn screenshot_target(&self) -> String {
        let monitors: Vec<&str> = self.gsr.capture_options.iter().filter(|(_, v)| v.contains('x')).map(|(k, _)| k.as_str()).collect();
        if monitors.contains(&self.cfg.screenshot_monitor.as_str()) {
            return self.cfg.screenshot_monitor.clone();
        }
        if monitors.contains(&self.cfg.gsr_capture.as_str()) {
            return self.cfg.gsr_capture.clone();
        }
        "screen".into()
    }

    pub(super) fn take_screenshot(&mut self, ctx: &egui::Context) {
        #[cfg(unix)]
        if !self.gsr.installed {
            self.toast("Screenshots need gpu-screen-recorder – see Settings › Recording.", RED());
            return;
        }
        let game = self.games.for_clip();
        let clean = crate::game::sanitize(&game);
        let mut dir = self.cfg.clips_dir.join("Screenshots");
        if self.cfg.organize_by_game {
            dir = dir.join(&clean);
        }
        let stamp = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H-%M-%S").to_string();
        let ext = self.cfg.screenshot_format.ext();
        let target = self.screenshot_target();
        let clipboard = self.cfg.screenshot_clipboard;
        #[cfg(windows)]
        let hdr = self.cfg.hdr.mode != crate::config::HdrMode::Off;
        let tx = self.shot_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let path = crate::library::unique_path(&dir, &format!("{clean} {stamp}"), ext);
                #[cfg(windows)]
                let out = {
                    let m = crate::desktop::monitors()
                        .into_iter()
                        .find(|m| target == "screen" || target == m.name)
                        .ok_or("Screenshot monitor unavailable")?;
                    let hdr = if hdr { crate::desktop::hdr_white(&m.name) } else { None };
                    if let Some(white) = hdr
                        && hdr_picture(&m, white, &path)
                    {
                        let copied = clipboard && copy_image(&path, ext);
                        return Ok((path, game, copied));
                    }
                    crate::process::command("ffmpeg")
                        .args([
                            "-v",
                            "error",
                            "-nostdin",
                            "-n",
                            "-f",
                            "gdigrab",
                            "-draw_mouse",
                            "0",
                            "-offset_x",
                            &m.x.to_string(),
                            "-offset_y",
                            &m.y.to_string(),
                            "-video_size",
                            &format!("{}x{}", m.width, m.height),
                            "-i",
                            "desktop",
                            "-frames:v",
                            "1",
                            "-update",
                            "1",
                            "-q:v",
                            "2",
                        ])
                        .arg(&path)
                        .output()
                        .map_err(|e| e.to_string())?
                };
                #[cfg(unix)]
                let out = crate::process::command("gpu-screen-recorder")
                    .args(["-w", &target, "-cursor", "no", "-o"])
                    .arg(&path)
                    .stdin(std::process::Stdio::null())
                    .output()
                    .map_err(|e| e.to_string())?;
                if !out.status.success() || !path.exists() {
                    let err = String::from_utf8_lossy(&out.stderr);
                    let line = err.lines().rev().find(|l| l.contains("error")).unwrap_or("the capture failed");
                    return Err(line.trim().to_string());
                }
                let copied = clipboard && copy_image(&path, ext);
                Ok((path, game, copied))
            })();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub(super) fn screenshot_done(&mut self, r: ShotResult) {
        match r {
            Ok((p, game, copied)) => {
                let game = if game == "Desktop" { String::new() } else { game };
                self.lib.add_new(&p, crate::library::ClipMeta { game, ..Default::default() });
                let size = std::fs::metadata(&p).map_or(0, |m| m.len());
                let copied = if copied { " · copied" } else { "" };
                self.toast(format!("Screenshot saved · {}{copied}", human_size(size)), GREEN());
                let name = p.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
                if !(self.cfg.ingame_popup
                    && !self.window_focused
                    && crate::overlay::show("Screenshot saved", &format!("{}{copied}", human_size(size))))
                    && self.cfg.notifications
                {
                    hotkeys::notify("Screenshot saved", &name, Some(&p));
                }
            }
            Err(e) => self.toast(format!("Screenshot failed: {e}"), RED()),
        }
    }

    pub(super) fn screenshot_settings(&mut self, ui: &mut egui::Ui) {
        #[cfg(windows)]
        let monitors: Vec<_> = crate::desktop::monitors().into_iter().map(|m| (m.name, format!("{}×{}", m.width, m.height))).collect();
        #[cfg(unix)]
        let monitors: Vec<(String, String)> = self.gsr.capture_options.iter().filter(|(_, v)| v.contains('x')).cloned().collect();
        settings::card(ui, "Screenshots", |ui| {
            settings::note(ui, "Screenshots are saved in your clips folder, under Screenshots.");
            ui.add_space(6.0);
            theme::rows(ui, "shots", |ui| {
                ui.label("Format");
                theme::segments(ui, |ui| {
                    ui.selectable_value(&mut self.cfg.screenshot_format, ShotFormat::Png, "PNG").on_hover_text("Lossless, larger files");
                    ui.selectable_value(&mut self.cfg.screenshot_format, ShotFormat::Jpg, "JPG").on_hover_text("Smaller, quicker to share");
                });
                ui.end_row();

                ui.label("Monitor");
                let label = |k: &str| {
                    if k == "auto" {
                        match self.screenshot_target().as_str() {
                            "screen" => "Automatic (main monitor)".to_string(),
                            t => format!("Automatic ({t})"),
                        }
                    } else {
                        monitors.iter().find(|(m, _)| m == k).map_or(k.to_string(), |(m, v)| format!("{m} ({v})"))
                    }
                };
                let current = label(&self.cfg.screenshot_monitor);
                let mut pick = self.cfg.screenshot_monitor.clone();
                egui::ComboBox::from_id_salt("shot-monitor").width(240.0).selected_text(current).show_ui(ui, |ui| {
                    ui.selectable_value(&mut pick, "auto".to_string(), label("auto"));
                    for (m, v) in &monitors {
                        ui.selectable_value(&mut pick, m.clone(), format!("{m} ({v})"));
                    }
                });
                self.cfg.screenshot_monitor = pick;
                ui.end_row();

                ui.label("Clipboard");
                ui.vertical(|ui| {
                    theme::switch(ui, &mut self.cfg.screenshot_clipboard, "Copy each screenshot, ready to paste");
                    #[cfg(unix)]
                    if self.cfg.screenshot_clipboard && clipboard_tool().is_none() {
                        let pkg = if crate::config::is_wayland() { "wl-clipboard" } else { "xclip" };
                        super::settings::hint(
                            ui,
                            &format!("Install the {pkg} package to copy screenshots; until then they're only saved."),
                        );
                    }
                });
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if theme::ghost_button(ui, "Take one now").clicked() {
                    let ctx = ui.ctx().clone();
                    self.take_screenshot(&ctx);
                }
                if theme::ghost_button(ui, "Open screenshots folder").clicked() {
                    let dir = self.cfg.clips_dir.join("Screenshots");
                    let _ = std::fs::create_dir_all(&dir);
                    open_external(&dir);
                }
            });
        });
    }
}

#[cfg(windows)]
fn copy_image(path: &Path, _ext: &str) -> bool {
    let Ok(img) = image::open(path) else { return false };
    let mut bmp = std::io::Cursor::new(Vec::new());
    if img.to_rgb8().write_to(&mut bmp, image::ImageFormat::Bmp).is_err() {
        return false;
    }
    let Ok(_clipboard) = clipboard_win::Clipboard::new_attempts(10) else { return false };
    clipboard_win::raw::set_bitmap(bmp.get_ref()).is_ok()
}

#[cfg(unix)]
fn clipboard_tool() -> Option<&'static str> {
    let tool = if crate::config::is_wayland() { "wl-copy" } else { "xclip" };
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).any(|d| d.join(tool).is_file()).then_some(tool)
}

#[cfg(unix)]
fn copy_image(path: &Path, ext: &str) -> bool {
    let Some(tool) = clipboard_tool() else { return false };
    let mime = if ext == "png" { "image/png" } else { "image/jpeg" };
    let Ok(file) = std::fs::File::open(path) else { return false };
    let mut cmd = if tool == "wl-copy" {
        let mut c = std::process::Command::new("wl-copy");
        c.args(["--type", mime]);
        c
    } else {
        let mut c = std::process::Command::new("xclip");
        c.args(["-selection", "clipboard", "-t", mime]);
        c
    };
    if let Ok(mut child) = cmd.stdin(file).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        std::thread::spawn(move || child.wait());
        return true;
    }
    false
}

pub struct Viewer {
    edit: Option<ShotEdit>,
    saving: Option<Receiver<Result<PathBuf, String>>>,
    path: PathBuf,
    list: Vec<PathBuf>,
    tex: Option<(PathBuf, TextureHandle)>,
    loading: Option<(PathBuf, Receiver<Option<egui::ColorImage>>)>,
    broken: Option<PathBuf>,
    full: crate::full::Full,
}

impl App {
    pub(super) fn open_viewer(&mut self, path: PathBuf, list: Vec<PathBuf>) {
        let full = Default::default();
        self.viewer = Some(Viewer { edit: None, saving: None, path, list, tex: None, loading: None, broken: None, full });
    }

    pub(super) fn shot_key(&self) -> Option<String> {
        let p = self.portal.hold();
        p.bound.iter().find(|(d, key)| d.contains("screenshot") && !key.is_empty()).map(|(_, key)| key.clone())
    }

    pub(super) fn shot_hint(&self) -> String {
        self.shot_key().map_or_else(|| "No screenshot key set · Settings › Hotkeys".into(), |key| format!("{key} takes a screenshot"))
    }

    pub(super) fn viewer_overlay(&mut self, ctx: &egui::Context) {
        let Some(v) = &mut self.viewer else { return };
        if let Some(rx) = &v.saving {
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    let game = self.lib.clips.iter().find(|c| c.path == v.path).map_or_default(|c| c.meta.game.clone());
                    self.lib.add_new(&path, ClipMeta { game, ..Default::default() });
                    v.list.insert(0, path.clone());
                    v.path = path;
                    v.edit = None;
                    v.saving = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                result => {
                    v.saving = None;
                    let err = result.ok().and_then(Result::err).unwrap_or_else(|| "Image worker stopped".into());
                    self.toast(format!("Couldn't save copy: {err}"), RED());
                    return;
                }
            }
        }
        let here = |p: &PathBuf| self.lib.clips.iter().any(|c| c.path == *p);
        if !here(&v.path) {
            let at = v.list.iter().position(|p| *p == v.path).unwrap_or(0);
            v.list.retain(here);
            let Some(near) = v.list.get(at).or(v.list.last()) else {
                self.viewer = None;
                return;
            };
            (v.path, v.edit) = (near.clone(), None);
        }
        let ready = |p: Option<&PathBuf>| p == Some(&v.path);
        if !ready(v.tex.as_ref().map(|t| &t.0)) && !ready(v.loading.as_ref().map(|l| &l.0)) && !ready(v.broken.as_ref()) {
            let (tx, rx) = channel();
            let path = v.path.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let img = image::open(&path).ok().map(|i| {
                    let i = if i.width() > 3840 { i.resize(3840, 3840, image::imageops::FilterType::Triangle) } else { i };
                    let rgba = i.to_rgba8();
                    media::pixels(&rgba)
                });
                let _ = tx.send(img);
                c.request_repaint();
            });
            v.loading = Some((v.path.clone(), rx));
        }
        if let Some((p, rx)) = &v.loading
            && let Ok(img) = rx.try_recv()
        {
            if let Some(img) = img {
                let t = ctx.load_texture(format!("viewer:{}", p.display()), img, egui::TextureOptions::LINEAR);
                v.tex = Some((p.clone(), t));
            } else {
                v.broken = Some(p.clone());
            }
            v.loading = None;
        }

        let Some(clip) = self.lib.clips.iter().find(|c| c.path == v.path).cloned() else {
            self.viewer = None;
            return;
        };
        let idx = v.list.iter().position(|p| *p == v.path);
        let prev = idx.and_then(|i| i.checked_sub(1)).and_then(|i| v.list.get(i)).cloned();
        let next = idx.and_then(|i| v.list.get(i + 1)).cloned();
        let tex = v.tex.as_ref().filter(|(p, _)| *p == v.path).map(|(_, t)| t.clone());

        let waiting = if v.broken.as_ref() == Some(&v.path) { "This picture couldn't be opened" } else { "Loading…" };

        let mut go: Option<PathBuf> = None;
        let mut close = false;
        let mut act: Option<&str> = None;
        let modal_open = self.confirm_trash.is_some() || self.rename.is_some() || self.edit.is_some();
        if !modal_open && v.edit.is_none() {
            v.full.leaves(ctx);
            ctx.input(|i| {
                if i.key_pressed(egui::Key::Escape) {
                    close = true;
                }
                if i.key_pressed(egui::Key::ArrowLeft) {
                    go.clone_from(&prev);
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    go.clone_from(&next);
                }
                if i.key_pressed(egui::Key::Delete) {
                    act = Some("trash");
                }
            });
        }

        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("shot-viewer")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, bg) = ui.allocate_exact_size(screen.size(), Sense::click());
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::ZERO, theme::curtain());

            let bar = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 64.0));
            let mut bar_ui = ui.new_child(
                egui::UiBuilder::new().max_rect(bar.shrink2(Vec2::new(24.0, 12.0))).layout(Layout::left_to_right(Align::Center)),
            );
            if let Some(edit) = &mut v.edit {
                if v.saving.is_some() {
                    bar_ui.label("Saving copy…");
                } else if bar_ui.button("Cancel").clicked() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    v.edit = None;
                } else {
                    edit.toolbar(&mut bar_ui);
                    if theme::primary_button(&mut bar_ui, "Save as copy", GREEN(), true).clicked() {
                        let (tx, rx) = channel();
                        let src = v.path.clone();
                        let edits = edit.clone();
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(edits.save(&src).map_err(|e| e.to_string()));
                            ctx.request_repaint();
                        });
                        v.saving = Some(rx);
                    }
                }
            } else {
                bar_ui.vertical(|ui| {
                    ui.set_max_width((bar.width() - 700.).max(120.));
                    ui.add(egui::Label::new(RichText::new(clip.title()).font(font_bold(17.0)).color(WHITE())).truncate());
                    let when = clip.local_time();
                    let dims = clip.dims.map_or_default(|(w, h)| format!(" · {w}×{h}"));
                    let pos = idx.map_or_default(|i| format!("  ·  {} of {}", i + 1, v.list.len()));
                    ui.label(
                        RichText::new(format!("{} · {when}{dims} · {}{pos}", clip.game(), human_size(clip.size)))
                            .font(font(12.5))
                            .color(DIM()),
                    );
                });
                bar_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui.button("Close").on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                    if ui.button(RichText::new("Move to trash…").color(RED())).on_hover_text("Delete").clicked() {
                        act = Some("trash");
                    }
                    if ui.button("Show in folder").clicked() {
                        act = Some("reveal");
                    }
                    if ui.button("Open in image viewer").clicked() {
                        act = Some("open");
                    }
                    if ui.button("Full screen").on_hover_text("F11, or double-click the picture").clicked() {
                        act = Some("full");
                    }
                    if theme::ghost_button_if(ui, tex.is_some(), "Edit").clicked() {
                        v.edit = Some(ShotEdit::default());
                    }
                    if ui.button("Copy").on_hover_text("Ctrl+C").clicked() {
                        act = Some("copy");
                    }
                    let fav = clip.meta.favorite;
                    if ui
                        .button(RichText::new(if fav { "★ Favourite" } else { "☆ Favourite" }).color(if fav { PINK() } else { TEXT() }))
                        .clicked()
                    {
                        act = Some("fav");
                    }
                });
            }
            let area =
                Rect::from_min_max(Pos2::new(rect.left() + 70.0, bar.bottom() + 8.0), Pos2::new(rect.right() - 70.0, rect.bottom() - 24.0));
            match &tex {
                Some(t) => {
                    let ts = t.resolution_vec2();
                    let s = (area.width() / ts.x).min(area.height() / ts.y).min(1.0);
                    let r = Rect::from_center_size(area.center(), ts * s);
                    egui::Image::new(t).corner_radius(theme::corner(R_MD)).paint_at(ui, r);
                    theme::stroke_rect(ui.painter(), r, R_MD, Stroke::new(1.0, LINE()));
                    if let Some(edit) = &mut v.edit {
                        edit.canvas(ui, r, v.saving.is_none());
                    } else if !modal_open {
                        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                        let twice =
                            act == Some("full") || (bg.double_clicked() && bg.interact_pointer_pos().is_some_and(|p| r.contains(p)));
                        v.full.picture(ctx, twice, ts, &clip.title(), |ui, r| _ = ui.painter().image(t.id(), r, whole, Color32::WHITE));
                    }
                }
                None => {
                    ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, waiting, font(15.0), DIM());
                }
            }
            if v.edit.is_some() {
                return;
            }
            for (target, left) in [(&prev, true), (&next, false)] {
                let Some(t) = target else { continue };
                let c = if left { Pos2::new(rect.left() + 36.0, area.center().y) } else { Pos2::new(rect.right() - 36.0, area.center().y) };
                let r = Rect::from_center_size(c, Vec2::splat(44.0));
                let resp = ui.interact(r, egui::Id::unique("shot-nav").with(left), Sense::click());
                let col = if resp.hovered() { WHITE() } else { DIM() };
                ui.painter().circle_filled(c, 22.0, if resp.hovered() { BG3() } else { BG2() });
                let d = if left { -1.0 } else { 1.0 };
                let st = Stroke::new(2.5, col);
                ui.painter().line_segment([c + Vec2::new(-4.0 * d, -8.0), c + Vec2::new(4.0 * d, 0.0)], st);
                ui.painter().line_segment([c + Vec2::new(4.0 * d, 0.0), c + Vec2::new(-4.0 * d, 8.0)], st);
                if resp.clicked() {
                    go = Some(t.clone());
                }
            }
            if bg.clicked()
                && let Some(pos) = bg.interact_pointer_pos()
                && !bar.contains(pos)
                && !area.contains(pos)
            {
                close = true;
            }
        });

        match act {
            Some("fav") => {
                let f = !clip.meta.favorite;
                self.lib.update_meta(&clip.path, |m| m.favorite = f);
            }
            Some("copy") => self.copy_files(std::slice::from_ref(&clip.path)),
            Some("open") => open_external(&clip.path),
            Some("reveal") => reveal(&clip.path),
            Some("trash") => self.ask_trash(vec![clip.path.clone()]),
            _ => {}
        }
        if close {
            self.viewer = None;
        } else if let (Some(v), Some(p)) = (&mut self.viewer, go) {
            v.path = p;
        }
    }
}

#[derive(Clone, Default)]
struct ShotEdit {
    pen: bool,
    color: Option<Color32>,
    anchor: Option<Pos2>,
    crop: Option<Rect>,
    lines: Vec<(Color32, Vec<Pos2>)>,
}

impl ShotEdit {
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let line = ui.available_rect_before_wrap();
        let line = Rect::from_center_size(line.center(), Vec2::new(line.width(), 34.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(line), |ui| {
            theme::segments(ui, |ui| {
                ui.selectable_value(&mut self.pen, false, "Crop");
                ui.selectable_value(&mut self.pen, true, "Pen");
            });
        });
        for &color in &crate::themes::now().ribbon {
            let selected = self.pen && self.color.unwrap_or(crate::themes::now().ribbon[0]) == color;
            let stroke = Stroke::new(if selected { 2.5 } else { 1. }, if selected { WHITE() } else { LINE() });
            if ui.add(egui::Button::new("").min_size(Vec2::splat(23.)).fill(color).stroke(stroke)).clicked() {
                self.color = Some(color);
                self.pen = true;
            }
        }
        if theme::ghost_button_if(ui, !self.lines.is_empty(), "Undo pen").clicked() {
            self.lines.pop();
        }
        if theme::ghost_button_if(ui, self.crop.is_some(), "Reset crop").clicked() {
            self.crop = None;
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui, r: Rect, enabled: bool) {
        let resp = ui.interact(r, ui.scope_id().with("edit-shot"), Sense::drag()).on_hover_cursor(egui::CursorIcon::Crosshair);
        let space = egui::emath::RectTransform::from_to(Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)), r);
        if enabled
            && resp.dragged()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let uv = space.inverse().transform_pos_clamped(pos);
            if resp.drag_started() {
                let start = space.inverse().transform_pos_clamped(ui.input(|i| i.pointer.press_origin()).unwrap_or(pos));
                self.anchor = Some(start);
                if self.pen {
                    self.lines.push((self.color.unwrap_or(crate::themes::now().ribbon[0]), vec![start]));
                }
            }
            if self.pen {
                if let Some((_, line)) = self.lines.last_mut()
                    && line.last() != Some(&uv)
                {
                    line.push(uv);
                }
            } else if let Some(start) = self.anchor {
                let crop = Rect::from_two_pos(start, uv);
                if space.transform_rect(crop).size().min_elem() > 2. {
                    self.crop = Some(crop);
                }
            }
        }
        let painter = ui.painter_at(r);
        for (color, line) in &self.lines {
            let radius = r.height() * 0.003;
            painter.circle_filled(space * line[0], radius, *color);
            painter.add(egui::Shape::line(line.iter().map(|pt| space * *pt).collect(), Stroke::new(radius * 2., *color)));
        }
        if let Some(crop) = self.crop {
            let c = space.transform_rect(crop);
            for mask in [
                Rect::from_min_max(r.min, Pos2::new(r.right(), c.top())),
                Rect::from_min_max(Pos2::new(r.left(), c.bottom()), r.max),
                Rect::from_min_max(Pos2::new(r.left(), c.top()), c.left_bottom()),
                Rect::from_min_max(c.right_top(), Pos2::new(r.right(), c.bottom())),
            ] {
                painter.rect_filled(mask, 0., Color32::from_black_alpha(150));
            }
            theme::stroke_rect(&painter, c, 0, Stroke::new(2., theme::on_dark()));
        }
    }

    fn save(&self, src: &Path) -> image::ImageResult<PathBuf> {
        let mut img = image::open(src)?.into_rgba8();
        let (w, h) = img.dimensions();
        let size = Vec2::new(w as f32, h as f32);
        let radius = (size.y * 0.003).round().max(1.) as i32;
        for (color, line) in &self.lines {
            let ink = image::Rgba(color.to_array());
            let mut from = line[0].to_vec2() * size;
            for point in line {
                let to = point.to_vec2() * size;
                let steps = (to - from).length().ceil().max(1.) as u32;
                for i in 0..=steps {
                    let center = from + (to - from) * (i as f32 / steps as f32);
                    for y in -radius..=radius {
                        for x in -radius..=radius {
                            if x * x + y * y <= radius * radius
                                && let Some(px) = img.get_pixel_mut_checked((center.x as i32 + x) as u32, (center.y as i32 + y) as u32)
                            {
                                *px = ink;
                            }
                        }
                    }
                }
                from = to;
            }
        }
        if let Some(c) = self.crop {
            let x = ((c.left() * size.x).round() as u32).min(w - 1);
            let y = ((c.top() * size.y).round() as u32).min(h - 1);
            let right = ((c.right() * size.x).round() as u32).clamp(x + 1, w);
            let bottom = ((c.bottom() * size.y).round() as u32).clamp(y + 1, h);
            img = image::imageops::crop_imm(&img, x, y, right - x, bottom - y).to_image();
        }
        let path = crate::library::unique_path(
            src.parent().unwrap_or(Path::new(".")),
            &format!("{} (edited)", src.file_stem().unwrap_or_default().to_string_lossy()),
            "png",
        );
        let mut file = std::fs::File::create_new(&path)?;
        if let Err(err) = img.write_to(&mut file, image::ImageFormat::Png) {
            let _ = std::fs::remove_file(&path);
            return Err(err);
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_keeps_original_and_crops_ink() {
        let dir = std::env::temp_dir().join(format!("mimiclip-draw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("shot.png");
        image::RgbaImage::new(200, 100).save(&src).unwrap();
        let edit = ShotEdit {
            crop: Some(Rect::from_min_max(Pos2::new(0.25, 0.2), Pos2::new(0.75, 0.8))),
            lines: vec![(Color32::RED, vec![Pos2::new(0., 0.5), Pos2::new(1., 0.5)])],
            ..Default::default()
        };
        let out = edit.save(&src).unwrap();
        assert_ne!(out, edit.save(&src).unwrap());
        let result = image::open(out).unwrap().into_rgba8();
        assert_eq!(result.dimensions(), (100, 60));
        assert_eq!(result.get_pixel(50, 30).0, [255, 0, 0, 255]);
        assert_eq!(image::open(src).unwrap().into_rgba8().get_pixel(100, 50).0, [0; 4]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
