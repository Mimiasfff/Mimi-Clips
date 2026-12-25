use super::*;

fn case_foot(ui: &mut egui::Ui, r: &Report) -> egui::InnerResponse<Option<Want>> {
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = theme::TALL;
        case_buttons(ui, r)
    })
}

fn case_buttons(ui: &mut egui::Ui, r: &Report) -> Option<Want> {
    let mut what = None;
    if let Some(post) = r.post.as_ref().filter(|_| r.may.posts) {
        if post.hidden.is_empty() || r.held {
            if theme::primary_button(ui, "Take it down", RED(), true).clicked() {
                what = Some(What::Down(post.id.clone()));
            }
        } else if theme::primary_button(ui, "Put it back up", GREEN(), true).clicked() {
            what = Some(What::Up(post.id.clone()));
        }
    }
    let message = r.copies.first().and_then(|k| k.messages.last()).filter(|m| m.there && r.may.posts);
    if let Some(m) = message
        && theme::primary_button(ui, "Remove message", RED(), true).clicked()
    {
        what = Some(What::Remove(m.n));
    }
    if r.comment > 0 && r.may.posts && theme::primary_button(ui, "Remove comment", RED(), true).clicked() {
        what = Some(What::Comment);
    }
    if r.closed == 0 && theme::ghost_button(ui, "Nothing wrong").on_hover_text("Close the report and leave everything as it is").clicked() {
        what = Some(What::Close);
    }
    if let Some(f) = &r.about {
        let picked = f.card.id.bytes().any(|b| !b.is_ascii_digit());
        what = person_buttons(ui, r.may, f.stopped, picked, f.role, false).or(what);
    }
    what.map(Want::Do)
}

fn case_row(ui: &mut egui::Ui, pics: &mut Pictures, case: &Case, on: bool, look: &Look) -> bool {
    let high = if case.title.is_empty() { 58.0 } else { 76.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), high), Sense::click());
    let title = titled(&case.kind, case.about.as_ref());
    theme::named(&resp, &if case.title.is_empty() { title.clone() } else { format!("{title}: {}", case.title) });
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let back = if on {
        BG3()
    } else if resp.contains_pointer() {
        BG2()
    } else {
        BG1()
    };
    ui.painter().rect_filled(rect, theme::corner(R_MD), back);
    let c = Pos2::new(rect.left() + 28.0, rect.center().y);
    let nobody = Card { name: "?".into(), ..Default::default() };
    look::paint_face(ui, pics, case.about.as_ref().map_or(&nobody, |f| &f.card), c, 17.0, look, None);
    let (p, left) = (ui.painter(), rect.left() + 56.0);
    let most = rect.right() - left - if case.n > 1 { 40.0 } else { 12.0 };
    theme::one_line(p, Pos2::new(left, rect.top() + 19.0), &title, font_semi(14.0), WHITE(), most);
    if !case.title.is_empty() {
        theme::one_line(p, Pos2::new(left, rect.center().y), &case.title, font(12.5), TEXT(), most);
    }
    let reasons: Vec<&str> = case.reasons.iter().map(|r| short(r)).collect();
    let when = social::when(if case.closed > 0 { case.closed } else { case.made });
    let serious = case.closed == 0 && case.reasons.iter().any(|r| staff::is_serious(r));
    let line = format!("{} · {when}", reasons.join(", "));
    theme::one_line(p, Pos2::new(left, rect.bottom() - 19.0), &line, font(12.0), if serious { PINK() } else { DIM() }, most);
    if case.n > 1 {
        let at = Pos2::new(rect.right() - 20.0, rect.center().y);
        p.circle_filled(at, 9.5, if case.closed > 0 { FAINT() } else { PINK() });
        p.text(at, egui::Align2::CENTER_CENTER, case.n.min(99).to_string(), font_bold(10.5), BG0());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub(super) fn past_line(ui: &mut egui::Ui, r: &Past) -> bool {
    let mut open = false;
    words_in_a_row(ui, |ui| {
        open = small_link(ui, &format!("{}: {}", kind_name(&r.kind), short(&r.reason).to_lowercase()));
        dim(ui, social::when(r.made));
        if r.closed == 0 {
            theme::pill(ui, "Still open", BG0(), PINK());
        } else {
            dim(ui, format!("· {}", r.outcome));
        }
    });
    open
}

fn said_so(ui: &mut egui::Ui, kept: &Kept) {
    let lines = [
        ("Name", kept.name.clone()),
        ("ID", kept.id.clone()),
        ("Status", kept.status.clone()),
        ("Pronouns", kept.pronouns.clone()),
        ("About me", kept.about.clone()),
        ("Games", kept.games.join(", ")),
    ];
    egui::Grid::new("kept-profile").num_columns(2).spacing(Vec2::new(16.0, 6.0)).show(ui, |ui| {
        for (label, text) in lines.iter().filter(|(_, text)| !text.is_empty()) {
            dim(ui, *label);
            ui.add(egui::Label::new(RichText::new(text).font(font(13.5)).color(TEXT())).wrap().selectable(true));
            ui.end_row();
        }
    });
}

fn config_box(ui: &mut egui::Ui, name: &str, text: &str, high: f32) {
    ui.label(RichText::new(name).font(mono(12.0)).color(DIM()));
    egui::Frame::new().fill(BG0()).corner_radius(theme::corner(R_MD)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        egui::ScrollArea::both().id_salt("kept-config").max_height(high).auto_shrink([false, true]).show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(text).font(mono(12.0)).color(TEXT())).selectable(true).extend());
        });
    });
}

