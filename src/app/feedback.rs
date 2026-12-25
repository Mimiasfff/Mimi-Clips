use super::settings::{note, when};
use super::*;
use crate::account::{self, Client, Saved, Trouble};
use serde_json::json;

const LONGEST: usize = 2000;
const KINDS: [(&str, &str, &str); 3] = [
    ("problem", "A problem", "What happened, and what did you expect instead?"),
    ("idea", "An idea", "What would you like MimiClip to do?"),
    ("other", "Something else", "What's on your mind?"),
];

pub(super) struct FeedbackState {
    open: bool,
    kind: usize,
    text: String,
    named: bool,
    with_details: bool,
    details: Option<String>,
    looking: Option<Receiver<String>>,
    trouble: Option<String>,
    job: Option<Receiver<Result<(), Trouble>>>,
}

impl Default for FeedbackState {
    fn default() -> Self {
        FeedbackState {
            open: false,
            kind: 0,
            text: String::new(),
            named: true,
            with_details: true,
            details: None,
            looking: None,
            trouble: None,
            job: None,
        }
    }
}

impl FeedbackState {
    fn body(&self) -> account::Json {
        let details = self.details.as_deref().filter(|_| self.with_details).unwrap_or_default();
        json!({ "kind": KINDS[self.kind].0, "text": self.text.trim(), "details": details })
    }
}

fn refused(t: Trouble) -> String {
    if t.code == "missing" { "MimiClip's server can't take feedback yet. Try again in a few days.".into() } else { t.message }
}

impl App {
    fn sender(&self) -> Option<&Saved> {
        self.account().filter(|a| a.server == account::home())
    }

    pub(super) fn open_feedback(&mut self) {
        self.feedback.open = true;
        self.feedback.trouble = None;
        if self.feedback.details.is_some() || self.feedback.looking.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let (ctx, shape) = (self.ctx.clone(), self.recording_shape());
        self.feedback.looking = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(format!("{}\nRecording  {shape}", log::this_pc()));
            ctx.request_repaint();
        });
    }

    fn send_feedback(&mut self) {
        let client = self.sender().filter(|_| self.feedback.named).map_or_else(|| Client::new(&account::home()), Saved::client);
        let (tx, rx) = channel();
        let (ctx, body) = (self.ctx.clone(), self.feedback.body());
        self.feedback.trouble = None;
        self.feedback.job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(client.act("/v1/feedback", body).map(drop));
            ctx.request_repaint();
        });
    }

    pub(super) fn feedback_dialog(&mut self, ctx: &egui::Context) {
        if let Some(details) = self.feedback.looking.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.feedback.details = Some(details);
            self.feedback.looking = None;
        }
        match self.feedback.job.as_ref().map(Receiver::try_recv) {
            Some(Ok(Ok(()))) => {
                self.feedback = FeedbackState::default();
                self.toast("Thank you! Your feedback is with the MimiClip team", GREEN());
            }
            Some(Ok(Err(t))) => {
                self.feedback.job = None;
                self.feedback.trouble = Some(refused(t));
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => self.feedback.job = None,
            _ => {}
        }
        if !self.feedback.open {
            return;
        }
        let name = self.sender().map(|a| a.name.clone());
        let (mut send, mut close) = (false, false);
        let shown = theme::dialog(ctx, "feedback", 520.0, |ui| {
            let f = &mut self.feedback;
            let busy = f.job.is_some();
            ui.label(RichText::new("Send feedback").font(font_bold(20.0)).color(WHITE()));
            note(ui, "Found a problem, or missing something? It goes straight to the MimiClip team.");
            ui.add_space(8.0);
            ui.add_enabled_ui(!busy, |ui| {
                theme::segments(ui, |ui| {
                    for (i, (_, label, _)) in KINDS.iter().enumerate() {
                        ui.selectable_value(&mut f.kind, i, *label);
                    }
                });
                ui.add_space(6.0);
                let field = egui::TextEdit::multiline(&mut f.text).id_salt("feedback-text").hint_text(KINDS[f.kind].2);
                ui.add(field.char_limit(LONGEST).desired_rows(7).desired_width(f32::INFINITY));
                ui.add_space(6.0);
                if name.is_some() {
                    theme::switch(ui, &mut f.named, "Send it with my account, so I can get an answer");
                } else {
                    note(ui, "You're not signed in, so there won't be an answer.");
                }
                theme::switch(ui, &mut f.with_details, "Add these details about MimiClip and this PC");
                when(ui, f.with_details, |ui| {
                    egui::Frame::new().fill(BG0()).corner_radius(theme::corner(R_SM)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let text = f.details.as_deref().unwrap_or("Looking…");
                        ui.add(egui::Label::new(RichText::new(text).font(mono(12.0)).color(DIM())).wrap());
                    });
                });
            });
            if let Some(t) = &f.trouble {
                ui.add_space(4.0);
                ui.label(RichText::new(t).color(RED()));
            }
            ui.add_space(10.0);
            theme::button_row(ui, |ui| {
                let ready = !busy && !f.text.trim().is_empty() && (!f.with_details || f.details.is_some());
                send = theme::primary_button(ui, "Send", GREEN(), ready).clicked();
                close = theme::ghost_button(ui, "Close").clicked();
                if busy {
                    ui.spinner();
                }
            });
        });
        if send {
            self.send_feedback();
        }
        if close || shown.should_close() {
            self.feedback.open = false;
        }
    }

    pub(super) fn feedback_card(&mut self, ui: &mut egui::Ui) {
        ui.label("Tell us what's broken, or what MimiClip should do next.");
        if theme::ghost_button(ui, "Send feedback").clicked() {
            self.open_feedback();
        }
        theme::switch(ui, &mut self.cfg.feedback_button, "Show the Feedback button in the sidebar");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_only_go_along_when_they_are_wanted() {
        let mut f = FeedbackState { kind: 1, text: "  A pony \n".into(), ..Default::default() };
        assert_eq!(f.body(), json!({ "kind": "idea", "text": "A pony", "details": "" }));
        f.details = Some("MimiClip 1".into());
        assert_eq!(f.body()["details"], "MimiClip 1");
        f.with_details = false;
        assert_eq!(f.body()["details"], "");
    }

    #[test]
    fn an_older_server_gets_its_own_words() {
        let old = Trouble { code: "missing".into(), message: "There's nothing here.".into(), step: None };
        assert!(refused(old).contains("can't take feedback yet"));
        assert_eq!(refused("No internet".to_string().into()), "No internet");
    }
}
