use super::*;
use crate::themes::{self, Deco, THEMES};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Hello,
    Buffer,
    Hotkey,
    Auto,
    Audio,
    Export,
    Effects,
    Share,
    Community,
    Together,
    Themes,
    Ready,
}

const PAGES: [Page; 12] = [
    Page::Hello,
    Page::Buffer,
    Page::Hotkey,
    Page::Auto,
    Page::Audio,
    Page::Export,
    Page::Effects,
    Page::Share,
    Page::Community,
    Page::Together,
    Page::Themes,
    Page::Ready,
];

fn pages(accounts: bool) -> Vec<Page> {
    PAGES.into_iter().filter(|p| accounts || !matches!(p, Page::Community | Page::Together)).collect()
}

const SLIDE: f32 = 0.5;
const FADE: f32 = 0.35;
const STILL: f32 = 2.4;

pub struct Welcome {
    page: usize,
    dir: f32,
    since: f64,
    opened: f64,
    closing: Option<f64>,
    pending: bool,
}

impl Welcome {
    pub fn new(now: f64) -> Self {
        Welcome { page: 0, dir: 1.0, since: now, opened: now, closing: None, pending: true }
    }

    pub fn go(&mut self, page: usize, now: f64) {
        if page != self.page {
            self.dir = if page > self.page { 1.0 } else { -1.0 };
            self.page = page;
            self.since = now;
        }
    }
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

fn ease_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    1.0 + (c1 + 1.0) * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

fn span(t: f32, start: f32, len: f32) -> f32 {
    ((t - start) / len).clamp(0.0, 1.0)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

struct Facts {
    profile: egui::TextureId,
    secs: u32,
    hotkey: Option<String>,
    running: bool,
    folder: String,
}

fn copy(page: Page, f: &Facts) -> (String, String) {
    let (title, body) = match page {
        Page::Hello => (
            "Hi, I'm Mimi – welcome to MimiClip!".to_string(),
            "MimiClip quietly remembers the last moments of your game, so when something amazing happens, one key press turns it into a clip. Here's how it works – it only takes a minute.".to_string(),
        ),
        Page::Buffer => (
            "The replay buffer is always rolling".into(),
            format!(
                "While it runs, MimiClip keeps only the last {} seconds and lets the rest go. On the Clips page you pick whether it records your full desktop or only while a game is open. The switch at the bottom left turns it on and off.",
                f.secs
            ),
        ),
        Page::Hotkey => (
            f.hotkey.as_ref().map_or_else(|| "Save the moment with one key".into(), |key| format!("Save the moment with {key}")),
            format!(
                "Press it in any game and the last {} seconds become a clip, sorted by game. The big Save clip button does the same. In Settings › Hotkeys you can change the key, use a controller, or just say “Clip that!”.",
                f.secs
            ),
        ),
        Page::Auto => (
            "Or let MimiClip do it for you".into(),
            format!(
                "Automatic clips save your best moments by themselves in {}. In any game, they notice when someone shouts or {}. Want the whole match? Press Record full session for one long video. Both are up to you: turn on the first in Settings › Automatic clips.",
                importing::and_list(&crate::moments::Game::ALL.iter().map(|g| g.name().to_string()).collect::<Vec<_>>()),
                if cfg!(windows) { "something you've shown MimiClip comes up" } else { "laughs out loud" }
            ),
        ),
        Page::Audio => (
            "Every sound on its own track".into(),
            "Game, Chat, Mic and Music are recorded separately, so you can turn your friends down or boost your voice in each clip later. MimiClip can also clean up mic noise and lower the music when someone talks. That's in Settings › Audio.".into(),
        ),
        Page::Export => (
            "Trim it, shrink it, export it".into(),
            "Click a clip to cut out or speed up the boring parts in the editor. On the Export tab you see the file size first, the Discord sizes fit the upload limit, and you can make a GIF instead. Tick several clips to export them at once or make a montage. After a game, one click turns your best moments into a highlight reel.".into(),
        ),
        Page::Effects => (
            "Zoom in, hide names, add captions".into(),
            "On the editor's Edit tab, zoom in on the big moment, blur names or chat, and let MimiClip write captions from what you say. Changed your mind? Undo goes back step by step, and your original clip always stays as it was.".into(),
        ),
        Page::Share => (
            "Drag clips straight into any app".into(),
            "Grab a clip and drop it into Discord, a browser or a folder – no exporting first. Right-click a clip for more: send it to your phone with a QR code, post it to a Discord channel or make a small copy.".into(),
        ),
        Page::Community => (
            "Bring your friends along".into(),
            "A free account gives you a profile, a user ID, friends, messages and a place to post clips, screenshots, setups and configs. Pick your own look and show your top 5 games. You never need one: the rest of MimiClip works without it, and Settings › Account hides it all.".into(),
        ),
        Page::Together => (
            "Clip together with friends".into(),
            "Make a group in Settings › Clip Together. When one of you saves a clip, everyone's MimiClip saves the same moment from their own screen. Then ask for their angle and put them all into one video. It needs a free account, and sends your group your username and the clip's length, never video or sound.".into(),
        ),
        Page::Themes => (
            "Make it yours".into(),
            format!(
                "Choose from {} themes, or let Seasons change the look with the time of year. Your own pictures go in Settings › Appearance. Everything can be changed or turned off: type what you're looking for into the search box in Settings.",
                THEMES.len()
            ),
        ),
        Page::Ready => (
            "You're all set!".into(),
            "That's everything. You can watch this tour again any time from Settings › About. Have fun, and go clip something awesome!".into(),
        ),
    };
    (title, body)
}

enum Act {
    None,
    Go(usize),
    Close,
    StartAndClose,
}

impl App {
    pub(super) fn open_welcome(&mut self, ctx: &egui::Context) {
        self.welcome = Some(Welcome::new(ctx.input(|i| i.time)));
    }

    fn close_welcome(&mut self, now: f64) {
        if let Some(w) = &mut self.welcome
            && w.closing.is_none()
        {
            w.closing = Some(now);
        }
        if !self.cfg.welcome_seen {
            self.cfg.welcome_seen = true;
            self.cfg.save();
        }
    }

    fn welcome_facts(&self) -> Facts {
        let home = dirs::home_dir().unwrap_or_default();
        let folder = match self.cfg.clips_dir.strip_prefix(&home) {
            Ok(rel) if !cfg!(windows) => format!("~/{}", rel.display()),
            _ => hide::path(&self.cfg.clips_dir),
        };
        Facts {
            profile: self.brand.profile.id(),
            secs: self.cfg.replay_seconds,
            hotkey: self.save_key(),
            running: self.rec.is_running(),
            folder,
        }
    }

    pub(super) fn welcome_overlay(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some(w) = &mut self.welcome else { return };
        if w.pending {
            (w.pending, w.opened, w.since) = (false, now, now);
        }
        let w = &*w;
        let motion = self.cfg.animations;
        let age = |since: f64| if motion { (now - since) as f32 } else { 10.0 };

        let opening = ease_out(age(w.opened) / FADE);
        let mut vis = opening;
        if let Some(c) = w.closing {
            let k = age(c) / FADE;
            if k >= 1.0 {
                self.welcome = None;
                return;
            }
            vis *= 1.0 - ease_in_out(k);
        }
        let (page, dir) = (w.page, w.dir);
        let enter = ease_out(age(w.since) / SLIDE);
        let t = if motion { (now - w.since) as f32 } else { STILL };
        if motion {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }

        let facts = self.welcome_facts();
        let ready_to_record = !facts.running && self.engine_ready();
        let pages = pages(crate::account::server(&self.cfg.account.server).is_some());
        let page = page.min(pages.len() - 1);
        let last = page == pages.len() - 1;
        let mut act = Act::None;

        ctx.input(|i| {
            if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::Enter) {
                act = if last { Act::Close } else { Act::Go(page + 1) };
            } else if i.key_pressed(egui::Key::ArrowLeft) && page > 0 {
                act = Act::Go(page - 1);
            } else if i.key_pressed(egui::Key::Escape) {
                act = Act::Close;
            }
        });

        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("welcome-tour")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let _ = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.multiply_opacity(vis);
            let p = ui.painter().clone();
            p.rect_filled(screen, 0.0, BG0().gamma_multiply(0.93));
            let o = themes::DecoOpts { time: now as f32, animate: motion, density: 0.9, strength: 0.10 };
            themes::scatter(&p, screen, &themes::now().deco, &o, 71);

            let size = Vec2::new((screen.width() - 48.0).min(800.0), (screen.height() - 48.0).min(590.0));
            let card = Rect::from_center_size(screen.center() + Vec2::new(0.0, 24.0 * (1.0 - opening)), size);
            p.rect_filled(card.translate(Vec2::new(0.0, 10.0)), theme::corner(R_LG + 4), Color32::from_black_alpha(70));
            p.rect_filled(card, theme::corner(R_LG + 4), BG1());
            theme::stroke_rect(&p, card, R_LG + 4, Stroke::new(1.0, LINE()));
            let band = Rect::from_min_size(card.min, Vec2::new(card.width(), 5.0));
            theme::ribbon_bands(&p, band, theme::top_corners(R_LG + 4));

            let slide = Vec2::new(dir * 44.0 * (1.0 - enter), 0.0);
            let art = Rect::from_min_size(card.min + Vec2::new(28.0, 30.0), Vec2::new(card.width() - 56.0, card.height() * 0.5));
            let mut pp = p.with_clip_rect(art.expand(8.0));
            pp.multiply_opacity(enter);
            draw_page(&pp, pages[page], art.translate(slide), t, &facts);

            let (title, body) = copy(pages[page], &facts);
            let text = Rect::from_min_max(
                Pos2::new(card.left() + 40.0, art.bottom() + 18.0),
                Pos2::new(card.right() - 40.0, card.bottom() - 74.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(text.translate(slide)), |ui| {
                ui.multiply_opacity(enter);
                ui.label(
                    RichText::new(format!("STEP {} OF {}", page + 1, pages.len()))
                        .font(font_bold(11.0))
                        .color(BLUE())
                        .extra_letter_spacing(1.4),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(title).font(font_bold(24.0)).color(WHITE()));
                ui.add_space(6.0);
                ui.label(RichText::new(body).font(font(14.5)).color(DIM()));
            });

            let foot = Rect::from_min_max(
                Pos2::new(card.left() + 40.0, card.bottom() - 62.0),
                Pos2::new(card.right() - 32.0, card.bottom() - 18.0),
            );
            let mut x = foot.left();
            for i in 0..pages.len() {
                let cur = i == page;
                let grow = if cur { enter } else { 0.0 };
                let w = 8.0 + 18.0 * grow;
                let dot = Rect::from_center_size(Pos2::new(x + w / 2.0, foot.center().y), Vec2::new(w, 8.0));
                let resp = ui.interact(dot.expand(5.0), egui::Id::unique(("welcome-dot", i)), Sense::click());
                let col = if cur {
                    mix(LINE(), BLUE(), grow)
                } else if i < page {
                    PINK().gamma_multiply(0.7)
                } else {
                    LINE()
                };
                p.rect_filled(dot, theme::corner(4), if resp.hovered() && !cur { DIM() } else { col });
                if resp.clicked() {
                    act = Act::Go(i);
                }
                x += w + 8.0;
            }

            ui.scope_builder(egui::UiBuilder::new().max_rect(foot).layout(Layout::right_to_left(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if last {
                    if ready_to_record {
                        if theme::primary_button(ui, "Start the replay buffer", PINK(), true).clicked() {
                            act = Act::StartAndClose;
                        }
                        if theme::ghost_button(ui, "Just look around").clicked() {
                            act = Act::Close;
                        }
                    } else if theme::primary_button(ui, "Let's go!", PINK(), true).clicked() {
                        act = Act::Close;
                    }
                } else {
                    let label = if page == 0 { "Show me" } else { "Next" };
                    if theme::primary_button(ui, label, PINK(), true).clicked() {
                        act = Act::Go(page + 1);
                    }
                }
                if page > 0 && theme::ghost_button(ui, "Back").clicked() {
                    act = Act::Go(page - 1);
                }
                if !last && theme::quiet_button(ui, RichText::new("Skip tour").font(font(13.0))).clicked() {
                    act = Act::Close;
                }
            });
        });

        match act {
            Act::None => {}
            Act::Go(n) => {
                if let Some(w) = &mut self.welcome {
                    w.go(n, now);
                }
            }
            Act::Close => self.close_welcome(now),
            Act::StartAndClose => {
                self.start_buffer();
                self.close_welcome(now);
            }
        }
    }
}

fn draw_page(p: &egui::Painter, page: Page, r: Rect, t: f32, f: &Facts) {
    match page {
        Page::Hello => art_hello(p, r, t, f),
        Page::Buffer => art_buffer(p, r, t, f),
        Page::Hotkey => art_hotkey(p, r, t, f),
        Page::Auto => art_auto(p, r, t),
        Page::Audio => art_audio(p, r, t),
        Page::Export => art_export(p, r, t),
        Page::Effects => art_effects(p, r, t),
        Page::Share => art_share(p, r, t),
        Page::Community => art_community(p, r, t, f),
        Page::Together => art_together(p, r, t),
        Page::Themes => art_themes(p, r, t),
        Page::Ready => art_ready(p, r, t, f),
    }
}

fn avatar(p: &egui::Painter, tex: egui::TextureId, c: Pos2, radius: f32) {
    if radius < 1.0 {
        return;
    }
    p.circle_filled(c, radius, WHITE());
    let rect = Rect::from_center_size(c, Vec2::splat(radius * 2.0));
    let rounding = theme::corner(radius.min(255.0) as u8);
    p.add(
        egui::epaint::RectShape::filled(rect, rounding, Color32::WHITE)
            .with_texture(tex, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))),
    );
    p.circle_stroke(c, radius + 1.5, Stroke::new(3.0, BLUE()));
    p.circle_stroke(c, radius + 6.0, Stroke::new(2.0, PINK()));
}

