use super::*;
const DAYS: [u32; 5] = [1, 3, 7, 14, 30];
const PARTS: [(&str, &str); 7] = [
    ("name", "Name"),
    ("avatar", "Picture"),
    ("banner", "Banner"),
    ("words", "About me, status and pronouns"),
    ("links", "Links"),
    ("games", "Games"),
    ("looks", "Colours and badges"),
];
const LEFT_ALONE: &str = "It doesn't break the rules, so nothing changes.";
const DEALT_WITH: &str = "It broke the rules, so we did something about it.";

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum What {
    #[default]
    Close,
    Down(String),
    Up(String),
    Remove(i64),
    Comment,
    Warn,
    Stop,
    Allow,
    Clear,
    TakeId,
    Join,
    Leave,
    Delete,
}

struct Words {
    path: &'static str,
    title: String,
    about: &'static str,
    button: &'static str,
    said: &'static str,
}

impl What {
    fn words(&self, name: &str) -> Words {
        let (path, title, about, button, said) = match self {
            What::Close => (
                "/v1/staff/close",
                "Nothing wrong here?".into(),
                "The report is closed and nothing changes. A post that was hidden while it was checked goes back up.",
                "Close the report",
                "Report closed",
            ),
            What::Down(_) => (
                "/v1/staff/post",
                "Take this post down?".into(),
                "Only the team and the person who posted it can still see it. They're told why and can appeal.",
                "Take it down",
                "Taken down",
            ),
            What::Up(_) => (
                "/v1/staff/post",
                "Put this post back up?".into(),
                "Everyone who could see it before sees it again, and the person who posted it is told.",
                "Put it back up",
                "It's back up",
            ),
            What::Remove(_) => (
                "/v1/staff/message",
                "Remove this message?".into(),
                "It's gone for everyone in the chat, for good. The person who wrote it is told why and can appeal.",
                "Remove it",
                "Removed",
            ),
            What::Comment => (
                "/v1/staff/comment",
                "Remove this comment?".into(),
                "It's gone for everyone, for good. The person who wrote it is told why and can appeal.",
                "Remove it",
                "Removed",
            ),
            What::Warn => (
                "/v1/staff/warn",
                format!("Warn {name}?"),
                "They get your words as a message from the MimiClip team. Nothing else changes.",
                "Send the warning",
                "Warned",
            ),
            What::Stop => (
                "/v1/staff/stop",
                format!("Suspend {name}?"),
                "They can't use the community until it's over. Clipping still works. They're told why and can appeal.",
                "Suspend them",
                "Suspended",
            ),
            What::Allow => (
                "/v1/staff/allow",
                format!("End {name}'s suspension?"),
                "They can use the community again straight away, and they're told.",
                "End it",
                "Their suspension is over",
            ),
            What::Clear => (
                "/v1/staff/clear",
                format!("Clear {name}'s profile?"),
                "What you pick is gone for good. They're told why and can appeal.",
                "Clear it",
                "Cleared",
            ),
            What::TakeId => (
                "/v1/staff/id",
                format!("Take {name}'s ID away?"),
                "They go back to the number they were given, and nobody can pick this ID again. They're told why and can appeal.",
                "Take it away",
                "Their ID is their number again",
            ),
            What::Join => (
                "/v1/staff/role",
                format!("Make {name} a moderator?"),
                "They'll see reports, including private messages that someone reported, and can do what you allow under Team.",
                "Make them a moderator",
                "They're a moderator now",
            ),
            What::Leave => (
                "/v1/staff/role",
                format!("Take {name} off the team?"),
                "They can't see reports or decide anything any more. They're told.",
                "Take them off",
                "They're off the team",
            ),
            What::Delete => (
                "/v1/staff/delete",
                format!("Delete {name}'s account?"),
                "Everything on it is gone for good: profile, posts, messages and friends. Nobody can bring it back, and they aren't told why.",
                "Delete it for good",
                "Account deleted",
            ),
        };
        Words { path, title, about, button, said }
    }

    fn has_why(&self) -> bool {
        !matches!(self, What::Close | What::Up(_) | What::Allow | What::Join | What::Leave)
    }

    fn has_proof(&self) -> bool {
        matches!(self, What::Join | What::Leave | What::Delete)
    }

