use super::badges;
use super::*;
use crate::social::pictures::{Picture, Pictures, Size};
use crate::social::{Card, Person, Presence};
use crate::themes::{self, Deco, DecoOpts};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use std::f32::consts::{PI, TAU};

const AMBER: Color32 = Color32::from_rgb(240, 178, 50);

#[derive(Clone, Copy)]
pub(in crate::app) struct Look {
    pub time: f64,
    pub awake: bool,
    pub moving: bool,
    pub styles: bool,
    pub pictures: bool,
    pub badges: bool,
}

impl Look {
    fn keep_moving(&self, ctx: &egui::Context) {
        if self.moving && self.awake {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }

    fn turn(&self) -> f32 {
        if self.moving { (self.time % 3600.0) as f32 } else { 0.0 }
    }
}

pub(super) fn colour(word: Option<&String>) -> Option<Color32> {
    social::rgb(word).map(|[r, g, b]| Color32::from_rgb(r, g, b))
}

fn own_colour(key: &str) -> Color32 {
    let n = key.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    egui::ecolor::Hsva::new((n % 360) as f32 / 360.0, 0.5, 0.82, 1.0).into()
}

fn rainbow(at: f32) -> Color32 {
    egui::ecolor::Hsva::new(at.rem_euclid(1.0), 0.6, 1.0, 1.0).into()
}

pub(super) fn tones(card: &Card, look: &Look) -> (Color32, Color32) {
    let usual = own_colour(&card.key);
    if !look.styles {
        return (usual, usual);
    }
    let main = colour(card.style.main.as_ref()).unwrap_or(usual);
    (main, colour(card.style.accent.as_ref()).unwrap_or(main))
}

fn light(c: Color32) -> f32 {
    let f = |v: u8| (f32::from(v) / 255.0).powf(2.2);
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub(super) fn legible(ink: Color32, back: Color32) -> Color32 {
    let to = if light(back) > 0.35 { Color32::BLACK } else { Color32::WHITE };
    (0..=8).map(|i| ink.lerp_to_gamma(to, i as f32 / 8.0)).find(|c| contrast(*c, back) >= 3.0).unwrap_or(to)
}

pub(super) fn on(back: Color32) -> Color32 {
    if light(back) > 0.3 { Color32::from_rgb(20, 16, 28) } else { Color32::WHITE }
}

fn word<'a>(card: &'a Card, look: &Look, of: impl Fn(&'a social::Style) -> &'a Option<String>) -> &'a str {
    if look.styles { of(&card.style).as_deref().unwrap_or("") } else { "" }
}

fn deco_of(word: &str) -> Option<Deco> {
    Some(match word {
        "sparkles" => Deco::Sparkles,
        "stars" => Deco::Stars,
        "hearts" => Deco::Hearts,
        "petals" => Deco::Petals,
        "leaves" => Deco::Leaves,
        "snow" => Deco::Snow,
        "rain" => Deco::Rain,
        "embers" => Deco::Embers,
        "bubbles" => Deco::Bubbles,
        "notes" => Deco::Notes,
        "paws" => Deco::Paws,
        "ghosts" => Deco::Ghosts,
        "pixels" => Deco::Pixels,
        "dots" => Deco::Dots,
        _ => return None,
    })
}

pub(super) fn paint_picture(ui: &egui::Ui, picture: &Picture, look: &Look, rect: Rect, round: CornerRadius) {
    let (tex, next) = picture.at(if look.moving { look.time } else { 0.0 });
    if let Some(secs) = next.filter(|_| look.moving && look.awake) {
        ui.ctx().request_repaint_after(Duration::from_secs_f32(secs.max(0.02)));
    }
    let ts = tex.resolution_vec2().max(Vec2::splat(1.0));
    let scale = (rect.width() / ts.x).max(rect.height() / ts.y);
    let shown = Vec2::new(rect.width() / (ts.x * scale), rect.height() / (ts.y * scale));
    egui::Image::new(tex).uv(Rect::from_center_size(Pos2::new(0.5, 0.5), shown)).corner_radius(round).paint_at(ui, rect);
}

fn wreath(p: &egui::Painter, kind: Deco, c: Pos2, r: f32, turn: f32, cols: (Color32, Color32)) {
    let (around, size) = (r * 1.05, r * 0.2);
    for i in 0..10 {
        let a = turn + i as f32 / 10.0 * TAU - PI / 2.0;
        let (k, col) = if i % 2 == 0 { (1.0, cols.0) } else { (0.72, cols.1) };
        themes::draw(p, kind, c + Vec2::angled(a) * around, size * k, a + PI / 2.0, col, BG1());
    }
}

fn arc(p: &egui::Painter, c: Pos2, r: f32, (from, to): (f32, f32), stroke: Stroke) {
    let pts: Vec<Pos2> = (0..=8).map(|i| c + Vec2::angled(from + (to - from) * i as f32 / 8.0) * r).collect();
    p.add(egui::Shape::line(pts, stroke));
}

fn frame(p: &egui::Painter, kind: &str, c: Pos2, r: f32, cols: (Color32, Color32), look: &Look) {
    let (main, accent) = cols;
    let w = (r * 0.09).max(1.6);
    let at = |x: f32, y: f32| c + Vec2::new(x * r, y * r);
    let turn = look.turn();
    let moves = matches!(kind, "dashes" | "rainbow" | "orbit" | "petals" | "hearts" | "stars" | "sparkles" | "leaves" | "snow" | "embers");
    match kind {
        "ring" => _ = p.circle_stroke(c, r + w * 0.5, Stroke::new(w, main)),
        "double" => {
            p.circle_stroke(c, r + w * 0.4, Stroke::new(w * 0.8, main));
            p.circle_stroke(c, r + w * 1.7, Stroke::new(w * 0.7, accent));
        }
        "dashes" => {
            for i in 0..8 {
                let a = turn * 0.4 + i as f32 / 8.0 * TAU;
                arc(p, c, r + w * 0.7, (a, a + 0.5), Stroke::new(w, if i % 2 == 0 { main } else { accent }));
            }
        }
        "rainbow" => {
            for i in 0..36 {
                let a = i as f32 / 36.0 * TAU;
                arc(p, c, r + w * 0.5, (a, a + TAU / 35.0), Stroke::new(w, rainbow(i as f32 / 36.0 + turn * 0.12)));
            }
        }
        "crown" => {
            for t in
                [[-0.56, -0.8, -0.66, -1.32, -0.08, -0.8], [-0.36, -0.8, 0.0, -1.46, 0.36, -0.8], [0.08, -0.8, 0.66, -1.32, 0.56, -0.8]]
            {
                p.add(egui::Shape::convex_polygon(vec![at(t[0], t[1]), at(t[2], t[3]), at(t[4], t[5])], main, Stroke::NONE));
            }
            p.rect_filled(Rect::from_two_pos(at(-0.56, -0.86), at(0.56, -0.68)), theme::corner(1), accent);
            for (x, y) in [(-0.66, -1.32), (0.0, -1.46), (0.66, -1.32)] {
                p.circle_filled(at(x, y), r * 0.08, accent);
            }
        }
        "halo" => {
            let e = |k: f32, col: Color32| {
                egui::epaint::EllipseShape::stroke(at(0.0, -1.24), Vec2::new(r * 0.62, r * 0.17), Stroke::new(r * k, col))
            };
            p.add(e(0.2, main.gamma_multiply(0.3)));
            p.add(e(0.09, main));
        }
        "bow" => {
            themes::draw(p, Deco::Bows, at(0.0, -0.98), r * 0.62, 0.0, BG1(), BG1());
            themes::draw(p, Deco::Bows, at(0.0, -0.98), r * 0.52, 0.0, accent, BG1());
        }
        "orbit" => {
            p.circle_stroke(c, r * 1.16, Stroke::new(1.2, accent.gamma_multiply(0.6)));
            for (a, size, col) in [(turn * 0.9, 0.14, main), (turn * 0.9 + 2.4, 0.09, accent)] {
                p.circle_filled(c + Vec2::angled(a) * r * 1.16, r * size, col);
            }
        }
        _ => {
            let Some(kind) = deco_of(kind) else { return };
            wreath(p, kind, c, r, turn * 0.25, cols);
        }
    }
    if moves {
        look.keep_moving(p.ctx());
    }
}

pub(super) fn paint_face(ui: &egui::Ui, pics: &mut Pictures, card: &Card, c: Pos2, r: f32, look: &Look, dot: Option<Color32>) {
    let p = ui.painter();
    if hide::on() {
        p.circle_filled(c, r, BG3());
        return icons::paint(p, Icon::Hidden, c, r * 1.1, FAINT());
    }
    let cols = tones(card, look);
    let kind = word(card, look, |s| &s.frame);
    if kind == "ears" {
        themes::ears_of(p, c, r, [cols.0, cols.1, BG1()]);
    }
    let size = if r > 44.0 { Size::Card } else { Size::Face };
    if let Some(picture) = pics.get(card.avatar.as_ref().filter(|_| look.pictures), size) {
        paint_picture(ui, picture, look, Rect::from_center_size(c, Vec2::splat(r * 2.0)), theme::corner(r.min(255.0) as u8));
    } else {
        p.circle_filled(c, r, cols.0);
        let first = card.shown().chars().next().map_or("?".into(), |c| c.to_uppercase().to_string());
        p.text(c, egui::Align2::CENTER_CENTER, first, font_bold(r * 0.95), on(cols.0));
    }
    if !kind.is_empty() && kind != "ears" {
        frame(p, kind, c, r, cols, look);
    }
    if let Some(back) = dot {
        let (at, d) = (c + Vec2::splat(r * 0.72), (r * 0.27).max(4.0));
        p.circle_filled(at, d + (d * 0.4).max(2.0), back);
        match card.presence() {
            Presence::Online => _ = p.circle_filled(at, d, GREEN()),
            Presence::Idle => {
                p.circle_filled(at, d, AMBER);
                p.circle_filled(at - Vec2::splat(d * 0.45), d * 0.75, back);
            }
            Presence::Busy => {
                p.circle_filled(at, d, RED());
                p.rect_filled(Rect::from_center_size(at, Vec2::new(d * 1.2, d * 0.45)), theme::corner(2), back);
            }
            Presence::Offline => _ = p.circle_stroke(at, d * 0.72, Stroke::new(d * 0.5, FAINT())),
        }
    }
}

pub(super) fn group_mark(p: &egui::Painter, c: Pos2, r: f32, back: Color32) {
    let at = c + Vec2::splat(r * 0.72);
    p.circle_filled(at, 8.5, back);
    icons::paint(p, Icon::People, at, 11.0, DIM());
}

pub(super) fn face(ui: &mut egui::Ui, pics: &mut Pictures, card: &Card, r: f32, look: &Look, dot: Option<Color32>) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(r * 2.5), Sense::click());
    theme::named(&resp, &format!("{}'s picture", hide::name(card.shown())));
    if ui.is_rect_visible(rect) {
        paint_face(ui, pics, card, rect.center(), r, look, dot);
    }
    resp
}

