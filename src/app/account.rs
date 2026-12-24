use super::settings::{hint, note};
use super::*;
use crate::account::{self, About, Client, Group, Me, Saved, Trouble};

const SITE: &str = "https://mimiasfff.xyz";
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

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
    Out(&'static str),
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
    month: u32,
    year: String,
    invite: String,
    agree: bool,
}

impl Fields {
    fn wipe(&mut self) {
        *self = Fields { name: std::mem::take(&mut self.name), ..Default::default() };
    }
}

struct Asking {
    server: String,
    since: Instant,
    answer: Receiver<Result<About, Trouble>>,
}

pub(super) struct AccountState {
    saved: Option<Saved>,
    pub(super) me: Option<Me>,
    pub(super) groups: Vec<Group>,
    pub(super) about: Option<About>,
    asking: Option<Asking>,
    pub(super) loaded: Option<Instant>,
    job: Option<Receiver<Result<Done, Trouble>>>,
    panel: Panel,
    fields: Fields,
    need_code: bool,
    pub(super) trouble: Option<String>,
    scan: Option<(String, qrcodegen::QrCode)>,
    codes: Vec<String>,
    pub(super) address: Option<String>,
}

impl AccountState {
    pub(super) fn load() -> AccountState {
        AccountState {
            saved: Saved::load(),
            me: None,
            groups: vec![],
            about: None,
            asking: None,
            loaded: None,
            job: None,
            panel: Panel::Home,
            fields: Fields::default(),
            need_code: false,
            trouble: None,
            scan: None,
            codes: vec![],
            address: None,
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
    let field = egui::TextEdit::singleline(value).password(secret).hint_text(hint).char_limit(256).desired_width(260.0);
    let r = theme::field_row(ui, label, field);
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
    pub(super) fn community_on(&self) -> bool {
        self.cfg.account.enabled && account::server(&self.cfg.account.server).is_some()
    }

    pub(super) fn account(&self) -> Option<&Saved> {
        let at = account::server(&self.cfg.account.server).filter(|_| self.cfg.account.enabled)?;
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
        if now {
            self.accounts.loaded = None;
        }
        let fresh = self.accounts.loaded.is_some_and(|t| t.elapsed() < Duration::from_secs(60));
        if self.accounts.busy() || fresh {
            return;
        }
        let Some(c) = self.client() else { return };
        self.accounts.loaded = Some(Instant::now());
        self.account_job(move || {
            let me = c.me()?;
            let groups = if me.on_hold().is_some() { vec![] } else { c.groups()? };
            Ok(Done::Loaded(me, groups))
        });
    }

    fn learn_about(&mut self, at: &str) {
        let a = &mut self.accounts;
        if let Some(asking) = &a.asking
            && let Ok(r) = asking.answer.try_recv()
        {
            match r {
                Ok(about) => a.about = Some(about),
                Err(t) => a.trouble = a.trouble.take().or(Some(t.message)),
            }
        }
        let again = if a.about.is_some() { 6 * 3600 } else { 30 };
        if let Some(asking) = &a.asking {
            if asking.server == at && asking.since.elapsed() < Duration::from_secs(again) {
                return;
            }
            if asking.server != at {
                a.about = None;
            }
        }
        let (tx, answer) = channel();
        a.asking = Some(Asking { server: at.to_string(), since: Instant::now(), answer });
        let (c, ctx) = (Client::new(at), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(c.get::<About>("/v1/about"));
            ctx.request_repaint();
        });
    }

    pub(super) fn lost_session(&mut self, message: String) {
        self.signed_out();
        self.accounts.trouble = Some(message.clone());
        self.toast(message, PINK());
    }

    fn signed_out(&mut self) {
        Saved::forget();
        std::thread::spawn(|| crate::social::pictures::tidy(0));
        self.accounts.saved = None;
        self.accounts.me = None;
        self.accounts.groups.clear();
        self.accounts.loaded = None;
        self.accounts.show(Panel::Home);
    }

    pub(super) fn poll_account(&mut self) {
        if let Some(at) = self.account().map(|a| a.server.clone()) {
            self.learn_about(&at);
        }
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
            Ok(Done::Out(said)) => {
                self.signed_out();
                self.toast(said, WHITE());
            }
            Ok(Done::Loaded(me, groups)) => {
                if me.on_hold().is_none() {
                    self.groups_came(&groups);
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
                let was_on = self.cfg.together.enabled;
                self.use_group(&id, true);
                self.cfg.save();
                self.toast(if was_on { said.to_string() } else { format!("{said}. Clip Together is on now") }, GREEN());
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
                ui.label("The address of your account server isn't right. Fix it below, or leave it empty to use MimiClip's.");
            });
            self.server_card(ui);
            return;
        };
        settings::card(ui, "Community and accounts", |ui| {
            let was = self.cfg.account.enabled;
            theme::switch(ui, &mut self.cfg.account.enabled, "Use the community and Clip Together");
            hint(
                ui,
                "Off hides the Community page and stops MimiClip from using the account server. Clipping, editing and everything else works the same either way.",
            );
            if !self.cfg.beta_key.is_empty() {
                hint(ui, "Update checks still ask mimiclip.cc for private betas, until you remove your beta key in Settings › Updates.");
            }
            if was && !self.cfg.account.enabled && self.view == View::Community {
                self.view = View::Library;
            }
        });
        if !self.cfg.account.enabled {
            return;
        }
        if self.account().is_some() {
            if self.accounts.panel == Panel::Home {
                self.refresh_account(false);
            }
            self.account_card(ui);
            self.community_options(ui);
            self.security_cards(ui);
        } else {
            settings::card(ui, "Account", |ui| self.sign_in_card(ui, &at));
        }
        self.server_card(ui);
    }

