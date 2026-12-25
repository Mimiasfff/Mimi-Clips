use super::look::{self, Look};
use super::*;
use crate::social::{Group, Member};

const MOST: usize = 20;

#[derive(Default)]
pub(super) struct Making {
    name: String,
    picked: Vec<String>,
}

#[derive(Default)]
pub(super) struct Panel {
    key: String,
    name: Option<String>,
    adding: Option<Vec<String>>,
    leaving: Option<bool>,
}

enum Do {
    Person(String),
    Picture(bool),
    Change(Json),
    Add,
    Remove(Card),
    TakeBack(String),
    HandOver(Card),
    Mute(bool),
    Leave(bool),
}

pub(in crate::app) fn some(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub(super) fn listed(mut names: Vec<String>) -> String {
    match names.pop() {
        Some(last) if !names.is_empty() => format!("{} and {last}", names.join(", ")),
        last => last.unwrap_or_default(),
    }
}

fn who_is_in(people: &[Member]) -> String {
    let friends: Vec<&Member> = people.iter().filter(|p| p.friend).collect();
    let mut names: Vec<String> = friends.iter().take(3).map(|p| p.card.shown().to_string()).collect();
    if friends.len() > 3 {
        names.push(some(friends.len() - 3, "more friend", "more friends"));
    }
    if friends.len() < people.len() {
        names.push(some(people.len() - friends.len(), "person you're not friends with", "people you're not friends with"));
    }
    listed(names)
}

fn tick_row(ui: &mut egui::Ui, pics: &mut Pictures, card: &Card, on: bool, look: &Look) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, card.shown()));
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let back = if on || resp.contains_pointer() { BG3() } else { BG2() };
    ui.painter().rect_filled(rect, theme::corner(R_MD), back);
    look::paint_face(ui, pics, card, Pos2::new(rect.left() + 26.0, rect.center().y), 14.0, look, None);
    look::paint_name(ui, card, Pos2::new(rect.left() + 52.0, rect.center().y), 14.0, rect.width() - 100.0, look, back);
    let (p, c) = (ui.painter(), Pos2::new(rect.right() - 24.0, rect.center().y));
    if on {
        p.circle_filled(c, 10.0, PINK());
        let at = |x: f32, y: f32| c + Vec2::new(x, y);
        p.line(vec![at(-4.5, 0.2), at(-1.2, 3.5), at(4.8, -3.2)], Stroke::new(2.2, BG0()));
    } else {
        p.circle_stroke(c, 9.0, Stroke::new(1.6, FAINT()));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub(super) fn ticks(ui: &mut egui::Ui, pics: &mut Pictures, friends: &[Card], picked: &mut Vec<String>, most: usize, look: &Look) {
    egui::ScrollArea::vertical().id_salt("ticks").max_height(230.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        for f in friends {
            let on = picked.contains(&f.key);
            if tick_row(ui, pics, f, on, look) {
                if on {
                    picked.retain(|k| *k != f.key);
                } else if picked.len() < most {
                    picked.push(f.key.clone());
                }
            }
        }
    });
}

impl App {
    pub(in crate::app) fn group_cards(&mut self) -> Vec<Card> {
        if self.community.chats.is_none() && self.community.stale("chats", 120) {
            self.load_chats();
        }
        self.community.chats.iter().flatten().filter(|c| c.is_group()).map(|c| c.with.clone()).collect()
    }

    pub(super) fn chat_group_changed(&mut self, key: &str) {
        self.load_chats();
        if self.community.talk.as_ref().is_some_and(|t| t.with.key == key) {
            self.load_talk(None);
        }
    }

    pub(super) fn invite_came(&mut self, name: &str, by: &str) {
        self.community.waiting.group_asks += 1;
        if self.community.chats.is_some() {
            self.load_chats();
        }
        let text = format!("{} invited you to {}", hide::name(by), if hide::on() { "a group" } else { name });
        self.say_who(text.clone(), BLUE());
        self.pop_up(self.cfg.account.notify_requests && !self.window_focused, "Group invite", &text);
    }