fn covered_file(ui: &mut egui::Ui, f: &Attached, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.min(420.0), 96.0), Sense::click());
    let text = if f.is_video() { format!("Show the clip · {}", media::human_time(f.secs)) } else { "Show the picture".into() };
    theme::named(&resp, if f.is_video() { "Show the clip" } else { "Show the picture" });
    let p = ui.painter();
    p.rect_filled(rect, theme::corner(R_MD), if resp.contains_pointer() { BG3() } else { BG0() });
    theme::stroke_rect(p, rect, R_MD, Stroke::new(1.0, LINE()));
    let icon = if f.is_video() { Icon::Play } else { Icon::Picture };
    icons::paint(p, icon, rect.center() - Vec2::new(0.0, 14.0), 22.0, DIM());
    p.text(rect.center() + Vec2::new(0.0, 18.0), egui::Align2::CENTER_CENTER, text, font_semi(13.0), TEXT());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

impl App {
    fn load_cases(&mut self, older: bool) {
        let s = &self.community.staff;
        let state = if s.closed { "closed" } else { "open" };
        let path = social::address("/v1/staff/reports", &[("state", state), ("skip", &s.cases.skip(older))]);
        self.ask(
            "cases",
            "",
            move |c| c.get::<Cases>(&path),
            move |app, got| app.community.staff.cases.take(got.reports, got.more, older, |a, b| a.id == b.id),
        );
    }

    pub(super) fn open_case(&mut self, id: i64) {
        let s = &mut self.community.staff;
        s.put_away();
        s.desk = Desk::Reports;
        s.case = Some(Chosen { id, copy: 0, report: None });
        self.load_case();
    }

    fn load_case(&mut self) {
        let Some(id) = self.community.staff.case.as_ref().map(|c| c.id) else { return };
        let path = social::address("/v1/staff/report", &[("id", &id.to_string())]);
        self.ask(
            "case",
            &id.to_string(),
            move |c| c.get::<Report>(&path),
            move |app, r| {
                if let Some(c) = app.community.staff.case.as_mut().filter(|c| c.id == id) {
                    c.id = r.id;
                    c.report = Some(Box::new(r));
                }
            },
        );
    }

