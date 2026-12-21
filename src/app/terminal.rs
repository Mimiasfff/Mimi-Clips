use super::*;
use crate::diagnostics::{self as log, Entry, Level};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Terminal {
    pub(super) open: bool,
    paused: bool,
    export_options: Option<bool>,
    issues: bool,
    search: String,
    lines: Vec<Entry>,
    visible: Vec<usize>,
    seq: u64,
    status: String,
    export: Option<Receiver<Result<(), std::io::ErrorKind>>>,
}

fn id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("mimiclip-terminal")
}

impl App {
    pub(super) fn open_terminal(&self, ctx: &egui::Context) {
        let mut term = self.terminal.lock().unwrap();
        if term.open {
            ctx.send_viewport_cmd_to(id(), egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(id(), egui::ViewportCommand::Focus);
        } else {
            term.open = true;
            term.paused = false;
            log::info("App", "Log terminal opened");
            ctx.request_repaint();
        }
    }

    pub(super) fn terminal_window(&self, ctx: &egui::Context) {
        if !self.terminal.lock().unwrap().open {
            return;
        }
        let terminal = self.terminal.clone();
        let builder = egui::ViewportBuilder::default()
            .with_title("MimiClip  ·  Log terminal")
            .with_inner_size([1000., 600.])
            .with_min_inner_size([640., 360.]);
        ctx.show_viewport_deferred(id(), builder, move |ui, _| {
            let mut term = terminal.lock().unwrap();
            if ui.input(|i| i.viewport().close_requested()) {
                term.export_options = None;
                term.open = false;
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                return;
            }
            egui::CentralPanel::no_frame().frame(egui::Frame::new().fill(BG0()).inner_margin(18)).show(ui, |ui| term.draw(ui));
        });
    }
}
impl Terminal {
    fn refresh(&mut self, changed: bool) {
        let mut update = changed;
        if !self.paused
            && let Some((seq, lines)) = log::snapshot(self.seq)
        {
            self.seq = seq;
            self.lines = lines;
            update = true;
        }
        if update {
            let query = self.search.trim().to_lowercase();
            self.visible = self
                .lines
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    (!self.issues || matches!(e.level, Level::Warn | Level::Error))
                        && (query.is_empty() || e.line.to_lowercase().contains(&query))
                })
                .map(|(i, _)| i)
                .collect();
        }
    }
    fn export_options(&mut self, ctx: &egui::Context) {
        #[cfg_attr(not(windows), allow(unused_mut))]
        let Some(mut include) = self.export_options else { return };
        let mut save = false;
        let mut cancel = false;
        let dialog = egui::Modal::new(egui::Id::unique("export-options")).show(ctx, |ui| {
            ui.set_width(450.);
            ui.label(RichText::new("Export log").font(font_bold(20.)).color(WHITE()));
            ui.add_space(6.);
            ui.label(concat!(
                "Save recent events, including hidden and paused messages. ",
                "The log includes recording settings, encoder activity and CPU usage."
            ));
            ui.add_space(12.);
            #[cfg(windows)]
            {
                ui.checkbox(&mut include, RichText::new("Include system specs for this export").font(font_semi(14.)));
                let description = concat!(
                    "Add Windows build, CPU, RAM, graphics adapters, driver versions, ",
                    "adapter memory and display modes where available. Read only after you choose a save location."
                );
                ui.label(RichText::new(description).font(font(13.)).color(DIM()));
                ui.add_space(10.);
            }
            ui.label(RichText::new("Saved locally. Review the file before sharing it.").font(font_semi(13.)).color(BLUE()));
            ui.add_space(12.);
            ui.horizontal(|ui| {
                save = primary_button(ui, "Save as…", BLUE(), true).clicked();
                cancel = ghost_button(ui, "Cancel").clicked();
            });
        });
        if save {
            self.export_options = None;
            self.export(include);
        } else if cancel || dialog.should_close() {
            self.export_options = None;
        } else {
            self.export_options = Some(include);
        }
    }
    fn export(&mut self, include_specs: bool) {
        let (tx, rx) = channel();
        self.export = Some(rx);
        self.status = "Choose a location…".into();
        std::thread::spawn(move || {
            let name = jiff::ZonedDateTime::now().strftime("MimiClip-%Y%m%d-%H%M%S.log").to_string();
            if let Some(mut path) =
                rfd::FileDialog::new().set_title("Export MimiClip log").add_filter("Log file", &["log"]).set_file_name(name).save_file()
            {
                if path.extension().is_none() {
                    path.set_extension("log");
                }
                let (total, lines) = log::snapshot(0).unwrap_or_default();
                let result = log::save(&path, &lines, total, include_specs).map_err(|e| e.kind());
                match &result {
                    Ok(()) => log::info("App", format!("Exported {} log entries", lines.len())),
                    Err(e) => log::error("App", format!("Log export failed ({e:?})")),
                }
                let _ = tx.send(result);
            }
        });
    }
    fn draw(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.export {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                result => {
                    self.status = match result {
                        Ok(Ok(())) => "Log exported".into(),
                        Ok(Err(e)) => format!("Save failed ({e:?})"),
                        Err(_) => "Export cancelled".into(),
                    };
                    self.export = None;
                }
            }
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Log terminal").font(font_bold(23.)).color(WHITE()));
            if self.paused {
                pill(ui, "PAUSED", PINK(), BG2());
            } else {
                pill(ui, "LIVE", GREEN(), BG2());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary_button(ui, "Export log", BLUE(), self.export.is_none())
                    .on_hover_text("Save all recent entries, including hidden and paused messages")
                    .clicked()
                {
                    self.export_options = Some(false);
                }
                if ghost_button(ui, "Log folder").on_hover_text("Current and previous log files").clicked() {
                    open_external(log::folder());
                }
                if ghost_button(ui, if self.paused { "Resume" } else { "Pause" })
                    .on_hover_text("Pause the display only. Logging continues.")
                    .clicked()
                {
                    self.paused = !self.paused;
                }
            });
        });
        ui.add_space(10.);
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |=
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search messages or source").desired_width(226.)).changed();
            if !self.search.is_empty() && ui.small_button("Clear").clicked() {
                self.search.clear();
                changed = true;
            }
            changed |= ui.checkbox(&mut self.issues, "Warnings and errors only").changed();
            self.refresh(changed);
            if ghost_button(ui, "Copy view").clicked() {
                ui.ctx().copy_text(self.visible.iter().map(|&i| &*self.lines[i].line).collect::<Vec<_>>().join("\r\n"));
                self.status = format!("Copied {} lines", self.visible.len());
            }
        });
        ui.add_space(10.);
        let height = (ui.available_height() - 60.).max(90.);
        egui::Frame::new().fill(BG1()).corner_radius(R_MD).inner_margin(10).stroke(Stroke::new(1., LINE())).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(height);
            if self.visible.is_empty() {
                ui.label(RichText::new("No matching events").color(DIM()).font(mono(13.)));
            } else {
                ui.spacing_mut().item_spacing.y = 3.;
                egui::ScrollArea::both().auto_shrink([false, false]).max_height(height).stick_to_bottom(true).show_rows(
                    ui,
                    18.,
                    self.visible.len(),
                    |ui, range| {
                        for row in range {
                            let e = &self.lines[self.visible[row]];
                            let color = match e.level {
                                Level::Error => RED(),
                                Level::Warn => PINK(),
                                Level::Info => GREEN(),
                                Level::Detail => DIM(),
                            };
                            // Date is included in the export. Align time, severity and source here.
                            let mut job = egui::text::LayoutJob::default();
                            let mut span = |text: &str, color: Color32| {
                                job.append(text, 0., egui::TextFormat { font_id: mono(12.5), color, ..Default::default() });
                            };
                            let line = e.line.get(11..).unwrap_or(&e.line);
                            if let (Some(time), Some(level), Some(area), Some(text)) =
                                (line.get(..14), line.get(14..21), line.get(21..32), line.get(32..))
                            {
                                span(time, DIM());
                                span(level, color);
                                span(area, BLUE());
                                span(text, if matches!(e.level, Level::Warn | Level::Error) { color } else { TEXT() });
                            } else {
                                span(line, color);
                            }
                            let galley = ui.painter().layout_job(job);
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(galley.size().x, 18.), Sense::hover());
                            ui.painter().galley(rect.left_top(), galley, TEXT());
                        }
                    },
                );
            }
        });
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{} shown  ·  {} retained  ·  {}", self.visible.len(), self.lines.len(), log::BUILD))
                    .font(font(12.))
                    .color(DIM()),
            );
            if log::missed() > 0 {
                ui.colored_label(PINK(), format!("{} disk writes missed", log::missed()));
            }
            ui.label(RichText::new(&self.status).color(BLUE()).font(font_semi(12.)));
        });
        self.export_options(ui.ctx());
        if !self.paused || self.export.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_and_severity_filter_do_not_remove_export_data() {
        let mut t = Terminal {
            paused: true,
            search: "Gpu".into(),
            issues: true,
            lines: vec![
                Entry { level: Level::Info, line: "GPU ready".into() },
                Entry { level: Level::Warn, line: "gpu unavailable".into() },
                Entry { level: Level::Error, line: "audio unavailable".into() },
            ],
            ..Default::default()
        };
        t.refresh(true);
        assert_eq!(t.visible, vec![1]);
        assert_eq!(t.lines.len(), 3);
        t.issues = false;
        t.refresh(true);
        assert_eq!(t.visible, vec![0, 1]);
    }
}
