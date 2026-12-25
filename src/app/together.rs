use super::settings::hint;
use super::*;
use crate::account::{Client, Group, Heard, Live, Shift, Trouble, valid_key};
use crate::config::ClipLength;

pub(super) const TURNED_ON: &str = "Clip Together is on now, because you're in a group. Settings › Clip Together switches it off again.";
const JUST_CLIPPED: &str = "saved one moments ago";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Status {
    #[default]
    Off,
    Connecting,
    Ready,
    Refused(u16),
}

#[derive(Default)]
pub(super) struct TogetherState {
    live: Option<Live>,
    to: Option<(Client, Vec<String>)>,
    status: Status,
    here: HashMap<String, Vec<String>>,
    pub(super) last_save: Option<Instant>,
    sent: Vec<Receiver<Result<u32, Trouble>>>,
    said_alone: bool,
    said_missed: bool,
    group_name: String,
    join_code: String,
}

fn why_not(t: &config::TogetherSettings, from: &str, since_save: Option<Duration>, in_game: bool) -> Option<&'static str> {
    if !t.enabled || !t.receive {
        Some("switched off")
    } else if t.muted.iter().any(|m| m == from) {
        Some("muted")
    } else if t.only_in_game && !in_game {
        Some("not in a game")
    } else {
        since_save.filter(|s| *s < Duration::from_secs(u64::from(t.cooldown))).map(|_| JUST_CLIPPED)
    }
}

impl App {
    fn my_groups(&self) -> Vec<String> {
        let t = &self.cfg.together;
        let all = self.accounts.groups.iter().map(|g| &g.id);
        all.filter(|id| valid_key(id) && !t.paused.contains(id)).cloned().collect()
    }

    pub(super) fn use_group(&mut self, id: &str, on: bool) {
        let t = &mut self.cfg.together;
        t.paused.retain(|g| g != id);
        if on {
            t.enabled = true;
        } else {
            t.paused.push(id.to_string());
        }
    }

    pub(super) fn groups_came(&mut self, now: &[Group]) {
        let left = |id: &str| now.iter().all(|g| g.id != id);
        let gone: Vec<String> = self.accounts.groups.iter().filter(|g| left(&g.id)).map(|g| g.name.clone()).collect();
        if !self.accounts.has_others() {
            self.cfg.together.paused.retain(|id| !left(id));
        }
        for name in gone {
            let name = if hide::on() { "one of your groups" } else { &format!("the group {name}") };
            self.toast(format!("You're not in {name} any more"), PINK());
        }
    }

