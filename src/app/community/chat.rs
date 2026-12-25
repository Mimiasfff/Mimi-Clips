use super::along::{Attach, TILE};
use super::look::{self, Look};
use super::moment::Reply as Angle;
use super::*;
use crate::social::pictures::{Size, decode};
use crate::social::{Attached, Chats, Group, History, Message};

const JOIN_SECS: i64 = 7 * 60;
const NEARBY: f32 = 600.0;

#[derive(Default)]
pub(super) struct Talk {
    pub with: Card,
    pub group: Option<Group>,
    pub seen: i64,
    messages: Vec<Message>,
    more: bool,
    wall: Option<String>,
    loaded: bool,
    editing: Option<(i64, String)>,
    told: i64,
    grew: Option<f32>,
    jump: Option<f32>,
    width: f32,
    heights: HashMap<i64, f32>,
}

impl Talk {
    pub fn cards(&mut self) -> impl Iterator<Item = &mut Card> {
        std::iter::once(&mut self.with).chain(self.group.iter_mut().flat_map(|g| g.people.iter_mut()))
    }

    fn put(&mut self, m: Message) {
        self.heights.clear();
        match self.messages.binary_search_by_key(&m.n, |x| x.n) {
            Ok(i) => self.messages[i] = m,
            Err(i) => self.messages.insert(i, m),
        }
    }

    fn take_out(&mut self, n: i64) {
        self.heights.clear();
        self.messages.retain(|m| m.n != n);
        self.editing.take_if(|(m, _)| *m == n);
    }

    fn newest(&mut self, mut page: History, known: i64) {
        self.heights.clear();
        if let Some(g) = page.group.take() {
            self.with = g.card();
            self.group = Some(g);
        }
        page.messages.sort_by_key(|m| m.n);
        let first = page.messages.first().map_or(i64::MAX, |m| m.n);
        let last = page.messages.last().map_or(known, |m| m.n.max(known));
        let mut all: Vec<Message> = std::mem::take(&mut self.messages);
        let came_since = all.split_off(all.partition_point(|m| m.n <= last));
        let joins = !page.more || all.last().is_some_and(|m| m.n >= first);
        if joins {
            all.retain(|m| m.n < first);
        } else {
            all.clear();
        }
        self.more = if all.is_empty() { page.more } else { self.more };
        all.extend(page.messages);
        all.extend(came_since);
        self.messages = all;
        self.wall = page.wall;
        self.seen = self.seen.max(page.seen);
        self.loaded = true;
    }

    fn older(&mut self, mut page: History) {
        self.heights.clear();
        page.messages.sort_by_key(|m| m.n);
        let first = self.messages.first().map_or(i64::MAX, |m| m.n);
        page.messages.retain(|m| m.n < first);
        page.messages.append(&mut self.messages);
        if let (Some(now), Some(then)) = (&mut self.group, page.group) {
            now.left.extend(then.left);
        }
        self.messages = page.messages;
        self.more = page.more;
    }
}

#[derive(Default)]
pub(super) struct Outbox {
    waiting: std::collections::VecDeque<(String, String, Option<String>)>,
    drafts: HashMap<String, String>,
    pub along: HashMap<String, Vec<Attach>>,
    pub from: Option<PathBuf>,
}

impl Outbox {
    fn take_back(&mut self) -> Option<(String, String)> {
        let to = self.waiting.front()?.0.clone();
        let mut texts = Vec::new();
        self.waiting.retain_mut(|(who, text, _)| {
            let other = *who != to;
            if !other && !text.is_empty() {
                texts.push(std::mem::take(text));
            }
            other
        });
        Some((to, texts.join("\n")))
    }
}

#[derive(Clone, Copy)]
struct Row {
    joined: bool,
    mine: bool,
    editing: bool,
    boss: bool,
    answered: bool,
}

enum Do {
    Copy(String),
    CopyPicture(String),
    Edit(i64, String),
    Delete(i64),
    Report(i64),
    Post(String),
    File(Box<Message>),
    Person(String),
    Follow(String),
    Together(String),
    Mute(String, bool),
    Hide(String),
    Panel(Box<Card>, bool),
    Act(people::Act),
    Angle(Box<Message>, Angle),
}

impl App {
    pub(super) fn load_chats(&mut self) {
        self.ask(
            "chats",
            "",
            |c| c.get::<Chats>("/v1/chats"),
            |app, c| {
                let community = &mut app.community;
                community.has_groups = c.groups.is_some();
                let groups = c.groups.into_iter().flatten().map(|g| Chat { with: g.with.dressed(), ..g });
                let mut all: Vec<Chat> = c.chats.into_iter().chain(groups).collect();
                all.sort_by_key(|c| std::cmp::Reverse(c.last.as_ref().map_or(0, |m| m.n)));
                community.asks = c.asks.into_iter().map(|a| Invite { with: a.with.dressed(), ..a }).collect();
                community.waiting.group_asks = community.asks.len() as u32;
                community.chats = Some(all);
                community.waiting.messages = community.unread();
            },
        );
    }

    pub(super) fn load_talk(&mut self, before: Option<i64>) {
        let Some(t) = &self.community.talk else { return };
        let key = t.with.key.clone();
        let known = t.messages.last().map_or(0, |m| m.n);
        let old = before.map_or(String::new(), |n| n.to_string());
        let path = social::address("/v1/chat", &[("with", &key), ("before", &old)]);
        self.ask(
            "history",
            &key.clone(),
            move |c| c.get::<History>(&path),
            move |app, page| {
                let Some(t) = app.community.talk.as_mut().filter(|t| t.with.key == key) else { return };
                if before.is_some() {
                    t.older(page);
                } else {
                    t.newest(page, known);
                }
            },
        );
    }

