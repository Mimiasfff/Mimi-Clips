//! Settings › Import, and the library banner that points to it.
use super::*;
use crate::config::ImportMode;
use crate::importer::{self, Found, Item, Job, Source};
use crate::library::ClipMeta;
use std::collections::HashSet;
use std::sync::mpsc::Receiver;

/// One source as the page shows it.
struct Summary {
    key: String,
    name: String,
    root: String,
    known: bool,
    new: usize,
    new_bytes: u64,
    all: usize,
    games: Vec<String>,
}

#[derive(Default)]
pub(super) struct ImportState {
    found: Vec<Found>,
    summary: Vec<Summary>,
    scanned: bool,
    scanning: Option<Receiver<Vec<Found>>>,
    /// Folders the user added this session.
    extra: Vec<Source>,
    /// Sources the user unticked.
    off: HashSet<String>,
    job: Option<Job>,
    /// Clips brought in, waiting to be added to the library.
    pending: Vec<(PathBuf, ClipMeta)>,
    flushed: Option<Instant>,
    /// The library banner was closed for this session.
    hidden: bool,
    message: Option<(String, bool)>,
}

fn key(s: &Source) -> String {
    format!("{}|{}", s.name, s.root.display())
}

fn folder_for(source: &str) -> String {
    format!("From {source}")
}

fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

impl App {
    /// Looks for clips from other apps, in the background.
    pub(super) fn scan_imports(&mut self, ctx: &egui::Context) {
        if self.imports.scanning.is_some() || self.imports.job.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let (clips, by_game) = (self.cfg.clips_dir.clone(), self.cfg.organize_by_game);
        let mut sources = importer::known_sources();
        sources.extend(self.imports.extra.iter().cloned());
        // Games keep the names the library already uses.
        let mut known: Vec<String> = self.lib.games(false).into_iter().map(|(g, _)| g).collect();
        known.extend(self.cfg.custom_games.iter().map(|g| g.name.clone()));
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("import-scan".into()).spawn(move || {
            let _ = tx.send(importer::find(sources, &clips, by_game, &known));
            ctx.request_repaint();
        });
        if spawned.is_ok() {
            self.imports.scanning = Some(rx);
        }
    }

    pub(super) fn poll_import(&mut self, ctx: &egui::Context) {
        if !self.imports.scanned && self.imports.scanning.is_none() && self.cfg.import.suggest {
            self.scan_imports(ctx);
        }
        if let Some(rx) = &self.imports.scanning
            && let Ok(found) = rx.try_recv()
        {
            self.imports.scanning = None;
            self.imports.scanned = true;
            let known = importer::known_sources();
            self.imports.summary = found
                .iter()
                .map(|f| Summary {
                    key: key(&f.source),
                    name: f.source.name.clone(),
                    root: f.source.root.display().to_string(),
                    known: known.contains(&f.source),
                    new: f.new_count(),
                    new_bytes: f.new_bytes(),
                    all: f.items.len(),
                    games: f.games(),
                })
                .collect();
            self.imports.found = found;
        }
        let Some(job) = &mut self.imports.job else { return };
        for (dest, item, source) in job.poll() {
            let mut meta = ClipMeta { game: item.game.clone(), imported: Some(source.clone()), ..Default::default() };
            if self.cfg.import.tag_folder {
                meta.folders.push(folder_for(&source));
            }
            self.imports.pending.push((dest, meta));
        }
        let finished = job.finished;
        if !self.imports.pending.is_empty() && (finished || self.imports.flushed.is_none_or(|t| t.elapsed() > Duration::from_secs(2))) {
            self.lib.add_many(std::mem::take(&mut self.imports.pending));
            self.imports.flushed = Some(Instant::now());
        }
        if !finished {
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        }
        let Some(job) = self.imports.job.take() else { return };
        let mut text =
            format!("Imported {} clip{} ({})", job.imported, if job.imported == 1 { "" } else { "s" }, human_size(job.done_bytes));
        if job.skipped > 0 {
            text += &format!(", {} already there", job.skipped);
        }
        if !job.failed.is_empty() {
            text += &format!(", {} couldn't be copied", job.failed.len());
        }
        if job.cancelled {
            text += ". Stopped early";
        }
        log::info("Import", &text);
        self.toast(text.clone(), if job.failed.is_empty() { GREEN() } else { PINK() });
        self.imports.message = Some((text, job.failed.is_empty()));
        self.scan_imports(ctx);
    }

