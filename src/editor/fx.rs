use super::*;
use crate::captions::Line;
use crate::config::EditorDefaults;
use crate::effects::{Area, Effects, Hide, HideStyle, MAX_ZOOM, MIN_AREA, MIN_LENGTH, Zoom};

const LANE: f32 = 13.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    Zoom(usize),
    Hide(usize),
    Caption(usize),
}

#[derive(Clone, Copy)]
pub(super) enum FrameDrag {
    Move,
    Resize,
}

#[derive(Clone, Copy)]
pub(super) enum LaneDrag {
    Start(Pick),
    End(Pick),
    Move(Pick, f64),
}

#[derive(Default)]
pub(super) struct FxState {
    pub pick: Option<Pick>,
    pub frame_drag: Option<FrameDrag>,
    pub lane_drag: Option<LaneDrag>,
    pub raw: Option<RgbaFrame>,
    pub drawn: Vec<Hide>,
}

impl FxState {
    pub fn drop_pick(&mut self) {
        (self.pick, self.frame_drag, self.lane_drag) = (None, None, None);
    }
}

pub fn area_rect(area: Area, within: Rect) -> Rect {
    Rect::from_min_size(
        within.min + Vec2::new(area.x * within.width(), area.y * within.height()),
        Vec2::new(area.w * within.width(), area.h * within.height()),
    )
}

pub fn paint_frame(p: &egui::Painter, rect: Rect, whole: Rect, shades: bool, color: Color32) {
    if shades {
        for mask in [
            Rect::from_min_max(whole.min, Pos2::new(whole.right(), rect.top())),
            Rect::from_min_max(Pos2::new(whole.left(), rect.bottom()), whole.max),
            Rect::from_min_max(Pos2::new(whole.left(), rect.top()), rect.left_bottom()),
            Rect::from_min_max(rect.right_top(), Pos2::new(whole.right(), rect.bottom())),
        ] {
            p.rect_filled(mask, 0.0, Color32::from_black_alpha(120));
        }
    }
    theme::stroke_rect(p, rect, 0, Stroke::new(2.0, color));
    let handle = resize_handle(rect).center();
    p.circle_filled(handle, 6.0, theme::on_dark());
    p.circle_stroke(handle, 6.0, Stroke::new(1.5, color));
}

fn seconds(ui: &mut egui::Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>) -> egui::Response {
    ui.add(egui::DragValue::new(value).range(range).speed(0.05).fixed_decimals(2).suffix(" s"))
}

impl Editor {
    fn fx(&self) -> &Effects {
        &self.settings.look.effects
    }

    fn fx_mut(&mut self) -> &mut Effects {
        &mut self.settings.look.effects
    }

    pub(super) fn valid_pick(&self) -> Option<Pick> {
        self.fx_state.pick.filter(|p| match p {
            Pick::Zoom(i) => *i < self.fx().zooms.len(),
            Pick::Hide(i) => *i < self.fx().hides.len(),
            Pick::Caption(i) => *i < self.lines().len(),
        })
    }

    fn editing_fx(&self) -> Option<Pick> {
        self.valid_pick().filter(|p| !self.is_playing() && !matches!(p, Pick::Caption(_)))
    }

    pub(super) fn view(&self) -> Area {
        if self.editing_fx().is_some() { Area::FULL } else { self.fx().view_at(self.playhead) }
    }

    pub(super) fn paint_zoomed(&self, ui: &egui::Ui, video: Rect, frame: Rect) {
        let view = self.view();
        let Some(tex) = self.frame_tex.as_ref().filter(|_| view != Area::FULL) else { return };
        let part =
            Rect::from_min_max(((frame.min - video.min) / video.size()).to_pos2(), ((frame.max - video.min) / video.size()).to_pos2());
        ui.painter().with_clip_rect(frame).image(tex.id(), frame, area_rect(view, part), Color32::WHITE);
    }

