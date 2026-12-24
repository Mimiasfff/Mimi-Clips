use super::settings::{card as box_of, hint, note};
use super::*;
use crate::account::{self, Client, Heard, Json, Live, Stopped, Trouble};
use crate::config::FirstPage;
use crate::social::pictures::{self, Pictures};
use crate::social::{self, Card, Chat, Circle, Ids, Invite, News, Person, Post, Relation, Space, Waiting};
use serde_json::json;

mod along;
mod badges;
mod chat;
mod feed;
mod groups;
mod look;
mod me;
mod people;
mod safety;
mod share;
mod top;
#[cfg(all(test, windows))]
mod trial;
mod watch;

use look::Look;

type Apply = Box<dyn FnOnce(&mut App) + Send>;
type Slot = (&'static str, String);

struct Reply {
    number: u64,
    slot: Slot,
    result: Result<Apply, Trouble>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Wire {
    #[default]
    Off,
    Connecting,
    Ready,
    Refused,
}

struct Confirm {
    title: String,
    text: &'static str,
    button: &'static str,
    then: Apply,
}

const TRY_AGAIN: Duration = Duration::from_secs(30);
const LISTS: [&str; 11] = ["feed", "friends", "chats", "history", "profile", "ids", "person", "post", "found", "space", "embed"];

pub(super) fn clear_copies() {
    share::clear_copies();
}

pub(super) struct Community {
    tx: std::sync::mpsc::Sender<Reply>,
    rx: Receiver<Reply>,
    asked: u64,
    busy: HashMap<Slot, u64>,
    failed: HashMap<&'static str, (String, Instant)>,
    fresh: HashMap<&'static str, Instant>,
    client: Option<Client>,
    live: Option<Live>,
    wire: Wire,
    pics: Pictures,
    pub(super) tab: FirstPage,
    seen: bool,
    waiting: Waiting,
    circle: Option<Circle>,
    chats: Option<Vec<Chat>>,
    has_groups: bool,
    asks: Vec<Invite>,
    making: Option<groups::Making>,
    panel: Option<groups::Panel>,
    talk: Option<chat::Talk>,
    feed: feed::Feed,
    known: HashMap<String, Option<Box<Post>>>,
    open: Option<watch::Open>,
    person: Option<people::PersonView>,
    find: people::Find,
    mine: Option<Person>,
    edit: me::Edit,
    ids: Option<Ids>,
    picking: me::Picking,
    outbox: chat::Outbox,
    parcels: share::Parcels,
    sharing: Option<share::Dialog>,
    aside: Option<share::Dialog>,
    report: Option<safety::Report>,
    appeal: String,
    link: Option<String>,
    confirm: Option<Confirm>,
    space: Option<Space>,
    tidied: Option<Instant>,
}

impl Community {
    pub(super) fn new(ctx: &egui::Context, tab: FirstPage, client: Option<Client>) -> Community {
        let (tx, rx) = channel();
        Community {
            tx,
            rx,
            asked: 0,
            busy: HashMap::new(),
            failed: HashMap::new(),
            fresh: HashMap::new(),
            pics: Pictures::new(ctx.clone(), client.clone()),
            client,
            live: None,
            wire: Wire::Off,
            tab,
            seen: false,
            waiting: Waiting::default(),
            circle: None,
            chats: None,
            has_groups: false,
            asks: Vec::new(),
            making: None,
            panel: None,
            talk: None,
            feed: feed::Feed::default(),
            known: HashMap::new(),
            open: None,
            person: None,
            find: people::Find::default(),
            mine: None,
            edit: me::Edit::default(),
            ids: None,
            picking: me::Picking::default(),
            outbox: chat::Outbox::default(),
            parcels: share::Parcels::default(),
            sharing: None,
            aside: None,
            report: None,
            appeal: String::new(),
            link: None,
            confirm: None,
            space: None,
            tidied: None,
        }
    }

    fn start_over(&mut self, ctx: &egui::Context, client: Option<Client>) {
        let (seen, tidied) = (self.seen, self.tidied);
        *self = Community { seen, tidied, ..Community::new(ctx, self.tab, client) };
    }

    pub(super) fn drop_draft(&mut self) {
        self.aside = None;
    }

    fn working(&self, what: &'static str) -> bool {
        self.busy.keys().any(|s| s.0 == what)
    }

    fn just_failed(&self, what: &'static str) -> bool {
        self.failed.get(what).is_some_and(|(_, at)| at.elapsed() < TRY_AGAIN)
    }

    fn stale(&self, what: &'static str, secs: u64) -> bool {
        !self.working(what) && !self.just_failed(what) && self.fresh.get(what).is_none_or(|t| t.elapsed() > Duration::from_secs(secs))
    }

    fn unread(&self) -> u32 {
        self.chats.as_ref().map_or(self.waiting.messages, |all| all.iter().filter(|c| !c.muted).map(|c| c.unread).sum())
    }

    pub(super) fn count(&self) -> usize {
        (self.unread() + self.waiting.group_asks + self.waiting.asking) as usize
    }

    fn everyone(&mut self, key: &str, mut change: impl FnMut(&mut Card)) {
        let circle = self.circle.iter_mut().flat_map(|c| c.friends.iter_mut());
        let chats = self.chats.iter_mut().flatten().map(|c| &mut c.with);
        let talk = self.talk.iter_mut().flat_map(chat::Talk::cards);
        let person = self.person.iter_mut().filter_map(|p| p.person.as_mut()).map(|p| &mut p.card);
        circle.chain(chats).chain(talk).chain(person).filter(|c| c.key == key).for_each(&mut change);
    }
}

fn plain(text: &str) -> String {
    let short: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(140).collect();
    short.replace('<', "‹").replace('>', "›").replace('&', "＆")
}

fn tab(ui: &mut egui::Ui, label: &str, count: u32, on: bool) -> bool {
    let g = ui.painter().layout_no_wrap(label.into(), font_semi(14.0), if on { WHITE() } else { DIM() });
    let more = if count > 0 { 26.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 26.0 + more, 34.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, label));
    let p = ui.painter();
    if on {
        p.rect_filled(r, CornerRadius::same(R_MD), BG3());
        let line = Rect::from_center_size(Pos2::new(r.center().x, r.bottom() - 3.0), Vec2::new(r.width() - 26.0, 2.5));
        p.rect_filled(line, CornerRadius::same(2), PINK());
    } else if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(R_MD), BG2());
    }
    p.galley(Pos2::new(r.left() + 13.0, r.center().y - g.size().y / 2.0), g, WHITE());
    if count > 0 {
        let c = Pos2::new(r.right() - 20.0, r.center().y);
        p.circle_filled(c, 9.0, PINK());
        p.text(c, egui::Align2::CENTER_CENTER, count.min(99).to_string(), font_bold(10.5), BG0());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn lfg_tab(ui: &mut egui::Ui) {
    ui.centered_and_justified(|ui| ui.label(RichText::new("maybe one day..").font(font_semi(24.0)).color(DIM())));
}

fn pick(ui: &mut egui::Ui, id: &str, width: f32, choices: &[social::Choice], now: &str) -> Option<&'static str> {
    let shown = choices.iter().find(|(w, _)| *w == now).unwrap_or(&choices[0]).1;
    let mut picked = None;
    egui::ComboBox::from_id_salt(id).width(width).selected_text(shown).show_ui(ui, |ui| {
        for (word, label) in choices {
            if ui.selectable_label(*word == now, *label).clicked() && *word != now {
                picked = Some(*word);
            }
        }
    });
    picked
}

