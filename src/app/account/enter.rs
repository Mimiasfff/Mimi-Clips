use super::*;

const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const ON_THIS_COMPUTER: (&str, &str) = (
    "On this computer",
    "MimiClip turns it into a scrambled version, which can't be turned back, and only sends that. Nothing is saved unless you tick the box above.",
);
const ON_THE_SERVER: (&str, &str) =
    ("On the server", "That's scrambled once more before it's saved. Nobody can look it up, not even the server's owner.");
const WITH_CODES: (&str, &str) =
    ("If you forget it", "You get 10 recovery codes next. Each one can set a new password once. An email can do that too, if you add one.");
const WITHOUT_CODES: (&str, &str) =
    ("If you forget it", "It can only be reset by email. Until you've added yours in Settings › Account, keep it somewhere safe.");
const KEPT_WHERE: &str = if cfg!(windows) {
    "It's kept scrambled and locked, so only your Windows account can open it. Anyone who uses your Windows account can sign in with it."
} else {
    "It's kept scrambled, in a file only your user account can open. Anyone who uses your account on this computer can sign in with it."
};

enum Here {
    Continue(String),
    Enter(Kept),
    Forget(Kept),
}

fn password_facts(ui: &mut egui::Ui, codes: bool) {
    ui.label(RichText::new("What happens to your password").font(font_semi(13.5)).color(TEXT()));
    theme::rows(ui, "password-facts", |ui| {
        for (place, fact) in [ON_THIS_COMPUTER, ON_THE_SERVER, if codes { WITH_CODES } else { WITHOUT_CODES }] {
            ui.vertical(|ui| ui.label(place));
            ui.vertical(|ui| note(ui, fact));
            ui.end_row();
        }
    });
}

fn born_row(ui: &mut egui::Ui, f: &mut Fields) {
    ui.label("Born in");
    ui.horizontal(|ui| {
        let shown = (f.month as usize).checked_sub(1).and_then(|m| MONTHS.get(m)).copied().unwrap_or("Month");
        egui::ComboBox::from_id_salt("born").width(130.0).selected_text(shown).show_ui(ui, |ui| {
            for (i, m) in MONTHS.iter().enumerate() {
                ui.selectable_value(&mut f.month, i as u32 + 1, *m);
            }
        });
        let r = ui.add(egui::TextEdit::singleline(&mut f.year).hint_text("Year").char_limit(4).desired_width(70.0));
        if r.changed() {
            f.year.retain(|c| c.is_ascii_digit());
        }
    });
    ui.end_row();
}

fn born(f: &Fields) -> Option<String> {
    let year: i16 = f.year.parse().ok()?;
    let now = jiff::ZonedDateTime::now().year();
    ((1..=12).contains(&f.month) && (now - 120..=now).contains(&year)).then(|| format!("{year}-{:02}", f.month))
}

impl Fields {
    fn problem(&self, panel: Panel) -> Option<String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Some(String::new());
        }
        if !account::valid_name(name) {
            return Some("Usernames are 3 to 20 letters, numbers, dots, dashes or underscores, starting with a letter or number.".into());
        }
        match panel {
            Panel::SignUp => {
                new_password_problem(name, &self.password, &self.again).or_else(|| (born(self).is_none() || !self.agree).then(String::new))
            }
            Panel::Reset | Panel::Rescue => new_password_problem(name, &self.fresh, &self.again)
                .or_else(|| (self.mail_code.trim().is_empty() && self.rescue.trim().is_empty()).then(String::new)),
            Panel::Forgot => None,
            _ => self.password.is_empty().then(String::new),
        }
    }
}

fn settle(entry: account::Entry, others: Vec<Saved>, key: Option<Kept>, second: &Second) -> Done {
    let ended = |o: &Saved| second.make_room && o.client().me().is_err_and(|t| t.code == "session");
    Done::In { saved: Box::new(entry.saved), recovery: entry.recovery, key, gone: others.into_iter().filter(ended).collect() }
}

