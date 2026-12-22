//! Games only recording: the replay buffer starts when a game opens and stops a
//! while after it closes. The other choice, full desktop, records whenever the
//! buffer is on. A buffer the user starts or stops by hand is left alone until
//! the game changes.
use super::*;
use crate::config::RecordWhen;

#[derive(Default)]
pub(super) struct AutoRecord {
    /// The running buffer belongs to a game, so it stops after the game closes.
    pub started: bool,
    /// The user stopped the buffer during this game, so it isn't started again
    /// for the same game.
    pub held: Option<String>,
}

/// What the watcher sees this frame.
struct Seen {
    running: bool,
    /// The recorder is idle and ready, so the buffer can start.
    can_start: bool,
    /// The recorder crashed and MimiClip is about to restart it.
    restarting: bool,
    /// The game running now.
    game: Option<String>,
    /// The game running now, or one that closed within the stop delay.
    recent: Option<String>,
    /// How long ago a game was seen.
    last_seen: Option<Duration>,
    delay: Duration,
    /// A clip is being saved.
    saving: bool,
}

#[derive(Debug, PartialEq)]
enum Step {
    Nothing,
    Start(String),
    Stop,
    /// Look again after this long.
    Check(Duration),
}

impl AutoRecord {
    fn next(&mut self, s: Seen) -> Step {
        if let Some(held) = &self.held
            && (s.recent.is_none() || s.game.as_ref().is_some_and(|g| g != held))
        {
            self.held = None;
        }
        if !s.running {
            if s.restarting {
                return Step::Nothing;
            }
            self.started = false;
            return match s.game {
                Some(game) if self.held.is_none() && s.can_start => Step::Start(game),
                _ => Step::Nothing,
            };
        }
        if !self.started {
            return Step::Nothing;
        }
        if s.recent.is_some() {
            return match (s.game, s.last_seen) {
                (None, Some(seen)) => Step::Check(s.delay.saturating_sub(seen) + Duration::from_secs(1)),
                _ => Step::Nothing,
            };
        }
        if s.saving {
            return Step::Check(Duration::from_secs(1));
        }
        self.started = false;
        Step::Stop
    }
}

const DELAYS: [u32; 6] = [0, 30, 60, 120, 300, 600];

fn delay_label(secs: u32) -> String {
    match secs {
        0 => "Stop right away".into(),
        s if s < 60 => format!("{s} s"),
        s => format!("{} min", s / 60),
    }
}

impl App {
    pub(super) fn games_only(&self) -> bool {
        self.cfg.record_when == RecordWhen::GamesOnly
    }

    fn stop_delay(&self) -> Duration {
        Duration::from_secs(u64::from(self.cfg.game_stop_delay))
    }

    /// The user started or stopped the buffer themselves.
    pub(super) fn buffer_toggled_by_hand(&mut self, started: bool) {
        if !self.games_only() {
            self.auto = AutoRecord::default();
        } else if started {
            // Started during a game, it stops with the game. Started on the
            // desktop, it runs until the user stops it.
            self.auto = AutoRecord { started: self.games.game_now().is_some(), held: None };
        } else {
            self.auto = AutoRecord { started: false, held: self.games.game_within(self.stop_delay()) };
        }
    }

    /// Starts and stops the buffer with games. Cheap enough to run every frame.
    pub(super) fn auto_record(&mut self, ctx: &egui::Context) {
        if !self.games_only() || !self.buffer_autostarted {
            self.auto = AutoRecord::default();
            return;
        }
        let delay = self.stop_delay();
        let seen = Seen {
            running: self.rec.is_running(),
            can_start: matches!(self.rec.state, RecState::Idle) && self.engine_ready(),
            restarting: self.health.restart_at.is_some(),
            game: self.games.game_now(),
            recent: self.games.game_within(delay),
            last_seen: self.games.game_last_seen(),
            delay,
            saving: self.rec.save_pending(),
        };
        match self.auto.next(seen) {
            Step::Nothing => {}
            Step::Check(after) => ctx.request_repaint_after(after),
            Step::Start(game) => {
                log::info("Recorder", "A game is running, starting the replay buffer");
                self.start_buffer();
                if self.rec.is_running() {
                    self.auto.started = true;
                    if self.cfg.game_record_notify {
                        self.announce(&format!("Recording {game}"), "MimiClip started the replay buffer for this game.", true);
                    }
                }
            }
            Step::Stop => {
                log::info("Recorder", "No game running, stopping the replay buffer");
                self.rec.stop();
                if self.cfg.game_record_notify {
                    self.announce("Replay buffer stopped", "No game is running. MimiClip starts recording again when you open one.", true);
                }
            }
        }
    }

