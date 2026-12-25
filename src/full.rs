use crate::icons::{self, Icon};
use crate::theme::{self, font, font_bold};
use eframe::egui::{self, Align, Color32, Key, Layout, Modifiers, Rect, RichText, Sense, Vec2};

pub const WIDTH: u32 = 1920;
const RESTS: f64 = 2.5;
const SHADE: f32 = 110.0;

#[derive(Clone, Copy, Default)]
pub struct Full {
    on: bool,
    moved: f64,
}

fn here() -> egui::Id {
    egui::Id::unique("full-screen")
}

pub fn follow(ctx: &egui::Context, is: &mut bool) {
    let wanted = ctx.data_mut(|d| d.remove_temp::<()>(here())).is_some();
    if wanted != *is {
        *is = wanted;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(wanted));
    }
}

#[cfg(windows)]
pub fn stay_a_window(frame: &eframe::Frame) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(RawWindowHandle::Win32(w)) = frame.window_handle().map(|h| h.as_raw()) {
        crate::desktop::one_row_more(w.hwnd.get());
    }
}

pub fn area(ctx: &egui::Context) -> egui::Area {
    egui::Area::new(here()).order(egui::Order::Foreground).fade_in(false).fixed_pos(ctx.content_rect().min)
}

pub fn pressed(ctx: &egui::Context, letters: bool) -> bool {
    let free = letters && !ctx.egui_wants_keyboard_input();
    ctx.input(|i| i.key_pressed(Key::F11) || (free && i.modifiers.is_none() && i.key_pressed(Key::F)))
}

impl Full {
    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn flip(&mut self) {
        (self.on, self.moved) = (!self.on, 0.0);
    }

    pub fn leaves(&mut self, ctx: &egui::Context) -> bool {
        let leaves = self.on && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        self.on &= !leaves;
        leaves
    }

    pub fn stage(&mut self, ui: &mut egui::Ui) -> (Rect, egui::Response) {
        let ctx = ui.ctx().clone();
        ctx.data_mut(|d| d.insert_temp(here(), ()));
        ctx.move_to_top(ui.layer_id());
        let whole = ctx.content_rect();
        let mut size = whole.size();
        if let Some(screen) = ctx.input(|i| i.viewport().monitor_size).filter(|m| (0.0..2.0).contains(&(size.y - m.y))) {
            size.y = screen.y;
        }
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        ui.painter().rect_filled(whole, 0.0, Color32::BLACK);
        let (now, busy) = ctx.input(|i| (i.time, i.pointer.delta() != Vec2::ZERO || i.pointer.any_down() || !i.keys_down.is_empty()));
        if busy || self.moved == 0.0 {
            self.moved = now;
        }
        (rect, resp)
    }

    pub fn lit(&self, ctx: &egui::Context, paused: bool) -> Option<f32> {
        let (time, at) = ctx.input(|i| (i.time, i.pointer.latest_pos()));
        let left = self.moved + RESTS - time;
        let near = at.is_some_and(|p| p.y > ctx.content_rect().bottom() - SHADE);
        let lit = ctx.animate_bool(here().with("bars"), paused || near || left > 0.0);
        if left > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        if lit == 0.0 {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        (lit > 0.0).then_some(lit)
    }

    pub fn picture(&mut self, ctx: &egui::Context, twice: bool, size: Vec2, title: &str, paint: impl FnOnce(&mut egui::Ui, Rect)) {
        self.leaves(ctx);
        let mut flips = twice || pressed(ctx, true);
        if self.on {
            area(ctx).show(ctx, |ui| {
                let (screen, resp) = self.stage(ui);
                paint(ui, fit(screen, size.x / size.y.max(1.0)));
                flips |= resp.double_clicked();
                if let Some(lit) = self.lit(ctx, false) {
                    bar(ui, screen, lit, true).with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let name = "Leave full screen (Esc)";
                        flips |= icons::button(ui, Icon::Small, name, 30.0, theme::on_dark(), Color32::from_black_alpha(90)).clicked();
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| words(ui, title, ""));
                    });
                }
            });
        }
        if flips {
            self.flip();
        }
    }
}

pub fn bar(ui: &mut egui::Ui, screen: Rect, lit: f32, top: bool) -> egui::Ui {
    let dark = Color32::from_black_alpha((190.0 * lit) as u8);
    let (shade, y) = if top { (screen.top()..=screen.top() + SHADE, 18.0) } else { (screen.bottom() - SHADE..=screen.bottom(), 58.0) };
    let shade = Rect::from_x_y_ranges(screen.x_range(), shade);
    let (above, below) = if top { (dark, Color32::TRANSPARENT) } else { (Color32::TRANSPARENT, dark) };
    theme::vgradient(ui.painter(), shade, above, below);
    let row = Rect::from_min_size(shade.min + Vec2::new(28.0, y), Vec2::new(shade.width() - 56.0, 34.0));
    let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Center)));
    bar.set_opacity(lit);
    bar
}

pub fn words(ui: &mut egui::Ui, title: &str, keys: &str) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(RichText::new(keys).font(font(13.0)).color(theme::dim_on_dark()));
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let title = RichText::new(title).font(font_bold(17.0)).color(theme::on_dark());
            ui.add(egui::Label::new(title).truncate());
        });
    });
}

pub fn fit(screen: Rect, aspect: f32) -> Rect {
    let (w, h) = (screen.width(), screen.height());
    Rect::from_center_size(screen.center(), if w / h > aspect { Vec2::new(h * aspect, h) } else { Vec2::new(w, w / aspect) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Pos2;

    #[test]
    fn a_picture_fills_the_screen_without_being_cut_or_bent() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 1080.0));
        assert_eq!(fit(screen, 16.0 / 9.0).size(), screen.size());
        let tall = fit(screen, 9.0 / 16.0);
        assert_eq!((tall.height(), tall.width(), tall.center()), (1080.0, 607.5, screen.center()));
        let wide = fit(screen, 21.0 / 9.0);
        assert!(wide.width() == 1920.0 && (wide.height() - 822.857).abs() < 0.01 && wide.center() == screen.center());
    }

    #[test]
    fn the_window_follows_only_when_it_changes() {
        let ctx = egui::Context::default();
        let (mut full, mut is) = (Full::default(), false);
        let frame = |full: &mut Full, is: &mut bool| {
            let out = ctx.run_ui(Default::default(), |ui| {
                if full.is_on() {
                    area(ui.ctx()).show(&ui.ctx().clone(), |ui| _ = full.stage(ui));
                }
                follow(ui.ctx(), is);
            });
            let asked: Vec<bool> = out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .filter_map(|c| if let egui::ViewportCommand::Fullscreen(on) = c { Some(*on) } else { None })
                .collect();
            out.drop_without_applying_deltas();
            asked
        };
        assert!(frame(&mut full, &mut is).is_empty());
        full.flip();
        assert_eq!(frame(&mut full, &mut is), [true]);
        assert!(frame(&mut full, &mut is).is_empty() && is);
        full = Full::default();
        assert_eq!(frame(&mut full, &mut is), [false], "a player that goes away takes full screen with it");
    }
}
