use super::*;
use crate::themes::skin::{self, COLOURS};
use egui::{Key, PopupCloseBehavior, Sense, WidgetInfo};

const WIDE: f32 = 236.0;
const STEP: f32 = 0.02;
const HERE: [&str; 9] = ["--background", "--panel", "--text", "--text-dim", "--accent", "--accent-2", "--red", "--green", "--music"];

#[derive(Clone)]
struct Held {
    of: Color32,
    place: [f32; 3],
}

fn shaded(p: &egui::Painter, rect: Rect, steps: usize, colour: impl Fn(f32, f32) -> Color32) {
    round_shaded(p, rect, f32::from(corner(R_SM).nw), steps, colour);
}

fn checkers(p: &egui::Painter, rect: Rect) {
    const SIDE: f32 = 6.0;
    let p = p.with_clip_rect(p.clip_rect().intersect(rect));
    p.rect_filled(rect, corner(R_SM), Color32::from_gray(150));
    let (cols, rows) = ((rect.width() / SIDE).ceil() as i32, (rect.height() / SIDE).ceil() as i32);
    for (x, y) in (0..cols).flat_map(|x| (0..rows).map(move |y| (x, y))).filter(|(x, y)| (x + y) % 2 == 0) {
        let at = rect.min + Vec2::new(x as f32, y as f32) * SIDE;
        p.rect_filled(Rect::from_min_size(at, Vec2::splat(SIDE)).intersect(rect.shrink(1.0)), 0.0, Color32::from_gray(90));
    }
}

fn swatch(p: &egui::Painter, rect: Rect, colour: Color32, edge: Stroke) {
    if colour.a() < 255 {
        checkers(p, rect);
    }
    p.rect(rect, corner(R_SM), colour, edge, StrokeKind::Inside);
}

fn slide(ui: &mut egui::Ui, size: Vec2, at: Vec2, name: &str) -> (egui::Response, Vec2) {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Slider, true, name));
    let inside = |v: Vec2| v.clamp(Vec2::ZERO, Vec2::splat(1.0));
    if let Some(p) = r.interact_pointer_pos() {
        return (r, inside((p - rect.min) / rect.size()));
    }
    if !r.has_focus() {
        return (r, at);
    }
    let arrows = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, arrows));
    let by = ui.input(|i| {
        let n = |k| i.num_presses(k) as f32;
        Vec2::new(n(Key::ArrowRight) - n(Key::ArrowLeft), n(Key::ArrowDown) - n(Key::ArrowUp))
    });
    (r, inside(at + by * STEP))
}

fn knob(p: &egui::Painter, r: &egui::Response, at: Vec2, fill: Color32) {
    let round = 7.0;
    let room = r.rect.shrink(if r.rect.height() < 30.0 { r.rect.height() / 2.0 } else { 0.0 });
    let middle = Pos2::new(egui::lerp(room.x_range(), at.x), egui::lerp(room.y_range(), at.y));
    if r.has_focus() {
        p.circle_stroke(middle, round + 3.0, Stroke::new(1.5, WHITE()));
    }
    p.circle(middle, round + 1.0, Color32::from_black_alpha(130), Stroke::NONE);
    p.circle(middle, round, fill, Stroke::new(2.0, Color32::WHITE));
}

