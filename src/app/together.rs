use super::settings::hint;
use super::*;
use crate::account::{Client, Heard, Live, Trouble, valid_group};
use crate::config::ClipLength;

#[derive(Clone, PartialEq, Eq, Default)]
enum Status {
    #[default]
    Off,
    Connecting,
    Here(Vec<String>),
    Refused(u16),
    Unsupported,
}

#[derive(Default)]
pub(super) struct TogetherState {
    live: Option<Live>,
    to: Option<(Client, String)>,
    status: Status,
    pub(super) last_save: Option<Instant>,
    sent: Vec<Receiver<Result<u32, Trouble>>>,
    group_name: String,
    join_code: String,
}

pub(super) fn wanted(t: &config::TogetherSettings, from: &str, since_save: Option<Duration>, in_game: bool) -> bool {
    t.enabled
        && t.receive
        && !t.muted.iter().any(|m| m.eq_ignore_ascii_case(from))
        && since_save.is_none_or(|s| s >= Duration::from_secs(u64::from(t.cooldown)))
        && (in_game || !t.only_in_game)
}

impl App {
    pub(super) fn poll_together(&mut self) {
        let t = &self.cfg.together;
        let to = self.client().filter(|_| t.enabled && t.receive && valid_group(&t.group)).map(|c| (c, t.group.clone()));
        if self.together.to != to {
            self.together.live = to.clone().map(|(client, group)| {
                let ctx = self.ctx.clone();
                Live::start(client, group, move || ctx.request_repaint())
            });
            self.together.status = if to.is_some() { Status::Connecting } else { Status::Off };
            self.together.to = to;
        }
        let heard: Vec<Heard> = self.together.live.iter().flat_map(|l| l.rx.try_iter()).collect();
        for h in heard {
            match h {
                Heard::Here(names) => self.together.status = Status::Here(names),
                Heard::Lost => self.together.status = Status::Connecting,
                Heard::Refused(code) => self.together.status = Status::Refused(code),
                Heard::Unsupported => self.together.status = Status::Unsupported,
                Heard::Clip { from, secs } => self.clip_with(from, secs),
            }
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
            match r {
                Ok(n) if n > 0 && self.cfg.together.notify => {
                    self.toast(if n == 1 { "1 friend is clipping too".into() } else { format!("{n} friends are clipping too") }, BLUE());
                }
                Err(e) if e.code != "slow" => self.toast(format!("Clip Together: {}", e.message), PINK()),
                _ => {}
            }
        }
    }

    fn clip_with(&mut self, from: String, secs: Option<u32>) {
        let since = self.together.last_save.map(|t| t.elapsed());
        let in_game = self.games.playing.load(std::sync::atomic::Ordering::Relaxed) != 0;
        if !self.rec.is_running() || !wanted(&self.cfg.together, &from, since, in_game) {
            return;
        }
        let secs = secs.filter(|_| self.cfg.together.length == ClipLength::Theirs);
        self.queue_save(secs, Cause::Friend(from));
    }