    pub(super) fn open_chat(&mut self, card: Card) {
        let group = self.community.chats.iter().flatten().any(|c| c.is_group() && c.with.key == card.key);
        self.start_talk(card, group);
    }

    pub(super) fn start_talk(&mut self, card: Card, group: bool) {
        (self.community.person, self.community.open) = (None, None);
        self.community.tab = FirstPage::Messages;
        self.view = View::Community;
        if self.community.talk.as_ref().is_some_and(|t| t.with.key == card.key) {
            return;
        }
        self.community.talk = Some(Talk { with: card, group: group.then(Group::default), ..Default::default() });
        self.load_talk(None);
    }

    pub(super) fn attach_post(&mut self, post: Post) {
        if let Some(key) = self.community.talk.as_ref().map(|t| t.with.key.clone()) {
            self.attach(&key, Attach::Post(Box::new(post)));
        }
    }

    fn looking_at(&self, key: &str) -> bool {
        self.window_focused
            && self.view == View::Community
            && self.community.tab == FirstPage::Messages
            && self.community.talk.as_ref().is_some_and(|t| t.with.key == key)
    }

    pub(super) fn message_came(&mut self, m: Message) {
        let mine = self.accounts.me.as_ref().is_some_and(|me| me.key == m.from);
        let seen = self.looking_at(&m.with);
        let preview = if self.answer_came(&m) { "Here's my clip of that moment".into() } else { m.preview() };
        let in_group = !m.group.is_empty();
        let counts = m.event.is_empty() && !mine && !seen;
        let brought = (mine && m.event == "joined" && !m.text.is_empty())
            .then(|| format!("{} added you to {}", hide::name(&m.text), if hide::on() { "a group" } else { &m.group }));
        let mut name = in_group.then(|| format!("{} · {}", m.group, m.name));
        let mut muted = m.quiet;
        if let Some(chats) = &mut self.community.chats {
            if let Some(i) = chats.iter().position(|c| c.with.key == m.with) {
                let mut c = chats.remove(i);
                name.get_or_insert_with(|| c.with.shown().to_string());
                muted |= c.muted;
                if c.last.as_ref().is_none_or(|l| l.n <= m.n) {
                    c.last = Some(m.clone());
                }
                if counts {
                    c.unread += 1;
                }
                chats.insert(0, c);
            } else {
                self.load_chats();
            }
        } else if counts && !muted {
            self.community.waiting.messages += 1;
        }
        let with = m.with.clone();
        if let Some(t) = self.community.talk.as_mut().filter(|t| t.with.key == with) {
            name.get_or_insert_with(|| t.with.shown().to_string());
            t.put(m);
        }
        let a = &self.cfg.account;
        if let Some(text) = brought {
            self.pop_up(a.notify_requests && !self.window_focused, "MimiClip", &text);
            return self.say_who(text, BLUE());
        }
        let wanted = if in_group { a.notify_groups } else { a.notify_messages };
        if !counts || muted {
            return;
        }
        let hides = hide::on();
        let name = name
            .or_else(|| {
                self.community.circle.as_ref().and_then(|c| c.friends.iter().find(|f| f.key == with)).map(|f| f.shown().to_string())
            })
            .filter(|_| !hides)
            .unwrap_or_else(|| "New message".into());
        let words = if a.notify_text && !hides {
            preview
        } else if in_group {
            "Sent a message".into()
        } else {
            "Sent you a message".into()
        };
        if self.window_focused {
            self.say_who(format!("{name}: {words}"), BLUE());
        } else {
            self.pop_up(wanted, &name, &words);
        }
    }

    pub(super) fn message_changed(&mut self, m: Message) {
        if let Some(c) = self.community.chats.iter_mut().flatten().find(|c| c.with.key == m.with)
            && c.last.as_ref().is_some_and(|l| l.n == m.n)
        {
            c.last = Some(m.clone());
        }
        if let Some(t) = self.community.talk.as_mut().filter(|t| t.with.key == m.with)
            && t.messages.iter().any(|x| x.n == m.n)
        {
            t.put(m);
        }
    }

    pub(super) fn message_gone(&mut self, n: i64, with: &str) {
        self.answer_gone(n);
        if let Some(t) = self.community.talk.as_mut().filter(|t| t.with.key == with) {
            t.take_out(n);
        }
        if self.community.chats.iter().flatten().any(|c| c.with.key == with && c.last.as_ref().is_some_and(|l| l.n == n)) {
            self.load_chats();
        }
    }

    pub(super) fn give_back(&mut self, to: &str, text: &str) {
        if !text.is_empty() {
            let draft = self.community.outbox.drafts.entry(to.to_string()).or_default();
            *draft = if draft.is_empty() { text.to_string() } else { format!("{text}\n{draft}") };
        }
    }

    pub(super) fn sending_failed(&mut self) {
        if let Some((to, text)) = self.community.outbox.take_back() {
            self.give_back(&to, &text);
            self.pump_outbox();
        }
    }

    fn pump_outbox(&mut self) {
        if self.community.working("/v1/chat/send") {
            return;
        }
        let Some((to, text, post)) = self.community.outbox.waiting.front().cloned() else { return };
        let body = json!({ "to": to, "text": text, "post": post });
        self.ask(
            "/v1/chat/send",
            "",
            move |c| c.act("/v1/chat/send", body),
            |app, v| {
                app.community.outbox.waiting.pop_front();
                if let Ok(m) = serde_json::from_value(v["message"].clone()) {
                    app.message_came(m);
                }
                app.pump_outbox();
            },
        );
    }