    fn settles(&self) -> bool {
        !matches!(self, What::Allow | What::Join | What::Leave)
    }

    fn is_kind(&self) -> bool {
        matches!(self, What::Close | What::Up(_) | What::Allow | What::Join)
    }
}

#[derive(Default)]
pub(super) struct Deed {
    what: What,
    who: String,
    name: String,
    most: u32,
    report: Option<i64>,
    open: bool,
    close: bool,
    why: String,
    outcome: String,
    days: u32,
    other: bool,
    parts: [bool; 7],
    password: String,
    code: String,
}

impl Deed {
    pub(super) fn on(what: What, face: Option<&Face>, may: May) -> Deed {
        Deed {
            who: face.map(|f| f.card.key.clone()).unwrap_or_default(),
            name: face.map(|f| f.card.shown().to_string()).unwrap_or_default(),
            most: may.days,
            days: DAYS.into_iter().filter(|d| *d <= may.days.min(7)).max().unwrap_or(1),
            what,
            ..Default::default()
        }
    }

    pub(super) fn about_report(mut self, r: &Report) -> Deed {
        let reason = r.reports.first().map_or("", |t| t.reason.as_str());
        self.report = Some(r.id);
        self.open = r.closed == 0;
        self.close = self.open;
        self.why = staff::usual_why(reason).into();
        self.outcome = if self.what == What::Close { LEFT_ALONE } else { DEALT_WITH }.into();
        self
    }

    fn closes(&self) -> bool {
        self.open && self.what.settles() && (self.close || self.what == What::Close)
    }

    fn ready(&self) -> bool {
        (!self.what.has_why() || !self.why.trim().is_empty())
            && (!self.closes() || !self.outcome.trim().is_empty())
            && (self.what != What::Clear || self.parts.contains(&true))
            && (!self.what.has_proof() || !self.password.is_empty())
    }

    fn body(&self) -> Json {
        let (who, why) = (&self.who, self.why.trim());
        let mut body = match &self.what {
            What::Close => json!({}),
            What::Down(id) => json!({ "id": id, "up": false, "why": why }),
            What::Up(id) => json!({ "id": id, "up": true }),
            What::Remove(n) => json!({ "report": self.report, "n": n, "why": why }),
            What::Comment => json!({ "report": self.report, "why": why }),
            What::Stop => json!({ "who": who, "days": self.days, "why": why }),
            What::Clear => {
                let parts: Vec<&str> = PARTS.iter().zip(self.parts).filter(|(_, on)| *on).map(|((word, _), _)| *word).collect();
                json!({ "who": who, "parts": parts, "why": why })
            }
            What::Allow => json!({ "who": who }),
            What::Join => json!({ "who": who, "role": "moderator" }),
            What::Leave => json!({ "who": who, "role": "member" }),
            What::Warn | What::TakeId | What::Delete => json!({ "who": who, "why": why }),
        };
        if let Some(id) = self.report.filter(|_| self.closes()) {
            body["report"] = id.into();
            body["upto"] = id.into();
            body["outcome"] = self.outcome.trim().into();
        }
        body
    }

    fn pick_days(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for days in DAYS.into_iter().filter(|d| *d <= self.most) {
                if theme::choice(ui, &some(days as usize, "day", "days"), !self.other && self.days == days).clicked() {
                    (self.days, self.other) = (days, false);
                }
            }
            if theme::choice(ui, "Other", self.other).clicked() && !self.other {
                (self.days, self.other) = (self.days.max(1), true);
            }
            if self.most >= FOR_GOOD && theme::choice(ui, "For good", !self.other && self.days == 0).clicked() {
                (self.days, self.other) = (0, false);
            }
        });
        if self.other {
            let most = self.most.clamp(1, LONGEST);
            ui.add(egui::Slider::new(&mut self.days, 1..=most).suffix(" days").logarithmic(true));
        }
    }

    fn pick_parts(&mut self, ui: &mut egui::Ui) {
        let across = if ui.available_width() < 430.0 { 1 } else { 2 };
        egui::Grid::new("staff_parts").num_columns(across).spacing([18.0, 8.0]).show(ui, |ui| {
            for (i, ((_, label), on)) in PARTS.iter().zip(&mut self.parts).enumerate() {
                theme::switch(ui, on, *label);
                if (i + 1) % across == 0 {
                    ui.end_row();
                }
            }
            if theme::mini_button(ui, "Everything").clicked() {
                self.parts = [true; 7];
            }
        });
    }
}