fn pieces(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in text.chars() {
        let joins =
            matches!(c as u32, 0x200D | 0xFE00..=0xFE0F | 0x0300..=0x036F | 0x1F3FB..=0x1F3FF | 0x20D0..=0x20FF | 0x1F1E6..=0x1F1FF);
        match out.last_mut().filter(|l| joins || l.ends_with('\u{200D}')) {
            Some(last) => last.push(c),
            None => out.push(c.to_string()),
        }
    }
    out
}

struct Ink {
    font: egui::FontId,
    one: Color32,
    two: Color32,
    lettering: &'static str,
}

fn ink(card: &Card, size: f32, look: &Look, back: Color32) -> Ink {
    let font = match word(card, look, |s| &s.font) {
        "bold" => font_bold(size),
        "plain" => font(size),
        "slim" => theme::slim(size * 1.06),
        "mono" => mono(size * 0.95),
        _ => font_semi(size),
    };
    let usual = if light(back) > 0.35 { Color32::from_rgb(28, 24, 36) } else { theme::on_dark() };
    let of = |c: &Option<String>| colour(c.as_ref()).filter(|_| look.styles);
    let one = of(&card.style.ink).map_or(usual, |c| legible(c, back));
    let two = of(&card.style.ink2).unwrap_or_else(|| tones(card, look).0);
    let lettering = word(card, look, |s| &s.lettering);
    Ink { font, one, two, lettering: social::LETTERINGS.iter().map(|l| l.0).find(|l| *l == lettering).unwrap_or("") }
}