fn arc(p: &egui::Painter, c: Pos2, radius: f32, start: f32, sweep: f32, stroke: Stroke) {
    let n = ((sweep.abs() * radius) / 6.0).ceil().max(2.0) as usize;
    let pts: Vec<Pos2> = (0..=n).map(|i| c + Vec2::angled(start + sweep * i as f32 / n as f32) * radius).collect();
    p.add(egui::Shape::line(pts, stroke));
}

fn theme_deco() -> Deco {
    themes::now().deco.iter().copied().find(|d| !d.is_scene()).unwrap_or(Deco::Sparkles)
}

fn twinkles(p: &egui::Painter, c: Pos2, radius: f32, t: f32, count: usize, appear: f32) {
    let deco = theme_deco();
    for i in 0..count {
        let a = i as f32 / count as f32 * TAU + 0.4;
        let wobble = (t * 0.9 + i as f32).sin() * 6.0;
        let pos = c + Vec2::angled(a) * (radius + wobble + (i % 3) as f32 * 14.0);
        let tw = 0.55 + 0.45 * (t * 2.2 + i as f32 * 1.7).sin();
        let s = (7.0 + (i % 4) as f32 * 3.0) * ease_back(span(appear, i as f32 * 0.05, 0.5)) * (0.8 + 0.2 * tw);
        let kind = if i % 2 == 0 { Deco::Sparkles } else { deco };
        let col = if i % 3 == 0 {
            PINK()
        } else if i % 3 == 1 {
            BLUE()
        } else {
            WHITE()
        };
        themes::draw(p, kind, pos, s, a + t * 0.3, col.gamma_multiply(0.45 + 0.4 * tw), BG1());
    }
}

