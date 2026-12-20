//! Screenshots (F7 by default): one frame through gpu-screen-recorder's
//! monitor capture, which needs no permission prompt, saved next to your
//! clips in `Screenshots/` and copied to the clipboard.

use super::*;
use crate::config::ShotFormat;

impl App {
    /// The monitor to capture: the one picked in settings, else the one the
    /// replay buffer records, else the first.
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
        let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M-%S");
        let ext = self.cfg.screenshot_format.ext();
        let target = self.screenshot_target();
        let clipboard = self.cfg.screenshot_clipboard && clipboard_tool().is_some();
        let tx = self.shot_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let path = crate::library::unique_path(&dir, &format!("{clean} {stamp}"), ext);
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
                if clipboard {
                    copy_image(&path, ext);
                }
                Ok((path, game))
            })();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub(super) fn screenshot_done(&mut self, r: Result<(PathBuf, String), String>) {
        match r {
            Ok((p, game)) => {
                let game = if game == "Desktop" { String::new() } else { game };
                self.lib.add_new(&p, crate::library::ClipMeta { game, ..Default::default() });
                let size = std::fs::metadata(&p).map_or(0, |m| m.len());
                let copied = if self.cfg.screenshot_clipboard && clipboard_tool().is_some() { " · copied" } else { "" };
                self.toast(format!("Screenshot saved · {}{copied}", human_size(size)), GREEN());
                if self.cfg.notifications {
                    hotkeys::notify("Screenshot saved", &p.display().to_string(), Some(&p));
                }
            }
            Err(e) => self.toast(format!("Screenshot failed: {e}"), RED()),
        }
    }

    /// Settings › Hotkeys › Screenshots.
    pub(super) fn screenshot_settings(&mut self, ui: &mut egui::Ui) {
        let monitors: Vec<(String, String)> = self.gsr.capture_options.iter().filter(|(_, v)| v.contains('x')).cloned().collect();
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Screenshots");
            ui.label(
                RichText::new("Press F7 (change it above, like the other shortcuts) or run `mimiclip screenshot`. Screenshots are saved in your clips folder under Screenshots.")
                    .color(DIM()),
            );
            ui.add_space(6.0);
            egui::Grid::new("shots").num_columns(2).spacing([24.0, 10.0]).show(ui, |ui| {
                ui.label("Format");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.cfg.screenshot_format, ShotFormat::Png, "PNG").on_hover_text("Lossless, larger files");
                    ui.selectable_value(&mut self.cfg.screenshot_format, ShotFormat::Jpg, "JPG").on_hover_text("Smaller, quicker to share");
                });
                ui.end_row();

                ui.label("Monitor");
                let label = |k: &str| {
                    if k == "auto" {
                        match self.screenshot_target().as_str() { "screen" => "Automatic (main monitor)".to_string(), t => format!("Automatic ({t})") }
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
                    ui.checkbox(&mut self.cfg.screenshot_clipboard, "Copy each screenshot, ready to paste");
                    if self.cfg.screenshot_clipboard && clipboard_tool().is_none() {
                        let pkg = if crate::config::is_wayland() { "wl-clipboard" } else { "xclip" };
                        super::settings::hint(ui, &format!("Install the {pkg} package to copy screenshots; until then they're only saved."));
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

/// The clipboard tool for this session, if installed.
fn clipboard_tool() -> Option<&'static str> {
    let tool = if crate::config::is_wayland() { "wl-copy" } else { "xclip" };
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).any(|d| d.join(tool).is_file()).then_some(tool)
}

/// Put an image on the clipboard (wl-copy on Wayland, xclip on X11).
fn copy_image(path: &Path, ext: &str) {
    let mime = if ext == "png" { "image/png" } else { "image/jpeg" };
    let Ok(file) = std::fs::File::open(path) else { return };
    let mut cmd = if clipboard_tool() == Some("wl-copy") {
        let mut c = std::process::Command::new("wl-copy");
        c.args(["--type", mime]);
        c
    } else {
        let mut c = std::process::Command::new("xclip");
        c.args(["-selection", "clipboard", "-t", mime]);
        c
    };
    // The clipboard tool keeps running to serve pastes; don't wait for it.
    if let Ok(mut child) = cmd.stdin(file).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// The full-size screenshot viewer.
pub struct Viewer {
    path: PathBuf,
    /// The screenshots shown in the grid when it was opened, for ← / →.
    list: Vec<PathBuf>,
    tex: Option<(PathBuf, TextureHandle)>,
    loading: Option<(PathBuf, Receiver<Option<egui::ColorImage>>)>,
}

impl App {
    pub(super) fn open_viewer(&mut self, path: PathBuf, list: Vec<PathBuf>) {
        self.viewer = Some(Viewer { path, list, tex: None, loading: None });
    }

    /// The key bound to "Take a screenshot", as the desktop reports it.
    pub(super) fn shot_key(&self) -> String {
        let p = self.portal.lock().unwrap();
        p.bound
            .iter()
            .find(|(d, _)| d.contains("screenshot"))
            .map(|(_, t)| t.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "F7".into())
    }

    pub(super) fn viewer_overlay(&mut self, ctx: &egui::Context) {
        let Some(v) = &mut self.viewer else { return };
        // Load the full image off the UI thread.
        if v.tex.as_ref().is_none_or(|(p, _)| *p != v.path) && v.loading.as_ref().is_none_or(|(p, _)| *p != v.path) {
            let (tx, rx) = channel();
            let path = v.path.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let img = image::open(&path).ok().map(|i| {
                    let i = if i.width() > 3840 { i.resize(3840, 3840, image::imageops::FilterType::Triangle) } else { i };
                    let rgba = i.to_rgba8();
                    egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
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

        let mut go: Option<PathBuf> = None;
        let mut close = false;
        let mut act: Option<&str> = None;
        let modal_open = self.confirm_trash.is_some() || self.rename.is_some() || self.edit.is_some();
        if !modal_open {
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
            p.rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(246));

            // Top bar: title and details, actions on the right.
            let bar = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 64.0));
            let mut bar_ui = ui.new_child(
                egui::UiBuilder::new().max_rect(bar.shrink2(Vec2::new(24.0, 12.0))).layout(Layout::left_to_right(Align::Center)),
            );
            bar_ui.vertical(|ui| {
                ui.label(RichText::new(clip.title()).font(font_bold(17.0)).color(WHITE()));
                let when: chrono::DateTime<chrono::Local> = clip.modified.into();
                let dims = clip.dims.map_or_default(|(w, h)| format!(" · {w}×{h}"));
                let pos = idx.map_or_default(|i| format!("  ·  {} of {}", i + 1, v.list.len()));
                ui.label(
                    RichText::new(format!("{} · {}{dims} · {}{pos}", clip.game(), when.format("%b %-d, %H:%M"), human_size(clip.size)))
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
                if clipboard_tool().is_some() && ui.button("Copy").clicked() {
                    act = Some("copy");
                }
                let fav = clip.meta.favorite;
                if ui
                    .button(RichText::new(if fav { "★ Favorite" } else { "☆ Favorite" }).color(if fav { PINK() } else { TEXT() }))
                    .clicked()
                {
                    act = Some("fav");
                }
            });

            // The picture, fitted, with arrows at the sides.
            let area =
                Rect::from_min_max(Pos2::new(rect.left() + 70.0, bar.bottom() + 8.0), Pos2::new(rect.right() - 70.0, rect.bottom() - 24.0));
            match &tex {
                Some(t) => {
                    let ts = t.resolution_vec2();
                    let s = (area.width() / ts.x).min(area.height() / ts.y).min(1.0);
                    let r = Rect::from_center_size(area.center(), ts * s);
                    egui::Image::new(t).corner_radius(CornerRadius::same(R_MD)).paint_at(ui, r);
                    theme::stroke_rect(ui.painter(), r, R_MD, Stroke::new(1.0, LINE()));
                }
                None => {
                    ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, "Loading…", font(15.0), DIM());
                }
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
            // Clicking the dark backdrop (not the picture or bar) closes.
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
            Some("copy") => {
                let ext = clip.path.extension().map_or_default(|e| e.to_string_lossy().to_lowercase());
                copy_image(&clip.path, if ext == "png" { "png" } else { "jpg" });
                self.toast("Copied to clipboard", GREEN());
            }
            Some("open") => open_external(&clip.path),
            Some("reveal") => reveal(&clip.path),
            Some("trash") => {
                // Step to a neighbour first so the viewer stays open.
                let after = next.clone().or(prev.clone());
                if let Some(v) = &mut self.viewer {
                    v.list.retain(|p| *p != clip.path);
                }
                self.ask_trash(vec![clip.path.clone()]);
                if !self.lib.clips.iter().any(|c| c.path == clip.path) || self.confirm_trash.is_some() {
                    go = after;
                    if go.is_none() && self.confirm_trash.is_none() {
                        close = true;
                    }
                }
            }
            _ => {}
        }
        if close {
            self.viewer = None;
        } else if let (Some(v), Some(p)) = (&mut self.viewer, go) {
            v.path = p;
        }
    }
}