    pub(in crate::app) fn send_group_code(&mut self, to: Card, group: &str, code: &str) {
        let body =
            json!({ "to": to.key, "text": format!("Join my Clip Together group \"{group}\" in MimiClip. This is the code: {code}") });
        self.ask(
            "group code",
            &to.key.clone(),
            move |c| c.act("/v1/chat/send", body),
            move |app, v| {
                if let Ok(m) = serde_json::from_value(v["message"].clone()) {
                    app.message_came(m);
                }
                app.toast(format!("Code sent to {}", hide::them(to.shown())), GREEN());
            },
        );
    }

    fn send_draft(&mut self) {
        let Some(t) = &self.community.talk else { return };
        let (to, name) = (t.with.key.clone(), t.with.shown().to_string());
        let mut text = self.community.outbox.drafts.remove(&to).unwrap_or_default().trim().to_string();
        for x in self.community.outbox.along.remove(&to).unwrap_or_default() {
            let (to, text) = (to.clone(), std::mem::take(&mut text));
            match x {
                Attach::File(a) => self.send_parcel(a, None, share::Goes::Chat { to, name: name.clone(), text, answers: None }),
                Attach::Post(p) => self.community.outbox.waiting.push_back((to, text, Some(p.id))),
            }
        }
        if !text.is_empty() {
            self.community.outbox.waiting.push_back((to, text, None));
        }
        self.pump_outbox();
    }

    fn mark_read(&mut self) {
        let Some(t) = &mut self.community.talk else { return };
        let me = self.accounts.me.as_ref().map(|m| m.key.as_str()).unwrap_or_default();
        let Some(upto) = t.messages.iter().rev().find(|m| m.from != me).map(|m| m.n) else { return };
        let key = t.with.key.clone();
        let chat = self.community.chats.iter_mut().flatten().find(|c| c.with.key == key);
        let unread = chat.as_ref().is_some_and(|c| c.unread > 0);
        if upto <= t.told && !unread {
            return;
        }
        t.told = upto;
        if let Some(c) = chat {
            c.unread = 0;
        }
        self.tell_server("/v1/chat/read", &key.clone(), json!({ "with": key, "upto": upto }), |_| {});
    }