    pub(super) fn poll_together(&mut self) {
        let t = &self.cfg.together;
        let client = self.client().filter(|_| t.enabled);
        let waiting = client.is_some() && self.accounts.me.is_none();
        let to = client.filter(|_| t.receive).map(|c| (c, self.my_groups())).filter(|(_, groups)| !groups.is_empty());
        if waiting {
            self.refresh_account(false);
            self.ctx.request_repaint_after(Duration::from_secs(61));
        }
        if self.together.to != to {
            self.together.live = to.clone().map(|(client, groups)| {
                let ctx = self.ctx.clone();
                Live::start(client, format!("/v1/groups/live?in={}", groups.join(",")), move || ctx.request_repaint())
            });
            log::info("Together", to.as_ref().map_or("Not connected".into(), |(_, g)| format!("Connecting | groups: {}", g.len())));
            self.together.status = if to.is_some() { Status::Connecting } else { Status::Off };
            self.together.here.clear();
            (self.together.said_alone, self.together.said_missed) = (false, false);
            self.together.to = to;
        }
        let heard: Vec<Heard> = self.together.live.iter().flat_map(|l| l.rx.try_iter()).collect();
        for h in heard {
            match h {
                Heard::Here { group, keys } => {
                    if keys.iter().any(|k| self.member_name(k).is_none()) {
                        self.accounts.loaded = None;
                    }
                    log::info("Together", format!("Connected | people here: {}", keys.len()));
                    self.together.here.insert(group, keys);
                    self.together.status = Status::Ready;
                }
                Heard::Group(news) => self.group_changed(&news),
                Heard::Lost => {
                    log::warn("Together", "The connection was lost");
                    self.accounts.loaded = None;
                    self.together.here.clear();
                    self.together.status = Status::Connecting;
                }
                Heard::Refused(code) => {
                    log::warn("Together", format!("The server refused the connection | {code}"));
                    self.accounts.loaded = None;
                    self.together.here.clear();
                    self.together.status = Status::Refused(code);
                }
                Heard::Clip { from, secs } => self.clip_with(&from, secs),
                Heard::Ready(_) | Heard::News(_) => {}
            }
        }
        if self.together.to.is_some() && self.accounts.loaded.is_none() {
            self.refresh_account(false);
        }
        let mut told = Vec::new();
        self.together.sent.retain(|rx| match rx.try_recv() {
            Ok(r) => {
                told.push(r);
                false
            }
            Err(e) => e == std::sync::mpsc::TryRecvError::Empty,
        });
        for r in told {
            match &r {
                Ok(n) => log::info("Together", format!("Told friends about a clip | reached: {n}")),
                Err(e) => log::warn("Together", format!("Couldn't tell friends about a clip | {}", e.code)),
            }
            match r {
                Ok(0) => {
                    if self.cfg.together.notify && !std::mem::replace(&mut self.together.said_alone, true) {
                        self.toast(
                            "None of your Clip Together friends are connected, so only you clipped. Settings › Clip Together shows who's missing.",
                            PINK(),
                        );
                    }
                }
                Ok(n) => {
                    self.together.said_alone = false;
                    if self.cfg.together.notify {
                        self.toast(
                            if n == 1 { "Told 1 friend to clip too".into() } else { format!("Told {n} friends to clip too") },
                            BLUE(),
                        );
                    }
                }
                Err(e) if e.code != "slow" => self.toast(format!("Clip Together: {}", e.message), PINK()),
                _ => {}
            }
        }
    }

    fn group_changed(&mut self, news: &Shift) {
        self.accounts.loaded = None;
        if !self.cfg.together.notify {
            return;
        }
        if let Some(name) = &news.joined {
            self.say_who(format!("{} joined your Clip Together group", hide::name(name)), GREEN());
        } else if let Some(name) = &news.left {
            self.say_who(format!("{} left your Clip Together group", hide::name(name)), WHITE());
        }
    }

    pub(super) fn member_name(&self, key: &str) -> Option<&str> {
        let everyone = self.accounts.groups.iter().flat_map(|g| &g.members);
        everyone.into_iter().find(|m| m.key == key).map(|m| m.name.as_str())
    }

    pub(super) fn here_with_me(&self) -> Vec<String> {
        let me = self.accounts.me.as_ref().map_or_default(|m| m.key.as_str());
        let here: std::collections::BTreeSet<&String> = self.together.here.values().flatten().filter(|k| *k != me).collect();
        here.into_iter().cloned().collect()
    }

    fn clip_with(&mut self, from: &str, secs: Option<u32>) {
        let since = self.together.last_save.map(|t| t.elapsed());
        let name = self.member_name(from).unwrap_or("A friend").to_string();
        let who = hide::name(&name);
        if let Some(why) = why_not(&self.cfg.together, from, since, self.in_game()) {
            log::info("Together", format!("A friend saved a clip, this PC didn't | {why}"));
            if why == JUST_CLIPPED && self.cfg.together.notify {
                let ago = since.map_or(0, |s| s.as_secs());
                self.say_who(format!("{who} saved a clip too. You saved yours {ago} s ago, so it isn't saved twice."), WHITE());
            }
            return;
        }
        if !self.rec.is_running() {
            log::info("Together", "A friend saved a clip, this PC didn't | replay buffer off");
            if self.cfg.together.notify && !std::mem::replace(&mut self.together.said_missed, true) {
                let text = format!("{who} saved a clip, but your replay buffer is off, so you don't have your view of it.");
                if self.window_focused {
                    self.toast(text, PINK());
                } else {
                    self.announce("Clip Together", &text, false);
                }
            }
            return;
        }
        log::info("Together", "A friend saved a clip, saving one here too");
        self.together.said_missed = false;
        let secs = secs.filter(|_| self.cfg.together.length == ClipLength::Theirs);
        self.queue_save(secs, Cause::Friend(name));
    }

