use super::*;

impl App {
    fn load_folks(&mut self, older: bool) {
        let s = &self.community.staff;
        let path = social::address("/v1/staff/people", &[("q", &s.wanted), ("show", s.show), ("skip", &s.people.skip(older))]);
        self.ask(
            "folks",
            "",
            move |c| c.get::<staff::People>(&path),
            move |app, got| app.community.staff.people.take(got.people, got.more, older, |a, b| a.face.card.key == b.face.card.key),
        );
    }

    pub(super) fn open_record(&mut self, key: &str) {
        let s = &mut self.community.staff;
        s.put_away();
        s.desk = Desk::People;
        s.pictures = false;
        s.person = Some(Looking { key: key.to_string(), record: None });
        self.load_record();
    }

    fn load_record(&mut self) {
        let Some(key) = self.community.staff.person.as_ref().map(|p| p.key.clone()) else { return };
        let path = social::address("/v1/staff/person", &[("key", &key)]);
        self.ask(
            "record",
            &key.clone(),
            move |c| c.get::<Record>(&path),
            move |app, mut r| {
                let Some(p) = app.community.staff.person.as_mut().filter(|p| p.key == key) else { return };
                if let (Some(old), Some(last)) = (p.record.take().filter(|_| r.more), r.posts.last().map(|p| p.n))
                    && old.posts.last().is_some_and(|p| p.n < last)
                {
                    r.more = old.more;
                    r.posts.extend(old.posts.into_iter().filter(|p| p.n < last));
                }
                p.record = Some(Box::new(r));
            },
        );
    }

    pub(super) fn older_posts(&mut self) {
        let Some(p) = &self.community.staff.person else { return };
        let Some(last) = p.record.as_ref().and_then(|r| r.posts.last()).map(|p| p.n) else { return };
        let key = p.key.clone();
        let path = social::address("/v1/staff/posts", &[("key", &key), ("before", &last.to_string())]);
        self.ask(
            "record",
            &key.clone(),
            move |c| c.get::<Page>(&path),
            move |app, got| {
                let person = app.community.staff.person.as_mut().filter(|p| p.key == key);
                if let Some(r) = person.and_then(|p| p.record.as_mut()) {
                    r.posts.extend(got.posts.into_iter().filter(|p| p.n < last));
                    r.more = got.more;
                }
            },
        );
    }

    pub(super) fn people_desk(&mut self, ui: &mut egui::Ui, about: &Overview) {
        if self.community.staff.person.is_some() {
            return self.record_view(ui);
        }
        if self.community.stale("folks", self.community.staff.people.secs()) {
            self.load_folks(false);
        }
        let (mut again, mut older, mut open) = (false, false, None);
        ui.horizontal_wrapped(|ui| {
            let s = &mut self.community.staff;
            let field = egui::TextEdit::singleline(&mut s.typed).hint_text("User ID or name").char_limit(40).desired_width(200.0);
            let r = ui.add(field);
            let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if theme::ghost_button(ui, "Find").clicked() || go {
                s.wanted = s.typed.trim().to_string();
                again = true;
            }
            ui.add_space(8.0);
            for (word, label) in [("", "Most reported"), ("stopped", "Suspended"), ("new", "Newest")] {
                if word == "new" && !about.may.team {
                    continue;
                }
                if theme::choice(ui, label, s.wanted.is_empty() && s.show == word).clicked() {
                    s.show = word;
                    (s.typed, s.wanted) = Default::default();
                    again = true;
                }
            }
        });
        if again {
            self.community.staff.people = Pages::default();
            self.community.failed.remove("folks");
            self.load_folks(false);
        }
        ui.add_space(6.0);
        let look = self.staff_look();
        theme::page(ui, egui::ScrollArea::vertical().id_salt("folks"), |ui| {
            ui.set_max_width(820.0_f32.min(ui.available_width()));
            ui.spacing_mut().item_spacing.y = 8.0;
            if !self.list_line(ui, "folks", !self.community.staff.people.loaded) {
                return;
            }
            let Community { staff: s, pics, .. } = &mut self.community;
            if s.people.loaded && s.people.all.is_empty() {
                let text = match (s.wanted.is_empty(), s.show) {
                    (false, _) => "Nobody found. Check the ID, or the start of their name.",
                    (_, "stopped") => "Nobody is suspended.",
                    (_, "") => "Nobody has been reported yet.",
                    _ => "Nobody yet.",
                };
                note(ui, text);
            }
            for p in &s.people.all {
                let clicked = people::row(ui, pics, &p.face.card, &look, false, |ui| {
                    if p.reports.n > 0 {
                        dim(ui, how_many(p.reports));
                    }
                    marks(ui, p.face.role, p.face.stopped);
                });
                if clicked {
                    open = Some(p.face.card.key.clone());
                }
            }
            older = s.people.more && theme::ghost_button(ui, "Show more").clicked();
        });
        if older {
            self.load_folks(true);
        }
        if let Some(key) = open {
            self.open_record(&key);
        }
    }