    pub(super) fn tell_friends(&mut self, secs: u32) {
        let t = &self.cfg.together;
        let Some(client) = self.client().filter(|_| t.enabled && t.send && valid_group(&t.group)) else { return };
        let (group, ctx) = (t.group.clone(), self.ctx.clone());
        let (tx, rx) = channel();
        self.together.sent.push(rx);
        std::thread::spawn(move || {
            let _ = tx.send(client.clip(&group, secs));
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
            let (dot, text) = match &self.together.status {
                Status::Off => (FAINT(), "Not connected".to_string()),
                Status::Connecting => (PINK(), "Connecting…".into()),
                Status::Here(names) => (GREEN(), format!("Connected. Here now: {}", names.join(", "))),
                Status::Refused(401) => (RED(), "You're signed out. Sign in again.".into()),
                Status::Refused(_) => (RED(), "You're not in that group any more.".into()),
                Status::Unsupported => (RED(), "This computer's curl is too old for this. Update your system.".into()),
            };
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.5, dot);
                ui.label(RichText::new(text).color(DIM()));
            });
            hint(
                ui,
                "Only your username, the group and the clip's length are sent, never video, sound or what you're playing. Clips a friend starts stay on your computer like any other.",
            );
        });
        if self.account().is_none() {
            return;
        }
        self.refresh_account(false);
        settings::card(ui, "Groups", |ui| self.groups_card(ui));
        settings::card(ui, "How it works for you", |ui| self.together_options(ui));
    }

    fn groups_card(&mut self, ui: &mut egui::Ui) {
        let groups = self.accounts.groups.clone();
        let busy = self.accounts.busy();
        if groups.is_empty() && !busy {
            hint(ui, "You're not in a group yet. Make one and send your friends its code, or join with a code they send you.");
        }
        for g in &groups {
            ui.horizontal(|ui| {
                if ui.radio(self.cfg.together.group == g.id, RichText::new(&g.name).font(font_semi(14.0))).clicked() {
                    self.cfg.together.group = g.id.clone();
                }
                ui.label(
                    RichText::new(if g.members.len() == 1 { "just you".into() } else { format!("{} people", g.members.len()) })
                        .color(DIM()),
                );
            });
            if self.cfg.together.group != g.id {
                continue;
            }
            ui.indent(("group", &g.id), |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Code to join:").color(DIM()));
                    ui.label(RichText::new(&g.code).font(mono(13.0)));
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(g.code.clone());
                        self.toast("Code copied", GREEN());
                    }
                    if g.mine
                        && ui
                            .add_enabled(!busy, egui::Button::new("New code").small())
                            .on_hover_text("The old code stops working")
                            .clicked()
                    {
                        self.account_do("/v1/groups/code", serde_json::json!({ "id": g.id }), "The group has a new code");
                    }
                });
                let me = self.account().map_or_default(|a| a.name.clone());
                for m in &g.members {
                    ui.horizontal(|ui| {
                        let here = matches!(&self.together.status, Status::Here(n) if n.contains(&m.name));
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.5, if here { GREEN() } else { FAINT() });
                        ui.label(&m.name);
                        if m.owner {
                            ui.label(RichText::new("owner").color(FAINT()));
                        }
                        if m.name == me {
                            return;
                        }
                        let muted = self.cfg.together.muted.iter().any(|x| x.eq_ignore_ascii_case(&m.name));
                        if ui
                            .small_button(if muted { "Unmute" } else { "Mute" })
                            .on_hover_text("Muted friends can't start clips on your computer")
                            .clicked()
                        {
                            self.cfg.together.muted.retain(|x| !x.eq_ignore_ascii_case(&m.name));
                            if !muted {
                                self.cfg.together.muted.push(m.name.clone());
                            }
                        }
                        if g.mine && ui.add_enabled(!busy, egui::Button::new("Remove").small()).clicked() {
                            self.account_do(
                                "/v1/groups/remove",
                                serde_json::json!({ "id": g.id, "name": m.name }),
                                "Removed. The group has a new code.",
                            );
                        }
                    });
                }
                if ui.add_enabled(!busy, egui::Button::new("Leave group").small()).clicked() {
                    self.cfg.together.group.clear();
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
                (ui.add_enabled(ready, egui::Button::new(button)).clicked() && ready).then(|| std::mem::take(text))
            })
            .inner
        };
        if let Some(code) = row(ui, "Join a group", &mut self.together.join_code, "ABCD-EFGH-JKLM-NPQR", "Join") {
            self.account_do("/v1/groups/join", serde_json::json!({ "code": code }), "You're in");
        }
        if let Some(name) = row(ui, "Make a group", &mut self.together.group_name, "Squad", "Make") {
            self.account_do("/v1/groups", serde_json::json!({ "name": name }), "Group made. Send your friends the code.");
        }
        self.trouble_line(ui);
    }

    fn together_options(&mut self, ui: &mut egui::Ui) {
        let t = &mut self.cfg.together;
        theme::switch(ui, &mut t.send, "Tell my friends when I save a clip");
        theme::switch(ui, &mut t.receive, "Save a clip when a friend does");
        settings::when(ui, t.receive, |ui| {
            theme::switch(ui, &mut t.only_in_game, "Only while I'm in a game");
            egui::Grid::new("together").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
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
        let on = config::TogetherSettings { enabled: true, muted: vec!["Ben".into()], cooldown: 10, ..Default::default() };
        let long = Some(Duration::from_secs(60));
        assert!(wanted(&on, "anna", None, false) && wanted(&on, "anna", long, false));
        assert!(!wanted(&on, "ben", long, true), "muted");
        assert!(!wanted(&on, "anna", Some(Duration::from_secs(3)), true), "just clipped");
        assert!(!wanted(&config::TogetherSettings { only_in_game: true, ..on.clone() }, "anna", None, false));
        assert!(!wanted(&config::TogetherSettings { receive: false, ..on }, "anna", None, true));
        assert!(!wanted(&config::TogetherSettings::default(), "anna", None, true), "off unless turned on");
    }
}
