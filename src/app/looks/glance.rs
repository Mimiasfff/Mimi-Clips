use super::*;
use crate::themes::{DecoOpts, Dress};

pub(in crate::app) fn view(ui: &egui::Ui, view: Rect, skin: &Skin, round: CornerRadius) {
    let scale = (view.width() / 200.0).clamp(0.5, 2.2);
    let pal = &skin.pal;
    let p = ui.painter_at(view);
    let bar =
        |at: Pos2, w: f32, h: f32, col: Color32| p.rect_filled(Rect::from_min_size(at, Vec2::new(w, h) * scale), h * scale / 2.0, col);
    let dress = |part| -> Dress { skin.dress(part, State::Plain).small(0.42 * scale) };
    let own = |n: f32| CornerRadius::same((n * skin.round * scale).round().clamp(0.0, 40.0) as u8);

    p.rect_filled(view, round, pal.bg0);
    theme::Coat::of(dress(Part::Window), Color32::TRANSPARENT, Stroke::NONE, round).paint(&p, view);
    let wide = 40.0 * scale;
    let side = Rect::from_min_size(view.min, Vec2::new(wide, view.height()));
    theme::Coat::of(dress(Part::Sidebar), pal.bg1, Stroke::NONE, CornerRadius { ne: 0, se: 0, ..round }).paint(&p, side);
    let face = Pos2::new(side.center().x, side.top() + 24.0 * scale);
    if skin.ears {
        for s in [-1.0f32, 1.0] {
            let ear = [Vec2::new(s * 6.5, -2.0), Vec2::new(s * 6.0, -11.0), Vec2::new(s, -6.0)].map(|v| face + v * scale).to_vec();
            p.add(egui::Shape::convex_polygon(ear, pal.accent, Stroke::NONE));
        }
    }
    p.circle_filled(face, 7.0 * scale, pal.accent);
    p.circle_filled(face, 3.5 * scale, pal.bg1);
    for i in 0..4 {
        let at = side.min + Vec2::new(9.0, 42.0 + i as f32 * 14.0) * scale;
        if at.y + 6.0 < view.bottom() {
            bar(at, 22.0, 5.0, if i == 0 { pal.accent2 } else { pal.faint });
        }
    }

    let main = Rect::from_min_max(Pos2::new(side.right(), view.top()), view.max);
    let art = ui.painter_at(main);
    let o = DecoOpts { time: 0.0, animate: false, density: 1.0, strength: 0.5 };
    themes::header_art(&art, main, &skin.deco, &skin.ribbon, pal, &o);
    let marks: Vec<_> = skin.deco.iter().filter(|d| !d.is_scene()).collect();
    for (i, d) in marks.iter().cycle().take(if marks.is_empty() { 0 } else { 3 }).enumerate() {
        let at = main.left_top() + Vec2::new(main.width() * (0.44 + i as f32 * 0.19), (40.0 - (i % 2) as f32 * 13.0) * scale);
        let col = if i % 2 == 0 { pal.accent } else { pal.accent2 };
        themes::draw(&art, **d, at, 9.0 * scale, -0.3 + i as f32 * 0.4, col, pal.bg0);
    }
    bar(main.left_top() + Vec2::new(10.0, 15.0) * scale, 38.0, 6.0, pal.text);
    bar(main.left_top() + Vec2::new(10.0, 26.0) * scale, 26.0, 4.0, pal.dim);
    let gap = 8.0 * scale;
    let tile = (main.width() - 20.0 * scale - gap) / 2.0;
    let clip = theme::Coat::of(dress(Part::Clip), pal.bg2, Stroke::new(1.0, pal.line), own(5.0));
    for (i, part) in [Part::Main, Part::Button].into_iter().enumerate() {
        let at = Pos2::new(main.left() + 10.0 * scale + i as f32 * (tile + gap), main.bottom() - 48.0 * scale);
        let card = Rect::from_min_size(at, Vec2::new(tile, 38.0 * scale));
        clip.paint(&p, card);
        let long = tile / scale;
        bar(card.left_top() + Vec2::new(7.0, 9.0) * scale, long * 0.6, 5.0, pal.text);
        let col = if i == 0 { pal.accent } else { pal.accent2 };
        let small = Rect::from_min_size(card.left_top() + Vec2::new(7.0, 23.0) * scale, Vec2::new(long * 0.42, 7.0) * scale);
        let plain = if part == Part::Button { Dress::default() } else { dress(part) };
        theme::Coat::of(Dress { glow: None, ..plain }, col, Stroke::NONE, own(3.5)).paint(&p, small);
    }
}

