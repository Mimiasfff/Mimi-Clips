//! Settings › Hotkeys › Controller: which buttons do what.
use super::*;
use crate::controller::{self, Action, Family};

impl App {
    /// Waits for the buttons of a new combo, while the settings page shows.
    pub(super) fn poll_pad_capture(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pad_capture else { return };
        if self.view != View::Settings || self.settings_page != SettingsPage::Hotkeys || !self.cfg.controller.enabled {
            self.pad_capture = None;
            self.controller.capture(false);
            return;
        }
        let captured = self.controller.captured();
        if captured != 0 && self.controller.held() == 0 {
            *self.cfg.controller.combo_mut(action) = controller::buttons(captured);
            self.pad_capture = None;
            self.controller.capture(false);
            self.controller.set(&self.cfg.controller);
            self.cfg.save();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    pub(super) fn controller_card(&mut self, ui: &mut egui::Ui) {
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Controller");
            ui.checkbox(&mut self.cfg.controller.enabled, "Use controller buttons as shortcuts");
            if !self.cfg.controller.enabled {
                settings::hint(ui, "Hold buttons together, like View + RB, to save a clip without reaching for the keyboard.");
                return;
            }
            let pads = self.controller.pads();
            let family = pads.iter().find(|p| p.readable).map_or(Family::Xbox, |p| p.family);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let ready: Vec<&str> = pads.iter().filter(|p| p.readable).map(|p| p.name.as_str()).collect();
                if ready.is_empty() {
                    theme::pill(ui, "No controller", BG0(), PINK());
                    ui.label(RichText::new("Connect one or turn it on.").color(DIM()));
                } else {
                    theme::pill(ui, "Connected", BG0(), GREEN());
                    ui.label(RichText::new(ready.join(", ")).color(DIM()));
                }
            });
            for p in pads.iter().filter(|p| !p.readable) {
                ui.label(
                    RichText::new(format!(
                        "Found {}, but MimiClip isn't allowed to read it. Your account needs access to /dev/input, usually through the input group.",
                        p.name
                    ))
                    .color(RED()),
                );
            }
            ui.add_space(8.0);
            let mut start = None;
            egui::Grid::new("pad-combos").num_columns(3).spacing([18.0, 8.0]).show(ui, |ui| {
                for a in Action::ALL {
                    ui.label(a.label());
                    let combo = self.cfg.controller.combo(a).clone();
                    if self.pad_capture == Some(a) {
                        let live = controller::buttons(self.controller.captured());
                        let text =
                            if live.is_empty() { "Hold the buttons, then let go…".to_string() } else { controller::combo_label(&live, family) };
                        ui.label(RichText::new(text).font(font_semi(13.0)).color(PINK()));
                        if theme::ghost_button(ui, "Cancel").clicked() {
                            self.pad_capture = None;
                            self.controller.capture(false);
                        }
                    } else {
                        ui.horizontal(|ui| {
                            if combo.is_empty() {
                                ui.label(RichText::new("Not set").color(FAINT()));
                            } else {
                                ui.label(RichText::new(controller::combo_label(&combo, family)).font(mono(13.0)).color(BLUE()));
                                if let Some(other) = Action::ALL.into_iter().find(|o| *o != a && *self.cfg.controller.combo(*o) == combo) {
                                    ui.label(RichText::new(format!("same as {}", other.label().to_lowercase())).color(RED()));
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if theme::ghost_button(ui, "Set").clicked() {
                                start = Some(a);
                            }
                            if !combo.is_empty() && theme::ghost_button(ui, "Clear").clicked() {
                                self.cfg.controller.combo_mut(a).clear();
                            }
                        });
                    }
                    ui.end_row();
                }
            });
            if let Some(a) = start {
                self.pad_capture = Some(a);
                self.controller.capture(true);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("Hold for");
                ui.add(egui::Slider::new(&mut self.cfg.controller.hold_ms, 0..=1500).step_by(50.0).suffix(" ms"));
            });
            if cfg!(windows) {
                ui.checkbox(&mut self.cfg.controller.rumble, "Rumble when a clip, mark or screenshot is taken");
            }
            settings::hint(
                ui,
                if cfg!(windows) {
                    "Pick buttons your games don't use together; holding them a moment avoids accidental clips. MimiClip reads Xbox controllers and controllers that act like one."
                } else {
                    "Pick buttons your games don't use together; holding them a moment avoids accidental clips. MimiClip reads every controller the system sees."
                },
            );
        });
    }
}
