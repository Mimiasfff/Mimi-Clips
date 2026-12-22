use super::*;
use crate::config::BatchSettings;
use crate::export::{self, ExportSettings, Fps, Preset, Res};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct BatchState {
    dialog: Option<Vec<PathBuf>>,
    queue: VecDeque<PathBuf>,
    active: Option<Active>,
    settings: BatchSettings,
    total: usize,
    made: Vec<PathBuf>,
    bytes: u64,
    failed: Vec<(String, String)>,
}

struct Active {
    title: String,
    job: export::Job,
}

fn sized(preset: usize, custom_mb: f64) -> Preset {
    crate::editor::presets(custom_mb).get(preset).map_or(Preset::High, |p| p.1)
}

impl App {
    pub(super) fn open_batch(&mut self, paths: Vec<PathBuf>) {
        self.batch.dialog = Some(paths);
    }

    fn batch_settings(&self, clip: &Clip, b: &BatchSettings) -> ExportSettings {
        ExportSettings {
            gif: b.gif.then(|| self.cfg.gif.clone()),
            res: b.res,
            fps: b.fps,
            encoder_key: self.cfg.export_encoder.clone(),
            name: crate::editor::export_name(&self.cfg, clip),
            ..self.copy_settings(clip, sized(b.preset, b.custom_mb), b.codec)
        }
    }

    fn start_batch(&mut self, paths: Vec<PathBuf>) {
        if self.batch.active.is_none() && self.batch.queue.is_empty() {
            self.batch = BatchState::default();
        }
        self.batch.settings = self.cfg.batch.clone();
        let new: Vec<PathBuf> = paths.into_iter().filter(|p| !self.batch.queue.contains(p)).collect();
        self.batch.total += new.len();
        self.batch.queue.extend(new);
        log::info("Export", format!("Batch of {} clips", self.batch.total));
    }