impl App {
    fn look(&self) -> Look {
        let a = &self.cfg.account;
        Look {
            time: self.motion.time,
            awake: self.motion.on,
            moving: self.cfg.animations && a.moving,
            styles: a.styles,
            pictures: a.pictures,
            badges: a.badges,
        }
    }

    fn ask<T: Send + 'static>(
        &mut self,
        what: &'static str,
        which: &str,
        work: impl FnOnce(&Client) -> Result<T, Trouble> + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        let Some(client) = self.client() else { return };
        let slot = (what, which.to_string());
        let c = &mut self.community;
        if LISTS.contains(&what) && what != "embed" {
            c.busy.retain(|s, _| s.0 != what);
        } else if c.busy.contains_key(&slot) {
            return;
        }
        c.failed.remove(what);
        c.asked += 1;
        c.busy.insert(slot.clone(), c.asked);
        let (tx, ctx, number) = (c.tx.clone(), self.ctx.clone(), c.asked);
        std::thread::spawn(move || {
            let result = work(&client).map(|v| Box::new(move |app: &mut App| then(app, v)) as Apply);
            let _ = tx.send(Reply { number, slot, result });
            ctx.request_repaint();
        });
    }

    fn tell_server(&mut self, path: &'static str, which: &str, body: Json, then: impl FnOnce(&mut App) + Send + 'static) {
        self.ask(path, which, move |c| c.act(path, body), move |app, _| then(app));
    }

    pub(super) fn poll_community(&mut self) {
        let client = self.client();
        if self.community.client != client {
            let ctx = self.ctx.clone();
            self.community.start_over(&ctx, client.clone());
        }
        self.community.pics.let_move(self.cfg.animations && self.cfg.account.moving);
        let due = self.community.tidied.unwrap_or(self.created).elapsed()
            > Duration::from_secs(if self.community.tidied.is_some() { 300 } else { 20 });
        if due && crate::social::files::grew() {
            self.community.tidied = Some(Instant::now());
            let most = self.cfg.account.cache_mb;
            std::thread::spawn(move || pictures::tidy(most));
        }
        let held = self.accounts.me.as_ref().is_some_and(|m| m.on_hold().is_some());
        let on = !held && (self.cfg.account.live || self.view == View::Community);
        if let Some(client) = client.filter(|_| on) {
            if self.community.live.is_none() {
                let ctx = self.ctx.clone();
                self.community.wire = Wire::Connecting;
                self.community.live = Some(Live::start(client, "/v1/live".into(), move || ctx.request_repaint()));
            }
        } else if self.community.live.take().is_some() {
            self.community.wire = Wire::Off;
        }
        let heard: Vec<Heard> = self.community.live.iter().flat_map(|l| l.rx.try_iter()).collect();
        for h in heard {
            self.heard(h);
        }
        while let Ok(r) = self.community.rx.try_recv() {
            if self.community.busy.get(&r.slot) != Some(&r.number) {
                continue;
            }
            self.community.busy.remove(&r.slot);
            match r.result {
                Ok(apply) => {
                    self.community.fresh.insert(r.slot.0, Instant::now());
                    apply(self);
                }
                Err(t) => self.refused(r.slot.0, t),
            }
        }
        self.keep_local_time();
        self.poll_parcels();
        self.community.pics.poll();
    }

    fn keep_local_time(&mut self) {
        let utc = social::utc_minutes();
        if self.community.waiting.utc.is_some_and(|before| before != utc) {
            self.community.waiting.utc = Some(utc);
            self.tell_server("/v1/privacy", "clock", json!({ "utc": utc }), move |app| {
                if let Some(m) = &mut app.community.mine {
                    m.utc = Some(utc);
                }
            });
        }
    }

    fn refused(&mut self, what: &'static str, t: Trouble) {
        match t.code.as_str() {
            "session" => return self.lost_session(t.message),
            "stopped" => self.refresh_account(true),
            "group_chat" => return self.group_is_gone(what, t.message),
            _ => {}
        }
        if what == "/v1/chat/send" {
            self.sending_failed();
        }
        if LISTS.contains(&what) {
            if what == "feed" {
                self.community.feed.failed();
            }
            self.community.failed.insert(what, (t.message, Instant::now()));
        } else {
            if what == "/v1/privacy" {
                self.load_profile();
            }
            log::warn("Account", format!("Request refused ({})", if t.code.len() < 20 { t.code.as_str() } else { "other" }));
            self.toast(t.message, RED());
        }
    }

    fn pop_up(&self, on: bool, title: &str, body: &str) {
        let playing = self.games.playing.load(std::sync::atomic::Ordering::Relaxed) != 0;
        if on && (self.cfg.account.notify_in_game || !playing) {
            self.announce(&plain(title), &plain(body), false);
        }
    }

    fn heard(&mut self, h: Heard) {
        match h {
            Heard::Ready(waiting) => {
                self.community.wire = Wire::Ready;
                self.community.waiting = waiting;
                self.community.failed.clear();
                for what in ["friends", "history"] {
                    self.community.fresh.remove(what);
                }
                if self.community.chats.is_some() {
                    self.load_chats();
                }
            }
            Heard::Lost => self.community.wire = Wire::Connecting,
            Heard::Refused(401) => self.refresh_account(true),
            Heard::Refused(_) => {
                self.community.wire = Wire::Refused;
                self.refresh_account(true);
            }
            Heard::News(news) => self.news(*news),
            Heard::Here { .. } | Heard::Group(_) | Heard::Clip { .. } => {}
        }
    }

    fn news(&mut self, news: News) {
        let settings = self.cfg.account.clone();
        match news {
            News::Message(m) => self.message_came(m),
            News::GroupChat { key } => self.chat_group_changed(&key),
            News::GroupAsk { name, by } => self.invite_came(&name, &by),
            News::Edited(m) => self.message_changed(m),
            News::Gone { n, with } => self.message_gone(n, &with),
            News::Seen { by, upto } => {
                if let Some(t) = self.community.talk.as_mut().filter(|t| t.with.key == by) {
                    t.seen = t.seen.max(upto);
                }
            }
            News::Presence { key, state, emoji, says } => {
                self.community.everyone(&key, |c| {
                    c.state.clone_from(&state);
                    c.emoji.clone_from(&emoji);
                    c.says.clone_from(&says);
                });
                if let Some(c) = &mut self.community.circle {
                    c.sort();
                }
            }
            News::Friend(card) => {
                let c = &mut self.community;
                let asked = c.circle.as_ref().is_some_and(|c| c.asked.iter().any(|a| a.key == card.key));
                if let Some(circle) = &mut c.circle {
                    circle.drop(&card.key);
                    circle.friends.push(card.clone());
                    circle.sort();
                }
                c.fresh.remove("friends");
                self.now_related(&card.key, Relation::Friend);
                if asked {
                    let text = format!("{} is your friend now", card.name);
                    self.toast(text.clone(), GREEN());
                    self.pop_up(settings.notify_requests && !self.window_focused, "MimiClip", &text);
                }
            }
            News::Unfriend(key) => {
                if let Some(circle) = &mut self.community.circle {
                    circle.friends.retain(|f| f.key != key);
                }
                self.now_related(&key, Relation::None);
            }
            News::Asking(card) => {
                let text = format!("{} wants to be friends", card.name);
                let key = card.key.clone();
                if let Some(circle) = &mut self.community.circle {
                    circle.asking.retain(|a| a.key != key);
                    circle.asking.insert(0, card);
                }
                self.now_related(&key, Relation::Asking);
                self.toast(text.clone(), BLUE());
                self.pop_up(settings.notify_requests && !self.window_focused, "Friend request", &text);
            }
            News::Post { by, title, .. } => {
                self.community.feed.fresh += 1;
                let name =
                    self.community.circle.as_ref().and_then(|c| c.friends.iter().find(|f| f.key == by)).map(|f| f.shown().to_string());
                self.pop_up(settings.notify_posts, &format!("{} posted something", name.as_deref().unwrap_or("A friend")), &title);
            }
            News::Notice(n) => {
                self.pop_up(true, "A message from MimiClip", &n.text);
                self.community.waiting.notices.push(n);
                self.refresh_account(true);
            }
            News::Id(id) => {
                self.toast(format!("Your user ID is {id} now"), GREEN());
                self.community.fresh.remove("ids");
                self.community.fresh.remove("profile");
                self.refresh_account(true);
            }
        }
    }

    fn now_related(&mut self, key: &str, how: Relation) {
        let c = &mut self.community;
        if let Some(p) = c.person.as_mut().and_then(|p| p.person.as_mut()).filter(|p| p.card.key == key) {
            p.relation = how;
        }
        c.fresh.remove("history");
        match &c.circle {
            Some(circle) => c.waiting.asking = circle.asking.len() as u32,
            None => self.load_friends(),
        }
    }

    pub(super) fn account_space(&mut self) -> Option<(u64, u64)> {
        if self.community.stale("space", 300) {
            self.ask("space", "", |c| c.get::<Space>("/v1/space"), |app, s| app.community.space = Some(s));
        }
        self.community.space.as_ref().map(|s| (s.used, s.most))
    }

    pub(super) fn friends(&mut self) -> Vec<Card> {
        if self.community.stale("friends", 120) {
            self.load_friends();
        }
        self.community.circle.as_ref().map_or_default(|c| c.friends.clone())
    }

    fn load_friends(&mut self) {
        self.ask(
            "friends",
            "",
            |c| c.get::<Circle>("/v1/friends"),
            |app, mut circle| {
                circle.sort();
                app.community.waiting.asking = circle.asking.len() as u32;
                app.community.circle = Some(circle);
            },
        );
    }

    fn list_line(&mut self, ui: &mut egui::Ui, what: &'static str, empty: bool) -> bool {
        if let Some((why, _)) = self.community.failed.get(what).cloned() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(why).color(PINK()));
                if theme::ghost_button(ui, "Try again").clicked() {
                    self.community.failed.remove(what);
                    self.community.fresh.remove(what);
                }
            });
            return false;
        }
        if empty && self.community.working(what) {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Loading…").color(DIM()));
            });
            return false;
        }
        true
    }

    pub(super) fn community_view(&mut self, ui: &mut egui::Ui) {
        let Some(at) = account::server(&self.cfg.account.server).filter(|_| self.cfg.account.enabled) else {
            self.view = View::Library;
            return;
        };
        if self.account().is_none() {
            return self.community_welcome(ui, &at);
        }
        self.refresh_account(false);
        if !self.community.seen {
            self.community.seen = true;
            self.community.tab = self.cfg.account.first_page;
        }
        if let Some(stopped) = self.accounts.me.as_ref().and_then(|m| m.on_hold().cloned()) {
            return self.stopped_view(ui, &stopped);
        }
        self.community_header(ui);
        ui.add_space(10.0);
        self.notices(ui);
        self.parcel_progress(ui);
        if !self.cfg.account.pages().any(|p| p == self.community.tab) {
            self.community.tab = FirstPage::Posts;
        }
        match self.community.tab {
            FirstPage::Posts => self.posts_tab(ui),
            FirstPage::Friends => self.friends_tab(ui),
            FirstPage::Messages => self.messages_tab(ui),
            FirstPage::Lfg => lfg_tab(ui),
            FirstPage::Me => self.me_tab(ui),
        }
    }

    fn community_welcome(&mut self, ui: &mut egui::Ui, at: &str) {
        theme::page(ui, egui::ScrollArea::vertical(), |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(560.0_f32.min(ui.available_width()));
                ui.add_space(26.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 48.0, WHITE());
                egui::Image::new(&self.brand.angel).corner_radius(CornerRadius::same(47)).paint_at(ui, r.shrink(1.0));
                ui.add_space(8.0);
                ui.label(RichText::new("Community").font(font_bold(26.0)).color(WHITE()));
                ui.label(
                    RichText::new("Add friends, message each other, and share clips, screenshots and setups.")
                        .font(font(14.0))
                        .color(DIM()),
                );
                ui.add_space(14.0);
                box_of(ui, "", |ui| {
                    ui.with_layout(Layout::top_down(Align::Min), |ui| self.sign_in_card(ui, at));
                });
                if theme::ghost_button(ui, "I don't want this page").clicked() {
                    self.cfg.account.enabled = false;
                    self.toast("Hidden. You can bring it back in Settings › Account.", WHITE());
                }
                ui.add_space(20.0);
            });
        });
    }

    pub(super) fn sidebar_profile(&mut self, ui: &mut egui::Ui) {
        let held = self.accounts.me.as_ref().is_some_and(|m| m.on_hold().is_some());
        let active = self.cfg.account.sidebar_profile && self.community_on() && !held;
        let show = active && self.community.client.is_some();
        if show
            && self.community.wire == Wire::Ready
            && self.community.mine.is_none()
            && !self.community.failed.contains_key("profile")
            && self.community.stale("profile", 60)
        {
            self.load_profile();
        }
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), if active { Sense::click() } else { Sense::hover() });
        let hot = active && (resp.hovered() || resp.has_focus());
        let p = ui.painter();
        let center = rect.left_center() + Vec2::new(29.0, 0.0);
        if active {
            p.rect_filled(rect, CornerRadius::same(R_LG), if hot { BG3() } else { BG2() });
            if hot {
                theme::stroke_rect(p, rect, R_LG, Stroke::new(1.0, PINK()));
            }
        }
        let look = Look { moving: false, ..self.look() };
        let card = self.community.mine.as_ref().filter(|_| show).map(|m| &m.card);
        let name = if let Some(card) = card {
            if crate::themes::current_theme().ears
                && self.cfg.decorations
                && (!look.styles || card.style.frame.as_deref().is_none_or(str::is_empty))
            {
                crate::themes::ears(p, center, 18.0);
            }
            look::paint_face(ui, &mut self.community.pics, card, center, 18.0, &look, None);
            card.shown()
        } else {
            let icon = Rect::from_center_size(center, Vec2::splat(38.0));
            if crate::themes::current_theme().ears && self.cfg.decorations {
                crate::themes::ears(p, center, 19.0);
            }
            p.circle_filled(center, 19.0, Color32::WHITE);
            egui::Image::new(&self.brand.kitty).corner_radius(CornerRadius::same(19)).paint_at(ui, icon);
            "MimiClip"
        };
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font_bold(16.0), WHITE());
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 84.0).max(1.0));
        let title = p.layout_job(job);
        let at = rect.left_center() + Vec2::new(58.0, 0.0);
        p.galley(at - Vec2::new(0.0, title.size().y * 0.5 + if active { 9.0 } else { 0.0 }), title, WHITE());
        if !active {
            return;
        }
        let action = if show { "View profile" } else { "Sign in to Community" };
        let ink = if hot { WHITE() } else { DIM() };
        p.text(at + Vec2::new(0.0, 11.0), egui::Align2::LEFT_CENTER, action, font(12.0), ink);
        let tip = rect.right_center() - Vec2::new(14.0, 0.0);
        p.add(egui::Shape::line(vec![tip - Vec2::new(4.0, 4.0), tip, tip + Vec2::new(-4.0, 4.0)], Stroke::new(1.6, ink)));
        theme::named(&resp, action);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            if show {
                self.preview_profile();
            } else {
                self.view = View::Community;
            }
        }
    }

    fn community_header(&mut self, ui: &mut egui::Ui) {
        let look = self.look();
        let roomy = ui.available_width() > 800.0;
        theme::button_row(ui, |ui| {
            if roomy {
                ui.label(RichText::new("Community").font(font_bold(24.0)).color(WHITE()));
                ui.add_space(12.0);
            }
            for page in self.cfg.account.pages() {
                let count = match page {
                    FirstPage::Friends => self.community.waiting.asking,
                    FirstPage::Messages => self.community.unread() + self.community.waiting.group_asks,
                    _ => 0,
                };
                if tab(ui, page.label(), count, self.community.tab == page) {
                    self.community.tab = page;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.presence_menu(ui, &look);
                if theme::primary_button(ui, "Post", PINK(), true)
                    .on_hover_text("Post a clip, a screenshot, your setup or a config file")
                    .clicked()
                {
                    self.open_share();
                }
                let (dot, text) = match self.community.wire {
                    Wire::Ready => return,
                    Wire::Off => (FAINT(), "Not live"),
                    Wire::Connecting => (PINK(), "Connecting…"),
                    Wire::Refused => (RED(), "No live updates"),
                };
                let about = match self.community.wire {
                    Wire::Refused => "The server doesn't give this account live updates right now. Until it does, use the refresh buttons.",
                    _ => "New messages show up once it's connected.",
                };
                ui.label(RichText::new(text).font(font(12.0)).color(DIM())).on_hover_text(about);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, dot);
            });
        });
    }

    fn presence_menu(&mut self, ui: &mut egui::Ui, look: &Look) {
        if self.community.mine.is_none() && self.community.stale("profile", 60) {
            self.load_profile();
        }
        let Some(me) = &self.community.mine else { return };
        let (card, now) = (me.card.clone(), me.presence.clone());
        let resp = look::face(ui, &mut self.community.pics, &card, 17.0, look, Some(BG0()))
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Profile and status");
        let mut set = None;
        egui::Popup::menu(&resp).show(|ui| {
            if ui.button("View profile").clicked() {
                self.preview_profile();
            }
            ui.separator();
            for (word, label) in social::PRESENCES {
                if ui.selectable_label(now == word, label).clicked() {
                    set = Some(word);
                }
            }
            ui.separator();
            if ui.button("Set a status…").clicked() {
                self.community.tab = FirstPage::Me;
            }
        });
        if let Some(word) = set {
            self.set_presence(word);
        }
    }

    fn set_presence(&mut self, word: &'static str) {
        self.tell_server("/v1/status", word, json!({ "presence": word }), move |app| {
            if let Some(me) = &mut app.community.mine {
                me.presence = word.into();
                me.card.state = if word == "invisible" { "offline" } else { word }.into();
            }
        });
    }

    fn notices(&mut self, ui: &mut egui::Ui) {
        let Some(n) = self.community.waiting.notices.first().cloned() else { return };
        box_of(ui, "A message from the MimiClip team", |ui| {
            ui.label(&n.text);
            ui.horizontal(|ui| {
                if theme::ghost_button(ui, "Got it").clicked() {
                    self.community.waiting.notices.retain(|x| x.id != n.id);
                    self.tell_server("/v1/notice", &n.id.to_string(), json!({ "id": n.id }), |_| {});
                }
                ui.add_enabled_ui(!self.community.working("/v1/appeal"), |ui| self.appeal_row(ui));
            });
        });
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_community(&mut self, page: &str, which: &str) -> bool {
        self.view = View::Community;
        self.community.seen = true;
        self.community.tab = match page {
            "friends" | "person" => FirstPage::Friends,
            "messages" | "group" | "leave" | "new" => FirstPage::Messages,
            "lfg" => FirstPage::Lfg,
            "me" | "crop" | "top" => FirstPage::Me,
            _ => FirstPage::Posts,
        };
        if !self.dev_account(page) {
            return false;
        }
        let c = &self.community;
        let friend = c.circle.as_ref().and_then(|c| c.friends.iter().find(|f| f.name == which)).cloned();
        let group = c.chats.iter().flatten().map(|c| &c.with).find(|g| g.name == which).cloned();
        match (page, friend.or(group)) {
            ("messages", Some(f)) => self.open_chat(f),
            ("group" | "leave", Some(f)) => self.open_panel(f, page == "leave"),
            ("new", _) => return self.dev_new_group(which),
            ("person", Some(f)) => self.open_person(&f.key),
            ("preview", _) => self.preview_profile(),
            ("report", Some(f)) => self.do_act(people::Act::Report(f.key.clone(), f.name.clone())),
            ("sure", Some(f)) => self.do_act(people::Act::Block(f.key.clone(), f.name.clone())),
            ("messages" | "group" | "leave" | "person" | "report" | "sure", None) => {
                if self.community.stale("friends", 60) {
                    self.load_friends();
                }
                return which.is_empty();
            }
            ("share", _) => self.dev_share(which == "setup"),
            ("top", _) => return self.dev_top(which == "add"),
            ("me", _) => return self.dev_me(which),
            ("crop", _) => {
                let Some(shot) = self.lib.clips.iter().find(|c| c.is_shot).map(|c| c.path.clone()) else { return false };
                self.start_crop(if which == "banner" { me::Whose::Banner } else { me::Whose::Mine }, shot);
            }
            ("post", _) => match self.community.feed.posts.iter().find(|p| p.title == which).cloned() {
                Some(p) => self.open_post_now(p),
                None => return false,
            },
            ("edit", _) => {
                if self.community.open.is_none() {
                    let found = self.community.feed.posts.iter().find(|p| p.title == which).cloned();
                    found.into_iter().for_each(|p| self.open_post_now(p));
                }
                return self.dev_edit();
            }
            _ => {}
        }
        true
    }

    fn sure(&mut self, title: String, text: &'static str, button: &'static str, then: impl FnOnce(&mut App) + Send + 'static) {
        self.community.confirm = Some(Confirm { title, text, button, then: Box::new(then) });
    }

    pub(super) fn community_dialogs(&mut self, ctx: &egui::Context) {
        if self.community.client.is_none() {
            return;
        }
        self.open_post_view(ctx);
        self.new_group_dialog(ctx);
        self.group_dialog(ctx);
        self.person_dialog(ctx);
        self.picture_dialog(ctx);
        self.share_dialog(ctx);
        self.report_dialog(ctx);
        self.link_dialog(ctx);
        let Some(c) = self.community.confirm.take() else { return };
        let mut answer = None;
        let shown = theme::dialog(ctx, "community-sure", 380.0, |ui| {
            ui.label(RichText::new(&c.title).font(font_bold(17.0)).color(WHITE()));
            ui.label(RichText::new(c.text).color(DIM()));
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                if theme::primary_button(ui, c.button, RED(), true).clicked() {
                    answer = Some(true);
                }
                if theme::ghost_button(ui, "Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        match answer {
            Some(true) => (c.then)(self),
            None if !shown.should_close() => self.community.confirm = Some(c),
            _ => {}
        }
    }

    fn link_dialog(&mut self, ctx: &egui::Context) {
        let Some(link) = self.community.link.clone() else { return };
        let host = link.trim_start_matches("https://").split(['/', '?', '#']).next().unwrap_or_default().to_string();
        let mut done = false;
        let shown = theme::dialog(ctx, "community-link", 440.0, |ui| {
            ui.label(RichText::new(format!("Open {host}?")).font(font_bold(17.0)).color(WHITE()));
            ui.label(RichText::new(&link).font(mono(12.0)).color(DIM()));
            note(ui, "This opens in your browser. Only open links you trust, even from friends.");
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                if theme::primary_button(ui, "Open it", BLUE(), true).clicked() {
                    open_external(&link);
                    done = true;
                }
                if theme::ghost_button(ui, "Copy").clicked() {
                    ui.ctx().copy_text(link.clone());
                    done = true;
                }
                if theme::ghost_button(ui, "Cancel").clicked() {
                    done = true;
                }
            });
        });
        if done || shown.should_close() {
            self.community.link = None;
        }
    }

    fn follow(&mut self, link: &str) {
        if social::safe_link(link) {
            self.community.link = Some(link.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pop_ups_only_carry_plain_words() {
        assert_eq!(plain("<b>hi</b>\n & bye"), "‹b›hi‹/b› ＆ bye");
        assert_eq!(plain(&"x".repeat(500)).len(), 140);
    }
}
