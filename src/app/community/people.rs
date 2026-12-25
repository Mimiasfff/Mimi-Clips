use super::look::{self, Look};
use super::*;
use crate::social::{Found, Link};

#[derive(Default)]
pub(super) struct Find {
    text: String,
    wanted: String,
    found: Option<Vec<Card>>,
}

#[derive(Default)]
pub(super) struct PersonView {
    own: bool,
    key: String,
    pub person: Option<Person>,
    nick: String,
    note: String,
    writing: bool,
}

fn rewritten(nick: &str, note: &str, person: &Person) -> bool {
    nick.trim() != person.card.nick || note.trim() != person.note
}

pub(super) enum Act {
    View(String),
    Message(Box<Card>),
    Add(String),
    Accept(String),
    Refuse(String),
    Remove(String, String),
    Block(String, String),
    Unblock(String),
    Report(String, String),
    Posts(Box<Card>),
    Follow(String),
    Copy(String),
    Moderate(String),
}

pub(super) fn wrapped(ui: &mut egui::Ui, text: &str, size: f32, colour: Color32) -> Option<String> {
    let links = social::links_in(text);
    if links.is_empty() {
        ui.add(egui::Label::new(RichText::new(text).font(font(size)).color(colour)).wrap().selectable(true));
        return None;
    }
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let mut rest = text;
        for link in links {
            let Some((before, after)) = rest.split_once(link) else { continue };
            if !before.is_empty() {
                ui.add(egui::Label::new(RichText::new(before).font(font(size)).color(colour)).selectable(true));
            }
            let shown = RichText::new(link).font(font(size)).color(BLUE()).underline();
            let resp = ui.add(egui::Label::new(shown).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                clicked = Some(link.to_string());
            }
            rest = after;
        }
        if !rest.is_empty() {
            ui.add(egui::Label::new(RichText::new(rest).font(font(size)).color(colour)).selectable(true));
        }
    });
    clicked
}

fn chip(ui: &mut egui::Ui, link: &Link, paper: &look::Paper) -> Option<Act> {
    let (name, [r, g, b]) = social::network_of(&link.kind).map_or(("Link", [150, 150, 150]), |n| (n.name, n.colour));
    let col = Color32::from_rgb(r, g, b);
    let shown: String = link.value.chars().take(28).collect();
    let g = ui.painter().layout_no_wrap(shown, font_semi(12.0), paper.text);
    let tag = ui.painter().layout_no_wrap(name.into(), font(10.5), paper.dim);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x.max(tag.size().x) + 30.0, 36.0), Sense::click());
    theme::named(&resp, &format!("{name}: {}", link.value));
    let p = ui.painter();
    p.rect_filled(rect, theme::corner(R_SM), paper.line.gamma_multiply(if resp.hovered() { 1.3 } else { 0.7 }));
    p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(8.0, 9.0), Vec2::new(5.0, 18.0)), theme::corner(3), col);
    p.galley(rect.min + Vec2::new(20.0, 3.0), tag, paper.dim);
    p.galley(rect.min + Vec2::new(20.0, 16.0), g, paper.text);
    match &link.url {
        Some(url) => resp.on_hover_text(url).on_hover_cursor(egui::CursorIcon::PointingHand).clicked().then(|| Act::Follow(url.clone())),
        None => resp.on_hover_text("Click to copy").clicked().then(|| Act::Copy(link.value.clone())),
    }
}

