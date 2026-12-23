use super::*;
use crate::config::{RECOVERED_PREFIX, SESSION_PREFIX};
use crate::recorder::Recorded;
use crate::webcam::now;

const GB: u64 = 1_000_000_000;

#[derive(Default)]
pub(super) struct SessionState {
    since: Option<Instant>,
    pub part_from: Option<f64>,
    started_buffer: bool,
    game: Option<String>,
    held: Option<String>,
    marks: Vec<f64>,
    recovering: Arc<Mutex<Vec<Recorded>>>,
}

pub(super) fn leftovers(clips_dir: &Path) -> Vec<PathBuf> {
    let staging = clips_dir.join(crate::config::REPLAYS_DIR);
    let files = |dir: &Path| std::fs::read_dir(dir).map_or_default(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>());
    let ours = |p: &PathBuf| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        [SESSION_PREFIX, RECOVERED_PREFIX].iter().any(|start| name.starts_with(start))
    };
    let mut found: Vec<PathBuf> = files(&staging).into_iter().filter(ours).collect();
    found.extend(files(&staging.join("sessions")));
    found.retain(|p| crate::library::is_video(p));
    found
}

fn recover(path: &Path) -> Option<Recorded> {
    let name = path.file_stem()?.to_string_lossy();
    let rescued = |path: PathBuf, seconds: f64| Recorded { path, started: None, seconds, tracks: vec![], more: false };
    if name.starts_with(RECOVERED_PREFIX) {
        return Some(rescued(path.to_path_buf(), crate::media::probe(path)?.duration));
    }
    let fixed = path.with_file_name(format!("Fixing_{name}.mp4"));
    let made = crate::process::command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y", "-i"])
        .arg(path)
        .args(["-map", "0", "-c", "copy"])
        .arg(&fixed)
        .status()
        .is_ok_and(|s| s.success());
    let seconds = crate::media::probe(&fixed).map(|p| p.duration).filter(|d| made && *d > 0.5);
    let Some(seconds) = seconds else {
        let _ = std::fs::remove_file(&fixed);
        return None;
    };
    let done = path.with_file_name(format!("{RECOVERED_PREFIX}{name}.mp4"));
    std::fs::rename(&fixed, &done).ok()?;
    let _ = std::fs::remove_file(path);
    Some(rescued(done, seconds))
}

