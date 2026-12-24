use super::look::{self, Look};
use super::*;
use crate::social::pictures::Size;
use crate::social::{KINDS, Page};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum From {
    #[default]
    Friends,
    Everyone,
    Mine,
}

#[derive(Default)]
pub(super) struct Feed {
    pub posts: Vec<Post>,
    pub fresh: u32,
    more: bool,
    loaded: bool,
    older: bool,
    from: From,
    by: Option<Card>,
    kind: String,
    game: String,
    typed: String,
}

impl Feed {
    pub(super) fn again(&mut self) {
        self.loaded = false;
        self.fresh = 0;
    }

    pub(super) fn failed(&mut self) {
        self.loaded = self.older;
    }

    fn shows_friends(&self) -> bool {
        self.by.is_none() && self.from != From::Mine
    }

    fn from(&self) -> String {
        match (&self.by, self.from) {
            (Some(c), _) => c.key.clone(),
            (None, From::Friends) => "friends".into(),
            (None, From::Everyone) => "everyone".into(),
            (None, From::Mine) => "me".into(),
        }
    }
}

const LEAST: f32 = 250.0;

fn room(ui: &egui::Ui) -> (usize, Vec2) {
    let gap = theme::GAP;
    let wide = ui.available_width();
    let cols = ((wide + gap) / (LEAST + gap)).floor().max(1.0);
    let w = (wide - gap * (cols - 1.0)) / cols;
    (cols as usize, Vec2::new(w, w * 9.0 / 16.0 + 66.0))
}

pub(super) fn sign(kind: &str) -> Icon {
    match kind {
        "clip" => Icon::Play,
        "shot" => Icon::Picture,
        _ => Icon::File,
    }
}

pub(super) fn cover(ui: &egui::Ui, pics: &mut Pictures, post: &Post, rect: Rect, round: CornerRadius, look: &Look) {
    let p = ui.painter_at(rect);
    p.rect_filled(rect, round, BG3());
    let picture = match post.kind.as_str() {
        "config" => None,
        _ => post.cover.as_ref().or(post.file.as_ref().filter(|f| !f.is_video())),
    };
    let shown = picture.filter(|_| look.pictures).map(|f| &f.url);
    let start = if post.config.is_empty() { &post.config_start } else { &post.config };
    if let Some(picture) = pics.get(shown, Size::Card) {
        look::paint_picture(ui, picture, look, rect, round);
    } else if start.is_empty() {
        icons::paint(&p, sign(&post.kind), rect.center(), 30.0, FAINT());
    } else {
        let text = start.lines().take(9).collect::<Vec<_>>().join("\n");
        let g = p.layout(text, mono(10.0), DIM(), rect.width() - 20.0);
        p.galley(rect.min + Vec2::new(10.0, 9.0), g, DIM());
    }
}

