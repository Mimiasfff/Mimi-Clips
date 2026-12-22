use super::cam::CamTime;
use super::*;
use crate::config::PressLook;
use crate::export::PressLayer;
use crate::presses::{self, Board, KEYS, PressLog, Presses};

pub(super) struct ButtonState {
    rec: Presses,
    done: Arc<Mutex<Vec<PathBuf>>>,
    waiting: Vec<(PathBuf, f64)>,
    picking_chat: bool,
}

impl ButtonState {
    pub fn new(games: &crate::game::Watch, pad: &crate::controller::Controller) -> ButtonState {
        ButtonState { rec: Presses::start(games.playing.clone(), pad.reader()), done: Arc::default(), waiting: vec![], picking_chat: false }
    }

    pub fn is_waiting(&self, clip: &Path) -> bool {
        self.waiting.iter().any(|(c, _)| c == clip)
    }
}

fn picker(ui: &mut egui::Ui, chosen: &mut Vec<String>, enabled: bool) {
    let board = Board::new((1 << KEYS.len()) - 1, false);
    let width = ui.available_width().min(560.0);
    let (area, resp) = ui.allocate_exact_size(Vec2::new(width, width / board.aspect()), egui::Sense::click());
    let look = PressLook { opacity: if enabled { 1.0 } else { 0.4 }, ..Default::default() };
    board.paint(ui.painter(), area, &look, (presses::mask(chosen), 0));
    let under = resp.hover_pos().and_then(|p| board.key_at(area, p));
    if under.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked()
        && let Some(name) = resp.interact_pointer_pos().and_then(|p| board.key_at(area, p))
    {
        match chosen.iter().position(|k| k == name) {
            Some(i) => {
                chosen.remove(i);
            }
            None => chosen.push(name.into()),
        }
    }
}

impl App {
    pub(super) fn sync_buttons(&mut self) {
        let s = &self.cfg.presses;
        let recording = self.rec.is_running();
        let hold = self.buttons.waiting.iter().map(|(_, from)| *from).chain(self.session.part_from).reduce(f64::min);
        self.buttons.rec.sync(s, recording, self.replay_secs(), hold);
        self.controller.watch(s.enabled && s.controller && recording);
        let done = self.buttons.done.lock().map_or_default(|mut d| std::mem::take(&mut *d));
        for clip in done {
            self.buttons.waiting.retain(|(c, _)| *c != clip);
            if presses::sidecar(&clip).is_file() {
                let look = self.cfg.presses.look.clone();
                self.lib.update_meta(&clip, |m| m.presses = Some(look));
            }
        }
    }

    pub(super) fn save_buttons_for(&mut self, clip: &Path, at: CamTime) {
        let s = &self.cfg.presses;
        if !s.enabled || !self.rec.is_running() {
            return;
        }
        let (rec, done, ctx, clip) = (self.buttons.rec.clone(), self.buttons.done.clone(), self.ctx.clone(), clip.to_path_buf());
        let (shown, offset) = (if s.keyboard { presses::mask(&s.keys) } else { 0 }, f64::from(s.offset_ms) / 1000.0);
        let from = match at {
            CamTime::Started(t) => t,
            CamTime::Asked(t) => t - f64::from(self.replay_secs()) - 30.0,
        };
        self.buttons.waiting.push((clip.clone(), from));
        std::thread::spawn(move || {
            if let Some(secs) = media::probe(&clip).map(|p| p.duration).filter(|d| *d > 0.0) {
                let start = offset
                    + match at {
                        CamTime::Started(t) => t,
                        CamTime::Asked(t) => t - secs,
                    };
                if let Some(log) = rec.between(start, start + secs, shown)
                    && let Err(e) = log.write(&clip)
                {
                    log::warn("Buttons", format!("Couldn't save the buttons | {}", e.kind()));
                }
            }
            if let Ok(mut d) = done.lock() {
                d.push(clip);
            }
            ctx.request_repaint();
        });
    }

    pub(super) fn press_layer(&self, clip: &Clip) -> Option<PressLayer> {
        let look = clip.meta.presses.clone().filter(|l| l.show)?;
        Some(PressLayer { log: Arc::new(PressLog::read(&clip.path)?), look })
    }

    pub(super) fn buttons_card(&mut self, ui: &mut egui::Ui) {
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, "Button overlay");
            theme::switch(ui, &mut self.cfg.presses.enabled, "Save the buttons I press with my clips");
            settings::when(ui, self.cfg.presses.enabled, |ui| {
                let s = &mut self.cfg.presses;
                ui.horizontal(|ui| {
                    if cfg!(windows) {
                        theme::switch(ui, &mut s.keyboard, "Keyboard and mouse");
                    }
                    theme::switch(ui, &mut s.controller, "Controller");
                });
                if cfg!(windows) && s.keyboard {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.buttons.picking_chat, false, "Keys to show");
                        ui.selectable_value(&mut self.buttons.picking_chat, true, "Keys that open chat");
                    });
                    let list = if self.buttons.picking_chat { &mut s.chat_keys } else { &mut s.keys };
                    picker(ui, list, ui.is_enabled());
                    settings::hint(
                        ui,
                        if self.buttons.picking_chat {
                            "After you press one of these, nothing is saved until you press Enter or Escape, or stop typing for a while."
                        } else {
                            "Click the keys to show. Apart from your chat keys, Enter and Escape, no other key is ever looked at."
                        },
                    );
                    ui.horizontal(|ui| {
                        ui.label("Show again after");
                        ui.add(egui::Slider::new(&mut s.resume_secs, 3..=60).suffix(" s without typing"));
                    });
                    settings::hint(
                        ui,
                        "MimiClip can't tell when a game's own sign-in screen asks for a password, so turn this off before you type one inside a game.",
                    );
                    if s.chat_keys.is_empty() {
                        ui.label(RichText::new("With no chat keys picked, what you type in game chat can show up.").color(PINK()));
                    }
                }
                ui.add_space(6.0);
                ui.label(RichText::new("New clips").font(font_semi(13.0)));
                theme::switch(ui, &mut s.look.show, "Show it in exports and shares (each clip can still turn it off)");
                crate::editor::look_controls(ui, &mut s.look, "new-buttons");
                ui.horizontal(|ui| {
                    ui.label("Timing");
                    ui.add(
                        egui::Slider::new(&mut s.offset_ms, -500..=500)
                            .step_by(10.0)
                            .custom_formatter(|v, _| if v == 0.0 { "as recorded".into() } else { format!("{v:+.0} ms") }),
                    );
                });
            });
            settings::hint(
                ui,
                if cfg!(windows) {
                    "MimiClip looks at the keys you picked only while the replay buffer runs and a game is the window in front, never in other apps. They stay on this PC in a small .buttons file next to each clip."
                } else {
                    "On Linux this works with controllers. Desktops here don't let apps read the keyboard while you play. The buttons stay on this PC in a small .buttons file next to each clip."
                },
            );
        });
    }
}