    pub(super) fn tell_friends(&mut self, secs: u32) {
        let t = &self.cfg.together;
        let Some(client) = self.client().filter(|_| t.enabled && t.send) else { return };
        let (groups, ctx) = (self.my_groups(), self.ctx.clone());
        if groups.is_empty() {
            return;
        }
        let (tx, rx) = channel();
        self.together.sent.push(rx);
        std::thread::spawn(move || {
            let _ = tx.send(client.clip(&groups, secs));
            ctx.request_repaint();
        });
    }

    pub(super) fn page_together(&mut self, ui: &mut egui::Ui) {
        settings::card(ui, "", |ui| {
            ui.label("When you save a clip, your friends' MimiClip saves one too, so you all get your own view of the same moment.");
            if self.account().is_none() {
                ui.add_space(4.0);
                if theme::primary_button(ui, "Sign in to use it", PINK(), true).clicked() {
                    self.settings_page = SettingsPage::Account;
                }
                return;
            }
            theme::switch(ui, &mut self.cfg.together.enabled, "Turn on Clip Together");
            ui.add_space(4.0);
            let (dot, text) = self.together_status();
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.5, dot);
                ui.label(RichText::new(text).color(DIM()));
            });
            let t = &self.cfg.together;
            if t.enabled && t.receive && !self.rec.is_running() && !self.accounts.groups.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(if self.games_only() {
                            "Your replay buffer starts with your next game. Until then, there's nothing to save here when a friend clips."
                        } else {
                            "Your replay buffer is off, so there's nothing to save here when a friend clips."
                        })
                        .color(PINK()),
                    );
                    if theme::mini_button_if(ui, self.engine_ready(), "Start it now").clicked() {
                        self.start_buffer();
                    }
                });
            }
            hint(
                ui,
                "Only who you are, your groups and the clip's length are sent, never video, sound or what you're playing. Clips a friend starts stay on your computer like any other.",
            );
        });
        if self.account().is_none() {
            return;
        }
        self.refresh_account(false);
        settings::card(ui, "Groups", |ui| {
            if let Some(_open) = self.streamer.uncover(ui, "groups", "Your groups and their codes are") {
                self.groups_card(ui);
            }
        });
        settings::card(ui, "How it works for you", |ui| self.together_options(ui));
        settings::card(ui, "Ask for their angle", |ui| {
            let t = &mut self.cfg.together;
            theme::switch(ui, &mut t.ask, "Let me ask friends for their clip of a moment");
            hint(
                ui,
                "Right-click a clip and pick “Ask for their angle…”. Your friends get a message with a button that sends you theirs. What they send opens in “All angles”, next to yours. It works for every friend, also without Clip Together.",
            );
            settings::when(ui, t.ask, |ui| {
                theme::switch(ui, &mut t.show_who, "Show on my clips who was with me, and when an angle is here");
            });
        });
    }

    fn together_status(&self) -> (Color32, String) {
        let t = &self.cfg.together;
        if !t.enabled {
            return (FAINT(), "Off. Turn it on to clip with your friends.".into());
        }
        let held = self.accounts.me.as_ref().is_some_and(|m| m.on_hold().is_some());
        match self.together.status {
            Status::Off if self.accounts.me.is_none() => (PINK(), "Connecting…".into()),
            Status::Off | Status::Refused(403) if held => (RED(), "Your account is on hold. The Community page says why.".into()),
            Status::Off if self.accounts.groups.is_empty() => (FAINT(), "You're not in a group yet.".into()),
            Status::Off if !t.receive => (FAINT(), "Your friends hear about your clips. Theirs don't save one here.".into()),
            Status::Off => (FAINT(), "All of your groups are switched off.".into()),
            Status::Connecting => (PINK(), "Connecting…".into()),
            Status::Ready => {
                let mut here: Vec<String> = self.here_with_me().iter().filter_map(|k| self.member_name(k)).map(str::to_string).collect();
                here.sort_unstable();
                if here.is_empty() {
                    (BLUE(), "Connected. None of your friends are here right now.".into())
                } else if hide::on() {
                    (GREEN(), format!("Connected. {} here with you.", community::some(here.len(), "friend is", "friends are")))
                } else {
                    (GREEN(), format!("Connected. Here with you: {}", here.join(", ")))
                }
            }
            Status::Refused(401) => (RED(), "You're signed out. Sign in again.".into()),
            Status::Refused(_) => (RED(), "The server didn't let you in. MimiClip keeps trying.".into()),
        }
    }

    fn groups_card(&mut self, ui: &mut egui::Ui) {
        if self.accounts.me.is_none() {
            return self.trouble_line(ui);
        }
        let groups = self.accounts.groups.clone();
        let busy = self.accounts.busy();
        if groups.is_empty() {
            hint(ui, "You're not in a group yet. Make one and send your friends its code, or join with a code they send you.");
        }
        let me = self.accounts.me.as_ref().map_or_default(|m| m.key.clone());
        for g in &groups {
            let mut on = !self.cfg.together.paused.contains(&g.id);
            ui.horizontal(|ui| {
                if theme::switch(ui, &mut on, RichText::new(&g.name).font(font_semi(14.0))).on_hover_text("Clip with this group").changed()
                {
                    self.use_group(&g.id, on);
                }
                ui.label(
                    RichText::new(if g.members.len() == 1 { "just you".into() } else { format!("{} people", g.members.len()) })
                        .color(DIM()),
                );
            });
            if !on {
                continue;
            }
            let here = self.together.here.get(&g.id).cloned().unwrap_or_default();
            ui.indent(("group", &g.id), |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Code to join:").color(DIM()));
                    ui.label(RichText::new(&g.code).font(mono(13.0)));
                    if theme::mini_button(ui, "Copy").clicked() {
                        ui.ctx().copy_text(g.code.clone());
                        self.toast("Code copied", GREEN());
                    }
                    self.send_code_button(ui, g);
                    if g.mine && theme::mini_button_if(ui, !busy, "New code").on_hover_text("The old code stops working").clicked() {
                        self.account_do("/v1/groups/code", serde_json::json!({ "id": g.id }), "The group has a new code");
                    }
                });
                if g.members.len() < 2 {
                    hint(ui, "It's only you in here so far. Everyone joins a new group with its code, also friends from a group you left.");
                }
                for m in &g.members {
                    ui.horizontal(|ui| {
                        let connected = here.contains(&m.key);
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.5, if connected { GREEN() } else { FAINT() });
                        ui.label(&m.name).on_hover_text(format!("User ID {}", m.id));
                        if m.owner {
                            ui.label(RichText::new("owner").color(FAINT()));
                        }
                        if m.key == me {
                            return;
                        }
                        if self.together.status == Status::Ready && !connected {
                            ui.label(RichText::new("not connected").color(DIM()));
                        }
                        let muted = self.cfg.together.muted.contains(&m.key);
                        if theme::mini_button(ui, if muted { "Unmute" } else { "Mute" })
                            .on_hover_text("Muted friends can't start clips on your computer")
                            .clicked()
                        {
                            self.cfg.together.muted.retain(|x| *x != m.key);
                            if !muted {
                                self.cfg.together.muted.push(m.key.clone());
                            }
                        }
                        if g.mine && theme::mini_button_if(ui, !busy, "Remove").clicked() {
                            self.account_do(
                                "/v1/groups/remove",
                                serde_json::json!({ "id": g.id, "key": m.key }),
                                "Removed. The group has a new code.",
                            );
                        }
                    });
                }
                if self.together.status == Status::Ready && g.members.iter().any(|m| !here.contains(&m.key)) {
                    hint(ui, "Somebody isn't connected? They need MimiClip open, with Clip Together and this group switched on.");
                }
                if theme::mini_button_if(ui, !busy, "Leave group").clicked() {
                    self.accounts.groups.retain(|x| x.id != g.id);
                    self.account_do("/v1/groups/leave", serde_json::json!({ "id": g.id }), "You left the group");
                }
            });
        }
        ui.add_space(6.0);
        let row = |ui: &mut egui::Ui, label: &str, text: &mut String, hint: &str, button: &str| {
            ui.horizontal(|ui| {
                let left = ui.cursor().left();
                ui.label(label);
                ui.add_space((left + 110.0 - ui.cursor().left()).max(0.0));
                ui.add_sized([230.0, 28.0], egui::TextEdit::singleline(text).hint_text(hint).char_limit(40));
                let ready = !busy && !text.trim().is_empty();
                (theme::ghost_button_if(ui, ready, button).clicked() && ready).then(|| std::mem::take(text))
            })
            .inner
        };
        if let Some(code) = row(ui, "Join a group", &mut self.together.join_code, "ABCD-EFGH-JKLM-NPQR", "Join") {
            self.account_do("/v1/groups/join", serde_json::json!({ "code": code }), "You're in");
        }
        if let Some(name) = row(ui, "Make a group", &mut self.together.group_name, "Squad", "Make") {
            self.account_do("/v1/groups", serde_json::json!({ "name": name }), "Group made. Send your friends the code");
        }
        self.trouble_line(ui);
    }

    fn send_code_button(&mut self, ui: &mut egui::Ui, g: &Group) {
        if !self.community_on() {
            return;
        }
        let r = theme::mini_button(ui, "Send to a friend")
            .on_hover_text("A friend or a group chat gets a message with the code and a button to join");
        let mut to = None;
        egui::Popup::menu(&r).show(|ui| {
            let mut left = self.friends();
            left.retain(|f| g.members.iter().all(|m| m.key != f.key));
            left.splice(..0, self.group_cards());
            if left.is_empty() {
                ui.label(RichText::new("No friends left to ask").color(DIM()));
            }
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for f in left {
                    if ui.button(f.shown()).clicked() {
                        to = Some(f);
                    }
                }
            });
        });
        if let Some(friend) = to {
            self.send_group_code(friend, &g.name, &g.code);
        }
    }

    fn together_options(&mut self, ui: &mut egui::Ui) {
        let t = &mut self.cfg.together;
        theme::switch(ui, &mut t.send, "Tell my friends when I save a clip");
        theme::switch(ui, &mut t.receive, "Save a clip when a friend does");
        settings::when(ui, t.receive, |ui| {
            theme::switch(ui, &mut t.only_in_game, "Only while I'm in a game");
            theme::rows(ui, "together", |ui| {
                ui.label("Clip length");
                let label = |l: ClipLength| match l {
                    ClipLength::Theirs => "Same as theirs, up to my replay length",
                    ClipLength::Mine => "My replay length",
                };
                egui::ComboBox::from_id_salt("together-length").width(290.0).selected_text(label(t.length)).show_ui(ui, |ui| {
                    for l in [ClipLength::Theirs, ClipLength::Mine] {
                        ui.selectable_value(&mut t.length, l, label(l));
                    }
                });
                ui.end_row();
                ui.label("Skip if I just clipped");
                ui.add(egui::Slider::new(&mut t.cooldown, 0..=120).suffix(" s ago"));
                ui.end_row();
                ui.label("Put them in the folder");
                ui.add(egui::TextEdit::singleline(&mut t.folder).hint_text("none").char_limit(40).desired_width(200.0));
                ui.end_row();
            });
            theme::switch(ui, &mut t.auto_post, "Let these clips post to Discord by themselves too, if that's on");
        });
        theme::switch(ui, &mut t.notify, "Tell me when friends join in");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friends_only_start_clips_when_allowed() {
        let on = config::TogetherSettings { enabled: true, muted: vec!["ben".into()], cooldown: 10, ..Default::default() };
        let long = Some(Duration::from_secs(60));
        assert_eq!((why_not(&on, "anna", None, false), why_not(&on, "anna", long, false)), (None, None));
        assert_eq!(why_not(&on, "ben", long, true), Some("muted"));
        assert_eq!(why_not(&on, "anna", Some(Duration::from_secs(3)), true), Some(JUST_CLIPPED));
        assert!(why_not(&config::TogetherSettings { only_in_game: true, ..on.clone() }, "anna", None, false).is_some());
        assert!(why_not(&config::TogetherSettings { receive: false, ..on }, "anna", None, true).is_some());
        assert!(why_not(&config::TogetherSettings::default(), "anna", None, true).is_some(), "off unless turned on");
    }
}
