use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Mesh, Pos2, Rect, Stroke, StrokeKind, TextStyle, Vec2,
    epaint::Vertex,
};
use std::sync::Arc;

use crate::themes::skin::Letters;
use crate::themes::{Dress, Glow, Layer, Skin, colour, now};

mod picker;

pub use crate::themes::{Part, State, palette};
pub use picker::{colour_button, colour_button_rgb, colour_field};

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

pub fn corner(n: u8) -> CornerRadius {
    CornerRadius::same(crate::themes::rounded(n))
}

pub fn top_corners(n: u8) -> CornerRadius {
    CornerRadius { sw: 0, se: 0, ..corner(n) }
}

pub fn on_dark() -> Color32 {
    if now().light { Color32::WHITE } else { WHITE() }
}

pub fn text_on_dark() -> Color32 {
    if now().light { Color32::from_gray(238) } else { TEXT() }
}

pub fn playhead() -> Color32 {
    if now().light { PINK() } else { WHITE() }
}

pub fn curtain() -> Color32 {
    if now().light { BG0().gamma_multiply(0.97) } else { Color32::from_black_alpha(246) }
}

pub fn dim_on_dark() -> Color32 {
    if now().light { Color32::from_gray(190) } else { DIM() }
}

pub fn words_on(back: Color32) -> Color32 {
    let clear = |c: Color32| colour::contrast(c, back);
    let first = BG0();
    if back.a() < 128 || clear(first) >= 3.0 {
        return first;
    }
    [first, WHITE(), Color32::WHITE, Color32::BLACK].into_iter().max_by(|a, b| clear(*a).total_cmp(&clear(*b))).unwrap_or(first)
}

pub struct Coat {
    back: Option<Arc<[Layer]>>,
    fill: Color32,
    glow: Option<Glow>,
    pub edge: Stroke,
    pub round: CornerRadius,
    pub ink: Option<Color32>,
}

impl Coat {
    pub fn new(part: Part, state: State, fill: Color32, edge: Stroke, round: u8) -> Self {
        Self::of(now().dress(part, state), fill, edge, corner(round))
    }

    pub fn of(dress: Dress, fill: Color32, edge: Stroke, round: CornerRadius) -> Self {
        let width = dress.line.unwrap_or(if dress.edge.is_some() { edge.width.max(1.0) } else { edge.width });
        Self {
            fill: dress.fill().unwrap_or(fill),
            back: dress.back.filter(|b| !matches!(b[..], [Layer::Fill(_)])),
            glow: dress.glow.flatten(),
            edge: Stroke::new(width, dress.edge.unwrap_or(edge.color)),
            round: dress.round.map_or(round, |r| CornerRadius::same(r.min(255.0) as u8)),
            ink: dress.ink,
        }
    }

    fn backs(&self, rect: Rect, fade: f32, out: &mut Vec<egui::Shape>) {
        match &self.back {
            Some(layers) => out.extend(layers.iter().filter_map(|l| l.shape(rect, self.round, fade))),
            None if self.fill == Color32::TRANSPARENT => {}
            None => out.push(egui::epaint::RectShape::filled(rect, self.round, self.fill.gamma_multiply(fade)).into()),
        }
    }

    fn around(&self, rect: Rect, fade: f32, out: &mut Vec<egui::Shape>) {
        let edge = Stroke::new(self.edge.width, self.edge.color.gamma_multiply(fade));
        if !edge.is_empty() {
            out.push(egui::epaint::RectShape::stroke(rect, self.round, edge, StrokeKind::Inside).into());
        }
    }

    fn below(&self, rect: Rect, fade: f32) -> Vec<egui::Shape> {
        let mut out: Vec<egui::Shape> = self.glow.map(|g| g.shape(rect, self.round, fade)).into_iter().collect();
        self.backs(rect, fade, &mut out);
        out
    }

    pub fn shapes(&self, rect: Rect, fade: f32) -> Vec<egui::Shape> {
        let mut out = self.below(rect, fade);
        self.around(rect, fade, &mut out);
        out
    }

    pub fn paint(&self, p: &egui::Painter, rect: Rect) {
        p.extend(self.shapes(rect, 1.0));
    }