fn with_alpha(c: Color32, a: u8) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn window(ui: &mut egui::Ui, id: egui::Id, now: &mut Color32, clear: bool) {
    let mut held = ui
        .data(|d| d.get_temp::<Held>(id))
        .filter(|h| colour::alike(h.of, *now))
        .unwrap_or_else(|| Held { of: *now, place: colour::to_hsv(*now) });
    ui.spacing_mut().item_spacing = Vec2::splat(9.0);
    ui.spacing_mut().button_padding = Vec2::new(12.0, 8.0);
    ui.set_width(WIDE);
    let ([h, s, v], alpha) = (held.place, now.to_srgba_unmultiplied()[3]);

    let (square, to) = slide(ui, Vec2::new(WIDE, 140.0), Vec2::new(s, 1.0 - v), "How strong and how bright");
    let (s, v) = (to.x, 1.0 - to.y);
    let p = ui.painter();
    shaded(p, square.rect, 1, |_, _| colour::hsv([h, 1.0, 1.0]));
    shaded(p, square.rect, 1, |x, _| Color32::from_white_alpha(((1.0 - x) * 255.0).round() as u8));
    shaded(p, square.rect, 1, |_, y| Color32::from_black_alpha((y * 255.0).round() as u8));

    let bar = Vec2::new(WIDE, 16.0);
    let (hue, to) = slide(ui, bar, Vec2::new(h, 0.5), "Which colour");
    let h = to.x;
    shaded(ui.painter(), hue.rect, 6, |x, _| colour::hsv([x, 1.0, 1.0]));
    knob(ui.painter(), &hue, Vec2::new(h, 0.5), colour::hsv([h, 1.0, 1.0]));
    let full = colour::hsv([h, s, v]);
    knob(ui.painter(), &square, Vec2::new(s, 1.0 - v), full);

    let mut alpha = alpha;
    if clear {
        let (through, to) = slide(ui, bar, Vec2::new(f32::from(alpha) / 255.0, 0.5), "How see-through");
        alpha = (to.x * 255.0).round() as u8;
        checkers(ui.painter(), through.rect);
        shaded(ui.painter(), through.rect, 1, |x, _| with_alpha(full, (x * 255.0).round() as u8));
        knob(ui.painter(), &through, Vec2::new(to.x, 0.5), full);
    }
    if [h, s, v] != held.place || alpha != now.to_srgba_unmultiplied()[3] {
        *now = with_alpha(full, alpha);
        held = Held { of: *now, place: [h, s, v] };
    }

    ui.horizontal(|ui| {
        colour_field(ui, now, "Colour code", clear, WIDE - 24.0);
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let mut pal = palette();
        for known in COLOURS.iter().filter(|c| HERE.contains(&c.name)) {
            let Some(field) = known.colour else { continue };
            let tint = *field(&mut pal);
            let (rect, r) = ui.allocate_exact_size(Vec2::new(21.0, 21.0), Sense::click());
            let name = format!("{} of this theme", skin::short(known.what));
            r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
            let lit = r.hovered() || r.has_focus();
            swatch(ui.painter(), rect, tint, Stroke::new(1.0, if lit { WHITE() } else { LINE() }));
            if r.on_hover_text(name).clicked() {
                *now = tint;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, held));
}

pub fn colour_button(ui: &mut egui::Ui, now: &mut Color32, name: &str, clear: bool) -> egui::Response {
    let (rect, mut r) = ui.allocate_exact_size(Vec2::new(36.0, 24.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::ColorWell, ui.is_enabled(), name));
    if ui.is_rect_visible(rect) {
        let lit = r.hovered() || r.has_focus();
        swatch(ui.painter(), rect, *now, Stroke::new(if lit { 1.5 } else { 1.0 }, if lit { WHITE() } else { LINE() }));
    }
    let id = r.id.with("picker");
    #[cfg(debug_assertions)]
    if ui.data(|d| d.get_temp::<String>(egui::Id::unique("open-picker"))).is_some_and(|wanted| wanted == name) {
        ui.data_mut(|d| d.remove_temp::<String>(egui::Id::unique("open-picker")));
        egui::Popup::open_id(ui.ctx(), id);
    }
    let mut new = *now;
    let popup = egui::Popup::menu(&r).id(id).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    popup.show(|ui| window(ui, id, &mut new, clear));
    if new != *now {
        *now = new;
        r.mark_changed();
    }
    r
}

pub fn colour_button_rgb(ui: &mut egui::Ui, now: &mut [u8; 3], name: &str) -> egui::Response {
    let mut c = Color32::from_rgb(now[0], now[1], now[2]);
    let r = colour_button(ui, &mut c, name, false);
    *now = [c.r(), c.g(), c.b()];
    r
}

pub fn colour_field(ui: &mut egui::Ui, now: &mut Color32, name: &str, clear: bool, width: f32) -> bool {
    let id = ui.next_auto_id().with("typed");
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| colour::write(*now));
    let known = colour::typed(&text).is_some();
    let field = egui::TextEdit::singleline(&mut text).font(mono(12.5)).char_limit(80).desired_width(width);
    let r = ui.add(field.text_color_opt((!known).then(RED)));
    named_field(&r, name, &text);
    let new = r.changed().then(|| colour::typed(&text)).flatten().map(|c| if clear { c } else { Color32::BLACK.blend(c) });
    if r.lost_focus() {
        ui.data_mut(|d| d.remove_temp::<String>(id));
    } else if r.changed() {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
    r.on_hover_text("A code such as #ff88aa, or a name such as hotpink");
    let changed = new.is_some_and(|c| c != *now);
    *now = new.unwrap_or(*now);
    changed
}
