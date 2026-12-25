use super::settings::{card, hint, more, note, when};
use super::*;
use crate::captions::{Line, paint};
use crate::speech::{self, Model};

fn model_state(ui: &mut egui::Ui, model: Model) {
    note(ui, model.about());
    let size = human_size(model.bytes());
    if let Some((which, part)) = speech::getting() {
        ui.horizontal(|ui| {
            ui.spinner();
            note(ui, &format!("Getting \u{201c}{}\u{201d}… {:.0} %", which.label(), part * 100.0));
            if theme::mini_button(ui, "Stop").clicked() {
                speech::stop_getting();
            }
        });
        return;
    }
    ui.horizontal(|ui| {
        if model.is_here() {
            note(ui, &format!("On this PC · {size}"));
            if theme::mini_button(ui, "Delete").clicked() {
                let _ = model.delete();
            }
        } else {
            note(ui, "Not on this PC yet");
            if theme::mini_main(ui, &format!("Download ({size})"), BLUE()).clicked() {
                speech::get(model, ui.ctx());
            }
            note(ui, &format!("from {}", speech::FROM));
        }
    });
    if let Some(trouble) = speech::trouble() {
        ui.label(RichText::new(format!("{}.", hide::text(&trouble))).font(font(12.0)).color(RED()));
    }
}

fn example(ui: &mut egui::Ui, look: &config::CaptionLook) {
    let wide = ui.available_width().min(360.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(wide, wide * 9.0 / 16.0), Sense::hover());
    let p = ui.painter_at(rect);
    theme::vgradient(&p, rect, Color32::from_rgb(92, 122, 150), Color32::from_rgb(38, 58, 52));
    let line = |text: &str, friend| Line { start: 0.0, end: 1.0, text: text.into(), friend };
    paint(&p, rect, look, &[&line("Did you see that?", false), &line("No way, that was crazy!", true)]);
}

impl App {
    pub(super) fn captions_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Captions", |ui| {
            let c = &mut self.cfg.captions;
            theme::switch(ui, &mut c.enabled, "Offer captions in the editor");
            hint(
                ui,
                "Writes what you and your friends say onto the video. MimiClip listens to the clip on this PC, it isn't sent anywhere. To tell you and your friends apart, your microphone and voice chat need their own sound tracks.",
            );
            when(ui, c.enabled, |ui| {
                theme::rows(ui, "captions", |ui| {
                    ui.label("Speech model");
                    ui.vertical(|ui| {
                        theme::segments(ui, |ui| {
                            for model in Model::ALL {
                                ui.selectable_value(&mut c.model, model, model.label());
                            }
                        });
                        model_state(ui, c.model);
                    });
                    ui.end_row();
                    ui.label("Language");
                    egui::ComboBox::from_id_salt("caption-language").width(220.0).selected_text(speech::language(&c.language)).show_ui(
                        ui,
                        |ui| {
                            for (code, name) in speech::LANGUAGES {
                                ui.selectable_value(&mut c.language, code.to_string(), *name);
                            }
                        },
                    );
                    ui.end_row();
                    ui.label("Show");
                    theme::segments(ui, |ui| {
                        ui.selectable_value(&mut c.short, false, "Whole sentences");
                        ui.selectable_value(&mut c.short, true, "A few words at a time");
                    });
                    ui.end_row();
                });
                theme::switch(ui, &mut c.graphics, "Use the graphics card");
                hint(ui, "Listening is a lot faster that way. If it doesn't work, MimiClip uses the processor.");
                more(ui, "How captions look", |ui| {
                    example(ui, &c.look);
                    crate::editor::caption_controls(ui, &mut c.look, "captions-look");
                    note(ui, "Captions you've already made keep their own look.");
                });
            });
        });
    }
}