    pub fn under(&self, p: &egui::Painter, rect: Rect) {
        p.extend(self.below(rect, 1.0));
    }

    pub fn over(&self, p: &egui::Painter, rect: Rect) {
        p.rect_stroke(rect, self.round, self.edge, StrokeKind::Inside);
    }

    pub fn top(&self) -> CornerRadius {
        CornerRadius { sw: 0, se: 0, ..self.round }
    }

    pub fn solid(&self) -> Color32 {
        BG0().blend(self.fill)
    }

    pub fn has_picture(&self) -> bool {
        self.back.as_ref().is_some_and(|b| b.iter().any(|l| matches!(l, Layer::Picture { .. })))
    }

    pub fn frame<R>(&self, ui: &mut egui::Ui, frame: egui::Frame, show: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
        let under = ui.painter().add(egui::Shape::Noop);
        let bare = frame.fill(Color32::TRANSPARENT).stroke(Stroke::new(self.edge.width, Color32::TRANSPARENT)).shadow(Default::default());
        let r = bare.show(ui, show);
        let mut shapes = self.shapes(r.response.rect, 1.0);
        if self.glow.is_none() && frame.shadow != Default::default() {
            shapes.insert(0, frame.shadow.as_shape(r.response.rect, self.round).into());
        }
        ui.painter().set(under, egui::Shape::Vec(shapes));
        r
    }
}

pub fn boxed<R>(
    ui: &mut egui::Ui,
    part: Part,
    round: u8,
    frame: egui::Frame,
    show: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    if !now().dresses(part) {
        return frame.corner_radius(corner(round)).show(ui, show);
    }
    Coat::new(part, State::Plain, frame.fill, frame.stroke, round).frame(ui, frame, show)
}

pub fn card<R>(ui: &mut egui::Ui, show: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    boxed(ui, Part::Card, R_LG, card_frame(), show)
}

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

pub static TYPEWRITER: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf");

pub fn install(ctx: &egui::Context) {
    set_letters(ctx, &Letters::default());
    crate::fonts::install(ctx);
    apply_style(ctx);
}

pub fn set_letters(ctx: &egui::Context, own: &Letters) {
    let mut fonts = FontDefinitions::default();
    let add = |f: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut fonts, "inter", include_bytes!("../assets/fonts/Inter-Regular.ttf"));
    add(&mut fonts, "inter-semi", include_bytes!("../assets/fonts/Inter-SemiBold.ttf"));
    add(&mut fonts, "inter-bold", include_bytes!("../assets/fonts/Inter-Bold.ttf"));
    add(&mut fonts, "jbm", TYPEWRITER);

    let fallback: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, letter, first) in [
        (crate::captions::family(), &None, "inter-bold"),
        (FontFamily::Proportional, &own.plain, "inter"),
        (semi(), &own.semi, "inter-semi"),
        (bold(), &own.bold, "inter-bold"),
        (FontFamily::Name("slim".into()), &own.plain, "Ubuntu-Light"),
        (FontFamily::Monospace, &own.code, "jbm"),
    ] {
        let mut names: Vec<String> = Vec::new();
        if let Some(l) = letter {
            fonts.font_data.insert(l.name.clone(), l.data.clone());
            names.push(l.name.clone());
        }
        names.push(first.into());
        names.extend(fallback.iter().cloned());
        fonts.families.insert(family, names);
    }
    ctx.set_fonts(fonts);
}

