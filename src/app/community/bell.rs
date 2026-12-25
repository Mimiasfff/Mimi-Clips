use super::look::{self, Look};
use super::*;
use crate::social::{Activity, Asked, Buzz, SmallPost};

#[derive(Default)]
pub(super) struct Bell {
    list: Option<Activity>,
}

impl Bell {
    pub(super) fn answered(&mut self, post: &str) {
        if let Some(l) = &mut self.list {
            l.asks.retain(|a| a.post.id != post);
        }
    }
}

fn titled(post: &SmallPost) -> String {
    let kind = match post.kind.as_str() {
        "clip" => "a clip",
        "shot" => "a screenshot",
        _ => "a post",
    };
    if post.title.is_empty() { kind.into() } else { format!("“{}”", post.title) }
}

fn happened(b: &Buzz) -> String {
    let who = match b.many {
        0 | 1 => b.by.shown().to_string(),
        n => format!("{} and {} more", b.by.shown(), n - 1),
    };
    let title = titled(&b.post);
    match (b.kind.as_str(), b.mine) {
        ("like", _) => format!("{who} liked {title}"),
        ("comment", true) => format!("{who} commented on {title}"),
        ("comment", false) => format!("{who} answered on {title}"),
        (_, true) => format!("{who} is shown on {title} now"),
        (_, false) => format!("{who} shows your name on {title} now"),
    }
}

fn wants(a: &Asked) -> String {
    let (who, title) = (a.by.shown(), titled(&a.post));
    if a.how == "tagged" {
        format!("{who} tagged you in {title}. Show your name on it?")
    } else {
        format!("{who} says they're in {title}. Show their name on it?")
    }
}

pub(super) fn popup_id() -> egui::Id {
    egui::Id::unique("community-bell")
}

impl App {
    pub(super) fn buzz_count(&self) -> u32 {
        let (a, w) = (&self.cfg.account, &self.community.waiting);
        w.clip_asks + if a.likes || a.comments { w.buzz } else { 0 }
    }

    fn load_buzz(&mut self) {
        self.ask(
            "buzz",
            "",
            |c| c.get::<Activity>("/v1/buzz"),
            |app, list| {
                app.community.waiting.clip_asks = list.asks.len() as u32;
                if app.community.waiting.buzz > 0 {
                    app.community.waiting.buzz = 0;
                    app.tell_server("/v1/buzz/seen", "", json!({}), |_| {});
                }
                app.community.bell.list = Some(list);
            },
        );
    }