fn art_hello(p: &egui::Painter, r: Rect, t: f32, f: &Facts) {
    let c = r.center();
    let pop = ease_back(span(t, 0.05, 0.8));
    let radius = 86.0 * pop;
    for i in 0..7 {
        p.circle_filled(c, radius + 12.0 + i as f32 * 7.0, BLUE().gamma_multiply(0.035));
    }
    let rings = ease_out(span(t, 0.4, 0.8));
    arc(p, c, radius + 16.0, t * 0.7, TAU * 0.28 * rings, Stroke::new(3.0, BLUE()));
    arc(p, c, radius + 16.0, t * 0.7 + PI, TAU * 0.28 * rings, Stroke::new(3.0, BLUE()));
    arc(p, c, radius + 25.0, -t * 0.5 + 0.8, TAU * 0.18 * rings, Stroke::new(2.5, PINK()));
    arc(p, c, radius + 25.0, -t * 0.5 + 0.8 + PI, TAU * 0.18 * rings, Stroke::new(2.5, PINK()));
    avatar(p, f.profile, c, radius);
    twinkles(p, c, 150.0, t, 10, t - 0.5);
}

fn frame_tile(p: &egui::Painter, rect: Rect, k: i32, alpha: f32) {
    let hue = (k as f32 * 0.9).sin() * 0.5 + 0.5;
    let top = mix(BLUE(), PINK(), hue).gamma_multiply(0.55 * alpha);
    let bottom = mix(BG3(), BLUE(), 0.25 + 0.2 * (k as f32 * 1.7).cos()).gamma_multiply(alpha);
    p.rect_filled(rect, theme::corner(6), bottom);
    let sky = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + rect.height() * 0.55));
    p.rect_filled(sky, theme::top_corners(6), top);
    let sun = Pos2::new(rect.left() + rect.width() * (0.25 + 0.5 * hue), sky.bottom() - 6.0);
    p.circle_filled(sun, 5.0, WHITE().gamma_multiply(0.6 * alpha));
}

fn art_buffer(p: &egui::Painter, r: Rect, t: f32, f: &Facts) {
    let h = 86.0;
    let y = r.center().y - 12.0;
    let pitch = 74.0;
    let w = 64.0;
    let speed = 42.0;
    let offset = (t * speed) % pitch;
    let base = (t * speed / pitch).floor() as i32;
    let appear = ease_out(span(t, 0.0, 0.6));
    let strip = Rect::from_center_size(Pos2::new(r.center().x, y), Vec2::new(r.width(), h + 22.0));
    p.rect_filled(strip, theme::corner(8), BG0().gamma_multiply(appear));
    let mut x = r.left() - offset;
    let mut k = 0;
    while x < r.right() + pitch {
        let fr = Rect::from_min_size(Pos2::new(x + 5.0, y - h / 2.0), Vec2::new(w, h));
        frame_tile(p, fr, base + k, appear);
        x += pitch;
        k += 1;
    }
    for i in 0..((r.width() / 18.0) as i32 + 2) {
        let hx = r.left() - (t * speed) % 18.0 + i as f32 * 18.0;
        for hy in [strip.top() + 5.5, strip.bottom() - 5.5] {
            p.rect_filled(Rect::from_center_size(Pos2::new(hx, hy), Vec2::new(8.0, 4.0)), theme::corner(1), BG2().gamma_multiply(appear));
        }
    }
    let fade = Rect::from_min_max(strip.min - Vec2::new(2.0, 2.0), Pos2::new(r.left() + r.width() * 0.38, strip.bottom() + 2.0));
    theme::hgradient(p, fade, &[BG1(), BG1().gamma_multiply(0.85), BG1().gamma_multiply(0.0)]);
    p.text(Pos2::new(r.left() + 6.0, strip.bottom() + 16.0), egui::Align2::LEFT_TOP, "older moments are let go", font(12.0), FAINT());

    let keep = ease_out(span(t, 0.5, 0.7));
    let win =
        Rect::from_min_max(Pos2::new(r.right() - r.width() * 0.56, strip.top() - 10.0), Pos2::new(r.right() - 2.0, strip.bottom() + 10.0));
    let win = Rect::from_min_max(Pos2::new(win.right() - win.width() * keep, win.top()), win.max);
    p.rect_filled(win, theme::corner(12), BLUE().gamma_multiply(0.08 * keep));
    theme::stroke_rect(p, win, 12, Stroke::new(2.5, BLUE().gamma_multiply(keep)));
    let label = format!("last {} s", f.secs);
    let lp = Pos2::new(win.center().x, win.top() - 6.0);
    let g = p.layout_no_wrap(label, font_bold(13.0), BG0());
    let pill = Rect::from_center_size(lp, g.size() + Vec2::new(18.0, 8.0));
    p.rect_filled(pill, theme::corner(255), BLUE().gamma_multiply(keep));
    p.galley(pill.center() - g.size() / 2.0, g, BG0());
    let pulse = 0.55 + 0.45 * (t * 4.0).sin();
    let rec = Pos2::new(win.right() - 16.0, strip.bottom() + 26.0);
    p.circle_filled(rec, 5.0, RED().gamma_multiply(pulse * keep));
    p.text(rec - Vec2::new(12.0, 0.0), egui::Align2::RIGHT_CENTER, "now", font_semi(12.0), DIM().gamma_multiply(keep));
}

fn keycap(p: &egui::Painter, center: Pos2, label: &str, pressed: f32) {
    let g = p.layout_no_wrap(label.to_string(), font_bold(20.0), WHITE());
    let size = Vec2::new((g.size().x + 34.0).max(62.0), 58.0);
    let depth = 7.0 * (1.0 - pressed);
    let base = Rect::from_center_size(center + Vec2::new(0.0, 4.0), size);
    p.rect_filled(base.translate(Vec2::new(0.0, 3.0)), theme::corner(12), BG0());
    let top = base.translate(Vec2::new(0.0, -depth));
    p.rect_filled(top, theme::corner(12), mix(BG3(), BLUE(), 0.35 * pressed));
    theme::stroke_rect(p, top, 12, Stroke::new(1.5, mix(LINE(), BLUE(), pressed)));
    p.galley(top.center() - g.size() / 2.0, g, WHITE());
}

fn mini_card(p: &egui::Painter, rect: Rect, k: i32, alpha: f32, highlight: f32) {
    p.rect_filled(rect, theme::corner(8), BG2().gamma_multiply(alpha));
    let th = Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height() * 0.64));
    frame_tile(p, th, k, alpha);
    let line = Rect::from_min_size(Pos2::new(rect.left() + 6.0, th.bottom() + 6.0), Vec2::new(rect.width() * 0.6, 4.0));
    p.rect_filled(line, theme::corner(2), LINE().gamma_multiply(alpha));
    if highlight > 0.0 {
        theme::stroke_rect(p, rect.expand(2.0), 9, Stroke::new(2.0, PINK().gamma_multiply(highlight * alpha)));
    }
}

