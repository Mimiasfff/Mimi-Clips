use super::*;

fn tick(ui: &mut egui::Ui, value: &mut u32, usual: u32, text: &str) -> bool {
    let mut on = *value > 0;
    if theme::switch(ui, &mut on, text).changed() {
        *value = if on { usual } else { 0 };
    }
    on
}

fn disk_bar(ui: &mut egui::Ui, d: &Disk) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
    let (p, round) = (ui.painter().with_clip_rect(rect), theme::corner(R_SM));
    let part = |bytes: u64| rect.width() * (bytes as f64 / d.size.max(1) as f64).clamp(0.0, 1.0) as f32;
    let (used, ours) = (part(d.size.saturating_sub(d.free)), part(d.uploads));
    let colour = if d.is_full() {
        RED()
    } else if d.is_low() {
        PINK()
    } else {
        BLUE()
    };
    p.rect_filled(rect, round, BG3());
    p.rect_filled(rect.with_max_x(rect.left() + used), round, FAINT());
    p.rect_filled(rect.with_max_x(rect.left() + ours.min(used)), round, colour);
    let stop = rect.right() - part(d.spare);
    p.vline(stop, rect.y_range(), Stroke::new(2.0, WHITE()));
}

pub(super) fn server_desk(ui: &mut egui::Ui, about: &Overview) {
    theme::page(ui, egui::ScrollArea::vertical().id_salt("server"), |ui| {
        ui.set_max_width(820.0_f32.min(ui.available_width()));
        if let Some(d) = &about.disk {
            box_of(ui, "Disk", |ui| {
                disk_bar(ui, d);
                ui.add_space(4.0);
                let [free, size, spare, uploads] = [d.free, d.size, d.spare, d.uploads].map(human_size);
                ui.label(format!("{free} of {size} are free. MimiClip's clips and pictures take up {uploads}."));
                if d.is_full() {
                    ui.label(
                        RichText::new("It's too full, so nobody can post clips or pictures. Make some room, and it works again by itself.")
                            .color(RED()),
                    );
                } else if d.is_low() {
                    ui.label(RichText::new(format!("It's getting full. Uploads stop once only {spare} are left.")).color(PINK()));
                } else {
                    note(
                        ui,
                        &format!("{spare} always stay free for everything else on the server. You get a message before it gets that far."),
                    );
                }
            });
        }
        if let Some(t) = &about.traffic {
            box_of(ui, "Watch links", |ui| {
                let [today, month, most] = [t.today, t.month, t.most].map(human_size);
                ui.label(format!("They sent {today} today and {month} in the last 30 days."));
                if t.is_used_up() {
                    ui.label(
                        RichText::new(format!("That's the {most} a day they may use, so they pause until tomorrow. Nothing else stops."))
                            .color(PINK()),
                    );
                } else if t.most > 0 {
                    note(
                        ui,
                        &format!("They pause for the rest of the day once they've sent {most}, so they can't use up the server's traffic."),
                    );
                }
            });
        }
        if let Some(n) = &about.numbers {
            box_of(ui, "People and posts", |ui| {
                egui::Grid::new("server-numbers").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                    for (label, n) in [
                        ("Accounts", n.accounts),
                        ("New in the last 7 days", n.joined),
                        ("Active in the last 7 days", n.active),
                        ("Suspended", n.stopped),
                        ("Posts", n.posts),
                    ] {
                        dim(ui, label);
                        ui.label(RichText::new(n.to_string()).font(font_semi(14.0)).color(WHITE()));
                        ui.end_row();
                    }
                });
            });
        }
        ui.add_space(20.0);
    });
}