    pub(super) fn bell_button(&mut self, ui: &mut egui::Ui, look: &Look) {
        if !self.has_talk() {
            return;
        }
        let count = self.buzz_count();
        let r = icons::button(ui, Icon::Bell, "Likes, comments and tags", 34.0, if count > 0 { WHITE() } else { DIM() }, BG2());
        if count > 0 {
            let c = r.rect.right_top() + Vec2::new(-5.0, 5.0);
            ui.painter().circle_filled(c, 8.0, PINK());
            ui.painter().text(c, egui::Align2::CENTER_CENTER, count.min(99).to_string(), font_bold(10.0), BG0());
        }
        let mut open = None;
        let popup = egui::Popup::from_toggle_button_response(&r).id(popup_id());
        let shown = popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).width(360.0).show(|ui| {
            if self.community.stale("buzz", 30) {
                self.load_buzz();
            }
            ui.set_width(350.0);
            open = self.activity(ui, look);
        });
        if shown.is_none() {
            self.community.fresh.remove("buzz");
        }
        if let Some(id) = open {
            egui::Popup::close_all(ui.ctx());
            self.open_post_by_id(&id);
        }
    }

    fn activity(&mut self, ui: &mut egui::Ui, look: &Look) -> Option<String> {
        ui.label(RichText::new("What's new").font(font_bold(15.0)).color(WHITE()));
        let empty = self.community.bell.list.is_none();
        if !self.list_line(ui, "buzz", empty) && empty {
            return None;
        }
        let list = self.community.bell.list.take()?;
        let a = &self.cfg.account;
        let (likes, comments) = (a.likes, a.comments);
        let buzz: Vec<&Buzz> = list
            .buzz
            .iter()
            .filter(|b| match b.kind.as_str() {
                "like" => likes,
                "comment" => comments,
                _ => true,
            })
            .collect();
        if list.asks.is_empty() && buzz.is_empty() {
            note(ui, "Nothing yet. Likes, comments and tags show up here.");
        }
        let (mut open, mut say) = (None, None);
        egui::ScrollArea::vertical().max_height(420.0).min_scrolled_height(420.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for ask in &list.asks {
                ui.push_id(("ask", &ask.post.id, &ask.by.key), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if self.activity_line(ui, &ask.by, &wants(ask), ask.made, true, look) {
                        open = Some(ask.post.id.clone());
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(40.0);
                        let tagged = ask.how == "tagged";
                        let me = self.accounts.me.as_ref().map(|m| m.key.clone()).unwrap_or_default();
                        let who = if tagged { me } else { ask.by.key.clone() };
                        if theme::mini_main(ui, if tagged { "Show me" } else { "Show them" }, GREEN()).clicked() {
                            say = Some((ask.post.id.clone(), who.clone(), true));
                        }
                        if theme::mini_button(ui, if tagged { "No thanks" } else { "No" }).clicked() {
                            say = Some((ask.post.id.clone(), who, false));
                        }
                    });
                    ui.add_space(6.0);
                });
            }
            for b in buzz {
                ui.push_id((&b.kind, &b.post.id), |ui| {
                    if self.activity_line(ui, &b.by, &happened(b), b.made, !b.seen, look) {
                        open = Some(b.post.id.clone());
                    }
                });
            }
        });
        self.community.bell.list = Some(list);
        if let Some((id, who, yes)) = say {
            self.community.waiting.clip_asks = self.community.waiting.clip_asks.saturating_sub(1);
            self.answer_person(&id, &who, yes);
        }
        open
    }

    fn activity_line(&mut self, ui: &mut egui::Ui, by: &Card, text: &str, at: i64, fresh: bool, look: &Look) -> bool {
        let width = ui.available_width() - 10.0;
        let words = ui.painter().layout(text.into(), font(13.0), if fresh { WHITE() } else { TEXT() }, width - 50.0);
        let when = ui.painter().layout_no_wrap(social::when(at), font(11.5), DIM());
        let high = (words.size().y + when.size().y + 14.0).max(44.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, high), Sense::click());
        theme::named(&resp, text);
        if !ui.is_rect_visible(rect) {
            return false;
        }
        if resp.hovered() {
            ui.painter().rect_filled(rect, theme::corner(R_SM), BG3());
        }
        look::paint_face(ui, &mut self.community.pics, by, rect.left_center() + Vec2::new(20.0, 0.0), 13.0, look, None);
        let at = rect.left_top() + Vec2::new(40.0, 6.0);
        let below = at + Vec2::new(0.0, words.size().y + 1.0);
        ui.painter().galley(at, words, WHITE());
        ui.painter().galley(below, when, DIM());
        if fresh {
            ui.painter().circle_filled(rect.right_center() - Vec2::new(6.0, 0.0), 3.5, PINK());
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    pub(super) fn buzz_came(&mut self, kind: &str, post: &str, title: &str, mine: bool, name: &str, text: &str) {
        let a = &self.cfg.account;
        let (shown, tell) = match kind {
            "like" => (a.likes, a.notify_likes),
            "comment" => (a.comments, a.notify_comments),
            _ => (true, a.notify_tags),
        };
        self.community.fresh.remove("buzz");
        if self.community.open.as_ref().is_some_and(|o| o.post.id == post) {
            self.community.fresh.remove("comments");
        }
        if !shown {
            return;
        }
        self.community.waiting.buzz += 1;
        let name = hide::name(name);
        let what = match (kind, mine) {
            ("like", _) => format!("{name} liked your post"),
            ("comment", true) => format!("{name} commented on your post"),
            ("comment", false) => format!("{name} answered on a post you commented on"),
            (_, true) => format!("{name} is shown on your post now"),
            (_, false) => format!("{name} shows your name on their post now"),
        };
        let body = if text.is_empty() || !a.notify_text || hide::on() { title } else { text };
        self.pop_up(tell && !self.window_focused, &what, body);
    }

    pub(super) fn ask_came(&mut self, title: &str, how: &str, name: &str) {
        self.community.waiting.clip_asks += 1;
        self.community.fresh.remove("buzz");
        let name = hide::name(name);
        let text = if how == "tagged" { format!("{name} tagged you in a post") } else { format!("{name} says they're in your clip") };
        self.say_who(text.clone(), BLUE());
        self.pop_up(self.cfg.account.notify_tags && !self.window_focused, &text, title);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_happened_reads_well() {
        let post = SmallPost { id: "p".into(), kind: "clip".into(), title: "Ace".into(), cover: None };
        let by = Card { name: "Anna".into(), ..Default::default() };
        let b = |kind: &str, mine, many| {
            happened(&Buzz { kind: kind.into(), mine, many, post: post.clone(), by: by.clone(), ..Default::default() })
        };
        assert_eq!(b("like", true, 1), "Anna liked “Ace”");
        assert_eq!(b("like", true, 4), "Anna and 3 more liked “Ace”");
        assert_eq!(b("comment", true, 2), "Anna and 1 more commented on “Ace”");
        assert_eq!(b("comment", false, 1), "Anna answered on “Ace”");
        assert_eq!(b("person", false, 1), "Anna shows your name on “Ace” now");
        let bare = SmallPost { title: String::new(), ..post };
        assert_eq!(titled(&bare), "a clip");
        let a = |how: &str| wants(&Asked { how: how.into(), post: bare.clone(), by: by.clone(), made: 0 });
        assert_eq!(a("tagged"), "Anna tagged you in a clip. Show your name on it?");
        assert_eq!(a("asked"), "Anna says they're in a clip. Show their name on it?");
    }
}