    fn close_group(&mut self, key: &str) {
        self.community.talk.take_if(|t| t.with.key == key);
        self.community.panel.take_if(|p| p.key == key);
        self.community.outbox.along.remove(key);
        if let Some(all) = &mut self.community.chats {
            all.retain(|c| c.with.key != key);
        }
    }

    pub(super) fn group_is_gone(&mut self, what: &'static str, why: String) {
        if what == "/v1/chat/send" {
            self.sending_failed();
        }
        let open = self.community.talk.as_ref().filter(|t| t.group.is_some()).map(|t| t.with.key.clone());
        if let Some(key) = open {
            self.close_group(&key);
        }
        self.load_chats();
        self.toast(why, WHITE());
    }

    fn answer_invite(&mut self, card: Card, join: bool) {
        let body = json!({ "key": card.key, "join": join });
        self.tell_server("/v1/chat/group/answer", &card.key.clone(), body, move |app| {
            app.community.asks.retain(|a| a.with.key != card.key);
            app.community.waiting.group_asks = app.community.asks.len() as u32;
            app.load_chats();
            if join {
                app.start_talk(card, true);
            }
        });
    }

    pub(super) fn invites(&mut self, ui: &mut egui::Ui, look: &Look) {
        let (mut answer, mut person) = (None, None);
        let free = !self.community.working("/v1/chat/group/answer");
        let Community { asks, pics, .. } = &mut self.community;
        for a in asks.iter() {
            egui::Frame::new().fill(BG1()).stroke(Stroke::new(1.0, PINK())).corner_radius(theme::corner(R_MD)).inner_margin(10).show(
                ui,
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        look::face(ui, pics, &a.with, 14.0, look, None);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(egui::Label::new(RichText::new(a.with.shown()).font(font_semi(14.0)).color(WHITE())).truncate());
                            let by = format!("{} invited you", a.by.shown());
                            ui.add(egui::Label::new(RichText::new(by).font(font(12.0)).color(DIM())).truncate());
                        });
                    });
                    note(ui, &format!("In it: {}.", who_is_in(&a.people)));
                    ui.add_enabled_ui(free, |ui| {
                        ui.horizontal(|ui| {
                            if theme::primary_button(ui, "Join", GREEN(), true).clicked() {
                                answer = Some((a.with.clone(), true));
                            }
                            if theme::ghost_button(ui, "No thanks").clicked() {
                                answer = Some((a.with.clone(), false));
                            }
                            theme::menu(ui, "•••", "Invite options", |ui| {
                                for m in &a.people {
                                    if ui.button(format!("See {}'s profile", m.card.shown())).clicked() {
                                        person = Some(m.card.key.clone());
                                    }
                                }
                            });
                        });
                    });
                },
            );
            ui.add_space(6.0);
        }
        if let Some((card, join)) = answer {
            self.answer_invite(card, join);
        }
        if let Some(key) = person {
            self.open_person(&key);
        }
    }

    pub(super) fn new_group_button(&mut self, ui: &mut egui::Ui) {
        if self.community.has_groups && theme::ghost_button(ui, "New group").on_hover_text("A chat with several friends").clicked() {
            self.community.making = Some(Making::default());
        }
    }

    fn how_it_went(&mut self, v: &Json) {
        let n = |what: &str| v[what].as_u64().unwrap_or_default() as usize;
        let mut done = Vec::new();
        if n("added") > 0 {
            done.push(format!("added {}", some(n("added"), "friend", "friends")));
        }
        if n("asked") > 0 {
            done.push(format!("asked {}", some(n("asked"), "friend", "friends")));
        }
        let mut done = listed(done);
        if let Some(first) = done.get_mut(..1) {
            first.make_ascii_uppercase();
            self.toast(done, GREEN());
        }
        for why in v["said"].as_array().into_iter().flatten().filter_map(Json::as_str) {
            self.toast(why.to_string(), PINK());
        }
    }

    pub(super) fn new_group_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.community.making.take() else { return };
        let friends = self.friends();
        let look = self.look();
        let busy = self.community.working("/v1/chat/group");
        let (mut make, mut close) = (false, false);
        let shown = theme::dialog(ctx, "new-group", 420.0, |ui| {
            ui.label(RichText::new("New group").font(font_bold(18.0)).color(WHITE()));
            ui.add_space(4.0);
            ui.add(egui::TextEdit::singleline(&mut m.name).hint_text("What's it called?").char_limit(40).desired_width(f32::INFINITY));
            ui.add_space(6.0);
            if friends.is_empty() {
                note(ui, "You don't have any friends on here yet. You can add them to the group later.");
            } else {
                ui.label(RichText::new("Who's in it?").color(DIM()));
                ticks(ui, &mut self.community.pics, &friends, &mut m.picked, MOST - 1, &look);
                note(ui, "Your friends are asked first, unless they've let friends add them without asking.");
            }
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                make = theme::primary_button(ui, "Make the group", PINK(), !busy && !m.name.trim().is_empty()).clicked();
                close = theme::ghost_button(ui, "Cancel").clicked();
                if busy {
                    ui.spinner();
                }
            });
        });
        if make {
            let name = m.name.trim().to_string();
            let body = json!({ "name": name, "people": m.picked });
            self.ask(
                "/v1/chat/group",
                "",
                move |c| c.act("/v1/chat/group", body),
                move |app, v| {
                    app.community.making = None;
                    app.how_it_went(&v);
                    app.load_chats();
                    if let Some(key) = v["key"].as_str() {
                        app.start_talk(Card { key: key.into(), name, ..Default::default() }.dressed(), true);
                    }
                },
            );
        }
        if !close && !shown.should_close() {
            self.community.making = Some(m);
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_new_group(&mut self, name: &str) -> bool {
        let picked = self.friends().iter().take(2).map(|f| f.key.clone()).collect();
        self.community.making = Some(Making { name: name.into(), picked });
        self.community.circle.is_some()
    }

    pub(super) fn open_panel(&mut self, card: Card, leave: bool) {
        let key = card.key.clone();
        self.start_talk(card, true);
        self.community.panel = Some(Panel { key, leaving: leave.then_some(false), ..Default::default() });
    }

    pub(super) fn group_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.community.panel.take() else { return };
        let Some(group) = self.community.talk.as_ref().filter(|t| t.with.key == p.key).and_then(|t| t.group.clone()) else { return };
        let me = self.accounts.me.as_ref().map(|m| m.key.clone()).unwrap_or_default();
        let mut act = None;
        let mut close = false;
        let shown = theme::dialog(ctx, "group", 460.0, |ui| {
            if group.people.is_empty() {
                close = !self.list_line(ui, "history", true) && theme::ghost_button(ui, "Close").clicked();
            } else if let Some(wipe) = &mut p.leaving {
                close = leave_page(ui, &group, group.owner == me, wipe, &mut act);
            } else {
                close = self.group_page(ui, &group, &me, &mut p, &mut act);
            }
        });
        let c = &self.community;
        let covered = c.person.is_some() || c.confirm.is_some() || c.edit.cropping() || c.report.is_some();
        if !close && (covered || !shown.should_close()) {
            self.community.panel = Some(p);
        }
        if let Some(act) = act {
            self.do_group(act, &group);
        }
    }

    fn group_page(&mut self, ui: &mut egui::Ui, g: &Group, me: &str, p: &mut Panel, act: &mut Option<Do>) -> bool {
        let look = self.look();
        let boss = g.owner == me;
        let may = boss || g.shared;
        ui.horizontal(|ui| {
            look::face(ui, &mut self.community.pics, &g.card(), 26.0, &look, None);
            ui.vertical(|ui| {
                if !may {
                    ui.add_space(10.0);
                    ui.label(RichText::new(&g.name).font(font_bold(18.0)).color(WHITE()));
                    return;
                }
                let name = p.name.get_or_insert_with(|| g.name.clone());
                ui.add(egui::TextEdit::singleline(name).hint_text("The group's name").char_limit(40).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    if theme::mini_button_if(ui, !name.trim().is_empty() && name.trim() != g.name, "Save name").clicked() {
                        *act = Some(Do::Change(json!({ "name": name.trim() })));
                    }
                    if theme::mini_button(ui, "Change picture").clicked() {
                        *act = Some(Do::Picture(true));
                    }
                    if g.avatar.is_some() && theme::mini_button(ui, "Remove picture").clicked() {
                        *act = Some(Do::Picture(false));
                    }
                });
            });
        });
        ui.add_space(8.0);
        ui.label(RichText::new(some(g.people.len(), "person", "people")).font(font_bold(12.0)).color(DIM()));
        ui.spacing_mut().item_spacing.y = 5.0;
        for card in &g.people {
            let known = !card.state.is_empty();
            let clicked = people::row(ui, &mut self.community.pics, card, &look, known, |ui| {
                if card.key == g.owner {
                    theme::pill(ui, "Owner", BG0(), PINK());
                } else if boss {
                    theme::menu(ui, "•••", &format!("Options for {}", card.shown()), |ui| {
                        if ui.button("Make them the owner").clicked() {
                            *act = Some(Do::HandOver(card.clone()));
                        }
                        if ui.button("Remove from the group").clicked() {
                            *act = Some(Do::Remove(card.clone()));
                        }
                    });
                }
            });
            if clicked && act.is_none() {
                *act = Some(Do::Person(card.key.clone()));
            }
        }
        for a in &g.asked {
            people::row(ui, &mut self.community.pics, &a.card, &look, false, |ui| {
                if (boss || a.mine) && theme::ghost_button(ui, "Take back").clicked() {
                    *act = Some(Do::TakeBack(a.card.key.clone()));
                }
                ui.label(RichText::new("Asked").font(font(12.0)).color(DIM()));
            });
        }
        let room = MOST.saturating_sub(g.people.len() + g.asked.len());
        if may && room > 0 {
            self.add_friends(ui, g, room, p, act);
        }
        ui.add_space(8.0);
        if boss {
            let (mut shared, mut older) = (g.shared, g.older);
            if theme::switch(ui, &mut shared, "Everyone can add friends and change the name and picture").changed() {
                *act = Some(Do::Change(json!({ "shared": shared })));
            }
            if theme::switch(ui, &mut older, "New people can read what was written before they came").changed() {
                *act = Some(Do::Change(json!({ "older": older })));
            }
        }
        let mut muted = self.community.chats.iter().flatten().any(|c| c.with.key == g.key && c.muted);
        if theme::switch(ui, &mut muted, "Mute this group").on_hover_text("Muted chats don't pop up or count").changed() {
            *act = Some(Do::Mute(muted));
        }
        ui.add_space(8.0);
        let mut close = false;
        theme::button_row(ui, |ui| {
            close = theme::ghost_button(ui, "Done").clicked();
            if theme::ghost_button(ui, "Leave group").clicked() {
                p.leaving = Some(false);
            }
        });
        close
    }

    fn add_friends(&mut self, ui: &mut egui::Ui, g: &Group, room: usize, p: &mut Panel, act: &mut Option<Do>) {
        let Some(picked) = &mut p.adding else {
            if theme::ghost_button(ui, "Add friends").clicked() {
                p.adding = Some(Vec::new());
            }
            return;
        };
        let look = self.look();
        let mut left = self.friends();
        left.retain(|f| g.people.iter().chain(g.asked.iter().map(|a| &a.card)).all(|c| c.key != f.key));
        if left.is_empty() {
            note(ui, "All your friends are in here already.");
            return;
        }
        ticks(ui, &mut self.community.pics, &left, picked, room, &look);
        let ready = !picked.is_empty() && !self.community.working("/v1/chat/group/invite");
        ui.horizontal(|ui| {
            if theme::ghost_button_if(ui, ready, "Add them").clicked() {
                *act = Some(Do::Add);
            }
            if theme::ghost_button(ui, "Cancel").clicked() {
                p.adding = None;
            }
        });
    }

    fn do_group(&mut self, act: Do, g: &Group) {
        let key = g.key.clone();
        match act {
            Do::Person(who) => self.open_person(&who),
            Do::Picture(true) => self.choose_picture(me::Whose::Group(key)),
            Do::Picture(false) => self.send_picture(me::Whose::Group(key), None),
            Do::Mute(on) => self.mute_chat(key, on),
            Do::Change(mut body) => {
                if let Some(g) = self.community.talk.as_mut().and_then(|t| t.group.as_mut()) {
                    g.shared = body["shared"].as_bool().unwrap_or(g.shared);
                    g.older = body["older"].as_bool().unwrap_or(g.older);
                }
                body["key"] = key.clone().into();
                self.tell_server("/v1/chat/group/edit", &body.to_string(), body, move |app| app.chat_group_changed(&key));
            }
            Do::Add => {
                let picked = self.community.panel.as_mut().and_then(|p| p.adding.take()).unwrap_or_default();
                let body = json!({ "key": key, "people": picked });
                self.ask(
                    "/v1/chat/group/invite",
                    "",
                    move |c| c.act("/v1/chat/group/invite", body),
                    move |app, v| {
                        app.how_it_went(&v);
                        app.chat_group_changed(&key);
                    },
                );
            }
            Do::TakeBack(who) => {
                let body = json!({ "key": key, "person": who });
                self.tell_server("/v1/chat/group/remove", &who, body, move |app| app.chat_group_changed(&key));
            }
            Do::Remove(card) => {
                let title = format!("Remove {} from the group?", card.shown());
                self.sure(title, "They won't get its messages any more. What they wrote stays.", "Remove", move |app| {
                    let body = json!({ "key": key, "person": card.key });
                    app.tell_server("/v1/chat/group/remove", &card.key.clone(), body, move |app| app.chat_group_changed(&key));
                });
            }
            Do::HandOver(card) => {
                let title = format!("Make {} the owner?", card.shown());
                self.sure(title, "They decide about the group from then on, and you can't take it back.", "Hand it over", move |app| {
                    let body = json!({ "key": key, "person": card.key });
                    app.tell_server("/v1/chat/group/owner", &card.key.clone(), body, move |app| app.chat_group_changed(&key));
                });
            }
            Do::Leave(wipe) => {
                let name = g.name.clone();
                self.tell_server("/v1/chat/group/leave", &key.clone(), json!({ "key": key, "wipe": wipe }), move |app| {
                    app.close_group(&key);
                    app.load_chats();
                    app.toast(format!("You left {}", if hide::on() { "the group" } else { &name }), WHITE());
                });
            }
        }
    }
}

