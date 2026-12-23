use super::settings::{hint, note};
use super::*;
use crate::account::{self, Client, Group, Me, Saved, Trouble};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Panel {
    #[default]
    Home,
    SignUp,
    Forgot,
    Reset,
    Password,
    Email,
    EmailCode,
    EmailRemove,
    TwoFactor,
    Scan,
    Codes,
    MoreCodes,
    TwoFactorOff,
    Delete,
}

enum Done {
    In(Box<Saved>),
    Out,
    Loaded(Me, Vec<Group>),
    Key { secret: String, uri: String },
    Codes(Vec<String>),
    Said(&'static str, Panel),
    Joined(&'static str, String),
}

#[derive(Default)]
struct Fields {
    name: String,
    password: String,
    fresh: String,
    again: String,
    code: String,
    mail_code: String,
    email: String,
}

impl Fields {
    fn wipe(&mut self) {
        *self = Fields { name: std::mem::take(&mut self.name), ..Default::default() };
    }
}

pub(super) struct AccountState {
    saved: Option<Saved>,
    pub(super) me: Option<Me>,
    pub(super) groups: Vec<Group>,
    loaded: Option<Instant>,
    job: Option<Receiver<Result<Done, Trouble>>>,
    panel: Panel,
    fields: Fields,
    need_code: bool,
    trouble: Option<String>,
    scan: Option<(String, qrcodegen::QrCode)>,
    codes: Vec<String>,
}

impl AccountState {
    pub(super) fn load() -> AccountState {
        AccountState {
            saved: Saved::load(),
            me: None,
            groups: vec![],
            loaded: None,
            job: None,
            panel: Panel::Home,
            fields: Fields::default(),
            need_code: false,
            trouble: None,
            scan: None,
            codes: vec![],
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn show(&mut self, panel: Panel) {
        self.panel = panel;
        self.trouble = None;
        self.need_code = false;
        self.fields.wipe();
        if panel != Panel::Scan {
            self.scan = None;
        }
        if panel != Panel::Codes {
            self.codes.clear();
        }
    }
}

fn text_row(ui: &mut egui::Ui, label: &str, value: &mut String, secret: bool, hint: &str) -> bool {
    ui.label(label);
    let r = ui.add(egui::TextEdit::singleline(value).password(secret).hint_text(hint).char_limit(256).desired_width(260.0));
    ui.end_row();
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

fn ago(seen: i64) -> String {
    let days = (jiff::Timestamp::now().as_second() - seen).max(0) / 86400;
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        d => format!("{d} days ago"),
    }
}

impl App {
    pub(super) fn account(&self) -> Option<&Saved> {
        let at = account::server(&self.cfg.account.server)?;
        self.accounts.saved.as_ref().filter(|s| s.server == at)
    }

    pub(super) fn client(&self) -> Option<Client> {
        self.account().map(Saved::client)
    }

    fn account_job(&mut self, work: impl FnOnce() -> Result<Done, Trouble> + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        self.accounts.trouble = None;
        self.accounts.job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }

    pub(super) fn account_do(&mut self, path: &'static str, body: serde_json::Value, said: &'static str) {
        let Some(c) = self.client() else { return };
        self.account_job(move || {
            let v = c.act(path, body)?;
            Ok(match v["id"].as_str() {
                Some(id) => Done::Joined(said, id.to_string()),
                None => Done::Said(said, Panel::Home),
            })
        });
    }

    pub(super) fn refresh_account(&mut self, now: bool) {
        let fresh = self.accounts.loaded.is_some_and(|t| t.elapsed() < Duration::from_secs(60));
        if self.accounts.busy() || (fresh && !now) {
            return;
        }
        let Some(c) = self.client() else { return };
        self.accounts.loaded = Some(Instant::now());
        self.account_job(move || Ok(Done::Loaded(c.me()?, c.groups()?)));
    }

    fn signed_out(&mut self) {
        Saved::forget();
        self.accounts.saved = None;
        self.accounts.me = None;
        self.accounts.groups.clear();
        self.accounts.loaded = None;
        self.accounts.show(Panel::Home);
    }

    pub(super) fn poll_account(&mut self) {
        let Some(result) = self.accounts.job.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.accounts.job = None;
        match result {
            Ok(Done::In(saved)) => {
                if let Err(e) = saved.store() {
                    self.toast(format!("You're signed in, but only until MimiClip closes: {e}"), PINK());
                } else {
                    self.toast(format!("Signed in as {}", saved.name), GREEN());
                }
                self.accounts.saved = Some(*saved);
                self.accounts.show(Panel::Home);
                self.refresh_account(true);
            }
            Ok(Done::Out) => {
                self.signed_out();
                self.toast("Signed out", WHITE());
            }
            Ok(Done::Loaded(me, groups)) => {
                if self.cfg.together.group.is_empty()
                    && let Some(g) = groups.first()
                {
                    self.cfg.together.group = g.id.clone();
                    self.cfg.save();
                }
                self.accounts.me = Some(me);
                self.accounts.groups = groups;
            }
            Ok(Done::Key { secret, uri }) => {
                self.accounts.show(Panel::Scan);
                self.accounts.scan = qrcodegen::QrCode::encode_text(&uri, qrcodegen::QrCodeEcc::Medium).ok().map(|q| (secret, q));
            }
            Ok(Done::Codes(codes)) => {
                self.accounts.show(Panel::Codes);
                self.accounts.codes = codes;
                self.refresh_account(true);
            }
            Ok(Done::Said(said, next)) => {
                self.toast(said, GREEN());
                self.accounts.show(next);
                self.refresh_account(true);
            }
            Ok(Done::Joined(said, id)) => {
                self.cfg.together.group = id;
                self.cfg.save();
                self.toast(said, GREEN());
                self.refresh_account(true);
            }
            Err(t) if t.code == "session" => {
                self.signed_out();
                self.accounts.trouble = Some(t.message);
            }
            Err(t) => {
                log::warn("Account", format!("Request refused ({})", if t.code.len() < 20 { t.code.as_str() } else { "other" }));
                self.accounts.need_code |= t.code.starts_with("code_");
                self.accounts.trouble = Some(t.message);
            }
        }
    }

    pub(super) fn trouble_line(&self, ui: &mut egui::Ui) {
        if self.accounts.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("One moment…").color(DIM()));
            });
        } else if let Some(t) = &self.accounts.trouble {
            ui.label(RichText::new(t).color(RED()));
        }
    }

