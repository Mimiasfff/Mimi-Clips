use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Mesh, Pos2, Rect, Stroke, StrokeKind, TextStyle, Vec2,
    epaint::Vertex,
};
use std::sync::Arc;

pub use crate::themes::{current_theme, palette};

macro_rules! colour_fns {
    ($($name:ident => $field:ident),* $(,)?) => {$(
        #[allow(non_snake_case)]
        #[inline]
        pub fn $name() -> Color32 { palette().$field }
    )*};
}
colour_fns!(
    BLUE => accent, PINK => accent2, WHITE => hi,
    BG0 => bg0, BG1 => bg1, BG2 => bg2, BG3 => bg3, LINE => line,
    TEXT => text, DIM => dim, FAINT => faint, RED => red, GREEN => green,
);

pub const R_LG: u8 = 16;
pub const R_MD: u8 = 11;
pub const R_SM: u8 = 8;
pub const GAP: f32 = 16.0;
pub const TALL: f32 = 40.0;
pub const GRID: Vec2 = Vec2::new(20.0, 12.0);
pub const EDGE: f32 = 28.0;
const BAR: f32 = 16.0;

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn semi() -> FontFamily {
    FontFamily::Name("semi".into())
}
pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn font_semi(size: f32) -> FontId {
    FontId::new(size, semi())
}
pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, bold())
}
pub fn slim(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("slim".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let add = |f: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "inter", include_bytes!("../assets/fonts/Inter-Regular.ttf"));
    add(&mut fonts, "inter-semi", include_bytes!("../assets/fonts/Inter-SemiBold.ttf"));
    add(&mut fonts, "inter-bold", include_bytes!("../assets/fonts/Inter-Bold.ttf"));
    add(&mut fonts, "jbm", include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf"));

    let fallback: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let with = |first: &str| {
        let mut v = vec![first.to_string()];
        v.extend(fallback.iter().cloned());
        v
    };
    fonts.families.insert(FontFamily::Proportional, with("inter"));
    fonts.families.insert(semi(), with("inter-semi"));
    fonts.families.insert(bold(), with("inter-bold"));
    fonts.families.insert(FontFamily::Name("slim".into()), with("Ubuntu-Light"));
    fonts.families.insert(FontFamily::Monospace, with("jbm"));
    ctx.set_fonts(fonts);
    crate::fonts::install(ctx);
    apply_style(ctx);
}

pub fn apply_style(ctx: &egui::Context) {
    let pal = palette();
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.text_styles = [
            (TextStyle::Heading, font_bold(22.0)),
            (TextStyle::Body, font(14.0)),
            (TextStyle::Button, font_semi(13.5)),
            (TextStyle::Small, font(12.0)),
            (TextStyle::Monospace, mono(13.0)),
        ]
        .into();
        s.spacing.item_spacing = Vec2::new(10.0, 10.0);
        s.spacing.button_padding = Vec2::new(14.0, 8.0);
        s.spacing.interact_size.y = 34.0;
        s.spacing.menu_margin = egui::Margin::same(8);
        s.spacing.slider_width = 180.0;
        s.spacing.combo_width = 190.0;
        s.spacing.icon_spacing = 8.0;

        let v = &mut s.visuals;
        v.dark_mode = true;
        v.panel_fill = BG0();
        v.window_fill = BG1();
        v.extreme_bg_color = BG1();
        v.text_edit_bg_color = Some(BG2());
        v.faint_bg_color = BG2();
        v.override_text_color = Some(TEXT());
        v.hyperlink_color = BLUE();
        v.selection.bg_fill = BLUE().gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, BLUE());
        v.window_corner_radius = CornerRadius::same(R_LG);
        v.menu_corner_radius = CornerRadius::same(R_MD);
        v.window_stroke = Stroke::new(1.0, LINE());
        v.popup_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) };
        v.window_shadow = v.popup_shadow;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;

        let w = &mut v.widgets;
        let r = CornerRadius::same(R_SM);
        w.noninteractive.bg_fill = BG2();
        w.noninteractive.weak_bg_fill = BG2();
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE());
        w.noninteractive.fg_stroke = Stroke::new(1.0, DIM());
        w.noninteractive.corner_radius = r;
        w.inactive.bg_fill = BG3().lerp_to_gamma(DIM(), 0.3);
        w.inactive.weak_bg_fill = BG2();
        w.inactive.bg_stroke = Stroke::new(1.0, LINE());
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT());
        w.inactive.corner_radius = r;
        w.hovered.bg_fill = pal.hover;
        w.hovered.weak_bg_fill = pal.hover;
        w.hovered.bg_stroke = Stroke::new(1.0, BLUE().gamma_multiply(0.6));
        w.hovered.fg_stroke = Stroke::new(1.5, WHITE());
        w.hovered.corner_radius = r;
        w.active.bg_fill = pal.active;
        w.active.weak_bg_fill = pal.active;
        w.active.bg_stroke = Stroke::new(1.0, PINK());
        w.active.fg_stroke = Stroke::new(1.5, WHITE());
        w.active.corner_radius = r;
        w.open = w.active;
    });
}

