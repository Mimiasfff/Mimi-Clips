use super::*;
use crate::account::HelloKey;
use crate::hello;

fn ago(seen: i64) -> String {
    let days = (jiff::Timestamp::now().as_second() - seen).max(0) / 86400;
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        d => format!("{d} days ago"),
    }
}

fn turned_on(v: &Json, said: &'static str) -> Done {
    let codes = account::recovery(v);
    if codes.is_empty() { Done::Said(said, Panel::Home) } else { Done::Codes(codes) }
}

impl Panel {
    fn button(self) -> &'static str {
        match self {
            Panel::Password => "Change password",
            Panel::Email => "Send a code",
            Panel::EmailRemove => "Remove email",
            Panel::On(Way::App) => "Next",
            Panel::On(_) => "Turn on",
            Panel::Off(_) => "Turn off",
            Panel::MoreCodes => "Make new codes",
            _ => "Delete my account for good",
        }
    }
}

impl App {
    #[cfg(debug_assertions)]
    pub(in crate::app) fn dev_account(&mut self, page: &str) -> bool {
        match page {
            "signup" => self.accounts.show(Panel::SignUp),
            "forgot" => self.accounts.show(Panel::Forgot),
            "rescue" => self.accounts.show(Panel::Rescue),
            "add" => self.add_account(),
            "codes" => {
                self.accounts.show(Panel::Codes);
                self.accounts.codes = (0..10).map(|n| format!("ABC{}-DEFG-HIJK-LMN{}", 2 + n % 6, 7 - n % 6)).collect();
            }
            "hold" => {
                let Some(me) = &mut self.accounts.me else { return false };
                let until = jiff::Timestamp::now().as_second() + 3 * 86400;
                me.stopped = Some(account::Stopped { until, why: "Posting the same link again and again".into() });
            }
            _ => {}
        }
        true
    }