    /// Settings › Recording › When to record.
    pub(super) fn when_to_record_card(&mut self, ui: &mut egui::Ui) {
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "When to record");
            let before = self.cfg.record_when;
            ui.radio_value(&mut self.cfg.record_when, RecordWhen::Always, "Full desktop: whenever the replay buffer is on");
            ui.radio_value(&mut self.cfg.record_when, RecordWhen::GamesOnly, "Games only: start when a game opens, stop after it closes");
            if before != self.cfg.record_when {
                // A buffer that's already running stops once no game is.
                self.auto = AutoRecord { started: self.games_only() && self.rec.is_running(), held: None };
            }
            if !self.games_only() {
                settings::hint(ui, "Full desktop records everything on screen, games or not, from when the buffer starts until you stop it.");
                return;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("After the game closes,");
                egui::ComboBox::from_id_salt("game-stop-delay")
                    .width(150.0)
                    .selected_text(match self.cfg.game_stop_delay {
                        0 => delay_label(0),
                        s => format!("keep {}", delay_label(s)),
                    })
                    .show_ui(ui, |ui| {
                        for s in DELAYS {
                            let label = if s == 0 { delay_label(0) } else { format!("Keep recording {}", delay_label(s)) };
                            ui.selectable_value(&mut self.cfg.game_stop_delay, s, label);
                        }
                    });
            });
            ui.checkbox(&mut self.cfg.game_record_notify, "Tell me when recording starts and stops");
            settings::hint(
                ui,
                if cfg!(windows) {
                    "A game counts when it's one of your games in Settings › Games, is installed in a games folder (Steam, Epic Games, Riot Games, Xbox and the like), runs on a game engine or fills the screen. A game you switch away from keeps recording while it runs. If yours isn't picked up, add it in Settings › Games."
                } else {
                    "A game counts when it's one of your games in Settings › Games, a Steam, Lutris, Heroic or other Wine / Proton game, or a native game that works the graphics card hard. If yours isn't picked up, add it in Settings › Games."
                },
            );
            ui.add_space(4.0);
            let status = match (self.rec.is_running(), self.games.game_now(), &self.auto.held) {
                (true, Some(g), _) => format!("Recording {g}"),
                (true, None, _) if self.auto.started => "Recording · stops once the game has closed".to_string(),
                (true, None, _) => "Recording · you started the buffer, so it runs until you stop it".to_string(),
                (false, _, Some(g)) => format!("Paused until {g} closes, because you stopped the buffer"),
                (false, _, None) => "Waiting for a game".to_string(),
            };
            ui.label(RichText::new(status).font(font(12.0)).color(FAINT()));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_read_naturally() {
        assert_eq!(delay_label(0), "Stop right away");
        assert_eq!(delay_label(30), "30 s");
        assert_eq!(delay_label(120), "2 min");
    }
}

#[cfg(test)]
mod decide {
    use super::*;

    const DELAY: Duration = Duration::from_secs(120);

    fn seen(running: bool, game: Option<&str>, recent: Option<&str>) -> Seen {
        Seen {
            running,
            can_start: !running,
            restarting: false,
            game: game.map(Into::into),
            recent: recent.or(game).map(Into::into),
            last_seen: recent.or(game).map(|_| if game.is_some() { Duration::ZERO } else { Duration::from_secs(30) }),
            delay: DELAY,
            saving: false,
        }
    }

    #[test]
    fn starts_when_a_game_opens_and_stops_after_it_closes() {
        let mut auto = AutoRecord::default();
        assert_eq!(auto.next(seen(false, None, None)), Step::Nothing);
        assert_eq!(auto.next(seen(false, Some("VALORANT"), None)), Step::Start("VALORANT".into()));
        auto.started = true;
        assert_eq!(auto.next(seen(true, Some("VALORANT"), None)), Step::Nothing);
        // Closed 30 s ago: keep recording, look again when the delay is up.
        assert_eq!(auto.next(seen(true, None, Some("VALORANT"))), Step::Check(Duration::from_secs(91)));
        assert_eq!(auto.next(seen(true, None, None)), Step::Stop);
        assert!(!auto.started);
    }

    #[test]
    fn waits_for_a_save_before_stopping() {
        let mut auto = AutoRecord { started: true, held: None };
        assert_eq!(auto.next(Seen { saving: true, ..seen(true, None, None) }), Step::Check(Duration::from_secs(1)));
        assert_eq!(auto.next(seen(true, None, None)), Step::Stop);
    }

    #[test]
    fn leaves_a_buffer_started_by_hand_alone() {
        let mut auto = AutoRecord::default();
        assert_eq!(auto.next(seen(true, None, None)), Step::Nothing);
    }

    #[test]
    fn a_buffer_stopped_by_hand_stays_off_for_that_game() {
        let mut auto = AutoRecord { started: false, held: Some("VALORANT".into()) };
        assert_eq!(auto.next(seen(false, Some("VALORANT"), None)), Step::Nothing);
        // Another game starts it again.
        assert_eq!(auto.next(seen(false, Some("Fortnite"), None)), Step::Start("Fortnite".into()));
        // So does the same game once it has closed.
        let mut auto = AutoRecord { started: false, held: Some("VALORANT".into()) };
        assert_eq!(auto.next(seen(false, None, None)), Step::Nothing);
        assert_eq!(auto.next(seen(false, Some("VALORANT"), None)), Step::Start("VALORANT".into()));
    }

    #[test]
    fn a_crash_restart_keeps_the_buffer_tied_to_the_game() {
        let mut auto = AutoRecord { started: true, held: None };
        let crashed = Seen { restarting: true, can_start: false, ..seen(false, Some("VALORANT"), None) };
        assert_eq!(auto.next(crashed), Step::Nothing);
        assert!(auto.started);
    }

    #[test]
    fn needs_a_ready_recorder() {
        let mut auto = AutoRecord::default();
        assert_eq!(auto.next(Seen { can_start: false, ..seen(false, Some("VALORANT"), None) }), Step::Nothing);
    }
}
