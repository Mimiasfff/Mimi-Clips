use super::look::{self, Look};
use super::talk::{self, Said};
use super::themes::Then;
use super::*;
use crate::full::{self, Full};
use crate::media::{Deck, PlayRequest, Player, Probe, RgbaFrame, Speed};
use crate::social::files;
use crate::social::pictures::{Picture, Size};
use crate::social::{Attached, TALK, WHO};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const PLAY_W: u32 = 1280;
const SKIP: f64 = 5.0;

enum Load {
    Waiting(Receiver<Result<Probe, String>>),
    Ready(Box<Probe>),
    Failed(String),
}

pub(in crate::app) enum Cover<'a> {
    None,
    Drawn(&'a Picture, &'a Look),
    Still(&'a TextureHandle),
}

impl<'a> Cover<'a> {
    pub(super) fn of(picture: Option<&'a Picture>, look: &'a Look) -> Cover<'a> {
        picture.map_or(Cover::None, |p| Cover::Drawn(p, look))
    }
}

pub(in crate::app) struct Playing {
    load: Load,
    path: PathBuf,
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicU64>,
    size: u64,
    player: Option<Player>,
    deck: Deck<PlayRequest>,
    texture: Option<TextureHandle>,
    held: bool,
    at: f64,
    aspect: f32,
    auto: bool,
    marks: Vec<f64>,
    mine: bool,
    full: Full,
    room: Vec2,
    high: f32,
    pub over: [String; 2],
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, PartialEq)]
struct Words {
    title: String,
    text: String,
    game: String,
    who: String,
    talk: String,
    config: String,
}

impl Words {
    fn of(p: &Post) -> Words {
        Words {
            title: p.title.clone(),
            text: p.text.clone(),
            game: p.game.clone(),
            who: p.who.clone(),
            talk: p.talk.clone(),
            config: p.config.clone(),
        }
    }
}

#[derive(Default)]
struct Asks {
    act: Option<people::Act>,
    deed: Option<Deed>,
    volume: bool,
    media: f32,
}

pub(super) struct Open {
    pub post: Post,
    pub said: Said,
    clip: Option<Playing>,
    full: Full,
    words: Option<Words>,
    below: Option<f32>,
}

#[cfg(all(test, windows))]
impl Open {
    pub(super) fn ready(&self) -> bool {
        self.clip.as_ref().is_some_and(|c| matches!(c.load, Load::Ready(_)))
    }

    pub(super) fn playing(&self) -> &Playing {
        self.clip.as_ref().unwrap()
    }
}

impl Playing {
    fn toggle(&mut self, volume: u32) {
        if self.player.take().is_none() {
            self.play_from(self.at, volume);
        }
    }

