use super::*;
use crate::config::ImportMode;
use crate::importer::{self, Found, Item, Job, Source};
use crate::library::ClipMeta;
use std::collections::HashSet;
use std::sync::mpsc::Receiver;

struct Summary {
    old_bytes: u64,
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
    extra: Vec<Source>,
    off: HashSet<String>,
    job: Option<Job>,
    removing: Option<Receiver<Vec<String>>>,
    pending: Vec<(PathBuf, ClipMeta)>,
    flushed: Option<Instant>,
    hidden: bool,
    message: Option<(String, bool)>,
}

fn key(s: &Source) -> String {
    format!("{}|{}", s.name, s.root.display())
}

fn folder_for(source: &str) -> String {
    format!("From {source}")
}

fn a_few(names: &[String]) -> String {
    let mut shown: Vec<String> = names.iter().take(5).cloned().collect();
    if names.len() > 5 {
        shown.push(format!("{} more", names.len() - 5));
    }
    and_list(&shown)
}

fn clips(n: usize) -> String {
    format!("{n} clip{}", if n == 1 { "" } else { "s" })
}

pub(super) fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

impl App {
    pub(super) fn scan_imports(&mut self, ctx: &egui::Context) {
        if self.imports.scanning.is_some() || self.imports.job.is_some() || self.imports.removing.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let (clips, by_game) = (self.cfg.clips_dir.clone(), self.cfg.organize_by_game);
        let mut sources = importer::known_sources();
        sources.extend(self.imports.extra.iter().cloned());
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
                    old_bytes: f.items.iter().map(|i| i.size).sum(),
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
        if let Some(left) = self.imports.removing.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.imports.removing = None;
            self.old_ones_gone(&left);
            self.scan_imports(ctx);
        }
        let Some(job) = &mut self.imports.job else { return };
        for (dest, item, source) in job.poll() {
            let mut meta = ClipMeta { game: item.game, imported: Some(source.clone()), ..Default::default() };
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
        let mut text = format!("Imported {} ({})", clips(job.imported), human_size(job.imported_bytes));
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
        let mut fine = job.failed.is_empty();
        self.toast(text.clone(), if fine { GREEN() } else { PINK() });
        if !fine {
            text += &format!(": {}", a_few(&job.failed));
        }
        if job.tidies() {
            let name = |p: &Path| p.to_string_lossy().to_lowercase();
            let ours: HashSet<String> = self.lib.clips.iter().map(|c| name(&c.path)).collect();
            if let Some(pairs) = job.checked_pairs(|p| ours.contains(&name(p))) {
                self.imports.removing = Some(importer::remove_old(pairs, ctx.clone()));
            } else {
                text += ". Nothing was removed from the other app";
                fine = false;
            }
        }
        self.imports.message = Some((text, fine));
        self.scan_imports(ctx);
    }

    fn old_ones_gone(&mut self, left: &[String]) {
        let (text, fine) = if left.is_empty() {
            ("Every copy matched its original, so the old ones are in your trash now".to_string(), true)
        } else {
            (format!("Every copy matched, but {} couldn't go to the trash: {}", clips(left.len()), a_few(left)), false)
        };
        log::info("Import", if fine { "The old clips went to the trash" } else { "Some old clips couldn't go to the trash" });
        self.toast(text.clone(), if fine { GREEN() } else { PINK() });
        self.imports.message = Some((text, fine));
    }

    fn import_picks(&self) -> impl Iterator<Item = &Summary> {
        let tidy = self.cfg.import.mode == ImportMode::Tidy;
        self.imports.summary.iter().filter(move |s| (s.new > 0 || tidy) && !self.imports.off.contains(&s.key))
    }