    pub(super) fn poll_batch(&mut self) {
        let done = self.batch.active.as_ref().and_then(|a| a.job.status.lock().ok()?.done.clone());
        if let (Some(result), true) = (done, self.batch.active.is_some()) {
            let title = self.batch.active.take().map_or_default(|a| a.title);
            match result {
                Ok((path, bytes)) => {
                    self.lib.show_file(&path);
                    let hook = self.batch.settings.post_to.clone();
                    if self.batch.settings.post && !hook.is_empty() {
                        self.queue_post(path.clone(), hook, None);
                    }
                    self.batch.made.push(path);
                    self.batch.bytes += bytes;
                }
                Err(e) => self.batch.failed.push((title, e)),
            }
            if self.batch.queue.is_empty() {
                self.finish_batch();
            }
        }
        if self.batch.active.is_none()
            && let Some(path) = self.batch.queue.pop_front()
        {
            let clip = self.lib.clips.iter().find(|c| c.path == path).cloned();
            let title = clip.as_ref().map_or_default(|c| c.title());
            let job = clip.and_then(|clip| {
                let s = self.batch_settings(&clip, &self.batch.settings);
                let out = export::output_path(&self.cfg.clips_dir, &s.name, if s.gif.is_some() { "gif" } else { "mp4" });
                self.start_copy(&clip, &s, out, "the export")
            });
            match job {
                Some(job) => self.batch.active = Some(Active { title, job }),
                None => {
                    self.batch.failed.push((title, "It couldn't be started.".into()));
                    if self.batch.queue.is_empty() {
                        self.finish_batch();
                    }
                }
            }
        }
        if self.batch.active.is_some() || !self.batch.queue.is_empty() {
            self.ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn finish_batch(&mut self) {
        let (made, failed) = (self.batch.made.len(), self.batch.failed.len());
        log::info("Export", format!("Batch finished | {made} made | {failed} failed"));
        let plural = |n: usize| if n == 1 { "clip" } else { "clips" };
        if made > 0 {
            let text = format!("Exported {made} {} · {}", plural(made), human_size(self.batch.bytes));
            self.toast(text.clone(), GREEN());
            if !self.window_focused {
                self.announce("Exports ready", &text, false);
            }
            if self.cfg.reveal_after_export
                && let Some(p) = self.batch.made.last()
            {
                reveal(p);
            }
        }
        if let Some((title, e)) = self.batch.failed.first() {
            let more = if failed > 1 { format!(" and {} more", failed - 1) } else { String::new() };
            self.toast(format!("Couldn't export \u{201c}{title}\u{201d}{more}: {e}"), RED());
        }
    }

    fn stop_batch(&mut self) {
        self.batch.queue.clear();
        if let Some(a) = self.batch.active.take() {
            a.job.cancel();
        }
        let made = self.batch.made.len();
        self.toast(if made > 0 { format!("Stopped. {made} were already done.") } else { "Stopped exporting".into() }, DIM());
        self.batch = BatchState::default();
    }

    pub(super) fn batch_progress(&mut self, ui: &mut egui::Ui) {
        let Some(a) = &self.batch.active else { return };
        let p = a.job.status.lock().map_or(0.0, |s| s.progress);
        let at = self.batch.total - self.batch.queue.len();
        let mut stop = false;
        ui.horizontal(|ui| {
            theme::pill(ui, &format!("Exporting {at} of {} · {} · {:.0} %", self.batch.total, a.title, p * 100.0), BG0(), BLUE());
            stop = theme::ghost_button(ui, "Stop").clicked();
        });
        ui.add_space(10.0);
        if stop {
            self.stop_batch();
        }
    }

    pub(super) fn batch_dialog(&mut self, ctx: &egui::Context) {
        let Some(paths) = self.batch.dialog.take() else { return };
        let clips: Vec<Clip> = self.lib.clips.iter().filter(|c| paths.contains(&c.path) && !c.is_shot).cloned().collect();
        let skipped = paths.len() - clips.len();
        let channels: Vec<(String, String)> = self.cfg.post.channels.iter().map(|c| (posting::id_of(c), c.name.clone())).collect();
        let (mut keep, mut go) = (!clips.is_empty(), false);
        let before = self.cfg.batch.clone();
        egui::Modal::new(egui::Id::unique("batch-export")).show(ctx, |ui| {
            ui.set_width(460.0);
            let n = clips.len();
            ui.label(RichText::new(format!("Export {n} {}", if n == 1 { "clip" } else { "clips" })).font(font_bold(18.0)));
            let length: f64 = clips.iter().map(Clip::duration).sum();
            let size: u64 = clips.iter().map(|c| c.size).sum();
            ui.label(RichText::new(format!("{} · {}", crate::media::human_time(length), human_size(size))).color(DIM()));
            if skipped > 0 {
                settings::hint(ui, "Screenshots are left out.");
            }
            ui.add_space(10.0);
            self.batch_options(ui, &channels);
            if !self.cfg.batch.gif {
                let fits: f64 = match sized(self.cfg.batch.preset, self.cfg.batch.custom_mb) {
                    Preset::Target(mb) => mb * n as f64,
                    _ => 0.0,
                };
                if fits > 0.0 {
                    settings::hint(ui, &format!("Up to {fits:.0} MB altogether."));
                }
            }
            settings::hint(ui, "They're made one after another and saved in Exports. The originals aren't changed.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                go = theme::primary_button(ui, "Export", BLUE(), n > 0).clicked();
                if theme::ghost_button(ui, "Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    keep = false;
                }
            });
        });
        if self.cfg.batch != before {
            self.cfg.save();
        }
        if go {
            self.start_batch(clips.into_iter().map(|c| c.path).collect());
            self.selected.clear();
        } else if keep {
            self.batch.dialog = Some(paths);
        }
    }

    fn batch_options(&mut self, ui: &mut egui::Ui, channels: &[(String, String)]) {
        let b = &mut self.cfg.batch;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut b.gif, false, "Video");
            ui.selectable_value(&mut b.gif, true, "GIF");
        });
        ui.add_space(6.0);
        if b.gif {
            crate::editor::gif_controls(ui, &mut self.cfg.gif, "batch-gif");
        } else {
            egui::Grid::new("batch").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                let list = crate::editor::presets(b.custom_mb);
                ui.label("Quality");
                egui::ComboBox::from_id_salt("batch-preset")
                    .width(240.0)
                    .selected_text(list.get(b.preset).map_or("High", |p| p.0))
                    .show_ui(ui, |ui| {
                        for (i, (name, _, hint)) in list.iter().enumerate() {
                            ui.selectable_value(&mut b.preset, i, *name).on_hover_text(*hint);
                        }
                    });
                ui.end_row();
                if b.preset + 1 == list.len() {
                    ui.label("Each up to");
                    ui.add(egui::DragValue::new(&mut b.custom_mb).range(1.0..=4000.0).suffix(" MB"));
                    ui.end_row();
                }
                ui.label("Codec");
                egui::ComboBox::from_id_salt("batch-codec").width(240.0).selected_text(b.codec.label()).show_ui(ui, |ui| {
                    for c in Codec::ALL {
                        ui.selectable_value(&mut b.codec, c, c.label());
                    }
                });
                ui.end_row();
                ui.label("Resolution");
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("batch-res").width(116.0).selected_text(b.res.label()).show_ui(ui, |ui| {
                        for r in Res::ALL {
                            ui.selectable_value(&mut b.res, r, r.label());
                        }
                    });
                    egui::ComboBox::from_id_salt("batch-fps").width(116.0).selected_text(b.fps.label()).show_ui(ui, |ui| {
                        for f in Fps::ALL {
                            ui.selectable_value(&mut b.fps, f, f.label());
                        }
                    });
                });
                ui.end_row();
            });
        }
        if self.cfg.post.enabled && !channels.is_empty() {
            let b = &mut self.cfg.batch;
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                theme::switch(ui, &mut b.post, "Then post them to");
                if !channels.iter().any(|(id, _)| *id == b.post_to) {
                    b.post_to.clone_from(&channels[0].0);
                }
                let name = channels.iter().find(|(id, _)| *id == b.post_to).map_or("", |(_, name)| name);
                egui::ComboBox::from_id_salt("batch-post").width(200.0).selected_text(name).show_ui(ui, |ui| {
                    for (id, name) in channels {
                        ui.selectable_value(&mut b.post_to, id.clone(), name);
                    }
                });
            });
        }
    }
}