pub fn apply_style(ctx: &egui::Context) {
    let pal = palette();
    let skin = now();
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

        let menu = skin.dress(Part::Menu, State::Plain);
        let field = |state| skin.dress(Part::Field, state);
        let picked = skin.dress(Part::Picked, State::Plain);
        let v = &mut s.visuals;
        v.dark_mode = !skin.light;
        v.text_options.color_transfer_function = if skin.light {
            egui::epaint::FontColorTransferFunction::LIGHT_MODE_DEFAULT
        } else {
            egui::epaint::FontColorTransferFunction::DARK_MODE_DEFAULT
        };
        v.panel_fill = BG0();
        v.window_fill = menu.fill().map_or(BG1(), |c| BG1().blend(c));
        v.extreme_bg_color = BG1();
        v.text_edit_bg_color = Some(field(State::Plain).fill().unwrap_or(BG2()));
        v.faint_bg_color = BG2();
        v.override_text_color = Some(TEXT());
        v.hyperlink_color = skin.dress(Part::Link, State::Plain).ink.unwrap_or(BLUE());
        v.selection.bg_fill = picked.fill().unwrap_or(BLUE().gamma_multiply(0.35));
        v.selection.stroke = Stroke::new(1.0, picked.edge.unwrap_or(BLUE()));
        v.window_corner_radius = corner(R_LG);
        v.menu_corner_radius = menu.round.map_or(corner(R_MD), |r| CornerRadius::same(r.min(24.0) as u8));
        v.window_stroke = Stroke::new(menu.line.unwrap_or(1.0), menu.edge.unwrap_or(LINE()));
        let deep = if skin.light { 60 } else { 140 };
        v.popup_shadow = match menu.glow {
            Some(Some(g)) => egui::epaint::Shadow {
                offset: [g.shift.x as i8, g.shift.y as i8],
                blur: g.blur as u8,
                spread: g.spread.max(0.0) as u8,
                color: g.colour,
            },
            Some(None) => Default::default(),
            None => egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(deep) },
        };
        v.window_shadow = v.popup_shadow;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;

        let w = &mut v.widgets;
        let r = field(State::Plain).round.map_or(corner(R_SM), |r| CornerRadius::same(r.min(24.0) as u8));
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
        for (one, state) in [(&mut w.inactive, State::Plain), (&mut w.hovered, State::Hot), (&mut w.active, State::On)] {
            let d = field(state);
            one.weak_bg_fill = d.fill().unwrap_or(one.weak_bg_fill);
            one.bg_stroke = Stroke::new(d.line.unwrap_or(one.bg_stroke.width), d.edge.unwrap_or(one.bg_stroke.color));
        }
        if let Some(edge) = skin.only(Part::Field, State::On).and_then(|d| d.edge) {
            v.selection.stroke.color = edge;
        }
        w.open = w.active;
        w.open.weak_bg_fill = BG3();
    });
}

fn stripes(skin: &Skin) -> Vec<Color32> {
    if skin.band && !skin.ribbon.is_empty() { skin.ribbon.clone() } else { vec![skin.pal.accent] }
}

pub fn title_ink() -> Color32 {
    now().dress(Part::Big, State::Plain).ink.unwrap_or(WHITE())
}