    fn picked_rect(&self, pick: Pick, video: Rect, frame: Rect) -> Option<Rect> {
        match pick {
            Pick::Zoom(i) => self.fx().zooms.get(i).map(|z| area_rect(z.window(z.amount), frame)),
            Pick::Hide(i) => self.fx().hides.get(i).map(|h| area_rect(h.area, video)),
            Pick::Caption(_) => None,
        }
    }

    pub(super) fn fx_grab(&mut self, at: Pos2, video: Rect, frame: Rect) -> bool {
        let Some(rect) = self.editing_fx().and_then(|p| self.picked_rect(p, video, frame)) else { return false };
        self.fx_state.frame_drag = if resize_handle(rect).contains(at) {
            Some(FrameDrag::Resize)
        } else if rect.contains(at) {
            Some(FrameDrag::Move)
        } else {
            None
        };
        self.fx_state.frame_drag.is_some()
    }

    pub(super) fn fx_dragged(&mut self, delta: Vec2, video: Rect, frame: Rect) {
        let (Some(drag), Some(pick)) = (self.fx_state.frame_drag, self.editing_fx()) else { return };
        match pick {
            Pick::Zoom(i) => {
                let Some(z) = self.fx_mut().zooms.get_mut(i) else { return };
                let window = z.window(z.amount);
                match drag {
                    FrameDrag::Move => {
                        let half = window.w / 2.0;
                        z.x = (window.x + half + delta.x / frame.width()).clamp(half, 1.0 - half);
                        z.y = (window.y + half + delta.y / frame.height()).clamp(half, 1.0 - half);
                    }
                    FrameDrag::Resize => {
                        let size = (window.w + 2.0 * delta.x / frame.width()).clamp(1.0 / MAX_ZOOM, 1.0 / 1.05);
                        z.amount = 1.0 / size;
                    }
                }
            }
            Pick::Hide(i) => {
                let Some(h) = self.fx_mut().hides.get_mut(i) else { return };
                let d = delta / video.size();
                let a = h.area;
                h.area = match drag {
                    FrameDrag::Move => Area { x: a.x + d.x, y: a.y + d.y, ..a }.fitted(),
                    FrameDrag::Resize => Area { w: (a.w + d.x).clamp(MIN_AREA, 1.0 - a.x), h: (a.h + d.y).clamp(MIN_AREA, 1.0 - a.y), ..a },
                };
            }
            Pick::Caption(_) => {}
        }
    }

    pub(super) fn paint_fx_handles(&self, ui: &egui::Ui, video: Rect, frame: Rect) {
        let Some(pick) = self.editing_fx() else { return };
        let Some(rect) = self.picked_rect(pick, video, frame) else { return };
        let zooms = matches!(pick, Pick::Zoom(_));
        paint_frame(ui.painter(), rect, frame, zooms, if zooms { BLUE() } else { PINK() });
    }

    pub(super) fn fx_cursor(&self, at: Pos2, video: Rect, frame: Rect) -> Option<egui::CursorIcon> {
        let rect = self.picked_rect(self.editing_fx()?, video, frame)?;
        if resize_handle(rect).contains(at) {
            Some(egui::CursorIcon::ResizeNwSe)
        } else {
            rect.contains(at).then_some(egui::CursorIcon::Grab)
        }
    }

    pub(super) fn hide_under(&self, at: Pos2, video: Rect) -> Option<Pick> {
        if self.is_playing() || self.view() != Area::FULL {
            return None;
        }
        let (t, fps) = (self.playhead, self.probe.fps);
        self.fx().hides.iter().rposition(|h| h.shows_at(t, fps) && area_rect(h.area, video).contains(at)).map(Pick::Hide)
    }