impl App {
    fn signed_in_here(&self) -> Vec<Saved> {
        self.accounts.saved.iter().chain(&self.accounts.shelf.others).cloned().collect()
    }

    fn accounts_here(&mut self, ui: &mut egui::Ui, at: &str) {
        let a = &self.accounts;
        let now = a.saved.as_ref().map(|s| s.name.clone());
        let others: Vec<String> = a.shelf.others.iter().filter(|o| o.server == at).map(|o| o.name.clone()).collect();
        let listed = |name: &str| now.iter().chain(&others).any(|n| n.eq_ignore_ascii_case(name));
        let kept: Vec<Kept> = a.shelf.kept.iter().filter(|k| k.server == at && !listed(&k.name)).cloned().collect();
        if others.is_empty() && kept.is_empty() {
            return;
        }
        let busy = a.busy();
        let mut picked = None;
        ui.label(RichText::new("On this computer").font(font_semi(13.5)).color(TEXT()));
        theme::rows(ui, "accounts-here", |ui| {
            for name in others {
                ui.label(RichText::new(&name).font(font_semi(14.0)).color(WHITE()));
                if theme::ghost_button_if(ui, !busy, "Continue").clicked() {
                    picked = Some(Here::Continue(name));
                }
                ui.end_row();
            }
            for k in kept {
                ui.label(RichText::new(&k.name).font(font_semi(14.0)).color(WHITE()));
                ui.horizontal(|ui| {
                    if theme::ghost_button_if(ui, !busy, "Sign in").on_hover_text("With the password saved on this computer").clicked() {
                        picked = Some(Here::Enter(k.clone()));
                    }
                    if theme::mini_button_if(ui, !busy, "Forget password").clicked() {
                        picked = Some(Here::Forget(k));
                    }
                });
                ui.end_row();
            }
        });
        ui.add_space(8.0);
        match picked {
            Some(Here::Continue(name)) => self.switch_account(&name),
            Some(Here::Enter(k)) => {
                self.accounts.show(Panel::Home);
                self.accounts.fields.name.clone_from(&k.name);
                self.enter_with(at, k, Second::default());
            }
            Some(Here::Forget(k)) => {
                self.accounts.shelf.drop_password(&k.server, &k.name);
                self.keep_shelf();
                self.toast("The saved password is gone from this computer", WHITE());
            }
            None => {}
        }
    }

    fn enter_with(&mut self, at: &str, kept: Kept, second: Second) {
        let (c, others) = (Client::new(at), self.signed_in_here());
        self.accounts.using = Some(kept.clone());
        self.account_job(move || {
            let entry = c.sign_in(&kept.name, &kept.key(), &second)?;
            Ok(settle(entry, others, None, &second))
        });
    }