pub fn ribbon_bands(p: &egui::Painter, rect: Rect, rounding: CornerRadius) {
    let cols = stripes(&now());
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
    let cols = stripes(&now());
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

fn round_shaded(p: &egui::Painter, rect: Rect, r: f32, steps: usize, colour: impl Fn(f32, f32) -> Color32) {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut xs: Vec<f32> = (0..=steps).map(|i| rect.left() + rect.width() * i as f32 / steps as f32).collect();
    for i in 0..=8 {
        let k = r * (1.0 - (i as f32 / 8.0 * std::f32::consts::FRAC_PI_2).cos());
        xs.extend([rect.left() + k, rect.right() - k]);
    }
    xs.sort_by(f32::total_cmp);
    let mut mesh = Mesh::default();
    for (i, x) in xs.iter().enumerate() {
        let cut = corner_cut(rect, r, *x);
        for y in [rect.top() + cut, rect.bottom() - cut] {
            mesh.colored_vertex(Pos2::new(*x, y), colour((x - rect.left()) / rect.width(), (y - rect.top()) / rect.height()));
        }
        if i > 0 {
            let n = i as u32 * 2;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n + 1, n);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

pub fn round_hgradient(p: &egui::Painter, rect: Rect, r: f32, stops: &[Color32]) {
    if stops.len() < 2 || !rect.is_positive() {
        return;
    }
    let steps = stops.len() - 1;
    round_shaded(p, rect, r, steps, |x, _| {
        let at = x * steps as f32;
        let from = (at as usize).min(steps - 1);
        stops[from].lerp_to_gamma(stops[from + 1], at - from as f32)
    });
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

pub fn click_ends_typing(ui: &egui::Ui) {
    if ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(ui.max_rect()) {
        ui.memory_mut(|m| m.stop_text_input());
    }
}

pub fn modal<R>(ctx: &egui::Context, id: &str, margin: i8, show: impl FnOnce(&mut egui::Ui) -> R) -> egui::ModalResponse<R> {
    let frame =
        egui::Frame::popup(&ctx.global_style()).fill(BG1()).stroke(Stroke::new(1.0, LINE())).inner_margin(egui::Margin::same(margin));
    let modal = egui::Modal::new(egui::Id::unique(id)).frame(egui::Frame::NONE);
    modal.show(ctx, |ui| boxed(ui, Part::Dialog, R_LG, frame, show).inner)
}

pub const AROUND: f32 = 70.0;

pub fn dialog<R>(ctx: &egui::Context, id: &str, width: f32, show: impl FnOnce(&mut egui::Ui) -> R) -> egui::ModalResponse<R> {
    let room = ctx.content_rect().size() - Vec2::splat(AROUND);
    modal(ctx, id, 20, |ui| {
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
    let frame = egui::Frame::new().fill(BG2()).stroke(Stroke::new(1.0, LINE())).corner_radius(corner(R_MD)).inner_margin(3);
    frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(3.0);
        ui.spacing_mut().interact_size.y = 28.0;
        ui.spacing_mut().button_padding = Vec2::new(12.0, 4.0);
        ui.vertical(|ui| ui.horizontal_wrapped(show).inner).inner
    })
}

#[derive(Clone, Copy)]
struct Look {
    part: Part,
    on: bool,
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
        let part = if color == RED() { Part::Danger } else { Part::Main };
        Self { part, on: false, fill: color, lit, edge: lit, words: words_on(color), round: R_MD, glow: true }
    }

    fn plain() -> Self {
        Self { part: Part::Button, on: false, fill: BG2(), lit: palette().hover, edge: LINE(), words: TEXT(), round: R_SM, glow: false }
    }

    fn quiet() -> Self {
        let clear = Color32::TRANSPARENT;
        Self { part: Part::Quiet, on: false, fill: clear, lit: BG3(), edge: clear, words: DIM(), round: R_SM, glow: false }
    }

    fn choice(on: bool) -> Self {
        let look = if on { Self { glow: false, ..Self::main(WHITE()) } } else { Self::plain() };
        Self { part: Part::Tab, on, ..look }
    }

    fn off(self) -> Self {
        Self { fill: BG2(), lit: BG2(), edge: LINE(), words: FAINT(), glow: false, ..self }
    }

    fn coat(self, skin: &Skin, state: State, fill: Color32) -> Coat {
        let dress = skin.dress(self.part, state);
        let coloured = matches!(self.part, Part::Main | Part::Danger) || (self.part == Part::Tab && self.on);
        let edge = if coloured && dress.back.is_some() { Color32::TRANSPARENT } else { self.edge };
        let mut coat = Coat::of(dress, fill, Stroke::new(1.0, edge), corner(self.round));
        if state == State::Hot
            && skin.only(self.part, State::Hot).is_none_or(|d| d.back.is_none())
            && skin.dress(self.part, State::Plain).back.is_some()
        {
            let shine = Layer::Fill(WHITE().gamma_multiply(0.1));
            let under = coat.back.take().map_or_else(|| vec![Layer::Fill(coat.fill)], |b| b.to_vec());
            coat.back = Some(under.into_iter().chain([shine]).collect());
        }
        coat
    }
}

fn in_costume(ui: &mut egui::Ui, text: egui::RichText, look: Look, least: Vec2, enabled: bool, skin: &Skin) -> egui::Response {
    let rest = if !enabled {
        State::Off
    } else if look.on {
        State::On
    } else {
        State::Plain
    };
    let before = ui.ctx().read_response(ui.next_auto_id()).filter(|_| enabled);
    let state = match &before {
        Some(r) if !look.on && r.is_pointer_button_down_on() => State::On,
        Some(r) if !look.on && r.hovered() => State::Hot,
        _ => rest,
    };
    let state = if state == State::On && !look.on && skin.only(look.part, State::On).is_none() { State::Hot } else { state };
    let plain = look.coat(skin, rest, look.fill);
    let there = look.coat(skin, state, if state == State::Hot { look.lit } else { look.fill });
    let under = ui.painter().add(egui::Shape::Noop);
    let text = (egui::Atom::grow(), text.color(there.ink.or(plain.ink).unwrap_or(look.words)), egui::Atom::grow());
    let button = egui::Button::new(text).gap(0.0).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).min_size(least);
    let r = ui.add_enabled(enabled, button.corner_radius(plain.round));
    if !ui.is_rect_visible(r.rect) {
        return r;
    }
    let lit = ui.ctx().animate_bool_responsive(r.id.with("lit"), enabled && r.hovered());
    let hot = look.coat(skin, State::Hot, look.lit);
    let mut shapes: Vec<egui::Shape> = Vec::new();
    let glow = if lit > 0.0 && !look.on { hot.glow.or(plain.glow) } else { plain.glow };
    shapes.extend(glow.map(|g| g.shape(r.rect, plain.round, 1.0)));
    if look.glow && lit > 0.0 && skin.dress(look.part, rest).glow.is_none() {
        let usual = Glow { shift: Vec2::ZERO, blur: 14.0, spread: 2.0, colour: plain.fill.gamma_multiply(0.4) };
        shapes.push(usual.shape(r.rect, plain.round, lit));
    }
    if state == State::On {
        there.backs(r.rect, 1.0, &mut shapes);
    } else {
        plain.backs(r.rect, 1.0, &mut shapes);
        if lit > 0.0 && !look.on {
            hot.backs(r.rect, lit, &mut shapes);
        }
    }
    let mut last = if state == State::On { there } else { plain };
    if r.has_focus() {
        last.edge = Stroke::new(1.5, WHITE());
    } else if lit > 0.0 && !look.on {
        last.edge.color = last.edge.color.lerp_to_gamma(hot.edge.color, lit);
    }
    last.around(r.rect, 1.0, &mut shapes);
    ui.painter().set(under, egui::Shape::Vec(shapes));
    r
}

fn dressed(ui: &mut egui::Ui, text: egui::RichText, look: Look, least: Vec2, enabled: bool) -> egui::Response {
    let look = if enabled { look } else { look.off() };
    let skin = now();
    if skin.dresses(look.part) {
        return in_costume(ui, text, look, least, enabled, &skin);
    }
    let under = ui.painter().add(egui::Shape::Noop);
    let round = corner(look.round);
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

pub fn title_field(ui: &mut egui::Ui, title: &mut String) -> egui::Response {
    ui.add_space(8.0);
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let wide = ui.available_width();
        let field = egui::TextEdit::singleline(title).font(font_bold(20.0)).frame(egui::Frame::NONE).align(egui::Align2::LEFT_CENTER);
        let r = ui.add(field.char_limit(100).hint_text("Give it a name").desired_width(wide));
        named_field(&r, "Name", title);
        r
    })
    .inner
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

fn card_frame() -> egui::Frame {
    egui::Frame::new().fill(BG1()).stroke(Stroke::new(1.0, LINE())).corner_radius(corner(R_LG)).inner_margin(egui::Margin::same(20))
}

fn next_row_if_tight(ui: &mut egui::Ui, text: &str, font: FontId, pad: f32) {
    if ui.layout().main_wrap {
        let wide = ui.painter().layout_no_wrap(text.into(), font, WHITE()).size().x + 2.0 * pad;
        if wide > ui.available_size_before_wrap().x && ui.cursor().left() > ui.max_rect().left() + 1.0 {
            ui.end_row();
        }
    }
}

pub fn primary_button(ui: &mut egui::Ui, text: &str, color: Color32, enabled: bool) -> egui::Response {
    next_row_if_tight(ui, text, font_bold(14.0), 20.0);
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

pub fn tall_button(ui: &mut egui::Ui, text: &str, words: Color32, enabled: bool) -> egui::Response {
    let (look, least) = (Look { words, round: R_MD, ..Look::plain() }, Vec2::new(ui.available_width(), TALL));
    dressed(ui, egui::RichText::new(text).font(font_bold(14.0)), look, least, enabled)
}

pub fn wide_ghost(ui: &mut egui::Ui, text: &str) -> egui::Response {
    wide_ghost_if(ui, true, text)
}

pub fn wide_ghost_if(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    let least = Vec2::new(ui.available_width(), 0.0);
    dressed(ui, egui::RichText::new(text).font(font_semi(13.0)), Look::plain(), least, enabled)
}

pub fn quiet_button(ui: &mut egui::Ui, text: egui::RichText) -> egui::Response {
    word_button(ui, text, DIM())
}

pub fn word_button(ui: &mut egui::Ui, text: egui::RichText, words: Color32) -> egui::Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(10.0, 4.0);
        ui.spacing_mut().interact_size.y = 28.0;
        dressed(ui, text, Look { words, ..Look::quiet() }, Vec2::splat(28.0), true)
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

pub fn main_button(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    dressed(ui, egui::RichText::new(text).font(font_semi(13.0)), Look::main(color), Vec2::ZERO, true)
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
    next_row_if_tight(ui, text, font_semi(12.5), 10.0);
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

pub fn banner(ui: &mut egui::Ui, text: &str, buttons: impl FnOnce(&mut egui::Ui)) {
    let frame = egui::Frame::new().fill(BG1()).stroke(Stroke::new(1.0, LINE())).corner_radius(corner(R_MD));
    frame.inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                buttons(ui);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(text).font(font_semi(13.0))).truncate());
                });
            });
        });
    });
    ui.add_space(12.0);
}