    pub(super) fn reports_desk(&mut self, ui: &mut egui::Ui) {
        if self.community.stale("cases", self.community.staff.cases.secs()) {
            self.load_cases(false);
        }
        let room = ui.available_size();
        if room.x < 560.0 {
            if self.community.staff.case.is_none() {
                return self.case_list(ui);
            }
            if theme::ghost_button(ui, "‹  All reports").clicked() {
                self.community.staff.put_away();
                self.community.staff.case = None;
                return;
            }
            return self.case_view(ui);
        }
        let list_w = (room.x * 0.34).clamp(210.0, 320.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(list_w, room.y), Layout::top_down(Align::Min), |ui| {
                ui.set_width(list_w);
                self.case_list(ui);
            });
            ui.add_space(10.0);
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), room.y), Layout::top_down(Align::Min), |ui| self.case_view(ui));
        });
    }

    fn case_list(&mut self, ui: &mut egui::Ui) {
        let look = self.staff_look();
        let was = self.community.staff.closed;
        theme::segments(ui, |ui| {
            ui.selectable_value(&mut self.community.staff.closed, false, "Open");
            ui.selectable_value(&mut self.community.staff.closed, true, "Closed");
        });
        if self.community.staff.closed != was {
            self.community.staff.cases = Pages::default();
            self.load_cases(false);
        }
        ui.add_space(4.0);
        let (mut open, mut older) = (None, false);
        egui::ScrollArea::vertical().id_salt("cases").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            if !self.list_line(ui, "cases", !self.community.staff.cases.loaded) {
                return;
            }
            let s = &self.community.staff;
            if s.cases.loaded && s.cases.all.is_empty() {
                note(ui, if s.closed { "No closed reports yet." } else { "Nothing is waiting. New reports show up here." });
            }
            let chosen = s.case.as_ref().map(|c| c.id);
            for case in &s.cases.all {
                if case_row(ui, &mut self.community.pics, case, chosen == Some(case.id), &look) {
                    open = Some(case.id);
                }
            }
            older = s.cases.more && theme::ghost_button(ui, "Show more").clicked();
        });
        if older {
            self.load_cases(true);
        }
        if let Some(id) = open {
            self.open_case(id);
        }
    }

    fn case_view(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.community.staff.case.as_ref().map(|c| c.id) else {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("Pick a report on the left.").color(DIM())));
            return;
        };
        if self.community.stale("case", 60) {
            self.load_case();
        }
        let Some(r) = self.community.staff.case.as_mut().and_then(|c| c.report.take()) else {
            self.list_line(ui, "case", true);
            return;
        };
        let look = self.staff_look();
        let scroll = egui::ScrollArea::vertical().id_salt(("case", id)).auto_shrink([false, false]);
        let want = if ui.available_height() < 400.0 {
            let whole = |ui: &mut egui::Ui| {
                let head = self.case_head(ui, &r, &look);
                ui.add_space(6.0);
                let inside = self.case_inside(ui, &r, &look);
                case_foot(ui, &r).inner.or(inside).or(head)
            };
            scroll.show(ui, whole).inner
        } else {
            let head = self.case_head(ui, &r, &look);
            ui.add_space(6.0);
            let foot = ui.scope_id().with("case-foot");
            let under = ui.data(|d| d.get_temp::<f32>(foot)).unwrap_or(48.0);
            let inside = scroll.max_height(ui.available_height() - under - 16.0).show(ui, |ui| self.case_inside(ui, &r, &look)).inner;
            let below = case_foot(ui, &r);
            ui.data_mut(|d| d.insert_temp(foot, below.response.rect.height()));
            below.inner.or(inside).or(head)
        };
        if let Some(Want::Do(what)) = want {
            self.community.staff.deed = Some(Deed::on(what, r.about.as_ref(), r.may).about_report(&r));
        } else if let Some(want) = want {
            self.staff_wants(want);
        }
        if let Some(c) = self.community.staff.case.as_mut().filter(|c| c.id == id) {
            c.report = Some(r);
        }
    }

    fn case_head(&mut self, ui: &mut egui::Ui, r: &Report, look: &Look) -> Option<Want> {
        let mut want = None;
        egui::Frame::new().fill(BG1()).corner_radius(theme::corner(R_MD)).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let nobody = Card { name: "?".into(), ..Default::default() };
                let card = r.about.as_ref().map_or(&nobody, |f| &f.card);
                let clicked = look::face(ui, &mut self.community.pics, card, 17.0, look, None).clicked();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(f) = &r.about {
                        if theme::ghost_button(ui, "Their record").on_hover_text("Everything about this person in one place").clicked()
                            || clicked
                        {
                            want = Some(Want::Person(f.card.key.clone()));
                        }
                        marks(ui, f.role, f.stopped);
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(titled(&r.kind, r.about.as_ref())).font(font_bold(16.0)).color(WHITE()));
                        let mut words = vec![some(r.n as usize, "report", "reports")];
                        if let Some(f) = &r.about {
                            words.push(format!("ID {}", f.card.id));
                        }
                        if r.closed > 0 {
                            words.push(format!("closed {}", social::on_day(r.closed)));
                        }
                        dim(ui, words.join(" · "));
                    });
                });
            });
        });
        want
    }

    fn case_inside(&mut self, ui: &mut egui::Ui, r: &Report, look: &Look) -> Option<Want> {
        let mut want = None;
        let copy = self.community.staff.case.as_ref().map_or(0, |c| c.copy).min(r.copies.len().saturating_sub(1));
        if r.closed > 0 {
            box_of(ui, "What was decided", |ui| {
                let by = r.closed_by.as_ref().map_or("someone on the team", |f| f.card.shown());
                ui.add(egui::Label::new(&r.outcome).wrap().selectable(true));
                dim(ui, format!("By {by}, {}", social::on_day(r.closed)));
            });
        }
        box_of(ui, "What was reported", |ui| {
            if r.reports.iter().any(|t| t.reason == "child") {
                let text = "If a child is being harmed, tell the police. Take it down, but don't save it or pass it on. Don't delete the account yet, so nothing they need is lost.";
                ui.label(RichText::new(text).font(font_semi(13.0)).color(PINK()));
                ui.add_space(4.0);
            }
            if r.copies.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    dim(ui, "It changed between the reports:");
                    for i in 0..r.copies.len() {
                        let label = if i == 0 { "Newest".to_string() } else { format!("Before that {i}") };
                        if theme::choice(ui, &label, i == copy).clicked()
                            && let Some(c) = &mut self.community.staff.case
                        {
                            c.copy = i;
                        }
                    }
                });
                ui.add_space(4.0);
            }
            let Some(kept) = r.copies.get(copy) else { return };
            want = match r.kind.as_str() {
                "post" => self.reported_post(ui, r, kept, look),
                "message" => self.reported_messages(ui, r, kept, look),
                "comment" => self.reported_comment(ui, r, kept),
                _ => {
                    said_so(ui, kept);
                    note(ui, "This is how the profile looked when it was reported. Open their record to see it now.");
                    None
                }
            };
        });
        box_of(ui, "Who reported it, and why", |ui| {
            for t in &r.reports {
                words_in_a_row(ui, |ui| {
                    let colour = if staff::is_serious(&t.reason) { PINK() } else { WHITE() };
                    ui.label(RichText::new(short(&t.reason)).font(font_semi(14.0)).color(colour));
                    dim(ui, "· from");
                    match &t.from {
                        Some(f) => {
                            if small_link(ui, f.card.shown()) {
                                want = Some(Want::Person(f.card.key.clone()));
                            }
                        }
                        None if t.web => _ = dim(ui, "someone without an account, on the watch page"),
                        None => _ = dim(ui, "someone whose account is gone"),
                    }
                    dim(ui, format!("· {}", social::when(t.made)));
                });
                if !t.text.is_empty()
                    && let Some(link) = people::wrapped(ui, &t.text, 13.5, TEXT())
                {
                    want = Some(Want::Follow(link));
                }
                ui.add_space(4.0);
            }
            if r.n as usize > r.reports.len() {
                note(ui, &format!("And {} more.", r.n as usize - r.reports.len()));
            }
        });
        want
    }

    fn reported_post(&mut self, ui: &mut egui::Ui, r: &Report, kept: &Kept, look: &Look) -> Option<Want> {
        let mut want = None;
        ui.label(RichText::new(&kept.title).font(font_bold(16.0)).color(WHITE()));
        let Some(post) = &r.post else {
            if !kept.game.is_empty() {
                dim(ui, kept.game.clone());
            }
            if !kept.text.is_empty()
                && let Some(link) = people::wrapped(ui, &kept.text, 13.5, TEXT())
            {
                want = Some(Want::Follow(link));
            }
            if !kept.config.is_empty() {
                config_box(ui, &kept.config_name, &kept.config, 220.0);
            }
            note(ui, "The post itself is gone. These are its words from when it was reported.");
            return want;
        };
        ui.horizontal_wrapped(|ui| {
            let mut words = vec![share::label(post).to_string(), seen_by(&post.who).to_string()];
            if !kept.game.is_empty() {
                words.push(kept.game.clone());
            }
            dim(ui, words.join(" · "));
            if r.held {
                theme::pill(ui, "Hidden while it's checked", BG0(), PINK());
            } else if !post.hidden.is_empty() {
                theme::pill(ui, "Taken down", WHITE(), RED().gamma_multiply(0.6));
            }
        });
        let changed = (&kept.title, &kept.text, &kept.config) != (&post.title, &post.text, &post.config);
        let then = changed.then(|| Post { text: kept.text.clone(), config: kept.config.clone(), ..post.clone() });
        if let Some(link) = self.post_inside(ui, then.as_ref().unwrap_or(post), look) {
            want = Some(Want::Follow(link));
        }
        if changed {
            ui.add_space(6.0);
            ui.label(RichText::new("It has been changed since. Now it says:").font(font_semi(13.0)).color(PINK()));
            let now = Post { file: None, ..post.clone() };
            ui.label(RichText::new(&now.title).font(font_semi(14.0)).color(WHITE()));
            ui.push_id("now", |ui| self.post_inside(ui, &now, look));
        }
        want
    }

    fn reported_comment(&mut self, ui: &mut egui::Ui, r: &Report, kept: &Kept) -> Option<Want> {
        let title = if kept.title.is_empty() { "a post without a title".into() } else { format!("“{}”", kept.title) };
        words_in_a_row(ui, |ui| {
            dim(ui, "On");
            if small_link(ui, &title) {
                self.open_post_by_id(&kept.post);
            }
            dim(ui, format!("· {} {}", social::day(kept.made), social::clock(kept.made)));
            if r.held {
                theme::pill(ui, "Hidden while it's checked", BG0(), PINK());
            }
        });
        let link = people::wrapped(ui, &kept.text, 14.0, WHITE());
        if r.comment == 0 {
            note(ui, "The comment is gone. These are its words from when it was reported.");
        }
        link.map(Want::Follow)
    }

    pub(super) fn post_inside(&mut self, ui: &mut egui::Ui, post: &Post, look: &Look) -> Option<String> {
        let high = (ui.ctx().content_rect().height() * 0.5).clamp(200.0, 460.0);
        if let Some(f) = &post.file {
            ui.add_space(4.0);
            self.reported_file(ui, f, post.cover.as_ref(), high, look);
        }
        let mut link = None;
        if !post.text.is_empty() {
            link = people::wrapped(ui, &post.text, 13.5, TEXT());
        }
        let config = if post.config.is_empty() { &post.config_start } else { &post.config };
        if !config.is_empty() {
            config_box(ui, &post.config_name, config, high * 0.6);
        }
        link
    }

    fn reported_messages(&mut self, ui: &mut egui::Ui, r: &Report, kept: &Kept, look: &Look) -> Option<Want> {
        let mut want = None;
        note(
            ui,
            &match &kept.group {
                Some(group) => format!("From the group “{group}”. You only see the reported message and up to five before it."),
                None => "From a private chat. You only see the reported message and up to five before it.".into(),
            },
        );
        ui.add_space(4.0);
        for (i, m) in kept.messages.iter().enumerate() {
            let it = i + 1 == kept.messages.len();
            let edge = if it { Stroke::new(1.0, PINK()) } else { Stroke::NONE };
            let frame = egui::Frame::new().fill(BG2()).stroke(edge).corner_radius(theme::corner(R_MD)).inner_margin(egui::Margin::same(10));
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                want = self.reported_message(ui, r, m, it, look).or(want.take());
            });
        }
        want
    }

    fn reported_message(&mut self, ui: &mut egui::Ui, r: &Report, m: &Line, it: bool, look: &Look) -> Option<Want> {
        let mut want = None;
        ui.spacing_mut().interact_size.y = 20.0;
        let mine_to_remove = m.there && r.may.posts && m.from.as_ref().is_some_and(|f| self.over(f));
        let row = Vec2::new(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            if mine_to_remove && !it && theme::mini_button(ui, "Remove").clicked() {
                want = Some(Want::Do(What::Remove(m.n)));
            }
            if !m.there && m.n > 0 {
                dim(ui, "Not in the chat any more");
            }
            let left = Vec2::new(ui.available_width(), row.y);
            ui.allocate_ui_with_layout(left, Layout::left_to_right(Align::Center).with_main_wrap(true), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                match &m.from {
                    Some(f) => {
                        if small_link(ui, f.card.shown()) {
                            want = Some(Want::Person(f.card.key.clone()));
                        }
                    }
                    None => _ = dim(ui, "Someone whose account is gone"),
                }
                dim(ui, format!("{} {}", social::day(m.made), social::clock(m.made)));
                if it {
                    theme::pill(ui, "Reported", BG0(), PINK());
                }
            });
        });
        if !m.text.is_empty()
            && let Some(link) = people::wrapped(ui, &m.text, 13.5, TEXT())
        {
            want = Some(Want::Follow(link));
        }
        if let Some(f) = &m.file {
            self.reported_file(ui, f, None, 320.0, look);
        }
        if m.lost {
            note(ui, "There was a picture or clip here, but it's gone.");
        }
        want
    }

    fn reported_file(&mut self, ui: &mut egui::Ui, f: &Attached, cover: Option<&Attached>, high: f32, look: &Look) {
        let Some(name) = files::name_of(&f.url).map(str::to_string) else { return };
        let width = ui.available_width();
        let s = &mut self.community.staff;
        let open = s.shown.contains(&name) || (look.pictures && !f.is_video());
        if !open {
            if covered_file(ui, f, width) {
                s.shown.insert(name);
            }
            return;
        }
        s.shown.insert(name.clone());
        if !f.is_video() {
            self.picture_box(ui, &f.url, width, high, look);
            return;
        }
        if s.clip.as_ref().is_none_or(|(n, _)| *n != name) {
            s.shown.extend(cover.and_then(|c| files::name_of(&c.url)).map(str::to_string));
            let playing = self.client().and_then(|c| Playing::new(c, f, &self.ctx, self.cfg.account.autoplay));
            if let Some(old) = self.community.staff.clip.take() {
                self.community.staff.shown.remove(&old.0);
                files::forget(std::iter::once(old.0.clone()));
            }
            self.community.staff.clip = playing.map(|p| (name, p));
        }
        let c = &mut self.community;
        let Some((_, clip)) = &mut c.staff.clip else { return };
        let cover = c.pics.get(cover.map(|f| &f.url), Size::Card);
        if clip.show(ui, (width, high), &mut self.cfg.account.volume, &Cover::of(cover, look)) {
            self.cfg.save();
        }
    }
}
