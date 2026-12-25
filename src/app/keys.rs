use super::*;
use crate::controller::Action;

impl App {
    pub(super) fn poll_key_capture(&mut self, ctx: &egui::Context) {
        let Some(action) = self.key_capture else { return };
        if self.view != View::Settings || self.settings_page != SettingsPage::Hotkeys {
            self.end_key_capture();
            return;
        }
        let pressed = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            })
        });
        let Some((key, modifiers)) = pressed else {
            if !self.window_focused {
                self.end_key_capture();
            }
            return;
        };
        if key == egui::Key::Escape {
            self.end_key_capture();
            return;
        }
        match crate::shortcut::from_press(key, modifiers) {
            Ok(keys) => {
                self.cfg.hotkeys.set(action, keys);
                self.cfg.save();
                self.end_key_capture();
            }
            Err(why) => self.toast(why, PINK()),
        }
    }

    fn end_key_capture(&mut self) {
        self.key_capture = None;
        #[cfg(windows)]
        hotkeys::rebind(Some(&self.cfg.hotkeys));
    }

    pub(super) fn shortcut_rows(&mut self, ui: &mut egui::Ui, p: &PortalState) {
        if cfg!(unix) {
            for (d, t) in &p.bound {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(d).font(font_semi(13.5)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(if t.is_empty() { "unassigned" } else { t }).font(mono(13.0)).color(BLUE()));
                    });
                });
            }
            settings::hint(ui, "Change these in your desktop's shortcut settings.");
            return;
        }
        for action in Action::ALL {
            let keys = self.cfg.hotkeys.get(action).clone();
            let taken = !keys.is_empty() && !p.bound.iter().any(|(_, k)| *k == keys) && self.key_capture.is_none();
            ui.horizontal(|ui| {
                ui.label(RichText::new(action.label()).font(font_semi(13.5)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.key_capture == Some(action) {
                        if theme::ghost_button(ui, "Cancel").clicked() {
                            self.end_key_capture();
                        }
                        ui.label(RichText::new("Press the keys…").color(PINK()));
                        return;
                    }
                    if !keys.is_empty() && theme::ghost_button(ui, "Off").clicked() {
                        self.cfg.hotkeys.set(action, String::new());
                        self.cfg.save();
                        self.end_key_capture();
                    }
                    if theme::ghost_button(ui, "Change").clicked() {
                        self.key_capture = Some(action);
                        #[cfg(windows)]
                        hotkeys::rebind(None);
                    }
                    let shown = if keys.is_empty() { "off" } else { &keys };
                    ui.label(RichText::new(shown).font(mono(13.0)).color(if taken { RED() } else { BLUE() }));
                    if taken && ui.available_width() > 120.0 {
                        ui.label(RichText::new("used by another app").font(font(11.5)).color(RED()));
                    }
                });
            });
        }
        if self.cfg.hotkeys != crate::config::Hotkeys::default() && theme::ghost_button(ui, "Back to the usual shortcuts").clicked() {
            self.cfg.hotkeys = Default::default();
            self.cfg.save();
            self.end_key_capture();
        }
    }
}