fn card(ui: &mut egui::Ui, pics: &mut Pictures, post: &Post, look: &Look, size: Vec2, mine: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    theme::named(&resp, &format!("Post: {}", if post.title.is_empty() { share::kind_label(&post.kind) } else { &post.title }));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hovered = resp.contains_pointer();
    ui.painter().rect_filled(rect, CornerRadius::same(R_LG), if hovered { BG2() } else { BG1() });
    let art = Rect::from_min_size(rect.min, Vec2::new(size.x, size.x * 9.0 / 16.0));
    cover(ui, pics, post, art, CornerRadius { nw: R_LG, ne: R_LG, sw: 0, se: 0 }, look);
    let p = ui.painter_at(rect);
    if post.kind == "clip" && hovered {
        p.circle_filled(art.center(), 22.0, Color32::from_black_alpha(150));
        icons::paint(&p, Icon::Play, art.center() + Vec2::new(2.0, 0.0), 18.0, WHITE());
    }
    let badge = match post.kind.as_str() {
        "clip" => post.file.as_ref().map_or_default(|f| media::human_time(f.secs)),
        "shot" => "Screenshot".into(),
        _ => post.config_name.rsplit_once('.').map_or("Config".into(), |(_, e)| format!(".{e}")),
    };
    let g = p.layout_no_wrap(badge, mono(11.5), WHITE());
    let at = Rect::from_min_size(art.right_bottom() - g.size() - Vec2::new(16.0, 12.0), g.size() + Vec2::new(10.0, 4.0));
    p.rect_filled(at, CornerRadius::same(5), Color32::from_black_alpha(190));
    p.galley(at.min + Vec2::new(5.0, 2.0), g, WHITE());
    if post.pinned {
        icons::paint(&p, Icon::Pin, art.left_top() + Vec2::new(18.0, 18.0), 16.0, WHITE());
    }
    let c = Pos2::new(rect.left() + 27.0, art.bottom() + 33.0);
    look::paint_face(ui, pics, &post.by, c, 15.0, look, None);
    let left = rect.left() + 54.0;
    let most = rect.right() - left - 12.0;
    let title = if post.title.is_empty() { share::kind_label(&post.kind).to_string() } else { post.title.clone() };
    theme::one_line(&p, Pos2::new(left, art.bottom() + 20.0), &title, font_semi(14.0), WHITE(), most);
    let mut words = vec![post.by.shown().to_string(), social::when(post.made)];
    if !post.game.is_empty() {
        words.insert(1, post.game.clone());
    }
    if mine {
        words.push(match post.who.as_str() {
            "public" => "everyone".into(),
            "link" => "with code".into(),
            "private" => "only you".into(),
            _ => "friends".into(),
        });
    }
    theme::one_line(&p, Pos2::new(left, art.bottom() + 41.0), &words.join(" · "), font(12.0), DIM(), most);
    if !post.hidden.is_empty() {
        p.rect_filled(art, CornerRadius::ZERO, Color32::from_black_alpha(150));
        p.text(art.center(), egui::Align2::CENTER_CENTER, "Taken down", font_semi(14.0), WHITE());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl App {
    fn load_feed(&mut self, before: Option<i64>) {
        let f = &mut self.community.feed;
        f.older = before.is_some();
        f.loaded = true;
        let before = before.map_or(String::new(), |n| n.to_string());
        let path = social::address("/v1/feed", &[("from", &f.from()), ("kind", &f.kind), ("game", &f.game), ("before", &before)]);
        self.ask(
            "feed",
            &path.clone(),
            move |c| c.get::<Page>(&path),
            move |app, page| {
                let feed = &mut app.community.feed;
                if feed.older {
                    let last = feed.posts.last().map_or(i64::MAX, |p| p.n);
                    feed.posts.extend(page.posts.into_iter().filter(|p| p.n < last));
                } else {
                    feed.posts = page.posts;
                    feed.fresh = 0;
                }
                feed.more = page.more;
            },
        );
    }

    pub(super) fn show_posts_of(&mut self, card: Card) {
        let feed = &mut self.community.feed;
        feed.by = Some(card);
        feed.posts.clear();
        feed.again();
    }

    fn look_up(&mut self) {
        let typed = std::mem::take(&mut self.community.feed.typed).trim().to_string();
        let code = typed.to_lowercase();
        if social::valid_post(&code) {
            return self.open_post_by_id(&code);
        }
        self.community.feed.game = typed;
        self.new_feed();
    }

    fn new_feed(&mut self) {
        self.community.feed.posts.clear();
        self.community.feed.again();
        self.load_feed(None);
    }

    pub(super) fn posts_tab(&mut self, ui: &mut egui::Ui) {
        if !self.community.feed.loaded && !self.community.just_failed("feed") {
            self.load_feed(None);
        }
        let look = self.look();
        let (mut changed, mut typed) = (false, false);
        ui.horizontal(|ui| {
            let feed = &mut self.community.feed;
            for (from, label) in [(From::Friends, "Friends"), (From::Everyone, "Everyone"), (From::Mine, "Mine")] {
                let on = feed.by.is_none() && feed.from == from;
                if theme::choice(ui, label, on).clicked() && !on {
                    feed.by = None;
                    feed.from = from;
                    changed = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                changed |= icons::button(ui, Icon::Refresh, "Look for new posts", 34.0, DIM(), BG2()).clicked();
                if let Some(kind) = pick(ui, "feed-kind", 140.0, &KINDS, &feed.kind) {
                    feed.kind = kind.into();
                    changed = true;
                }
                let field = egui::TextEdit::singleline(&mut feed.typed).hint_text("Game or post code").char_limit(60).desired_width(180.0);
                let r = ui.add(field).on_hover_text("Type a game to only see posts about it, or a post's code to open it");
                typed = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !feed.typed.trim().is_empty();
            });
        });
        let feed = &mut self.community.feed;
        if feed.by.is_some() || !feed.game.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if let Some(name) = feed.by.as_ref().map(|c| c.shown().to_string())
                    && theme::chip(ui, &format!("Posts by {name}  ✕"), PINK()).on_hover_text("Back to all").clicked()
                {
                    feed.by = None;
                    changed = true;
                }
                if !feed.game.is_empty() && theme::chip(ui, &format!("{}  ✕", feed.game), BLUE()).on_hover_text("Show every game").clicked()
                {
                    feed.game.clear();
                    changed = true;
                }
            });
        }
        if typed {
            self.look_up();
        } else if changed {
            self.new_feed();
        }
        if self.community.feed.fresh > 0 && self.community.feed.shows_friends() {
            let n = self.community.feed.fresh;
            if theme::ghost_button(ui, &format!("Show {n} new {}", if n == 1 { "post" } else { "posts" })).clicked() {
                self.load_feed(None);
            }
        }
        ui.add_space(8.0);
        let mut open = None;
        let mut person = None;
        let mine = self.accounts.me.as_ref().map(|m| m.key.clone()).unwrap_or_default();
        theme::page(ui, egui::ScrollArea::vertical().id_salt("feed"), |ui| {
            let none = self.community.feed.posts.is_empty();
            if (none || !self.community.feed.loaded) && !self.list_line(ui, "feed", none) && none {
                return;
            }
            if none {
                let text = match (self.community.feed.from, self.community.feed.by.is_some()) {
                    (_, true) => "Nothing here that you can see.",
                    (From::Friends, _) => "Nothing yet. When your friends post something, it shows up here.",
                    (From::Everyone, _) => "Nobody has posted anything like that yet.",
                    (From::Mine, _) => "You haven't posted anything yet. Use the Post button up there.",
                };
                note(ui, text);
                return;
            }
            let (cols, size) = room(ui);
            let posts = std::mem::take(&mut self.community.feed.posts);
            for row in posts.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = theme::GAP;
                    for post in row {
                        let resp = card(ui, &mut self.community.pics, post, &look, size, post.by.key == mine);
                        if resp.clicked() {
                            open = Some(post.clone());
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Open").clicked() {
                                open = Some(post.clone());
                            }
                            if ui.button(format!("See {}'s profile", post.by.shown())).clicked() {
                                person = Some(post.by.key.clone());
                            }
                        });
                    }
                });
                ui.add_space(theme::GAP - ui.spacing().item_spacing.y);
            }
            self.community.feed.posts = posts;
            if self.community.feed.more {
                let last = self.community.feed.posts.last().map(|p| p.n);
                let near = ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, Vec2::new(10.0, 200.0)));
                if self.list_line(ui, "feed", true) && (theme::ghost_button(ui, "Show older").clicked() || near) {
                    self.load_feed(last);
                }
            }
            ui.add_space(20.0);
        });
        if let Some(p) = open {
            self.open_post_now(p);
        }
        if let Some(key) = person {
            self.open_person(&key);
        }
    }
}