fn leave_page(ui: &mut egui::Ui, g: &Group, boss: bool, wipe: &mut bool, act: &mut Option<Do>) -> bool {
    ui.label(RichText::new(format!("Leave {}?", g.name)).font(font_bold(17.0)).color(WHITE()));
    if g.people.len() > 1 {
        ui.label(RichText::new("You won't get its messages any more. A friend who's in it can invite you again.").color(DIM()));
        if boss {
            ui.label(RichText::new("Whoever has been in it longest looks after it then.").color(DIM()));
        }
        theme::switch(ui, wipe, "Also delete everything I sent here");
    } else {
        ui.label(RichText::new("You're the only one in it, so everything in it is deleted.").color(DIM()));
    }
    ui.add_space(8.0);
    let mut stay = false;
    theme::button_row(ui, |ui| {
        if theme::primary_button(ui, "Leave", RED(), true).clicked() {
            *act = Some(Do::Leave(*wipe));
            stay = true;
        }
        stay |= theme::ghost_button(ui, "Stay").clicked();
    });
    stay
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str, friend: bool) -> Member {
        Member { card: Card { name: name.into(), ..Default::default() }, friend, mine: false }
    }

    #[test]
    fn an_invite_says_who_is_in_it() {
        let all = [member("Anna", true), member("x", false), member("Ben", true), member("y", false)];
        assert_eq!(who_is_in(&all[..1]), "Anna");
        assert_eq!(who_is_in(&all[..2]), "Anna and 1 person you're not friends with");
        assert_eq!(who_is_in(&all), "Anna, Ben and 2 people you're not friends with");
        let many: Vec<Member> = ["a", "b", "c", "d", "e"].map(|n| member(n, true)).to_vec();
        assert_eq!(who_is_in(&many), "a, b, c and 2 more friends");
        assert_eq!(who_is_in(&[]), "");
    }
}