impl App {
    pub(super) fn recover_sessions(&self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let (done, ctx) = (self.session.recovering.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            for part in files.iter().filter_map(|f| recover(f)) {
                if let Ok(mut d) = done.lock() {
                    d.push(part);
                }
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn in_session(&self) -> bool {
        self.session.since.is_some()
    }

    pub(super) fn session_length(&self) -> Option<f64> {
        self.session.since.map(|s| s.elapsed().as_secs_f64())
    }

    pub(super) fn toggle_session(&mut self) {
        if self.in_session() {
            self.session.held = self.games.game_now();
            self.stop_session();
        } else {
            self.start_session(None);
        }
    }

    fn start_session(&mut self, game: Option<String>) {
        let floor = u64::from(self.cfg.session.min_free_gb) * GB;
        self.refresh_disk(true);
        if let Some((free, _)) = self.health.disk
            && free < floor + GB
        {
            self.toast(format!("Only {} free, so recording didn't start. The limit is in Settings › Recording.", human_size(free)), RED());
            return;
        }
        let started_buffer = !self.rec.is_running();
        if started_buffer {
            self.start_buffer();
            if !self.rec.is_running() {
                return;
            }
        }
        self.session = SessionState {
            since: Some(Instant::now()),
            started_buffer,
            game: game.or_else(|| self.games.game_now()),
            recovering: self.session.recovering.clone(),
            marks: self.session.marks.iter().copied().filter(|m| now() - m < 86_400.0).collect(),
            ..Default::default()
        };
        log::info("Session", "Recording started");
        self.toast("Recording…", PINK());
        if self.cfg.session.notify {
            self.announce("Recording started", self.session.game.as_deref().unwrap_or("Your desktop"), true);
        }
    }

    pub(super) fn stop_session(&mut self) {
        if self.session.since.take().is_none() {
            return;
        }
        log::info("Session", "Recording stopping");
        self.rec.finish_recording();
        self.toast("Finishing the recording…", BLUE());
        if std::mem::take(&mut self.session.started_buffer) {
            if self.games_only() {
                self.auto.started = true;
            } else if !self.cfg.autostart_buffer {
                self.rec.stop();
            }
        }
    }

    pub(super) fn mark_session(&mut self, at: Instant) {
        if self.in_session() {
            self.session.marks.push(now() - at.elapsed().as_secs_f64());
        }
    }

    pub(super) fn poll_session(&mut self, ctx: &egui::Context) {
        let recovered = self.session.recovering.lock().map_or_default(|mut r| std::mem::take(&mut *r));
        for part in recovered {
            self.on_recorded(part);
            self.toast("Recovered a recording that was cut off", GREEN());
        }
        let game = self.games.game_now();
        if self.session.held.is_some() && game != self.session.held && self.games.game_within(Duration::from_secs(60)) != self.session.held
        {
            self.session.held = None;
        }
        let Some(since) = self.session.since else {
            if self.records_every_game()
                && self.session.held.is_none()
                && self.rec.is_running()
                && let Some(game) = game
            {
                self.start_session(Some(game.clone()));
                if !self.in_session() {
                    self.session.held = Some(game);
                }
            }
            return;
        };
        ctx.request_repaint_after(Duration::from_secs(1));
        if game.is_some() {
            self.session.game = game;
        }
        let s = self.cfg.session.clone();
        if self.rec.is_running() {
            if !self.rec.recording() {
                let include = if s.include_replay && self.session.part_from.is_none() { self.replay_secs() } else { 1 };
                self.rec.record(include, s.split_minutes);
                self.session.part_from = Some(now() - f64::from(include));
            }
        } else if self.health.restart_at.is_none() {
            self.session.since = None;
            self.toast("Recording stopped, because the recorder did", RED());
            return;
        }
        let gone = self.session.game.is_some()
            && self.games.game_within(Duration::from_secs(u64::from(self.cfg.game_stop_delay.max(10)))).is_none();
        let low = self.health.disk.is_some_and(|(free, _)| free < u64::from(s.min_free_gb) * GB);
        let why = if s.stop_with_game && gone {
            Some("The game closed")
        } else if s.max_minutes > 0 && since.elapsed() >= Duration::from_secs(u64::from(s.max_minutes) * 60) {
            Some("It reached the length you set")
        } else if low {
            Some("The drive is nearly full")
        } else {
            None
        };
        if let Some(why) = why {
            self.session.held = self.games.game_now();
            self.stop_session();
            if s.notify {
                self.announce("Recording stopped", why, false);
            }
        }
    }

    pub(super) fn session_failed(&mut self, why: String) {
        log::error("Session", log::failure(&why));
        if self.session.since.take().is_some() {
            self.rec.finish_recording();
        }
        self.toast(why.clone(), RED());
        if self.cfg.session.notify {
            self.announce("Recording stopped", &why, false);
        }
    }

    pub(super) fn on_recorded(&mut self, part: Recorded) {
        if !part.path.exists() {
            return;
        }
        let game = self.session.game.clone().unwrap_or_else(|| if part.tracks.is_empty() { "Unsorted".into() } else { "Desktop".into() });
        let marks = match part.started {
            Some(from) => self.session.marks.iter().map(|m| from + part.seconds - m).filter(|d| (0.0..=part.seconds).contains(d)).collect(),
            None => vec![],
        };
        let Some((path, size)) = self.store_clip(&part.path, &game, " session") else { return };
        log::info("Session", format!("Recording saved | {} | {} tracks", human_size(size), part.tracks.len()));
        self.lib.add_new(&path, ClipMeta { game: game.clone(), tracks: part.tracks, marks, session: true, ..Default::default() });
        if let Some(from) = part.started {
            self.cut_cam_for(&path, cam::CamTime::Started(from));
            self.save_buttons_for(&path, cam::CamTime::Started(from));
            if part.more {
                self.session.part_from = Some(from + part.seconds);
            } else if !self.in_session() {
                self.session.part_from = None;
            }
        }
        let text = format!("{game} · {} · {}", media::human_time(part.seconds), human_size(size));
        self.toast(format!("Recording saved · {text}"), GREEN());
        if self.cfg.session.notify && !part.more {
            self.announce("Recording saved", &text, false);
        }
        self.run_cleanup();
        self.refresh_disk(true);
    }

    pub(super) fn session_button(&mut self, ui: &mut egui::Ui, width: f32) {
        let on = self.in_session();
        let text = match self.session_length() {
            Some(secs) => format!("Stop · {} · {}", media::clock(secs), human_size(self.rec.recorded_bytes())),
            None => "Record full session".into(),
        };
        let (fill, color) = if on { (PINK(), BG0()) } else { (BG3(), TEXT()) };
        let button =
            egui::Button::new(RichText::new(text).font(font_semi(12.5)).color(color)).fill(fill).corner_radius(CornerRadius::same(R_SM));
        let hint = "Records everything from start to stop, next to the replay buffer. Saving clips still works while it runs.";
        if ui.add_sized([width, 28.0], button).on_hover_text(hint).clicked() {
            self.toggle_session();
        }
        if on {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    pub(super) fn session_card(&mut self, ui: &mut egui::Ui) {
        let include = cfg!(windows);
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, "Full session recording");
            let s = &mut self.cfg.session;
            theme::switch(ui, &mut s.every_game, "Record every game from start to finish");
            theme::switch(ui, &mut s.stop_with_game, "Stop recording when the game closes");
            if include {
                theme::switch(ui, &mut s.include_replay, "Begin with what the replay buffer already has");
            }
            theme::switch(ui, &mut s.notify, "Tell me when recording starts and stops");
            ui.add_space(6.0);
            egui::Grid::new("session").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                let minutes = |v: f64, off: &str| match v as u32 {
                    0 => off.to_string(),
                    m if m % 60 == 0 => format!("{} h", m / 60),
                    m => format!("{m} min"),
                };
                ui.label("New file every");
                ui.add(egui::DragValue::new(&mut s.split_minutes).range(0..=720).custom_formatter(|v, _| minutes(v, "one long file")));
                ui.end_row();
                ui.label("Stop after");
                ui.add(egui::DragValue::new(&mut s.max_minutes).range(0..=1440).custom_formatter(|v, _| minutes(v, "no limit")));
                ui.end_row();
                ui.label("Stop when free space is under");
                ui.add(egui::DragValue::new(&mut s.min_free_gb).range(1..=500).suffix(" GB"));
                ui.end_row();
            });
            let (w, h) = self.record_size();
            let gb = self.cfg.fps as f64 * w * h * self.cfg.quality.bpp() * self.cfg.codec.efficiency() / 8.0 * 3600.0 / 1e9;
            settings::hint(
                ui,
                &format!(
                    "Up to about {gb:.0} GB an hour at your settings. It uses the same picture as the replay buffer, so recording costs almost nothing extra. Recordings are kept out of auto-cleanup unless you say otherwise in Clips & storage. If your PC crashes, MimiClip picks up what was recorded next time it opens."
                ),
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_our_unfinished_recordings() {
        let dir = std::env::temp_dir().join(format!("mimiclip-left-{}", std::process::id()));
        let staging = dir.join(crate::config::REPLAYS_DIR);
        std::fs::create_dir_all(staging.join("sessions")).unwrap();
        for f in ["Session_1.mp4", "Replay_1.mp4", "Session_note.txt", "sessions/Video_1.mp4"] {
            std::fs::write(staging.join(f), b"x").unwrap();
        }
        let mut names: Vec<String> = leftovers(&dir).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["Session_1.mp4", "Video_1.mp4"]);
        assert!(leftovers(&dir.join("nowhere")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_recording_cut_off_by_a_crash_plays_again() {
        if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("skipped: needs FFmpeg");
            return;
        }
        let dir = std::env::temp_dir().join(format!("mimiclip-recover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let whole = dir.join("whole.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=8"])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-g", "30", "-movflags", "+frag_keyframe+empty_moov"])
            .arg(&whole)
            .status()
            .unwrap();
        assert!(made.success());
        let bytes = std::fs::read(&whole).unwrap();
        let cut = dir.join("Session_cut.mp4");
        std::fs::write(&cut, &bytes[..bytes.len() * 7 / 10]).unwrap();
        let part = recover(&cut).unwrap();
        assert!(part.seconds > 3.0 && part.seconds < 8.0, "{}", part.seconds);
        assert!(!cut.exists() && part.path.exists());
        let junk = dir.join("Session_junk.mp4");
        std::fs::write(&junk, b"not a video").unwrap();
        assert!(recover(&junk).is_none() && junk.exists(), "a file it can't read is left alone");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