    pub(super) fn page_account(&mut self, ui: &mut egui::Ui) {
        let Some(at) = account::server(&self.cfg.account.server) else {
            settings::card(ui, "Account", |ui| {
                ui.label("Accounts aren't open yet.");
                hint(
                    ui,
                    "MimiClip does everything it does today without one. An account will only be for Clip Together, so your friends' copies of MimiClip can find yours.",
                );
            });
            self.server_card(ui);
            return;
        };
        if self.account().is_some() {
            if self.accounts.panel == Panel::Home {
                self.refresh_account(false);
            }
            self.signed_in_cards(ui);
        } else {
            settings::card(ui, "Account", |ui| self.sign_in_card(ui, &at));
        }
        self.server_card(ui);
    }

    fn server_card(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Use a different account server").id_salt("account-server").show(ui, |ui| {
            ui.add_enabled_ui(!self.accounts.busy(), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.cfg.account.server).hint_text("https://…").char_limit(260).desired_width(320.0),
                );
            });
            if !self.cfg.account.server.trim().is_empty() && account::valid_server(&self.cfg.account.server).is_none() {
                ui.label(RichText::new("That needs to be an https:// address with nothing after the name.").color(RED()));
            }
            hint(ui, "For people who run their own. Leave it empty to use MimiClip's. Only use one you trust.");
        });
    }

    fn sign_in_card(&mut self, ui: &mut egui::Ui, at: &str) {
        hint(
            ui,
            "You don't need an account: MimiClip does everything without one. It's only for Clip Together, so your friends' copies of MimiClip can find yours.",
        );
        ui.add_space(6.0);
        let panel = self.accounts.panel;
        let busy = self.accounts.busy();
        let need_code = self.accounts.need_code;
        let mut go = false;
        ui.add_enabled_ui(!busy, |ui| {
            egui::Grid::new("sign-in").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                let f = &mut self.accounts.fields;
                go |= text_row(ui, "Username", &mut f.name, false, "");
                match panel {
                    Panel::Forgot => {}
                    Panel::Reset => {
                        go |= text_row(ui, "Code from the email", &mut f.mail_code, false, "12345678");
                        go |= text_row(ui, "New password", &mut f.fresh, true, "");
                        go |= text_row(ui, "Same again", &mut f.again, true, "");
                    }
                    Panel::SignUp => {
                        go |= text_row(ui, "Password", &mut f.password, true, "");
                        go |= text_row(ui, "Same again", &mut f.again, true, "");
                    }
                    _ => go |= text_row(ui, "Password", &mut f.password, true, ""),
                }
                if need_code {
                    go |= text_row(ui, "Two-step code", &mut f.code, false, "123456 or a recovery code");
                }
            });
        });
        let f = &self.accounts.fields;
        let name = f.name.trim().to_string();
        let problem = match panel {
            _ if name.is_empty() => Some(String::new()),
            _ if !account::valid_name(&name) => {
                Some("Usernames are 3 to 20 letters, numbers, dots, dashes or underscores, starting with a letter or number.".into())
            }
            Panel::SignUp if !f.password.is_empty() => account::weak_password(&name, &f.password).map(str::to_string).or_else(|| {
                (f.password != f.again).then(|| if f.again.is_empty() { String::new() } else { "The passwords aren't the same.".into() })
            }),
            Panel::Reset if !f.fresh.is_empty() => account::weak_password(&name, &f.fresh).map(str::to_string).or_else(|| {
                (f.fresh != f.again).then(|| if f.again.is_empty() { String::new() } else { "The passwords aren't the same.".into() })
            }),
            Panel::Forgot => None,
            Panel::Reset => Some(String::new()),
            _ => f.password.is_empty().then(String::new),
        };
        if let Some(p) = problem.as_ref().filter(|p| !p.is_empty()) {
            ui.label(RichText::new(p).color(PINK()));
        }
        self.trouble_line(ui);
        ui.add_space(4.0);
        let ready = problem.is_none() && !busy;
        ui.horizontal(|ui| {
            let main = match panel {
                Panel::SignUp => "Create account",
                Panel::Forgot => "Email me a code",
                Panel::Reset => "Set new password",
                _ => "Sign in",
            };
            go |= theme::primary_button(ui, main, PINK(), ready).clicked();
            let others: &[(&str, Panel)] = match panel {
                Panel::Home => &[("Create an account", Panel::SignUp), ("Forgot your password?", Panel::Forgot)],
                _ => &[("Back to sign in", Panel::Home)],
            };
            for (label, to) in others {
                if theme::ghost_button(ui, label).clicked() && !busy {
                    self.accounts.show(*to);
                }
            }
        });
        match panel {
            Panel::SignUp => note(
                ui,
                "All it needs is a username and a password. Your password is scrambled on this computer first, so the server never sees it. Without an email added later, a forgotten password can't be reset.",
            ),
            Panel::Forgot => hint(ui, "This works if you added an email to your account. The code arrives in a minute or two."),
            _ => {}
        }
        if !(go && ready) {
            return;
        }
        let f = &self.accounts.fields;
        let (password, fresh, code, mail_code) =
            (f.password.clone(), f.fresh.clone(), f.code.trim().to_string(), f.mail_code.trim().to_string());
        let c = Client::new(at);
        self.account_job(move || match panel {
            Panel::SignUp => Ok(Done::In(Box::new(c.sign_up(&name, &account::password_key(&name, &password))?))),
            Panel::Forgot => {
                c.act("/v1/reset/start", serde_json::json!({ "name": name }))?;
                Ok(Done::Said("If that account has an email, a code is on its way", Panel::Reset))
            }
            Panel::Reset => Ok(Done::In(Box::new(c.finish_reset(&name, &mail_code, &account::password_key(&name, &fresh), &code)?))),
            _ => Ok(Done::In(Box::new(c.sign_in(&name, &account::password_key(&name, &password), &code)?))),
        });
    }

    fn signed_in_cards(&mut self, ui: &mut egui::Ui) {
        let name = self.account().map_or_default(|a| a.name.clone());
        let me = self.accounts.me.clone();
        settings::card(ui, "Account", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&name).font(font_bold(18.0)));
                if theme::ghost_button(ui, "Sign out").clicked()
                    && let Some(c) = self.client()
                {
                    self.account_job(move || {
                        let _ = c.act("/v1/signout", serde_json::json!({}));
                        Ok(Done::Out)
                    });
                }
                if theme::ghost_button(ui, "Change password").clicked() {
                    self.accounts.show(Panel::Password);
                }
            });
            if self.accounts.panel == Panel::Password {
                self.proof_form(ui, &name, "Change password");
            } else if self.accounts.panel == Panel::Home {
                self.trouble_line(ui);
            }
        });
        let Some(me) = me else { return };
        settings::card(ui, "Two-step sign-in", |ui| self.two_factor_card(ui, &name, &me));
        settings::card(ui, "Email", |ui| self.email_card(ui, &name, &me));
        settings::card(ui, "Signed in on", |ui| {
            for d in &me.sessions {
                ui.horizontal(|ui| {
                    ui.label(&d.device);
                    ui.label(
                        RichText::new(if d.here { "this computer".to_string() } else { format!("last used {}", ago(d.seen)) }).color(DIM()),
                    );
                    if !d.here && ui.small_button("Sign out").clicked() {
                        self.account_do("/v1/sessions/end", serde_json::json!({ "id": d.id }), "Signed out there");
                    }
                });
            }
            if me.sessions.len() > 1 && theme::ghost_button(ui, "Sign out everywhere else").clicked() {
                self.account_do("/v1/sessions/end", serde_json::json!({}), "Signed out everywhere else");
            }
        });
        settings::card(ui, "Delete account", |ui| {
            if self.accounts.panel == Panel::Delete {
                self.proof_form(ui, &name, "Delete my account for good");
            } else if theme::ghost_button(ui, "Delete my account").clicked() {
                self.accounts.show(Panel::Delete);
            }
            note(
                ui,
                "This removes your username, password, email, devices and groups from the server straight away. Your clips and settings aren't touched.",
            );
        });
    }

    fn two_factor_card(&mut self, ui: &mut egui::Ui, name: &str, me: &Me) {
        match self.accounts.panel {
            Panel::TwoFactor => self.proof_form(ui, name, "Next"),
            Panel::TwoFactorOff => self.proof_form(ui, name, "Turn it off"),
            Panel::MoreCodes => self.proof_form(ui, name, "Make new codes"),
            Panel::Scan => {
                ui.label("Scan this with your authenticator app, then type the 6-digit code it shows.");
                if let Some((secret, qr)) = &self.accounts.scan {
                    phone_ui::draw_qr(ui, qr, 230.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Or type this key:").color(DIM()));
                        ui.label(RichText::new(secret).font(mono(12.5)));
                        if ui.small_button("Copy").clicked() {
                            ui.ctx().copy_text(secret.clone());
                        }
                    });
                }
                let mut go = false;
                egui::Grid::new("two-step").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    go = text_row(ui, "Code", &mut self.accounts.fields.code, false, "123456");
                });
                self.trouble_line(ui);
                ui.horizontal(|ui| {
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
                            Ok(Done::Codes(recovery(&c.act("/v1/2fa/confirm", serde_json::json!({ "code": code }))?)))
                        });
                    }
                });
            }
            Panel::Codes => {
                ui.label(RichText::new("Keep these recovery codes somewhere safe").font(font_semi(14.0)));
                hint(ui, "Each one works once, if you lose your phone. MimiClip can't show them again.");
                let text = self.accounts.codes.join("\n");
                ui.label(RichText::new(&text).font(mono(13.0)));
                ui.horizontal(|ui| {
                    if theme::ghost_button(ui, "Copy").clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    if theme::ghost_button(ui, "Save to a file").clicked()
                        && let Some(p) =
                            rfd::FileDialog::new().set_title("Save recovery codes").set_file_name("MimiClip recovery codes.txt").save_file()
                    {
                        match std::fs::write(p, format!("MimiClip recovery codes for {name}\n\n{text}\n")) {
                            Ok(()) => self.toast("Recovery codes saved", GREEN()),
                            Err(e) => self.toast(format!("They couldn't be saved: {e}"), RED()),
                        }
                    }
                    if theme::primary_button(ui, "I've kept them", GREEN(), true).clicked() {
                        self.accounts.show(Panel::Home);
                    }
                });
            }
            _ if me.two_factor => {
                ui.label(format!("On. {} recovery codes left.", me.recovery_left));
                ui.horizontal(|ui| {
                    if theme::ghost_button(ui, "New recovery codes").clicked() {
                        self.accounts.show(Panel::MoreCodes);
                    }
                    if theme::ghost_button(ui, "Turn off").clicked() {
                        self.accounts.show(Panel::TwoFactorOff);
                    }
                });
            }
            _ => {
                ui.label("Off.");
                if theme::primary_button(ui, "Turn on", GREEN(), true).clicked() {
                    self.accounts.show(Panel::TwoFactor);
                }
                hint(
                    ui,
                    "Signing in will also ask for a code from any authenticator app, such as Google Authenticator, Authy, Aegis or Bitwarden.",
                );
            }
        }
    }

    fn email_card(&mut self, ui: &mut egui::Ui, name: &str, me: &Me) {
        match self.accounts.panel {
            Panel::Email => self.proof_form(ui, name, "Send a code"),
            Panel::EmailRemove => self.proof_form(ui, name, "Remove email"),
            Panel::EmailCode => {
                ui.label("Type the code from the email. It can take a minute or two, and might be in spam.");
                let mut go = false;
                egui::Grid::new("email-code").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    go = text_row(ui, "Code", &mut self.accounts.fields.mail_code, false, "12345678");
                });
                self.trouble_line(ui);
                ui.horizontal(|ui| {
                    let ready = !self.accounts.busy() && !self.accounts.fields.mail_code.trim().is_empty();
                    go |= theme::primary_button(ui, "Add email", GREEN(), ready).clicked();
                    if theme::ghost_button(ui, "Cancel").clicked() {
                        self.accounts.show(Panel::Home);
                    } else if go && ready {
                        let code = self.accounts.fields.mail_code.trim().to_string();
                        self.account_do("/v1/email/confirm", serde_json::json!({ "code": code }), "Email added");
                    }
                });
            }
            _ => {
                ui.label(me.email.as_deref().unwrap_or("None added."));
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
                hint(ui, "Only used to reset a forgotten password and to warn you about security changes. No newsletters, ever.");
            }
        }
    }

    fn proof_form(&mut self, ui: &mut egui::Ui, name: &str, button: &str) {
        let panel = self.accounts.panel;
        let two_factor = self.accounts.me.as_ref().is_some_and(|m| m.two_factor) || self.accounts.need_code;
        let busy = self.accounts.busy();
        let mut go = false;
        ui.add_enabled_ui(!busy, |ui| {
            egui::Grid::new("proof").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                let f = &mut self.accounts.fields;
                if panel == Panel::Email {
                    go |= text_row(ui, "Email", &mut f.email, false, "you@example.com");
                }
                go |= text_row(ui, if panel == Panel::Password { "Password now" } else { "Password" }, &mut f.password, true, "");
                if panel == Panel::Password {
                    go |= text_row(ui, "New password", &mut f.fresh, true, "");
                    go |= text_row(ui, "Same again", &mut f.again, true, "");
                }
                if two_factor {
                    go |= text_row(ui, "Two-step code", &mut f.code, false, "123456 or a recovery code");
                }
            });
        });
        let f = &self.accounts.fields;
        let mut ready = !busy && !f.password.is_empty() && (panel != Panel::Email || f.email.contains('@'));
        if panel == Panel::Password {
            let weak = account::weak_password(name, &f.fresh);
            if let Some(w) = weak.filter(|_| !f.fresh.is_empty()) {
                ui.label(RichText::new(w).color(PINK()));
            } else if !f.again.is_empty() && f.fresh != f.again {
                ui.label(RichText::new("The passwords aren't the same.").color(PINK()));
            }
            ready &= weak.is_none() && f.fresh == f.again;
        }
        self.trouble_line(ui);
        let mut cancel = false;
        ui.horizontal(|ui| {
            go |= theme::primary_button(ui, button, if panel == Panel::Delete { RED() } else { PINK() }, ready).clicked();
            cancel = theme::ghost_button(ui, "Cancel").clicked();
        });
        if cancel {
            return self.accounts.show(Panel::Home);
        }
        let Some(c) = self.client().filter(|_| go && ready) else { return };
        let f = &self.accounts.fields;
        let (name, password, fresh) = (name.to_string(), f.password.clone(), f.fresh.clone());
        let (code, email) = (f.code.trim().to_string(), f.email.trim().to_string());
        self.account_job(move || {
            let mut body = serde_json::json!({ "key": account::password_key(&name, &password), "code": code });
            Ok(match panel {
                Panel::Password => {
                    body["new_key"] = account::password_key(&name, &fresh).into();
                    c.act("/v1/password", body)?;
                    Done::Said("Password changed. Other devices were signed out.", Panel::Home)
                }
                Panel::Email => {
                    body["email"] = email.into();
                    c.act("/v1/email", body)?;
                    Done::Said("A code is on its way", Panel::EmailCode)
                }
                Panel::EmailRemove => {
                    c.act("/v1/email/remove", body)?;
                    Done::Said("Email removed", Panel::Home)
                }
                Panel::TwoFactor => {
                    let v = c.act("/v1/2fa/start", body)?;
                    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
                    Done::Key { secret: text("secret"), uri: text("uri") }
                }
                Panel::TwoFactorOff => {
                    c.act("/v1/2fa/off", body)?;
                    Done::Said("Two-step sign-in is off", Panel::Home)
                }
                Panel::MoreCodes => Done::Codes(recovery(&c.act("/v1/2fa/recovery", body)?)),
                _ => {
                    c.act("/v1/delete", body)?;
                    Done::Out
                }
            })
        });
    }
}

fn recovery(v: &serde_json::Value) -> Vec<String> {
    v["recovery"].as_array().into_iter().flatten().filter_map(|c| c.as_str()).map(str::to_string).collect()
}