    fn record_view(&mut self, ui: &mut egui::Ui) {
        if theme::ghost_button(ui, "‹  Everyone").clicked() {
            self.community.staff.put_away();
            self.community.staff.person = None;
            return;
        }
        ui.add_space(6.0);
        if self.community.stale("record", 60) {
            self.load_record();
        }
        let Some(key) = self.community.staff.person.as_ref().map(|p| p.key.clone()) else { return };
        let Some(r) = self.community.staff.person.as_mut().and_then(|p| p.record.take()) else {
            self.list_line(ui, "record", true);
            return;
        };
        let look = self.record_look();
        let mut want = None;
        theme::page(ui, egui::ScrollArea::vertical().id_salt(("record", &key)), |ui| {
            if ui.available_width() > 700.0 {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(300.0);
                        want = self.record_card(ui, &r, &look, 300.0);
                    });
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        want = self.record_facts(ui, &r).or(want.take());
                    });
                });
            } else {
                want = self.record_card(ui, &r, &look, ui.available_width().min(380.0));
                ui.add_space(10.0);
                want = self.record_facts(ui, &r).or(want.take());
            }
            want = self.record_posts(ui, &r, &look).or(want.take());
            ui.add_space(20.0);
        });
        if let Some(Want::Do(what)) = want {
            let face = Face { card: r.person.card.clone(), role: r.role, stopped: r.hold.is_some() };
            self.community.staff.deed = Some(Deed::on(what, Some(&face), r.may));
        } else if let Some(want) = want {
            self.staff_wants(want);
        }
        if let Some(p) = self.community.staff.person.as_mut().filter(|p| p.key == key) {
            p.record = Some(r);
        }
    }

    fn record_card(&mut self, ui: &mut egui::Ui, r: &Record, look: &Look, width: f32) -> Option<Want> {
        let act = people::profile_card(ui, &mut self.community.pics, &r.person, look, width);
        let has_some = r.person.card.avatar.is_some() || r.person.banner.is_some() || !r.posts.is_empty();
        if !look.pictures && has_some {
            ui.add_space(6.0);
            if theme::mini_button(ui, "Show pictures").on_hover_text("Pictures stay hidden here until you ask for them").clicked() {
                return Some(Want::Pictures);
            }
        }
        act.map(Want::Act)
    }

    fn record_facts(&mut self, ui: &mut egui::Ui, r: &Record) -> Option<Want> {
        let mut want = None;
        box_of(ui, "", |ui| {
            words_in_a_row(ui, |ui| {
                marks(ui, r.role, r.hold.is_some());
                if r.young {
                    theme::pill(ui, "Under 18", BG0(), WHITE());
                }
                dim(ui, format!("Account {} · joined {}", r.number, social::on_day(r.made)));
            });
            if let Some(h) = &r.hold {
                ui.label(RichText::new(until(h)).font(font_semi(13.5)).color(PINK()));
                ui.add(egui::Label::new(&h.why).wrap().selectable(true));
            }
            dim(
                ui,
                format!(
                    "{} about them · {} sent by them",
                    some(r.reports.len(), "report", "reports"),
                    some(r.sent.n as usize, "report", "reports")
                ),
            );
            ui.add_space(4.0);
            let me = self.accounts.me.as_ref().is_some_and(|m| m.key == r.person.card.key);
            if !r.may.warn {
                note(ui, if me { "This is you." } else { "They're on the team, so you can't decide anything about them." });
                return;
            }
            ui.horizontal_wrapped(|ui| {
                let picked = r.person.card.id != r.number.to_string();
                want = person_buttons(ui, r.may, r.hold.is_some(), picked, r.role, r.young).map(Want::Do);
            });
        });
        if !r.reports.is_empty() {
            box_of(ui, "Reports about them", |ui| {
                for past in &r.reports {
                    if past_line(ui, past) {
                        want = Some(Want::Case(past.id));
                    }
                }
            });
        }
        if !r.record.is_empty() {
            theme::section_title(ui, "What the team did");
            for e in &r.record {
                want = entry_box(ui, e, false).or(want.take());
            }
            ui.add_space(8.0);
        }
        want
    }

    fn record_posts(&mut self, ui: &mut egui::Ui, r: &Record, look: &Look) -> Option<Want> {
        let mut want = None;
        ui.add_space(8.0);
        theme::section_title(ui, "Posts");
        note(ui, "Only posts for everyone, and ones that were reported or taken down.");
        if r.posts.is_empty() {
            note(ui, "There are none.");
            return None;
        }
        if look.pictures {
            let covers = r
                .posts
                .iter()
                .filter(|p| !p.hidden.is_empty())
                .filter_map(|p| p.cover.as_ref().or(p.file.as_ref().filter(|_| p.is_theme())));
            self.community.staff.shown.extend(covers.filter_map(|c| files::name_of(&c.url)).map(str::to_string));
        }
        let (cols, size) = feed::room(ui);
        for row in r.posts.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = theme::GAP;
                for post in row {
                    let skin = self.theme_look(ui.ctx(), post, look.pictures);
                    let shape = feed::Shape { size, mine: false, badge: true, counts: (false, false) };
                    if feed::card(ui, &mut self.community.pics, post, look, shape, skin.as_deref()).clicked() {
                        want = Some(Want::Post(Box::new(post.clone())));
                    }
                }
            });
            ui.add_space(theme::GAP - ui.spacing().item_spacing.y);
        }
        if r.more && theme::ghost_button(ui, "Show older").clicked() {
            want = Some(Want::OlderPosts);
        }
        want
    }

    pub(super) fn staff_post_dialog(&mut self, ctx: &egui::Context) {
        let Some(post) = self.community.staff.post.take() else { return };
        let may = self.community.staff.person.as_ref().and_then(|p| p.record.as_ref()).map(|r| r.may).unwrap_or_default();
        let look = self.record_look();
        let (mut close, mut what, mut link) = (false, None, None);
        let shown = theme::dialog(ctx, "staff-post", 640.0, |ui| {
            ui.label(RichText::new(share::title(&post)).font(font_bold(17.0)).color(WHITE()));
            dim(ui, format!("{} · {}", post.by.shown(), social::when(post.made)));
            if post.is_held() {
                note(ui, &post.hidden);
            } else if !post.hidden.is_empty() {
                note(ui, &format!("Taken down: {}", post.hidden));
            }
            link = self.post_inside(ui, &post, &look);
            if post.kind == "config" {
                note(ui, "This is only the start of the file.");
            }
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                if may.posts {
                    let down = !post.hidden.is_empty();
                    if (!down || post.is_held()) && theme::primary_button(ui, "Take it down", RED(), true).clicked() {
                        what = Some(What::Down(post.id.clone()));
                    }
                    if down && theme::primary_button(ui, "Put it back up", GREEN(), true).clicked() {
                        what = Some(What::Up(post.id.clone()));
                    }
                }
                close = theme::ghost_button(ui, "Close").clicked();
            });
        });
        if let Some(what) = what {
            let face = Face { card: post.by.clone(), ..Default::default() };
            self.community.staff.deed = Some(Deed::on(what, Some(&face), may));
        }
        if let Some(link) = link {
            self.follow(&link);
        }
        let covered = self.community.staff.deed.is_some() || self.community.link.is_some();
        if close || (shown.should_close() && !covered) {
            self.community.staff.put_away();
        } else {
            self.community.staff.post = Some(post);
        }
    }
}
