use super::groups::some;
use super::look::{self, Look};
use super::people::{Act, wrapped};
use super::watch::Open;
use super::*;
use crate::social::{Comment, Comments, Numbers, Shown};

pub(super) const SIDE: f32 = 300.0;
const LONGEST: usize = 500;

#[derive(Default)]
pub(super) struct Said {
    list: Vec<Comment>,
    more: bool,
    wall: String,
    typed: String,
    likers: Option<Vec<Card>>,
}

impl Said {
    fn take(&mut self, new: Comments, older: bool) {
        self.wall = new.wall;
        let last = if older { self.list.last() } else { new.list.last() }.map_or(i64::MAX, |c| c.n);
        if older {
            self.more = new.more;
            self.list.extend(new.list.into_iter().filter(|c| c.n < last));
            return;
        }
        self.list.retain(|c| new.more && c.n < last);
        if self.list.is_empty() {
            self.more = new.more;
        }
        self.list.splice(..0, new.list);
    }
}

fn dim(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.label(RichText::new(text).font(font(12.5)).color(DIM()))
}

fn line(ui: &mut egui::Ui, show: impl FnOnce(&mut egui::Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        ui.horizontal_wrapped(show);
    });
}

fn person_link(ui: &mut egui::Ui, card: &Card) -> bool {
    let words = RichText::new(card.shown()).font(font_semi(13.0)).color(WHITE());
    let r = ui.add(egui::Label::new(words).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
    r.on_hover_text("See their profile").clicked()
}

fn heart(ui: &mut egui::Ui, post: &Post, can: bool) -> bool {
    let r = theme::ghost_button_if(ui, can, &format!("       {}", post.likes));
    let (icon, colour) = if post.liked { (Icon::Liked, PINK()) } else { (Icon::Heart, TEXT()) };
    icons::paint(ui.painter(), icon, r.rect.left_center() + Vec2::new(22.0, 0.0), 16.0, colour);
    theme::named(&r, if post.liked { "Take your like back" } else { "Like it" });
    let how = match (post.likes, post.liked) {
        (0, _) => "Like it".to_string(),
        (1, true) => "You like this. Click to take it back".into(),
        (n, _) => format!("{} it", some(n as usize, "person likes", "people like")),
    };
    r.on_hover_text(how).clicked()
}

impl Community {
    fn each_post(&mut self, id: &str, mut change: impl FnMut(&mut Post)) {
        if let Some(o) = self.open.as_mut().filter(|o| o.post.id == id) {
            change(&mut o.post);
        }
        if let Some(Some(p)) = self.known.get_mut(id) {
            change(p);
        }
        self.walls().into_iter().flat_map(|w| &mut w.posts).filter(|p| p.id == id).for_each(change);
    }
}

impl App {
    pub(super) fn has_talk(&self) -> bool {
        self.accounts.about.as_ref().is_some_and(|a| a.talk)
    }

    pub(super) fn shows_comments(&self, post: &Post) -> bool {
        self.cfg.account.comments && !post.talk.is_empty() && post.talk != "nobody"
    }

    fn load_comments(&mut self, id: &str, before: Option<i64>) {
        let last = before.map_or(String::new(), |n| n.to_string());
        let path = social::address("/v1/posts/comments", &[("id", id), ("before", &last)]);
        let id = id.to_string();
        self.ask(
            "comments",
            &path.clone(),
            move |c| c.get::<Comments>(&path),
            move |app, new| {
                app.community.each_post(&id, |p| p.count(new.numbers.clone()));
                if let Some(o) = app.community.open.as_mut().filter(|o| o.post.id == id) {
                    o.said.take(new, before.is_some());
                }
            },
        );
    }

    fn like(&mut self, post: &Post) {
        let (id, on) = (post.id.clone(), !post.liked);
        let body = json!({ "id": id, "on": on });
        self.ask(
            "/v1/posts/like",
            &post.id,
            move |c| c.act("/v1/posts/like", body),
            move |app, v| {
                let n: Numbers = serde_json::from_value(v).unwrap_or_default();
                app.community.each_post(&id, |p| p.count(n.clone()));
            },
        );
    }

    fn send_comment(&mut self, o: &Open) {
        let (id, text) = (o.post.id.clone(), o.said.typed.trim().to_string());
        let body = json!({ "id": id, "text": text });
        self.ask(
            "/v1/posts/comment",
            &o.post.id,
            move |c| c.act("/v1/posts/comment", body),
            move |app, v| {
                let made = serde_json::from_value::<Comment>(v["comment"].clone());
                let n: Numbers = serde_json::from_value(v).unwrap_or_default();
                app.community.each_post(&id, |p| p.count(n.clone()));
                let Some(o) = app.community.open.as_mut().filter(|o| o.post.id == id) else { return };
                if o.said.typed.trim() == text {
                    o.said.typed.clear();
                }
                if let Ok(c) = made {
                    o.said.list.retain(|x| x.n != c.n);
                    o.said.list.insert(0, c);
                }
            },
        );
    }

    fn delete_comment(&mut self, id: String, n: i64) {
        self.sure("Delete this comment?".into(), "It's gone for good, for everyone.", "Delete", move |app| {
            app.tell_server("/v1/posts/comment/delete", &n.to_string(), json!({ "n": n }), move |app| {
                app.community.each_post(&id, |p| p.comments = p.comments.saturating_sub(1));
                if let Some(o) = &mut app.community.open {
                    o.said.list.retain(|c| c.n != n);
                }
            });
        });
    }

    fn about_people(&mut self, path: &'static str, id: &str, body: Json) {
        let (id, who) = (id.to_string(), body["who"].as_str().unwrap_or_default().to_string());
        self.ask(
            path,
            &who,
            move |c| c.act(path, body),
            move |app, v| {
                let on: Shown = serde_json::from_value(v).unwrap_or_default();
                app.community.each_post(&id, |p| p.show(on.clone()));
                app.community.bell.answered(&id);
                app.community.fresh.remove("buzz");
            },
        );
    }

    pub(super) fn answer_person(&mut self, id: &str, who: &str, yes: bool) {
        self.about_people("/v1/posts/people", id, json!({ "id": id, "who": who, "yes": yes }));
    }

    fn set_watch(&mut self, id: &str, on: bool) {
        let (body, id) = (json!({ "id": id, "on": on }), id.to_string());
        self.ask(
            "/v1/posts/watch",
            &id.clone(),
            move |c| c.act("/v1/posts/watch", body),
            move |app, v| {
                let link = v["watch"].as_str().map(str::to_string);
                app.community.each_post(&id, |p| p.watch.clone_from(&link));
                match link {
                    Some(link) => app.copy_watch(&link),
                    None => app.toast("That link doesn't work any more", WHITE()),
                }
            },
        );
    }

    pub(super) fn is_watch_link(&self, link: &str) -> bool {
        let at = account::server(&self.cfg.account.server).unwrap_or_default();
        social::safe_link(link) || link.starts_with(&format!("{at}/w/"))
    }

    fn copy_watch(&mut self, link: &str) {
        if self.is_watch_link(link) {
            self.ctx.copy_text(link.to_string());
            self.toast("Link copied. Paste it in Discord or open it in any browser.", GREEN());
        }
    }

    pub(super) fn keep_posts(&mut self, ids: Vec<String>) {
        let many = ids.len() > 1;
        self.tell_server("/v1/posts/keep", "", json!({ "ids": ids }), move |app| {
            for id in &ids {
                app.community.each_post(id, |p| p.leaves = 0);
            }
            app.toast(if many { "They stay for good" } else { "It stays for good" }, GREEN());
        });
    }

    pub(super) fn social_row(&mut self, ui: &mut egui::Ui, o: &mut Open, mine: bool) -> Option<Act> {
        let mut act = None;
        let post = o.post.clone();
        let clip = post.kind == "clip" && self.accounts.about.as_ref().is_some_and(|a| a.watch);
        ui.horizontal_wrapped(|ui| {
            if self.cfg.account.likes && !post.talk.is_empty() {
                if heart(ui, &post, !self.community.working("/v1/posts/like")) {
                    self.like(&post);
                }
                if mine && post.likes > 0 {
                    act = self.likers(ui, o);
                }
            }
            match &post.watch {
                Some(link) => {
                    let about = "Plays the clip in any browser and right inside Discord, without an account";
                    if theme::ghost_button(ui, "Copy watch link").on_hover_text(about).clicked() {
                        self.copy_watch(link);
                    }
                    if mine
                        && theme::ghost_button(ui, "Switch the link off")
                            .on_hover_text("Nobody can use it any more. You can make a new one later.")
                            .clicked()
                    {
                        self.set_watch(&post.id, false);
                    }
                }
                None if mine && clip && post.who != "private" => {
                    let about = "Anyone with the link can watch this clip, in a browser or right inside Discord, without an account. You can switch it off again.";
                    if theme::ghost_button_if(ui, !self.community.working("/v1/posts/watch"), "Make a watch link")
                        .on_hover_text(about)
                        .clicked()
                    {
                        self.set_watch(&post.id, true);
                    }
                }
                None => {}
            }
            if mine && !post.talk.is_empty() && post.kind != "config" && post.who != "private" {
                let there = |key: &str| post.people.iter().any(|p| p.key == key) || post.waiting.iter().any(|w| w.card.key == key);
                let friends: Vec<Card> = self.friends().into_iter().filter(|f| !there(&f.key)).collect();
                if !friends.is_empty()
                    && let Some(who) = pick_friend(ui, &friends)
                {
                    self.about_people("/v1/posts/tag", &post.id, json!({ "id": post.id, "who": who.key }));
                }
            }
        });
        act
    }

    fn likers(&mut self, ui: &mut egui::Ui, o: &mut Open) -> Option<Act> {
        let mut act = None;
        let r = theme::ghost_button(ui, "See who");
        theme::named(&r, "See who liked it");
        if r.clicked() {
            o.said.likers = None;
            let (id, path) = (o.post.id.clone(), social::address("/v1/posts/likes", &[("id", &o.post.id)]));
            self.ask(
                "likers",
                &path.clone(),
                move |c| c.get::<social::Found>(&path),
                move |app, found| {
                    if let Some(o) = app.community.open.as_mut().filter(|o| o.post.id == id) {
                        o.said.likers = Some(found.people);
                    }
                },
            );
        }
        egui::Popup::menu(&r).show(|ui| {
            let Some(all) = &o.said.likers else {
                self.list_line(ui, "likers", true);
                return;
            };
            egui::ScrollArea::vertical().max_height(280.0).min_scrolled_height(280.0).show(ui, |ui| {
                for c in all {
                    if ui.button(c.shown()).clicked() {
                        act = Some(Act::View(c.key.clone()));
                    }
                }
            });
        });
        act
    }

    pub(super) fn people_rows(&mut self, ui: &mut egui::Ui, post: &Post, mine: bool, look: &Look) -> Option<Act> {
        let mut act = None;
        let mut say: Option<(String, bool)> = None;
        let me = self.accounts.me.as_ref().map(|m| m.key.clone()).unwrap_or_default();
        if !post.people.is_empty() {
            line(ui, |ui| {
                dim(ui, "With");
                for p in &post.people {
                    if look::face(ui, &mut self.community.pics, p, 10.0, look, None).clicked() | person_link(ui, p) {
                        act = Some(Act::View(p.key.clone()));
                    }
                    let name = if p.key == me { "you".into() } else { p.shown().to_string() };
                    if mine || p.key == me {
                        let r = theme::quiet_button(ui, RichText::new("✕").font(font(12.0)));
                        theme::named(&r, &format!("Take {name} off this post"));
                        if r.on_hover_text(format!("Take {name} off this post")).clicked() {
                            say = Some((p.key.clone(), false));
                        }
                    }
                }
            });
        }
        for w in &post.waiting {
            line(ui, |ui| {
                if person_link(ui, &w.card) {
                    act = Some(Act::View(w.card.key.clone()));
                }
                if w.how == "asked" {
                    dim(ui, "says they're in this clip. Show their name on it?");
                    if theme::mini_main(ui, "Show them", GREEN()).clicked() {
                        say = Some((w.card.key.clone(), true));
                    }
                    if theme::mini_button(ui, "No").clicked() {
                        say = Some((w.card.key.clone(), false));
                    }
                } else {
                    dim(ui, "is tagged, and shows up here once they agree.");
                    if theme::mini_button(ui, "Take it back").clicked() {
                        say = Some((w.card.key.clone(), false));
                    }
                }
            });
        }
        let mut hide = false;
        if mine && post.findable == Some(true) && post.who == "public" {
            line(ui, |ui| {
                dim(ui, "People from this match can find this clip.");
                hide = theme::mini_button(ui, "Stop that").clicked();
            });
        }
        if hide {
            self.about_people("/v1/posts/match", &post.id, json!({ "id": post.id, "codes": [] }));
        }
        let by = post.by.shown();
        let matched = post.me.is_empty() && !mine && self.community.matched.contains(&post.id);
        let mut ask = false;
        let row = |ui: &mut egui::Ui| match post.me.as_str() {
            "tagged" => {
                dim(ui, format!("{by} tagged you. Show your name and profile here?"));
                if theme::mini_main(ui, "Show me", GREEN()).clicked() {
                    say = Some((me.clone(), true));
                }
                if theme::mini_button(ui, "No thanks").clicked() {
                    say = Some((me.clone(), false));
                }
            }
            "asked" => {
                dim(ui, format!("You asked to be shown here. {by} has to agree."));
                if theme::mini_button(ui, "Take it back").clicked() {
                    say = Some((me.clone(), false));
                }
            }
            _ if matched => {
                dim(ui, "You were in this match.");
                let about = format!("If {by} agrees, your name and profile show on this clip. You can take them off any time.");
                ask = theme::mini_main(ui, "That's me", GREEN()).on_hover_text(about).clicked();
            }
            _ => {}
        };
        if matched || matches!(post.me.as_str(), "tagged" | "asked") {
            line(ui, row);
        }
        if ask {
            let body = json!({ "id": post.id, "codes": self.match_codes() });
            self.about_people("/v1/posts/me", &post.id, body);
        }
        if let Some((who, yes)) = say {
            self.answer_person(&post.id, &who, yes);
        }
        act
    }

    pub(super) fn keep_row(&mut self, ui: &mut egui::Ui, post: &Post) {
        if post.leaves == 0 || post.pinned || post.who == "private" || !post.hidden.is_empty() {
            return;
        }
        line(ui, |ui| {
            dim(ui, format!("Nobody has opened this yet. If that stays so, it leaves Community {}.", social::on_day(post.leaves)));
            if theme::mini_button_if(ui, !self.community.working("/v1/posts/keep"), "Keep it").clicked() {
                self.keep_posts(vec![post.id.clone()]);
            }
        });
    }

    pub(super) fn comments_side(&mut self, ui: &mut egui::Ui, o: &mut Open, mine: bool, high: f32, look: &Look) -> Option<Act> {
        if self.community.stale("comments", 60) {
            self.load_comments(&o.post.id, None);
        }
        let n = o.post.comments;
        ui.label(RichText::new(if n == 0 { "Comments".into() } else { format!("Comments · {n}") }).font(font_semi(14.0)).color(WHITE()));
        let ready = !o.said.list.is_empty() || self.community.fresh.contains_key("comments");
        let mut act = None;
        if ready && o.said.wall.is_empty() {
            let busy = self.community.working("/v1/posts/comment");
            let field = egui::TextEdit::multiline(&mut o.said.typed).hint_text("Write a comment").char_limit(LONGEST).desired_rows(2);
            let enter = self.cfg.account.enter_sends;
            let key = egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter);
            let field = if enter { field.return_key(key) } else { field };
            let r = ui.add_enabled(!busy, field.desired_width(f32::INFINITY));
            theme::named_field(&r, "Write a comment", &o.said.typed);
            let typed = !o.said.typed.trim().is_empty();
            let entered = enter && r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.is_none());
            let sent = typed && theme::mini_main(ui, "Send comment", PINK()).clicked();
            if (sent || entered) && typed && !busy {
                self.send_comment(o);
            }
        } else if ready {
            note(ui, &o.said.wall);
        }
        ui.add_space(4.0);
        let none = o.said.list.is_empty();
        if !self.list_line(ui, "comments", none) && none {
            return None;
        }
        if none {
            if o.said.wall.is_empty() {
                note(ui, "No comments yet.");
            }
            return None;
        }
        let me = self.accounts.me.as_ref().map(|m| m.key.clone()).unwrap_or_default();
        let (mut older, mut gone, mut report) = (None, None, None);
        egui::ScrollArea::vertical().id_salt("comments").max_height(high).auto_shrink([false, true]).show(ui, |ui| {
            for c in &o.said.list {
                ui.push_id(c.n, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let mut indent = 0.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().interact_size.y = 24.0;
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let left = ui.cursor().left();
                        let face = look::face(ui, &mut self.community.pics, &c.by, 10.0, look, None);
                        indent = ui.cursor().left() - left;
                        if face.clicked() | person_link(ui, &c.by) {
                            act = Some(Act::View(c.by.key.clone()));
                        }
                        ui.label(RichText::new(social::when(c.made)).font(font(11.5)).color(FAINT()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let r = theme::quiet_button(ui, RichText::new("…").font(font_bold(13.0)));
                            theme::named(&r, &format!("More about {}'s comment", c.by.shown()));
                            egui::Popup::menu(&r).show(|ui| {
                                if (mine || c.by.key == me) && ui.button("Delete comment").clicked() {
                                    gone = Some(c.n);
                                }
                                if c.by.key != me && ui.button("Report comment…").clicked() {
                                    report = Some((c.n, c.by.shown().to_string()));
                                }
                                if ui.button("Copy text").clicked() {
                                    ui.ctx().copy_text(c.text.clone());
                                }
                            });
                        });
                    });
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(indent);
                        ui.vertical(|ui| {
                            if let Some(link) = wrapped(ui, &c.text, 13.0, TEXT()) {
                                act = Some(Act::Follow(link));
                            }
                            if c.hidden {
                                note(ui, "Hidden while a report is checked. Only you can see it.");
                            }
                        });
                    });
                    ui.add_space(9.0);
                });
            }
            if o.said.more && theme::ghost_button_if(ui, !self.community.working("comments"), "Show older").clicked() {
                older = o.said.list.last().map(|c| c.n);
            }
        });
        if older.is_some() {
            self.load_comments(&o.post.id, older);
        }
        if let Some(n) = gone {
            self.delete_comment(o.post.id.clone(), n);
        }
        if let Some((n, name)) = report {
            self.open_report("comment", n.to_string(), format!("Report {name}'s comment"));
        }
        act
    }
}