    pub(super) fn messages_tab(&mut self, ui: &mut egui::Ui) {
        if self.community.stale("chats", 120) {
            self.load_chats();
        }
        if self.community.talk.is_some() && self.community.stale("history", 180) {
            self.load_talk(None);
        }
        let look = self.look();
        let room = ui.available_size();
        let list_w = (room.x * 0.32).clamp(200.0, 300.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(list_w, room.y), Layout::top_down(Align::Min), |ui| {
                ui.set_width(list_w);
                self.chat_list(ui, &look);
            });
            ui.add_space(10.0);
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), room.y), Layout::top_down(Align::Min), |ui| {
                self.conversation(ui, &look);
            });
        });
    }

    fn chat_list(&mut self, ui: &mut egui::Ui, look: &Look) {
        let mut open = None;
        let mut act = None;
        let me = self.accounts.me.as_ref().map(|m| m.key.clone()).unwrap_or_default();
        self.new_group_button(ui);
        egui::ScrollArea::vertical().id_salt("chats").auto_shrink([false, false]).show(ui, |ui| {
            if !self.list_line(ui, "chats", self.community.chats.is_none()) {
                return;
            }
            self.invites(ui, look);
            let Some(chats) = &self.community.chats else { return };
            if chats.is_empty() {
                note(ui, "No messages yet. Open a friend and pick Message.");
            }
            for c in chats {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 54.0), Sense::click());
                let what = if c.is_group() { "Group" } else { "Chat with" };
                theme::named(&resp, &format!("{what} {}", c.with.shown()));
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let on = self.community.talk.as_ref().is_some_and(|t| t.with.key == c.with.key);
                let back = if on {
                    BG3()
                } else if resp.contains_pointer() {
                    BG2()
                } else {
                    BG0()
                };
                ui.painter().rect_filled(rect, theme::corner(R_MD), back);
                look::plate(ui, rect, &c.with, look);
                let face = Pos2::new(rect.left() + 28.0, rect.center().y);
                look::paint_face(ui, &mut self.community.pics, &c.with, face, 17.0, look, (!c.is_group()).then_some(back));
                if c.is_group() {
                    look::group_mark(ui.painter(), face, 17.0, back);
                }
                let left = rect.left() + 56.0;
                let right = rect.right() - if c.unread > 0 { 34.0 } else { 10.0 };
                look::paint_name(ui, &c.with, Pos2::new(left, rect.center().y - 9.0), 14.0, right - left, look, back);
                let last = c.last_words(&me);
                let col = if c.unread > 0 { TEXT() } else { DIM() };
                theme::one_line(ui.painter(), Pos2::new(left, rect.center().y + 10.0), &last, font(12.0), col, right - left);
                if c.unread > 0 {
                    let at = Pos2::new(rect.right() - 18.0, rect.center().y);
                    let fill = if c.muted { FAINT() } else { PINK() };
                    ui.painter().circle_filled(at, 9.5, fill);
                    ui.painter().text(at, egui::Align2::CENTER_CENTER, c.unread.min(99).to_string(), font_bold(10.5), BG0());
                }
                resp.context_menu(|ui| chat_menu(ui, &c.with, c.is_group(), c.muted, &mut act));
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    open = Some(c.with.clone());
                }
            }
        });
        if let Some(card) = open {
            self.open_chat(card);
        }
        if let Some(act) = act {
            self.do_chat(act);
        }
    }

    pub(super) fn mute_chat(&mut self, key: String, on: bool) {
        self.tell_server("/v1/chat/set", &key.clone(), json!({ "with": key, "muted": on }), move |app| {
            if let Some(c) = app.community.chats.iter_mut().flatten().find(|c| c.with.key == key) {
                c.muted = on;
            }
        });
    }

    fn hide_chat(&mut self, key: String) {
        self.tell_server("/v1/chat/set", &key.clone(), json!({ "with": key, "closed": true }), move |app| {
            if app.community.talk.as_ref().is_some_and(|t| t.with.key == key) {
                app.community.talk = None;
            }
            if let Some(all) = &mut app.community.chats {
                all.retain(|c| c.with.key != key);
            }
        });
    }

    fn conversation(&mut self, ui: &mut egui::Ui, look: &Look) {
        let Some(t) = &self.community.talk else {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Pick a chat on the left, or message a friend.").color(DIM()));
            });
            return;
        };
        if self.looking_at(&t.with.key.clone()) {
            self.mark_read();
        }
        let Some(t) = &self.community.talk else { return };
        let with = t.with.clone();
        let people = t.group.as_ref().map(|g| g.people.len());
        let mut act = None;
        egui::Frame::new().fill(BG1()).corner_radius(theme::corner(R_MD)).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let resp = look::face(ui, &mut self.community.pics, &with, 15.0, look, people.is_none().then_some(BG1()));
                if resp.clicked() || look::name(ui, &with, 16.0, look, BG1()).clicked() {
                    act = Some(if people.is_some() { Do::Panel(Box::new(with.clone()), false) } else { Do::Person(with.key.clone()) });
                }
                match people {
                    None => look::dot_text(ui, &with),
                    Some(0) => {}
                    Some(n) => {
                        let text = if n == 1 { "Only you are in here".into() } else { format!("{n} people") };
                        if theme::ghost_button(ui, &text).on_hover_text("See who's in it, add friends and more").clicked() {
                            act = Some(Do::Panel(Box::new(with.clone()), false));
                        }
                    }
                }
                let muted = self.community.chats.iter().flatten().any(|c| c.with.key == with.key && c.muted);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::menu(ui, "•••", "Chat options", |ui| {
                        chat_menu(ui, &with, people.is_some(), muted, &mut act);
                    });
                    if muted {
                        ui.label(RichText::new("Muted").font(font(12.0)).color(FAINT()));
                    }
                });
            });
        });
        ui.add_space(6.0);
        let editing = self.community.talk.as_ref().is_some_and(|t| t.editing.is_some());
        let along = self.community.outbox.along.contains_key(&with.key);
        let foot = if editing { 108.0 } else { 74.0 + if along { TILE.y + 30.0 } else { 0.0 } };
        let high = (ui.available_height() - foot).max(120.0);
        self.message_list(ui, look, high, &mut act);
        ui.add_space(6.0);
        self.message_box(ui, &with);
        self.drop_here(ui, ui.min_rect(), with.shown());
        if let Some(act) = act {
            self.do_chat(act);
        }
    }

    fn message_list(&mut self, ui: &mut egui::Ui, look: &Look, high: f32, act: &mut Option<Do>) {
        let mut load_older = false;
        let Some(mut t) = self.community.talk.take() else { return };
        let me = self.accounts.me.as_ref().map(|m| m.key.clone()).unwrap_or_default();
        let mine = self.community.mine.as_ref().map(|p| p.card.clone());
        let boss = t.group.as_ref().is_some_and(|g| g.owner == me);
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("talk", &t.with.key))
            .max_height(high)
            .min_scrolled_height(high)
            .auto_shrink([false, false])
            .stick_to_bottom(true);
        if let Some(y) = t.jump.take() {
            area = area.vertical_scroll_offset(y);
        }
        let area = area.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            if !t.loaded {
                self.list_line(ui, "history", true);
                return;
            }
            if t.more {
                ui.vertical_centered(|ui| {
                    if self.list_line(ui, "history", true) {
                        let up = ui.input(|i| i.smooth_scroll_delta().y > 0.0);
                        let near = up && ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, Vec2::new(10.0, 40.0)));
                        load_older = theme::ghost_button(ui, "Show older messages").clicked() || near;
                    }
                });
            } else {
                ui.add_space(8.0);
                let to = if t.group.is_some() { "in" } else { "with" };
                ui.vertical_centered(|ui| note(ui, &format!("This is the start of your messages {to} {}.", t.with.shown())));
            }
            if t.width != ui.available_width() {
                t.width = ui.available_width();
                t.heights.clear();
            }
            let near = ui.clip_rect().expand(NEARBY);
            for (i, m) in t.messages.iter().enumerate() {
                let top = ui.cursor().top();
                if let Some(high) = t.heights.get(&m.n).filter(|high| top + **high < near.top() || top > near.bottom()) {
                    ui.add_space(*high);
                    continue;
                }
                let before = i.checked_sub(1).map(|i| &t.messages[i]);
                let today = social::day(m.made);
                let another = before.is_none_or(|b| social::day(b.made) != today);
                if another {
                    ui.add_space(6.0);
                    ui.vertical_centered(|ui| ui.label(RichText::new(&today).font(font_semi(11.5)).color(DIM())));
                    ui.add_space(2.0);
                }
                if let Some(line) = m.line() {
                    ui.add_space(3.0);
                    let when = social::when(m.made);
                    ui.vertical_centered(|ui| ui.label(RichText::new(line).font(font(12.0)).color(DIM())).on_hover_text(when));
                    ui.add_space(3.0);
                    t.heights.insert(m.n, ui.cursor().top() - top);
                    continue;
                }
                let row = Row {
                    joined: !another && before.is_some_and(|b| b.from == m.from && b.event.is_empty() && m.made - b.made < JOIN_SECS),
                    mine: m.from == me,
                    editing: t.editing.as_ref().is_some_and(|(n, _)| *n == m.n),
                    boss,
                    answered: m.ask.is_some() && t.messages.iter().any(|x| x.answers == Some(m.n) && x.from == me),
                };
                let stand_in;
                let card = match &t.group {
                    _ if row.mine => mine.as_ref(),
                    None => Some(&t.with),
                    Some(g) => match g.find(&m.from) {
                        Some(card) => Some(card),
                        None => {
                            stand_in = Card { key: m.from.clone(), name: m.name.clone(), ..Default::default() };
                            Some(&stand_in)
                        }
                    },
                };
                let id = egui::UiBuilder::new().id_salt(("message", m.n)).sense(Sense::hover());
                ui.scope_builder(id, |ui| self.message_row(ui, look, m, card, row, act));
                t.heights.insert(m.n, ui.cursor().top() - top);
            }
            let newest_mine = t.messages.last().is_some_and(|m| m.from == me);
            if newest_mine && t.messages.last().is_some_and(|m| m.n <= t.seen) {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| ui.label(RichText::new("Seen").font(font(11.0)).color(FAINT())));
            }
            let waiting = self.community.outbox.waiting.iter().filter(|(to, _, _)| *to == t.with.key);
            for (_, text, _) in waiting {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(46.0);
                    ui.label(RichText::new(if text.is_empty() { "Sending…" } else { text }).color(FAINT()));
                });
            }
            ui.add_space(4.0);
        });
        let tall = area.content_size.y;
        if let Some(old) = t.grew.filter(|old| tall > old + 1.0) {
            t.grew = None;
            t.jump = Some(area.state.unclamped_offset().y + tall - old);
            ui.ctx().request_discard("older messages");
        } else if !self.community.working("history") {
            t.grew = None;
        }
        let first = t.messages.first().map(|m| m.n);
        self.community.talk = Some(t);
        if load_older && first.is_some() {
            if let Some(t) = &mut self.community.talk {
                t.grew = Some(tall);
            }
            self.load_talk(first);
        }
    }

    fn message_row(
        &mut self,
        ui: &mut egui::Ui,
        look: &Look,
        m: &Message,
        card: Option<&Card>,
        Row { joined, mine, editing, boss, answered }: Row,
        act: &mut Option<Do>,
    ) {
        let row = ui.response();
        let menu = egui::Popup::default_response_id(&row);
        let hot = ui.rect_contains_pointer(row.rect) || egui::Popup::is_id_open(ui.ctx(), menu);
        let (state, fill) = if hot { (State::Hot, BG1()) } else { (State::Plain, Color32::TRANSPARENT) };
        let coat = theme::Coat::new(if mine { Part::Mine } else { Part::Message }, state, fill, Stroke::NONE, R_SM);
        if row.rect.is_finite() {
            coat.paint(ui.painter(), row.rect);
        }
        let (text, faint) = if editing { (FAINT(), FAINT()) } else { (coat.ink.unwrap_or(TEXT()), coat.ink.unwrap_or(FAINT())) };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let gap = if joined { 0.0 } else { 6.0 };
            ui.vertical(|ui| {
                ui.set_width(38.0);
                if !joined {
                    ui.add_space(gap);
                    if let Some(c) = card
                        && look::face(ui, &mut self.community.pics, c, 15.0, look, None).clicked()
                    {
                        *act = Some(Do::Person(c.key.clone()));
                    }
                }
            });
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 8.0);
                if !joined {
                    ui.add_space(gap);
                    ui.horizontal(|ui| {
                        if let Some(c) = card {
                            look::name(ui, c, 14.0, look, coat.solid());
                        }
                        ui.label(RichText::new(social::clock(m.made)).font(font(11.0)).color(faint));
                    });
                }
                if let Some(moment) = m.ask {
                    ui.label(RichText::new(m.preview()).font(font(14.0)).color(text));
                    if let Some(reply) = self.ask_box(ui, m, moment, (!mine).then_some(answered)) {
                        *act = Some(Do::Angle(Box::new(m.clone()), reply));
                    }
                    ui.add_space(6.0);
                } else if !m.text.is_empty()
                    && let Some(link) = people::wrapped(ui, &m.text, 14.0, text)
                {
                    *act = Some(Do::Follow(link));
                }
                if let Some(code) = social::group_code(&m.text).filter(|_| !mine)
                    && theme::mini_button(ui, "Join this Clip Together group").clicked()
                {
                    *act = Some(Do::Together(code.to_string()));
                }
                if m.edited > 0 {
                    ui.label(RichText::new("edited").font(font(10.5)).color(faint)).on_hover_text(social::when(m.edited));
                }
                if let Some(f) = &m.file {
                    self.file_box(ui, look, m, f, act);
                    if let Some(ask) = m.answers.filter(|_| !mine)
                        && let Some(reply) = self.answer_box(ui, ask)
                    {
                        *act = Some(Do::Angle(Box::new(m.clone()), reply));
                    }
                    ui.add_space(6.0);
                }
                if let Some(id) = &m.post {
                    self.embedded(ui, look, id, act);
                    ui.add_space(6.0);
                }
            });
        });
        let mut set = (hot && ui.input(|i| i.pointer.secondary_clicked())).then_some(egui::SetOpenCommand::Bool(true));
        if hot && row.rect.is_finite() {
            let spot = Rect::from_min_size(row.rect.right_top() + Vec2::new(-38.0, 1.0), Vec2::new(32.0, 20.0));
            let dots = ui.interact(spot, row.id.with("more"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            theme::named(&dots, "Message options");
            ui.painter().rect_filled(spot, theme::corner(R_SM), if dots.hovered() { BG3() } else { BG2() });
            ui.painter().text(spot.center(), egui::Align2::CENTER_CENTER, "•••", font(11.0), TEXT());
            if dots.clicked() {
                set = Some(egui::SetOpenCommand::Bool(!egui::Popup::is_id_open(ui.ctx(), menu)));
            }
        }
        egui::Popup::menu(&row).open_memory(set).at_pointer_fixed().show(|ui| {
            let words = !m.text.is_empty() && m.ask.is_none();
            if words && ui.button("Copy").clicked() {
                *act = Some(Do::Copy(m.text.clone()));
            }
            if let Some(f) = m.file.as_ref().filter(|f| !f.is_video())
                && ui.button("Copy picture").clicked()
            {
                *act = Some(Do::CopyPicture(f.url.clone()));
            }
            if mine {
                if m.ask.is_none() && ui.button("Edit").clicked() {
                    *act = Some(Do::Edit(m.n, m.text.clone()));
                }
            } else if ui.button("Report").clicked() {
                *act = Some(Do::Report(m.n));
            }
            if (mine || boss) && ui.button("Delete").clicked() {
                *act = Some(Do::Delete(m.n));
            }
        });
    }

    fn file_box(&mut self, ui: &mut egui::Ui, look: &Look, m: &Message, f: &Attached, act: &mut Option<Do>) {
        let shown = m.cover.as_ref().or((!f.is_video()).then_some(f));
        let picture = self.community.pics.get(shown.filter(|_| look.pictures).map(|a| &a.url), Size::Card);
        let size = match shown.unwrap_or(f) {
            a if a.width > 0 && a.height > 0 => Vec2::new(a.width as f32, a.height as f32),
            _ => picture.map_or(Vec2::new(16.0, 9.0), crate::social::pictures::Picture::size),
        };
        let scale = (320.0 / size.x.max(1.0)).min(240.0 / size.y.max(1.0));
        let (rect, resp) = ui.allocate_exact_size(size * scale, Sense::click());
        theme::named(&resp, if f.is_video() { "Open the clip" } else { "Open the picture" });
        match picture {
            Some(p) => look::paint_picture(ui, p, look, rect, theme::corner(R_MD)),
            None => {
                ui.painter().rect_filled(rect, theme::corner(R_MD), BG2());
                icons::paint(ui.painter(), if f.is_video() { Icon::Play } else { Icon::Picture }, rect.center(), 24.0, FAINT());
            }
        }
        if f.is_video() {
            let p = ui.painter_at(rect);
            p.circle_filled(rect.center(), 20.0, Color32::from_black_alpha(150));
            icons::paint(&p, Icon::Play, rect.center() + Vec2::new(2.0, 0.0), 16.0, theme::on_dark());
            let g = p.layout_no_wrap(media::human_time(f.secs), mono(11.0), theme::on_dark());
            let at = Rect::from_min_size(rect.right_bottom() - g.size() - Vec2::new(14.0, 10.0), g.size() + Vec2::new(8.0, 4.0));
            p.rect_filled(at, theme::corner(4), Color32::from_black_alpha(190));
            p.galley(at.min + Vec2::new(4.0, 2.0), g, theme::on_dark());
        }
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *act = Some(Do::File(Box::new(m.clone())));
        }
    }

    fn embedded(&mut self, ui: &mut egui::Ui, look: &Look, id: &str, act: &mut Option<Do>) {
        let running = self.community.busy.keys().filter(|s| s.0 == "embed").count();
        if !self.community.known.contains_key(id) && running < 4 && !self.community.just_failed("embed") {
            let path = social::address("/v1/post", &[("id", id)]);
            let which = id.to_string();
            self.ask(
                "embed",
                id,
                move |c| match c.get::<Post>(&path) {
                    Ok(p) => Ok(Some(Box::new(p))),
                    Err(t) if t.code == "post" => Ok(None),
                    Err(t) => Err(t),
                },
                move |app, p| _ = app.community.known.insert(which, p),
            );
        }
        let Community { known, pics, .. } = &mut self.community;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(320.0), 84.0), Sense::click());
        ui.painter().rect_filled(rect, theme::corner(R_MD), BG2());
        let art = Rect::from_min_size(rect.min + Vec2::splat(8.0), Vec2::new(120.0, 68.0));
        let Some(Some(post)) = known.get(id) else {
            let text = if known.contains_key(id) { "This post is gone, or it's private." } else { "Loading…" };
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font(12.5), DIM());
            return;
        };
        let skin = self.looks.of_post(ui.ctx(), post, pics, look.pictures, &self.cfg);
        feed::cover(ui, pics, post, art, theme::corner(R_SM), look, skin.as_deref());
        let p = ui.painter();
        if post.kind == "clip" {
            p.circle_filled(art.center(), 13.0, Color32::from_black_alpha(150));
            icons::paint(p, Icon::Play, art.center() + Vec2::new(1.5, 0.0), 12.0, theme::on_dark());
        }
        let title = share::title(post);
        theme::named(&resp, &format!("Post: {title}"));
        let (at, most) = (art.right_center() + Vec2::new(12.0, 0.0), rect.right() - art.right() - 22.0);
        theme::one_line(p, at - Vec2::new(0.0, 20.0), title, font_semi(13.5), WHITE(), most);
        theme::one_line(p, at, post.by.shown(), font(12.0), DIM(), most);
        theme::one_line(p, at + Vec2::new(0.0, 19.0), share::label(post), font(11.5), FAINT(), most);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *act = Some(Do::Post(id.to_string()));
        }
    }

    fn message_box(&mut self, ui: &mut egui::Ui, with: &Card) {
        let Some(t) = &mut self.community.talk else { return };
        if let Some(why) = t.wall.clone() {
            box_of(ui, "", |ui| {
                ui.label(RichText::new(why).color(DIM()));
            });
            return;
        }
        let editing = t.editing.is_some();
        let key = with.key.clone();
        let mut took = false;
        if editing {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Changing a message").color(BLUE()));
                if theme::mini_button(ui, "Cancel").clicked() {
                    t.editing = None;
                }
            });
        } else {
            took = self.take_pasted(ui, &key);
            self.along_row(ui, &key);
        }
        let along = self.community.outbox.along.contains_key(&key);
        let Some(t) = &mut self.community.talk else { return };
        let mut send = false;
        let mut attach = false;
        let field = ui.horizontal(|ui| {
            if !editing {
                attach = icons::button(ui, Icon::Plus, "Send clips, videos or pictures along", 34.0, WHITE(), BG2()).clicked();
            }
            let enter = self.cfg.account.enter_sends;
            let room = ui.available_width() - 48.0;
            let draft = match &mut t.editing {
                Some((_, text)) => text,
                None => self.community.outbox.drafts.entry(key.clone()).or_default(),
            };
            let mut field = egui::TextEdit::multiline(draft)
                .hint_text(format!("Message {}", with.shown()))
                .char_limit(2000)
                .desired_rows(1)
                .desired_width(room)
                .margin(egui::Margin::symmetric(10, 8));
            if enter {
                field = field.return_key(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter));
            }
            let r = ui.add(field);
            let pressed = ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
            if enter && r.has_focus() && pressed {
                send = true;
                r.request_focus();
            }
            let ready = !draft.trim().is_empty() || (along && !editing);
            let col = if ready { PINK() } else { FAINT() };
            send |= icons::button(ui, Icon::Send, "Send", 34.0, col, BG2()).clicked();
            r.id
        });
        if took || (attach && self.pick_along(&key)) {
            ui.memory_mut(|m| m.request_focus(field.inner));
        }
        if send {
            let changing = self.community.talk.as_ref().and_then(|t| t.editing.clone());
            if let Some((n, text)) = changing {
                let text = text.trim().to_string();
                self.tell_server("/v1/chat/edit", &n.to_string(), json!({ "n": n, "text": text }), move |app| {
                    if let Some(t) = &mut app.community.talk {
                        t.editing.take_if(|(m, now)| *m == n && now.trim() == text);
                    }
                    let old = app.community.talk.iter().flat_map(|t| &t.messages).find(|m| m.n == n).cloned();
                    if let Some(m) = old {
                        app.message_changed(Message { text, edited: jiff::Timestamp::now().as_second(), ..m });
                    }
                });
            } else {
                self.send_draft();
            }
        }
    }

    pub(super) fn copy_picture(&mut self, url: &str) {
        let url = url.to_string();
        self.ask(
            "copy-picture",
            &url.clone(),
            move |c| {
                let bytes = std::fs::read(watch::fetched(c, &url)?).map_err(|e| Trouble::from(e.to_string()))?;
                let picture = decode(&bytes, 8192, false).ok_or_else(|| Trouble::from("That picture can't be read.".to_string()))?;
                Ok(media::pixels(&picture[0].0))
            },
            |app, picture| {
                app.ctx.copy_image(picture);
                app.toast("Picture copied", GREEN());
            },
        );
    }

    pub(super) fn pick_media(&mut self, title: &str) -> Option<(PathBuf, bool, String)> {
        let path = rfd::FileDialog::new()
            .set_title(title)
            .set_directory(&self.cfg.clips_dir)
            .add_filter("Clips and pictures", &["mp4", "mkv", "mov", "webm", "png", "jpg", "jpeg", "webp", "gif"])
            .pick_file()?;
        let known = self.lib.clips.iter().find(|c| c.path == path);
        let is_shot = known.map_or_else(|| crate::library::is_image(&path) || crate::library::is_gif(&path), |c| c.is_shot);
        if !is_shot && known.is_none() {
            self.toast("Pick a clip that's in your MimiClip library. To send another video, import it first.", PINK());
            return None;
        }
        let name = known.map_or_else(|| path.file_stem().map_or_default(|n| n.to_string_lossy().into_owned()), Clip::title);
        Some((path, is_shot, name))
    }

    fn do_chat(&mut self, act: Do) {
        match act {
            Do::Copy(text) => {
                self.ctx.copy_text(text);
                self.toast("Copied", GREEN());
            }
            Do::CopyPicture(url) => self.copy_picture(&url),
            Do::Edit(n, text) => {
                if let Some(t) = &mut self.community.talk {
                    t.editing = Some((n, text));
                }
            }
            Do::Delete(n) => {
                let Some(t) = &self.community.talk else { return };
                let with = t.with.key.clone();
                let text = if t.group.is_some() { "It's gone for everyone in the group." } else { "It's gone for both of you." };
                self.sure("Delete this message?".into(), text, "Delete", move |app| {
                    app.tell_server("/v1/chat/delete", &n.to_string(), json!({ "n": n }), move |app| app.message_gone(n, &with));
                });
            }
            Do::Report(n) => self.open_report("message", n.to_string(), "Report this message".into()),
            Do::Post(id) => match self.community.known.get(&id).cloned().flatten() {
                Some(p) => self.open_post_now(*p),
                None => self.open_post_by_id(&id),
            },
            Do::File(m) => {
                let mine = self.accounts.me.as_ref().is_some_and(|me| me.key == m.from);
                let by = if mine {
                    self.community.mine.as_ref().map(|p| p.card.clone())
                } else {
                    self.community.talk.as_ref().map(|t| match &t.group {
                        Some(g) => g.find(&m.from).cloned().unwrap_or_else(|| Card { name: m.name.clone(), ..Default::default() }),
                        None => t.with.clone(),
                    })
                };
                let clip = m.file.as_ref().is_some_and(Attached::is_video);
                self.open_post_now(Post {
                    kind: if clip { "clip" } else { "shot" }.into(),
                    made: m.made,
                    by: by.unwrap_or_default(),
                    file: m.file,
                    cover: m.cover,
                    ..Default::default()
                });
            }
            Do::Person(key) => self.open_person(&key),
            Do::Follow(link) => self.follow(&link),
            Do::Together(code) => {
                self.view = View::Settings;
                self.settings_page = SettingsPage::Together;
                self.account_do("/v1/groups/join", json!({ "code": code }), "You're in");
            }
            Do::Mute(key, on) => self.mute_chat(key, on),
            Do::Hide(key) => self.hide_chat(key),
            Do::Panel(card, leave) => self.open_panel(*card, leave),
            Do::Act(act) => self.do_act(act),
            Do::Angle(m, reply) => self.reply_to(&m, reply),
        }
    }
}