fn powers(ui: &mut egui::Ui, c: &mut Choices) {
    tick(ui, &mut c.posts, 1, "Take posts down and remove reported messages");
    tick(ui, &mut c.profiles, 1, "Clear profiles and take picked IDs away");
    if tick(ui, &mut c.days, 30, "Suspend people") {
        let mut good = c.days >= FOR_GOOD;
        ui.indent("days", |ui| {
            if theme::switch(ui, &mut good, "Also for good").changed() {
                c.days = if good { FOR_GOOD } else { 30 };
            }
            if !good {
                ui.horizontal(|ui| {
                    ui.label("For up to");
                    ui.add(egui::Slider::new(&mut c.days, 1..=365).suffix(" days").logarithmic(true));
                });
            }
        });
    }
    tick(ui, &mut c.appeals, 1, "Answer appeals and end suspensions");
    note(ui, "Warning people and closing reports always works. Only owners change the team or delete accounts.");
}

fn safety(ui: &mut egui::Ui, c: &mut Choices) {
    tick(ui, &mut c.two_step, 1, "Moderators need two-step sign-in");
    if tick(ui, &mut c.hide_at, 3, "Hide a post by itself once several people have reported it") {
        ui.indent("hide", |ui| {
            ui.horizontal(|ui| {
                ui.label("After");
                let who = if c.hide_at == 1 { " person" } else { " people" };
                ui.add(egui::Slider::new(&mut c.hide_at, 1..=20).suffix(who));
            });
        });
    }
    hint(
        ui,
        "It stays hidden until someone has looked at it. Posts reported for harming someone under 18 are always hidden straight away.",
    );
}

impl App {
    fn load_appeals(&mut self, older: bool) {
        let s = &self.community.staff;
        let state = if s.answered { "closed" } else { "open" };
        let path = social::address("/v1/staff/appeals", &[("state", state), ("skip", &s.appeals.skip(older))]);
        self.ask(
            "appeals",
            "",
            move |c| c.get::<Appeals>(&path),
            move |app, got| app.community.staff.appeals.take(got.appeals, got.more, older, |a, b| a.id == b.id),
        );
    }

    fn load_told(&mut self, older: bool) {
        let s = &self.community.staff;
        let state = if s.done { "closed" } else { "open" };
        let path = social::address("/v1/staff/feedback", &[("state", state), ("skip", &s.feedback.skip(older))]);
        self.ask(
            "told",
            "",
            move |c| c.get::<Feedback>(&path),
            move |app, got| app.community.staff.feedback.take(got.feedback, got.more, older, |a, b| a.id == b.id),
        );
    }

    fn load_acts(&mut self, older: bool) {
        let last = self.community.staff.acts.all.last().filter(|_| older).map_or(String::new(), |e| e.id.to_string());
        let path = social::address("/v1/staff/history", &[("before", &last)]);
        self.ask(
            "acts",
            "",
            move |c| c.get::<History>(&path),
            move |app, got| app.community.staff.acts.take(got.actions, got.more, older, |a, b| a.id == b.id),
        );
    }

    fn load_team(&mut self) {
        self.ask("team", "", |c| c.get::<Team>("/v1/staff/team"), |app, team| app.community.staff.team = Some(team));
    }

