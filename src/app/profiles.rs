use super::*;
use crate::config::GameProfile;

const SETTLE: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct ProfileState {
    active: Option<GameProfile>,
    next: Option<(Option<GameProfile>, Instant)>,
    adding: String,
}

#[derive(Debug, PartialEq)]
enum Change {
    Nothing,
    Length,
    Restart,
}

fn change(old: &Config, new: &Config) -> Change {
    let shape = |c: &Config| (c.fps, c.quality, c.codec, c.show_cursor, c.max_res);
    #[cfg(windows)]
    let shape = |c: &Config| (shape(c), c.auto_size);
    if shape(old) != shape(new) {
        Change::Restart
    } else if old.replay_seconds != new.replay_seconds {
        Change::Length
    } else {
        Change::Nothing
    }
}

impl App {
    fn profile_for(&self, game: Option<&str>) -> Option<GameProfile> {
        let game = game?;
        self.cfg.game_profiles.iter().find(|p| p.enabled && p.game.eq_ignore_ascii_case(game)).cloned()
    }

    fn with(&self, profile: Option<&GameProfile>) -> Config {
        let mut cfg = self.cfg.clone();
        if let Some(p) = profile {
            p.apply(&mut cfg);
        }
        cfg
    }

    pub(super) fn recording_cfg(&self) -> Config {
        self.with(self.profiles.active.as_ref())
    }

    pub(super) fn replay_secs(&self) -> u32 {
        self.profiles.active.as_ref().and_then(|p| p.replay_seconds).unwrap_or(self.cfg.replay_seconds)
    }

    pub(super) fn short_secs(&self) -> u32 {
        self.profiles.active.as_ref().and_then(|p| p.short_save_seconds).unwrap_or(self.cfg.short_save_seconds)
    }

    fn recording_fps(&self) -> u32 {
        self.profiles.active.as_ref().and_then(|p| p.fps).unwrap_or(self.cfg.fps)
    }

    pub(super) fn recording_shape(&self) -> String {
        let fps = self.recording_fps();
        #[cfg(windows)]
        if let Some((w, h)) = self.rec.size() {
            return format!("{}p{fps}", w.min(h));
        }
        format!("{fps} fps")
    }

    pub(super) fn records_every_game(&self) -> bool {
        self.profiles.active.as_ref().and_then(|p| p.record_session).unwrap_or(self.cfg.session.every_game)
    }

    pub(super) fn use_profile_now(&mut self) {
        self.profiles.active = self.profile_for(self.games.game_now().as_deref());
        self.profiles.next = None;
    }

    pub(super) fn sync_profile(&mut self, ctx: &egui::Context) {
        if self.cfg.game_profiles.is_empty() && self.profiles.active.is_none() {
            return;
        }
        let stay = Duration::from_secs(u64::from(self.cfg.game_stop_delay.max(30)));
        let game = self.games.game_within(stay);
        let want = self.profile_for(game.as_deref());
        if want == self.profiles.active {
            self.profiles.next = None;
            return;
        }
        let since = match &self.profiles.next {
            Some((next, since)) if *next == want => *since,
            _ => {
                self.profiles.next = Some((want.clone(), Instant::now()));
                Instant::now()
            }
        };
        if since.elapsed() < SETTLE || self.rec.save_pending() || self.in_session() {
            ctx.request_repaint_after(SETTLE);
            return;
        }
        let (old, new) = (self.recording_cfg(), self.with(want.as_ref()));
        log::info("Recorder", if want.is_some() { "Using this game's own settings" } else { "Back to the usual settings" });
        self.profiles.active = want;
        self.profiles.next = None;
        if !self.rec.is_running() {
            return;
        }
        let restart = match change(&old, &new) {
            Change::Nothing => false,
            Change::Length => !self.rec.keep(new.replay_seconds),
            Change::Restart => true,
        };
        if restart {
            self.rec.stop();
            self.start_buffer();
        }
    }

    pub(super) fn profiles_card(&mut self, ui: &mut egui::Ui) {
        let mut known: Vec<String> = self.lib.games(false).into_iter().map(|(g, _)| g).collect();
        known.extend(self.cfg.custom_games.iter().map(|g| g.name.clone()));
        known.extend(self.games.game_now());
        known.sort_by_key(|g| g.to_lowercase());
        known.dedup();
        known.retain(|g| {
            !matches!(g.as_str(), "Desktop" | "Unsorted") && !self.cfg.game_profiles.iter().any(|p| p.game.eq_ignore_ascii_case(g))
        });
        let active = self.profiles.active.as_ref().map(|p| p.game.clone());
        let base = self.cfg.clone();
        settings::card(ui, "Settings per game", |ui| {
            settings::hint(
                ui,
                "Give a game its own replay length, quality and more. Anything you leave off follows your usual settings. They're used while the game runs.",
            );
            let mut remove = None;
            for (i, p) in self.cfg.game_profiles.iter_mut().enumerate() {
                ui.add_space(6.0);
                egui::Frame::new().fill(BG0()).corner_radius(theme::corner(R_MD)).inner_margin(12.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        theme::switch(ui, &mut p.enabled, RichText::new(&p.game).font(font_semi(14.0)));
                        if active.as_deref() == Some(p.game.as_str()) {
                            theme::pill(ui, "In use", BG0(), GREEN());
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::ghost_button(ui, "Remove").clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                    ui.add_enabled_ui(p.enabled, |ui| profile_options(ui, i, p, &base));
                });
            }
            if let Some(i) = remove {
                self.cfg.game_profiles.remove(i);
            }
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                let width = (ui.available_width() - 250.0).clamp(120.0, 220.0);
                let field = egui::TextEdit::singleline(&mut self.profiles.adding).hint_text("Game name").desired_width(width);
                ui.add(field.align(egui::Align2::LEFT_CENTER));
                egui::ComboBox::from_id_salt("profile-known").width(150.0).selected_text("Pick a game").show_ui(ui, |ui| {
                    for g in &known {
                        if ui.selectable_label(false, g).clicked() {
                            self.profiles.adding.clone_from(g);
                        }
                    }
                });
                let name = self.profiles.adding.trim().to_string();
                let fresh = !name.is_empty() && !self.cfg.game_profiles.iter().any(|p| p.game.eq_ignore_ascii_case(&name));
                if theme::primary_button(ui, "Add", PINK(), fresh).clicked() {
                    self.cfg.game_profiles.push(GameProfile::new(&name));
                    self.profiles.adding.clear();
                }
            });
            settings::note(
                ui,
                if cfg!(windows) {
                    "A new replay length takes effect straight away. A different quality, codec or frame rate restarts the replay buffer when the game opens."
                } else {
                    "The replay buffer restarts when a game with its own settings opens."
                },
            );
        });
    }
}