pub(super) fn person_buttons(ui: &mut egui::Ui, may: May, stopped: bool, picked: bool, role: Role, young: bool) -> Option<What> {
    let mut what = None;
    if !may.warn {
        return None;
    }
    if theme::ghost_button(ui, "Warn").clicked() {
        what = Some(What::Warn);
    }
    if stopped && may.appeals && theme::ghost_button(ui, "End suspension").clicked() {
        what = Some(What::Allow);
    }
    if may.days > 0 && theme::ghost_button(ui, if stopped { "Suspend again" } else { "Suspend" }).clicked() {
        what = Some(What::Stop);
    }
    if !may.profiles && !may.team {
        return what;
    }
    theme::menu(ui, "More", "More ways to act", |ui| {
        if may.profiles && ui.button("Clear their profile…").clicked() {
            what = Some(What::Clear);
        }
        if may.profiles && picked && ui.button("Take their ID away…").clicked() {
            what = Some(What::TakeId);
        }
        if !may.team {
            return;
        }
        if role == Role::Moderator {
            if ui.button("Take them off the team…").clicked() {
                what = Some(What::Leave);
            }
        } else if !stopped && !young && ui.button("Make them a moderator…").clicked() {
            what = Some(What::Join);
        }
        if ui.button("Delete their account…").clicked() {
            what = Some(What::Delete);
        }
    });
    what
}

