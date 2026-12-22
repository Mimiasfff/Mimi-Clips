use super::*;
use crate::config::RecordWhen;

const GAP: f32 = 12.0;
const PAD: f32 = 14.0;
const ROOMY: f32 = 336.0;
const EVERY: f32 = 118.0;

struct Tile<'a> {
    icon: Icon,
    title: &'a str,
    text: &'a str,
    lit: Option<Color32>,
    pick: Option<bool>,
}

fn height(width: f32) -> f32 {
    if width < ROOMY { 106.0 } else { 80.0 }
}

impl Tile<'_> {
    fn show(self, ui: &mut egui::Ui, width: f32) -> egui::Response {
        let sense = if self.pick.is_some() { Sense::click() } else { Sense::hover() };
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height(width)), sense);
        if let Some(on) = self.pick {
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, self.title));
        }
        let p = ui.painter_at(rect.expand(1.0));
        let base = if self.pick.is_some() && resp.hovered() { BG3() } else { BG2() };
        p.rect_filled(rect, CornerRadius::same(R_LG), self.lit.map_or(base, |c| base.lerp_to_gamma(c, 0.12)));
        let edge = if resp.has_focus() { WHITE() } else { self.lit.unwrap_or(LINE()) };
        theme::stroke_rect(&p, rect, R_LG, Stroke::new(if self.lit.is_some() { 1.5 } else { 1.0 }, edge));

        let badge = Rect::from_min_size(rect.min + Vec2::new(PAD, 12.0), Vec2::splat(28.0));
        p.rect_filled(badge, CornerRadius::same(R_SM), self.lit.unwrap_or(BG3()));
        icons::paint(&p, self.icon, badge.center(), 16.0, if self.lit.is_some() { BG0() } else { DIM() });
        p.text(badge.right_center() + Vec2::new(10.0, 0.0), egui::Align2::LEFT_CENTER, self.title, font_semi(14.0), WHITE());
        if let Some(on) = self.pick {
            let c = Pos2::new(rect.right() - PAD - 7.0, badge.center().y);
            p.circle_stroke(c, 7.0, Stroke::new(1.5, if on { BLUE() } else { FAINT() }));
            if on {
                p.circle_filled(c, 3.5, BLUE());
            }
        }
        let words = p.layout(self.text.to_string(), font(12.0), DIM(), width - 2.0 * PAD);
        p.galley(Pos2::new(rect.left() + PAD, badge.bottom() + 7.0), words, DIM());
        resp
    }
}

fn full_session_text(recording: Option<(f64, u64)>, every_game: bool, can_start: bool) -> String {
    match recording {
        Some((secs, bytes)) => format!("{} · {}", media::clock(secs), human_size(bytes)),
        None if every_game && can_start => "Starts with your next game.".into(),
        None if every_game => "Needs the replay buffer on.".into(),
        None => "One long video, start to stop.".into(),
    }
}

impl App {
    pub(super) fn recording_choices(&mut self, ui: &mut egui::Ui) {
        if !self.cfg.recording_choices || self.view != View::Library {
            return;
        }
        let width = ((ui.available_width() - 2.0 * GAP) / 3.0).floor();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (when, icon, title, text, more) in [
                (
                    RecordWhen::GamesOnly,
                    Icon::Gamepad,
                    "Clip games only",
                    "Records while a game is open, off the rest of the time.",
                    "MimiClip starts by itself when you open a game and stops a little after you close it. Outside games it uses no graphics power.",
                ),
                (
                    RecordWhen::Always,
                    Icon::Monitor,
                    "Full desktop capture",
                    "Records everything on your screen, games or not.",
                    "The replay buffer runs until you stop it, so you can clip anything on your screen.",
                ),
            ] {
                let on = self.cfg.record_when == when;
                let tile = Tile { icon, title, text, lit: on.then(BLUE), pick: Some(on) };
                if tile.show(ui, width).on_hover_text(more).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.record_when(when);
                }
            }
            self.full_session_tile(ui, width);
        });
        ui.add_space(12.0);
    }

    fn full_session_tile(&mut self, ui: &mut egui::Ui, width: f32) {
        let recording = self.session_length().map(|s| (s, self.rec.recorded_bytes()));
        let on = recording.is_some();
        let text = full_session_text(recording, self.cfg.session.every_game, self.rec.is_running() || self.games_only());
        let title = if on { "Recording full session" } else { "Record full session" };
        let tile = Tile { icon: Icon::Record, title, text: &text, lit: on.then(PINK), pick: None };
        let rect = tile.show(ui, width).rect;
        let spot = |x: f32, y: f32, w: f32| egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, 28.0)));
        let (start, below) = if width < ROOMY {
            (spot(rect.left() + PAD, rect.bottom() - 38.0, 62.0), rect.bottom() - 38.0)
        } else {
            (spot(rect.right() - PAD - 62.0, rect.top() + 12.0, 62.0), rect.top() + 43.0)
        };
        ui.scope_builder(start.layout(Layout::left_to_right(Align::Center)), |ui| {
            let (words, fill, color) = if on { ("Stop", PINK(), BG0()) } else { ("Start", BG3(), TEXT()) };
            let button = egui::Button::new(RichText::new(words).font(font_semi(12.5)).color(color))
                .fill(fill)
                .corner_radius(CornerRadius::same(R_SM))
                .min_size(Vec2::new(62.0, 26.0));
            let hint = "Records everything from start to stop, next to the replay buffer. Saving clips still works while it runs.";
            if ui.add(button).on_hover_text(hint).clicked() {
                self.toggle_session();
            }
        });
        let every = spot(rect.right() - PAD - EVERY, below, EVERY).layout(Layout::right_to_left(Align::Center));
        ui.scope_builder(every, |ui| {
            let every = theme::switch(ui, &mut self.cfg.session.every_game, RichText::new("Every game").font(font(12.5)));
            if every.on_hover_text("Records each game by itself, from when it opens until it closes.").changed() {
                self.cfg.save();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_full_session_tile_says_what_happens_next() {
        assert_eq!(full_session_text(None, false, true), "One long video, start to stop.");
        assert_eq!(full_session_text(None, true, true), "Starts with your next game.");
        assert_eq!(full_session_text(None, true, false), "Needs the replay buffer on.");
        let on = full_session_text(Some((754.0, 1_200_000_000)), true, true);
        assert!(on.contains("12:34") && on.contains("GB"), "{on}");
    }
}