    fn start_import(&mut self, ctx: &egui::Context) {
        let mut seen = HashSet::new();
        let items: Vec<(Item, String)> = self
            .imports
            .found
            .iter()
            .filter(|f| !self.imports.off.contains(&key(&f.source)))
            .flat_map(|f| f.new_items().map(|i| (i.clone(), f.source.name.clone())))
            .filter(|(i, _)| seen.insert(i.path.clone()))
            .collect();
        if items.is_empty() {
            return;
        }
        let bytes: u64 = items.iter().map(|(i, _)| i.size).sum();
        if self.cfg.import.mode == ImportMode::Copy
            && let Some((free, _)) = health::disk_space(&self.cfg.clips_dir)
            && free < bytes + 2_000_000_000
        {
            self.imports.message =
                Some((format!("Not enough space: copying these needs {}, and {} is free.", human_size(bytes), human_size(free)), false));
            return;
        }
        if self.cfg.import.tag_folder {
            let mut names: Vec<String> = items.iter().map(|(_, s)| folder_for(s)).collect();
            names.dedup();
            for n in names {
                if !self.cfg.folders.contains(&n) {
                    self.cfg.folders.push(n);
                }
            }
            self.cfg.save();
        }
        log::info("Import", format!("Importing {} clips ({}), {:?}", items.len(), human_size(bytes), self.cfg.import.mode));
        self.imports.message = None;
        self.imports.job = Some(Job::start(items, self.cfg.import.mode, ctx.clone()));
    }

