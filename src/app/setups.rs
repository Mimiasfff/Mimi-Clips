use super::settings::hint;
use super::*;
use crate::setup::{self, Change, SECTIONS, Setup};

struct Opened {
    setup: Setup,
    chosen: Vec<bool>,
    changes: Vec<Vec<Change>>,
}

pub(super) struct SetupState {
    share: Vec<bool>,
    name: String,
    opened: Option<Opened>,
    before: Option<Box<Config>>,
}

impl Default for SetupState {
    fn default() -> Self {
        SetupState { share: vec![true; SECTIONS.len()], name: String::new(), opened: None, before: None }
    }
}

impl App {
    fn use_settings(&mut self, cfg: Config, ctx: &egui::Context) {
        self.cfg = cfg;
        self.apply_theme(ctx);
        ctx.set_zoom_factor(self.cfg.ui_scale);
        self.controller.set(&self.cfg.controller);
        #[cfg(windows)]
        hotkeys::rebind(Some(&self.cfg.hotkeys));
        self.cfg.save();
        if self.rec.is_running() && !self.in_session() {
            self.rec.stop();
            self.start_buffer();
        }
    }

    fn save_setup(&mut self) {
        let name = if self.setups.name.trim().is_empty() { "My MimiClip setup" } else { self.setups.name.trim() }.to_string();
        let text = match setup::export(&self.cfg, &name, &self.setups.share, Some(self.own_css())) {
            Ok(t) => t,
            Err(e) => return self.toast(e, RED()),
        };
        let file = rfd::FileDialog::new()
            .set_title("Save your setup")
            .add_filter("MimiClip setup", &[setup::EXTENSION])
            .set_file_name(format!("{}.{}", crate::game::sanitize(&name), setup::EXTENSION))
            .save_file();
        let Some(file) = file else { return };
        match std::fs::write(&file, text) {
            Ok(()) => self.toast("Setup saved. Send the file to a friend to share it.", GREEN()),
            Err(e) => self.toast(format!("The setup couldn't be saved: {e}"), RED()),
        }
    }

    fn open_setup(&mut self) {
        let file = rfd::FileDialog::new().set_title("Open a setup").add_filter("MimiClip setup", &[setup::EXTENSION, "toml"]).pick_file();
        let Some(file) = file else { return };
        match setup::open(&file) {
            Ok(setup) => self.show_setup(setup),
            Err(e) => self.toast(e, RED()),
        }
    }

    pub(super) fn show_setup(&mut self, setup: Setup) {
        let mut changes: Vec<Vec<Change>> = (0..SECTIONS.len()).map(|i| setup.changes(&self.cfg, i)).collect();
        if let Some(themes) = &setup.themes {
            let names = |list: &[setup::Css]| match list {
                [] => "none".to_string(),
                _ => list.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ").chars().take(80).collect(),
            };
            let mine = self.own_css();
            if mine.iter().map(|t| &t.css).ne(themes.iter().map(|t| &t.css)) {
                changes[0].push(Change { what: "Own themes".into(), from: names(&mine), to: names(themes) });
            }
        }
        let chosen = (0..SECTIONS.len()).map(|i| setup.has(i)).collect();
        self.setups.opened = Some(Opened { setup, chosen, changes });
        self.view = View::Settings;
        self.settings_page = SettingsPage::Sharing;
    }

    pub(super) fn setups_card(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Share yours").font(font_semi(13.5)));
        theme::rows(ui, "setup-name", |ui| {
            let field = egui::TextEdit::singleline(&mut self.setups.name).hint_text("My MimiClip setup").char_limit(60);
            theme::field_row(ui, "Name", field.desired_width(240.0));
        });
        for (s, on) in SECTIONS.iter().zip(&mut self.setups.share) {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(on, s.name);
                ui.label(RichText::new(s.about).font(font(12.0)).color(DIM()));
            });
        }
        theme::button_row(ui, |ui| {
            let any = self.setups.share.contains(&true);
            if theme::primary_button(ui, "Save to a file", GREEN(), any).clicked() && any {
                self.save_setup();
            }
            if theme::ghost_button(ui, "Open a setup").clicked() {
                self.open_setup();
            }
            if self.setups.before.is_some() && theme::ghost_button(ui, "Go back to my settings").clicked() {
                let ctx = ui.ctx().clone();
                if let Some(old) = self.setups.before.take() {
                    self.use_settings(*old, &ctx);
                    self.toast("Your own settings are back", GREEN());
                }
            }
        });
        hint(
            ui,
            "A setup never has your Discord links, account, folders, devices, pictures or game files in it. Opening one shows every change first, and it can't turn on a webcam, key saving, posting, clip clean-up, making clips smaller or automatic clips.",
        );
        let Some(mut o) = self.setups.opened.take() else { return };
        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new(format!("Open \u{201c}{}\u{201d}?", o.setup.name)).font(font_semi(14.0)));
        for (i, s) in SECTIONS.iter().enumerate().filter(|(i, _)| o.setup.has(*i)) {
            let n = o.changes[i].len();
            let count = match n {
                0 => "same as yours".to_string(),
                1 => "1 change".into(),
                _ => format!("{n} changes"),
            };
            ui.horizontal(|ui| {
                ui.checkbox(&mut o.chosen[i], s.name);
                ui.label(RichText::new(count).color(DIM()));
            });
            if n > 0 && o.chosen[i] {
                egui::CollapsingHeader::new("What changes").id_salt(("setup", i)).show(ui, |ui| {
                    for c in &o.changes[i] {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&c.what).font(font_semi(12.5)));
                            ui.label(RichText::new(format!("{} → {}", c.from, c.to)).color(DIM()));
                        });
                    }
                });
            }
        }
        let (mut close, mut apply) = (false, false);
        theme::button_row(ui, |ui| {
            apply = theme::primary_button(ui, "Use these", GREEN(), o.chosen.contains(&true)).clicked();
            close = theme::ghost_button(ui, "Cancel").clicked();
        });
        if apply {
            let new = o.setup.apply(&self.cfg, &o.chosen);
            self.setups.before = Some(Box::new(self.cfg.clone()));
            let ctx = ui.ctx().clone();
            self.use_settings(new, &ctx);
            if let Some(themes) = o.setup.themes.as_ref().filter(|_| o.chosen[0]) {
                self.wear_shared(&ctx, &o.setup.name, themes);
            }
            self.toast(format!("Now using \u{201c}{}\u{201d}", o.setup.name), GREEN());
        } else if !close {
            self.setups.opened = Some(o);
        }
    }
}