    pub(super) fn account_card(&mut self, ui: &mut egui::Ui, at: &str) {
        let name = self.account().map_or_default(|a| a.name.clone());
        settings::card(ui, "Account", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&name).font(font_bold(18.0)));
                ui.add_space(4.0);
                if theme::ghost_button(ui, "Edit profile")
                    .on_hover_text("Your name, pictures, colours, links, user ID and privacy")
                    .clicked()
                {
                    self.open_my_profile();
                }
                if theme::ghost_button(ui, "Sign out").clicked() {
                    self.sign_out();
                }
                if theme::ghost_button(ui, "Change password").clicked() {
                    self.accounts.show(Panel::Password);
                }
            });
            if self.accounts.panel == Panel::Password {
                self.proof_form(ui, &name);
            } else if self.accounts.panel == Panel::Home && !self.accounts.adding {
                self.trouble_line(ui);
            }
            if self.accounts.shelf.password_of(at, &name).is_some() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Your password is saved on this computer.").color(DIM()));
                    if theme::mini_button(ui, "Forget it").clicked() {
                        self.accounts.shelf.drop_password(at, &name);
                        self.keep_shelf();
                    }
                });
            }
            self.other_accounts(ui, at);
        });
    }

    fn other_accounts(&mut self, ui: &mut egui::Ui, at: &str) {
        let others: Vec<Saved> = self.accounts.shelf.others.iter().filter(|o| o.server == at).cloned().collect();
        let busy = self.accounts.busy();
        for other in &others {
            ui.horizontal(|ui| {
                ui.label(&other.name);
                ui.label(RichText::new("also signed in").color(DIM()));
                if theme::mini_button_if(ui, !busy, "Switch").clicked() {
                    self.switch_account(&other.name);
                }
                if theme::mini_button_if(ui, !busy, "Sign out").clicked() {
                    self.sign_out_other(other.clone());
                }
            });
        }
        if self.accounts.adding {
            ui.separator();
            return self.sign_in_card(ui, at);
        }
        let most = self.accounts.most();
        if others.len() + 1 < most && fresh::spot(ui, "Switch accounts", |ui| theme::ghost_button(ui, "Add another account").clicked()) {
            self.add_account();
        }
        if most < usize::MAX {
            hint(ui, &format!("You can have {most} accounts on one PC. Switch between them here, or behind your picture in Community."));
        }
    }

    pub(super) fn security_cards(&mut self, ui: &mut egui::Ui) {
        let name = self.account().map_or_default(|a| a.name.clone());
        let Some(me) = self.accounts.me.clone() else { return };
        if me.ways.is_some() || me.two_factor {
            settings::card(ui, "Recovery codes", |ui| self.recovery_card(ui, &name, &me));
        }
        settings::card(ui, "Two-step sign-in", |ui| self.two_step_card(ui, &name, &me));
        settings::card(ui, "Email", |ui| self.email_card(ui, &name, &me));
        settings::card(ui, "Signed in on", |ui| {
            for d in &me.sessions {
                ui.horizontal(|ui| {
                    ui.label(&d.device);
                    ui.label(
                        RichText::new(if d.here { "this computer".to_string() } else { format!("last used {}", ago(d.seen)) }).color(DIM()),
                    );
                    if !d.here && theme::mini_button(ui, "Sign out").clicked() {
                        self.account_do("/v1/sessions/end", json!({ "id": d.id }), "Signed out there");
                    }
                });
            }
            if me.sessions.len() > 1 && theme::ghost_button(ui, "Sign out everywhere else").clicked() {
                self.account_do("/v1/sessions/end", json!({}), "Signed out everywhere else");
            }
        });
        settings::card(ui, "Your data", |ui| self.data_card(ui));
        settings::card(ui, "Delete account", |ui| {
            if self.accounts.panel == Panel::Delete {
                self.proof_form(ui, &name);
            } else if theme::ghost_button(ui, "Delete my account").clicked() {
                self.accounts.show(Panel::Delete);
            }
            note(
                ui,
                "This removes your account and everything in it from the server straight away: your profile, pictures, posts, messages (for the other person too), friends, email, devices and groups. User IDs you picked or bought go too, and can't come back. The clips and settings on this computer aren't touched.",
            );
        });
    }

    fn data_card(&mut self, ui: &mut egui::Ui) {
        let used = self.account_space();
        if let Some((used, most)) = used {
            ui.label(format!("Your pictures and clips on the server: {} of {}", human_size(used), human_size(most)));
        }
        ui.horizontal(|ui| {
            if theme::ghost_button(ui, "Get a copy of my data").clicked()
                && let Some(c) = self.client()
                && let Some(to) =
                    rfd::FileDialog::new().set_title("Save a copy of your data").set_file_name("MimiClip account.json").save_file()
            {
                self.account_job(move || {
                    c.save("/v1/export", &to)?;
                    Ok(Done::Said("Saved a copy of your data", Panel::Home))
                });
            }
        });
        hint(
            ui,
            "Everything the server knows about you, in one file: your profile, friends, posts, messages you sent and more. Links to your pictures and clips in it work for a day.",
        );
    }

    fn recovery_card(&mut self, ui: &mut egui::Ui, name: &str, me: &Me) {
        if self.accounts.panel == Panel::MoreCodes {
            return self.proof_form(ui, name);
        }
        let left = me.recovery_left;
        if me.no_way_back() {
            ui.label(RichText::new("If you forget your password, there's no way back into this account yet.").color(PINK()));
        } else {
            ui.label(format!("{left} code{} left.", if left == 1 { "" } else { "s" }));
        }
        let make = if left == 0 { "Make recovery codes" } else { "Make new codes" };
        if theme::ghost_button(ui, make).clicked() {
            self.accounts.show(Panel::MoreCodes);
        }
        hint(ui, "Each one works once, if you forget your password or lose your phone. New codes replace the ones you had.");
    }

    fn two_step_card(&mut self, ui: &mut egui::Ui, name: &str, me: &Me) {
        match self.accounts.panel {
            Panel::On(_) | Panel::Off(_) => return self.proof_form(ui, name),
            Panel::Scan => return self.scan_form(ui),
            _ => {}
        }
        let newer = me.ways.is_some();
        hint(
            ui,
            "With one of these on, signing in needs more than your password. You can use several, and your recovery codes work for all of them.",
        );
        theme::rows(ui, "two-step", |ui| {
            ui.label("Authenticator app")
                .on_hover_text("Any app that shows 6-digit codes, such as Google Authenticator, Authy, Aegis or Bitwarden");
            self.way_row(ui, Way::App, me.has(Way::App));
            if newer {
                self.hello_rows(ui, &me.hello_on);
            }
            if newer && (me.can_mail || me.has(Way::Mail)) {
                ui.label("Codes by email");
                if me.email.is_some() {
                    self.way_row(ui, Way::Mail, me.has(Way::Mail));
                } else {
                    note(ui, "Add an email below first. You don't have to.");
                    ui.end_row();
                }
            }
        });
    }

    fn way_row(&mut self, ui: &mut egui::Ui, way: Way, on: bool) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(if on { "On" } else { "Off" }).color(if on { GREEN() } else { DIM() }));
            if theme::mini_button(ui, if on { "Turn off" } else { "Turn on" }).clicked() {
                self.accounts.show(if on { Panel::Off(way) } else { Panel::On(way) });
            }
        });
        ui.end_row();
    }

    fn hello_rows(&mut self, ui: &mut egui::Ui, keys: &[HelloKey]) {
        let ctx = self.ctx.clone();
        let here = keys.iter().any(|k| k.here);
        let ready = hello::ready(move || ctx.request_repaint());
        if keys.is_empty() && cfg!(not(windows)) {
            return;
        }
        ui.label("Windows Hello").on_hover_text("Your face, fingerprint or Windows PIN. It only works on the PC where you turn it on.");
        ui.vertical(|ui| {
            for k in keys {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("On").color(GREEN()));
                    ui.label(if k.here { "this PC".into() } else { format!("another PC, last used {}", ago(k.seen)) });
                    if theme::mini_button(ui, "Turn off").clicked() {
                        self.accounts.show(Panel::Off(Way::Hello));
                        self.accounts.fields.hello_key.clone_from(&k.id);
                    }
                });
            }
            match ready {
                _ if here => {}
                Some(true) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(if keys.is_empty() { "Off" } else { "Off on this PC" }).color(DIM()));
                        if theme::mini_button(ui, "Turn on").clicked() {
                            self.accounts.show(Panel::On(Way::Hello));
                        }
                    });
                }
                Some(false) if cfg!(windows) => {
                    note(ui, "Not set up on this PC. You can do that in Windows' settings, under Sign-in options.")
                }
                _ => {}
            }
        });
        ui.end_row();
    }

    fn scan_form(&mut self, ui: &mut egui::Ui) {
        ui.label("Scan this with your authenticator app, then type the 6-digit code it shows.");
        if let Some((secret, qr)) = &self.accounts.scan {
            phone_ui::draw_qr(ui, qr, 230.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Or type this key:").color(DIM()));
                ui.label(RichText::new(secret).font(mono(12.5)));
                if theme::mini_button(ui, "Copy").clicked() {
                    ui.ctx().copy_text(secret.clone());
                }
            });
        }
        let mut go = false;
        theme::rows(ui, "two-step-code", |ui| {
            go = text_row(ui, "Code", &mut self.accounts.fields.code, false, "123456");
        });
        self.trouble_line(ui);
        theme::button_row(ui, |ui| {
            let ready = !self.accounts.busy() && !self.accounts.fields.code.trim().is_empty();
            go |= theme::primary_button(ui, "Turn on", GREEN(), ready).clicked();
            if theme::ghost_button(ui, "Cancel").clicked() {
                self.accounts.show(Panel::Home);
            } else if go
                && ready
                && let Some(c) = self.client()
            {
                let code = self.accounts.fields.code.trim().to_string();
                self.account_job(move || {
                    Ok(turned_on(&c.act("/v1/2fa/confirm", json!({ "code": code }))?, "Codes from your authenticator app are on"))
                });
            }
        });
    }

    fn email_card(&mut self, ui: &mut egui::Ui, name: &str, me: &Me) {
        match self.accounts.panel {
            Panel::Email | Panel::EmailRemove => self.proof_form(ui, name),
            Panel::EmailCode => {
                ui.label("Type the code from the email. It can take a minute or two, and might be in spam.");
                let mut go = false;
                theme::rows(ui, "email-code", |ui| {
                    go = text_row(ui, "Code", &mut self.accounts.fields.mail_code, false, "12345678");
                });
                self.trouble_line(ui);
                theme::button_row(ui, |ui| {
                    let ready = !self.accounts.busy() && !self.accounts.fields.mail_code.trim().is_empty();
                    go |= theme::primary_button(ui, "Add email", GREEN(), ready).clicked();
                    if theme::ghost_button(ui, "Cancel").clicked() {
                        self.accounts.show(Panel::Home);
                    } else if go && ready {
                        let code = self.accounts.fields.mail_code.trim().to_string();
                        self.account_do("/v1/email/confirm", json!({ "code": code }), "Email added");
                    }
                });
            }
            _ => {
                ui.label(me.email.as_deref().unwrap_or("None added. You don't need one."));
                if !me.can_mail {
                    hint(ui, "Adding an email isn't available yet.");
                    return;
                }
                ui.horizontal(|ui| {
                    if theme::ghost_button(ui, if me.email.is_some() { "Change" } else { "Add an email" }).clicked() {
                        self.accounts.show(Panel::Email);
                    }
                    if me.email.is_some() && theme::ghost_button(ui, "Remove").clicked() {
                        self.accounts.show(Panel::EmailRemove);
                    }
                });
                hint(
                    ui,
                    "Only used to reset a forgotten password, to warn you about security changes, and for sign-in codes if you turn those on. No newsletters, ever.",
                );
            }
        }
    }

    fn step_so_far(&self) -> Option<Step> {
        self.accounts.need.clone().or_else(|| {
            let me = self.accounts.me.as_ref()?;
            let asks_itself = me.hello_on.iter().any(|k| k.here);
            (me.has(Way::App) && !asks_itself).then(Step::default)
        })
    }

    fn proof_form(&mut self, ui: &mut egui::Ui, name: &str) {
        let panel = self.accounts.panel;
        let need = self.step_so_far();
        let busy = self.accounts.busy();
        let mut go = false;
        if panel == Panel::EmailRemove && self.accounts.me.as_ref().is_some_and(|m| m.has(Way::Mail)) {
            note(ui, "This turns off codes by email too.");
        }
        ui.add_enabled_ui(!busy, |ui| {
            theme::rows(ui, "proof", |ui| {
                let f = &mut self.accounts.fields;
                if panel == Panel::Email {
                    go |= text_row(ui, "Email", &mut f.email, false, "you@example.com");
                }
                go |= text_row(ui, if panel == Panel::Password { "Password now" } else { "Password" }, &mut f.password, true, "");
                if panel == Panel::Password {
                    go |= text_row(ui, "New password", &mut f.fresh, true, "");
                    go |= text_row(ui, "Same again", &mut f.again, true, "");
                }
                if let Some(need) = &need {
                    go |= code_row(ui, &mut f.code, need);
                }
            });
        });
        let f = &self.accounts.fields;
        let mut ready = !busy && !f.password.is_empty() && (panel != Panel::Email || f.email.contains('@'));
        if panel == Panel::Password {
            let problem = new_password_problem(name, &f.fresh, &f.again);
            if let Some(p) = problem.as_ref().filter(|p| !p.is_empty()) {
                ui.label(RichText::new(p).color(PINK()));
            }
            ready &= problem.is_none();
        }
        self.trouble_line(ui);
        let (mut cancel, mut second) = (false, None);
        theme::button_row(ui, |ui| {
            go |= theme::primary_button(ui, panel.button(), if panel == Panel::Delete { RED() } else { PINK() }, ready).clicked();
            second = other_ways(ui, self.accounts.need.as_ref(), ready);
            cancel = theme::ghost_button(ui, "Cancel").clicked();
        });
        if cancel {
            return self.accounts.show(Panel::Home);
        }
        if ready && (go || second.is_some()) {
            let code = self.accounts.fields.code.trim().to_string();
            self.prove_and_do(name, panel, second.unwrap_or(Second { code, ..Default::default() }));
        }
    }

    fn prove_and_do(&mut self, name: &str, panel: Panel, second: Second) {
        let Some((c, at)) = self.account().map(|a| (a.client(), a.server.clone())) else { return };
        let f = &self.accounts.fields;
        let (name, password, fresh) = (name.to_string(), f.password.clone(), f.fresh.clone());
        let (email, hello_key) = (f.email.trim().to_string(), f.hello_key.clone());
        let newer = self.accounts.me.as_ref().is_some_and(|m| m.ways.is_some());
        self.account_job(move || {
            let mut body = json!({ "key": account::password_key(&name, &password) });
            Ok(match panel {
                Panel::Password => {
                    let key = account::password_key(&name, &fresh);
                    body["new_key"] = key.as_str().into();
                    c.prove("/v1/password", body, &second)?;
                    Done::NewPassword(Kept::new(&at, &name, key))
                }
                Panel::Email => {
                    body["email"] = email.into();
                    c.prove("/v1/email", body, &second)?;
                    Done::Said("A code is on its way", Panel::EmailCode)
                }
                Panel::EmailRemove => {
                    c.prove("/v1/email/remove", body, &second)?;
                    Done::Said("Email removed", Panel::Home)
                }
                Panel::On(Way::Hello) => turned_on(&c.add_hello(body, &second)?, "Windows Hello is on for this PC"),
                Panel::On(Way::Mail) => turned_on(&c.prove("/v1/2fa/mail", body, &second)?, "Codes by email are on"),
                Panel::On(_) => {
                    let v = c.prove("/v1/2fa/start", body, &second)?;
                    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
                    Done::Key { secret: text("secret"), uri: text("uri") }
                }
                Panel::Off(way) => {
                    if newer {
                        body["way"] = way.word().into();
                        body["id"] = hello_key.into();
                    }
                    c.prove("/v1/2fa/off", body, &second)?;
                    Done::Said("Turned off", Panel::Home)
                }
                Panel::MoreCodes => Done::Codes(account::recovery(&c.prove("/v1/2fa/recovery", body, &second)?)),
                _ => {
                    c.prove("/v1/delete", body, &second)?;
                    Done::Out { said: "Your account is deleted", forget: true }
                }
            })
        });
    }
}