pub(super) fn pick_friend(ui: &mut egui::Ui, friends: &[Card]) -> Option<Card> {
    let mut picked = None;
    let r = theme::ghost_button(ui, "Tag a friend").on_hover_text("Their name shows on the post once they agree");
    egui::Popup::menu(&r).show(|ui| {
        egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
            for f in friends {
                if ui.button(f.shown()).clicked() {
                    picked = Some(f.clone());
                }
            }
        });
    });
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(ns: &[i64], more: bool) -> Comments {
        let list = ns.iter().map(|n| Comment { n: *n, ..Default::default() }).collect();
        Comments { list, more, ..Default::default() }
    }

    fn ns(s: &Said) -> Vec<i64> {
        s.list.iter().map(|c| c.n).collect()
    }

    #[test]
    fn comments_join_without_doubles_or_ghosts() {
        let mut s = Said::default();
        s.take(page(&[9, 8, 7], true), false);
        s.take(page(&[7, 6, 5], false), true);
        assert_eq!((ns(&s), s.more), (vec![9, 8, 7, 6, 5], false));
        s.take(page(&[10, 9, 7], true), false);
        assert_eq!((ns(&s), s.more), (vec![10, 9, 7, 6, 5], false), "8 was deleted, and the older ones stay loaded");
        s.take(page(&[10], false), false);
        assert_eq!((ns(&s), s.more), (vec![10], false));
        s.take(page(&[], false), false);
        assert!(ns(&s).is_empty());
    }
}