    /// Library: clips from other apps were found.
    pub(super) fn import_banner(&mut self, ui: &mut egui::Ui) {
        if !self.cfg.import.suggest || self.imports.hidden || self.imports.job.is_some() {
            return;
        }
        let found: Vec<&Summary> = self.imports.summary.iter().filter(|s| s.known && s.new > 0).collect();
        let n: usize = found.iter().map(|s| s.new).sum();
        if n == 0 {
            return;
        }
        let names: Vec<String> = found.iter().map(|s| s.name.clone()).collect();
        let text = format!("Found {n} clip{} from {}. Bring them into MimiClip?", if n == 1 { "" } else { "s" }, and_list(&names));
        egui::Frame::new()
            .fill(BLUE().gamma_multiply(0.12))
            .stroke(Stroke::new(1.0, BLUE().gamma_multiply(0.5)))
            .corner_radius(CornerRadius::same(R_MD))
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(text).font(font_semi(13.0)).color(BLUE()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::ghost_button(ui, "Don't ask again").clicked() {
                            self.cfg.import.suggest = false;
                            self.cfg.save();
                            self.toast("You can import clips any time in Settings › Import", DIM());
                        }
                        if theme::ghost_button(ui, "Not now").clicked() {
                            self.imports.hidden = true;
                        }
                        if theme::ghost_button(ui, "Import…").clicked() {
                            self.view = View::Settings;
                            self.settings_page = SettingsPage::Import;
                        }
                    });
                });
            });
        ui.add_space(12.0);
    }

    pub(super) fn page_import(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if !self.imports.scanned && self.imports.scanning.is_none() {
            self.scan_imports(&ctx);
        }
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Clips from other apps");
            ui.label(
                RichText::new(
                    "Bring your clips over from Medal, SteelSeries Moments, Discord, NVIDIA, AMD, the Xbox Game Bar, OBS or Outplayed, or from any folder. They're sorted by game and keep their dates.",
                )
                .color(DIM()),
            );
            ui.add_space(10.0);
            if let Some(job) = &mut self.imports.job {
                let shown = (job.done + 1).min(job.total);
                ui.label(RichText::new(format!("Importing {shown} of {}", job.total)).font(font_semi(13.5)));
                ui.add(
                    egui::ProgressBar::new(job.done_bytes as f32 / job.total_bytes.max(1) as f32)
                        .text(format!("{} of {}", human_size(job.done_bytes), human_size(job.total_bytes)))
                        .fill(PINK()),
                );
                ui.add_space(6.0);
                if job.cancelled {
                    ui.label(RichText::new("Stopping after this clip…").color(DIM()));
                } else if theme::ghost_button(ui, "Stop").clicked() {
                    job.cancel();
                }
                return;
            }
            if self.imports.scanning.is_some() && self.imports.summary.is_empty() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Looking for clips…").color(DIM()));
                });
            } else if self.imports.summary.is_empty() {
                ui.label(RichText::new("No clips from other apps on this computer. Pick a folder to import from instead.").color(FAINT()));
            }
            for s in &self.imports.summary {
                ui.horizontal(|ui| {
                    let mut on = !self.imports.off.contains(&s.key) && s.new > 0;
                    if ui.add_enabled(s.new > 0, egui::Checkbox::without_text(&mut on)).changed() {
                        if on {
                            self.imports.off.remove(&s.key);
                        } else {
                            self.imports.off.insert(s.key.clone());
                        }
                    }
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&s.name).font(font_semi(13.5)));
                            let what = if s.new == 0 {
                                format!("all {} already in MimiClip", s.all)
                            } else {
                                format!("{} clip{} · {}", s.new, if s.new == 1 { "" } else { "s" }, human_size(s.new_bytes))
                            };
                            ui.label(RichText::new(what).color(if s.new == 0 { FAINT() } else { DIM() }));
                        });
                        let mut games = s.games.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
                        if s.games.len() > 5 {
                            games += &format!(" and {} more", s.games.len() - 5);
                        }
                        if !games.is_empty() {
                            ui.label(RichText::new(games).font(font(12.0)).color(DIM()));
                        }
                        ui.label(RichText::new(&s.root).font(mono(11.0)).color(FAINT()));
                    });
                });
                ui.add_space(6.0);
            }
            ui.horizontal(|ui| {
                if theme::ghost_button(ui, "Add a folder…").clicked()
                    && let Some(dir) = rfd::FileDialog::new().set_title("Pick a folder of clips").pick_folder()
                {
                    let source = Source::folder(dir);
                    if !self.imports.extra.contains(&source) {
                        self.imports.extra.push(source);
                    }
                    self.scan_imports(&ctx);
                }
                if self.imports.scanning.is_some() {
                    ui.spinner();
                } else if theme::ghost_button(ui, "Look again").clicked() {
                    self.scan_imports(&ctx);
                }
            });
            ui.add_space(10.0);
            ui.radio_value(&mut self.cfg.import.mode, ImportMode::Copy, "Copy them, so the other app keeps its clips");
            ui.radio_value(&mut self.cfg.import.mode, ImportMode::Move, "Move them, which frees the space but takes them out of the other app");
            ui.checkbox(&mut self.cfg.import.tag_folder, "Put them in a folder named after the app, like “From Medal”");
            ui.checkbox(&mut self.cfg.import.keep_from_cleanup, "Keep imported clips safe from auto-cleanup");
            ui.add_space(8.0);
            let picked: Vec<&Summary> = self.imports.summary.iter().filter(|s| s.new > 0 && !self.imports.off.contains(&s.key)).collect();
            let (n, bytes) = (picked.iter().map(|s| s.new).sum::<usize>(), picked.iter().map(|s| s.new_bytes).sum::<u64>());
            let label = if n == 0 { "Import".to_string() } else { format!("Import {n} clip{} ({})", if n == 1 { "" } else { "s" }, human_size(bytes)) };
            if theme::primary_button(ui, &label, PINK(), n > 0 && self.imports.scanning.is_none()).clicked() {
                self.start_import(&ctx);
            }
            if let Some((text, ok)) = &self.imports.message {
                ui.add_space(6.0);
                ui.label(RichText::new(text).color(if *ok { GREEN() } else { RED() }));
            }
        });
        ui.add_space(12.0);
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Suggestions");
            ui.checkbox(&mut self.cfg.import.suggest, "Tell me in the library when clips from other apps are found");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_read_naturally() {
        assert_eq!(and_list(&["Medal".into()]), "Medal");
        assert_eq!(and_list(&["Medal".into(), "Discord".into()]), "Medal and Discord");
        assert_eq!(and_list(&["Medal".into(), "Discord".into(), "OBS Studio".into()]), "Medal, Discord and OBS Studio");
    }
}
