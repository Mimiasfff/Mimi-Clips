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

pub const R_LG: u8 = 14;
pub const R_MD: u8 = 10;
pub const R_SM: u8 = 7;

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
    fonts.families.insert(FontFamily::Monospace, with("jbm"));
    ctx.set_fonts(fonts);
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
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_width = 160.0;
        s.spacing.combo_width = 180.0;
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
        w.inactive.weak_bg_fill = BG3();
        w.inactive.bg_stroke = Stroke::NONE;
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
        .inner_margin(egui::Margin::same(16))
}

pub fn primary_button(ui: &mut egui::Ui, text: &str, color: Color32, enabled: bool) -> egui::Response {
    let txt = egui::RichText::new(text).font(font_bold(14.0)).color(if enabled { BG0() } else { DIM() });
    let b = egui::Button::new(txt)
        .fill(if enabled { color } else { BG3() })
        .corner_radius(CornerRadius::same(R_MD))
        .min_size(Vec2::new(0.0, 38.0));
    ui.add_enabled(enabled, b)
}

pub fn ghost_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let b = egui::Button::new(egui::RichText::new(text).font(font_semi(13.0)))
        .fill(BG2())
        .stroke(Stroke::new(1.0, LINE()))
        .corner_radius(CornerRadius::same(R_SM));
    ui.add(b)
}

pub fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::new().fill(bg).corner_radius(CornerRadius::same(255)).inner_margin(egui::Margin::symmetric(9, 3)).show(ui, |ui| {
        ui.label(egui::RichText::new(text).font(font_semi(11.5)).color(fg));
    });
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
    let r = ui.label(egui::RichText::new(text).font(font_bold(15.0)).color(if lit { BLUE() } else { WHITE() }));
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
