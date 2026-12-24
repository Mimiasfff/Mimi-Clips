use super::*;
use crate::config::PressLook;
use crate::export::PressLayer;

#[derive(Default)]
pub(super) struct Buttons {
    pub saved: Option<PressLayer>,
    pub dragging: bool,
}

pub fn look_controls(ui: &mut egui::Ui, look: &mut PressLook, id: &str) -> bool {
    let mut keep = false;
    egui::Grid::new(id).num_columns(2).spacing(theme::GRID).show(ui, |ui| {
        let mut slider = |ui: &mut egui::Ui, name: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>| {
            ui.label(name);
            let r = ui.add(egui::Slider::new(v, range).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)));
            keep |= r.drag_stopped() || (r.changed() && !r.dragged());
            ui.end_row();
        };
        slider(ui, "Size", &mut look.size, 0.08..=0.6);
        slider(ui, "Across", &mut look.x, 0.0..=1.0);
        slider(ui, "Down", &mut look.y, 0.0..=1.0);
        slider(ui, "Opacity", &mut look.opacity, 0.1..=1.0);
        ui.label("Colours");
        ui.horizontal(|ui| {
            for (name, colour) in [
                ("Key", &mut look.key),
                ("Letters", &mut look.text),
                ("Pressed key", &mut look.pressed),
                ("Letters when pressed", &mut look.pressed_text),
            ] {
                keep |= ui.color_edit_button_srgb(colour).on_hover_text(name).changed();
            }
        });
        ui.end_row();
        ui.label("Controller");
        theme::segments(ui, |ui| {
            keep |= ui.selectable_value(&mut look.playstation, false, "Xbox").changed();
            keep |= ui.selectable_value(&mut look.playstation, true, "PlayStation").changed();
        });
        ui.end_row();
    });
    keep
}

impl Editor {
    pub(super) fn set_buttons(&mut self, look: PressLook, keep: bool, out: &mut EditorOut) {
        let Some(saved) = &mut self.buttons.saved else { return };
        saved.look = look.clone();
        self.settings.look.presses = Some(saved.clone()).filter(|p| p.look.show);
        if keep {
            out.presses = Some(look);
        }
    }

    pub(super) fn buttons_rect(&self, frame: Rect) -> Option<Rect> {
        let p = self.settings.look.presses.as_ref()?;
        let (x, y, w, h) = p.log.board().place(&p.look, frame.width(), frame.height());
        Some(Rect::from_min_size(frame.min + Vec2::new(x, y), Vec2::new(w, h)))
    }

    pub(super) fn paint_buttons(&self, ui: &egui::Ui, frame: Rect) {
        let (Some(p), Some(r)) = (&self.settings.look.presses, self.buttons_rect(frame)) else { return };
        let painter = ui.painter().with_clip_rect(frame);
        p.log.board().paint(&painter, r, &p.look, p.log.at(self.playhead));
        if self.buttons.dragging {
            theme::stroke_rect(&painter, r, 0, Stroke::new(1.5, PINK()));
        }
    }

    pub(super) fn drag_buttons(&mut self, ui: &egui::Ui, resp: &egui::Response, frame: Rect, out: &mut EditorOut) {
        if !self.buttons.dragging {
            return;
        }
        let (Some(r), Some(saved)) = (self.buttons_rect(frame), &self.buttons.saved) else {
            self.buttons.dragging = false;
            return;
        };
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let (d, room) = (resp.drag_delta(), frame.size() - r.size());
        let mut look = saved.look.clone();
        look.x = (look.x + d.x / room.x.max(1.0)).clamp(0.0, 1.0);
        look.y = (look.y + d.y / room.y.max(1.0)).clamp(0.0, 1.0);
        let done = resp.drag_stopped() || !resp.dragged();
        self.buttons.dragging = !done;
        self.set_buttons(look, done, out);
    }

    pub(super) fn buttons_panel(&mut self, ui: &mut egui::Ui, out: &mut EditorOut) {
        let Some(mut look) = self.buttons.saved.as_ref().map(|p| p.look.clone()) else { return };
        let before = look.clone();
        let mut keep = false;
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, "Buttons");
            keep |= theme::switch(ui, &mut look.show, "Show the buttons I pressed").changed();
            ui.add_enabled_ui(look.show, |ui| {
                keep |= look_controls(ui, &mut look, "clip-buttons");
                ui.label(RichText::new("You can also drag it in the preview.").font(font(12.0)).color(DIM()));
            });
        });
        if look != before || keep {
            self.set_buttons(look, keep, out);
        }
    }
}