fn name_shape(ui: &egui::Ui, text: &str, ink: &Ink, most: f32, back: Color32, look: &Look) -> Arc<egui::Galley> {
    let mut job = LayoutJob { wrap: TextWrapping::truncate_at_width(most), break_on_newline: false, ..Default::default() };
    if matches!(ink.lettering, "fade" | "rainbow") {
        let all = pieces(text);
        let last = (all.len().max(2) - 1) as f32;
        let two = legible(ink.two, back);
        for (i, part) in all.iter().enumerate() {
            let at = i as f32 / last;
            let col = if ink.lettering == "fade" {
                ink.one.lerp_to_gamma(two, at)
            } else {
                legible(rainbow(at * 0.85 + look.turn() * 0.08), back)
            };
            job.append(part, 0.0, TextFormat::simple(ink.font.clone(), col));
        }
        if ink.lettering == "rainbow" {
            look.keep_moving(ui.ctx());
        }
    } else {
        job.append(text, 0.0, TextFormat::simple(ink.font.clone(), ink.one));
    }
    ui.painter().layout_job(job)
}

fn letter(p: &egui::Painter, at: Pos2, g: &Arc<egui::Galley>, ink: &Ink) {
    let around = |far: f32, col: Color32| {
        for i in 0..8 {
            p.galley_with_override_text_color(at + Vec2::angled(i as f32 / 8.0 * TAU) * far, g.clone(), col);
        }
    };
    let dark = Color32::from_black_alpha(190);
    let edge = if contrast(ink.two, ink.one) > 1.6 { ink.two } else { dark };
    let size = ink.font.size;
    match ink.lettering {
        "glow" => {
            around(size * 0.17, ink.two.gamma_multiply(0.12));
            around(size * 0.085, ink.two.gamma_multiply(0.2));
        }
        "outline" => around((size * 0.075).max(0.9), edge),
        "pop" => {
            for i in 1..=3 {
                p.galley_with_override_text_color(at + Vec2::splat(size * 0.035 * i as f32), g.clone(), edge);
            }
        }
        "shadow" => p.galley_with_override_text_color(at + Vec2::splat(size * 0.11), g.clone(), edge.gamma_multiply(0.6)),
        _ => {}
    }
    p.galley(at, g.clone(), ink.one);
}

