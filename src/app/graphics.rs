use super::*;
use crate::config::Effort;
use crate::encoders::Api;
use crate::recorder::fit;

impl App {
    pub(super) fn size_rows(&mut self, ui: &mut egui::Ui) {
        ui.label("Picture size");
        ui.horizontal(|ui| {
            let auto = ui.selectable_label(self.cfg.auto_size, "Auto").on_hover_text(
                "The biggest picture that keeps your graphics card under the limit below: your screen's size, 1440p or 1080p.",
            );
            if auto.clicked() {
                self.cfg.auto_size = true;
            }
            for size in MaxRes::ALL {
                if ui.selectable_label(!self.cfg.auto_size && self.cfg.max_res == size, size.label()).clicked() {
                    self.cfg.auto_size = false;
                    self.cfg.max_res = size;
                }
            }
        });
        ui.end_row();

        if self.cfg.auto_size {
            ui.label("Graphics card use");
            ui.add(egui::Slider::new(&mut self.cfg.gpu_limit, 3..=50).prefix("under ").suffix(" %"))
                .on_hover_text("The most recording should take, as Task Manager shows it. Lower means a smaller picture sooner.");
            ui.end_row();
        }
    }

    pub(super) fn effort_rows(&mut self, ui: &mut egui::Ui) {
        let enc = crate::recorder::pick_encoder(&self.encoders, &self.cfg.ffmpeg_encoder, self.cfg.codec);
        if enc.is_some_and(|e| matches!(e.api, Api::Amf | Api::Nvenc | Api::Qsv)) {
            ui.label("Encoder effort");
            ui.horizontal(|ui| {
                for effort in Effort::ALL {
                    ui.selectable_value(&mut self.cfg.effort, effort, effort.label()).on_hover_text(match effort {
                        Effort::Light => "The least work for your graphics card, best while gaming.",
                        Effort::Balanced => "A little sharper in fast scenes, for more work.",
                        Effort::Quality => "The same effort as exports. Can take twice as much of your graphics card.",
                    });
                }
            });
            ui.end_row();
        }

        ui.label("Frame timing");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.cfg.steady_fps, false, "Only new pictures")
                .on_hover_text("Skips the moments where nothing on your screen changed, so a still screen costs almost nothing.");
            ui.selectable_value(&mut self.cfg.steady_fps, true, "Steady").on_hover_text(
                "Records the full frame rate even when nothing moves. Pick this if your video editor has trouble with your clips. It uses more of your graphics card.",
            );
        });
        ui.end_row();
    }

    pub(super) fn graphics_line(&self, ui: &mut egui::Ui) {
        let Some(active) = self.rec.active_path() else { return };
        let cfg = self.recording_cfg();
        let (w, h) = self.rec.size().unwrap_or_default();
        let load = self.rec.load();
        let using = load.map(|l| format!(" · {} of your graphics card", percent(l))).unwrap_or_default();
        ui.label(RichText::new(format!("Recording with {active} · {w}×{h}{using}")).color(BLUE()));
        if !cfg.auto_size {
            return;
        }
        if load.is_some_and(|l| l > f64::from(cfg.gpu_limit) * fit::SLACK) && h.min(w) <= 1080 {
            settings::hint(ui, "That's over your limit. 30 fps, 720p or HEVC under More video options take less.");
        } else if self.screen_size() != (w, h) {
            settings::hint(ui, "Smaller than your screen, to stay under your limit. Pick Same as screen to keep every pixel.");
        }
    }

    fn screen_size(&self) -> (u32, u32) {
        crate::desktop::monitors()
            .into_iter()
            .find(|m| self.cfg.monitor.is_empty() || self.cfg.monitor == m.name)
            .map_or((1920, 1080), |m| (m.width, m.height))
    }

    fn picture_size(&self) -> (u32, u32) {
        let (screen, cfg) = (self.screen_size(), &self.cfg);
        match self.rec.size() {
            Some(size) if cfg.auto_size => size,
            None if cfg.auto_size => fit::scaled(screen, fit::usual_size(screen, cfg.fps, cfg.gpu_limit)),
            _ => fit::scaled(screen, cfg.max_res),
        }
    }

    pub(super) fn record_size(&self) -> (f64, f64) {
        let (w, h) = self.picture_size();
        (f64::from(w), f64::from(h))
    }

    pub(super) fn size_banner(&mut self, ui: &mut egui::Ui) {
        if !self.cfg.size_note || !self.cfg.auto_size || self.view != View::Library {
            return;
        }
        let ((w, h), screen) = (self.picture_size(), self.screen_size());
        if (w, h) == screen {
            return;
        }
        let (mut keep, mut full) = (false, false);
        let frame = egui::Frame::new().fill(BG1()).stroke(Stroke::new(1.0, LINE())).corner_radius(CornerRadius::same(R_MD));
        frame.inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    keep = theme::ghost_button(ui, &format!("Keep {w}×{h}")).clicked();
                    full = theme::ghost_button(ui, &format!("Use {}×{}", screen.0, screen.1))
                        .on_hover_text("Every pixel of your screen, for more work. You can change this any time in Settings › Recording.")
                        .clicked();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let text = format!("New clips are {w}×{h}, lighter on your graphics card.");
                        ui.add(egui::Label::new(RichText::new(text).font(font_semi(13.0))).truncate());
                    });
                });
            });
        });
        ui.add_space(12.0);
        if !keep && !full {
            return;
        }
        self.cfg.size_note = false;
        if full {
            (self.cfg.auto_size, self.cfg.max_res) = (false, MaxRes::Native);
        }
        self.cfg.save();
        if full && self.rec.is_running() {
            self.rec.stop();
            self.start_buffer();
        }
    }
}

fn percent(load: f64) -> String {
    if load < 1.0 { "under 1 %".into() } else { format!("about {load:.0} %") }
}