    fn span(&self, pick: Pick) -> (f64, f64) {
        match pick {
            Pick::Zoom(i) => (self.fx().zooms[i].start, self.fx().zooms[i].end),
            Pick::Hide(i) if self.fx().hides[i].whole => (0.0, self.dur()),
            Pick::Hide(i) => (self.fx().hides[i].start, self.fx().hides[i].end),
            Pick::Caption(i) => (self.lines()[i].start, self.lines()[i].end),
        }
    }

    fn set_span(&mut self, pick: Pick, start: f64, end: f64) {
        match pick {
            Pick::Zoom(i) => {
                let z = &mut self.fx_mut().zooms[i];
                (z.start, z.end) = (start, end);
            }
            Pick::Hide(i) => {
                let h = &mut self.fx_mut().hides[i];
                (h.start, h.end, h.whole) = (start, end, false);
            }
            Pick::Caption(i) => {
                if let Some(l) = self.line_mut(i) {
                    (l.start, l.end) = (start, end);
                }
            }
        }
    }

    fn lanes(&self) -> Vec<Vec<Pick>> {
        let mut lanes: Vec<Vec<Pick>> = Vec::new();
        let zooms = (0..self.fx().zooms.len()).map(Pick::Zoom);
        let hides = (0..self.fx().hides.len()).map(Pick::Hide);
        let captions = (0..self.lines().len()).map(Pick::Caption);
        for pick in zooms.chain(hides).chain(captions) {
            let (a, b) = self.span(pick);
            let free = lanes.iter_mut().find(|lane| {
                lane.iter().all(|other| {
                    let (c, d) = self.span(*other);
                    std::mem::discriminant(other) == std::mem::discriminant(&pick) && (b <= c || a >= d)
                })
            });
            match free {
                Some(lane) => lane.push(pick),
                None => lanes.push(vec![pick]),
            }
        }
        lanes
    }

    pub(super) fn lanes_height(&self) -> f32 {
        self.lanes().len().min(6) as f32 * (LANE + 3.0)
    }