pub(super) fn profile_card(ui: &mut egui::Ui, pics: &mut Pictures, person: &Person, look: &Look, width: f32) -> Option<Act> {
    let paper = look::paper(&person.card, look);
    let back = paper.middle;
    let mut act = None;
    let size = ui.scope_id().with(("card", &person.card.key));
    let shape = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().min;
    let high = (width * 0.32).round();
    ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        let (art, _) = ui.allocate_exact_size(Vec2::new(width, high), Sense::hover());
        look::banner(ui, pics, person, art, theme::top_corners(R_LG), look);
        let r = 40.0;
        let c = Pos2::new(art.left() + 20.0 + r, art.bottom());
        ui.painter().circle_filled(c, r + 5.0, back);
        look::paint_face(ui, pics, &person.card, c, r, look, Some(back));
        if let Some(tall) = ui.data(|d| d.get_temp::<f32>(size)) {
            look::effect(ui, Rect::from_min_size(top, Vec2::new(width, tall)).shrink(2.0), &person.card, look);
        }
        egui::Frame::new().inner_margin(egui::Margin { left: 18, right: 18, top: 6, bottom: 16 }).show(ui, |ui| {
            ui.set_width(width - 36.0);
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.horizontal(|ui| {
                ui.set_min_height(34.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| look::all_badges(ui, &person.card));
            });
            look::name(ui, &person.card, 21.0, &Look { badges: false, ..*look }, back);
            ui.horizontal_wrapped(|ui| {
                let mut small = |text: String| ui.label(RichText::new(text).font(font(12.5)).color(paper.dim));
                if person.card.shown() != person.card.name {
                    small(person.card.name.clone());
                }
                if small(format!("ID {}", person.card.id)).on_hover_text("Click to copy").interact(Sense::click()).clicked() {
                    act = Some(Act::Copy(person.card.id.clone()));
                }
                if !person.pronouns.is_empty() {
                    ui.label(RichText::new(&person.pronouns).font(font(12.5)).color(paper.dim));
                }
            });
            if let Some(utc) = person.utc {
                let text = format!("Local time {}", social::local_time(utc));
                ui.label(RichText::new(text).font(font(12.5)).color(paper.dim));
                ui.ctx().request_repaint_after(Duration::from_secs(20));
            }
            let status = person.card.status();
            if !status.is_empty() {
                ui.label(RichText::new(status).font(font(13.0)).color(paper.text));
            }
            let part = |ui: &mut egui::Ui, text: &str| {
                ui.add_space(5.0);
                ui.label(RichText::new(text).font(font_bold(11.0)).color(paper.dim));
            };
            if person.stopped {
                note(ui, "This account is suspended.");
                return;
            }
            if person.limited {
                ui.add_space(4.0);
                ui.label(RichText::new("Only their friends can see the rest of this profile.").font(font(12.5)).color(paper.dim));
                return;
            }
            if !person.about.is_empty() {
                part(ui, "ABOUT ME");
                if let Some(link) = wrapped(ui, &person.about, 13.0, paper.text) {
                    act = Some(Act::Follow(link));
                }
            }
            if !person.top.is_empty() {
                part(ui, "MOST PLAYED");
                for game in person.top.iter().enumerate() {
                    top::line(ui, pics, game, &person.card, &paper, look);
                }
            }
            if !person.games.is_empty() {
                part(ui, "PLAYS");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(5.0);
                    for g in &person.games {
                        egui::Frame::new()
                            .fill(paper.line)
                            .corner_radius(theme::corner(255))
                            .inner_margin(egui::Margin::symmetric(9, 3))
                            .show(ui, |ui| ui.label(RichText::new(g).font(font_semi(11.5)).color(paper.text)));
                    }
                });
            }
            if !person.links.is_empty() {
                part(ui, "LINKS");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                    for l in &person.links {
                        act = chip(ui, l, &paper).or(act.take());
                    }
                });
            }
            ui.add_space(5.0);
            let mut foot = vec![format!("Joined {}", social::on_day(person.card.since))];
            if person.shared > 0 {
                foot.push(format!("{} {} in common", person.shared, if person.shared == 1 { "friend" } else { "friends" }));
            }
            ui.label(RichText::new(foot.join("  ·  ")).font(font(11.5)).color(paper.dim));
        });
    });
    let rect = Rect::from_min_max(top, Pos2::new(top.x + width, ui.min_rect().bottom()));
    let round = theme::corner(R_LG);
    let fill = if paper.top == paper.bottom {
        egui::Shape::rect_filled(rect, round, paper.top)
    } else {
        let mut mesh = egui::Mesh::default();
        let inner = rect.shrink2(Vec2::new(0.0, f32::from(round.nw)));
        mesh.colored_vertex(inner.left_top(), paper.top);
        mesh.colored_vertex(inner.right_top(), paper.top);
        mesh.colored_vertex(inner.left_bottom(), paper.bottom);
        mesh.colored_vertex(inner.right_bottom(), paper.bottom);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        let cap = |r: Rect, col: Color32| egui::Shape::rect_filled(r, round, col);
        let tall = f32::from(round.nw) * 2.0;
        egui::Shape::Vec(vec![
            cap(Rect::from_min_size(rect.min, Vec2::new(width, tall)), paper.top),
            cap(Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - tall), rect.max), paper.bottom),
            egui::Shape::mesh(mesh),
        ])
    };
    ui.painter().set(shape, fill);
    ui.data_mut(|d| d.insert_temp(size, rect.height()));
    theme::stroke_rect(ui.painter(), rect, R_LG, Stroke::new(1.0, LINE()));
    act
}