pub fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    let words = ui.painter().layout(text.into(), font_semi(11.5), fg, (ui.available_width() - 18.0).max(40.0));
    let (rect, resp) = ui.allocate_exact_size(words.size() + Vec2::new(18.0, 6.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, corner(255), bg);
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

pub fn light(ui: &egui::Ui, at: Pos2, blinks: bool) {
    let blue = Color32::from_rgb(56, 156, 255);
    let wave = |t: f64| ((t * std::f64::consts::TAU / 1.5).sin() * 1.7).clamp(-1.0, 1.0) as f32 * 0.5 + 0.5;
    let (time, focused) = ui.input(|i| (i.time, i.focused));
    let on = if blinks && focused { wave(time) } else { 1.0 };
    ui.painter().circle_filled(at, 7.0, blue.gamma_multiply(0.3 * on));
    ui.painter().circle_filled(at, 3.5, blue.gamma_multiply(0.2 + 0.8 * on));
    if blinks && focused && ui.is_rect_visible(Rect::from_center_size(at, Vec2::splat(14.0))) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    }
}

pub fn card_title(ui: &mut egui::Ui, text: &str) -> Rect {
    let (lit, fresh) = just_found(ui, text);
    let ink = if lit { BLUE() } else { now().dress(Part::Title, State::Plain).ink.unwrap_or(WHITE()) };
    let r = ui.label(egui::RichText::new(text).font(font_bold(16.0)).color(ink));
    if fresh {
        ui.scroll_to_rect(r.rect.expand(17.0), Some(egui::Align::TOP));
    }
    r.rect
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
            let skin = now();
            let (off, own) = (skin.dress(Part::Switch, State::Plain), skin.dress(Part::Switch, State::On));
            let blend = |a: Option<Color32>, b: Option<Color32>, x: Color32, y: Color32| a.unwrap_or(x).lerp_to_gamma(b.unwrap_or(y), how);
            p.rect_filled(track, corner(255), blend(off.fill(), own.fill(), BG3(), BLUE()));
            let edge = if lit { WHITE() } else { blend(off.edge, own.edge, DIM().gamma_multiply(0.7), BLUE()) };
            p.rect_stroke(track, corner(255), Stroke::new(off.line.unwrap_or(1.0), edge), StrokeKind::Inside);
            let x = egui::lerp(track.left() + 9.0..=track.right() - 9.0, how);
            let knob = Rect::from_center_size(Pos2::new(x, track.center().y), Vec2::splat(11.0));
            p.rect_filled(knob, corner(255), blend(off.ink, own.ink, DIM(), words_on(BLUE())));
            p.galley(Pos2::new(track.right() + gap, rect.center().y - words.size().y / 2.0), words, TEXT());
        }
        resp
    }
}