    pub(super) fn effect_lanes(&mut self, ui: &mut egui::Ui) {
        let lanes = self.lanes();
        if lanes.is_empty() {
            return;
        }
        let dur = self.dur();
        let height = self.lanes_height();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click_and_drag());
        let x_of = |t: f64| rect.left() + (t / dur) as f32 * rect.width();
        let t_of = |x: f32| (f64::from((x - rect.left()) / rect.width()) * dur).clamp(0.0, dur);
        let p = ui.painter_at(rect);
        let pointer = ui.input(|i| i.pointer.press_origin().or(i.pointer.hover_pos()));
        let mut under = None;
        for (row, lane) in lanes.iter().take(6).enumerate() {
            let y = rect.top() + row as f32 * (LANE + 3.0);
            for pick in lane {
                let (a, b) = self.span(*pick);
                let bar = Rect::from_x_y_ranges(x_of(a)..=x_of(b).max(x_of(a) + 6.0), y..=y + LANE);
                let on = self.valid_pick() == Some(*pick);
                let color = match pick {
                    Pick::Zoom(_) => BLUE(),
                    Pick::Hide(_) => PINK(),
                    Pick::Caption(i) => theme::track_color(Line::track(self.lines()[*i].friend)),
                };
                p.rect_filled(bar, theme::corner(4), color.gamma_multiply(if on { 0.9 } else { 0.45 }));
                if on {
                    theme::stroke_rect(&p, bar, 4, Stroke::new(1.5, WHITE()));
                }
                let label = match pick {
                    Pick::Zoom(i) => format!("Zoom {:.1}×", self.fx().zooms[*i].amount),
                    Pick::Hide(i) => self.fx().hides[*i].style.label().to_string(),
                    Pick::Caption(i) => self.lines()[*i].text.clone(),
                };
                if bar.width() > if matches!(pick, Pick::Caption(_)) { 24.0 } else { 60.0 } {
                    let inside = p.with_clip_rect(bar.shrink2(Vec2::new(4.0, 0.0)));
                    inside.text(bar.left_center() + Vec2::new(7.0, 0.0), egui::Align2::LEFT_CENTER, label, font_semi(9.5), BG0());
                }
                if let Some(at) = pointer.filter(|at| bar.expand2(Vec2::new(4.0, 1.0)).contains(*at)) {
                    under = Some(if at.x - bar.left() < 6.0 {
                        LaneDrag::Start(*pick)
                    } else if bar.right() - at.x < 6.0 {
                        LaneDrag::End(*pick)
                    } else {
                        LaneDrag::Move(*pick, t_of(at.x) - a)
                    });
                }
            }
        }
        let active = self.fx_state.lane_drag.or(under);
        if resp.hovered() || self.fx_state.lane_drag.is_some() {
            match active {
                Some(LaneDrag::Start(_) | LaneDrag::End(_)) => ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal),
                Some(LaneDrag::Move(..)) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
                None => {}
            }
        }
        if (resp.drag_started() || resp.clicked())
            && let Some(LaneDrag::Start(pick) | LaneDrag::End(pick) | LaneDrag::Move(pick, _)) = under
        {
            self.select_picture(None);
            self.fx_state.pick = Some(pick);
            self.player = None;
            if resp.drag_started() {
                self.fx_state.lane_drag = under;
            }
            let (a, b) = self.span(pick);
            if self.playhead < a || self.playhead > b {
                self.seek((a + b) / 2.0);
            }
        }
        if resp.dragged()
            && let (Some(drag), Some(at)) = (self.fx_state.lane_drag, resp.interact_pointer_pos())
        {
            let t = t_of(at.x);
            match drag {
                LaneDrag::Start(pick) => {
                    let (_, b) = self.span(pick);
                    self.set_span(pick, t.min(b - MIN_LENGTH).max(0.0), b);
                    self.playhead = t.min(b - MIN_LENGTH).max(0.0);
                }
                LaneDrag::End(pick) => {
                    let (a, _) = self.span(pick);
                    self.set_span(pick, a, t.max(a + MIN_LENGTH).min(dur));
                    self.playhead = t.max(a + MIN_LENGTH).min(dur);
                }
                LaneDrag::Move(pick, grab) => {
                    let (a, b) = self.span(pick);
                    let len = b - a;
                    let start = (t - grab).clamp(0.0, (dur - len).max(0.0));
                    if len < dur - 0.01 {
                        self.set_span(pick, start, start + len);
                    }
                }
            }
        }
        if resp.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
            self.fx_state.lane_drag = None;
        }
    }

    pub(super) fn zoom_panel(&mut self, ui: &mut egui::Ui, defaults: &EditorDefaults) {
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            let about = self.fx().zooms.is_empty().then_some("Zoom in on a kill or part of the screen.");
            let add = fx_head(ui, "Zoom", about, "Zoom in here").on_hover_text("Adds a zoom at the playhead");
            let mut remove = None;
            for i in 0..self.fx().zooms.len() {
                let on = self.valid_pick() == Some(Pick::Zoom(i));
                let z = &self.fx().zooms[i];
                let title = format!("{:.1}× · {} to {}", z.amount, media::clock(z.start), media::clock(z.end));
                match fx_row(ui, &title, on, BLUE()) {
                    Row::Remove => remove = Some(i),
                    Row::Click => self.pick_fx(Pick::Zoom(i), on),
                    Row::Nothing => {}
                }
                if on {
                    self.zoom_controls(ui, i);
                }
            }
            if let Some(i) = remove {
                self.fx_mut().zooms.remove(i);
                self.fx_state.pick = None;
            }
            if add.clicked() {
                self.add_zoom(defaults);
            }
        });
    }

    pub(super) fn pick_fx(&mut self, pick: Pick, was_on: bool) {
        self.player = None;
        self.select_picture(None);
        self.fx_state.pick = (!was_on).then_some(pick);
        if !was_on {
            let (a, b) = self.span(pick);
            if self.playhead < a || self.playhead > b {
                self.seek((a + b) / 2.0);
            }
        }
    }

    fn room_from(&self, length: f64) -> (f64, f64) {
        let dur = self.dur();
        let length = length.clamp(MIN_LENGTH, dur.max(MIN_LENGTH));
        let start = self.playhead.min(dur - length).max(0.0);
        (start, (start + length).min(dur))
    }

    pub(super) fn add_zoom(&mut self, defaults: &EditorDefaults) {
        let (start, end) = self.room_from(f64::from(defaults.zoom_seconds));
        let zoom = Zoom { start, end, amount: defaults.zoom_amount.clamp(1.1, MAX_ZOOM), ease: defaults.zoom_ease, ..Default::default() };
        self.fx_mut().zooms.push(zoom);
        self.player = None;
        self.select_picture(None);
        self.fx_state.pick = Some(Pick::Zoom(self.fx().zooms.len() - 1));
        self.seek((start + end) / 2.0);
    }

    pub(super) fn add_hide(&mut self, defaults: &EditorDefaults) {
        let (start, end) = self.room_from(3.0);
        let hide = Hide { start, end, style: defaults.hide_style, strength: defaults.hide_strength, ..Default::default() };
        self.fx_mut().hides.push(hide);
        self.player = None;
        self.select_picture(None);
        self.fx_state.pick = Some(Pick::Hide(self.fx().hides.len() - 1));
    }

    fn zoom_controls(&mut self, ui: &mut egui::Ui, i: usize) {
        let (dur, at) = (self.dur(), self.playhead);
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 4, top: 2, bottom: 8 }).show(ui, |ui| {
            let z = &mut self.settings.look.effects.zooms[i];
            egui::Grid::new(("zoom", i)).num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new("Zoom").font(font(12.0)).color(DIM()));
                ui.add(egui::Slider::new(&mut z.amount, 1.1..=MAX_ZOOM).custom_formatter(|v, _| format!("{v:.1}×")));
                ui.end_row();
                ui.label(RichText::new("Ease").font(font(12.0)).color(DIM()));
                ui.add(egui::Slider::new(&mut z.ease, 0.0..=2.0).custom_formatter(|v, _| format!("{v:.2} s")))
                    .on_hover_text("How long it takes to zoom in and back out. 0 is an instant cut.");
                ui.end_row();
            });
            span_controls(ui, &mut z.start, &mut z.end, at, dur);
            ui.label(RichText::new("Drag the box in the preview to aim it, or its corner to resize it.").font(font(11.5)).color(FAINT()));
        });
    }

    pub(super) fn hide_panel(&mut self, ui: &mut egui::Ui, defaults: &EditorDefaults) {
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            let about = self.fx().hides.is_empty().then_some("Hide names, chat or anything private.");
            let add = fx_head(ui, "Blur", about, "Blur an area");
            let mut remove = None;
            for i in 0..self.fx().hides.len() {
                let on = self.valid_pick() == Some(Pick::Hide(i));
                let h = &self.fx().hides[i];
                let when = if h.whole { "whole clip".to_string() } else { format!("{} to {}", media::clock(h.start), media::clock(h.end)) };
                match fx_row(ui, &format!("{} · {when}", h.style.label()), on, PINK()) {
                    Row::Remove => remove = Some(i),
                    Row::Click => self.pick_fx(Pick::Hide(i), on),
                    Row::Nothing => {}
                }
                if on {
                    self.hide_controls(ui, i);
                }
            }
            if let Some(i) = remove {
                self.fx_mut().hides.remove(i);
                self.fx_state.pick = None;
            }
            if add.clicked() {
                self.add_hide(defaults);
            }
        });
    }

    fn hide_controls(&mut self, ui: &mut egui::Ui, i: usize) {
        let (dur, at) = (self.dur(), self.playhead);
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 4, top: 2, bottom: 8 }).show(ui, |ui| {
            let h = &mut self.settings.look.effects.hides[i];
            theme::segments(ui, |ui| {
                for style in HideStyle::ALL {
                    ui.selectable_value(&mut h.style, style, style.label());
                }
            });
            if h.style == HideStyle::Solid {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Colour").font(font(12.0)).color(DIM()));
                    theme::colour_button_rgb(ui, &mut h.color, "Colour of the box");
                });
            } else {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Strength").font(font(12.0)).color(DIM()));
                    ui.add(egui::Slider::new(&mut h.strength, 0.1..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                });
            }
            if theme::switch(ui, &mut h.whole, "Hide it for the whole clip").changed() && !h.whole && h.end - h.start < MIN_LENGTH {
                h.start = at.min(dur - MIN_LENGTH).max(0.0);
                h.end = (h.start + 3.0).min(dur);
            }
            if !h.whole {
                span_controls(ui, &mut h.start, &mut h.end, at, dur);
            }
            ui.label(
                RichText::new(
                    "Drag the box in the preview to move it, or its corner to resize it. It doesn't follow things that move. For something that must never be readable, use Solid box.",
                )
                .font(font(11.5))
                .color(FAINT()),
            );
        });
    }

    pub(super) fn redraw_hidden(&mut self, ctx: &egui::Context) {
        if self.fx_state.drawn != self.fx().hides
            && let Some(shown) = self.shown
            && let Some(raw) = self.fx_state.raw.take()
        {
            self.set_frame(ctx, raw, shown, true);
        }
    }
}