fn art_hotkey(p: &egui::Painter, r: Rect, t: f32, f: &Facts) {
    let cycle = 3.4;
    let ph = t % cycle;
    let pressed = (span(ph, 0.55, 0.12) - span(ph, 0.95, 0.15)).max(0.0);
    let keys: Vec<&str> = f.hotkey.as_deref().unwrap_or("Your key").split('+').map(str::trim).filter(|k| !k.is_empty()).collect();
    let left = Rect::from_min_max(r.min, Pos2::new(r.left() + r.width() * 0.46, r.bottom()));
    let widths: Vec<f32> =
        keys.iter().map(|k| p.layout_no_wrap(k.to_string(), font_bold(20.0), WHITE()).size().x.max(28.0) + 34.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 34.0 * (keys.len().saturating_sub(1)) as f32;
    let mut x = left.center().x - total / 2.0;
    let cy = left.center().y;
    for (i, (k, w)) in keys.iter().zip(&widths).enumerate() {
        keycap(p, Pos2::new(x + w / 2.0, cy), k, pressed);
        x += w;
        if i + 1 < keys.len() {
            p.text(Pos2::new(x + 17.0, cy), egui::Align2::CENTER_CENTER, "+", font_bold(22.0), DIM());
            x += 34.0;
        }
    }
    let flash = span(ph, 0.6, 0.6);
    if flash > 0.0 && flash < 1.0 {
        p.circle_stroke(
            Pos2::new(left.center().x, cy),
            40.0 + 110.0 * ease_out(flash),
            Stroke::new(3.0 * (1.0 - flash), PINK().gamma_multiply(1.0 - flash)),
        );
    }
    let lib = Rect::from_min_max(Pos2::new(r.left() + r.width() * 0.56, r.top() + 30.0), Pos2::new(r.right() - 6.0, r.bottom() - 20.0));
    p.rect_filled(lib, theme::corner(12), BG0());
    p.text(lib.left_top() + Vec2::new(14.0, 12.0), egui::Align2::LEFT_TOP, "Your clips", font_bold(13.0), TEXT());
    let gap = 10.0;
    let cw = (lib.width() - 28.0 - gap * 2.0) / 3.0;
    let ch = cw * 0.78;
    let slot = |i: usize| {
        Rect::from_min_size(
            lib.left_top() + Vec2::new(14.0 + (i % 3) as f32 * (cw + gap), 38.0 + (i / 3) as f32 * (ch + gap)),
            Vec2::new(cw, ch),
        )
    };
    let fly = ease_in_out(span(ph, 0.95, 0.8));
    for i in 0..5 {
        let from = slot(i);
        let to = slot(i + 1);
        let rect = from.translate((to.center() - from.center()) * fly);
        mini_card(p, rect, 20 + i as i32, 0.75, 0.0);
    }
    if ph > 0.9 {
        let start = Rect::from_center_size(Pos2::new(left.center().x, cy), Vec2::new(cw, ch) * 0.6);
        let end = slot(0);
        let c = start.center() + (end.center() - start.center()) * fly + Vec2::new(0.0, -60.0 * (fly * PI).sin());
        let size = start.size() + (end.size() - start.size()) * fly;
        let glow = 1.0 - span(ph, 2.2, 0.8);
        mini_card(p, Rect::from_center_size(c, size), 7, 1.0, glow);
    }
    let toast_in = ease_out(span(ph, 1.7, 0.35)) * (1.0 - span(ph, 3.0, 0.35));
    if toast_in > 0.0 {
        let tr = Rect::from_min_size(Pos2::new(lib.right() - 190.0, lib.top() - 22.0 + 10.0 * (1.0 - toast_in)), Vec2::new(184.0, 34.0));
        p.rect_filled(tr, theme::corner(10), BG3().gamma_multiply(toast_in));
        p.circle_filled(tr.left_center() + Vec2::new(16.0, 0.0), 5.0, GREEN().gamma_multiply(toast_in));
        p.text(
            tr.left_center() + Vec2::new(28.0, 0.0),
            egui::Align2::LEFT_CENTER,
            "Clip saved · 12.4 MB",
            font_semi(12.5),
            WHITE().gamma_multiply(toast_in),
        );
    }
}

fn art_audio(p: &egui::Painter, r: Rect, t: f32) {
    use crate::config::TrackKind;
    let rows = [TrackKind::Game, TrackKind::Chat, TrackKind::Mic, TrackKind::Music];
    let row_h = 46.0;
    let top = r.center().y - row_h * 2.0;
    let x0 = r.left() + r.width() * 0.1;
    let x1 = r.right() - r.width() * 0.1;
    for (i, kind) in rows.iter().enumerate() {
        let a = ease_out(span(t, i as f32 * 0.12, 0.5));
        let y = top + i as f32 * row_h + row_h / 2.0;
        let dx = 30.0 * (1.0 - a);
        let col = theme::track_color(*kind);
        p.circle_filled(Pos2::new(x0 + dx, y), 6.0, col.gamma_multiply(a));
        p.text(Pos2::new(x0 + 16.0 + dx, y), egui::Align2::LEFT_CENTER, kind.label(), font_bold(15.0), WHITE().gamma_multiply(a));
        let vol =
            if *kind == TrackKind::Chat { 1.0 - 0.6 * ease_in_out(span(t % 5.0, 1.2, 0.9)) * (1.0 - span(t % 5.0, 3.8, 0.9)) } else { 1.0 };
        let meter = Rect::from_min_max(Pos2::new(x0 + 100.0 + dx, y - 7.0), Pos2::new(x1 - 70.0 + dx, y + 7.0));
        let seed = i as f32 * 2.3;
        let level = ((0.5 + 0.28 * (t * 3.1 + seed).sin() + 0.16 * (t * 7.3 + seed * 1.7).sin()) * vol).clamp(0.05, 1.0);
        let n = 28;
        let sw = meter.width() / n as f32;
        for s in 0..n {
            let on = (s as f32 + 0.5) / n as f32 <= level;
            let seg = Rect::from_min_size(Pos2::new(meter.left() + s as f32 * sw, meter.top()), Vec2::new(sw - 3.0, meter.height()));
            p.rect_filled(seg, theme::corner(2), if on { col.gamma_multiply(a) } else { BG2().gamma_multiply(a) });
        }
        p.text(Pos2::new(x1 + dx, y), egui::Align2::RIGHT_CENTER, format!("{:.0}%", vol * 100.0), mono(13.0), DIM().gamma_multiply(a));
    }
}

fn art_export(p: &egui::Painter, r: Rect, t: f32) {
    let ph = t % 6.0;
    let tl = Rect::from_min_size(Pos2::new(r.left() + 4.0, r.center().y - 30.0), Vec2::new(r.width() * 0.6, 62.0));
    let n = 9;
    let cw = tl.width() / n as f32;
    for i in 0..n {
        frame_tile(
            p,
            Rect::from_min_size(Pos2::new(tl.left() + i as f32 * cw, tl.top()), Vec2::new(cw - 3.0, tl.height())),
            i * 3 + 1,
            1.0,
        );
    }
    let trim = ease_in_out(span(ph, 0.4, 1.0)) * (1.0 - ease_in_out(span(ph, 5.2, 0.7)));
    let a = tl.left() + tl.width() * 0.22 * trim;
    let b = tl.right() - tl.width() * 0.3 * trim;
    p.rect_filled(Rect::from_min_max(tl.min, Pos2::new(a, tl.bottom())), CornerRadius::ZERO, BG1().gamma_multiply(0.78));
    p.rect_filled(Rect::from_min_max(Pos2::new(b, tl.top()), tl.max), CornerRadius::ZERO, BG1().gamma_multiply(0.78));
    p.line_segment([Pos2::new(a, tl.top()), Pos2::new(b, tl.top())], Stroke::new(3.0, WHITE().gamma_multiply(0.85)));
    p.line_segment([Pos2::new(a, tl.bottom()), Pos2::new(b, tl.bottom())], Stroke::new(3.0, WHITE().gamma_multiply(0.85)));
    for (x, col) in [(a, BLUE()), (b, PINK())] {
        let h = Rect::from_center_size(Pos2::new(x, tl.center().y), Vec2::new(12.0, tl.height() + 14.0));
        p.rect_filled(h, theme::corner(5), col);
        for k in [-1.0, 0.0, 1.0] {
            p.line_segment(
                [Pos2::new(x - 2.5, tl.center().y + k * 5.0), Pos2::new(x + 2.5, tl.center().y + k * 5.0)],
                Stroke::new(1.2, BG0()),
            );
        }
    }
    let play = a + (b - a) * ((t * 0.35) % 1.0);
    p.line_segment([Pos2::new(play, tl.top() - 8.0), Pos2::new(play, tl.bottom() + 8.0)], Stroke::new(2.0, WHITE()));
    p.circle_filled(Pos2::new(play, tl.top() - 10.0), 4.0, WHITE());
    p.text(Pos2::new(tl.left(), tl.bottom() + 20.0), egui::Align2::LEFT_TOP, "drag the blue and pink handles to trim", font(12.0), FAINT());

    let panel = Rect::from_min_max(Pos2::new(tl.right() + 28.0, r.top() + 34.0), Pos2::new(r.right() - 4.0, r.bottom() - 26.0));
    p.rect_filled(panel, theme::corner(12), BG0());
    let tab = Vec2::new((panel.width() - 40.0) / 2.0, 26.0);
    for (i, name) in ["Edit", "Export"].into_iter().enumerate() {
        let on = i == 1;
        let r = Rect::from_min_size(panel.left_top() + Vec2::new(16.0 + i as f32 * (tab.x + 8.0), 14.0), tab);
        p.rect_filled(r, theme::corner(7), if on { WHITE() } else { BG2() });
        p.text(r.center(), egui::Align2::CENTER_CENTER, name, font_bold(12.0), if on { BG0() } else { DIM() });
    }
    let shrink = ease_in_out(span(ph, 1.2, 1.4)) * (1.0 - ease_in_out(span(ph, 5.2, 0.7)));
    let mb = 48.2 + (9.6 - 48.2) * shrink;
    p.text(
        panel.left_top() + Vec2::new(16.0, 54.0),
        egui::Align2::LEFT_TOP,
        format!("{mb:.1} MB"),
        font_bold(30.0),
        mix(WHITE(), GREEN(), span(shrink, 0.85, 0.15)),
    );
    let bar = Rect::from_min_size(panel.left_top() + Vec2::new(16.0, 102.0), Vec2::new(panel.width() - 32.0, 8.0));
    p.rect_filled(bar, theme::corner(4), BG2());
    p.rect_filled(
        Rect::from_min_size(bar.min, Vec2::new(bar.width() * (mb / 50.0).min(1.0), 8.0)),
        theme::corner(4),
        mix(PINK(), GREEN(), shrink),
    );
    let ok = span(shrink, 0.9, 0.1);
    if ok > 0.0 {
        let g = p.layout_no_wrap("Fits Discord · 10 MB".into(), font_semi(12.0), BG0());
        let pill = Rect::from_min_size(panel.left_top() + Vec2::new(16.0, 124.0), g.size() + Vec2::new(16.0, 8.0));
        p.rect_filled(pill, theme::corner(255), GREEN().gamma_multiply(ok));
        p.galley(pill.min + Vec2::new(8.0, 4.0), g, BG0());
    }
}

fn cursor(p: &egui::Painter, tip: Pos2, grab: bool) {
    let s = 1.15;
    let pts = vec![
        tip,
        tip + Vec2::new(0.0, 22.0) * s,
        tip + Vec2::new(6.0, 17.0) * s,
        tip + Vec2::new(10.5, 25.0) * s,
        tip + Vec2::new(14.0, 23.5) * s,
        tip + Vec2::new(9.8, 15.8) * s,
        tip + Vec2::new(17.0, 15.5) * s,
    ];
    p.add(egui::Shape::closed_line(pts.clone(), Stroke::new(3.0, Color32::from_black_alpha(160))));
    p.add(egui::Shape::convex_polygon(vec![pts[0], pts[1], pts[2], pts[5], pts[6]], WHITE(), Stroke::NONE));
    p.add(egui::Shape::convex_polygon(vec![pts[2], pts[3], pts[4], pts[5]], WHITE(), Stroke::NONE));
    if grab {
        p.circle_stroke(tip, 9.0, Stroke::new(2.0, PINK()));
    }
}

fn art_share(p: &egui::Painter, r: Rect, t: f32) {
    let cycle = 4.2;
    let ph = t % cycle;
    let fade_all = 1.0 - span(ph, 3.85, 0.3);
    let card = Rect::from_min_size(Pos2::new(r.left() + 20.0, r.center().y - 52.0), Vec2::new(150.0, 112.0));
    mini_card(p, card, 4, 1.0, 0.0);
    p.text(card.center_bottom() + Vec2::new(0.0, 12.0), egui::Align2::CENTER_TOP, "MimiClip", font_semi(12.0), FAINT());
    let win = Rect::from_min_max(Pos2::new(r.right() - r.width() * 0.46, r.top() + 14.0), Pos2::new(r.right() - 4.0, r.bottom() - 14.0));
    let over = span(ph, 1.4, 0.2) * (1.0 - span(ph, 1.9, 0.2));
    p.rect_filled(win, theme::corner(12), BG0());
    theme::stroke_rect(p, win, 12, Stroke::new(1.0 + 1.5 * over, mix(LINE(), BLUE(), over)));
    for (i, c) in [RED(), PINK(), GREEN()].iter().enumerate() {
        p.circle_filled(win.left_top() + Vec2::new(16.0 + i as f32 * 14.0, 15.0), 4.0, c.gamma_multiply(0.7));
    }
    p.line_segment([Pos2::new(win.left(), win.top() + 30.0), Pos2::new(win.right(), win.top() + 30.0)], Stroke::new(1.0, LINE()));
    let bubble = |y: f32, w: f32, right: bool, col: Color32| {
        let x = if right { win.right() - 14.0 - w } else { win.left() + 14.0 };
        p.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, 22.0)), theme::corner(10), col);
    };
    bubble(win.top() + 44.0, win.width() * 0.55, false, BG2());
    bubble(win.top() + 74.0, win.width() * 0.38, false, BG2());
    let input = Rect::from_min_max(Pos2::new(win.left() + 12.0, win.bottom() - 36.0), Pos2::new(win.right() - 12.0, win.bottom() - 12.0));
    p.rect_filled(input, theme::corner(8), BG2());
    p.text(win.center_top() + Vec2::new(0.0, 15.0), egui::Align2::CENTER_CENTER, "any app", font_semi(11.5), FAINT());
    let sent = ease_back(span(ph, 1.95, 0.45)) * fade_all;
    if sent > 0.0 {
        let w = win.width() * 0.5;
        let msg = Rect::from_min_size(Pos2::new(win.right() - 14.0 - w * sent, win.top() + 106.0), Vec2::new(w, w * 0.62) * sent);
        mini_card(p, msg, 4, fade_all, 0.0);
    }
    let grab_at = card.center();
    let drop_at = win.center() + Vec2::new(0.0, 10.0);
    let start = card.right_bottom() + Vec2::new(60.0, 40.0);
    let (tip, held) = if ph < 0.5 {
        (start + (grab_at - start) * ease_in_out(span(ph, 0.0, 0.5)), false)
    } else if ph < 1.9 {
        let k = ease_in_out(span(ph, 0.6, 1.2));
        (grab_at + (drop_at - grab_at) * k + Vec2::new(0.0, -50.0 * (k * PI).sin()), ph > 0.55)
    } else {
        (drop_at + Vec2::new(14.0, 18.0) * ease_out(span(ph, 1.9, 0.5)), false)
    };
    if held {
        let ghost = Rect::from_center_size(tip + Vec2::new(-10.0, -8.0), card.size() * 0.72);
        mini_card(p, ghost, 4, 0.92, 1.0);
    }
    cursor(p, tip, held);
}