pub(super) fn paint_name(ui: &egui::Ui, card: &Card, left: Pos2, size: f32, most: f32, look: &Look, back: Color32) -> f32 {
    let ink = ink(card, size, look, back);
    let pins = badges::beside(card, look);
    let room = badges::room_for(&pins, size);
    let g = name_shape(ui, hide::name(card.shown()), &ink, (most - room).max(most * 0.4), back, look);
    letter(ui.painter(), left - Vec2::new(0.0, g.size().y / 2.0), &g, &ink);
    badges::row_of(ui.painter(), left + Vec2::new(g.size().x, 0.0), &pins, size);
    g.size().x + room
}

pub(super) fn name(ui: &mut egui::Ui, card: &Card, size: f32, look: &Look, back: Color32) -> egui::Response {
    let ink = ink(card, size, look, back);
    let pins = badges::beside(card, look);
    let room = badges::room_for(&pins, size);
    let most = ui.available_width();
    let g = name_shape(ui, hide::name(card.shown()), &ink, (most - room).max(most * 0.4), back, look);
    let (rect, resp) = ui.allocate_exact_size(g.size() + Vec2::new(room, 0.0), Sense::click());
    theme::named(&resp, hide::name(card.shown()));
    letter(ui.painter(), rect.min, &g, &ink);
    if !pins.is_empty() {
        let left = Pos2::new(rect.left() + g.size().x, rect.center().y);
        badges::row_of(ui.painter(), left, &pins, size);
        let area = Rect::from_min_max(Pos2::new(left.x, rect.top()), rect.max);
        ui.interact(area, resp.id.with("badges"), Sense::hover()).on_hover_text(badges::names(&pins));
    }
    resp
}