    pub(in crate::app) fn sign_in_card(&mut self, ui: &mut egui::Ui, at: &str) {
        if self.accounts.panel == Panel::Codes {
            return self.codes_card(ui);
        }
        self.learn_about(at);
        let panel = self.accounts.panel;
        if !self.accounts.adding {
            hint(
                ui,
                "You don't need an account: clipping, editing and everything else works without one. With one, you can add friends, message them, share clips, screenshots and setups, and use Clip Together.",
            );
            ui.add_space(6.0);
        }
        if panel == Panel::Home && self.accounts.using.is_none() {
            self.accounts_here(ui, at);
        }
        let busy = self.accounts.busy();
        let steps = self.accounts.about.as_ref().is_some_and(|a| a.steps);
        let saved_key = self.accounts.using.clone().filter(|_| panel == Panel::Home);
        let beta_key = if at == account::home() { self.cfg.beta_key.clone() } else { String::new() };
        let mut go = false;
        ui.add_enabled_ui(!busy, |ui| {
            theme::rows(ui, "sign-in", |ui| {
                let f = &mut self.accounts.fields;
                if let Some(k) = &saved_key {
                    ui.label("Username");
                    ui.label(RichText::new(&k.name).font(font_semi(14.0)).color(WHITE()));
                    ui.end_row();
                } else {
                    go |= text_row(ui, "Username", &mut f.name, false, "");
                }
                match panel {
                    Panel::Forgot => {}
                    Panel::Reset | Panel::Rescue => {
                        if panel == Panel::Reset {
                            go |= text_row(ui, "Code from the email", &mut f.mail_code, false, "12345678");
                        } else {
                            go |= text_row(ui, "Recovery code", &mut f.rescue, false, "ABCD-EFGH-IJKL-MNOP");
                        }
                        go |= text_row(ui, "New password", &mut f.fresh, true, "");
                        go |= text_row(ui, "Same again", &mut f.again, true, "");
                    }
                    Panel::SignUp => {
                        go |= text_row(ui, "Password", &mut f.password, true, "");
                        go |= text_row(ui, "Same again", &mut f.again, true, "");
                        born_row(ui, f);
                        if self.accounts.about.as_ref().is_some_and(|a| a.signups == "invite") {
                            let what = if beta_key.is_empty() { "Or a beta key" } else { "Empty uses your beta key" };
                            go |= text_row(ui, "Invite code", &mut f.invite, false, what);
                        }
                    }
                    _ if saved_key.is_some() => {}
                    _ => go |= text_row(ui, "Password", &mut f.password, true, ""),
                }
                if let Some(need) = &self.accounts.need {
                    go |= code_row(ui, &mut f.code, need);
                }
            });
        });
        if panel != Panel::Forgot && saved_key.is_none() {
            ui.checkbox(&mut self.accounts.fields.keep, "Save my password on this computer");
            if self.accounts.fields.keep {
                note(ui, KEPT_WHERE);
            }
        }
        let problem = if saved_key.is_some() { None } else { self.accounts.fields.problem(panel) };
        if let Some(p) = problem.as_ref().filter(|p| !p.is_empty()) {
            ui.label(RichText::new(p).color(PINK()));
        }
        let closed = panel == Panel::SignUp && self.accounts.about.as_ref().is_some_and(|a| a.signups == "closed");
        if panel == Panel::SignUp && !closed {
            ui.add_space(6.0);
            password_facts(ui, steps);
            ui.add_space(6.0);
            self.agree_row(ui, at);
        }
        if closed {
            ui.label(RichText::new("New accounts aren't open right now. Try again another day.").color(PINK()));
        }
        self.trouble_line(ui);
        ui.add_space(4.0);
        let ready = problem.is_none() && !busy && !closed;
        let mut second = None;
        theme::button_row(ui, |ui| {
            let main = match panel {
                Panel::SignUp => "Create account",
                Panel::Forgot => "Use a recovery code",
                Panel::Reset | Panel::Rescue => "Set new password",
                _ => "Sign in",
            };
            if panel != Panel::Forgot || steps {
                go |= theme::primary_button(ui, main, PINK(), ready).clicked();
            }
            if self.accounts.full && theme::ghost_button_if(ui, ready, "Sign out the one I used longest ago").clicked() {
                self.accounts.room = true;
                second = Some(Second::default());
            }
            second = second.take().or_else(|| other_ways(ui, self.accounts.need.as_ref(), ready));
            if panel == Panel::Forgot && theme::ghost_button_if(ui, ready, "Email me a code").clicked() {
                self.ask_for_reset(at);
            }
            self.other_panels(ui, panel, busy);
        });
        match panel {
            Panel::SignUp => {
                let youngest = self.accounts.about.as_ref().map_or(13, |a| a.youngest);
                note(
                    ui,
                    &format!(
                        "You need to be {youngest} or older. The month and year you were born are only used for that and for safer settings under 18. Nobody else sees them, and only the month you turn 18 is kept."
                    ),
                );
            }
            Panel::Forgot if steps => hint(
                ui,
                "You got 10 recovery codes when you made your account. An email only works if you added one, and arrives in a minute or two. Without either, the password can't be reset.",
            ),
            Panel::Forgot => hint(ui, "This works if you added an email to your account. The code arrives in a minute or two."),
            _ => {}
        }
        if second.is_none() && !(go && ready) {
            return;
        }
        if panel == Panel::Forgot {
            return if steps { self.accounts.show(Panel::Rescue) } else { self.ask_for_reset(at) };
        }
        let mut second = second.unwrap_or_else(|| Second { code: self.accounts.fields.code.trim().to_string(), ..Default::default() });
        second.make_room = self.accounts.room;
        match saved_key {
            Some(k) => self.enter_with(at, k, second),
            None => self.enter(at, panel, beta_key, second),
        }
    }

