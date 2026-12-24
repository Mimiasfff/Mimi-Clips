use super::look::{self, Look};
use super::*;
use crate::media::{PlayRequest, Player, Probe, Speed};
use crate::social::files;
use crate::social::pictures::{Picture, Size};
use crate::social::{Attached, WHO};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const PLAY_W: u32 = 1280;

enum Load {
    Waiting(Receiver<Result<Probe, String>>),
    Ready(Box<Probe>),
    Failed(String),
}

pub(super) struct Playing {
    load: Load,
    path: PathBuf,
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicU64>,
    size: u64,
    player: Option<Player>,
    texture: Option<TextureHandle>,
    at: f64,
    aspect: f32,
    auto: bool,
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
    config: String,
}

impl Words {
    fn of(p: &Post) -> Words {
        Words { title: p.title.clone(), text: p.text.clone(), game: p.game.clone(), who: p.who.clone(), config: p.config.clone() }
    }
}

pub(super) struct Open {
    post: Post,
    clip: Option<Playing>,
    words: Option<Words>,
}

#[cfg(all(test, windows))]
impl Open {
    pub(super) fn ready(&self) -> bool {
        self.clip.as_ref().is_some_and(|c| matches!(c.load, Load::Ready(_)))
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
        let (url, to, c, d, ctx, size) = (file.url.clone(), path.clone(), cancel.clone(), done.clone(), ctx.clone(), file.size);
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
            ctx.request_repaint();
        });
        Some(Playing {
            load: Load::Waiting(rx),
            path,
            cancel,
            done,
            size: file.size,
            player: None,
            texture: None,
            at: 0.0,
            aspect: if file.width > 0 && file.height > 0 { file.width as f32 / file.height as f32 } else { 16.0 / 9.0 },
            auto,
        })
    }

    fn play_from(&mut self, at: f64, volume: u32) {
        let Load::Ready(probe) = &self.load else { return };
        let end = probe.duration;
        let at = if at >= end - 0.15 { 0.0 } else { at.max(0.0) };
        self.at = at;
        self.player = Player::start(PlayRequest {
            path: &self.path,
            start: at,
            end,
            speed: Speed::Normal,
            width: PLAY_W.min(probe.width.max(320)),
            src: probe,
            fps: probe.fps.clamp(1.0, 60.0),
            volumes: vec![volume as f32 / 100.0; probe.audio_streams],
            duck: None,
        });
    }

    fn update(&mut self, ctx: &egui::Context, volume: u32) {
        if let Load::Waiting(rx) = &self.load
            && let Ok(r) = rx.try_recv()
        {
            match r {
                Ok(p) => {
                    self.aspect = if p.height > 0 { p.width as f32 / p.height as f32 } else { self.aspect };
                    self.load = Load::Ready(Box::new(p));
                    if self.auto {
                        self.play_from(0.0, volume);
                    }
                }
                Err(e) => self.load = Load::Failed(e),
            }
        }
        let Some(p) = &self.player else { return };
        if let Some((pts, frame)) = p.take_frame() {
            self.at = pts;
            let image = frame.image();
            match &mut self.texture {
                Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                None => self.texture = Some(ctx.load_texture("community-clip", image, egui::TextureOptions::LINEAR)),
            }
        }
        if p.is_finished() {
            self.player = None;
        } else {
            ctx.request_repaint_after(p.next_change());
        }
    }

    fn show(&mut self, ui: &mut egui::Ui, (width, most_high): (f32, f32), volume: &mut u32, cover: Option<&Picture>, look: &Look) -> bool {
        self.update(ui.ctx(), *volume);
        let aspect = self.aspect;
        let high = (width / aspect).min(most_high);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, high), Sense::click());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, CornerRadius::same(R_MD), Color32::BLACK);
        let inside = Rect::from_center_size(rect.center(), Vec2::new((rect.height() * aspect).min(rect.width()), rect.height()));
        match (&self.texture, cover) {
            (Some(t), _) => egui::Image::new(t).corner_radius(CornerRadius::same(R_MD)).paint_at(ui, inside),
            (None, Some(c)) => look::paint_picture(ui, c, look, inside, CornerRadius::same(R_MD)),
            _ => {}
        }
        let mut changed = false;
        match &self.load {
            Load::Waiting(_) => {
                let done = self.done.load(Ordering::Relaxed);
                let part = if self.size == 0 { 0.0 } else { (done as f64 / self.size as f64).min(1.0) };
                p.rect_filled(rect, CornerRadius::same(R_MD), Color32::from_black_alpha(120));
                p.text(rect.center(), egui::Align2::CENTER_CENTER, format!("Loading · {:.0} %", part * 100.0), font_semi(14.0), WHITE());
                ui.ctx().request_repaint_after(Duration::from_millis(200));
                return false;
            }
            Load::Failed(why) => {
                p.rect_filled(rect, CornerRadius::same(R_MD), Color32::from_black_alpha(170));
                p.text(rect.center(), egui::Align2::CENTER_CENTER, why, font_semi(14.0), PINK());
                return false;
            }
            Load::Ready(probe) => {
                if self.player.is_none() {
                    p.circle_filled(rect.center(), 30.0, Color32::from_black_alpha(150));
                    icons::paint(&p, Icon::Play, rect.center() + Vec2::new(3.0, 0.0), 24.0, WHITE());
                }
                let space = ui.input(|i| i.key_pressed(egui::Key::Space)) && ui.memory(|m| m.focused().is_none());
                let end = probe.duration;
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() || space {
                    self.toggle(*volume);
                }
                ui.horizontal(|ui| {
                    let icon = if self.player.is_some() { Icon::Pause } else { Icon::Play };
                    if icons::button(ui, icon, "Play or pause (space)", 26.0, WHITE(), BG2()).clicked() {
                        self.toggle(*volume);
                    }
                    ui.label(RichText::new(format!("{} / {}", media::human_time(self.at), media::human_time(end))).font(mono(12.0)));
                    let mut t = self.at;
                    ui.spacing_mut().interact_size.y = 22.0;
                    ui.spacing_mut().slider_width = (ui.available_width() - 190.0).max(80.0);
                    let r = ui.add(egui::Slider::new(&mut t, 0.0..=end.max(0.1)).show_value(false).trailing_fill(true));
                    if r.dragged() || r.clicked() {
                        self.at = t;
                    }
                    if r.drag_stopped() || (r.changed() && !r.dragged()) {
                        let was = self.player.is_some();
                        self.play_from(t, *volume);
                        if !was {
                            self.player = None;
                        }
                    }
                    let quiet = if *volume == 0 { Icon::Muted } else { Icon::Speaker };
                    if icons::button(ui, quiet, "Sound on or off", 26.0, WHITE(), BG2()).clicked() {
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
                });
            }
        }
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
        self.community.open = Some(Open { post, clip, words: None });
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_edit(&mut self) -> bool {
        let Some(o) = &mut self.community.open else { return false };
        o.words = Some(Words::of(&o.post));
        true
    }

    pub(in crate::app) fn hush(&mut self) {
        if let Some(e) = &mut self.editor {
            e.hush();
        }
        if let Some(c) = self.community.open.as_mut().and_then(|o| o.clip.as_mut()) {
            c.player = None;
        }
    }

    fn drop_post(&mut self, id: &str) {
        self.community.feed.posts.retain(|p| p.id != id);
        self.community.known.insert(id.to_string(), None);
        self.community.open = None;
    }

    pub(super) fn drop_posts_of(&mut self, key: &str) {
        self.community.feed.posts.retain(|p| p.by.key != key);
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
        let tall = if o.words.is_some() { (screen.y - 470.0).max(120.0) } else { (screen.y - 330.0).max(200.0) };
        let shape = match (&o.clip, &o.post.file) {
            (Some(c), _) => Some(c.aspect),
            (None, Some(f)) if f.width > 0 && f.height > 0 => Some(f.width as f32 / f.height as f32),
            _ => None,
        };
        let most = (screen.x - 120.0).clamp(420.0, 1080.0);
        let width = shape.map_or(most.min(760.0), |a| (tall * a).clamp(560.0_f32.min(most), most));
        let mut close = false;
        let mut act = None;
        let mut save_volume = false;
        let mut deed: Option<Deed> = None;
        let shown = theme::dialog(ctx, "community-post", width, |ui| {
            ui.horizontal(|ui| {
                let resp = look::face(ui, &mut self.community.pics, &o.post.by, 18.0, &look, None).on_hover_text("See their profile");
                if resp.clicked() {
                    act = Some(people::Act::View(o.post.by.key.clone()));
                }
                ui.vertical(|ui| {
                    let title = if o.post.title.is_empty() { share::kind_label(&o.post.kind) } else { &o.post.title };
                    ui.add(egui::Label::new(RichText::new(title).font(font_bold(17.0)).color(WHITE())).truncate());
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
                note(ui, "This post was taken down for breaking the rules. Only you can still see it.");
            }
            match o.post.kind.as_str() {
                "clip" => {
                    if let Some(c) = &mut o.clip {
                        let cover = self.community.pics.get(o.post.cover.as_ref().filter(|_| look.pictures).map(|f| &f.url), Size::Card);
                        save_volume = c.show(ui, (width, tall), &mut self.cfg.account.volume, cover, &look);
                    } else {
                        note(ui, "This clip isn't available any more.");
                    }
                }
                "shot" => {
                    if let Some(f) = &o.post.file {
                        self.picture_box(ui, &f.url, width, tall, &look);
                    }
                }
                _ => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&o.post.config_name).font(mono(12.5)).color(DIM()));
                        ui.label(RichText::new(human_size(o.post.config_size)).font(font(12.0)).color(FAINT()));
                    });
                    egui::Frame::new().fill(BG0()).corner_radius(CornerRadius::same(R_MD)).inner_margin(egui::Margin::same(10)).show(
                        ui,
                        |ui| {
                            egui::ScrollArea::both().max_height(tall).auto_shrink([false, true]).show(ui, |ui| {
                                let can = o.words.is_some();
                                let text = match &mut o.words {
                                    Some(w) => &mut w.config,
                                    None => &mut o.post.config,
                                };
                                ui.add(egui::TextEdit::multiline(text).font(mono(12.0)).interactive(can).desired_width(f32::INFINITY));
                            });
                        },
                    );
                }
            }
            ui.add_space(8.0);
            if let Some(w) = &mut o.words {
                deed = edit_words(ui, w, &o.post, self.community.working("/v1/posts/edit"));
                return;
            }
            if !o.post.text.is_empty()
                && let Some(link) = people::wrapped(ui, &o.post.text, 13.5, TEXT())
            {
                act = Some(people::Act::Follow(link));
            }
            ui.add_space(6.0);
            deed = self.post_buttons(ui, &o, mine);
        });
        if save_volume {
            self.cfg.save();
        }
        let id = o.post.id.clone();
        match deed {
            Some(Deed::Edit) => o.words = Some(Words::of(&o.post)),
            Some(Deed::Cancel) => o.words = None,
            Some(Deed::SaveWords) => {
                if let Some(w) = o.words.clone() {
                    let mut body = json!({ "id": id, "title": w.title, "text": w.text, "game": w.game, "who": w.who });
                    if o.post.kind == "config" {
                        body["config"] = w.config.clone().into();
                    }
                    let (edited, config_size) = (jiff::Timestamp::now().as_second(), w.config.len() as u64);
                    let Words { title, text, game, who, config } = w;
                    let new = Post { title, text, game, who, config, config_size, edited, ..o.post.clone() };
                    self.tell_server("/v1/posts/edit", &id, body, move |app| {
                        app.toast("Saved", GREEN());
                        if let Some(o) = app.community.open.as_mut().filter(|o| o.post.id == new.id) {
                            o.post = new.clone();
                            o.words = None;
                        }
                        for p in app.community.feed.posts.iter_mut().filter(|p| p.id == new.id) {
                            *p = new.clone();
                        }
                        app.community.known.insert(new.id.clone(), Some(Box::new(new)));
                    });
                }
            }
            Some(Deed::Pin(on)) => {
                self.tell_server("/v1/posts/pin", &id.clone(), json!({ "id": id, "pinned": on }), move |app| {
                    app.toast(if on { "Pinned to your profile" } else { "Unpinned" }, WHITE());
                    app.community.feed.again();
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
            Some(Deed::Save) => self.save_post(&o),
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
            Some(Deed::Send(card)) => {
                self.open_chat(*card);
                self.attach_post(o.post.clone());
                close = true;
            }
            None => {}
        }
        if let Some(act) = act {
            self.do_act(act);
        }
        let c = &self.community;
        let covered = c.confirm.is_some() || c.link.is_some() || c.person.is_some() || c.report.is_some();
        if !close && (covered || !shown.should_close()) {
            self.community.open = Some(o);
        }
    }

    pub(super) fn picture_box(&mut self, ui: &mut egui::Ui, url: &str, width: f32, most_high: f32, look: &Look) {
        let picture = self.community.pics.get(Some(&url.to_string()), Size::Full);
        let size = picture.map_or(Vec2::new(16.0, 9.0), crate::social::pictures::Picture::size);
        let scale = (width / size.x.max(1.0)).min(most_high / size.y.max(1.0)).min(1.0);
        let shown = if picture.is_some() { size * scale } else { Vec2::new(width, most_high.min(width * 9.0 / 16.0)) };
        let (area, _) = ui.allocate_exact_size(Vec2::new(width, shown.y), Sense::hover());
        let rect = Rect::from_center_size(area.center(), shown);
        if let Some(p) = picture {
            look::paint_picture(ui, p, look, rect, CornerRadius::same(R_MD));
        } else {
            ui.painter().rect_filled(rect, CornerRadius::same(R_MD), BG3());
            let text = if self.community.pics.failed(url, Size::Full) { "This picture isn't available any more." } else { "Loading…" };
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font_semi(14.0), DIM());
        }
    }

    fn post_buttons(&mut self, ui: &mut egui::Ui, o: &Open, mine: bool) -> Option<Deed> {
        let mut deed = None;
        ui.horizontal_wrapped(|ui| {
            let config = o.post.kind == "config";
            let setup = config && o.post.config_name.to_lowercase().ends_with(&format!(".{}", crate::setup::EXTENSION));
            if setup {
                ui.spacing_mut().interact_size.y = 38.0;
            }
            if setup && theme::primary_button(ui, "Use this setup", GREEN(), true).on_hover_text("Shows every change first").clicked() {
                deed = Some(Deed::UseSetup);
            }
            if config && theme::ghost_button(ui, "Copy").clicked() {
                deed = Some(Deed::CopyConfig);
            }
            if o.post.kind == "shot"
                && theme::ghost_button(ui, "Copy picture").on_hover_text("Then paste it anywhere with Ctrl+V").clicked()
            {
                deed = Some(Deed::CopyPicture);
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
            if theme::ghost_button(ui, "Copy code").on_hover_text("Anyone allowed to see this post can open it with its code").clicked() {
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
    Save,
    CopyConfig,
    CopyPicture,
    UseSetup,
    Send(Box<Card>),
}

fn edit_words(ui: &mut egui::Ui, w: &mut Words, post: &Post, busy: bool) -> Option<Deed> {
    egui::Grid::new("edit-post").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
        theme::field_row(ui, "Title", egui::TextEdit::singleline(&mut w.title).char_limit(100).desired_width(420.0));
        theme::field_row(ui, "Description", egui::TextEdit::multiline(&mut w.text).char_limit(1000).desired_rows(2).desired_width(420.0));
        theme::field_row(ui, "Game", egui::TextEdit::singleline(&mut w.game).char_limit(60).desired_width(240.0));
        ui.label("Who sees it");
        if let Some(who) = pick(ui, "edit-who", 260.0, &WHO, &w.who) {
            w.who = who.into();
        }
        ui.end_row();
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
