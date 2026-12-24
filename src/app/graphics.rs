use super::*;
use crate::config::Effort;
use crate::encoders::Api;
use crate::recorder::fit;

impl App {
    pub(super) fn size_rows(&mut self, ui: &mut egui::Ui) {
        ui.label("Picture size");
        theme::segments(ui, |ui| {
            let auto = ui.selectable_label(self.cfg.auto_size, "Auto").on_hover_text(
                "The biggest picture that keeps your graphics card under the limit below, starting with your screen's size.",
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

            ui.label("Auto goes down to");
            theme::segments(ui, |ui| {
                for size in MaxRes::SMALLEST {
                    ui.selectable_value(&mut self.cfg.smallest_size, size, size.label())
                        .on_hover_text("Auto only shrinks the picture to stay under your limit, and never below this.");
                }
            });
            ui.end_row();
        }
    }

    fn picked_api(&self) -> Option<Api> {
        crate::recorder::pick_encoder(&self.encoders, &self.cfg.ffmpeg_encoder, self.cfg.codec).map(|e| e.api)
    }

    pub(super) fn effort_rows(&mut self, ui: &mut egui::Ui) {
        let api = self.picked_api();
        if matches!(api, Some(Api::Amf | Api::Nvenc | Api::Qsv)) {
            ui.label("Encoder effort");
            theme::segments(ui, |ui| {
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
        if api == Some(Api::Amf) {
            ui.label("Encoder speed");
            theme::segments(ui, |ui| {
                ui.selectable_value(&mut self.cfg.full_speed, true, "Full").on_hover_text(
                    "Finishes every picture sooner, so your graphics card is busy for less of the time. Clips look the same.",
                );
                ui.selectable_value(&mut self.cfg.full_speed, false, "Power saving").on_hover_text(
                    "Lets the AMD driver slow the encoder down. That saves under a watt, but recording can show up as twice the use.",
                );
            });
            ui.end_row();
        }

        ui.label("Frame timing");
        theme::segments(ui, |ui| {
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
        let over = load.is_some_and(|l| l > f64::from(cfg.gpu_limit) * fit::SLACK);
        if over && !cfg.full_speed && self.picked_api() == Some(Api::Amf) {
            settings::hint(ui, "The encoder is on power saving, so your graphics card looks busier than it has to be.");
        } else if over && cfg.smallest_size.short_side().is_none_or(|s| h.min(w) <= s) {
            settings::hint(ui, "That's over your limit. 30 fps, a smaller picture or HEVC under More video options take less.");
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
            None if cfg.auto_size => fit::scaled(screen, fit::usual_size(cfg, screen)),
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