impl App {
    pub(super) fn deed_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.community.staff.deed.take() else { return };
        let w = d.what.words(&d.name);
        let busy = self.community.working(w.path);
        let two_factor = self.accounts.me.as_ref().is_some_and(|m| m.two_factor);
        let (mut keep, mut go) = (true, false);
        let shown = theme::dialog(ctx, "staff-deed", 460.0, |ui| {
            ui.label(RichText::new(&w.title).font(font_bold(17.0)).color(WHITE()));
            note(ui, w.about);
            ui.add_space(8.0);
            ui.add_enabled_ui(!busy, |ui| {
                match d.what {
                    What::Stop => d.pick_days(ui),
                    What::Clear => d.pick_parts(ui),
                    _ => {}
                }
                if d.what.has_why() {
                    ui.add_space(4.0);
                    ui.label(if d.what == What::Delete { "Why? Only the team sees this." } else { "Why? They get to read this." });
                    let field = egui::TextEdit::multiline(&mut d.why).hint_text("Say what was wrong").char_limit(500).desired_rows(3);
                    ui.add(field.desired_width(f32::INFINITY));
                }
                if d.open && d.what.settles() {
                    ui.add_space(4.0);
                    if d.what != What::Close {
                        theme::switch(ui, &mut d.close, "Close the report too");
                    }
                    if d.closes() {
                        ui.label("The people who reported it read this:");
                        let field = egui::TextEdit::multiline(&mut d.outcome).hint_text("What came of it").char_limit(500).desired_rows(2);
                        ui.add(field.desired_width(f32::INFINITY));
                    }
                }
                if d.what.has_proof() {
                    ui.add_space(4.0);
                    egui::Grid::new("staff-proof").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                        let field = egui::TextEdit::singleline(&mut d.password).password(true).char_limit(200).desired_width(230.0);
                        theme::field_row(ui, "Your password", field);
                        if two_factor {
                            let field = egui::TextEdit::singleline(&mut d.code).hint_text("123456 or a recovery code").desired_width(230.0);
                            theme::field_row(ui, "Two-step code", field.char_limit(20));
                        }
                    });
                }
            });
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                let colour = if d.what.is_kind() { GREEN() } else { RED() };
                go = theme::primary_button(ui, w.button, colour, d.ready() && !busy).clicked();
                keep = !theme::ghost_button(ui, "Cancel").clicked();
                if busy {
                    ui.spinner();
                }
            });
        });
        if go {
            let (mut body, what, why, proof) = (d.body(), d.what.clone(), d.why.trim().to_string(), d.what.has_proof());
            let name = self.account().map(|a| a.name.clone()).unwrap_or_default();
            let (password, code) = (d.password.clone(), d.code.trim().to_string());
            self.ask(
                w.path,
                "",
                move |c| {
                    if !proof {
                        return c.act(w.path, body);
                    }
                    body["key"] = account::password_key(&name, &password).into();
                    c.prove(w.path, body, &account::Second { code, ..Default::default() })
                },
                move |app, _| app.deed_done(&what, w.said, why),
            );
        }
        if keep && !shown.should_close() {
            self.community.staff.deed = Some(d);
        }
    }

    fn deed_done(&mut self, what: &What, said: &'static str, why: String) {
        self.toast(said, GREEN());
        let s = &mut self.community.staff;
        s.deed = None;
        match what {
            What::Down(id) | What::Up(id) => {
                if s.post.as_ref().is_some_and(|p| p.id == *id) {
                    s.post = None;
                }
                let record = s.person.as_mut().and_then(|p| p.record.as_mut());
                if let Some(post) = record.and_then(|r| r.posts.iter_mut().find(|p| p.id == *id)) {
                    post.hidden = why;
                }
                if matches!(what, What::Down(_)) {
                    self.drop_post(id);
                }
            }
            What::Join => s.joining.clear(),
            What::Delete => s.person = None,
            _ => {}
        }
        self.staff_again();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face() -> Face {
        Face { card: Card { key: "k".into(), name: "Ben".into(), ..Default::default() }, ..Default::default() }
    }

    fn report(closed: i64) -> Report {
        let told = staff::Telling { reason: "threat".into(), ..Default::default() };
        Report { id: 9, closed, reports: vec![told], ..Default::default() }
    }

    fn may(days: u32) -> May {
        May { warn: true, posts: true, profiles: true, days, appeals: true, team: true }
    }

    #[test]
    fn a_decision_can_close_its_report_in_the_same_step() {
        let mut d = Deed::on(What::Stop, Some(&face()), may(30)).about_report(&report(0));
        assert!(d.ready() && d.closes());
        assert_eq!(
            d.body(),
            json!({ "who": "k", "days": 7, "why": "Threats, bullying and stalking aren't allowed here.", "report": 9, "upto": 9, "outcome": DEALT_WITH })
        );
        d.close = false;
        assert_eq!(d.body().as_object().unwrap().len(), 3);
        d.why = "  ".into();
        assert!(!d.ready(), "they always read why");
    }

    #[test]
    fn closed_reports_are_not_closed_again() {
        let d = Deed::on(What::Remove(4), Some(&face()), may(0)).about_report(&report(77));
        assert_eq!(
            d.body(),
            json!({ "report": 9, "n": 4, "why": staff::usual_why("threat") }),
            "it still says which report the message is in"
        );
        let d = Deed::on(What::Close, None, May::default()).about_report(&report(0));
        assert_eq!(d.body(), json!({ "report": 9, "upto": 9, "outcome": LEFT_ALONE }));
        assert!(d.ready(), "a report about an account that's gone can be closed too");
    }

    #[test]
    fn some_decisions_need_more() {
        let mut d = Deed::on(What::Clear, Some(&face()), may(30));
        d.why = "rude".into();
        assert!(!d.ready(), "nothing is picked");
        (d.parts[1], d.parts[3]) = (true, true);
        assert!(d.ready());
        assert_eq!(d.body(), json!({ "who": "k", "parts": ["avatar", "words"], "why": "rude" }));
        let mut d = Deed::on(What::Join, Some(&face()), may(30));
        assert!(!d.ready());
        d.password = "x".into();
        assert!(d.ready());
        assert_eq!(d.body(), json!({ "who": "k", "role": "moderator" }), "the password never goes along as it is");
        assert_eq!(Deed::on(What::Leave, Some(&face()), may(1)).body()["role"], "member");
        assert_eq!(Deed::on(What::Up("p".into()), Some(&face()), may(1)).body(), json!({ "id": "p", "up": true }));
    }

    #[test]
    fn a_suspension_starts_with_what_is_allowed() {
        for (most, first) in [(FOR_GOOD, 7), (30, 7), (5, 3), (2, 1), (1, 1)] {
            assert_eq!(Deed::on(What::Stop, None, may(most)).days, first, "{most}");
        }
    }
}