fn art_themes(p: &egui::Painter, r: Rect, t: f32) {
    let ids = ["trans", "ocean", "galaxy", "sakura", "volcano", "vaporwave", "catgirl", "rainbow"];
    let cols = 4;
    let gap = 14.0;
    let tw = ((r.width() - gap * (cols as f32 - 1.0)) / cols as f32).min(170.0);
    let th = 96.0;
    let total_w = tw * cols as f32 + gap * (cols as f32 - 1.0);
    let origin = Pos2::new(r.center().x - total_w / 2.0, r.center().y - th - gap / 2.0 + 6.0);
    let lit = ((t / 0.9) as usize) % ids.len();
    for (i, id) in ids.iter().enumerate() {
        let Some(th_) = THEMES.iter().find(|x| x.id == *id) else { continue };
        let pal = th_.pal;
        let pos = origin + Vec2::new((i % cols) as f32 * (tw + gap), (i / cols) as f32 * (th + gap + 10.0));
        let pop = ease_back(span(t, i as f32 * 0.07, 0.5));
        let rect = Rect::from_center_size(pos + Vec2::new(tw, th) / 2.0, Vec2::new(tw, th) * pop);
        if pop <= 0.01 {
            continue;
        }
        let on = if i == lit { 1.0 - span(t % 0.9, 0.65, 0.25) } else { 0.0 };
        p.rect_filled(rect, theme::corner(10), pal.bg0);
        let fw = rect.width() / th_.ribbon.len() as f32;
        for (k, c) in th_.ribbon.iter().enumerate() {
            p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(fw * k as f32, 0.0), Vec2::new(fw + 0.5, 5.0)), 0.0, *c);
        }
        let side = Rect::from_min_size(rect.min + Vec2::new(0.0, 5.0), Vec2::new(rect.width() * 0.22, rect.height() - 5.0));
        p.rect_filled(side, CornerRadius { sw: 10, ..CornerRadius::ZERO }, pal.bg1);
        p.rect_filled(
            Rect::from_min_size(rect.right_top() + Vec2::new(-48.0, 14.0) * pop, Vec2::new(36.0, 10.0) * pop),
            theme::corner(4),
            pal.accent,
        );
        if let Some(d) = th_.deco.iter().copied().find(|d| !d.is_scene()) {
            let c = rect.center() + Vec2::new(8.0, 10.0) * pop;
            themes::draw(p, d, c, 13.0 * pop, (t * 0.8 + i as f32).sin() * 0.3, pal.accent2, pal.bg0);
        }
        if th_.ears {
            themes::draw(p, Deco::Paws, side.center() + Vec2::new(0.0, 8.0), 7.0 * pop, 0.0, pal.accent.gamma_multiply(0.8), pal.bg1);
        }
        theme::stroke_rect(p, rect.expand(on * 3.0), 11, Stroke::new(1.0 + 2.0 * on, mix(LINE(), BLUE(), on)));
        p.text(
            rect.center_bottom() + Vec2::new(0.0, 6.0),
            egui::Align2::CENTER_TOP,
            th_.name,
            font_semi(11.5),
            mix(DIM(), WHITE(), on).gamma_multiply(pop.min(1.0)),
        );
    }
}