pub(super) fn plate(ui: &egui::Ui, rect: Rect, card: &Card, look: &Look) {
    let kind = word(card, look, |s| &s.plate);
    if !social::PLATES.iter().any(|(w, _)| *w == kind && !kind.is_empty()) {
        return;
    }
    let (main, accent) = tones(card, look);
    let p = ui.painter_at(rect);
    if kind == "solid" {
        p.rect_filled(rect, theme::corner(R_MD), main.gamma_multiply(0.25));
        return;
    }
    let round = f32::from(themes::rounded(R_MD));
    theme::round_hgradient(&p, rect, round, &[Color32::TRANSPARENT, main.gamma_multiply(0.12), main.gamma_multiply(0.42)]);
    let right = Rect::from_min_max(Pos2::new(rect.left() + rect.width() * 0.45, rect.top()), rect.max);
    if kind == "stripes" {
        let high = rect.height();
        let inside = |q: Pos2| q.x <= rect.right() && theme::corner_cut(rect, round, q.x) <= (q.y - rect.top()).min(rect.bottom() - q.y);
        let mut x = right.left();
        while x < right.right() {
            let at = |i: i32| Pos2::new(x, rect.bottom()) + Vec2::new(high, -high) * (i as f32 / 32.0);
            if let (Some(a), Some(b)) = ((0..=32).find(|i| inside(at(*i))), (0..=32).rev().find(|i| inside(at(*i)))) {
                p.line_segment([at(a), at(b)], Stroke::new(5.0, accent.gamma_multiply(0.16)));
            }
            x += 16.0;
        }
    } else if let Some(deco) = deco_of(kind) {
        for i in 0..7 {
            let k = i as f32 / 7.0;
            let at = Pos2::new(right.left() + right.width() * (k + 0.07), rect.center().y + (i as f32 * 2.3).sin() * rect.height() * 0.26);
            themes::draw(&p, deco, at, rect.height() * (0.13 + 0.05 * k), i as f32, accent.gamma_multiply(0.2 + 0.4 * k), BG1());
        }
    }
}

pub(super) fn effect(ui: &egui::Ui, rect: Rect, card: &Card, look: &Look) {
    let Some(deco) = deco_of(word(card, look, |s| &s.effect)) else { return };
    let (main, accent) = tones(card, look);
    let o = DecoOpts { time: look.turn(), animate: look.moving, density: 2.0, strength: 0.6 };
    themes::scatter_of(&ui.painter_at(rect), rect, &[deco], [main, accent, WHITE()], BG0(), &o, 5);
    look.keep_moving(ui.ctx());
}

pub(super) struct Paper {
    pub top: Color32,
    pub middle: Color32,
    pub bottom: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub line: Color32,
}

pub(super) fn paper(card: &Card, look: &Look) -> Paper {
    let (main, accent) = tones(card, look);
    let back = colour(card.style.back.as_ref()).filter(|_| look.styles);
    let night = Color32::from_rgb(22, 20, 30);
    let (top, bottom) = match word(card, look, |s| &s.theme) {
        "night" => (night, night),
        "day" => (Color32::from_rgb(247, 245, 250), Color32::from_rgb(238, 235, 244)),
        "fade" => (night.lerp_to_gamma(main, 0.55), night.lerp_to_gamma(accent, 0.55)),
        "glass" => (BG3().gamma_multiply(0.55), BG1().gamma_multiply(0.55)),
        _ => (back.unwrap_or(BG2()), back.unwrap_or(BG2())),
    };
    let middle = if top.a() < 255 { BG1() } else { top.lerp_to_gamma(bottom, 0.5) };
    let text = if light(middle) > 0.35 { Color32::from_rgb(32, 27, 42) } else { theme::text_on_dark() };
    Paper { top, middle, bottom, text, dim: text.lerp_to_gamma(middle, 0.35), line: text.gamma_multiply(0.14) }
}