    fn agree_row(&mut self, ui: &mut egui::Ui, at: &str) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.checkbox(&mut self.accounts.fields.agree, "I agree to the");
            if account::server("").is_some_and(|own| own == at) {
                for (label, page) in [("rules", "rules"), ("and have read the privacy page", "privacy")] {
                    if ui.link(label).clicked() {
                        open_external(format!("{SITE}/{page}"));
                    }
                }
            } else {
                ui.label("rules of the people who run this server");
            }
        });
    }

    fn other_panels(&mut self, ui: &mut egui::Ui, panel: Panel, busy: bool) {
        let others: &[(&str, Panel)] = match panel {
            Panel::Home if self.accounts.using.is_some() => &[("Use another account", Panel::Home)],
            Panel::Home => &[("Create an account", Panel::SignUp), ("Forgot your password?", Panel::Forgot)],
            _ => &[("Back to sign in", Panel::Home)],
        };
        for (label, to) in others {
            if theme::ghost_button(ui, label).clicked() && !busy {
                self.accounts.show(*to);
            }
        }
        if self.accounts.adding && panel == Panel::Home && theme::ghost_button(ui, "Cancel").clicked() && !busy {
            self.accounts.show(Panel::Home);
            self.accounts.adding = false;
        }
    }

    fn ask_for_reset(&mut self, at: &str) {
        let (c, name) = (Client::new(at), self.accounts.fields.name.trim().to_string());
        self.account_job(move || {
            c.act("/v1/reset/start", json!({ "name": name }))?;
            Ok(Done::Said("If that account has an email, a code is on its way", Panel::Reset))
        });
    }

    fn enter(&mut self, at: &str, panel: Panel, beta_key: String, second: Second) {
        let f = &self.accounts.fields;
        let (name, keep) = (f.name.trim().to_string(), f.keep);
        let password = if matches!(panel, Panel::Reset | Panel::Rescue) { &f.fresh } else { &f.password }.clone();
        let (mail_code, rescue) = (f.mail_code.trim().to_string(), f.rescue.trim().to_string());
        let born = born(f).unwrap_or_default();
        let invite = Some(f.invite.trim()).filter(|i| !i.is_empty()).map_or(beta_key, str::to_string);
        let (c, at, others) = (Client::new(at), at.to_string(), self.signed_in_here());
        self.account_job(move || {
            let key = account::password_key(&name, &password);
            let entry = match panel {
                Panel::SignUp => c.sign_up(&name, &key, &born, &invite, &second)?,
                Panel::Reset => c.finish_reset(&name, &key, ("mail_code", &mail_code), &second)?,
                Panel::Rescue => c.finish_reset(&name, &key, ("rescue", &rescue), &second)?,
                _ => c.sign_in(&name, &key, &second)?,
            };
            let kept = keep.then(|| Kept::new(&at, &entry.saved.name, key));
            Ok(settle(entry, others, kept, &second))
        });
    }

    pub(super) fn codes_card(&mut self, ui: &mut egui::Ui) {
        let name = self.account().map_or_default(|a| a.name.clone());
        ui.label(RichText::new("Keep these recovery codes somewhere safe").font(font_semi(14.0)));
        hint(
            ui,
            "Forgot your password, or lost your phone? One of these codes gets you back in. Each one works once. MimiClip can't show them again, but you can make new ones in Settings › Account.",
        );
        let text = self.accounts.codes.join("\n");
        ui.label(RichText::new(&text).font(mono(13.0)));
        theme::button_row(ui, |ui| {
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
}