fn check(p: &egui::Painter, c: Pos2, ok: bool, draw: f32) {
    if ok {
        p.circle_filled(c, 11.0, GREEN().gamma_multiply(draw));
        let a = c + Vec2::new(-5.0, 0.5);
        let b = c + Vec2::new(-1.5, 4.0);
        let d = c + Vec2::new(5.5, -4.0);
        let k1 = span(draw, 0.3, 0.3);
        let k2 = span(draw, 0.6, 0.4);
        p.line_segment([a, a + (b - a) * k1], Stroke::new(2.4, BG0()));
        if k2 > 0.0 {
            p.line_segment([b, b + (d - b) * k2], Stroke::new(2.4, BG0()));
        }
    } else {
        p.circle_stroke(c, 10.0, Stroke::new(2.0, DIM().gamma_multiply(draw)));
    }
}

fn fit(p: &egui::Painter, text: &str, font: &egui::FontId, max_w: f32) -> String {
    let width = |s: &str| p.layout_no_wrap(s.to_string(), font.clone(), WHITE()).size().x;
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut keep = chars.len();
    while keep > 4 {
        keep -= 1;
        let head: String = chars[..keep / 2].iter().collect();
        let tail: String = chars[chars.len() - (keep - keep / 2)..].iter().collect();
        let s = format!("{head}…{tail}");
        if width(&s) <= max_w {
            return s;
        }
    }
    "…".into()
}

fn art_ready(p: &egui::Painter, r: Rect, t: f32, f: &Facts) {
    let c = Pos2::new(r.left() + r.width() * 0.24, r.center().y + (t * 1.6).sin() * 4.0);
    let pop = ease_back(span(t, 0.0, 0.7));
    avatar(p, f.profile, c, 70.0 * pop);
    twinkles(p, c, 112.0, t, 8, t - 0.3);
    let items = [
        (f.running, if f.running { "Replay buffer is running".to_string() } else { "Replay buffer is off – start it below".to_string() }),
        (
            f.hotkey.is_some(),
            f.hotkey.as_ref().map_or_else(|| "Pick a save key in Settings › Hotkeys".into(), |key| format!("Save a clip with {key}")),
        ),
        (true, format!("Clips go to {}", f.folder)),
    ];
    let x = r.left() + r.width() * 0.46;
    for (i, (ok, text)) in items.iter().enumerate() {
        let a = ease_out(span(t, 0.4 + i as f32 * 0.25, 0.5));
        let y = r.center().y - 50.0 + i as f32 * 50.0;
        check(p, Pos2::new(x + 11.0 - 20.0 * (1.0 - a), y), *ok, a);
        let line = fit(p, text, &font_semi(15.0), r.right() - x - 40.0);
        p.text(Pos2::new(x + 34.0 - 20.0 * (1.0 - a), y), egui::Align2::LEFT_CENTER, line, font_semi(15.0), WHITE().gamma_multiply(a));
    }
}

