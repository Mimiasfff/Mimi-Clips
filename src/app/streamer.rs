use super::settings::{hint, note, when};
use super::*;
use crate::config::Hides;
use crate::hide::Lifted;
use crate::streaming::Watch;

pub(super) const CARD: &str = "Streamer mode";
const SHOW: &str = "Show it anyway";

pub(super) struct Streamer {
    pub watch: Watch,
    on: bool,
    open: Option<&'static str>,
    drawn: bool,
}

impl Streamer {
    pub fn new(ctx: &egui::Context, when: Hides) -> Self {
        Self { watch: Watch::start(ctx.clone(), when == Hides::Streaming), on: false, open: None, drawn: false }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn shows(&self) -> Option<Lifted> {
        (!self.on || self.open.is_some()).then(hide::lift)
    }

    fn look_at(&mut self, place: &'static str) -> Option<Lifted> {
        self.drawn |= self.open == Some(place);
        self.shows()
    }

    fn show(&mut self, place: &'static str) {
        self.open = Some(place);
        self.drawn = true;
    }

    pub fn cover(&mut self) {
        self.open = None;
    }

    pub fn end_frame(&mut self) {
        if !std::mem::take(&mut self.drawn) {
            self.cover();
        }
    }

    pub fn shows_or_card(&mut self, ui: &mut egui::Ui, place: &'static str, card: &str, what: &str) -> Option<Lifted> {
        let open = self.look_at(place);
        if open.is_none() {
            settings::card(ui, card, |ui| self.uncover(ui, place, what));
        }
        open
    }

    pub fn uncover(&mut self, ui: &mut egui::Ui, place: &'static str, what: &str) -> Option<Lifted> {
        let open = self.look_at(place);
        if open.is_none() {
            ui.horizontal_wrapped(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 28.0), Sense::hover());
                icons::paint(ui.painter(), Icon::Hidden, r.center(), 17.0, BLUE());
                ui.label(RichText::new(format!("{what} hidden while you stream.")).color(DIM()));
                if theme::mini_button(ui, SHOW).clicked() {
                    self.show(place);
                }
            });
        }
        open
    }
}

impl App {
    pub(super) fn poll_streamer(&mut self) {
        let when = self.cfg.streamer.when;
        self.streamer.watch.look(when == Hides::Streaming);
        let program = self.streamer.watch.program();
        let on = when == Hides::Always || program.is_some();
        hide::set(on);
        if on == std::mem::replace(&mut self.streamer.on, on) {
            return;
        }
        self.streamer.cover();
        log::info("App", if on { "Streamer mode is on" } else { "Streamer mode is off" });
        if on {
            self.stop_watching();
        }
        if when == Hides::Streaming {
            let text = match program {
                Some(program) => format!("{program} is open, so MimiClip hides names, messages and codes now"),
                None => "Names, messages and codes are back".into(),
            };
            self.toast(text, BLUE());
        }
    }

    pub(super) fn keeps_quiet(&self) -> bool {
        self.streamer.on && self.cfg.streamer.quiet
    }

    pub(super) fn say_who(&mut self, text: impl Into<String>, color: Color32) {
        if !self.keeps_quiet() {
            self.toast(text, color);
        }
    }

    fn why_hidden(&self) -> String {
        self.streamer.watch.program().map_or_else(|| "Streamer mode is on".into(), |p| format!("{p} is open"))
    }

    pub(super) fn curtain(&mut self, ui: &mut egui::Ui, place: &'static str) -> Option<Lifted> {
        let open = self.streamer.look_at(place);
        if open.is_some() {
            return open;
        }
        let why = self.why_hidden();
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.5 - 130.0).max(20.0));
            ui.set_max_width(460.0_f32.min(ui.available_width()));
            let (r, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 36.0, BG2());
            icons::paint(ui.painter(), Icon::Hidden, r.center(), 38.0, BLUE());
            ui.add_space(8.0);
            ui.label(RichText::new("Hidden while you stream").font(font_bold(22.0)).color(WHITE()));
            ui.label(
                RichText::new(format!("{why}, and this page shows people, messages or codes. Your viewers would see them too."))
                    .color(DIM()),
            );
            ui.add_space(12.0);
            if theme::primary_button(ui, SHOW, BLUE(), true).on_hover_text("Until you leave this page").clicked() {
                self.streamer.show(place);
            }
            ui.add_space(4.0);
            if theme::ghost_button(ui, "Change streamer mode").clicked() {
                self.open_setting(&ui.ctx().clone(), SettingsPage::General, CARD);
            }
        });
        None
    }

    pub(super) fn streamer_card(&mut self, ui: &mut egui::Ui) {
        let (on, why) = (self.streamer.on, self.why_hidden());
        settings::card(ui, "Streamer mode", |ui| {
            let s = &mut self.cfg.streamer;
            ui.label("Hide names, messages and codes in MimiClip");
            theme::segments(ui, |ui| {
                for (when, label) in [(Hides::Never, "Never"), (Hides::Streaming, "While OBS is open"), (Hides::Always, "Always")] {
                    ui.selectable_value(&mut s.when, when, label);
                }
            });
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.5, if on { GREEN() } else { FAINT() });
                let text = match (on, s.when) {
                    (true, Hides::Streaming) => format!("On right now, because {why}."),
                    (true, _) => "On right now.".into(),
                    (false, Hides::Never) => "Off.".into(),
                    (false, _) => "Off right now. It also starts with Streamlabs, XSplit and other streaming programs.".into(),
                };
                note(ui, &text);
            });
            when(ui, s.when != Hides::Never, |ui| {
                theme::switch(ui, &mut s.own, "Hide my own name and picture too");
                theme::switch(ui, &mut s.quiet, "Hold back messages about friends, chats and requests until it's off");
            });
            let login = if cfg!(windows) { "Your Windows name" } else { "Your login name" };
            hint(
                ui,
                &format!(
                    "Community, your account and your groups are covered, and friends are just called \u{201c}{}\u{201d} everywhere else. {login} disappears from folders too. You can always look behind the cover: it comes back when you leave the page. To find out if you stream, MimiClip only looks at which programs are open. Windows of other programs and videos you play aren't changed.",
                    hide::SOMEONE
                ),
            );
        });
    }
}