pub(super) fn fx_head(ui: &mut egui::Ui, title: &str, about: Option<&str>, add: &str) -> egui::Response {
    let button = ui
        .horizontal(|ui| {
            theme::card_title(ui, title);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| theme::ghost_button(ui, add)).inner
        })
        .inner;
    if let Some(about) = about {
        ui.label(RichText::new(about).font(font(12.0)).color(DIM()));
    }
    button
}

enum Row {
    Nothing,
    Click,
    Remove,
}

fn fx_row(ui: &mut egui::Ui, title: &str, on: bool, color: Color32) -> Row {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    theme::pick_row(ui, rect, on, resp.hovered(), color.gamma_multiply(0.7));
    ui.painter().rect_filled(Rect::from_min_size(rect.min + Vec2::new(8.0, 9.0), Vec2::new(4.0, 16.0)), theme::corner(2), color);
    ui.painter().text(rect.left_center() + Vec2::new(20.0, 0.0), egui::Align2::LEFT_CENTER, title, font_semi(12.5), TEXT());
    let button = Rect::from_center_size(rect.right_center() - Vec2::new(42.0, 0.0), Vec2::new(72.0, 24.0));
    let remove = ui.put(button, |ui: &mut egui::Ui| theme::mini_button(ui, "Remove")).clicked();
    ui.add_space(2.0);
    if remove {
        Row::Remove
    } else if resp.clicked() {
        Row::Click
    } else {
        Row::Nothing
    }
}

pub(super) fn span_controls(ui: &mut egui::Ui, start: &mut f64, end: &mut f64, at: f64, dur: f64) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("From").font(font(12.0)).color(DIM()));
        let latest = (*end - MIN_LENGTH).max(0.0);
        seconds(ui, start, 0.0..=latest);
        ui.label(RichText::new("to").font(font(12.0)).color(DIM()));
        let earliest = (*start + MIN_LENGTH).min(dur);
        seconds(ui, end, earliest..=dur);
    });
    ui.horizontal(|ui| {
        if theme::mini_button_if(ui, at < *end - MIN_LENGTH, "Start here").clicked() {
            *start = at;
        }
        if theme::mini_button_if(ui, at > *start + MIN_LENGTH, "End here").clicked() {
            *end = at;
        }
    });
}