fn chat_menu(ui: &mut egui::Ui, with: &Card, group: bool, muted: bool, act: &mut Option<Do>) {
    let (key, name) = (with.key.clone(), with.shown().to_string());
    if group {
        if ui.button("People and settings").clicked() {
            *act = Some(Do::Panel(Box::new(with.clone()), false));
        }
    } else if ui.button("See their profile").clicked() {
        *act = Some(Do::Person(key.clone()));
    }
    if ui.button(if muted { "Unmute" } else { "Mute" }).on_hover_text("Muted chats don't pop up or count").clicked() {
        *act = Some(Do::Mute(key.clone(), !muted));
    }
    if ui.button("Hide this chat").on_hover_text("It comes back with the next message").clicked() {
        *act = Some(Do::Hide(key.clone()));
    }
    if group {
        if ui.button("Leave group").clicked() {
            *act = Some(Do::Panel(Box::new(with.clone()), true));
        }
        return;
    }
    if ui.button("Block").clicked() {
        *act = Some(Do::Act(people::Act::Block(key.clone(), name.clone())));
    }
    if ui.button("Report").clicked() {
        *act = Some(Do::Act(people::Act::Report(key, name)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(from: i64, to: i64, more: bool) -> History {
        History { messages: (from..=to).rev().map(|n| Message { n, ..Default::default() }).collect(), more, ..Default::default() }
    }

    fn all(t: &Talk) -> Vec<i64> {
        t.messages.iter().map(|m| m.n).collect()
    }

    #[test]
    fn messages_stay_in_order_without_gaps_or_doubles() {
        let mut t = Talk::default();
        t.newest(page(51, 100, true), 0);
        t.older(page(1, 50, false));
        assert_eq!(all(&t), (1..=100).collect::<Vec<_>>());
        assert!(!t.more);
        t.put(Message { n: 101, ..Default::default() });
        t.put(Message { n: 101, text: "again".into(), ..Default::default() });
        assert_eq!(t.messages.len(), 101);
        assert_eq!(t.messages[100].text, "again");
        t.newest(page(60, 110, true), 101);
        assert_eq!(all(&t), (1..=110).collect::<Vec<_>>(), "they join up");
        assert!(!t.more);
        t.newest(page(300, 350, true), 110);
        assert_eq!(all(&t), (300..=350).collect::<Vec<_>>(), "a gap means starting again from the newest");
        assert!(t.more);
        t.put(Message { n: 351, ..Default::default() });
        t.newest(page(301, 350, true), 350);
        assert_eq!(all(&t), (300..=351).collect::<Vec<_>>(), "one that came while they loaded stays");
        t.newest(page(301, 350, true), 351);
        assert_eq!(all(&t), (300..=350).collect::<Vec<_>>(), "one that was deleted meanwhile goes");
        t.editing = Some((350, "typo".into()));
        t.take_out(349);
        assert!(t.editing.is_some());
        t.take_out(350);
        assert!(t.editing.is_none(), "a message that's gone can't be changed any more");
    }

    #[test]
    fn messages_that_were_not_sent_come_back_in_order() {
        let mut o = Outbox::default();
        assert!(o.take_back().is_none());
        for (to, text) in [("vic", "one"), ("wes", "hello"), ("vic", ""), ("vic", "two")] {
            o.waiting.push_back((to.into(), text.into(), None));
        }
        assert_eq!(o.take_back(), Some(("vic".into(), "one\ntwo".into())));
        assert_eq!(o.waiting.len(), 1, "what's for somebody else is still sent");
        assert_eq!(o.take_back(), Some(("wes".into(), "hello".into())));
    }
}