pub fn ribbon_bands(p: &egui::Painter, rect: Rect, rounding: CornerRadius) {
    let cols = current_theme().ribbon;
    let n = cols.len();
    let h = rect.height() / n as f32;
    for (i, c) in cols.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(rect.left(), rect.top() + h * i as f32), Vec2::new(rect.width(), h));
        let mut cr = CornerRadius::ZERO;
        if i == 0 {
            cr.nw = rounding.nw;
            cr.ne = rounding.ne;
        }
        if i == n - 1 {
            cr.sw = rounding.sw;
            cr.se = rounding.se;
        }
        p.rect_filled(r, cr, *c);
    }
}

pub fn ribbon_bar(p: &egui::Painter, rect: Rect) {
    let cols = current_theme().ribbon;
    let h = rect.height() / cols.len() as f32;
    for (i, c) in cols.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(rect.left(), rect.top() + h * i as f32), Vec2::new(rect.width(), h + 0.5));
        p.rect_filled(r, 0.0, *c);
    }
}

pub fn hgradient(p: &egui::Painter, rect: Rect, stops: &[Color32]) {
    if stops.len() < 2 {
        return;
    }
    let mut mesh = Mesh::default();
    let n = stops.len() - 1;
    for (i, c) in stops.iter().enumerate() {
        let x = rect.left() + rect.width() * i as f32 / n as f32;
        mesh.vertices.push(Vertex { pos: Pos2::new(x, rect.top()), uv: egui::epaint::WHITE_UV, color: *c });
        mesh.vertices.push(Vertex { pos: Pos2::new(x, rect.bottom()), uv: egui::epaint::WHITE_UV, color: *c });
    }
    for i in 0..n as u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

pub fn corner_cut(rect: Rect, r: f32, x: f32) -> f32 {
    let side = (r - (x - rect.left()).min(rect.right() - x)).clamp(0.0, r);
    r - (r * r - side * side).max(0.0).sqrt()
}

pub fn round_hgradient(p: &egui::Painter, rect: Rect, r: f32, stops: &[Color32]) {
    if stops.len() < 2 || !rect.is_positive() {
        return;
    }
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let n = (stops.len() - 1) as f32;
    let mut xs: Vec<f32> = (0..stops.len()).map(|i| rect.left() + rect.width() * i as f32 / n).collect();
    for i in 0..=8 {
        let k = r * (1.0 - (i as f32 / 8.0 * std::f32::consts::FRAC_PI_2).cos());
        xs.extend([rect.left() + k, rect.right() - k]);
    }
    xs.sort_by(f32::total_cmp);
    let mut mesh = Mesh::default();
    for (i, x) in xs.iter().enumerate() {
        let at = (x - rect.left()) / rect.width() * n;
        let from = (at as usize).min(stops.len() - 2);
        let color = stops[from].lerp_to_gamma(stops[from + 1], at - from as f32);
        let cut = corner_cut(rect, r, *x);
        for y in [rect.top() + cut, rect.bottom() - cut] {
            mesh.vertices.push(Vertex { pos: Pos2::new(*x, y), uv: egui::epaint::WHITE_UV, color });
        }
        if i > 0 {
            let a = i as u32 * 2 - 2;
            mesh.add_triangle(a, a + 1, a + 2);
            mesh.add_triangle(a + 1, a + 3, a + 2);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

pub fn one_line(p: &egui::Painter, left: Pos2, text: &str, font: FontId, color: Color32, most: f32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(most.max(0.0));
    let g = p.layout_job(job);
    let size = g.size();
    p.galley(left - Vec2::new(0.0, size.y / 2.0), g, color);
    size.x
}

pub fn beside_bar<R>(ui: &mut egui::Ui, show: impl FnOnce(&mut egui::Ui, f32) -> R) -> R {
    let (width, room) = (ui.available_width(), ui.available_rect_before_wrap());
    let mut wide = ui.new_child(egui::UiBuilder::new().max_rect(room.with_max_x(room.right() + BAR)));
    let shown = show(&mut wide, width);
    ui.advance_cursor_after_rect(wide.min_rect().intersect(room));
    shown
}

pub fn page<R>(ui: &mut egui::Ui, area: egui::ScrollArea, show: impl FnOnce(&mut egui::Ui) -> R) -> egui::scroll_area::ScrollAreaOutput<R> {
    beside_bar(ui, |ui, width| {
        area.auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(width);
            show(ui)
        })
    })
}

pub fn dialog<R>(ctx: &egui::Context, id: &str, width: f32, show: impl FnOnce(&mut egui::Ui) -> R) -> egui::ModalResponse<R> {
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::same(20)).corner_radius(CornerRadius::same(R_LG));
    let room = ctx.content_rect().size() - Vec2::splat(70.0);
    egui::Modal::new(egui::Id::unique(id)).frame(frame).show(ctx, |ui| {
        ui.set_width(width.min(room.x));
        ui.set_max_height(room.y);
        egui::ScrollArea::vertical().max_height(room.y).auto_shrink([false, true]).show(ui, show).inner
    })
}

pub fn around_circle(p: &egui::Painter, rect: Rect, colour: Color32) {
    const SIDES: u32 = 96;
    let (middle, r) = (rect.center(), rect.width().min(rect.height()) / 2.0);
    let mut mesh = Mesh::default();
    for i in 0..=SIDES {
        let d = Vec2::angled(i as f32 / SIDES as f32 * std::f32::consts::TAU);
        mesh.colored_vertex(middle + d * r, colour);
        mesh.colored_vertex(middle + d * (r / d.x.abs().max(d.y.abs())), colour);
        if i > 0 {
            let n = i * 2;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

pub fn button_row<R>(ui: &mut egui::Ui, show: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = TALL;
        ui.horizontal(show).inner
    })
    .inner
}

pub fn segments<R>(ui: &mut egui::Ui, show: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let frame = egui::Frame::new().fill(BG2()).stroke(Stroke::new(1.0, LINE())).corner_radius(CornerRadius::same(R_MD)).inner_margin(3);
    frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.spacing_mut().interact_size.y = 28.0;
        ui.spacing_mut().button_padding = Vec2::new(12.0, 4.0);
        ui.horizontal(show).inner
    })
}