    fn community_options(&mut self, ui: &mut egui::Ui) {
        settings::card(ui, "Notifications", |ui| {
            let a = &mut self.cfg.account;
            theme::switch(ui, &mut a.live, "Stay connected while MimiClip runs, so messages and requests arrive straight away");
            hint(ui, "Off, MimiClip only connects while the Community page is open.");
            settings::when(ui, a.live, |ui| {
                theme::switch(ui, &mut a.notify_messages, "New messages");
                theme::switch(ui, &mut a.notify_groups, "New messages in group chats");
                theme::switch(ui, &mut a.notify_requests, "Friend requests and group invites");
                theme::switch(ui, &mut a.notify_posts, "New posts from friends");
                theme::switch(ui, &mut a.notify_text, "Show what the message says, not only who it's from");
                theme::switch(ui, &mut a.notify_in_game, "Also while I'm in a game");
            });
        });
        settings::card(ui, "Looks", |ui| {
            let a = &mut self.cfg.account;
            theme::switch(ui, &mut a.styles, "Show other people's colours, frames and effects");
            theme::switch(ui, &mut a.sidebar_profile, "Show my name and profile picture in the sidebar");
            theme::switch(ui, &mut a.badges, "Show people's badges next to their names, not only on their profiles");
            theme::switch(ui, &mut a.moving, "Let pictures and effects move");
            theme::switch(ui, &mut a.pictures, "Load pictures by themselves");
            theme::switch(ui, &mut a.autoplay, "Play clips as soon as I open them");
            theme::switch(ui, &mut a.enter_sends, "Enter sends a message (Shift+Enter starts a new line)");
            let drops = if crate::config::is_wayland() { "" } else { " and drop files" };
            theme::switch(ui, &mut a.paste, format!("Paste pictures{drops} straight into messages"));
            theme::switch(ui, &mut a.lfg, "Show the LFG page");
            ui.horizontal(|ui| {
                ui.label("Start on");
                egui::ComboBox::from_id_salt("first-page").selected_text(a.first_page.label()).show_ui(ui, |ui| {
                    for page in a.pages() {
                        ui.selectable_value(&mut a.first_page, page, page.label());
                    }
                });
            });
        });
        settings::card(ui, "Posting", |ui| {
            let most = self.accounts.about.as_ref().map_or(100, |a| (a.clip_bytes >> 20).clamp(5, 2000) as u32);
            let a = &mut self.cfg.account;
            ui.horizontal(|ui| {
                ui.label("Biggest clip");
                ui.add(egui::Slider::new(&mut a.post_mb, 5..=most).suffix(" MB"));
            });
            hint(ui, "Bigger clips go as a copy that fits. Your own file stays as it is.");
            theme::switch(ui, &mut a.gentle, "While a game is open, make those copies slowly, so your game stays smooth");
            theme::switch(ui, &mut a.post_game, "Fill in the game's name by itself");
        });
        settings::card(ui, "Space on this computer", |ui| {
            ui.horizontal(|ui| {
                ui.label("Keep up to");
                ui.add(egui::Slider::new(&mut self.cfg.account.cache_mb, 50..=2000).suffix(" MB").logarithmic(true));
            });
            hint(ui, "Pictures and clips from the community, kept so they don't load twice. The oldest go first.");
            if theme::ghost_button(ui, "Clear them now").clicked() {
                std::thread::spawn(|| crate::social::pictures::tidy(0));
                self.toast("Cleared", GREEN());
            }
        });
    }