pub fn switch(ui: &mut egui::Ui, on: &mut bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(Switch::new(on, text))
}

pub fn section_title(ui: &mut egui::Ui, text: &str) {
    let ink = now().dress(Part::Small, State::Plain).ink.unwrap_or(DIM());
    ui.label(egui::RichText::new(text.to_uppercase()).font(font_bold(11.0)).color(ink).extra_letter_spacing(1.2));
}

pub fn rows<R>(ui: &mut egui::Ui, id: impl egui::AsIdSalt, show: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let least = match ui.available_width() {
        w if w > 460.0 => 160.0,
        w if w > 400.0 => 130.0,
        _ => 0.0,
    };
    egui::Grid::new(id).num_columns(2).min_col_width(least).spacing(GRID).show(ui, show).inner
}

pub fn bullet(ui: &mut egui::Ui, dot: Color32, text: &str, ink: Color32) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().interact_size.y = 0.0;
        ui.label(egui::RichText::new("•").color(dot));
        ui.add(egui::Label::new(egui::RichText::new(text).color(ink)).wrap());
    });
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

pub fn named_field(resp: &egui::Response, name: &str, text: &str) {
    let info = || egui::WidgetInfo::labeled(egui::Role::TextInput, resp.enabled(), name);
    resp.widget_info(|| egui::WidgetInfo { current_text_value: Some(text.into()), ..info() });
}