    fn start_import(&mut self, ctx: &egui::Context) {
        let mut seen = HashSet::new();
        let mode = self.cfg.import.mode;
        let items: Vec<(Item, String)> = self
            .imports
            .found
            .iter()
            .filter(|f| !self.imports.off.contains(&key(&f.source)))
            .flat_map(|f| f.items.iter().filter(|i| !i.done || mode == ImportMode::Tidy).map(|i| (i.clone(), f.source.name.clone())))
            .filter(|(i, _)| seen.insert(i.path.clone()))
            .collect();
        if items.is_empty() {
            return;
        }
        let bytes: u64 = items.iter().filter(|(i, _)| !i.done).map(|(i, _)| i.size).sum();
        if mode != ImportMode::Move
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
        log::info("Import", format!("Importing {} clips ({}), {mode:?}", items.len(), human_size(bytes)));
        self.imports.message = None;
        self.imports.job = Some(Job::start(items, mode, ctx.clone()));
    }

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
        let text = format!("Bring {} into MimiClip? Found in {}.", clips(n), and_list(&names));
        egui::Frame::new()
            .fill(BG1())
            .stroke(Stroke::new(1.0, LINE()))
            .corner_radius(CornerRadius::same(R_MD))
            .inner_margin(egui::Margin::symmetric(14, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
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
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(text).font(font_semi(13.0))).truncate());
                        });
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
        settings::card(ui, "Clips from other apps", |ui| {
            settings::hint(
                ui,
                "Bring your clips over from Medal, SteelSeries Moments, Discord, NVIDIA, AMD, the Xbox Game Bar, OBS or Outplayed, or from any folder. They're sorted by game and keep their dates.",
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
            if self.imports.removing.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Every copy matched. Putting the old ones in the trash…").color(DIM()));
                });
                return;
            }
            let tidy = self.cfg.import.mode == ImportMode::Tidy;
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
                    let can = s.new > 0 || tidy;
                    let mut on = can && !self.imports.off.contains(&s.key);
                    if ui.add_enabled(can, egui::Checkbox::without_text(&mut on)).changed() {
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
                                format!("{} · {}", clips(s.new), human_size(s.new_bytes))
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
            for (mode, label) in [
                (ImportMode::Copy, "Copy them, so the other app keeps its clips"),
                (ImportMode::Tidy, "Copy them, check every copy, then put the old ones in the trash"),
                (ImportMode::Move, "Move them, which frees the space but takes them out of the other app"),
            ] {
                ui.radio_value(&mut self.cfg.import.mode, mode, label);
            }
            if tidy {
                let text = "Each copy is compared with its original. The old ones only go if every clip you picked made it. If one didn't, nothing is removed. Empty your trash to get the space back.";
                settings::note(ui, text);
            }
            theme::switch(ui, &mut self.cfg.import.tag_folder, "Put them in a folder named after the app, like “From Medal”");
            theme::switch(ui, &mut self.cfg.import.keep_from_cleanup, "Keep imported clips safe from auto-cleanup");
            ui.add_space(8.0);
            let count = |of: fn(&Summary) -> usize| self.import_picks().map(of).sum::<usize>();
            let size = |of: fn(&Summary) -> u64| human_size(self.import_picks().map(of).sum());
            let (new, all) = (count(|s| s.new), count(|s| s.all));
            let label = match (new, all) {
                (0, 0) => "Import".to_string(),
                (0, _) => format!("Check {} and remove the old ones ({})", clips(all), size(|s| s.old_bytes)),
                _ if tidy => format!("Import {} and remove the old ones ({})", clips(new), size(|s| s.new_bytes)),
                _ => format!("Import {} ({})", clips(new), size(|s| s.new_bytes)),
            };
            if theme::primary_button(ui, &label, PINK(), all > 0 && self.imports.scanning.is_none()).clicked() {
                self.start_import(&ctx);
            }
            if let Some((text, ok)) = &self.imports.message {
                ui.add_space(6.0);
                ui.label(RichText::new(text).color(if *ok { GREEN() } else { RED() }));
            }
        });
        settings::card(ui, "Suggestions", |ui| {
            theme::switch(ui, &mut self.cfg.import.suggest, "Tell me in the library when clips from other apps are found");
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
