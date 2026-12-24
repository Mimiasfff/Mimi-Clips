use super::*;

const COMMON: [&str; 10] = ["threat", "hate", "scam", "sexual", "private", "fake", "copyright", "selfharm", "child", "violence"];

#[derive(Default)]
pub(super) struct Report {
    kind: &'static str,
    target: String,
    title: String,
    reason: String,
    text: String,
}

impl App {
    pub(super) fn open_report(&mut self, kind: &'static str, target: String, title: String) {
        self.community.report = Some(Report { kind, target, title, ..Default::default() });
    }

    pub(super) fn report_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.community.report.take() else { return };
        let mut reasons: Vec<(String, String)> =
            self.accounts.about.as_ref().map_or_default(|a| a.reasons.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
        reasons.sort_by_key(|(word, _)| COMMON.iter().position(|c| c == word).unwrap_or(if word == "other" { 100 } else { 50 }));
        let busy = self.community.working("/v1/report");
        let (mut keep, mut send) = (true, false);
        let shown = theme::dialog(ctx, "community-report", 440.0, |ui| {
            ui.label(RichText::new(&r.title).font(font_bold(17.0)).color(WHITE()));
            note(ui, "The people who run MimiClip see what you report and decide what to do. The other person isn't told who it was.");
            ui.add_space(6.0);
            ui.label("It's about");
            if reasons.is_empty() {
                ui.spinner();
            }
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 22.0;
                ui.spacing_mut().item_spacing.y = 5.0;
                for (word, about) in &reasons {
                    if ui.radio(r.reason == *word, about).clicked() {
                        r.reason.clone_from(word);
                    }
                }
            });
            ui.add_space(4.0);
            let field =
                egui::TextEdit::multiline(&mut r.text).hint_text("Anything else that helps (optional)").char_limit(1000).desired_rows(3);
            ui.add(field.desired_width(f32::INFINITY));
            if r.reason == "threat" || r.reason == "child" || r.reason == "selfharm" {
                ui.label(
                    RichText::new("If someone is in danger right now, call the police or an ambulance first (999 in the UK).")
                        .color(PINK()),
                );
            }
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                send = theme::primary_button(ui, "Send report", RED(), !busy && !r.reason.is_empty()).clicked();
                if theme::ghost_button(ui, "Cancel").clicked() {
                    keep = false;
                }
                if busy {
                    ui.spinner();
                }
            });
        });
        if send {
            let body = json!({ "kind": r.kind, "target": r.target, "reason": r.reason, "text": r.text.trim() });
            self.tell_server("/v1/report", &r.target.clone(), body, |app| {
                app.community.report = None;
                app.toast("Thank you. It'll be looked at.", GREEN());
            });
        }
        if keep && !shown.should_close() {
            self.community.report = Some(r);
        }
    }

    pub(super) fn appeal_row(&mut self, ui: &mut egui::Ui) {
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.community.appeal)
                .hint_text("Think it was wrong? Say why")
                .char_limit(2000)
                .desired_width(280.0),
        );
        let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (theme::ghost_button(ui, "Send appeal").clicked() || go) && !self.community.appeal.trim().is_empty() {
            let text = self.community.appeal.trim().to_string();
            self.tell_server("/v1/appeal", "", json!({ "text": text }), |app| {
                app.community.appeal.clear();
                app.toast("Your appeal is in. Someone will look at it.", GREEN());
            });
        }
    }

    pub(super) fn stopped_view(&mut self, ui: &mut egui::Ui, stopped: &Stopped) {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.set_max_width(520.0_f32.min(ui.available_width()));
            ui.label(RichText::new("Your account is on hold").font(font_bold(24.0)).color(WHITE()));
            let until = if stopped.until > 4_000_000_000 {
                "for good".to_string()
            } else {
                format!("until {} at {}", social::day_inside(stopped.until), social::clock(stopped.until))
            };
            ui.label(RichText::new(format!("You can't use the community {until}.")).color(DIM()));
            ui.add_space(10.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                box_of(ui, "Why", |ui| {
                    ui.label(if stopped.why.is_empty() { "It broke the rules." } else { &stopped.why });
                    ui.add_space(6.0);
                    ui.add_enabled_ui(!self.community.working("/v1/appeal"), |ui| {
                        ui.horizontal(|ui| self.appeal_row(ui));
                    });
                    note(ui, "Appeals are read by a person. Everything else in MimiClip still works as always.");
                });
            });
            ui.add_space(10.0);
            if theme::ghost_button(ui, "Account settings")
                .on_hover_text("Get a copy of your data, sign out or delete the account")
                .clicked()
            {
                self.view = View::Settings;
                self.settings_page = SettingsPage::Account;
            }
        });
    }
}
