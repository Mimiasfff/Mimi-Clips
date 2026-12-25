use super::look::{self, Look};
use super::themes::Then;
use super::*;
use crate::app::looks::glance;
use crate::social::pictures::Size;
use crate::social::{KINDS, Page};
use crate::themes::Skin;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Wall {
    Posts,
    Themes,
}

impl Wall {
    fn list(self) -> &'static str {
        match self {
            Wall::Posts => "feed",
            Wall::Themes => "themes",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum From {
    #[default]
    Friends,
    Everyone,
    Mine,
    Found,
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
    word: String,
    typed: String,
}

impl Feed {
    pub(super) fn of_themes() -> Feed {
        Feed { from: From::Everyone, kind: "theme".into(), ..Default::default() }
    }

    pub(super) fn again(&mut self) {
        self.loaded = false;
        self.fresh = 0;
    }

    pub(super) fn failed(&mut self) {
        self.loaded = self.older;
    }

    #[cfg(debug_assertions)]
    pub(super) fn show_found(&mut self) {
        (self.from, self.by) = (From::Found, None);
        self.again();
    }

    fn shows_friends(&self) -> bool {
        self.by.is_none() && matches!(self.from, From::Friends | From::Everyone)
    }

    fn finds_me(&self) -> bool {
        self.by.is_none() && self.from == From::Found
    }

    fn from(&self) -> String {
        match (&self.by, self.from) {
            (Some(c), _) => c.key.clone(),
            (None, From::Friends) => "friends".into(),
            (None, From::Everyone) => "everyone".into(),
            (None, From::Mine | From::Found) => "me".into(),
        }
    }
}

const LEAST: f32 = 250.0;
const LOOK_EVERY: u64 = 900;

pub(super) fn room(ui: &egui::Ui) -> (usize, Vec2) {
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

pub(super) fn cover(ui: &egui::Ui, pics: &mut Pictures, post: &Post, rect: Rect, round: CornerRadius, look: &Look, skin: Option<&Skin>) {
    if let Some(skin) = skin {
        return glance::view(ui, rect, skin, round);
    }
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

pub(super) struct Shape {
    pub size: Vec2,
    pub mine: bool,
    pub badge: bool,
    pub counts: (bool, bool),
}

fn counts(p: &egui::Painter, art: Rect, post: &Post, (likes, comments): (bool, bool)) {
    let liked = if post.liked { (Icon::Liked, PINK()) } else { (Icon::Heart, theme::on_dark()) };
    let all = [(likes, post.likes, liked.0, liked.1), (comments, post.comments, Icon::Talk, theme::on_dark())];
    let mut left = art.left() + 6.0;
    for (_, n, icon, colour) in all.into_iter().filter(|(on, n, ..)| *on && *n > 0) {
        let g = p.layout_no_wrap(n.to_string(), mono(11.5), theme::on_dark());
        let at = Rect::from_min_size(Pos2::new(left, art.bottom() - g.size().y - 12.0), g.size() + Vec2::new(28.0, 4.0));
        p.rect_filled(at, theme::corner(5), Color32::from_black_alpha(190));
        icons::paint(p, icon, at.left_center() + Vec2::new(12.0, 0.0), 11.0, colour);
        p.galley(at.min + Vec2::new(22.0, 2.0), g, theme::on_dark());
        left = at.right() + 4.0;
    }
}

pub(super) fn card(
    ui: &mut egui::Ui,
    pics: &mut Pictures,
    post: &Post,
    look: &Look,
    Shape { size, mine, badge, counts: shown }: Shape,
    skin: Option<&Skin>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    theme::named(&resp, &format!("Post: {}", share::title(post)));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hovered = resp.contains_pointer();
    let (state, fill) = if hovered { (State::Hot, BG2()) } else { (State::Plain, BG1()) };
    let coat = theme::Coat::new(Part::Clip, state, fill, Stroke::NONE, R_LG);
    coat.under(ui.painter(), rect);
    let art = Rect::from_min_size(rect.min, Vec2::new(size.x, size.x * 9.0 / 16.0));
    cover(ui, pics, post, art, coat.top(), look, skin);
    let p = ui.painter_at(rect);
    if post.kind == "clip" && hovered {
        p.circle_filled(art.center(), 22.0, Color32::from_black_alpha(150));
        icons::paint(&p, Icon::Play, art.center() + Vec2::new(2.0, 0.0), 18.0, theme::on_dark());
    }
    let words = match post.kind.as_str() {
        _ if !badge => String::new(),
        _ if skin.is_some() => "Theme".into(),
        "clip" => post.file.as_ref().map_or_default(|f| media::human_time(f.secs)),
        "shot" => "Screenshot".into(),
        _ => post.config_name.rsplit_once('.').map_or("Config".into(), |(_, e)| format!(".{e}")),
    };
    if !words.is_empty() {
        let g = p.layout_no_wrap(words, mono(11.5), theme::on_dark());
        let at = Rect::from_min_size(art.right_bottom() - g.size() - Vec2::new(16.0, 12.0), g.size() + Vec2::new(10.0, 4.0));
        p.rect_filled(at, theme::corner(5), Color32::from_black_alpha(190));
        p.galley(at.min + Vec2::new(5.0, 2.0), g, theme::on_dark());
    }
    counts(&p, art, post, shown);
    if post.pinned {
        icons::paint(&p, Icon::Pin, art.left_top() + Vec2::new(18.0, 18.0), 16.0, theme::on_dark());
    }
    let c = Pos2::new(rect.left() + 27.0, art.bottom() + 33.0);
    look::paint_face(ui, pics, &post.by, c, 15.0, look, None);
    let left = rect.left() + 54.0;
    let most = rect.right() - left - 12.0;
    theme::one_line(&p, Pos2::new(left, art.bottom() + 20.0), share::title(post), font_semi(14.0), WHITE(), most);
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
        p.rect_filled(art, coat.top(), Color32::from_black_alpha(205));
        let text = if post.is_held() { "Hidden while it's checked" } else { "Taken down" };
        p.text(art.center(), egui::Align2::CENTER_CENTER, text, font_semi(14.0), theme::on_dark());
    }
    coat.over(ui.painter(), rect);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl Community {
    pub(super) fn wall(&mut self, wall: Wall) -> &mut Feed {
        match wall {
            Wall::Posts => &mut self.feed,
            Wall::Themes => &mut self.themes,
        }
    }

    pub(super) fn walls(&mut self) -> [&mut Feed; 2] {
        [&mut self.feed, &mut self.themes]
    }
}

fn found(client: &Client, codes: Vec<String>, before: Option<i64>) -> Result<Page, Trouble> {
    let page = client.act("/v1/posts/found", json!({ "codes": codes, "before": before }))?;
    Ok(serde_json::from_value(page).unwrap_or_default())
}

impl App {
    pub(super) fn look_for_matches(&mut self) {
        let can = self.finds_matches() && self.account().is_some() && self.accounts.about.as_ref().is_some_and(|a| a.found);
        if !can || !self.community.stale("matches", LOOK_EVERY) {
            return;
        }
        let codes = self.match_codes();
        if codes.is_empty() {
            return;
        }
        self.ask(
            "matches",
            "",
            move |c| found(c, codes, None),
            |app, page| {
                let upto = app.cfg.account.found_upto;
                let fresh: Vec<&Post> = page.posts.iter().filter(|p| p.n > upto && p.me.is_empty()).collect();
                let Some(first) = fresh.first() else { return };
                let text = match fresh.len() {
                    1 => format!("{} posted “{}”", hide::name(first.by.shown()), share::title(first)),
                    n => format!(
                        "{} posted “{}”, and there {} more",
                        hide::name(first.by.shown()),
                        share::title(first),
                        if n == 2 { "is 1" } else { "are" }
                    ),
                };
                app.cfg.account.found_upto = first.n;
                app.cfg.save();
                app.community.just_found += fresh.len();
                if app.community.feed.finds_me() {
                    app.community.feed.again();
                }
                app.pop_up(app.cfg.account.notify_found && !app.window_focused, "A clip from one of your matches", &text);
            },
        );
    }

    pub(in crate::app) fn look_again_for_matches(&mut self) {
        self.community.fresh.remove("matches");
        self.community.matched.clear();
        if self.community.feed.finds_me() {
            self.community.feed.posts.clear();
            self.community.feed.again();
        }
    }

    fn load_feed(&mut self, wall: Wall, before: Option<i64>) {
        let f = self.community.wall(wall);
        f.older = before.is_some();
        f.loaded = true;
        let finds = f.finds_me();
        let last = before.map_or(String::new(), |n| n.to_string());
        let word = if wall == Wall::Themes { "find" } else { "game" };
        let path = social::address("/v1/feed", &[("from", &f.from()), ("kind", &f.kind), (word, &f.word), ("before", &last)]);
        let codes = if finds { self.match_codes() } else { vec![] };
        let which = if finds { format!("found {last}") } else { path.clone() };
        self.ask(
            wall.list(),
            &which,
            move |c| if finds { found(c, codes, before) } else { c.get::<Page>(&path) },
            move |app, page| {
                if finds {
                    let new = page.posts.iter().filter(|p| p.me.is_empty()).map(|p| p.id.clone());
                    app.community.matched.extend(new);
                    app.community.just_found = 0;
                }
                let feed = app.community.wall(wall);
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

    fn look_up(&mut self, wall: Wall) {
        let typed = std::mem::take(&mut self.community.wall(wall).typed).trim().to_string();
        let code = typed.to_lowercase();
        if social::valid_post(&code) {
            return self.open_post_by_id(&code);
        }
        self.community.wall(wall).word = typed;
        self.new_feed(wall);
    }

    fn new_feed(&mut self, wall: Wall) {
        let feed = self.community.wall(wall);
        feed.posts.clear();
        feed.again();
        self.load_feed(wall, None);
    }

    pub(super) fn posts_tab(&mut self, ui: &mut egui::Ui, wall: Wall) {
        let list = wall.list();
        if !self.community.wall(wall).loaded && !self.community.just_failed(list) {
            self.load_feed(wall, None);
        }
        let look = self.look();
        let (mut changed, mut typed, mut post) = (false, false, false);
        let finds = wall == Wall::Posts && self.accounts.about.as_ref().is_some_and(|a| a.found);
        let found = match self.community.just_found {
            0 => "I'm in".to_string(),
            n => format!("I'm in ({n})"),
        };
        ui.horizontal(|ui| {
            let feed = self.community.wall(wall);
            let choices = [(From::Friends, "Friends"), (From::Everyone, "Everyone"), (From::Mine, "Mine"), (From::Found, found.as_str())];
            for (from, label) in choices.into_iter().filter(|(from, _)| finds || *from != From::Found) {
                let on = feed.by.is_none() && feed.from == from;
                if theme::choice(ui, label, on).clicked() && !on {
                    feed.by = None;
                    feed.from = from;
                    changed = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                changed |= icons::button(ui, Icon::Refresh, "Look for new posts", 34.0, DIM(), BG2()).clicked();
                if feed.finds_me() {
                    return;
                }
                if wall == Wall::Themes {
                    post = theme::ghost_button(ui, "Post a theme").on_hover_text("Post one of your own themes").clicked();
                } else if let Some(kind) = pick(ui, "feed-kind", 140.0, &KINDS, &feed.kind) {
                    feed.kind = kind.into();
                    changed = true;
                }
                let (hint, about) = match wall {
                    Wall::Posts => ("Game or post code", "Type a game to only see posts about it, or a post's code to open it"),
                    Wall::Themes => ("Name or post code", "Type a part of a theme's name, or a post's code to open it"),
                };
                let field = egui::TextEdit::singleline(&mut feed.typed).hint_text(hint).char_limit(60).desired_width(180.0);
                let r = ui.add(field).on_hover_text(about);
                typed = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !feed.typed.trim().is_empty();
            });
        });
        if post {
            self.post_a_theme(None);
        }
        if self.community.wall(wall).finds_me() {
            self.about_finding(ui);
        }
        let feed = self.community.wall(wall);
        if feed.by.is_some() || (!feed.word.is_empty() && !feed.finds_me()) {
            ui.horizontal_wrapped(|ui| {
                if let Some(name) = feed.by.as_ref().map(|c| c.shown().to_string())
                    && theme::chip(ui, &format!("Posts by {name}  ✕"), PINK()).on_hover_text("Back to all").clicked()
                {
                    feed.by = None;
                    changed = true;
                }
                let all = if wall == Wall::Themes { "Show every theme" } else { "Show every game" };
                if !feed.word.is_empty() && theme::chip(ui, &format!("{}  ✕", feed.word), BLUE()).on_hover_text(all).clicked() {
                    feed.word.clear();
                    changed = true;
                }
            });
        }
        if typed {
            self.look_up(wall);
        } else if changed {
            self.new_feed(wall);
        }
        let n = self.community.wall(wall).fresh;
        if n > 0 && self.community.wall(wall).shows_friends() {
            let what = if wall == Wall::Themes { "theme" } else { "post" };
            if theme::ghost_button(ui, &format!("Show {n} new {what}{}", if n == 1 { "" } else { "s" })).clicked() {
                self.load_feed(wall, None);
            }
        }
        ui.add_space(8.0);
        let (mut open, mut person, mut take) = (None, None, None);
        let mine = self.accounts.me.as_ref().map(|m| m.key.clone()).unwrap_or_default();
        let counts = (self.cfg.account.likes, self.cfg.account.comments);
        let looks = self.finds_matches();
        theme::page(ui, egui::ScrollArea::vertical().id_salt(list), |ui| {
            let feed = self.community.wall(wall);
            let (none, loaded, from, of_one, found) =
                (feed.posts.is_empty(), feed.loaded, feed.from, feed.by.is_some(), !feed.word.is_empty());
            if (none || !loaded) && !self.list_line(ui, list, none) && none {
                return;
            }
            if none {
                let text = match (from, of_one) {
                    (_, true) => "Nothing here that you can see.",
                    _ if found && wall == Wall::Themes => "No theme has that in its name.",
                    (From::Friends, _) if wall == Wall::Themes => "None yet. When your friends post a theme, it shows up here.",
                    (From::Everyone, _) if wall == Wall::Themes => "Nobody has posted a theme yet. Yours could be the first.",
                    (From::Mine, _) if wall == Wall::Themes => "You haven't posted a theme yet. Use the button up there.",
                    (From::Friends, _) => "Nothing yet. When your friends post something, it shows up here.",
                    (From::Everyone, _) => "Nobody has posted anything like that yet.",
                    (From::Mine, _) => "You haven't posted anything yet. Use the Post button up there.",
                    (From::Found, _) if looks => "Nothing yet. When someone posts a clip from one of your matches, it shows up here.",
                    (From::Found, _) => "You aren't shown on any clip yet.",
                };
                note(ui, text);
                return;
            }
            let (cols, size) = room(ui);
            let posts = std::mem::take(&mut self.community.wall(wall).posts);
            for row in posts.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = theme::GAP;
                    for post in row {
                        let there = ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, size));
                        let skin = if there { self.theme_look(ui.ctx(), post, look.pictures) } else { None };
                        let usable = post.is_theme() && post.hidden.is_empty();
                        let shape = Shape { size, mine: post.by.key == mine, badge: !usable, counts };
                        let resp = card(ui, &mut self.community.pics, post, &look, shape, skin.as_deref());
                        if resp.clicked() {
                            open = Some(post.clone());
                        }
                        if usable && there && self.use_button(ui, post, resp.rect) {
                            take = Some((post.clone(), Then::Use));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Open").clicked() {
                                open = Some(post.clone());
                            }
                            if usable && ui.button("Try it").clicked() {
                                take = Some((post.clone(), Then::Try));
                            }
                            if ui.button(format!("See {}'s profile", post.by.shown())).clicked() {
                                person = Some(post.by.key.clone());
                            }
                        });
                    }
                });
                ui.add_space(theme::GAP - ui.spacing().item_spacing.y);
            }
            let last = posts.last().map(|p| p.n);
            self.community.wall(wall).posts = posts;
            if self.community.wall(wall).more {
                let near = ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, Vec2::new(10.0, 200.0)));
                if self.list_line(ui, list, true) && (theme::ghost_button(ui, "Show older").clicked() || near) {
                    self.load_feed(wall, last);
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
        if let Some((post, then)) = take {
            self.take_theme(&post, then);
        }
    }

    fn about_finding(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        if self.cfg.account.find_me {
            ui.horizontal_wrapped(|ui| {
                note(ui, "Clips from matches you were in, and clips that show your name.");
                if theme::mini_button(ui, "Change this").clicked() {
                    let ctx = self.ctx.clone();
                    self.open_setting(&ctx, SettingsPage::Account, "Clips from my matches");
                }
            });
            return;
        }
        box_of(ui, "Find clips you're in", |ui| {
            ui.label("Someone in your match may have posted the moment you'd like to see again. This works for Counter-Strike 2, Dota 2 and Rocket League.");
            self.find_me_switch(ui);
        });
    }
}
