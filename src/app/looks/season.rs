use super::*;
use crate::app::settings::{card, hint, note};

impl App {
    pub(in crate::app) fn undress(&mut self) {
        if dressed_up(&self.cfg) {
            self.cfg.seasons.look = DressUp::Off;
            self.toast("The seasonal look is off, so you see your own pick", DIM());
        }
    }

    pub(super) fn seasons_card(&mut self, ui: &mut egui::Ui) {
        let before = self.cfg.seasons.clone();
        card(ui, "Seasons", |ui| {
            let own = &mut self.cfg.seasons;
            theme::segments(ui, |ui| {
                ui.selectable_value(&mut own.look, DressUp::Off, "Off");
                ui.selectable_value(&mut own.look, DressUp::Decorations, "Just the decorations");
                ui.selectable_value(&mut own.look, DressUp::Everything, "The whole look");
            });
            hint(
                ui,
                "MimiClip dresses up for the time of year and changes by itself when the next season starts. Your own theme is back as soon as you switch this off.",
            );
            if own.look == DressUp::Off {
                return;
            }
            theme::switch(ui, &mut own.days, "Halloween, Christmas and New Year too");
            ui.horizontal_wrapped(|ui| {
                ui.label("Winter starts in");
                let mut south = seasons::south(own);
                theme::segments(ui, |ui| {
                    let north = ui.selectable_value(&mut south, false, "December").clicked();
                    if ui.selectable_value(&mut south, true, "June").clicked() || north {
                        own.south = Some(south);
                    }
                });
            });
            note(ui, &seasons::says(own));
        });
        if self.cfg.seasons != before {
            if self.cfg.seasons.look == DressUp::Decorations && before.look != DressUp::Decorations {
                self.cfg.decorations = true;
            }
            self.looks_changed(ui.ctx());
        }
    }
}