fn art_auto(p: &egui::Painter, r: Rect, t: f32) {
    let ph = t % 7.0;
    let fade = 1.0 - span(ph, 6.5, 0.4);
    let line = Rect::from_min_max(Pos2::new(r.left() + 30.0, r.bottom() - 74.0), Pos2::new(r.right() - 30.0, r.bottom() - 60.0));
    let along = span(ph, 0.4, 5.4);
    let head = line.left() + line.width() * along;
    p.rect_filled(line, theme::corner(7), BG0());
    p.rect_filled(line.with_max_x(head.max(line.left() + 14.0)), theme::corner(7), PINK().gamma_multiply(0.55 * fade));
    p.circle_filled(Pos2::new(head, line.center().y), 10.0, WHITE().gamma_multiply(fade));
    p.circle_filled(Pos2::new(head, line.center().y), 6.0, RED().gamma_multiply(fade * (0.6 + 0.4 * (t * 5.0).sin())));
    let below = line.left_bottom() + Vec2::new(2.0, 14.0);
    p.text(below, egui::Align2::LEFT_TOP, "the whole match, as one long recording", font(12.0), FAINT());
    let size = Vec2::new(150.0, 112.0);
    for (i, (at, label, col)) in [(0.2, "Ace", BLUE()), (0.52, "Goal", PINK()), (0.84, "Win", GREEN())].into_iter().enumerate() {
        let since = ph - 0.4 - at * 5.4;
        let x = line.left() + line.width() * at;
        let near = span(since, 0.0, 0.25) * fade;
        p.circle_filled(Pos2::new(x, line.center().y), 5.0, mix(LINE(), col, near));
        if since <= 0.0 {
            continue;
        }
        let ring = span(since, 0.0, 0.7);
        p.circle_stroke(Pos2::new(x, line.center().y), 8.0 + 34.0 * ease_out(ring), Stroke::new(2.5 * (1.0 - ring), col));
        let rise = ease_back(span(since, 0.1, 0.55));
        let center = Pos2::new(x, line.top() - 34.0 - (size.y / 2.0 + 14.0) * rise);
        let card = Rect::from_center_size(center, size * (0.3 + 0.7 * rise));
        p.line_segment([Pos2::new(x, line.top() - 6.0), card.center_bottom()], Stroke::new(1.5, col.gamma_multiply(0.5 * fade)));
        mini_card(p, card, 6 + 5 * i as i32, fade, (1.0 - span(since, 0.8, 0.6)) * fade);
        let words = p.layout_no_wrap(label.to_string(), font_bold(13.0), BG0());
        let pill = Rect::from_center_size(card.center_top(), words.size() + Vec2::new(20.0, 8.0));
        p.rect_filled(pill, theme::corner(255), col.gamma_multiply(rise.clamp(0.0, 1.0) * fade));
        p.galley(pill.center() - words.size() / 2.0, words, BG0());
    }
}

fn art_effects(p: &egui::Painter, r: Rect, t: f32) {
    let ph = t % 7.5;
    let size = Vec2::new((r.height() - 24.0) * 16.0 / 9.0, r.height() - 24.0);
    let view = Rect::from_center_size(Pos2::new(r.left() + size.x / 2.0 + 10.0, r.center().y), size);
    let zoom = 1.0 + 0.9 * ease_in_out(span(ph, 1.1, 0.8)) * (1.0 - ease_in_out(span(ph, 6.4, 0.6)));
    let aim = Vec2::new(0.62, 0.56);
    let shift = (aim - Vec2::splat(0.5)) * ((zoom - 1.0) / 0.9);
    let at = |x: f32, y: f32| view.center() + (Vec2::new(x, y) - Vec2::splat(0.5) - shift) * view.size() * zoom;
    let inside = p.with_clip_rect(view);
    let ground = at(0.0, 0.66).y;
    inside.rect_filled(view, CornerRadius::ZERO, mix(BLUE(), BG0(), 0.55));
    inside.circle_filled(at(0.24, 0.26), 26.0 * zoom, mix(PINK(), WHITE(), 0.35));
    inside.rect_filled(Rect::from_min_max(Pos2::new(view.left(), ground), view.max), CornerRadius::ZERO, mix(BG3(), BLUE(), 0.18));
    for (x, h) in [(0.08, 0.2), (0.4, 0.13), (0.88, 0.26)] {
        inside.rect_filled(Rect::from_min_max(at(x - 0.06, 0.66 - h), at(x + 0.06, 0.66)), theme::corner(4), mix(BG3(), PINK(), 0.2));
    }
    let hop = (t * 3.0).sin() * 0.006;
    inside.rect_filled(Rect::from_min_max(at(0.59, 0.54 + hop), at(0.65, 0.72 + hop)), theme::corner(10), PINK());
    inside.circle_filled(at(0.62, 0.49 + hop), 13.0 * zoom, WHITE());
    let tag = Rect::from_center_size(at(0.62, 0.38 + hop), Vec2::new(92.0, 20.0) * zoom);
    inside.rect_filled(tag, theme::corner(6), Color32::from_black_alpha(170));
    inside.text(tag.center(), egui::Align2::CENTER_CENTER, "PlayerName", font_semi(12.0 * zoom), theme::on_dark());
    let hidden = ease_out(span(ph, 3.2, 0.5)) * (1.0 - span(ph, 6.4, 0.3));
    if hidden > 0.0 {
        let cell = Vec2::new(tag.width() / 9.0, tag.height() / 2.0);
        for k in 0..18 {
            let (col, row) = ((k % 9) as f32, (k / 9) as f32);
            let shade = 0.25 + 0.5 * ((k * 37 % 11) as f32 / 11.0);
            let block = Rect::from_min_size(tag.min + Vec2::new(col * cell.x, row * cell.y), cell + Vec2::splat(0.6));
            inside.rect_filled(block, CornerRadius::ZERO, mix(BG2(), WHITE(), shade).gamma_multiply(hidden));
        }
    }
    let aiming = span(ph, 0.2, 0.4) * (1.0 - span(ph, 1.2, 0.5));
    if aiming > 0.0 {
        let grow = Vec2::new(0.27, 0.27) * (1.6 - 0.6 * ease_out(span(ph, 0.2, 0.7)));
        let frame = Rect::from_min_max(at(aim.x - grow.x, aim.y - grow.y), at(aim.x + grow.x, aim.y + grow.y));
        theme::stroke_rect(&inside, frame, 4, Stroke::new(2.5, BLUE().gamma_multiply(aiming)));
    }
    theme::stroke_rect(p, view, 0, Stroke::new(1.5, LINE()));

    let step = if ph < 3.0 {
        0
    } else if ph < 5.0 {
        1
    } else if ph < 6.3 {
        2
    } else {
        3
    };
    let left = view.right() + 26.0;
    let rows = [("Zoom", "on the big moment"), ("Blur", "names and chat"), ("Images", "a logo or sticker"), ("Undo", "step by step")];
    let height = (r.height() - 24.0 - 30.0) / 4.0;
    for (i, (name, about)) in rows.into_iter().enumerate() {
        let come = ease_out(span(t, 0.1 + i as f32 * 0.1, 0.5));
        let top = Pos2::new(left + 24.0 * (1.0 - come), view.top() + i as f32 * (height + 10.0));
        let row = Rect::from_min_max(top, Pos2::new(r.right() - 4.0, top.y + height));
        let on = i == step;
        p.rect_filled(row, theme::corner(10), if on { BG3() } else { BG0() }.gamma_multiply(come));
        if on {
            theme::stroke_rect(p, row, 10, Stroke::new(1.5, BLUE().gamma_multiply(come)));
        }
        let color = if on { WHITE() } else { DIM() }.gamma_multiply(come);
        p.text(row.left_center() + Vec2::new(14.0, -8.0), egui::Align2::LEFT_CENTER, name, font_bold(14.0), color);
        p.text(row.left_center() + Vec2::new(14.0, 10.0), egui::Align2::LEFT_CENTER, about, font(11.5), FAINT().gamma_multiply(come));
    }
    let logo = ease_back(span(ph, 5.1, 0.4)) * (1.0 - span(ph, 6.4, 0.3));
    if logo > 0.0 {
        let c = view.right_top() + Vec2::new(-34.0, 34.0);
        p.circle_filled(c, 20.0 * logo, WHITE());
        themes::draw(p, theme_deco(), c, 11.0 * logo, 0.0, PINK(), WHITE());
    }
}