pub(super) fn row(
    ui: &mut egui::Ui,
    pics: &mut Pictures,
    card: &Card,
    look: &Look,
    friend: bool,
    buttons: impl FnOnce(&mut egui::Ui),
) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let resp = ui.interact(rect, ui.scope_id().with(("person", &card.key)), Sense::click());
    theme::named(&resp, &format!("{}'s profile", card.shown()));
    let hovered = resp.contains_pointer();
    let back = if hovered { BG2() } else { BG1() };
    ui.painter().rect_filled(rect, theme::corner(R_MD), back);
    look::plate(ui, rect, card, look);
    let mut inside =
        ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(10.0, 4.0))).layout(Layout::right_to_left(Align::Center)));
    inside.scope(buttons);
    let right = inside.min_rect().left();
    let c = Pos2::new(rect.left() + 34.0, rect.center().y);
    look::paint_face(ui, pics, card, c, 19.0, look, friend.then_some(back));
    let left = rect.left() + 66.0;
    let most = (right - left - 10.0).max(40.0);
    let status = if friend {
        let s = card.status();
        if s.is_empty() { card.presence().label().to_string() } else { s }
    } else {
        format!("ID {}", card.id)
    };
    look::paint_name(ui, card, Pos2::new(left, rect.center().y - 9.0), 14.5, most, look, back);
    theme::one_line(ui.painter(), Pos2::new(left, rect.center().y + 11.0), &status, font(12.0), DIM(), most);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

impl App {
    pub(super) fn open_person(&mut self, key: &str) {
        self.community.person = Some(PersonView { key: key.to_string(), ..Default::default() });
        self.load_person(key);
    }

    pub(super) fn preview_profile(&mut self) {
        self.community.person = Some(PersonView { own: true, ..Default::default() });
        if self.community.stale("profile", 120) {
            self.load_profile();
        }
    }

    fn load_person(&mut self, key: &str) {
        let (path, which) = (social::address("/v1/person", &[("key", key)]), key.to_string());
        self.ask(
            "person",
            key,
            move |c| c.get::<Person>(&path),
            move |app, person| {
                if let Some(v) = app.community.person.as_mut().filter(|v| v.key == which) {
                    if v.person.as_ref().is_none_or(|old| !rewritten(&v.nick, &v.note, old)) {
                        v.nick.clone_from(&person.card.nick);
                        v.note.clone_from(&person.note);
                    }
                    v.person = Some(person);
                }
            },
        );
    }

    pub(super) fn do_act(&mut self, act: Act) {
        let again = |app: &mut App, key: &str| {
            app.load_friends();
            app.community.fresh.remove("history");
            if app.community.person.as_ref().is_some_and(|p| p.key == key) {
                app.load_person(key);
            }
        };
        match act {
            Act::View(key) => self.open_person(&key),
            Act::Message(card) => self.open_chat(*card),
            Act::Add(key) => {
                self.ask(
                    "/v1/friends/ask",
                    &key.clone(),
                    {
                        let key = key.clone();
                        move |c| c.act("/v1/friends/ask", json!({ "key": key }))
                    },
                    move |app, v| {
                        let friends = v["relation"] == "friend";
                        app.toast(if friends { "You're friends now" } else { "Friend request sent" }, GREEN());
                        again(app, &key);
                    },
                );
            }
            Act::Accept(key) => self.tell_server("/v1/friends/accept", &key.clone(), json!({ "key": key }), move |app| again(app, &key)),
            Act::Refuse(key) => self.tell_server("/v1/friends/refuse", &key.clone(), json!({ "key": key }), move |app| again(app, &key)),
            Act::Unblock(key) => self.tell_server("/v1/unblock", &key.clone(), json!({ "key": key }), move |app| {
                app.toast("Unblocked", WHITE());
                again(app, &key);
            }),
            Act::Remove(key, name) => {
                self.sure(format!("Remove {name}?"), "You won't be friends any more. They aren't told.", "Remove", move |app| {
                    app.tell_server("/v1/friends/remove", &key.clone(), json!({ "key": key }), move |app| again(app, &key));
                });
            }
            Act::Block(key, name) => {
                let text = "They can't see your profile or posts, message you or ask to be friends. They aren't told. In groups you're both in, you won't see what they write, but they still see you.";
                self.sure(format!("Block {name}?"), text, "Block", move |app| {
                    app.tell_server("/v1/block", &key.clone(), json!({ "key": key }), move |app| {
                        app.toast("Blocked", WHITE());
                        app.drop_posts_of(&key);
                        again(app, &key);
                    });
                });
            }
            Act::Report(key, name) => self.open_report("person", key, format!("Report {name}")),
            Act::Posts(card) => {
                (self.community.person, self.community.open) = (None, None);
                self.community.tab = FirstPage::Posts;
                self.show_posts_of(*card);
            }
            Act::Follow(link) => self.follow(&link),
            Act::Moderate(key) => self.moderate(&key),
            Act::Copy(text) => {
                self.ctx.copy_text(text);
                self.toast("Copied", GREEN());
            }
        }
    }