#[derive(Clone, Copy)]
struct Look {
    fill: Color32,
    lit: Color32,
    edge: Color32,
    words: Color32,
    round: u8,
    glow: bool,
}

impl Look {
    fn main(color: Color32) -> Self {
        let lit = color.lerp_to_gamma(Color32::WHITE, 0.18);
        Self { fill: color, lit, edge: lit, words: BG0(), round: R_MD, glow: true }
    }

    fn plain() -> Self {
        Self { fill: BG2(), lit: palette().hover, edge: LINE(), words: TEXT(), round: R_SM, glow: false }
    }

    fn quiet() -> Self {
        Self { fill: Color32::TRANSPARENT, lit: BG3(), edge: Color32::TRANSPARENT, words: DIM(), round: R_SM, glow: false }
    }

    fn choice(on: bool) -> Self {
        if on { Self { glow: false, ..Self::main(WHITE()) } } else { Self::plain() }
    }

    fn off(self) -> Self {
        Self { fill: BG2(), lit: BG2(), edge: LINE(), words: FAINT(), glow: false, ..self }
    }
}

fn dressed(ui: &mut egui::Ui, text: egui::RichText, look: Look, least: Vec2, enabled: bool) -> egui::Response {
    let look = if enabled { look } else { look.off() };
    let under = ui.painter().add(egui::Shape::Noop);
    let round = CornerRadius::same(look.round);
    let text = (egui::Atom::grow(), text.color(look.words), egui::Atom::grow());
    let button = egui::Button::new(text).gap(0.0).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).min_size(least);
    let r = ui.add_enabled(enabled, button.corner_radius(round));
    if !ui.is_rect_visible(r.rect) {
        return r;
    }
    let lit = ui.ctx().animate_bool_responsive(r.id.with("lit"), enabled && r.hovered());
    let mut fill = look.fill.lerp_to_gamma(look.lit, lit);
    if r.is_pointer_button_down_on() {
        fill = fill.lerp_to_gamma(BG0(), 0.2);
    }
    let edge = if r.has_focus() {
        Stroke::new(1.5, WHITE())
    } else {
        Stroke::new(1.0, look.edge.lerp_to_gamma(if look.glow { look.edge } else { BLUE() }, lit * 0.6))
    };
    let body = egui::epaint::RectShape::new(r.rect, round, fill, edge, StrokeKind::Inside);
    let mut shapes = vec![];
    if look.glow && lit > 0.0 {
        let glow = egui::epaint::RectShape::filled(r.rect.expand(2.0), round, look.fill.gamma_multiply(0.4 * lit));
        shapes.push(glow.with_blur_width(14.0).into());
    }
    shapes.push(body.into());
    ui.painter().set(under, egui::Shape::Vec(shapes));
    r
}

