use super::*;
use crate::config::{Corner, WebcamLayer};
use crate::export;
use crate::webcam::{self, Camera};

type Done = Arc<Mutex<Vec<(PathBuf, Result<WebcamLayer, String>)>>>;

#[derive(Clone, Copy)]
pub(super) enum CamTime {
    #[cfg_attr(unix, allow(dead_code))]
    Started(f64),
    Asked(f64),
}

#[derive(Default)]
pub(super) struct CamState {
    rec: webcam::CamRecorder,
    started: Option<(String, u32)>,
    off_since: Option<Instant>,
    wipe_at: Option<Instant>,
    done: Done,
    cutting: Vec<(PathBuf, Option<f64>)>,
    warned: bool,
    cameras: Arc<Mutex<Option<Vec<Camera>>>>,
    listing: bool,
}

impl CamState {
    pub fn is_cutting(&self, clip: &Path) -> bool {
        self.cutting.iter().any(|(c, _)| c == clip)
    }
}

impl App {
    pub(super) fn sync_cam(&mut self) {
        let w = &self.cfg.webcam;
        let replay = self.rec.is_running();
        self.cam.off_since = if replay { None } else { self.cam.off_since.or(Some(Instant::now())) };
        let briefly_off = self.cam.off_since.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
        let want = w.enabled && !w.device.is_empty() && (replay || (briefly_off && self.cam.started.is_some()));
        let now = Some((w.device.clone(), w.height));
        let running = self.cam.rec.running();
        if want && running && self.cam.started != now {
            self.cam.rec.stop();
            self.cam.started = None;
        } else if want && !running && replay && self.cam.rec.may_start() {
            self.cam.rec.start(w, self.replay_secs());
            self.cam.started = now;
            self.cam.wipe_at = Some(Instant::now() + Duration::from_secs(20));
        } else if !want && (running || self.cam.started.is_some()) {
            self.cam.rec.stop();
            self.cam.started = None;
            self.cam.wipe_at = Some(Instant::now() + Duration::from_secs(20));
        }
        if self.cam.wipe_at.is_some_and(|t| Instant::now() >= t) {
            if self.cam.cutting.is_empty() {
                self.cam.wipe_at = None;
                self.cam.rec.wipe();
            } else {
                self.cam.wipe_at = Some(Instant::now() + Duration::from_secs(20));
            }
        }
        if self.cam.started.is_some() && !replay {
            self.ctx.request_repaint_after(Duration::from_millis(500));
        } else if let Some(t) = self.cam.wipe_at {
            self.ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
        }
        let hold = self.cam.cutting.iter().filter_map(|(_, from)| *from).chain(self.session.part_from).reduce(f64::min);
        self.cam.rec.keep(self.replay_secs(), hold);
        let done = self.cam.done.lock().map_or_default(|mut d| std::mem::take(&mut *d));
        for (clip, r) in done {
            self.cam.cutting.retain(|(c, _)| *c != clip);
            match r {
                Ok(layer) => {
                    log::info("Webcam", "Saved the camera with the clip");
                    self.cam.warned = false;
                    self.lib.update_meta(&clip, |m| m.webcam = Some(layer));
                }
                Err(e) => {
                    log::warn("Webcam", format!("No camera for the clip: {e}"));
                    if !std::mem::replace(&mut self.cam.warned, true) {
                        self.toast(format!("The webcam wasn't saved with that clip: {e}"), PINK());
                    }
                }
            }
        }
    }

    pub(super) fn cut_cam_for(&mut self, clip: &Path, at: CamTime) {
        if !self.cfg.webcam.enabled || !self.cam.rec.running() {
            return;
        }
        let from = match at {
            CamTime::Started(t) => Some(t),
            CamTime::Asked(_) => None,
        };
        self.cam.cutting.push((clip.to_path_buf(), from));
        let (clip, done, ctx) = (clip.to_path_buf(), self.cam.done.clone(), self.ctx.clone());
        let dir = self.cam.rec.dir().to_path_buf();
        let offset = f64::from(self.cfg.webcam.offset_ms) / 1000.0;
        let layer = self.cfg.webcam.layer.clone();
        std::thread::spawn(move || {
            let r = (|| {
                let secs = crate::media::probe(&clip).map(|p| p.duration).filter(|d| *d > 0.0).ok_or("Couldn't read the clip")?;
                let start = match at {
                    CamTime::Started(t) => t,
                    CamTime::Asked(t) => t - secs,
                };
                let out = webcam::sidecar(&clip);
                webcam::cut(&dir, start + offset, secs, &out)?;
                let aspect = crate::media::probe(&out).filter(|p| p.height > 0).map_or(16.0 / 9.0, |p| p.width as f32 / p.height as f32);
                Ok(WebcamLayer { aspect, ..layer })
            })();
            if let Ok(mut d) = done.lock() {
                d.push((clip, r));
            }
            ctx.request_repaint();
        });
    }