    pub(super) fn appeals_desk(&mut self, ui: &mut egui::Ui) {
        if self.community.stale("appeals", self.community.staff.appeals.secs()) {
            self.load_appeals(false);
        }
        let was = self.community.staff.answered;
        theme::segments(ui, |ui| {
            ui.selectable_value(&mut self.community.staff.answered, false, "Waiting");
            ui.selectable_value(&mut self.community.staff.answered, true, "Answered");
        });
        if self.community.staff.answered != was {
            self.community.staff.appeals = Pages::default();
            self.load_appeals(false);
        }
        ui.add_space(6.0);
        let look = self.staff_look();
        let (mut want, mut answer, mut older) = (None, None, false);
        theme::page(ui, egui::ScrollArea::vertical().id_salt("appeals"), |ui| {
            ui.set_max_width(820.0_f32.min(ui.available_width()));
            if !self.list_line(ui, "appeals", !self.community.staff.appeals.loaded) {
                return;
            }
            let busy = self.community.working("/v1/staff/answer");
            let Community { staff: s, pics, .. } = &mut self.community;
            if s.appeals.loaded && s.appeals.all.is_empty() {
                note(ui, if s.answered { "No answered appeals yet." } else { "Nobody is waiting for an answer." });
            }
            for a in &s.appeals.all {
                box_of(ui, "", |ui| {
                    ui.horizontal(|ui| {
                        let Some(f) = &a.from else {
                            ui.label("Someone whose account is gone");
                            return;
                        };
                        let face = look::face(ui, pics, &f.card, 15.0, &look, None).clicked();
                        if small_link(ui, f.card.shown()) || face {
                            want = Some(Want::Person(f.card.key.clone()));
                        }
                        marks(ui, f.role, f.stopped);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| dim(ui, social::when(a.made)));
                    });
                    if let Some(h) = &a.hold {
                        dim(ui, format!("{}: {}", until(h), h.why));
                    }
                    ui.add_space(4.0);
                    if let Some(link) = people::wrapped(ui, &a.text, 13.5, TEXT()) {
                        want = Some(Want::Follow(link));
                    }
                    ui.add_space(6.0);
                    if a.closed > 0 {
                        dim(ui, format!("Answered {}: {}", social::on_day(a.closed), a.outcome));
                        return;
                    }
                    let text = s.answers.entry(a.id).or_default();
                    let field =
                        egui::TextEdit::multiline(text).hint_text("Your answer. They get to read it.").char_limit(500).desired_rows(2);
                    ui.add_enabled(!busy, field.desired_width(f32::INFINITY));
                    let ready = !busy && !text.trim().is_empty();
                    theme::button_row(ui, |ui| {
                        if a.hold.is_some() && theme::primary_button(ui, "Answer and end the suspension", GREEN(), ready).clicked() {
                            answer = Some((a.id, text.trim().to_string(), true));
                        }
                        let label = if a.hold.is_some() { "Answer and keep it" } else { "Send answer" };
                        if theme::ghost_button_if(ui, ready, label).clicked() {
                            answer = Some((a.id, text.trim().to_string(), false));
                        }
                    });
                });
            }
            older = s.appeals.more && theme::ghost_button(ui, "Show more").clicked();
        });
        if older {
            self.load_appeals(true);
        }
        if let Some((id, text, allow)) = answer {
            let body = json!({ "appeal": id, "text": text, "allow": allow });
            self.tell_server("/v1/staff/answer", &id.to_string(), body, move |app| {
                app.toast("Answered", GREEN());
                app.community.staff.answers.remove(&id);
                app.community.staff.appeals.all.retain(|a| a.id != id);
                app.staff_again();
            });
        }
        if let Some(want) = want {
            self.staff_wants(want);
        }
    }

    pub(super) fn feedback_desk(&mut self, ui: &mut egui::Ui) {
        if self.community.stale("told", self.community.staff.feedback.secs()) {
            self.load_told(false);
        }
        let was = self.community.staff.done;
        theme::segments(ui, |ui| {
            ui.selectable_value(&mut self.community.staff.done, false, "New");
            ui.selectable_value(&mut self.community.staff.done, true, "Done");
        });
        if self.community.staff.done != was {
            self.community.staff.feedback = Pages::default();
            self.load_told(false);
        }
        ui.add_space(6.0);
        let look = self.staff_look();
        let (mut want, mut answer, mut older) = (None, None, false);
        theme::page(ui, egui::ScrollArea::vertical().id_salt("told"), |ui| {
            ui.set_max_width(820.0_f32.min(ui.available_width()));
            if !self.list_line(ui, "told", !self.community.staff.feedback.loaded) {
                return;
            }
            let busy = self.community.working("/v1/staff/feedback/close");
            let Community { staff: s, pics, .. } = &mut self.community;
            if s.feedback.loaded && s.feedback.all.is_empty() {
                note(ui, if s.done { "Nothing here yet." } else { "No new feedback. When someone sends some, it shows up here." });
            }
            for t in &s.feedback.all {
                box_of(ui, "", |ui| {
                    ui.horizontal(|ui| {
                        theme::pill(ui, told_about(&t.kind), BG0(), if t.kind == "problem" { PINK() } else { BLUE() });
                        if let Some(f) = &t.from {
                            let face = look::face(ui, pics, &f.card, 15.0, &look, None).clicked();
                            if small_link(ui, f.card.shown()) || face {
                                want = Some(Want::Person(f.card.key.clone()));
                            }
                        } else {
                            dim(ui, "from someone without an account");
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| dim(ui, social::when(t.made)));
                    });
                    ui.add_space(4.0);
                    if let Some(link) = people::wrapped(ui, &t.text, 13.5, TEXT()) {
                        want = Some(Want::Follow(link));
                    }
                    if !t.details.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&t.details).font(mono(11.5)).color(DIM())).wrap().selectable(true));
                    }
                    ui.add_space(6.0);
                    if t.closed > 0 {
                        let said = if t.answer.is_empty() { String::new() } else { format!(": {}", t.answer) };
                        dim(ui, format!("Done {}{said}", social::on_day(t.closed)));
                        return;
                    }
                    let text = s.replies.entry(t.id).or_default();
                    if t.from.is_some() {
                        let field = egui::TextEdit::multiline(text).hint_text("Your answer, if you want to give one").char_limit(500);
                        ui.add_enabled(!busy, field.desired_rows(2).desired_width(f32::INFINITY));
                    }
                    theme::button_row(ui, |ui| {
                        let answered = !text.trim().is_empty();
                        if answered && theme::primary_button(ui, "Send answer", GREEN(), !busy).clicked() {
                            answer = Some((t.id, text.trim().to_string()));
                        }
                        if !answered && theme::ghost_button_if(ui, !busy, "Done").clicked() {
                            answer = Some((t.id, String::new()));
                        }
                    });
                });
            }
            older = s.feedback.more && theme::ghost_button(ui, "Show more").clicked();
        });
        if older {
            self.load_told(true);
        }
        if let Some((id, text)) = answer {
            let said = if text.is_empty() { "Done" } else { "Answered" };
            self.tell_server("/v1/staff/feedback/close", &id.to_string(), json!({ "id": id, "text": text }), move |app| {
                app.toast(said, GREEN());
                app.community.staff.replies.remove(&id);
                app.community.staff.feedback.all.retain(|t| t.id != id);
                app.staff_again();
            });
        }
        if let Some(want) = want {
            self.staff_wants(want);
        }
    }

    pub(super) fn history_desk(&mut self, ui: &mut egui::Ui) {
        if self.community.stale("acts", self.community.staff.acts.secs()) {
            self.load_acts(false);
        }
        let (mut want, mut older) = (None, false);
        theme::page(ui, egui::ScrollArea::vertical().id_salt("acts"), |ui| {
            ui.set_max_width(820.0_f32.min(ui.available_width()));
            ui.spacing_mut().item_spacing.y = 8.0;
            if !self.list_line(ui, "acts", !self.community.staff.acts.loaded) {
                return;
            }
            let acts = &self.community.staff.acts;
            note(ui, "Everything the team decided, newest first. It's kept for a year.");
            if acts.loaded && acts.all.is_empty() {
                note(ui, "Nothing yet.");
            }
            for e in &acts.all {
                want = entry_box(ui, e, true).or(want.take());
            }
            older = acts.more && theme::ghost_button(ui, "Show older").clicked();
            ui.add_space(20.0);
        });
        if older {
            self.load_acts(true);
        }
        if let Some(want) = want {
            self.staff_wants(want);
        }
    }

    pub(super) fn team_desk(&mut self, ui: &mut egui::Ui) {
        if self.community.stale("team", 60) {
            self.load_team();
        }
        let look = self.look();
        let safe = self.accounts.me.as_ref().is_none_or(|m| m.two_factor);
        let (mut leave, mut save, mut join, mut open, mut protect) = (None, None, false, None, false);
        theme::page(ui, egui::ScrollArea::vertical().id_salt("team"), |ui| {
            ui.set_max_width(820.0_f32.min(ui.available_width()));
            ui.spacing_mut().item_spacing.y = 8.0;
            if !self.list_line(ui, "team", self.community.staff.team.is_none()) {
                return;
            }
            if !safe {
                box_of(ui, "Protect your own account", |ui| {
                    ui.label(
                        "Your account can do everything here. Two-step sign-in keeps it yours, even if someone finds out your password.",
                    );
                    protect = theme::ghost_button(ui, "Turn on two-step sign-in").clicked();
                });
            }
            let busy = self.community.working("/v1/staff/team");
            let finding = self.community.working("joining");
            let Community { staff: s, pics, .. } = &mut self.community;
            let Some(team) = &s.team else { return };
            box_of(ui, "People on the team", |ui| {
                for mate in &team.team {
                    let clicked = people::row(ui, pics, &mate.face.card, &look, false, |ui| {
                        if mate.face.role == Role::Moderator && theme::ghost_button(ui, "Take off the team").clicked() {
                            leave = Some(mate.face.clone());
                        }
                        marks(ui, mate.face.role, mate.face.stopped);
                        if !mate.two_step {
                            theme::pill(ui, "No two-step sign-in", TEXT(), BG3());
                        }
                    });
                    if clicked && leave.is_none() {
                        open = Some(mate.face.card.key.clone());
                    }
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let field = egui::TextEdit::singleline(&mut s.joining).hint_text("Their user ID").char_limit(40).desired_width(200.0);
                    let r = ui.add_enabled(!finding, field);
                    let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let ready = !finding && !s.joining.trim().is_empty();
                    join = theme::ghost_button_if(ui, ready, "Add a moderator").clicked() || (go && ready);
                });
                hint(
                    ui,
                    "Only pick people you trust and who are 18 or older. They can read messages that were reported, but never any other chats.",
                );
            });
            let mut c = s.draft.unwrap_or(team.choices);
            box_of(ui, "What moderators may do", |ui| powers(ui, &mut c));
            box_of(ui, "Safety", |ui| safety(ui, &mut c));
            s.draft = (c != team.choices).then_some(c);
            if s.draft.is_some() {
                theme::button_row(ui, |ui| {
                    if theme::primary_button(ui, "Save changes", GREEN(), !busy).clicked() {
                        save = Some(c);
                    }
                    if theme::ghost_button(ui, "Undo").clicked() {
                        s.draft = None;
                    }
                    if busy {
                        ui.spinner();
                    }
                });
            }
            ui.add_space(20.0);
        });
        if protect {
            let ctx = self.ctx.clone();
            self.open_setting(&ctx, SettingsPage::Account, "Two-step sign-in");
        }
        if let Some(face) = leave {
            self.community.staff.deed = Some(Deed::on(What::Leave, Some(&face), May::default()));
        }
        if let Some(key) = open {
            self.open_record(&key);
        }
        if let Some(c) = save {
            self.save_choices(c);
        }
        if join {
            self.add_moderator();
        }
    }

    fn save_choices(&mut self, c: Choices) {
        let body = json!({
            "posts": c.posts, "profiles": c.profiles, "days": c.days, "appeals": c.appeals, "two_step": c.two_step, "hide_at": c.hide_at,
        });
        self.tell_server("/v1/staff/team", "", body, move |app| {
            if let Some(t) = &mut app.community.staff.team {
                t.choices = c;
            }
            app.community.staff.draft = None;
            app.toast("Saved", GREEN());
        });
    }

    fn add_moderator(&mut self) {
        let path = social::address("/v1/staff/person", &[("id", self.community.staff.joining.trim())]);
        self.ask(
            "joining",
            "",
            move |c| c.get::<Record>(&path),
            |app, r| {
                let face = Face { card: r.person.card, role: r.role, stopped: r.hold.is_some() };
                if face.role != Role::Member {
                    return app.toast(format!("{} is on the team already", face.card.shown()), WHITE());
                }
                if r.young {
                    return app.toast("They're under 18, so they can't be a moderator", RED());
                }
                app.community.staff.deed = Some(Deed::on(What::Join, Some(&face), May::default()));
            },
        );
    }
}