    pub(super) fn new(client: Client, file: &Attached, ctx: &egui::Context, auto: bool) -> Option<Playing> {
        let name = files::name_of(&file.url)?;
        let path = files::folder().join(name);
        let (cancel, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let (tx, rx) = channel();
        let (url, to, c, d, wake, size) = (file.url.clone(), path.clone(), cancel.clone(), done.clone(), ctx.clone(), file.size);
        std::thread::spawn(move || {
            let have = std::fs::metadata(&to).is_ok_and(|m| m.len() > 0);
            let got = if have {
                if let Ok(f) = std::fs::File::options().append(true).open(&to) {
                    let _ = f.set_modified(std::time::SystemTime::now());
                }
                Ok(())
            } else {
                let _ = std::fs::create_dir_all(files::folder());
                client.download(&url, &to, size.max(1 << 20) + 1024, &c, &d)
            };
            let r = got.and_then(|()| media::probe(&to).ok_or_else(|| "This clip can't be played.".to_string()));
            if r.is_err() && !c.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&to);
            }
            let _ = tx.send(r);
            wake.request_repaint();
        });
        Some(Playing {
            load: Load::Waiting(rx),
            path,
            cancel,
            done,
            size: file.size,
            player: None,
            deck: Deck::new(ctx),
            texture: None,
            held: false,
            at: 0.0,
            aspect: if file.width > 0 && file.height > 0 { file.width as f32 / file.height as f32 } else { 16.0 / 9.0 },
            auto,
            marks: vec![],
            mine: false,
            full: Full::default(),
            room: Vec2::ZERO,
            high: 0.0,
            over: Default::default(),
        })
    }

    pub(in crate::app) fn mine(path: &Path, probe: Probe, at: f64, marks: Vec<f64>, ctx: &egui::Context) -> Playing {
        Playing {
            aspect: probe.width as f32 / probe.height.max(1) as f32,
            load: Load::Ready(Box::new(probe)),
            path: path.into(),
            cancel: Arc::default(),
            done: Arc::default(),
            size: 0,
            player: None,
            deck: Deck::new(ctx),
            texture: None,
            held: false,
            at,
            auto: false,
            marks,
            mine: true,
            full: Full::default(),
            room: Vec2::ZERO,
            high: 0.0,
            over: Default::default(),
        }
    }

    pub(in crate::app) fn play(&mut self, volume: u32) {
        self.play_from(self.at, volume);
    }

    pub(in crate::app) fn pause(&mut self) {
        self.player = None;
    }

    pub(in crate::app) fn hush(&mut self) {
        self.player = None;
        self.deck.leave();
    }

    pub(in crate::app) fn is_shown(&self) -> bool {
        self.texture.is_some()
    }

    pub(in crate::app) fn come_after(&mut self, now: &Playing, ctx: &egui::Context, volume: u32) {
        self.full = now.full;
        self.update(ctx, volume);
    }

    pub(in crate::app) fn is_on(&self) -> bool {
        self.player.is_some()
    }

    pub(in crate::app) fn is_full(&self) -> bool {
        self.full.is_on()
    }

    pub(in crate::app) fn leaves_full(&mut self, ctx: &egui::Context, volume: u32) {
        let before = self.wide();
        if self.full.leaves(ctx) {
            self.sharpen(before, volume);
        }
    }

    pub(in crate::app) fn leave_full(&mut self) {
        self.full = Full::default();
    }

    #[cfg(all(test, windows))]
    pub(in crate::app) fn at(&self) -> f64 {
        self.at
    }

    pub(in crate::app) fn skip(&mut self, secs: f64, volume: u32) {
        let Load::Ready(probe) = &self.load else { return };
        self.move_to((self.at + secs).clamp(0.0, (probe.duration - 0.2).max(0.0)), volume);
    }

    fn move_to(&mut self, at: f64, volume: u32) {
        if self.is_on() {
            self.play_from(at, volume);
        } else {
            self.at = at;
        }
    }

    fn wide(&self) -> u32 {
        let Load::Ready(probe) = &self.load else { return PLAY_W };
        probe.width.max(320).min(if self.full.is_on() { full::WIDTH } else { PLAY_W })
    }

    fn sharpen(&mut self, before: u32, volume: u32) {
        if self.wide() != before {
            self.move_to(self.at, volume);
        }
    }

    fn flip_full(&mut self, volume: u32) {
        let before = self.wide();
        self.full.flip();
        self.sharpen(before, volume);
    }

    fn cue(&self, volume: u32) -> Option<PlayRequest> {
        let Load::Ready(probe) = &self.load else { return None };
        Some(PlayRequest {
            path: self.path.clone(),
            start: if self.at >= probe.duration - 0.15 { 0.0 } else { self.at.max(0.0) },
            end: probe.duration,
            speed: Speed::Normal,
            width: self.wide(),
            src: (**probe).clone(),
            fps: probe.fps.clamp(1.0, 60.0),
            volumes: vec![volume as f32 / 100.0; probe.audio_streams],
            duck: None,
        })
    }

    fn play_from(&mut self, at: f64, volume: u32) {
        self.player = None;
        self.at = at;
        if let Some(cue) = self.cue(volume) {
            self.at = cue.start;
            self.player = Some(self.deck.play(&cue, Player::start));
        }
    }

    fn update(&mut self, ctx: &egui::Context, volume: u32) {
        if let Load::Waiting(rx) = &self.load
            && let Ok(r) = rx.try_recv()
        {
            match r {
                Ok(p) => {
                    self.aspect = if p.height > 0 { p.width as f32 / p.height as f32 } else { self.aspect };
                    self.load = Load::Ready(Box::new(p));
                }
                Err(e) => self.load = Load::Failed(e),
            }
        }
        if matches!(self.load, Load::Ready(_)) && std::mem::take(&mut self.auto) {
            self.play_from(self.at, volume);
        }
        let Some(p) = &self.player else {
            if let Some(cue) = self.cue(volume) {
                let still = media::still_at(&self.path, self.at, cue.width, &cue.src);
                if let Some((_, frame)) = self.deck.rest(self.at, Some(cue), Player::start, still) {
                    self.draw(ctx, frame);
                }
            }
            return;
        };
        let (frame, over) = (p.take_frame(), p.is_finished());
        if let Some((at, frame)) = frame {
            self.at = at;
            self.draw(ctx, frame);
        }
        let Some(p) = &self.player else { return };
        if over {
            self.player = None;
        } else {
            ctx.request_repaint_after(p.next_change());
        }
    }

    fn draw(&mut self, ctx: &egui::Context, frame: RgbaFrame) {
        match &mut self.texture {
            Some(t) => t.set(frame.image(), egui::TextureOptions::LINEAR),
            None => self.texture = Some(ctx.load_texture("clip", frame.image(), egui::TextureOptions::LINEAR)),
        }
    }

    pub(in crate::app) fn show(&mut self, ui: &mut egui::Ui, (width, most_high): (f32, f32), volume: &mut u32, cover: &Cover) -> bool {
        self.update(ui.ctx(), *volume);
        self.leaves_full(ui.ctx(), *volume);
        if self.full.is_on() {
            ui.allocate_space(self.room);
            let ctx = ui.ctx().clone();
            return full::area(&ctx).show(&ctx, |ui| self.show_full(ui, volume, cover)).inner;
        }
        let top = ui.cursor().top();
        self.high = (width / self.aspect).min(most_high);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, self.high), Sense::click());
        let ready = self.picture(ui, rect, resp, *volume, cover);
        let changed = ready && self.controls(ui, volume);
        self.room = Vec2::new(width, ui.cursor().top() - top);
        changed
    }

    fn show_full(&mut self, ui: &mut egui::Ui, volume: &mut u32, cover: &Cover) -> bool {
        let (screen, resp) = self.full.stage(ui);
        let ready = self.picture(ui, screen, resp, *volume, cover);
        let Some(lit) = self.full.lit(ui.ctx(), self.player.is_none()) else { return false };
        full::words(&mut full::bar(ui, screen, lit, true), &self.over[0], &self.over[1]);
        ready && self.controls(&mut full::bar(ui, screen, lit, false), volume)
    }

    fn picture(&mut self, ui: &mut egui::Ui, rect: Rect, resp: egui::Response, volume: u32, cover: &Cover) -> bool {
        let round = if self.full.is_on() { CornerRadius::ZERO } else { theme::corner(R_MD) };
        let p = ui.painter_at(rect);
        p.rect_filled(rect, round, Color32::BLACK);
        let inside = full::fit(rect, self.aspect);
        let picture = |ui: &mut egui::Ui, t: &TextureHandle| egui::Image::new(t).corner_radius(round).paint_at(ui, inside);
        match (&self.texture, cover) {
            (Some(t), _) => picture(ui, t),
            (None, Cover::Still(t)) => picture(ui, t),
            (None, Cover::Drawn(c, look)) => look::paint_picture(ui, c, look, inside, round),
            _ => {}
        }
        match &self.load {
            Load::Waiting(_) => {
                let done = self.done.load(Ordering::Relaxed);
                let part = if self.size == 0 { 0.0 } else { (done as f64 / self.size as f64).min(1.0) };
                p.rect_filled(rect, round, Color32::from_black_alpha(120));
                let says = format!("Loading · {:.0} %", part * 100.0);
                p.text(rect.center(), egui::Align2::CENTER_CENTER, says, font_semi(14.0), theme::on_dark());
                ui.ctx().request_repaint_after(Duration::from_millis(200));
                return false;
            }
            Load::Failed(why) => {
                p.rect_filled(rect, round, Color32::from_black_alpha(170));
                p.text(rect.center(), egui::Align2::CENTER_CENTER, why, font_semi(14.0), PINK());
                return false;
            }
            Load::Ready(_) => {}
        }
        if self.player.is_none() && !self.held {
            p.circle_filled(rect.center(), 30.0, Color32::from_black_alpha(150));
            icons::paint(&p, Icon::Play, rect.center() + Vec2::new(3.0, 0.0), 24.0, theme::on_dark());
        }
        let ctx = ui.ctx().clone();
        let free = ui.is_enabled() && ctx.memory(|m| m.focused().is_none());
        let (space, left, right) =
            ctx.input(|i| (i.key_pressed(egui::Key::Space), i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight)));
        let twice = resp.double_clicked();
        let resp = if self.full.is_on() { resp } else { resp.on_hover_cursor(egui::CursorIcon::PointingHand) };
        if resp.clicked() || (free && space) {
            self.toggle(volume);
        }
        if twice || (ui.is_enabled() && full::pressed(&ctx, !self.mine)) {
            self.flip_full(volume);
        }
        if free && !self.mine && left != right {
            self.skip(if left { -SKIP } else { SKIP }, volume);
        }
        true
    }

    fn controls(&mut self, ui: &mut egui::Ui, volume: &mut u32) -> bool {
        let Load::Ready(probe) = &self.load else { return false };
        let end = probe.duration;
        let (ink, back) = if self.full.is_on() { (theme::on_dark(), Color32::from_black_alpha(90)) } else { (WHITE(), BG2()) };
        let mut changed = false;
        ui.horizontal(|ui| {
            let icon = if self.player.is_some() { Icon::Pause } else { Icon::Play };
            if icons::button(ui, icon, "Play or pause (space)", 26.0, ink, back).clicked() {
                self.toggle(*volume);
            }
            let clock = format!("{} / {}", media::human_time(self.at), media::human_time(end));
            ui.label(RichText::new(clock).font(mono(12.0)).color(ink));
            let mut t = self.at;
            let wide = ui.available_width() - 182.0;
            let r = theme::rail(ui, &mut t, end, &self.marks, wide);
            if r.drag_started() {
                self.held = self.player.take().is_some();
            }
            if r.dragged() && (t - self.at).abs() > 0.01 {
                self.move_to(t, *volume);
            } else if r.drag_stopped() && std::mem::take(&mut self.held) {
                self.play_from(t, *volume);
            } else if r.changed() && !r.dragged() {
                self.move_to(t, *volume);
            }
            let quiet = if *volume == 0 { Icon::Muted } else { Icon::Speaker };
            if icons::button(ui, quiet, "Sound on or off", 26.0, ink, back).clicked() {
                *volume = if *volume == 0 { 70 } else { 0 };
                changed = true;
            }
            ui.spacing_mut().slider_width = 100.0;
            let r = ui.add(egui::Slider::new(volume, 0..=100).show_value(false).trailing_fill(true)).on_hover_text("Volume");
            changed |= r.drag_stopped() || r.clicked();
            if (changed || r.changed())
                && let Some(p) = &self.player
            {
                p.set_volumes(&[*volume as f32 / 100.0; 8]);
            }
            let (icon, name) = if self.full.is_on() { (Icon::Small, "Leave full screen (Esc)") } else { (Icon::Full, "Full screen (F11)") };
            if icons::button(ui, icon, name, 26.0, ink, back).clicked() {
                self.flip_full(*volume);
            }
        });
        changed
    }
}