pub fn choice(ui: &mut egui::Ui, text: &str, on: bool) -> egui::Response {
    let look = Look { round: 255, ..Look::choice(on) };
    let r = dressed(ui, egui::RichText::new(text).font(font_semi(13.0)), look, Vec2::ZERO, true);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    r
}

pub fn tab(ui: &mut egui::Ui, width: f32, text: &str, on: bool) -> egui::Response {
    let look = Look { round: R_MD, ..Look::choice(on) };
    let r = dressed(ui, egui::RichText::new(text).font(font_bold(14.0)), look, Vec2::new(width, TALL), true);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    r
}

pub fn chip(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    dressed(ui, egui::RichText::new(text).font(font_semi(13.0)), Look { round: 255, ..Look::main(color) }, Vec2::ZERO, true)
}

pub fn vgradient(p: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    mesh.vertices.push(Vertex { pos: rect.left_top(), uv, color: top });
    mesh.vertices.push(Vertex { pos: rect.right_top(), uv, color: top });
    mesh.vertices.push(Vertex { pos: rect.left_bottom(), uv, color: bottom });
    mesh.vertices.push(Vertex { pos: rect.right_bottom(), uv, color: bottom });
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    p.add(egui::Shape::mesh(mesh));
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG1())
        .stroke(Stroke::new(1.0, LINE()))
        .corner_radius(CornerRadius::same(R_LG))
        .inner_margin(egui::Margin::same(20))
}

pub fn primary_button(ui: &mut egui::Ui, text: &str, color: Color32, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 20.0;
        dressed(ui, egui::RichText::new(text).font(font_bold(14.0)), Look::main(color), Vec2::new(0.0, TALL), enabled)
    })
    .inner
}

pub fn wide_button(ui: &mut egui::Ui, text: &str, color: Color32, enabled: bool) -> egui::Response {
    let least = Vec2::new(ui.available_width(), TALL);
    dressed(ui, egui::RichText::new(text).font(font_bold(14.0)), Look::main(color), least, enabled)
}

pub fn wide_ghost(ui: &mut egui::Ui, text: &str) -> egui::Response {
    wide_ghost_if(ui, true, text)
}

pub fn wide_ghost_if(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    let least = Vec2::new(ui.available_width(), 0.0);
    dressed(ui, egui::RichText::new(text).font(font_semi(13.0)), Look::plain(), least, enabled)
}

pub fn quiet_button(ui: &mut egui::Ui, text: egui::RichText) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(10.0, 4.0);
        ui.spacing_mut().interact_size.y = 28.0;
        dressed(ui, text, Look::quiet(), Vec2::splat(28.0), true)
    })
    .inner
}

pub fn face_button(ui: &mut egui::Ui, face: &str) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 6.0;
        dressed(ui, egui::RichText::new(face).size(17.0), Look::plain(), Vec2::splat(34.0), true)
    })
    .inner
}

pub fn ghost_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ghost_button_if(ui, true, text)
}

pub fn ghost_button_if(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    dressed(ui, egui::RichText::new(text).font(font_semi(13.0)), Look::plain(), Vec2::ZERO, enabled)
}

pub fn tinted_button(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    dressed(ui, egui::RichText::new(text).font(font_semi(13.0)), Look { words: color, ..Look::plain() }, Vec2::ZERO, true)
}

pub fn mini_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    mini_button_if(ui, true, text)
}

pub fn mini_button_if(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    mini(ui, text, Look::plain(), enabled)
}

pub fn mini_main(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    mini(ui, text, Look { round: R_SM, ..Look::main(color) }, true)
}

fn mini(ui: &mut egui::Ui, text: &str, look: Look, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(10.0, 4.0);
        ui.spacing_mut().interact_size.y = 28.0;
        dressed(ui, egui::RichText::new(text).font(font_semi(12.5)), look, Vec2::ZERO, enabled)
    })
    .inner
}

pub fn menu(ui: &mut egui::Ui, text: &str, name: &str, show: impl FnOnce(&mut egui::Ui)) {
    let r = ghost_button(ui, text);
    named(&r, name);
    egui::Popup::menu(&r).show(show);
}