fn art_community(p: &egui::Painter, r: Rect, t: f32, f: &Facts) {
    let come = ease_out(span(t, 0.0, 0.5));
    let card = Rect::from_min_size(Pos2::new(r.left() + 12.0, r.center().y - 104.0 + 16.0 * (1.0 - come)), Vec2::new(236.0, 208.0));
    let round = 14;
    let below = Rect::from_min_max(Pos2::new(card.left(), card.top() + 60.0), card.max);
    let banner = p.with_clip_rect(p.clip_rect().intersect(Rect::from_min_max(card.min, below.right_top())));
    theme::round_hgradient(&banner, card, f32::from(round), &[BLUE().gamma_multiply(come), PINK().gamma_multiply(come)]);
    p.rect_filled(below, CornerRadius { nw: 0, ne: 0, sw: round, se: round }, BG2().gamma_multiply(come));
    theme::stroke_rect(p, card, round, Stroke::new(1.0, LINE().gamma_multiply(come)));
    let face = Pos2::new(card.left() + 48.0, below.top());
    let pop = ease_back(span(t, 0.25, 0.5));
    p.circle_filled(face, 35.0 * pop, BG2());
    avatar(p, f.profile, face, 30.0 * pop);
    let left = card.left() + 18.0;
    let name = p.text(Pos2::new(left, below.top() + 42.0), egui::Align2::LEFT_TOP, "Mimi", font_bold(18.0), TEXT().gamma_multiply(come));
    let id = name.right_bottom() + Vec2::new(8.0, -3.0);
    p.text(id, egui::Align2::LEFT_BOTTOM, "ID mimi", font(12.0), DIM().gamma_multiply(come));
    p.text(Pos2::new(left, below.top() + 74.0), egui::Align2::LEFT_TOP, "MOST PLAYED", font_bold(10.0), DIM().gamma_multiply(come));
    for (i, col) in [GREEN(), WHITE(), PINK(), BLUE(), RED()].into_iter().enumerate() {
        let k = ease_back(span(t, 0.7 + i as f32 * 0.12, 0.4));
        let c = Pos2::new(left + 16.0 + i as f32 * 41.0, below.top() + 110.0);
        p.rect_filled(Rect::from_center_size(c, Vec2::splat(32.0 * k)), theme::corner(8), col);
        icons::paint(p, Icon::Gamepad, c, 17.0 * k, BG0());
    }
    let (from, to) = (card.right() + 26.0, r.right() - 12.0);
    let mut y = card.top() + 8.0;
    for (at, mine, text) in [(0.9, false, "that last round was unreal"), (1.5, true, "I got it, look")] {
        let k = ease_out(span(t, at, 0.35));
        let ink = if mine { BG0() } else { TEXT() };
        let words = p.layout_no_wrap(text.into(), font(13.5), ink.gamma_multiply(k));
        let size = words.size() + Vec2::new(24.0, 16.0);
        let x = if mine { to - size.x } else { from };
        let bubble = Rect::from_min_size(Pos2::new(x, y + 12.0 * (1.0 - k)), size);
        p.rect_filled(bubble, theme::corner(12), (if mine { BLUE() } else { BG2() }).gamma_multiply(k));
        p.galley(bubble.min + Vec2::new(12.0, 8.0), words, ink);
        y += size.y + 10.0;
    }
    let k = ease_out(span(t, 2.0, 0.4));
    let clip =
        Rect::from_min_max(Pos2::new((to - 176.0).max(from), y + 12.0 * (1.0 - k)), Pos2::new(to, card.bottom() - 4.0 + 12.0 * (1.0 - k)));
    if k > 0.0 {
        frame_tile(p, clip, 6, k);
        theme::stroke_rect(p, clip, 8, Stroke::new(1.5, BLUE().gamma_multiply(k)));
        p.circle_filled(clip.center(), 20.0 * k, BG0().gamma_multiply(0.75 * k));
        icons::paint(p, Icon::Play, clip.center() + Vec2::new(1.5, 0.0), 16.0 * k, WHITE());
    }
}

fn art_together(p: &egui::Painter, r: Rect, t: f32) {
    let ph = t % 4.6;
    let fade = 1.0 - span(ph, 4.2, 0.35);
    let size = Vec2::new((r.width() - 80.0) / 3.0, 150.0);
    let places: Vec<Rect> =
        (0..3).map(|i| Rect::from_min_size(Pos2::new(r.left() + 12.0 + i as f32 * (size.x + 28.0), r.center().y - 86.0), size)).collect();
    let press = (span(ph, 0.5, 0.12) - span(ph, 0.9, 0.2)).max(0.0);
    for (i, (screen, name)) in places.iter().zip(["You", "A friend", "Another friend"]).enumerate() {
        let come = ease_out(span(t, i as f32 * 0.12, 0.5));
        let glow = if i == 0 { press } else { 0.0 };
        p.rect_filled(*screen, theme::corner(12), BG0().gamma_multiply(come));
        frame_tile(p, screen.shrink(8.0), i as i32 * 4 + 2, come);
        theme::stroke_rect(p, *screen, 12, Stroke::new(1.5 + 1.5 * glow, mix(LINE(), BLUE(), glow)));
        p.text(screen.center_bottom() + Vec2::new(0.0, 14.0), egui::Align2::CENTER_TOP, name, font_semi(13.0), TEXT().gamma_multiply(come));
        let saved = ease_back(span(ph, 0.9 + if i == 0 { 0.0 } else { 0.7 + i as f32 * 0.15 }, 0.45)) * fade;
        if saved > 0.0 {
            let words = p.layout_no_wrap("Clip saved".into(), font_bold(12.0), BG0());
            let pill = Rect::from_center_size(screen.center(), (words.size() + Vec2::new(22.0, 12.0)) * saved);
            p.rect_filled(pill, theme::corner(255), GREEN().gamma_multiply(saved.min(1.0)));
            if saved > 0.8 {
                p.galley(pill.center() - words.size() / 2.0, words, BG0());
            }
        }
    }
    for to in &places[1..] {
        let go = ease_in_out(span(ph, 0.9, 0.7));
        if go > 0.0 && go < 1.0 {
            let (from, to) = (places[0].center_top(), to.center_top());
            let pos = from + (to - from) * go + Vec2::new(0.0, -30.0 * (go * PI).sin());
            p.circle_filled(pos, 7.0, BLUE());
            p.circle_filled(pos, 13.0, BLUE().gamma_multiply(0.25));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(hotkey: Option<&str>) -> Facts {
        Facts { profile: egui::TextureId::default(), secs: 60, hotkey: hotkey.map(Into::into), running: false, folder: "Clips".into() }
    }

    #[test]
    fn the_tour_only_points_to_settings_that_exist() {
        let mut seen = 0;
        for page in PAGES {
            let (title, body) = copy(page, &facts(Some("Alt+F10")));
            assert!(!title.is_empty() && body.chars().count() < 330, "{page:?} has to fit its card");
            for rest in body.split("Settings › ").skip(1) {
                assert!(settings::page_names().any(|name| rest.starts_with(name)), "{page:?}: {rest}");
                seen += 1;
            }
        }
        assert!(seen >= 6);
    }

    #[test]
    fn some_pages_wait_for_accounts() {
        assert_eq!((pages(false).len(), pages(true).len()), (PAGES.len() - 2, PAGES.len()));
        assert!(!pages(false).iter().any(|p| matches!(p, Page::Community | Page::Together)));
        assert_eq!((pages(false)[0], *pages(false).last().unwrap()), (Page::Hello, Page::Ready));
    }

    #[test]
    fn no_key_is_promised_when_none_is_set() {
        assert_eq!(copy(Page::Hotkey, &facts(None)).0, "Save the moment with one key");
        assert_eq!(copy(Page::Hotkey, &facts(Some("F9"))).0, "Save the moment with F9");
    }
}