impl App {
    pub(super) fn open_post_now(&mut self, post: Post) {
        if post.kind == "config" && post.config.is_empty() {
            return self.open_post_by_id(&post.id);
        }
        self.show_post(post);
    }

    pub(super) fn open_post_by_id(&mut self, id: &str) {
        let path = social::address("/v1/post", &[("id", id)]);
        self.ask("post", id, move |c| c.get::<Post>(&path), |app, p| app.show_post(p));
    }

    fn show_post(&mut self, post: Post) {
        self.community.failed.remove("post");
        if self.community.circle.is_none() && self.community.stale("friends", 60) {
            self.load_friends();
        }
        let clip = match (&post.kind[..], &post.file, self.client()) {
            ("clip", Some(f), Some(c)) => Playing::new(c, f, &self.ctx, self.cfg.account.autoplay),
            _ => None,
        };
        for what in ["comments", "likers"] {
            self.community.fresh.remove(what);
            self.community.failed.remove(what);
        }
        self.community.open = Some(Open { post, clip, full: Full::default(), words: None, said: Said::default(), below: None });
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_edit(&mut self) -> bool {
        let Some(o) = &mut self.community.open else { return false };
        o.words = Some(Words::of(&o.post));
        true
    }

    pub(in crate::app) fn hush(&mut self, page: View) {
        match page {
            View::Editor => self.editor.iter_mut().for_each(crate::editor::Editor::hush),
            View::Angles | View::Montage => self.mix.hush(),
            View::Sorting => self.sorting.iter_mut().for_each(super::super::sorting::Sorting::hush),
            _ => {}
        }
        self.stop_watching();
    }

    pub(in crate::app) fn stop_watching(&mut self) {
        if let Some(c) = self.community.open.as_mut().and_then(|o| o.clip.as_mut()) {
            c.hush();
        }
        self.community.staff.leave();
    }

    pub(super) fn drop_post(&mut self, id: &str) {
        self.community.walls().into_iter().for_each(|w| w.posts.retain(|p| p.id != id));
        self.community.known.insert(id.to_string(), None);
        self.community.open = None;
    }

    pub(super) fn drop_posts_of(&mut self, key: &str) {
        self.community.walls().into_iter().for_each(|w| w.posts.retain(|p| p.by.key != key));
        if self.community.open.as_ref().is_some_and(|o| o.post.by.key == key) {
            self.community.open = None;
        }
    }

    pub(super) fn open_post_view(&mut self, ctx: &egui::Context) {
        if let Some((why, _)) = self.community.failed.remove("post") {
            self.toast(why, PINK());
        }
        let Some(mut o) = self.community.open.take() else { return };
        let look = self.look();
        let mine = self.accounts.me.as_ref().is_some_and(|m| m.key == o.post.by.key);
        let screen = ctx.content_rect().size();
        let least = if o.words.is_some() { 120.0 } else { 180.0 };
        let tall = (screen.y - theme::AROUND - o.below.unwrap_or(300.0)).max(least);
        let side = if o.words.is_none() && self.shows_comments(&o.post) { talk::SIDE + 20.0 } else { 0.0 };
        let shape = match (&o.clip, &o.post.file) {
            (Some(c), _) => Some(c.aspect),
            (None, Some(f)) if f.width > 0 && f.height > 0 => Some(f.width as f32 / f.height as f32),
            _ => None,
        };
        let most = (screen.x - 120.0 - side).clamp(420.0, 1080.0);
        let width = shape.map_or(most.min(760.0), |a| (tall * a).clamp(560.0_f32.min(most), most));
        let mut close = false;
        let mut act = None;
        let mut asks = Asks::default();
        let mut below = 0.0;
        let shown = theme::dialog(ctx, "community-post", width + side, |ui| {
            let top = ui.cursor().top();
            ui.horizontal(|ui| {
                let resp = look::face(ui, &mut self.community.pics, &o.post.by, 18.0, &look, None).on_hover_text("See their profile");
                if resp.clicked() {
                    act = Some(people::Act::View(o.post.by.key.clone()));
                }
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(RichText::new(share::title(&o.post)).font(font_bold(17.0)).color(WHITE())).truncate());
                    let mut words = vec![o.post.by.shown().to_string(), social::when(o.post.made)];
                    if !o.post.game.is_empty() {
                        words.push(o.post.game.clone());
                    }
                    if o.post.edited > 0 {
                        words.push("edited".into());
                    }
                    ui.label(RichText::new(words.join(" · ")).font(font(12.5)).color(DIM()));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = theme::ghost_button(ui, "Close").clicked();
                });
            });
            ui.add_space(8.0);
            if !o.post.hidden.is_empty() {
                let checked = "This post is hidden while a report about it is checked. Only you can still see it.";
                let down = "This post was taken down for breaking the rules. Only you can still see it.";
                note(ui, if o.post.is_held() { checked } else { down });
            }
            if side == 0.0 {
                asks = self.post_and_words(ui, &mut o, mine, (width, tall), &look);
                below = ui.min_rect().bottom() - top - asks.media;
                return;
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let left = ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    asks = self.post_and_words(ui, &mut o, mine, (width, tall), &look);
                });
                below = left.response.rect.bottom() - top - asks.media;
                ui.add_space(20.0);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width().min(talk::SIDE));
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let high = (left.response.rect.height() - 130.0).max(160.0);
                    asks.act = self.comments_side(ui, &mut o, mine, high, &look).or(asks.act.take());
                });
            });
        });
        if o.below.is_none_or(|b| (b - below).abs() > 1.0) {
            o.below = Some(below);
            ctx.request_discard("the words under a post take another height");
        }
        if asks.volume {
            self.cfg.save();
        }
        let id = o.post.id.clone();
        match asks.deed {
            Some(Deed::Edit) => o.words = Some(Words::of(&o.post)),
            Some(Deed::Cancel) => o.words = None,
            Some(Deed::SaveWords) => {
                if let Some(w) = o.words.clone() {
                    let mut body = json!({ "id": id, "title": w.title, "text": w.text, "game": w.game, "who": w.who });
                    if !w.talk.is_empty() {
                        body["talk"] = w.talk.clone().into();
                    }
                    if o.post.kind == "config" {
                        body["config"] = w.config.clone().into();
                    }
                    let same = Words { who: o.post.who.clone(), talk: o.post.talk.clone(), ..w.clone() } == Words::of(&o.post);
                    let edited = if same { o.post.edited } else { jiff::Timestamp::now().as_second() };
                    let config_size = w.config.len() as u64;
                    let watch = o.post.watch.clone().filter(|_| w.who != "private");
                    let Words { title, text, game, who, talk, config } = w;
                    let new = Post { title, text, game, who, talk, config, config_size, edited, watch, ..o.post.clone() };
                    self.tell_server("/v1/posts/edit", &id, body, move |app| {
                        app.community.fresh.remove("comments");
                        app.toast("Saved", GREEN());
                        if let Some(o) = app.community.open.as_mut().filter(|o| o.post.id == new.id) {
                            o.post = new.clone();
                            o.words = None;
                        }
                        for p in app.community.walls().into_iter().flat_map(|w| &mut w.posts).filter(|p| p.id == new.id) {
                            *p = new.clone();
                        }
                        app.community.known.insert(new.id.clone(), Some(Box::new(new)));
                    });
                }
            }
            Some(Deed::Pin(on)) => {
                self.tell_server("/v1/posts/pin", &id.clone(), json!({ "id": id, "pinned": on }), move |app| {
                    app.toast(if on { "Pinned to your profile" } else { "Unpinned" }, WHITE());
                    app.community.walls().into_iter().for_each(super::feed::Feed::again);
                    if let Some(o) = app.community.open.as_mut().filter(|o| o.post.id == id) {
                        o.post.pinned = on;
                    }
                });
            }
            Some(Deed::Delete) => {
                self.sure(
                    "Delete this post?".into(),
                    "It's gone from MimiClip for good, for everyone. Your own clips aren't touched.",
                    "Delete",
                    move |app| {
                        app.tell_server("/v1/posts/delete", &id.clone(), json!({ "id": id }), move |app| {
                            app.toast("Deleted", WHITE());
                            app.drop_post(&id);
                        });
                    },
                );
            }
            Some(Deed::Report) => self.open_report("post", id, "Report this post".into()),
            Some(Deed::TakeDown) => self.take_down(&o.post),
            Some(Deed::Record) => {
                self.moderate(&o.post.by.key);
                close = true;
            }
            Some(Deed::Save) => self.save_post(&o),
            Some(Deed::Full) => o.full.flip(),
            Some(Deed::CopyPicture) => {
                if let Some(f) = &o.post.file {
                    self.copy_picture(&f.url);
                }
            }
            Some(Deed::CopyConfig) => {
                self.ctx.copy_text(o.post.config.clone());
                self.toast("Copied", GREEN());
            }
            Some(Deed::UseSetup) => match crate::setup::read(&o.post.config) {
                Ok(setup) => {
                    self.show_setup(setup);
                    close = true;
                }
                Err(e) => self.toast(e, RED()),
            },
            Some(Deed::Theme(then)) => {
                self.take_theme(&o.post, then);
                close = true;
            }
            Some(Deed::Send(card)) => {
                self.open_chat(*card);
                self.attach_post(o.post.clone());
                close = true;
            }
            None => {}
        }
        if let Some(act) = asks.act.or(act) {
            self.do_act(act);
        }
        let c = &self.community;
        let covered = c.confirm.is_some() || c.link.is_some() || c.person.is_some() || c.report.is_some() || c.staff.is_asking();
        if !close && (covered || !shown.should_close()) {
            self.community.open = Some(o);
        }
    }

    fn post_and_words(&mut self, ui: &mut egui::Ui, o: &mut Open, mine: bool, (width, tall): (f32, f32), look: &Look) -> Asks {
        let mut asks = Asks::default();
        let top = ui.cursor().top();
        let mut bends = None;
        match o.post.kind.as_str() {
            "clip" => {
                if let Some(c) = &mut o.clip {
                    if c.is_full() {
                        c.over = [format!("{} · {}", share::title(&o.post), o.post.by.shown()), String::new()];
                    }
                    let cover = self.community.pics.get(o.post.cover.as_ref().filter(|_| look.pictures).map(|f| &f.url), Size::Card);
                    asks.volume = c.show(ui, (width, tall), &mut self.cfg.account.volume, &Cover::of(cover, look));
                    bends = Some(c.high);
                } else {
                    note(ui, "This clip isn't available any more.");
                }
            }
            "shot" => {
                if let Some(f) = &o.post.file {
                    let shown = self.picture_box(ui, &f.url, width, tall, look);
                    let twice = ui.interact(shown, ui.scope_id().with("picture"), Sense::click()).double_clicked();
                    let picture = self.community.pics.get(Some(&f.url), Size::Full);
                    if let Some(p) = picture {
                        let title = format!("{} · {}", share::title(&o.post), o.post.by.shown());
                        o.full.picture(ui.ctx(), twice, p.size(), &title, |ui, r| look::paint_picture(ui, p, look, r, CornerRadius::ZERO));
                    }
                }
            }
            _ if o.post.is_theme() && o.words.is_none() => self.theme_inside(ui, &o.post, ui.available_width()),
            _ => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&o.post.config_name).font(mono(12.5)).color(DIM()));
                    ui.label(RichText::new(human_size(o.post.config_size)).font(font(12.0)).color(FAINT()));
                });
                egui::Frame::new().fill(BG0()).corner_radius(theme::corner(R_MD)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    let shown = egui::ScrollArea::both().max_height(tall).auto_shrink([false, true]).show(ui, |ui| {
                        let can = o.words.is_some();
                        let text = match &mut o.words {
                            Some(w) => &mut w.config,
                            None => &mut o.post.config,
                        };
                        ui.add(egui::TextEdit::multiline(text).font(mono(12.0)).interactive(can).desired_width(f32::INFINITY));
                    });
                    bends = Some(shown.inner_rect.height());
                });
            }
        }
        asks.media = bends.unwrap_or_else(|| ui.cursor().top() - top);
        ui.add_space(8.0);
        if let Some(w) = &mut o.words {
            let young = self.accounts.me.as_ref().is_some_and(|m| !m.adult);
            asks.deed = edit_words(ui, w, &o.post, young, self.community.working("/v1/posts/edit"));
            return asks;
        }
        if !o.post.text.is_empty()
            && !o.post.is_theme()
            && let Some(link) = people::wrapped(ui, &o.post.text, 13.5, TEXT())
        {
            asks.act = Some(people::Act::Follow(link));
        }
        ui.add_space(6.0);
        let post = o.post.clone();
        asks.act = self.people_rows(ui, &post, mine, look).or(asks.act.take());
        if mine {
            self.keep_row(ui, &post);
        }
        asks.act = self.social_row(ui, o, mine).or(asks.act.take());
        asks.deed = self.post_buttons(ui, o, mine);
        asks
    }

    pub(super) fn picture_box(&mut self, ui: &mut egui::Ui, url: &str, width: f32, most_high: f32, look: &Look) -> Rect {
        let picture = self.community.pics.get(Some(&url.to_string()), Size::Full);
        let size = picture.map_or(Vec2::new(16.0, 9.0), crate::social::pictures::Picture::size);
        let scale = (width / size.x.max(1.0)).min(most_high / size.y.max(1.0)).min(1.0);
        let shown = if picture.is_some() { size * scale } else { Vec2::new(width, most_high.min(width * 9.0 / 16.0)) };
        let (area, _) = ui.allocate_exact_size(Vec2::new(width, shown.y), Sense::hover());
        let rect = Rect::from_center_size(area.center(), shown);
        if let Some(p) = picture {
            look::paint_picture(ui, p, look, rect, theme::corner(R_MD));
        } else {
            ui.painter().rect_filled(rect, theme::corner(R_MD), BG3());
            let text = if self.community.pics.failed(url, Size::Full) { "This picture isn't available any more." } else { "Loading…" };
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font_semi(14.0), DIM());
        }
        rect
    }

    fn post_buttons(&mut self, ui: &mut egui::Ui, o: &Open, mine: bool) -> Option<Deed> {
        let mut deed = None;
        ui.horizontal_wrapped(|ui| {
            let config = o.post.kind == "config";
            let setup = config && o.post.config_name.to_lowercase().ends_with(&format!(".{}", crate::setup::EXTENSION));
            if setup || o.post.is_theme() {
                ui.spacing_mut().interact_size.y = 38.0;
            }
            if o.post.is_theme() {
                deed = self.theme_buttons(ui, &o.post).map(Deed::Theme);
            }
            if setup && theme::primary_button(ui, "Use this setup", GREEN(), true).on_hover_text("Shows every change first").clicked() {
                deed = Some(Deed::UseSetup);
            }
            if config && theme::ghost_button(ui, if o.post.is_theme() { "Copy script" } else { "Copy" }).clicked() {
                deed = Some(Deed::CopyConfig);
            }
            if o.post.kind == "shot" {
                if theme::ghost_button(ui, "Full screen").on_hover_text("F11, or double-click the picture").clicked() {
                    deed = Some(Deed::Full);
                }
                if theme::ghost_button(ui, "Copy picture").on_hover_text("Then paste it anywhere with Ctrl+V").clicked() {
                    deed = Some(Deed::CopyPicture);
                }
            }
            if theme::ghost_button(ui, "Save").on_hover_text("Save it on this computer").clicked() {
                deed = Some(Deed::Save);
            }
            let friends: Vec<Card> = self.group_cards().into_iter().chain(self.friends()).collect();
            if !friends.is_empty() && o.post.who != "private" && !o.post.id.is_empty() {
                theme::menu(ui, "Send to a friend", "Send to a friend", |ui| {
                    egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                        for f in &friends {
                            if ui.button(f.shown()).clicked() {
                                deed = Some(Deed::Send(Box::new(f.clone())));
                            }
                        }
                    });
                });
            }
            if o.post.id.is_empty() {
                return;
            }
            let code = if o.post.is_theme() { "Copy post code" } else { "Copy code" };
            if theme::ghost_button(ui, code).on_hover_text("Anyone allowed to see this post can open it with its code").clicked() {
                ui.ctx().copy_text(o.post.id.clone());
                self.toast("Code copied", GREEN());
            }
            if mine {
                if theme::ghost_button(ui, "Edit").clicked() {
                    deed = Some(Deed::Edit);
                }
                if theme::ghost_button(ui, if o.post.pinned { "Unpin" } else { "Pin" })
                    .on_hover_text("Pinned posts come first on your profile")
                    .clicked()
                {
                    deed = Some(Deed::Pin(!o.post.pinned));
                }
                if theme::ghost_button(ui, "Delete").clicked() {
                    deed = Some(Deed::Delete);
                }
            } else if theme::ghost_button(ui, "Report").clicked() {
                deed = Some(Deed::Report);
            }
            if !mine && self.on_team() && self.cfg.account.moderation {
                theme::menu(ui, "Moderate", "Moderate", |ui| {
                    if self.may_take_down(&o.post) && ui.button("Take this post down…").clicked() {
                        deed = Some(Deed::TakeDown);
                    }
                    if ui.button("See their record").clicked() {
                        deed = Some(Deed::Record);
                    }
                });
            }
        });
        deed
    }

    fn save_post(&mut self, o: &Open) {
        let title = if o.post.title.is_empty() { "MimiClip".to_string() } else { crate::game::sanitize(&o.post.title) };
        let (name, end) = match (o.post.kind.as_str(), &o.post.file) {
            ("config", _) => (
                share::config_name(&o.post.config_name).map_or_else(|| format!("{title}.txt"), |n| crate::game::sanitize(&n)),
                String::new(),
            ),
            (_, Some(f)) => {
                let end = files::name_of(&f.url).and_then(|n| n.rsplit_once('.')).map_or("mp4", |(_, e)| e).to_string();
                (format!("{title}.{end}"), end)
            }
            _ => return,
        };
        let Some(to) = rfd::FileDialog::new().set_title("Save").set_file_name(name).save_file() else { return };
        if o.post.kind == "config" {
            match std::fs::write(&to, &o.post.config) {
                Ok(()) => self.toast("Saved", GREEN()),
                Err(e) => self.toast(format!("It couldn't be saved: {e}"), RED()),
            }
            return;
        }
        let Some(url) = o.post.file.as_ref().map(|f| f.url.clone()) else { return };
        let to = if to.extension().is_none() { to.with_extension(end) } else { to };
        self.toast("Saving…", WHITE());
        self.ask(
            "save-file",
            &url.clone(),
            move |c| {
                std::fs::copy(fetched(c, &url)?, &to).map_err(|e| Trouble::from(format!("It couldn't be saved: {e}")))?;
                Ok(to)
            },
            |app, to| {
                app.toast("Saved", GREEN());
                reveal(&to);
            },
        );
    }
}