pub fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    let words = ui.painter().layout(text.into(), font_semi(11.5), fg, (ui.available_width() - 18.0).max(40.0));
    let (rect, resp) = ui.allocate_exact_size(words.size() + Vec2::new(18.0, 6.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(255), bg);
    ui.painter().galley(rect.min + Vec2::new(9.0, 3.0), words, fg);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

#[derive(Clone)]
struct Found {
    card: &'static str,
    until: f64,
    fresh: bool,
}

fn found_id() -> egui::Id {
    egui::Id::unique("found-card")
}

pub fn find_card(ctx: &egui::Context, card: &'static str) {
    let until = ctx.input(|i| i.time) + 2.0;
    ctx.data_mut(|d| d.insert_temp(found_id(), Found { card, until, fresh: true }));
    ctx.request_repaint_after(std::time::Duration::from_millis(2100));
}

pub fn just_found(ui: &egui::Ui, card: &str) -> (bool, bool) {
    let now = ui.input(|i| i.time);
    ui.data_mut(|d| {
        let Some(mut f) = d.get_temp::<Found>(found_id()).filter(|f| f.card == card && now < f.until) else { return (false, false) };
        let fresh = std::mem::take(&mut f.fresh);
        if fresh {
            d.insert_temp(found_id(), f);
        }
        (true, fresh)
    })
}

pub fn card_title(ui: &mut egui::Ui, text: &str) {
    let (lit, fresh) = just_found(ui, text);
    let r = ui.label(egui::RichText::new(text).font(font_bold(16.0)).color(if lit { BLUE() } else { WHITE() }));
    if fresh {
        ui.scroll_to_rect(r.rect.expand(17.0), Some(egui::Align::TOP));
    }
}

pub struct Switch<'a> {
    on: &'a mut bool,
    text: egui::WidgetText,
}

impl<'a> Switch<'a> {
    const TRACK: Vec2 = Vec2::new(34.0, 18.0);

    pub fn new(on: &'a mut bool, text: impl Into<egui::WidgetText>) -> Self {
        Self { on, text: text.into() }
    }
}

impl egui::Widget for Switch<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let gap = if self.text.is_empty() { 0.0 } else { 10.0 };
        let room = (ui.available_width() - Self::TRACK.x - gap).max(0.0);
        let name = self.text.text().to_string();
        let words = self.text.into_galley(ui, None, room, TextStyle::Body);
        let size = Vec2::new(Self::TRACK.x + gap + words.size().x, words.size().y.max(26.0));
        let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
        if resp.clicked() {
            *self.on = !*self.on;
            resp.mark_changed();
        }
        let (on, enabled) = (*self.on, ui.is_enabled());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, enabled, on, &name));
        if ui.is_rect_visible(rect) {
            let how = ui.ctx().animate_bool_responsive(resp.id, on);
            let track = Rect::from_center_size(rect.left_center() + Vec2::new(Self::TRACK.x / 2.0, 0.0), Self::TRACK);
            let p = ui.painter();
            let lit = resp.hovered() || resp.has_focus();
            p.rect_filled(track, CornerRadius::same(255), BG3().lerp_to_gamma(BLUE(), how));
            let edge = if lit { WHITE() } else { DIM().gamma_multiply(0.7).lerp_to_gamma(BLUE(), how) };
            stroke_rect(p, track, 9, Stroke::new(1.0, edge));
            let x = egui::lerp(track.left() + 9.0..=track.right() - 9.0, how);
            p.circle_filled(Pos2::new(x, track.center().y), 5.5, DIM().lerp_to_gamma(BG0(), how));
            p.galley(Pos2::new(track.right() + gap, rect.center().y - words.size().y / 2.0), words, TEXT());
        }
        resp
    }
}

pub fn switch(ui: &mut egui::Ui, on: &mut bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(Switch::new(on, text))
}

pub fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text.to_uppercase()).font(font_bold(11.0)).color(DIM()).extra_letter_spacing(1.2));
}

pub fn field_row(ui: &mut egui::Ui, label: &str, field: egui::TextEdit<'_>) -> egui::Response {
    let name = ui.label(label).id;
    let r = ui.add(field).labelled_by(name);
    ui.end_row();
    r
}

pub fn named(resp: &egui::Response, name: &str) {
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
}

pub fn stroke_rect(p: &egui::Painter, rect: Rect, r: u8, stroke: Stroke) {
    p.rect_stroke(rect, CornerRadius::same(r), stroke, StrokeKind::Inside);
}

pub fn track_color(kind: crate::config::TrackKind) -> Color32 {
    match kind {
        crate::config::TrackKind::Game => BLUE(),
        crate::config::TrackKind::Chat => PINK(),
        crate::config::TrackKind::Mic => WHITE(),
        crate::config::TrackKind::Music => palette().music,
    }
}
