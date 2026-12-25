use super::look;
use super::watch::fetched;
use super::*;
use crate::media;
use crate::mix::Film;
use crate::social::pictures::Size;
use crate::social::{Attached, Chats, History, Page};

const MOST_CHATS: usize = 8;
const TILE: Vec2 = Vec2::new(168.0, 95.0);

#[derive(Clone)]
pub(super) struct Video {
    file: Attached,
    cover: Option<String>,
    who: String,
    made: i64,
}

fn sent_in(chat: &Chat, page: History, me: &str) -> Vec<Video> {
    let people: Vec<Card> = page.group.map_or_else(|| vec![chat.with.clone()], |g| g.people);
    let named = |key: &str| people.iter().find(|c| c.key == key).map_or_default(|c| c.shown().to_string());
    let sent = page.messages.into_iter().filter(|m| m.from != me).filter_map(|m| {
        let file = m.file.filter(Attached::is_video)?;
        Some(Video { file, cover: m.cover.map(|c| c.url), who: named(&m.from), made: m.made })
    });
    sent.collect()
}

fn gather(c: &Client, me: &str) -> Result<Vec<Video>, Trouble> {
    let feed = c.get::<Page>(&social::address("/v1/feed", &[("from", "friends"), ("kind", "clip")]))?;
    let posted = feed.posts.into_iter().filter(|p| p.by.key != me).filter_map(|p| {
        let file = p.file.filter(Attached::is_video)?;
        Some(Video { file, cover: p.cover.map(|c| c.url), who: p.by.shown().to_string(), made: p.made })
    });
    let mut all: Vec<Video> = posted.collect();
    let chats = c.get::<Chats>("/v1/chats")?;
    let mut chats: Vec<Chat> = chats.chats.into_iter().chain(chats.groups.into_iter().flatten()).filter(|c| c.last.is_some()).collect();
    chats.sort_by_key(|c| std::cmp::Reverse(c.last.as_ref().map_or(0, |m| m.n)));
    for chat in chats.iter().take(MOST_CHATS) {
        let page = c.get::<History>(&social::address("/v1/chat", &[("with", &chat.with.key)]))?;
        all.extend(sent_in(chat, page, me));
    }
    Ok(all)
}

impl App {
    pub(in crate::app) fn my_name(&self) -> String {
        let shown = self.community.mine.as_ref().map(|p| p.card.shown().to_string());
        shown.or_else(|| self.account().map(|a| a.name.clone())).unwrap_or_else(|| "Me".into())
    }

    pub(in crate::app) fn can_have_friends_clips(&self) -> bool {
        self.community_on() && self.client().is_some()
    }

    pub(in crate::app) fn has_friends_clips(&self) -> bool {
        self.can_have_friends_clips() && self.community.videos.as_ref().is_none_or(|v| !v.is_empty())
    }

    pub(in crate::app) fn friends_clips(&mut self, ui: &mut egui::Ui, near: i64) {
        let Some(_open) = self.streamer.uncover(ui, "friends-clips", "Clips from friends are") else { return };
        if self.community.working("get-video") {
            ui.horizontal(|ui| {
                ui.spinner();
                note(ui, "Getting that clip…");
            });
            return;
        }
        if self.community.stale("videos", 30) {
            let me = self.accounts.me.as_ref().map_or_default(|m| m.key.clone());
            self.ask("videos", "", move |c| gather(c, &me), |app, all| app.community.videos = Some(all));
        }
        let mut all = self.community.videos.clone().unwrap_or_default();
        all.sort_by_key(|v| (v.made - near).abs());
        if !self.list_line(ui, "get-video", false) || !self.list_line(ui, "videos", all.is_empty()) {
            return;
        }
        if all.is_empty() {
            note(ui, "Nothing here yet. When a friend sends you their clip in a chat or posts it, you find it here.");
            return;
        }
        note(ui, "What friends sent you or posted. The ones closest to your clip come first.");
        let (look, mut picked) = (self.look(), None);
        egui::ScrollArea::vertical().id_salt("friends-clips").max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(10.0);
                for v in &all {
                    let (r, resp) = ui.allocate_exact_size(TILE + Vec2::new(0.0, 20.0), Sense::click());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let shown = Rect::from_min_size(r.min, TILE);
                    theme::named(&resp, &format!("Clip from {}", v.who));
                    ui.painter().rect_filled(shown, theme::corner(R_SM), BG3());
                    if let Some(p) = self.community.pics.get(v.cover.as_ref(), Size::Full) {
                        look::paint_picture(ui, p, &look, shown, theme::corner(R_SM));
                    }
                    let edge = if resp.hovered() { Stroke::new(3.0, PINK()) } else { Stroke::new(1.0, LINE()) };
                    theme::stroke_rect(ui.painter(), shown, R_SM, edge);
                    let words = format!("{} · {} · {}", v.who, media::clock(v.file.secs), social::when(v.made));
                    theme::one_line(ui.painter(), shown.left_bottom() + Vec2::new(2.0, 10.0), &words, font(11.5), DIM(), TILE.x - 4.0);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        picked = Some(v.clone());
                    }
                }
            });
        });
        if let Some(v) = picked {
            self.ask(
                "get-video",
                "",
                move |c| {
                    let path = fetched(c, &v.file.url)?;
                    let probe = media::probe(&path).ok_or_else(|| Trouble::from("That clip can't be read.".to_string()))?;
                    Ok((Film { path, probe }, v.who))
                },
                |app, (film, who)| app.film_came(film, who),
            );
        }
    }
}