    pub(super) fn cam_layer(&self, clip: &Clip) -> Option<export::CamLayer> {
        let layer = clip.meta.webcam.clone().filter(|l| l.show)?;
        let file = webcam::sidecar(&clip.path);
        file.is_file().then_some(export::CamLayer { file, layer })
    }

    fn list_cameras(&mut self) {
        if self.cam.listing {
            return;
        }
        self.cam.listing = true;
        let (slot, ctx) = (self.cam.cameras.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let found = webcam::cameras();
            if let Ok(mut s) = slot.lock() {
                *s = Some(found);
            }
            ctx.request_repaint();
        });
    }

    pub(super) fn webcam_card(&mut self, ui: &mut egui::Ui) {
        let cameras = self.cam.cameras.lock().ok().and_then(|c| c.clone());
        if cameras.is_some() {
            self.cam.listing = false;
        } else if self.cfg.webcam.enabled {
            self.list_cameras();
        }
        let recording = self.cam.rec.running();
        settings::card(ui, "Webcam layer", |ui| {
            theme::switch(ui, &mut self.cfg.webcam.enabled, "Record my webcam with my clips");
            settings::when(ui, self.cfg.webcam.enabled, |ui| {
                let w = &mut self.cfg.webcam;
                let mut refresh = false;
                egui::Grid::new("webcam").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                    ui.label("Camera");
                    ui.horizontal(|ui| {
                        let shown = cameras
                            .as_ref()
                            .and_then(|c| c.iter().find(|c| c.id == w.device).map(|c| c.name.clone()))
                            .unwrap_or_else(|| if w.device.is_empty() { "Pick one".into() } else { w.device.clone() });
                        egui::ComboBox::from_id_salt("webcam-device").width(260.0).selected_text(shown).show_ui(ui, |ui| match &cameras {
                            None => {
                                ui.label("Looking for cameras…");
                            }
                            Some(list) if list.is_empty() => {
                                ui.label("No camera found");
                            }
                            Some(list) => {
                                for c in list {
                                    ui.selectable_value(&mut w.device, c.id.clone(), &c.name);
                                }
                            }
                        });
                        refresh = theme::ghost_button(ui, "Refresh").clicked();
                    });
                    ui.end_row();
                    ui.label("Quality");
                    egui::ComboBox::from_id_salt("webcam-height").width(120.0).selected_text(format!("{}p", w.height)).show_ui(ui, |ui| {
                        for h in [360, 480, 720] {
                            ui.selectable_value(&mut w.height, h, format!("{h}p"));
                        }
                    });
                    ui.end_row();
                    ui.label("New clips put it");
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("webcam-corner").width(130.0).selected_text(w.layer.corner.label()).show_ui(
                            ui,
                            |ui| {
                                for c in Corner::ALL {
                                    ui.selectable_value(&mut w.layer.corner, c, c.label());
                                }
                            },
                        );
                        ui.add(egui::Slider::new(&mut w.layer.size, 0.1..=0.5).custom_formatter(|v, _| format!("{:.0}% wide", v * 100.0)));
                    });
                    ui.end_row();
                    ui.label("Timing");
                    ui.add(
                        egui::Slider::new(&mut w.offset_ms, -1000..=1000)
                            .step_by(10.0)
                            .custom_formatter(|v, _| if v == 0.0 { "as recorded".into() } else { format!("{v:+.0} ms") }),
                    );
                    ui.end_row();
                });
                theme::switch(ui, &mut w.layer.show, "Show it in exports and shares (each clip can still turn it off)");
                let (text, color) = match (&self.cam.rec.problem, recording) {
                    (_, true) => ("Recording the camera".to_string(), GREEN()),
                    (Some(p), false) => (format!("The camera didn't start: {p}"), RED()),
                    (None, false) if w.device.is_empty() => ("Pick a camera to use".to_string(), DIM()),
                    (None, false) => ("Starts with the replay buffer".to_string(), DIM()),
                };
                ui.label(RichText::new(text).color(color));
                if refresh && let Ok(mut c) = self.cam.cameras.lock() {
                    *c = None;
                    self.cam.listing = false;
                }
            });
            settings::hint(
                ui,
                "MimiClip records your camera only while the replay buffer runs, and keeps it only with the clips you save, as a small .webcam file next to each one. Nothing is uploaded. The camera's light stays on while it records. In the editor you can move it, resize it or hide it for each clip. If you react late on camera, move Timing up; if you react early, move it down.",
            );
        });
    }
}
