mod enter;
mod safety;

use super::settings::{hint, note};
use super::*;
use crate::account::{self, About, Client, Group, Json, Kept, Me, Saved, Second, Shelf, Step, Trouble, Way};
use crate::social::staff::Role;
use serde_json::json;

const SITE: &str = "https://mimiasfff.xyz";
const USUAL_MOST: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Panel {
    #[default]
    Home,
    SignUp,
    Forgot,
    Reset,
    Rescue,
    Password,
    Email,
    EmailCode,
    EmailRemove,
    On(Way),
    Off(Way),
    Scan,
    Codes,
    MoreCodes,
    Delete,
}

enum Done {
    In { saved: Box<Saved>, recovery: Vec<String>, key: Option<Kept>, gone: Vec<Saved> },
    Out { said: &'static str, forget: bool },
    OtherOut(Saved),
    Loaded(Me, Vec<Group>),
    Key { secret: String, uri: String },
    Codes(Vec<String>),
    Said(&'static str, Panel),
    NewPassword(Kept),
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
    rescue: String,
    email: String,
    month: u32,
    year: String,
    invite: String,
    agree: bool,
    keep: bool,
    hello_key: String,
}

impl Fields {
    fn wipe(&mut self) {
        *self = Fields { name: std::mem::take(&mut self.name), keep: self.keep, ..Default::default() };
    }
}

struct Asking {
    server: String,
    since: Instant,
    answer: Receiver<Result<About, Trouble>>,
}

pub(super) struct AccountState {
    saved: Option<Saved>,
    shelf: Shelf,
    using: Option<Kept>,
    pub(super) me: Option<Me>,
    pub(super) groups: Vec<Group>,
    pub(super) about: Option<About>,
    asking: Option<Asking>,
    pub(super) loaded: Option<Instant>,
    job: Option<Receiver<Result<Done, Trouble>>>,
    panel: Panel,
    fields: Fields,
    need: Option<Step>,
    full: bool,
    room: bool,
    adding: bool,
    pub(super) trouble: Option<String>,
    scan: Option<(String, qrcodegen::QrCode)>,
    codes: Vec<String>,
    pub(super) address: Option<String>,
}

impl AccountState {
    pub(super) fn load() -> AccountState {
        let saved = Saved::load();
        let mut shelf = Shelf::load();
        shelf.others.retain(|o| saved.as_ref().is_none_or(|s| !s.is(&o.server, &o.name)));
        AccountState {
            saved,
            shelf,
            using: None,
            me: None,
            groups: vec![],
            about: None,
            asking: None,
            loaded: None,
            job: None,
            panel: Panel::Home,
            fields: Fields::default(),
            need: None,
            full: false,
            room: false,
            adding: false,
            trouble: None,
            scan: None,
            codes: vec![],
            address: None,
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(super) fn wants_page(&self) -> bool {
        self.adding || self.panel == Panel::Codes
    }

    pub(super) fn has_others(&self) -> bool {
        !self.shelf.others.is_empty()
    }

    fn most(&self) -> usize {
        match self.about.as_ref().and_then(|a| a.accounts_a_pc).unwrap_or(USUAL_MOST) {
            0 => usize::MAX,
            most => most,
        }
    }

    fn show(&mut self, panel: Panel) {
        self.panel = panel;
        self.trouble = None;
        self.need = None;
        self.full = false;
        self.room = false;
        self.using = None;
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

fn code_row(ui: &mut egui::Ui, code: &mut String, need: &Step) -> bool {
    let (label, hint) = if need.mailed {
        ("Code from the email", "12345678")
    } else if need.ways.is_empty() || need.ways.contains(&Way::App) {
        ("Two-step code", "123456 or a recovery code")
    } else {
        ("Recovery code", "ABCD-EFGH-IJKL-MNOP")
    };
    text_row(ui, label, code, false, hint)
}

fn other_ways(ui: &mut egui::Ui, need: Option<&Step>, ready: bool) -> Option<Second> {
    let need = need?;
    if need.hello.is_some() && theme::ghost_button_if(ui, ready, "Use Windows Hello").clicked() {
        return Some(Second::default());
    }
    let label = if need.mailed { "Send a new code" } else { "Email me a code" };
    (need.ways.contains(&Way::Mail) && theme::ghost_button_if(ui, ready, label).clicked())
        .then(|| Second { mail: true, ..Default::default() })
}

fn new_password_problem(name: &str, fresh: &str, again: &str) -> Option<String> {
    if fresh.is_empty() {
        return Some(String::new());
    }
    account::weak_password(name, fresh)
        .map(str::to_string)
        .or_else(|| (fresh != again).then(|| if again.is_empty() { String::new() } else { "The passwords aren't the same.".into() }))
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

    pub(super) fn account_do(&mut self, path: &'static str, body: Json, said: &'static str) {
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
            if me.pc == Some(false)
                && let Some(pc) = account::pc_number()
            {
                let _ = c.act("/v1/pc", json!({ "pc": pc }));
            }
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

    fn keep_shelf(&mut self) {
        if let Err(e) = self.accounts.shelf.store() {
            self.toast(format!("The accounts on this computer couldn't be saved: {e}"), RED());
        }
    }

    pub(super) fn lost_session(&mut self, message: String) {
        self.signed_out();
        self.accounts.trouble = Some(message.clone());
        self.toast(message, PINK());
    }

    fn signed_out(&mut self) {
        Saved::forget();
        std::thread::spawn(|| crate::social::pictures::tidy(0, &[]));
        self.use_account(None);
    }

    fn use_account(&mut self, saved: Option<Saved>) {
        let a = &mut self.accounts;
        a.saved = saved;
        a.me = None;
        a.groups.clear();
        a.loaded = None;
        a.adding = false;
        a.fields = Fields::default();
        a.show(Panel::Home);
    }

    fn signed_in(&mut self, saved: Saved, recovery: Vec<String>, key: Option<Kept>, gone: &[Saved]) {
        let shelf = &mut self.accounts.shelf;
        shelf.others.retain(|o| !gone.contains(o) && !o.is(&saved.server, &saved.name));
        if let Some(key) = key {
            shelf.keep(key);
        }
        if let Some(before) = self.accounts.saved.take() {
            if before.is(&saved.server, &saved.name) {
                std::thread::spawn(move || before.client().act("/v1/signout", json!({})));
            } else if !gone.contains(&before) {
                self.accounts.shelf.others.push(before);
            }
        }
        self.keep_shelf();
        if let Err(e) = saved.store() {
            self.toast(format!("You're signed in, but only until MimiClip closes: {e}"), PINK());
        } else {
            self.toast(if hide::on() { "You're signed in".into() } else { format!("Signed in as {}", saved.name) }, GREEN());
        }
        self.use_account(Some(saved));
        if !recovery.is_empty() {
            self.accounts.show(Panel::Codes);
            self.accounts.codes = recovery;
        }
        self.refresh_account(true);
    }

    pub(super) fn poll_account(&mut self) {
        if let Some(at) = self.account().map(|a| a.server.clone()) {
            self.learn_about(&at);
        }
        let Some(result) = self.accounts.job.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.accounts.job = None;
        match result {
            Ok(Done::In { saved, recovery, key, gone }) => self.signed_in(*saved, recovery, key, &gone),
            Ok(Done::Out { said, forget }) => {
                if let Some(now) = self.accounts.saved.clone().filter(|_| forget) {
                    self.accounts.shelf.drop_password(&now.server, &now.name);
                    self.keep_shelf();
                    self.forget_held_posts(&now.server, &now.name);
                }
                self.signed_out();
                self.toast(said, WHITE());
            }
            Ok(Done::OtherOut(other)) => {
                self.accounts.shelf.others.retain(|o| *o != other);
                self.keep_shelf();
                self.toast(format!("Signed out of {}", if hide::on() { "the other account" } else { &other.name }), WHITE());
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
            Ok(Done::NewPassword(key)) => {
                if self.accounts.shelf.password_of(&key.server, &key.name).is_some() {
                    self.accounts.shelf.keep(key);
                    self.keep_shelf();
                }
                self.toast("Password changed. Other devices were signed out.", GREEN());
                self.accounts.show(Panel::Home);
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
            Err(t) => self.account_refused(t),
        }
    }

    fn account_refused(&mut self, t: Trouble) {
        log::warn("Account", format!("Request refused ({})", if t.code.len() < 20 { t.code.as_str() } else { "other" }));
        if let Some(old) = self.accounts.using.take_if(|_| t.code == "password") {
            self.accounts.shelf.drop_password(&old.server, &old.name);
            self.keep_shelf();
            self.accounts.trouble = Some("The saved password doesn't work any more. Type in the new one.".into());
            return;
        }
        let a = &mut self.accounts;
        a.full = t.code == "pc_full";
        if t.code.starts_with("code_") {
            a.fields.code.clear();
            if t.code == "code_needed" || a.need.is_none() {
                a.need = Some(t.step.map(|s| *s).unwrap_or_default());
            }
        }
        a.trouble = Some(t.message);
    }

    pub(super) fn switch_account(&mut self, name: &str) {
        if self.accounts.busy() {
            return;
        }
        if self.community.is_posting() {
            return self.toast("Wait until your post is finished, then switch.", PINK());
        }
        let Some(at) = account::server(&self.cfg.account.server) else { return };
        let Some(next) = self.accounts.shelf.others.iter().find(|o| o.is(&at, name)).cloned() else { return };
        self.accounts.shelf.others.extend(self.accounts.saved.take());
        self.keep_shelf();
        if let Err(e) = next.store() {
            self.toast(format!("This only lasts until MimiClip closes: {e}"), PINK());
        }
        self.accounts.shelf.take(&at, name);
        self.keep_shelf();
        self.toast(if hide::on() { "Switched accounts".into() } else { format!("You're {} now", next.name) }, GREEN());
        self.use_account(Some(next));
        self.refresh_account(true);
    }

    pub(super) fn add_account(&mut self) {
        self.accounts.show(Panel::Home);
        self.accounts.fields = Fields::default();
        self.accounts.adding = true;
    }

    pub(super) fn sign_out(&mut self) {
        if self.accounts.busy() {
            return;
        }
        let Some(c) = self.client() else { return };
        self.account_job(move || {
            let _ = c.act("/v1/signout", json!({}));
            Ok(Done::Out { said: "Signed out", forget: false })
        });
    }

    fn sign_out_other(&mut self, other: Saved) {
        self.account_job(move || {
            let _ = other.client().act("/v1/signout", json!({}));
            Ok(Done::OtherOut(other))
        });
    }

    pub(super) fn account_menu(&mut self, ui: &mut egui::Ui) {
        let Some(at) = self.account().map(|a| a.server.clone()) else { return };
        let others: Vec<String> = self.accounts.shelf.others.iter().filter(|o| o.server == at).map(|o| o.name.clone()).collect();
        for name in &others {
            if ui.button(format!("Switch to {name}")).clicked() {
                self.switch_account(name);
            }
        }
        let most = self.accounts.most();
        if ui
            .add_enabled(others.len() + 1 < most, egui::Button::new("Add another account"))
            .on_disabled_hover_text(format!("You can be signed in to {most} accounts on one PC."))
            .clicked()
        {
            self.add_account();
        }
        if ui.button("Sign out").clicked() {
            self.sign_out();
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
        let Some(_open) = self.streamer.shows_or_card(ui, "account", "Account", "Your account is") else {
            if self.account().is_some() {
                self.community_options(ui);
            }
            return;
        };
        if self.accounts.panel == Panel::Codes {
            settings::card(ui, "Recovery codes", |ui| self.codes_card(ui));
        }
        if self.account().is_some() {
            if self.accounts.panel == Panel::Home {
                self.refresh_account(false);
            }
            self.account_card(ui, &at);
            self.community_options(ui);
            self.security_cards(ui);
        } else {
            settings::card(ui, "Account", |ui| self.sign_in_card(ui, &at));
        }
        self.server_card(ui);
    }

    fn community_options(&mut self, ui: &mut egui::Ui) {
        let team = self.on_team();
        let about = self.accounts.about.clone().unwrap_or_default();
        settings::card(ui, "Notifications", |ui| {
            let a = &mut self.cfg.account;
            theme::switch(ui, &mut a.live, "Stay connected while MimiClip runs, so messages and requests arrive straight away");
            hint(ui, "Off, MimiClip only connects while the Community page is open.");
            settings::when(ui, a.live, |ui| {
                theme::switch(ui, &mut a.notify_messages, "New messages");
                theme::switch(ui, &mut a.notify_groups, "New messages in group chats");
                theme::switch(ui, &mut a.notify_requests, "Friend requests and group invites");
                theme::switch(ui, &mut a.notify_posts, "New posts from friends");
                settings::when(ui, about.talk, |ui| {
                    fresh::spot(ui, "Likes, comments and tags", |ui| {
                        settings::when(ui, a.likes, |ui| _ = theme::switch(ui, &mut a.notify_likes, "Likes on my posts"));
                        settings::when(ui, a.comments, |ui| {
                            _ = theme::switch(ui, &mut a.notify_comments, "Comments on my posts, and answers where I commented");
                        });
                        theme::switch(ui, &mut a.notify_tags, "When someone tags me, or says they're in my clip");
                    });
                });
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
            settings::when(ui, about.talk, |ui| {
                fresh::spot(ui, "Show likes and comments", |ui| {
                    theme::switch(ui, &mut a.likes, "Show likes");
                    theme::switch(ui, &mut a.comments, "Show comments");
                });
            });
            theme::switch(ui, &mut a.enter_sends, "Enter sends a message (Shift+Enter starts a new line)");
            let drops = if crate::config::is_wayland() { "" } else { " and drop files" };
            theme::switch(ui, &mut a.paste, format!("Paste pictures{drops} straight into messages"));
            theme::switch(ui, &mut a.themes, "Show the Themes page");
            theme::switch(ui, &mut a.lfg, "Show the LFG page");
            ui.horizontal(|ui| {
                ui.label("Start on");
                egui::ComboBox::from_id_salt("first-page").selected_text(a.first_page.label()).show_ui(ui, |ui| {
                    for page in a.pages(team) {
                        ui.selectable_value(&mut a.first_page, page, page.label());
                    }
                });
            });
        });
        if team {
            let owner = self.accounts.me.as_ref().is_some_and(|m| m.role == Role::Owner);
            settings::card(ui, "Moderation", |ui| {
                let a = &mut self.cfg.account;
                theme::switch(ui, &mut a.moderation, "Show the Moderation page");
                settings::when(ui, a.moderation, |ui| {
                    theme::switch(ui, &mut a.notify_reports, "Tell me about new reports and appeals");
                    settings::when(ui, owner, |ui| _ = theme::switch(ui, &mut a.notify_feedback, "Tell me about new feedback"));
                    theme::switch(ui, &mut a.report_pictures, "Show pictures in reports straight away");
                    hint(
                        ui,
                        "Off, you decide for each picture. Clips always wait for a click, and nothing you look at in a report stays on this computer.",
                    );
                });
            });
        }
        settings::card(ui, "Posting", |ui| {
            let most = self.accounts.about.as_ref().map_or(100, |a| (a.clip_bytes >> 20).clamp(5, 2000) as u32);
            let a = &mut self.cfg.account;
            fresh::spot(ui, "Posting clips", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Clips go up");
                    for (mbps, label) in [(0, "As recorded"), (8, "Smaller"), (5, "Smallest")] {
                        if theme::choice(ui, label, a.post_mbps == mbps).clicked() {
                            a.post_mbps = mbps;
                        }
                    }
                });
            });
            hint(
                ui,
                match a.post_mbps {
                    0 => "The best picture, and the longest wait. Your own file always stays as it is.",
                    5 => "About 0.6 MB for each second, and 1080p clips go as 720p. Your own file always stays as it is.",
                    _ => {
                        "About 1 MB for each second. They look almost the same, and 1440p clips go as 1080p. Your own file always stays as it is."
                    }
                },
            );
            ui.horizontal(|ui| {
                ui.label("Biggest clip");
                ui.add(egui::Slider::new(&mut a.post_mb, 5..=most).suffix(" MB"));
            });
            fresh::spot(ui, "Wait with posts until my game is closed", |ui| {
                theme::switch(ui, &mut a.post_waits, "Wait until my game is closed before posts go up");
            });
            hint(ui, "Uploading can slow your game down. They go up by themselves afterwards, even if you turn your PC off first.");
            theme::switch(ui, &mut a.gentle, "While a game is open, make copies slowly, so your game stays smooth");
            theme::switch(ui, &mut a.post_game, "Fill in the game's name by itself");
            settings::when(ui, about.watch, |ui| {
                fresh::spot(ui, "Watch links", |ui| theme::switch(ui, &mut a.post_watch, "Make a watch link for every clip I post"));
                hint(
                    ui,
                    "Anyone with the link can watch the clip, in a browser or right inside Discord, without an account. You can untick it for each clip.",
                );
            });
        });
        if about.found {
            self.matches_card(ui);
        }
        settings::card(ui, "Space on this computer", |ui| {
            ui.horizontal(|ui| {
                ui.label("Keep up to");
                ui.add(egui::Slider::new(&mut self.cfg.account.cache_mb, 50..=2000).suffix(" MB").logarithmic(true));
            });
            hint(ui, "Pictures and clips from the community, kept so they don't load twice. The oldest go first.");
            if theme::ghost_button(ui, "Clear them now").clicked() {
                std::thread::spawn(|| crate::social::pictures::tidy(0, &[]));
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
}