fn choice<T: Clone + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<T>,
    usual: &T,
    edit: impl FnOnce(&mut egui::Ui, &mut T),
) {
    let mut on = value.is_some();
    if theme::switch(ui, &mut on, label).changed() {
        *value = on.then(|| usual.clone());
    }
    let mut shown = value.clone().unwrap_or_else(|| usual.clone());
    ui.add_enabled_ui(on, |ui| edit(ui, &mut shown));
    if on {
        *value = Some(shown);
    }
    ui.end_row();
}

fn profile_options(ui: &mut egui::Ui, i: usize, p: &mut GameProfile, base: &Config) {
    theme::rows(ui, ("profile", i), |ui| {
        choice(ui, "Replay length", &mut p.replay_seconds, &base.replay_seconds, |ui, v| {
            ui.add(egui::Slider::new(v, 10..=600).suffix(" s").step_by(5.0));
        });
        choice(ui, "Short clip", &mut p.short_save_seconds, &base.short_save_seconds, |ui, v| {
            ui.add(egui::Slider::new(v, 5..=120).suffix(" s").step_by(5.0));
        });
        choice(ui, "Frame rate", &mut p.fps, &base.fps, |ui, v| {
            ui.horizontal(|ui| {
                for f in [30, 60, 120, 144, 165, 240] {
                    ui.selectable_value(v, f, f.to_string());
                }
            });
        });
        choice(ui, "Quality", &mut p.quality, &base.quality, |ui, v| {
            ui.horizontal(|ui| {
                for q in Quality::ALL {
                    ui.selectable_value(v, q, q.label());
                }
            });
        });
        choice(ui, "Codec", &mut p.codec, &base.codec, |ui, v| {
            ui.horizontal(|ui| {
                for c in Codec::ALL {
                    ui.selectable_value(v, c, c.label());
                }
            });
        });
        if cfg!(windows) || base.backend == Backend::Gsr {
            let name = if cfg!(windows) { "Picture size" } else { "Max resolution" };
            choice(ui, name, &mut p.max_res, &base.max_res, |ui, v| {
                ui.horizontal(|ui| {
                    for r in MaxRes::ALL {
                        ui.selectable_value(v, r, r.label());
                    }
                });
            });
        }
        choice(ui, "Mouse cursor", &mut p.show_cursor, &base.show_cursor, |ui, v| {
            theme::switch(ui, v, "Show it");
        });
        choice(ui, "Full session", &mut p.record_session, &base.session.every_game, |ui, v| {
            theme::switch(ui, v, "Record from start to finish");
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_set_changes_and_only_the_picture_needs_a_restart() {
        let base = Config { ffmpeg_encoder: "h264_amf".into(), ..Config::default() };
        let with = |p: &GameProfile| {
            let mut c = base.clone();
            p.apply(&mut c);
            c
        };
        assert_eq!(change(&base, &with(&GameProfile::new("VALORANT"))), Change::Nothing);
        let short = with(&GameProfile { replay_seconds: Some(30), ..GameProfile::new("VALORANT") });
        assert_eq!((short.replay_seconds, short.fps), (30, base.fps));
        assert_eq!(change(&base, &short), Change::Length);
        let sharp = with(&GameProfile { fps: Some(144), codec: Some(Codec::Av1), ..GameProfile::new("VALORANT") });
        assert_eq!(change(&base, &sharp), Change::Restart);
        assert_eq!(sharp.ffmpeg_encoder, "auto", "the picked encoder can't make the new codec");
        let same = with(&GameProfile { codec: Some(base.codec), ..GameProfile::new("VALORANT") });
        assert_eq!(same.ffmpeg_encoder, "h264_amf");
        #[cfg(windows)]
        {
            let full = with(&GameProfile { max_res: Some(base.max_res), ..GameProfile::new("VALORANT") });
            assert!(base.auto_size && !full.auto_size, "a size picked for a game stays put");
            assert_eq!(change(&base, &full), Change::Restart);
        }
    }
}