pub(super) fn banner(ui: &egui::Ui, pics: &mut Pictures, person: &Person, rect: Rect, round: CornerRadius, look: &Look) {
    if let Some(picture) = pics.get(person.banner.as_ref().filter(|_| look.pictures), Size::Wide) {
        paint_picture(ui, picture, look, rect, round);
        return;
    }
    let (main, accent) = tones(&person.card, look);
    let p = ui.painter_at(rect);
    p.rect_filled(rect, round, main);
    if accent != main {
        theme::hgradient(&p, rect.shrink2(Vec2::new(f32::from(round.nw), 0.0)), &[main, accent]);
        p.rect_filled(Rect::from_min_max(Pos2::new(rect.right() - f32::from(round.ne) * 2.0, rect.top()), rect.max), round, accent);
    }
}

fn badge_about(word: &str) -> (Color32, &'static str, String) {
    let nice = || word.replace('-', " ");
    match word {
        "owner" => (Color32::from_rgb(255, 170, 60), "★", "Made MimiClip".into()),
        "admin" | "moderator" | "mod" | "staff" => (Color32::from_rgb(90, 170, 255), "✔", "MimiClip team".into()),
        "first" => (Color32::from_rgb(255, 120, 190), "♥", "One of the first 100 people here".into()),
        _ => (Color32::from_rgb(150, 130, 240), "✦", nice()),
    }
}

pub(super) fn all_badges(ui: &mut egui::Ui, card: &Card) {
    ui.spacing_mut().item_spacing.x = 5.0;
    let given = if card.style.badges == Some(false) { &[][..] } else { &card.badges[..card.badges.len().min(8)] };
    let own: Vec<_> = badges::chosen(card).collect();
    for b in own.into_iter().rev() {
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
        badges::pin(ui.painter(), r.center(), 10.5, b);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, b.name));
        resp.on_hover_text(b.name);
    }
    for b in given.iter().rev() {
        let (col, sign, about) = badge_about(b);
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 10.5, col);
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, sign, font_bold(12.0), Color32::from_rgb(20, 16, 28));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &about));
        resp.on_hover_text(about);
    }
}

pub(super) fn dot_text(ui: &mut egui::Ui, card: &Card) {
    let status = card.status();
    let text = if status.is_empty() { card.presence().label().to_string() } else { status };
    ui.add(egui::Label::new(RichText::new(text).font(font(12.0)).color(DIM())).truncate());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_can_always_be_read() {
        for back in [Color32::BLACK, Color32::WHITE, Color32::from_rgb(120, 120, 120), Color32::from_rgb(255, 0, 170)] {
            for ink in [Color32::BLACK, Color32::WHITE, Color32::from_rgb(128, 128, 128), Color32::from_rgb(20, 20, 60)] {
                assert!(contrast(legible(ink, back), back) >= 2.9, "{ink:?} on {back:?}");
            }
        }
        let pink = Color32::from_rgb(255, 150, 200);
        assert_eq!(legible(pink, Color32::BLACK), pink, "fine colours stay as they are");
    }

    #[test]
    fn letters_that_belong_together_stay_together() {
        assert_eq!(pieces("ab"), ["a", "b"]);
        assert_eq!(pieces("a\u{1F469}\u{200D}\u{1F680}b"), ["a", "\u{1F469}\u{200D}\u{1F680}", "b"]);
        assert_eq!(pieces("e\u{301}x"), ["e\u{301}", "x"]);
    }

    #[test]
    fn every_choice_can_be_drawn() {
        for (w, _) in social::EFFECTS.iter().skip(1) {
            assert!(deco_of(w).is_some(), "{w}");
        }
        let drawn = ["ring", "double", "dashes", "rainbow", "ears", "crown", "halo", "bow", "orbit"];
        for (w, _) in social::FRAMES.iter().skip(1) {
            assert!(drawn.contains(w) || deco_of(w).is_some(), "{w}");
        }
        for (w, _) in social::PLATES.iter().skip(1) {
            assert!(["fade", "solid", "stripes"].contains(w) || deco_of(w).is_some(), "{w}");
        }
        let word = |w: &str| w.len() <= 24 && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let lists: [&[social::Choice]; 6] =
            [&social::FRAMES, &social::EFFECTS, &social::PLATES, &social::FONTS, &social::LETTERINGS, &social::CARDS];
        assert!(lists.iter().all(|l| l[0].0.is_empty() && l.iter().skip(1).all(|(w, _)| word(w))), "the server takes these words");
    }
}