pub fn stroke_rect(p: &egui::Painter, rect: Rect, r: u8, stroke: Stroke) {
    p.rect_stroke(rect, corner(r), stroke, StrokeKind::Inside);
}

pub fn pick_row(ui: &egui::Ui, rect: Rect, on: bool, hot: bool, edge: Color32) {
    let fill = match (on, hot) {
        (true, _) => BG3(),
        (_, true) => BG2(),
        _ => BG1(),
    };
    ui.painter().rect_filled(rect, corner(R_MD), fill);
    if on {
        stroke_rect(ui.painter(), rect, R_MD, Stroke::new(1.0, edge));
    }
}

pub fn rail(ui: &mut egui::Ui, at: &mut f64, end: f64, marks: &[f64], wide: f32) -> egui::Response {
    ui.spacing_mut().interact_size.y = 22.0;
    ui.spacing_mut().slider_width = wide.max(80.0);
    let r = ui.add(egui::Slider::new(at, 0.0..=end.max(0.1)).show_value(false).trailing_fill(true));
    let round = r.rect.height() / 2.5;
    for m in marks {
        let x = egui::lerp(r.rect.left() + round..=r.rect.right() - round, (m / end.max(0.1)) as f32);
        ui.painter().vline(x, r.rect.y_range().shrink(3.0), Stroke::new(2.0, PINK()));
    }
    r
}

pub fn play_button(ui: &mut egui::Ui, playing: bool) -> egui::Response {
    use crate::icons::{Icon, paint};
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::click());
    named(&resp, if playing { "Pause" } else { "Play" });
    ui.painter().circle_filled(r.center(), 20.0, if resp.hovered() { WHITE() } else { BLUE() });
    let (icon, aside) = if playing { (Icon::Pause, 0.0) } else { (Icon::Play, 1.5) };
    paint(ui.painter(), icon, r.center() + Vec2::new(aside, 0.0), 16.0, BG0());
    resp
}

pub fn draw_playhead(p: &egui::Painter, x: f32, y: egui::Rangef) {
    let top = Pos2::new(x, y.min - 6.0);
    p.line_segment([top, Pos2::new(x, y.max + 6.0)], Stroke::new(2.0, playhead()));
    p.circle_filled(top, 5.0, playhead());
    p.circle_stroke(top, 5.0, Stroke::new(1.5, PINK()));
}

pub fn track_color(kind: crate::config::TrackKind) -> Color32 {
    match kind {
        crate::config::TrackKind::Game => BLUE(),
        crate::config::TrackKind::Chat => PINK(),
        crate::config::TrackKind::Mic => WHITE(),
        crate::config::TrackKind::Music => palette().music,
    }
}