    fn server_card(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Use a different account server").id_salt("account-server").show(ui, |ui| {
            let busy = self.accounts.busy();
            let now = &mut self.cfg.account.server;
            let typed = self.accounts.address.get_or_insert_with(|| now.clone());
            let ours = typed.trim().is_empty();
            let fine = ours || account::valid_server(typed).is_some();
            let ready = fine && !busy && typed.trim() != now.trim();
            let field = egui::TextEdit::singleline(typed).id_salt("address").hint_text("https://…").char_limit(260).desired_width(320.0);
            let used = ui.horizontal(|ui| {
                let r = ui.add_enabled(!busy, field);
                let entered = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                theme::ghost_button_if(ui, ready, if ours { "Use MimiClip's" } else { "Use this one" }).clicked() || (entered && ready)
            });
            if used.inner {
                *now = typed.trim().to_string();
                self.accounts.address = None;
                self.accounts.trouble = None;
            }
            if !fine {
                ui.label(RichText::new("That needs to be an https:// address with nothing after the name.").color(RED()));
            }
            hint(ui, "For people who run their own. Leave it empty to use MimiClip's. Only use one you trust.");
        });
    }

    pub(super) fn sign_in_card(&mut self, ui: &mut egui::Ui, at: &str) {
        self.learn_about(at);
        hint(
            ui,
            "You don't need an account: clipping, editing and everything else works without one. With one, you can add friends, message them, share clips, screenshots and setups, and use Clip Together.",
        );
        ui.add_space(6.0);
        let panel = self.accounts.panel;
        let busy = self.accounts.busy();
        let need_code = self.accounts.need_code;
        let beta_key = if at == crate::updates::beta_server() { self.cfg.beta_key.clone() } else { String::new() };
        let mut go = false;
        ui.add_enabled_ui(!busy, |ui| {
            egui::Grid::new("sign-in").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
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
                        if self.accounts.about.as_ref().is_some_and(|a| a.signups == "invite") {
                            let what = if beta_key.is_empty() { "Or a beta key" } else { "Empty uses your beta key" };
                            go |= text_row(ui, "Invite code", &mut f.invite, false, what);
                        }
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
            Panel::SignUp if !f.password.is_empty() => account::weak_password(&name, &f.password)
                .map(str::to_string)
                .or_else(|| {
                    (f.password != f.again)
                        .then(|| if f.again.is_empty() { String::new() } else { "The passwords aren't the same.".into() })
                })
                .or_else(|| (born(f).is_none() || !f.agree).then(String::new)),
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
        let closed = panel == Panel::SignUp && self.accounts.about.as_ref().is_some_and(|a| a.signups == "closed");
        if panel == Panel::SignUp && !closed {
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
        if closed {
            ui.label(RichText::new("New accounts aren't open right now. Try again another day.").color(PINK()));
        }
        self.trouble_line(ui);
        ui.add_space(4.0);
        let ready = problem.is_none() && !busy && !closed;
        theme::button_row(ui, |ui| {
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
            Panel::SignUp => {
                let youngest = self.accounts.about.as_ref().map_or(13, |a| a.youngest);
                note(
                    ui,
                    &format!(
                        "You need to be {youngest} or older. The month and year you were born are only used for that and for safer settings under 18. Nobody else sees them, and only the month you turn 18 is kept."
                    ),
                );
                note(
                    ui,
                    "Your password is scrambled on this computer first, so the server never sees it. Without an email added later, a forgotten password can't be reset.",
                );
            }
            Panel::Forgot => hint(ui, "This works if you added an email to your account. The code arrives in a minute or two."),
            _ => {}
        }
        if !(go && ready) {
            return;
        }
        let f = &self.accounts.fields;
        let (password, fresh, code, mail_code) =
            (f.password.clone(), f.fresh.clone(), f.code.trim().to_string(), f.mail_code.trim().to_string());
        let born = born(f).unwrap_or_default();
        let invite = Some(f.invite.trim()).filter(|i| !i.is_empty()).map_or(beta_key, str::to_string);
        let c = Client::new(at);
        self.account_job(move || match panel {
            Panel::SignUp => Ok(Done::In(Box::new(c.sign_up(&name, &account::password_key(&name, &password), &born, &invite)?))),
            Panel::Forgot => {
                c.act("/v1/reset/start", serde_json::json!({ "name": name }))?;
                Ok(Done::Said("If that account has an email, a code is on its way", Panel::Reset))
            }
            Panel::Reset => Ok(Done::In(Box::new(c.finish_reset(&name, &mail_code, &account::password_key(&name, &fresh), &code)?))),
            _ => Ok(Done::In(Box::new(c.sign_in(&name, &account::password_key(&name, &password), &code)?))),
        });
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_account(&mut self, page: &str) -> bool {
        match page {
            "signup" => self.accounts.show(Panel::SignUp),
            "hold" => {
                let Some(me) = &mut self.accounts.me else { return false };
                let until = jiff::Timestamp::now().as_second() + 3 * 86400;
                me.stopped = Some(account::Stopped { until, why: "Posting the same link again and again".into() });
            }
            _ => {}
        }
        true
    }

    fn account_card(&mut self, ui: &mut egui::Ui) {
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
                if theme::ghost_button(ui, "Sign out").clicked()
                    && let Some(c) = self.client()
                {
                    self.account_job(move || {
                        let _ = c.act("/v1/signout", serde_json::json!({}));
                        Ok(Done::Out("Signed out"))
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
    }

    fn security_cards(&mut self, ui: &mut egui::Ui) {
        let name = self.account().map_or_default(|a| a.name.clone());
        let Some(me) = self.accounts.me.clone() else { return };
        settings::card(ui, "Two-step sign-in", |ui| self.two_factor_card(ui, &name, &me));
        settings::card(ui, "Email", |ui| self.email_card(ui, &name, &me));
        settings::card(ui, "Signed in on", |ui| {
            for d in &me.sessions {
                ui.horizontal(|ui| {
                    ui.label(&d.device);
                    ui.label(
                        RichText::new(if d.here { "this computer".to_string() } else { format!("last used {}", ago(d.seen)) }).color(DIM()),
                    );
                    if !d.here && theme::mini_button(ui, "Sign out").clicked() {
                        self.account_do("/v1/sessions/end", serde_json::json!({ "id": d.id }), "Signed out there");
                    }
                });
            }
            if me.sessions.len() > 1 && theme::ghost_button(ui, "Sign out everywhere else").clicked() {
                self.account_do("/v1/sessions/end", serde_json::json!({}), "Signed out everywhere else");
            }
        });
        settings::card(ui, "Your data", |ui| self.data_card(ui));
        settings::card(ui, "Delete account", |ui| {
            if self.accounts.panel == Panel::Delete {
                self.proof_form(ui, &name, "Delete my account for good");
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
                        if theme::mini_button(ui, "Copy").clicked() {
                            ui.ctx().copy_text(secret.clone());
                        }
                    });
                }
                let mut go = false;
                egui::Grid::new("two-step").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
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
            _ if me.two_factor => {
                let left = me.recovery_left;
                ui.label(format!("On. {left} recovery code{} left.", if left == 1 { "" } else { "s" }));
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
                egui::Grid::new("email-code").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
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
            egui::Grid::new("proof").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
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
        theme::button_row(ui, |ui| {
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
                    Done::Out("Your account is deleted")
                }
            })
        });
    }
}

fn born(f: &Fields) -> Option<String> {
    let year: i16 = f.year.parse().ok()?;
    let now = jiff::ZonedDateTime::now().year();
    ((1..=12).contains(&f.month) && (now - 120..=now).contains(&year)).then(|| format!("{year}-{:02}", f.month))
}

fn recovery(v: &serde_json::Value) -> Vec<String> {
    v["recovery"].as_array().into_iter().flatten().filter_map(|c| c.as_str()).map(str::to_string).collect()
}