    pub(super) fn person_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut view) = self.community.person.take() else { return };
        let slot = if view.own { "profile" } else { "person" };
        if view.own {
            if self.community.mine.is_none() && self.community.stale(slot, 0) {
                self.load_profile();
            }
        } else if view.person.is_none() && self.community.stale(slot, 0) {
            self.load_person(&view.key);
        }
        let look = self.look();
        let team = self.on_team() && self.cfg.account.moderation;
        let (mut act, mut save, mut edit, mut close) = (None, false, false, false);
        let shown = theme::modal(ctx, "person", 0, |ui| {
            let width = (ctx.content_rect().width() - 32.0).clamp(180.0, 380.0);
            ui.set_width(width);
            let source = if view.own { &self.community.mine } else { &view.person };
            let Some(person) = source else {
                egui::Frame::new().inner_margin(egui::Margin::same(20)).show(ui, |ui| {
                    ui.set_width(width - 40.0);
                    self.list_line(ui, slot, true);
                    close = theme::ghost_button(ui, "Close").clicked();
                });
                return;
            };
            let tall = ctx.content_rect().height() - 60.0;
            ui.set_max_height(tall);
            let foot = ui.scope_id().with("foot");
            let under = ui.data(|d| d.get_temp::<f32>(foot)).unwrap_or(70.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical().id_salt(&person.card.key).max_height((tall - under).max(120.0)).show(ui, |ui| {
                act = profile_card(ui, &mut self.community.pics, person, &look, width);
            });
            let own = view.own || person.relation == Relation::You;
            let below = egui::Frame::new().inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(width - 24.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().interact_size.y = 38.0;
                    let key = &person.card.key;
                    let name = person.card.shown().to_string();
                    if own {
                        edit = theme::primary_button(ui, "Edit profile", PINK(), true).clicked();
                        close = theme::ghost_button(ui, "Close").clicked();
                        return;
                    }
                    if person.blocked {
                        if theme::ghost_button(ui, "Unblock").clicked() {
                            act = Some(Act::Unblock(key.clone()));
                        }
                    } else {
                        match person.relation {
                            Relation::Friend => {
                                if theme::primary_button(ui, "Message", PINK(), true).clicked() {
                                    act = Some(Act::Message(Box::new(person.card.clone())));
                                }
                            }
                            Relation::Asking => {
                                if theme::primary_button(ui, "Accept", GREEN(), true).clicked() {
                                    act = Some(Act::Accept(key.clone()));
                                }
                                if theme::ghost_button(ui, "No thanks").clicked() {
                                    act = Some(Act::Refuse(key.clone()));
                                }
                            }
                            Relation::Asked => {
                                if theme::ghost_button(ui, "Cancel request").clicked() {
                                    act = Some(Act::Refuse(key.clone()));
                                }
                            }
                            _ => {
                                if theme::primary_button(ui, "Add friend", GREEN(), !person.stopped).clicked() {
                                    act = Some(Act::Add(key.clone()));
                                }
                                if theme::ghost_button(ui, "Message").clicked() {
                                    act = Some(Act::Message(Box::new(person.card.clone())));
                                }
                            }
                        }
                        if theme::ghost_button(ui, "Posts").clicked() {
                            act = Some(Act::Posts(Box::new(person.card.clone())));
                        }
                    }
                    theme::menu(ui, "More", "More", |ui| {
                        if ui.button("Nickname and note…").clicked() {
                            view.writing = true;
                        }
                        if person.relation == Relation::Friend && ui.button("Remove friend").clicked() {
                            act = Some(Act::Remove(key.clone(), name.clone()));
                        }
                        if !person.blocked && ui.button("Block").clicked() {
                            act = Some(Act::Block(key.clone(), name.clone()));
                        }
                        if ui.button("Report").clicked() {
                            act = Some(Act::Report(key.clone(), name.clone()));
                        }
                        if team && ui.button("Moderate…").clicked() {
                            act = Some(Act::Moderate(key.clone()));
                        }
                    });
                });
                if !own && (view.writing || !person.note.is_empty()) {
                    ui.add_space(4.0);
                    ui.label(RichText::new("Only you can see these").font(font(12.0)).color(DIM()));
                    ui.add(egui::TextEdit::singleline(&mut view.nick).hint_text("Nickname").char_limit(32).desired_width(f32::INFINITY));
                    let field = egui::TextEdit::multiline(&mut view.note).hint_text("Note").char_limit(500).desired_rows(2);
                    ui.add(field.desired_width(f32::INFINITY));
                    save = rewritten(&view.nick, &view.note, person) && theme::ghost_button(ui, "Save").clicked();
                }
            });
            ui.data_mut(|d| d.insert_temp(foot, below.response.rect.height()));
        });
        if edit {
            self.open_my_profile();
            return;
        }
        if save {
            let (key, nick, text) = (view.key.clone(), view.nick.trim().to_string(), view.note.trim().to_string());
            let body = json!({ "key": key, "nick": nick, "text": text });
            self.tell_server("/v1/note", &key.clone(), body, move |app| {
                app.community.everyone(&key, |c| c.nick.clone_from(&nick));
                if let Some(p) = app.community.person.as_mut().filter(|p| p.key == key).and_then(|p| p.person.as_mut()) {
                    p.note = text;
                }
                app.toast("Saved", GREEN());
            });
        }
        let leaves = matches!(act, Some(Act::Message(_) | Act::Posts(_) | Act::Report(..) | Act::Moderate(_)));
        let covered = self.community.confirm.is_some() || self.community.link.is_some() || self.community.report.is_some();
        if !(close || leaves || (shown.should_close() && !covered)) {
            self.community.person = Some(view);
        }
        if let Some(act) = act {
            self.do_act(act);
        }
    }

    fn find_people(&mut self) {
        let path = social::address("/v1/people", &[("q", &self.community.find.wanted)]);
        self.ask("found", "", move |c| c.get::<Found>(&path), |app, f| app.community.find.found = Some(f.people));
    }

    pub(super) fn friends_tab(&mut self, ui: &mut egui::Ui) {
        if self.community.stale("friends", 120) {
            self.load_friends();
        }
        let find = &self.community.find;
        if !find.wanted.is_empty() && find.found.is_none() && self.community.stale("found", 0) {
            self.find_people();
        }
        let look = self.look();
        let mut act = None;
        theme::page(ui, egui::ScrollArea::vertical().id_salt("friends"), |ui| {
            ui.set_max_width(820.0_f32.min(ui.available_width()));
            ui.spacing_mut().item_spacing.y = 8.0;
            box_of(ui, "Add a friend", |ui| {
                ui.horizontal(|ui| {
                    let field = egui::TextEdit::singleline(&mut self.community.find.text).hint_text("Their user ID or name").char_limit(40);
                    let r = ui.add(field.desired_width(260.0));
                    let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if theme::ghost_button(ui, "Find").clicked() || go {
                        let find = &mut self.community.find;
                        (find.wanted, find.found) = (find.text.trim().to_string(), None);
                        self.community.failed.remove("found");
                    }
                    if self.community.find.found.is_some() && theme::ghost_button(ui, "Clear").clicked() {
                        self.community.find = Find::default();
                    }
                    if let Some(id) = self.accounts.me.as_ref().map(|m| m.id.clone()) {
                        ui.add_space(10.0);
                        ui.label(RichText::new("Yours is").color(DIM()));
                        if ui.link(RichText::new(&id).font(font_semi(14.0))).on_hover_text("Click to copy").clicked() {
                            act = Some(Act::Copy(id));
                        }
                    }
                });
                if !self.list_line(ui, "found", self.community.find.found.is_none()) {
                    return;
                }
                let Some(found) = &self.community.find.found else { return };
                if found.is_empty() {
                    note(ui, "Nobody found. Check the ID, or ask them for it. People can choose not to show up by name.");
                }
                let circle = self.community.circle.as_ref();
                for card in found {
                    let has = |list: Option<&Vec<Card>>| list.is_some_and(|l| l.iter().any(|c| c.key == card.key));
                    let clicked = row(ui, &mut self.community.pics, card, &look, false, |ui| {
                        if has(circle.map(|c| &c.friends)) {
                            ui.label(RichText::new("Friend").color(DIM()));
                        } else if has(circle.map(|c| &c.asked)) {
                            ui.label(RichText::new("Asked").color(DIM()));
                        } else if theme::ghost_button(ui, "Add friend").clicked() {
                            act = Some(Act::Add(card.key.clone()));
                        }
                    });
                    if clicked && act.is_none() {
                        act = Some(Act::View(card.key.clone()));
                    }
                }
            });
            if !self.list_line(ui, "friends", self.community.circle.is_none()) {
                return;
            }
            let Some(circle) = &self.community.circle else { return };
            let pics = &mut self.community.pics;
            if !circle.asking.is_empty() {
                theme::section_title(ui, "Want to be friends");
                for card in &circle.asking {
                    let clicked = row(ui, pics, card, &look, false, |ui| {
                        ui.spacing_mut().interact_size.y = 38.0;
                        if theme::ghost_button(ui, "No thanks").clicked() {
                            act = Some(Act::Refuse(card.key.clone()));
                        }
                        if theme::primary_button(ui, "Accept", GREEN(), true).clicked() {
                            act = Some(Act::Accept(card.key.clone()));
                        }
                    });
                    if clicked && act.is_none() {
                        act = Some(Act::View(card.key.clone()));
                    }
                }
                ui.add_space(8.0);
            }
            let online = circle.friends.iter().filter(|f| f.presence() != social::Presence::Offline).count();
            theme::section_title(ui, &format!("Friends · {} · {online} online", circle.friends.len()));
            if circle.friends.is_empty() {
                note(ui, "Nobody yet. Give your friends your user ID, or add them with theirs.");
            }
            for card in &circle.friends {
                let clicked = row(ui, pics, card, &look, true, |ui| {
                    theme::menu(ui, "•••", "Options for this friend", |ui| {
                        let name = card.shown().to_string();
                        if ui.button("See their posts").clicked() {
                            act = Some(Act::Posts(Box::new(card.clone())));
                        }
                        if ui.button("Remove friend").clicked() {
                            act = Some(Act::Remove(card.key.clone(), name.clone()));
                        }
                        if ui.button("Block").clicked() {
                            act = Some(Act::Block(card.key.clone(), name.clone()));
                        }
                        if ui.button("Report").clicked() {
                            act = Some(Act::Report(card.key.clone(), name));
                        }
                    });
                    if theme::ghost_button(ui, "Message").clicked() {
                        act = Some(Act::Message(Box::new(card.clone())));
                    }
                });
                if clicked && act.is_none() {
                    act = Some(Act::View(card.key.clone()));
                }
            }
            if !circle.asked.is_empty() {
                ui.add_space(8.0);
                theme::section_title(ui, "Waiting for an answer");
                for card in &circle.asked {
                    row(ui, pics, card, &look, false, |ui| {
                        if theme::ghost_button(ui, "Cancel").clicked() {
                            act = Some(Act::Refuse(card.key.clone()));
                        }
                    });
                }
            }
            if !circle.blocked.is_empty() {
                ui.add_space(8.0);
                egui::CollapsingHeader::new(format!("Blocked · {}", circle.blocked.len())).id_salt("blocked").show(ui, |ui| {
                    for card in &circle.blocked {
                        row(ui, pics, card, &look, false, |ui| {
                            if theme::ghost_button(ui, "Unblock").clicked() {
                                act = Some(Act::Unblock(card.key.clone()));
                            }
                        });
                    }
                });
            }
            ui.add_space(20.0);
        });
        if let Some(act) = act {
            self.do_act(act);
        }
    }
}