pub(in crate::app) fn stripe(p: &egui::Painter, rect: Rect, ribbon: &[Color32]) {
    let band = rect.width() / ribbon.len().max(1) as f32;
    for (i, c) in ribbon.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(rect.left() + band * i as f32, rect.top()), Vec2::new(band + 0.5, rect.height()));
        p.rect_filled(r.intersect(rect), 0.0, *c);
    }
}

pub(in crate::app) struct Tile<'a> {
    pub name: &'a str,
    pub text: &'a str,
    pub skin: &'a Skin,
    pub on: bool,
}

impl Tile<'_> {
    pub const WIDTH: f32 = 196.0;
    pub const GAP: f32 = 12.0;

    pub fn show(self, ui: &mut egui::Ui, w: f32) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 164.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, self.on, self.name));
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let p = ui.painter_at(rect.expand(1.0));
        let shown = Rect::from_min_size(rect.min, Vec2::new(w, 108.0));
        p.rect_filled(rect, theme::corner(R_MD), if resp.hovered() { BG3() } else { BG2() });
        view(ui, shown, self.skin, theme::top_corners(R_MD));
        if self.skin.band {
            stripe(&p, Rect::from_min_size(shown.left_bottom(), Vec2::new(w, 4.0)), &self.skin.ribbon);
        }
        let left = rect.left() + 12.0;
        let room = w - if self.on { 52.0 } else { 24.0 };
        theme::one_line(&p, Pos2::new(left, shown.bottom() + 20.0), self.name, font_semi(14.0), TEXT(), room);
        theme::one_line(&p, Pos2::new(left, shown.bottom() + 40.0), self.text, font(11.0), DIM(), w - 24.0);
        let fits = p.layout_no_wrap(self.text.into(), font(11.0), DIM()).size().x <= w - 24.0;
        let edge = match (self.on, resp.hovered() || resp.has_focus()) {
            (true, _) => Stroke::new(2.0, BLUE()),
            (_, true) => Stroke::new(1.0, BLUE()),
            _ => Stroke::new(1.0, LINE()),
        };
        theme::stroke_rect(&p, rect, R_MD, edge);
        if self.on {
            let c = Pos2::new(rect.right() - 18.0, shown.bottom() + 20.0);
            p.circle_filled(c, 9.0, BLUE());
            p.line_segment([c + Vec2::new(-4.0, 0.0), c + Vec2::new(-1.0, 3.0)], Stroke::new(2.0, BG0()));
            p.line_segment([c + Vec2::new(-1.0, 3.0), c + Vec2::new(4.5, -3.5)], Stroke::new(2.0, BG0()));
        }
        if fits { resp } else { resp.on_hover_text(self.text) }
    }
}

pub(in crate::app) struct Small<'a> {
    pub name: &'a str,
    pub skin: &'a Skin,
    pub on: bool,
}

impl Small<'_> {
    pub const WIDTH: f32 = 120.0;

    pub fn show(self, ui: &mut egui::Ui, w: f32) -> egui::Response {
        let art = Vec2::new(w, (w * 0.56).round());
        let (rect, resp) = ui.allocate_exact_size(art + Vec2::new(0.0, 24.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, self.on, self.name));
        if ui.is_rect_visible(rect) {
            let shown = Rect::from_min_size(rect.min, art);
            view(ui, shown, self.skin, theme::corner(R_SM));
            let edge = match (self.on, resp.hovered() || resp.has_focus()) {
                (true, _) => Stroke::new(2.0, BLUE()),
                (_, true) => Stroke::new(1.0, BLUE()),
                _ => Stroke::new(1.0, LINE()),
            };
            theme::stroke_rect(ui.painter(), shown, R_SM, edge);
            let ink = if self.on { TEXT() } else { DIM() };
            theme::one_line(ui.painter(), Pos2::new(rect.left() + 2.0, shown.bottom() + 12.0), self.name, font(12.0), ink, w - 4.0);
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(self.name)
    }
}

pub(in crate::app) fn grid<T>(ui: &mut egui::Ui, list: &[T], least: f32, mut each: impl FnMut(&mut egui::Ui, &T, f32)) {
    let room = ui.available_width() + Tile::GAP;
    let cols = (room / (least + Tile::GAP)).floor().max(1.0);
    let w = (room / cols - Tile::GAP).min(least * 1.5);
    for row in list.chunks(cols as usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = Tile::GAP;
            row.iter().for_each(|t| each(ui, t, w));
        });
        ui.add_space(Tile::GAP - 8.0);
    }
}