pub(super) fn fetched(c: &Client, url: &str) -> Result<PathBuf, Trouble> {
    let name = files::name_of(url).ok_or_else(|| Trouble::from("That file's address looks wrong.".to_string()))?;
    let cached = files::folder().join(name);
    if !cached.is_file() {
        let _ = std::fs::create_dir_all(files::folder());
        let (cancel, done) = (AtomicBool::new(false), AtomicU64::new(0));
        c.download(url, &cached, 200 << 20, &cancel, &done).map_err(Trouble::from)?;
    }
    Ok(cached)
}

enum Deed {
    Edit,
    Cancel,
    SaveWords,
    Pin(bool),
    Delete,
    Report,
    TakeDown,
    Record,
    Save,
    Full,
    CopyConfig,
    CopyPicture,
    UseSetup,
    Theme(Then),
    Send(Box<Card>),
}

pub(super) fn who_talks(young: bool) -> Vec<social::Choice> {
    TALK.into_iter().filter(|(word, _)| !young || *word != "everyone").collect()
}

fn edit_words(ui: &mut egui::Ui, w: &mut Words, post: &Post, young: bool, busy: bool) -> Option<Deed> {
    egui::Grid::new("edit-post").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
        theme::field_row(ui, "Title", egui::TextEdit::singleline(&mut w.title).char_limit(100).desired_width(420.0));
        theme::field_row(ui, "Description", egui::TextEdit::multiline(&mut w.text).char_limit(1000).desired_rows(2).desired_width(420.0));
        theme::field_row(ui, "Game", egui::TextEdit::singleline(&mut w.game).char_limit(60).desired_width(240.0));
        ui.label("Who sees it");
        if let Some(who) = pick(ui, "edit-who", 260.0, &WHO, &w.who) {
            w.who = who.into();
        }
        ui.end_row();
        if !w.talk.is_empty() {
            ui.label("Who can comment");
            if let Some(talk) = pick(ui, "edit-talk", 260.0, &who_talks(young), &w.talk) {
                w.talk = talk.into();
            }
            ui.end_row();
        }
    });
    let mut deed = None;
    ui.add_space(4.0);
    theme::button_row(ui, |ui| {
        if theme::primary_button(ui, "Save", GREEN(), !busy && *w != Words::of(post) && !w.title.trim().is_empty()).clicked() {
            deed = Some(Deed::SaveWords);
        }
        if theme::ghost_button(ui, "Cancel").clicked() {
            deed = Some(Deed::Cancel);
        }
        if busy {
            ui.spinner();
        }
    });
    deed
}
