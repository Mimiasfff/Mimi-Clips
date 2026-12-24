use super::*;
use crate::config::{CardSize, HeaderSize, UpdateChannel};
use crate::themes::{self, THEMES, Theme};
use crate::updater::{Finish, Plan, Stage};
use crate::updates::{self, Release};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub struct SettingsUi {
    theme_group: Option<&'static str>,
    confirm_reset: bool,
    confirm_uninstall: bool,
    uninstall_clips: bool,
    uninstall_program: Option<crate::uninstall::Program>,
    update_rx: Option<Receiver<Result<Option<Release>, String>>>,
    update_result: Option<Result<Option<Release>, String>>,
    update_auto: bool,
    update_plan: Option<crate::updater::Plan>,
    update_job: Option<crate::updater::Job>,
    update_failed: Option<String>,
    beta_typed: String,
    beta_rx: Option<Receiver<Result<String, String>>>,
    beta_trouble: Option<String>,
    autostart_err: Option<String>,
    pending_scale: Option<f32>,
    pub find: String,
    pub dev_scroll: Option<f32>,
}

impl SettingsUi {
    pub fn after(update_failed: Option<String>) -> Self {
        Self { update_failed, ..Self::default() }
    }
}

type Pages = &'static [(SettingsPage, &'static str, &'static str)];

const GROUPS: &[(&str, Pages)] = &[
    (
        "App",
        &[
            (SettingsPage::General, "General", "Starting, closing and what happens when a clip is saved"),
            (SettingsPage::Appearance, "Appearance", "Themes, colours, pictures and sizes"),
            (SettingsPage::Hotkeys, "Hotkeys", "Keyboard and controller shortcuts, and screenshots"),
        ],
    ),
    (
        "Recording",
        &[
            (SettingsPage::Recording, "Recording", "Picture, length, webcam and full sessions"),
            (SettingsPage::Audio, "Audio", "Game, chat, mic and music tracks"),
            (SettingsPage::Games, "Games", "Game detection and settings for each game"),
            (SettingsPage::Moments, "Automatic clips", "Clips that save themselves on kills, goals and wins"),
        ],
    ),
    (
        "Clips",
        &[
            (SettingsPage::Storage, "Clips & storage", "Where clips are kept and how much space they use"),
            (SettingsPage::Import, "Import", "Bring in clips from other apps"),
            (SettingsPage::Export, "Export", "What new edits, GIFs and exports start with"),
            (SettingsPage::Sharing, "Sharing", "Discord, your phone and your setup"),
        ],
    ),
    (
        "Friends",
        &[
            (SettingsPage::Together, "Clip Together", "Save the same moment as your friends"),
            (SettingsPage::Account, "Account", "Optional: friends, messages and sharing"),
        ],
    ),
    (
        "More",
        &[
            (SettingsPage::Updates, "Updates", "Your version and what's new"),
            (SettingsPage::Encoders, "Encoders", "What your graphics card and processor can do"),
            (SettingsPage::Advanced, "Advanced", "Logs, caches and resetting"),
            (SettingsPage::Uninstall, "Uninstall", "Remove MimiClip and its data"),
            (SettingsPage::About, "About", "Credits and the welcome tour"),
        ],
    ),
];

fn page_texts(page: SettingsPage) -> (&'static str, &'static str) {
    GROUPS.iter().flat_map(|(_, pages)| *pages).find(|(p, ..)| *p == page).map_or(("", ""), |(_, name, about)| (name, about))
}

#[cfg(test)]
pub(super) fn page_names() -> impl Iterator<Item = &'static str> {
    GROUPS.iter().flat_map(|(_, pages)| pages.iter().map(|(_, name, _)| *name))
}

pub(super) fn page_name(page: SettingsPage) -> &'static str {
    page_texts(page).0
}

#[cfg(windows)]
pub use crate::desktop::set_launch_at_login;
#[cfg(unix)]
fn autostart_file() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("autostart").join(format!("{}.desktop", hotkeys::APP_ID))
}

#[cfg(unix)]
pub fn set_launch_at_login(on: bool, background: bool) -> Result<(), String> {
    let path = autostart_file();
    if !on {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exec = format!("\"{}\"{}", exe.display(), if background { " --background" } else { "" });
    let body = format!(
        "[Desktop Entry]\nType=Application\nName=MimiClip\nComment=Game clipper replay buffer\nExec={exec}\nIcon=mimiclip\nTerminal=false\nX-GNOME-Autostart-enabled=true\nX-KDE-autostart-after=panel\n"
    );
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&path, body).map_err(|e| e.to_string())
}

pub(super) fn card<R>(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let r = theme::card_frame()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                theme::card_title(ui, title);
                ui.add_space(4.0);
            }
            body(ui)
        })
        .inner;
    ui.add_space(theme::GAP - ui.spacing().item_spacing.y);
    r
}

static FULL_HINTS: AtomicBool = AtomicBool::new(false);

fn split_hint(text: &str) -> Option<&str> {
    let end = text.char_indices().find(|(i, _)| *i >= 30 && text[*i..].starts_with(". ")).map(|(i, _)| i + 1)?;
    (text.len() > 110).then(|| &text[..end])
}

pub(super) fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(font(12.0)).color(DIM()));
}

pub(super) fn hint(ui: &mut egui::Ui, text: &str) {
    let Some(first) = split_hint(text).filter(|_| !FULL_HINTS.load(Ordering::Relaxed)) else { return note(ui, text) };
    let id = egui::Id::unique(("hint", first));
    let open = ui.data(|d| d.get_temp(id).unwrap_or(false));
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(5.0, 2.0);
        ui.spacing_mut().interact_size.y = 0.0;
        ui.horizontal_wrapped(|ui| {
            note(ui, if open { text } else { first });
            let link = RichText::new(if open { "Less" } else { "More" }).font(font_semi(12.0)).color(BLUE());
            if ui.add(egui::Label::new(link).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                ui.data_mut(|d| d.insert_temp(id, !open));
            }
        });
    });
}

pub(super) fn when(ui: &mut egui::Ui, on: bool, body: impl FnOnce(&mut egui::Ui)) {
    if on {
        body(ui);
    }
}

pub(super) fn more(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    let (lit, fresh) = theme::just_found(ui, title);
    let text = RichText::new(title).font(font_semi(13.5)).color(if lit { BLUE() } else { TEXT() });
    let r = egui::CollapsingHeader::new(text).id_salt(title).open(fresh.then_some(true)).show(ui, body);
    if fresh {
        ui.scroll_to_rect(r.header_response.rect, Some(Align::TOP));
    }
}

pub(super) fn ducking_card(ui: &mut egui::Ui, d: &mut config::Ducking) {
    card(ui, "Lower sound when someone talks", |ui| {
        theme::switch(ui, &mut d.enabled, "Lower the game and music under voices when I export or share");
        when(ui, d.enabled, |ui| {
            egui::Grid::new("ducking").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                let pick = |ui: &mut egui::Ui, label: &str, kinds: [TrackKind; 2], list: &mut Vec<TrackKind>| {
                    ui.label(label);
                    ui.horizontal(|ui| {
                        for kind in kinds {
                            let mut on = list.contains(&kind);
                            if ui.checkbox(&mut on, kind.label()).changed() {
                                list.retain(|k| *k != kind);
                                if on {
                                    list.push(kind);
                                }
                            }
                        }
                    });
                    ui.end_row();
                };
                pick(ui, "Listen for", [TrackKind::Mic, TrackKind::Chat], &mut d.voices);
                pick(ui, "Lower", [TrackKind::Game, TrackKind::Music], &mut d.lowered);
                ui.label("By");
                ui.add(egui::Slider::new(&mut d.amount_db, 3..=30).suffix(" dB"));
                ui.end_row();
                ui.label("Sensitivity");
                egui::ComboBox::from_id_salt("duck-sens").width(220.0).selected_text(d.sensitivity.label()).show_ui(ui, |ui| {
                    for s in config::Sensitivity::ALL {
                        ui.selectable_value(&mut d.sensitivity, s, s.label());
                    }
                });
                ui.end_row();
                ui.label("Fade down");
                ui.add(egui::Slider::new(&mut d.attack_ms, 5..=500).suffix(" ms"));
                ui.end_row();
                ui.label("Fade back up");
                ui.add(egui::Slider::new(&mut d.release_ms, 100..=3000).suffix(" ms"));
                ui.end_row();
            });
        });
        hint(
            ui,
            "Needs separate audio tracks. The recording itself isn't changed, and you can turn this on or off for each clip in the editor.",
        );
    });
}

pub(super) fn track_source(ui: &mut egui::Ui, i: usize, t: &mut config::AudioTrack, devices: &[encoders::AudioDevice]) {
    let mic = t.kind == TrackKind::Mic;
    let (apps_id, apps) = match t.kind {
        TrackKind::Mic => ("default_input", "Default microphone"),
        TrackKind::Game => ("", "Apps: everything not on Chat or Music"),
        TrackKind::Chat => ("", "Apps: the chat apps listed below"),
        TrackKind::Music => ("", "Apps: the music players listed below"),
    };
    let default = t.device == apps_id || (mic && t.device.is_empty());
    let found = devices.iter().find(|d| d.id == t.device);
    let current = match found {
        _ if default => apps.to_string(),
        Some(d) => d.name.clone(),
        None if !t.device_name.is_empty() => format!("{} (not connected)", t.device_name),
        None => format!("{} (not connected)", t.device),
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new("Record from").font(font(12.5)).color(DIM()));
        let width = ui.available_width().min(360.0);
        egui::ComboBox::from_id_salt(("track-source", i)).width(width).truncate().selected_text(current).show_ui(ui, |ui| {
            let mut pick = |ui: &mut egui::Ui, id: &str, name: &str, label: &str| {
                if ui.selectable_label(t.device == id || (id == apps_id && default), label).clicked() {
                    t.device = id.to_string();
                    t.device_name = name.to_string();
                }
            };
            pick(ui, apps_id, "", apps);
            let listed = |output: bool| devices.iter().filter(move |d| d.output == output && d.id != apps_id);
            if !mic && listed(true).next().is_some() {
                ui.label(RichText::new("Everything that plays on").font(font(11.5)).color(FAINT()));
                for d in listed(true) {
                    pick(ui, &d.id, &d.name, &d.name);
                }
            }
            if listed(false).next().is_some() {
                if !mic {
                    ui.label(RichText::new("Inputs").font(font(11.5)).color(FAINT()));
                }
                for d in listed(false) {
                    pick(ui, &d.id, &d.name, &d.name);
                }
            }
        });
    });
    match found {
        _ if default => {}
        Some(d) if d.output => hint(ui, &format!("Records everything that plays on {}.", d.name)),
        Some(d) if !mic => hint(ui, &format!("Records {}.", d.name)),
        Some(_) => {}
        None => hint(ui, "MimiClip records it again once it's connected."),
    }
}

impl App {
    pub(super) fn apply_theme(&self, ctx: &egui::Context) {
        themes::set(ctx, &self.cfg.theme, self.cfg.accent_override, self.cfg.accent2_override);
    }

    pub(super) fn open_setting(&mut self, ctx: &egui::Context, page: SettingsPage, card: &'static str) {
        self.view = View::Settings;
        self.settings_page = page;
        theme::find_card(ctx, card);
    }

    fn settings_pages(&mut self, ui: &mut egui::Ui) {
        for (group, pages) in GROUPS {
            ui.add_space(8.0);
            ui.label(RichText::new(*group).font(font_semi(11.5)).color(FAINT()));
            for (page, name, _) in *pages {
                let sel = self.settings_page == *page;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
                let p = ui.painter();
                if sel || resp.hovered() {
                    p.rect_filled(rect, CornerRadius::same(R_SM), if sel { BG3() } else { BG1() });
                }
                if sel {
                    theme::ribbon_bar(p, Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 5.0), Vec2::new(3.0, rect.height() - 10.0)));
                }
                let color = if sel { WHITE() } else { TEXT() };
                p.text(rect.left_center() + Vec2::new(14.0, 0.0), egui::Align2::LEFT_CENTER, *name, font_semi(13.5), color);
                if resp.clicked() {
                    self.settings_page = *page;
                }
            }
        }
    }

    fn settings_results(&mut self, ui: &mut egui::Ui, enter: bool) {
        let found = find::search(&self.settings_ui.find);
        if found.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new("Nothing found. Try another word.").font(font(12.5)).color(DIM()));
        }
        for (i, e) in found.into_iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(R_SM), BG2());
            }
            let p = ui.painter_at(rect.shrink2(Vec2::new(8.0, 0.0)));
            p.text(rect.left_top() + Vec2::new(8.0, 5.0), egui::Align2::LEFT_TOP, e.name, font_semi(13.0), TEXT());
            p.text(rect.left_top() + Vec2::new(8.0, 22.0), egui::Align2::LEFT_TOP, page_name(e.page), font(11.0), DIM());
            if resp.on_hover_text(e.name).clicked() || (enter && i == 0) {
                self.open_setting(ui.ctx(), e.page, e.card);
            }
        }
    }

    pub(super) fn settings_view(&mut self, ui: &mut egui::Ui) {
        let before = self.cfg.clone();
        FULL_HINTS.store(self.cfg.full_explanations, Ordering::Relaxed);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(200.0);
                ui.label(RichText::new("Settings").font(font_bold(26.0)));
                ui.add_space(4.0);
                let field = egui::TextEdit::singleline(&mut self.settings_ui.find).hint_text("Find a setting…").desired_width(200.0);
                let typed = ui.add(field);
                let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                if esc && (typed.has_focus() || typed.lost_focus()) {
                    self.settings_ui.find.clear();
                }
                let id = ("settings-pages", self.settings_ui.find.is_empty());
                egui::ScrollArea::vertical().id_salt(id).auto_shrink([true, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    if self.settings_ui.find.trim().is_empty() {
                        self.settings_pages(ui);
                    } else {
                        self.settings_results(ui, enter && typed.lost_focus());
                    }
                });
            });
            ui.add_space(20.0);
            ui.vertical(|ui| {
                let (title, about) = page_texts(self.settings_page);
                ui.add_space(4.0);
                ui.label(RichText::new(title).font(font_bold(20.0)));
                ui.label(RichText::new(about).font(font(12.5)).color(DIM()));
                ui.add_space(6.0);
                let mut area = egui::ScrollArea::vertical().id_salt(("settings", title));
                if let Some(y) = self.settings_ui.dev_scroll.take() {
                    area = area.vertical_scroll_offset(y);
                }
                theme::page(ui, area, |ui| {
                    ui.set_max_width(ui.available_width().min(780.0));
                    match self.settings_page {
                        SettingsPage::General => self.page_general(ui),
                        SettingsPage::Appearance => self.page_appearance(ui),
                        SettingsPage::Recording => self.page_recording(ui),
                        SettingsPage::Games => self.page_games(ui),
                        SettingsPage::Moments => self.page_moments(ui),
                        SettingsPage::Audio => self.page_audio(ui),
                        SettingsPage::Hotkeys => self.page_hotkeys(ui),
                        SettingsPage::Storage => {
                            self.page_storage(ui);
                            self.page_cleanup(ui);
                        }
                        SettingsPage::Import => self.page_import(ui),
                        SettingsPage::Export => self.page_export(ui),
                        SettingsPage::Sharing => self.page_sharing(ui),
                        SettingsPage::Together => self.page_together(ui),
                        SettingsPage::Account => self.page_account(ui),
                        SettingsPage::Encoders => self.page_encoders(ui),
                        SettingsPage::Updates => self.page_updates(ui),
                        SettingsPage::Advanced => self.page_advanced(ui),
                        SettingsPage::Uninstall => self.page_uninstall(ui),
                        SettingsPage::About => self.page_about(ui),
                    }
                    ui.add_space(20.0);
                });
            });
        });
        if self.cfg != before {
            if self.cfg.controller != before.controller {
                self.controller.set(&self.cfg.controller);
            }
            self.cfg_changed = Some(Instant::now());
        }
    }

    fn page_general(&mut self, ui: &mut egui::Ui) {
        card(ui, "Starting and closing", |ui| {
            #[cfg(windows)]
            let mut login = crate::desktop::login_enabled();
            #[cfg(unix)]
            let mut login = autostart_file().exists();
            if theme::switch(ui, &mut login, "Launch MimiClip when I log in").changed() {
                self.settings_ui.autostart_err = set_launch_at_login(login, self.cfg.start_minimized).err();
            }
            ui.add_enabled_ui(login, |ui| {
                let label = if self.cfg.close_to_background { "Start in the tray at login" } else { "Start minimized at login" };
                if theme::switch(ui, &mut self.cfg.start_minimized, label).changed() {
                    self.settings_ui.autostart_err = set_launch_at_login(true, self.cfg.start_minimized).err();
                }
            });
            let games_only = self.games_only();
            ui.add_enabled(!games_only, theme::Switch::new(&mut self.cfg.autostart_buffer, "Start the replay buffer when MimiClip opens"));
            if games_only {
                hint(ui, "Games only recording is on, so the buffer starts when a game opens. Change it in Settings › Recording.");
            }
            if let Some(e) = &self.settings_ui.autostart_err {
                ui.label(RichText::new(format!("Couldn't update autostart: {e}")).color(RED()));
            }
            theme::switch(ui, &mut self.cfg.close_to_background, "Closing the window moves MimiClip to the tray");
            hint(
                ui,
                if !self.cfg.close_to_background {
                    "Closing the window quits MimiClip, so it stops recording too."
                } else if cfg!(windows) {
                    "It keeps running by the clock. Click its icon to open it, or right-click it to save a clip or quit. If you can't see it, click the ^ there and drag the icon out."
                } else {
                    "It keeps running in the tray. Click its icon to open it, or right-click it to save a clip or quit. Without a tray, MimiClip minimizes while it records."
                },
            );
        });
        card(ui, "When a clip is saved", |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled(crate::overlay::supported(), theme::Switch::new(&mut self.cfg.ingame_popup, "Show a popup over games"));
                if crate::overlay::supported() && theme::mini_button(ui, "Preview").clicked() {
                    crate::overlay::show("Clip saved", &format!("Preview · last {} s", self.cfg.replay_seconds));
                }
            });
            if !crate::overlay::supported() {
                hint(ui, "Your desktop can't show popups over other windows, so MimiClip uses notifications instead.");
            }
            theme::switch(
                ui,
                &mut self.cfg.notifications,
                if self.cfg.ingame_popup && crate::overlay::supported() {
                    "Show a desktop notification when the popup can't be shown"
                } else {
                    "Show a desktop notification"
                },
            );
            ui.horizontal(|ui| {
                theme::switch(ui, &mut self.cfg.save_sound, "Play a sound");
                if theme::mini_button(ui, "Test").clicked() {
                    play_save_sound(&self.cfg);
                }
            });
            when(ui, self.cfg.save_sound, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    ui.label(RichText::new("Sound").color(DIM()));
                    let name = self
                        .cfg
                        .save_sound_file
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map_or_else(|| "MimiClip (default)".to_string(), |n| n.to_string_lossy().into_owned());
                    ui.label(RichText::new(name).font(font_semi(13.0)));
                    if theme::mini_button(ui, "Choose…").clicked()
                        && let Some(p) = rfd::FileDialog::new()
                            .set_title("Pick a sound for saved clips")
                            .add_filter("Audio", &["wav", "ogg", "oga", "opus", "flac", "mp3"])
                            .pick_file()
                    {
                        self.cfg.save_sound_file = Some(p);
                        play_save_sound(&self.cfg);
                    }
                    if self.cfg.save_sound_file.is_some() && theme::mini_button(ui, "Use default").clicked() {
                        self.cfg.save_sound_file = None;
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    ui.label(RichText::new("Volume").color(DIM()));
                    let r = ui.add(egui::Slider::new(&mut self.cfg.save_sound_volume, 0.0..=1.0).show_value(false));
                    if r.drag_stopped() {
                        play_save_sound(&self.cfg);
                    }
                });
                if let Some(p) = &self.cfg.save_sound_file
                    && !p.exists()
                {
                    hint(ui, "That sound file is missing, so MimiClip's own sound plays instead.");
                }
            });
            theme::switch(ui, &mut self.cfg.open_editor_after_save, "Open it in the editor");
        });
        card(ui, "Discord status", |ui| {
            theme::switch(ui, &mut self.cfg.discord_status, "Show \u{201c}Playing MimiClip\u{201d} in my Discord status");
            hint(
                ui,
                "Friends see what you're doing, such as \u{201c}Clipping VALORANT\u{201d}, with buttons to the MimiClip website and GitHub. When no game is detected it says \u{201c}Clipping Desktop\u{201d}. MimiClip only talks to the Discord app on this computer and never shares your clips.",
            );
        });
        card(ui, "Library", |ui| {
            theme::switch(ui, &mut self.cfg.confirm_trash, "Ask before moving clips to the trash");
        });
    }

    fn page_appearance(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        card(ui, "Theme", |ui| {
            hint(ui, "Every decoration is drawn by MimiClip itself. Add your own pictures further down.");
            ui.add_space(6.0);
            theme::segments(ui, |ui| {
                for group in std::iter::once(None).chain(themes::GROUPS.map(Some)) {
                    ui.selectable_value(&mut self.settings_ui.theme_group, group, group.unwrap_or("All"));
                }
            });
            ui.add_space(8.0);
            let picked = self.settings_ui.theme_group;
            for group in themes::GROUPS.into_iter().filter(|g| picked.is_none_or(|p| p == *g)) {
                if picked.is_none() {
                    theme::section_title(ui, group);
                    ui.add_space(2.0);
                }
                let list: Vec<&Theme> = THEMES.iter().filter(|t| t.group == group).collect();
                let room = ui.available_width() + THEME_GAP;
                let cols = (room / (THEME_CARD + THEME_GAP)).floor().max(1.0);
                let w = (room / cols - THEME_GAP).min(THEME_CARD * 1.5);
                for row in list.chunks(cols as usize) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = THEME_GAP;
                        for t in row {
                            if theme_card(ui, t, w, self.cfg.theme == t.id).clicked() {
                                self.cfg.theme = t.id.to_string();
                                self.cfg.accent_override = None;
                                self.cfg.accent2_override = None;
                                self.apply_theme(&ctx);
                            }
                        }
                    });
                    ui.add_space(THEME_GAP - 8.0);
                }
                ui.add_space(10.0);
            }
        });

        card(ui, "Size & layout", |ui| {
            egui::Grid::new("layout").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                ui.label("Interface size");
                let mut s = self.settings_ui.pending_scale.unwrap_or(self.cfg.ui_scale);
                let r = ui.add(egui::Slider::new(&mut s, 0.75..=1.6).step_by(0.05).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                if r.changed() {
                    self.settings_ui.pending_scale = Some(s);
                }
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    self.cfg.ui_scale = s;
                    self.settings_ui.pending_scale = None;
                    ctx.set_zoom_factor(s);
                }
                ui.end_row();
                ui.label("Clip cards");
                theme::segments(ui, |ui| {
                    ui.selectable_value(&mut self.cfg.card_size, CardSize::Small, "Small");
                    ui.selectable_value(&mut self.cfg.card_size, CardSize::Medium, "Medium");
                    ui.selectable_value(&mut self.cfg.card_size, CardSize::Large, "Large");
                });
                ui.end_row();
                ui.label("Clips page header");
                theme::segments(ui, |ui| {
                    ui.selectable_value(&mut self.cfg.header, HeaderSize::Off, "Off");
                    ui.selectable_value(&mut self.cfg.header, HeaderSize::Small, "Small");
                    ui.selectable_value(&mut self.cfg.header, HeaderSize::Large, "Large");
                });
                ui.end_row();
            });
            theme::switch(ui, &mut self.cfg.recording_choices, "Show the recording choices on the Clips page");
            theme::switch(ui, &mut self.cfg.full_explanations, "Always show full explanations in Settings");
            theme::switch(ui, &mut self.cfg.log_in_sidebar, "Show the log terminal in the sidebar");
        });
        card(ui, "Decorations", |ui| {
            theme::switch(ui, &mut self.cfg.decorations, "Show theme decorations (waves, stars, petals …)");
            when(ui, self.cfg.decorations, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Amount");
                    ui.add(egui::Slider::new(&mut self.cfg.deco_density, 0.25..=2.0).show_value(false));
                    ui.label(
                        RichText::new(match self.cfg.deco_density {
                            d if d < 0.6 => "A few",
                            d if d < 1.3 => "Some",
                            _ => "Lots",
                        })
                        .color(DIM()),
                    );
                });
                theme::switch(ui, &mut self.cfg.animations, "Animate them (falling rain, twinkling stars)");
                hint(ui, "Animations only run while you're using the MimiClip window, so they never cost anything while you play.");
            });
            theme::switch(ui, &mut self.cfg.flag_ribbon, "Colour ribbon along the top of the window");
        });

        card(ui, "Colours", |ui| {
            let mut custom = self.cfg.accent_override.is_some() || self.cfg.accent2_override.is_some();
            if theme::switch(ui, &mut custom, "Use my own accent colours").changed() {
                if custom {
                    let p = themes::palette();
                    self.cfg.accent_override = Some([p.accent.r(), p.accent.g(), p.accent.b()]);
                    self.cfg.accent2_override = Some([p.accent2.r(), p.accent2.g(), p.accent2.b()]);
                } else {
                    self.cfg.accent_override = None;
                    self.cfg.accent2_override = None;
                }
                self.apply_theme(&ctx);
            }
            if custom {
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label("Main accent");
                    let mut c = self.cfg.accent_override.unwrap_or([255, 255, 255]);
                    if ui.color_edit_button_srgb(&mut c).changed() {
                        self.cfg.accent_override = Some(c);
                        changed = true;
                    }
                    ui.add_space(16.0);
                    ui.label("Second accent");
                    let mut c2 = self.cfg.accent2_override.unwrap_or([255, 255, 255]);
                    if ui.color_edit_button_srgb(&mut c2).changed() {
                        self.cfg.accent2_override = Some(c2);
                        changed = true;
                    }
                });
                if changed {
                    self.apply_theme(&ctx);
                }
            }
        });

        card(ui, "Your pictures", |ui| {
            hint(ui, "Use art you made or have permission to use. Pictures stay on your PC.");
            ui.add_space(4.0);
            egui::Grid::new("pics").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                ui.label("Library header");
                ui.horizontal(|ui| {
                    let name = self
                        .cfg
                        .hero_image
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map_or_else(|| "Mimi banner (default)".into(), |n| n.to_string_lossy().into_owned());
                    ui.label(RichText::new(name).font(mono(12.0)).color(DIM()));
                    if theme::ghost_button(ui, "Choose…").clicked()
                        && let Some(p) = pick_image()
                    {
                        self.cfg.hero_image = Some(p);
                    }
                    if self.cfg.hero_image.is_some() && theme::mini_button(ui, "Reset").clicked() {
                        self.cfg.hero_image = None;
                    }
                });
                ui.end_row();
                ui.label("Background");
                ui.horizontal(|ui| {
                    let name = self
                        .cfg
                        .bg_image
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map_or_else(|| "None".into(), |n| n.to_string_lossy().into_owned());
                    ui.label(RichText::new(name).font(mono(12.0)).color(DIM()));
                    if theme::ghost_button(ui, "Choose…").clicked()
                        && let Some(p) = pick_image()
                    {
                        self.cfg.bg_image = Some(p);
                    }
                    if self.cfg.bg_image.is_some() && theme::mini_button(ui, "Remove").clicked() {
                        self.cfg.bg_image = None;
                    }
                });
                ui.end_row();
                ui.label("Background strength");
                ui.add_enabled(
                    self.cfg.bg_image.is_some(),
                    egui::Slider::new(&mut self.cfg.bg_opacity, 0.05..=0.6).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                );
                ui.end_row();
            });
            for (p, t) in [(&self.cfg.hero_image, &self.hero_tex), (&self.cfg.bg_image, &self.bg_tex)] {
                if let (Some(p), Some((_, None))) = (p, t) {
                    ui.label(RichText::new(format!("Couldn't open {} (PNG, JPEG, WebP, GIF and BMP work)", p.display())).color(RED()));
                }
            }
        });
    }

    fn page_export(&mut self, ui: &mut egui::Ui) {
        card(ui, "Defaults for new edits", |ui| {
            egui::Grid::new("exp").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                let presets = crate::editor::preset_names();
                ui.label("Preset");
                egui::ComboBox::from_id_salt("exp-preset")
                    .width(220.0)
                    .selected_text(presets.get(self.cfg.export_preset).copied().unwrap_or("High"))
                    .show_ui(ui, |ui| {
                        for (i, n) in presets.iter().enumerate() {
                            ui.selectable_value(&mut self.cfg.export_preset, i, *n);
                        }
                    });
                ui.end_row();
                ui.label("Codec");
                egui::ComboBox::from_id_salt("exp-codec").width(220.0).selected_text(self.cfg.export_codec.label()).show_ui(ui, |ui| {
                    for c in Codec::ALL {
                        ui.selectable_value(&mut self.cfg.export_codec, c, c.label());
                    }
                });
                ui.end_row();
                ui.label("Audio");
                egui::ComboBox::from_id_salt("exp-abr")
                    .width(220.0)
                    .selected_text(format!("AAC {} kbps", self.cfg.export_audio_kbps))
                    .show_ui(ui, |ui| {
                        for k in [96, 128, 160, 192, 256, 320] {
                            ui.selectable_value(&mut self.cfg.export_audio_kbps, k, format!("AAC {k} kbps"));
                        }
                    });
                ui.end_row();
                ui.label("File name");
                ui.add(egui::TextEdit::singleline(&mut self.cfg.export_name_template).desired_width(260.0));
                ui.end_row();
            });
            theme::switch(ui, &mut self.cfg.hdr.keep_in_exports, "Keep HDR when the clip is HDR");
            hint(
                ui,
                "Otherwise HDR clips are exported with normal colours, which look right everywhere. A cut without other changes always keeps the original video.",
            );
            hint(ui, "In the file name, {title} is the clip's title, {game} the game and {date} today's date.");
        });
        card(ui, "GIFs", |ui| {
            crate::editor::gif_controls(ui, &mut self.cfg.gif, "settings-gif");
            hint(ui, "The editor and the batch exporter start with these. A GIF over the size limit is made smaller until it fits.");
        });
        card(ui, "Editor", |ui| {
            let e = &mut self.cfg.editor;
            egui::Grid::new("editor-defaults").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                ui.label("New zooms");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut e.zoom_amount)
                            .range(1.1..=crate::effects::MAX_ZOOM)
                            .speed(0.05)
                            .max_decimals(1)
                            .suffix("×"),
                    );
                    ui.label("for");
                    ui.add(egui::DragValue::new(&mut e.zoom_seconds).range(0.5..=60.0).speed(0.1).max_decimals(1).suffix(" s"));
                    ui.label("easing over");
                    ui.add(egui::DragValue::new(&mut e.zoom_ease).range(0.0..=2.0).speed(0.02).max_decimals(2).suffix(" s"));
                });
                ui.end_row();
                ui.label("New blurs");
                ui.horizontal(|ui| {
                    for style in crate::effects::HideStyle::ALL {
                        ui.selectable_value(&mut e.hide_style, style, style.label());
                    }
                    ui.add(egui::Slider::new(&mut e.hide_strength, 0.1..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                });
                ui.end_row();
                ui.label("Undo history");
                ui.add(egui::DragValue::new(&mut e.undo_steps).range(5..=1000).suffix(" steps"));
                ui.end_row();
            });
            theme::switch(ui, &mut e.tabs, "Keep editing and exporting on separate tabs");
        });
        card(ui, "After exporting", |ui| {
            theme::switch(ui, &mut self.cfg.reveal_after_export, "Show the file in my file manager");
        });
    }

    fn page_sharing(&mut self, ui: &mut egui::Ui) {
        card(ui, "Discord copies", |ui| {
            ui.horizontal(|ui| {
                ui.label("\u{201c}Make a Discord copy\u{201d} fits clips into");
                let label = |mb: f64| match mb as u32 {
                    10 => "10 MB (free)",
                    50 => "50 MB (Nitro Basic)",
                    _ => "500 MB (Nitro)",
                };
                egui::ComboBox::from_id_salt("discord-mb").width(170.0).selected_text(label(self.cfg.discord_mb)).show_ui(ui, |ui| {
                    for mb in [10.0, 50.0, 500.0] {
                        ui.selectable_value(&mut self.cfg.discord_mb, mb, label(mb));
                    }
                });
            });
            hint(
                ui,
                "Right-click a clip in the library and choose Make a Discord copy. It's saved in Exports and copied, ready to paste with Ctrl+V.",
            );
        });
        card(ui, "Post to Discord", |ui| self.discord_channels_card(ui));
        card(ui, "Send to phone", |ui| {
            use crate::config::PhoneSend;
            theme::switch(ui, &mut self.cfg.phone.enabled, "Offer \u{201c}Send to phone\u{201d} on clips");
            when(ui, self.cfg.phone.enabled, |ui| {
                egui::Grid::new("phone").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                    ui.label("Send");
                    let label = |s: PhoneSend| match s {
                        PhoneSend::Auto => "The clip, or a copy if the phone can't play it",
                        PhoneSend::Original => "The clip as it is",
                        PhoneSend::Friendly => "Always a phone-friendly copy",
                    };
                    egui::ComboBox::from_id_salt("phone-send").width(300.0).selected_text(label(self.cfg.phone.send)).show_ui(ui, |ui| {
                        for s in [PhoneSend::Auto, PhoneSend::Original, PhoneSend::Friendly] {
                            ui.selectable_value(&mut self.cfg.phone.send, s, label(s));
                        }
                    });
                    ui.end_row();
                    ui.label("Link works for");
                    egui::ComboBox::from_id_salt("phone-minutes")
                        .width(120.0)
                        .selected_text(format!("{} min", self.cfg.phone.minutes))
                        .show_ui(ui, |ui| {
                            for m in [5, 15, 30, 60] {
                                ui.selectable_value(&mut self.cfg.phone.minutes, m, format!("{m} min"));
                            }
                        });
                    ui.end_row();
                    ui.label("Port");
                    ui.horizontal(|ui| {
                        let mut fixed = self.cfg.phone.port != 0;
                        if theme::switch(ui, &mut fixed, "Always use").changed() {
                            self.cfg.phone.port = if fixed { 47615 } else { 0 };
                        }
                        if fixed {
                            ui.add(egui::DragValue::new(&mut self.cfg.phone.port).range(1024..=65535));
                        } else {
                            ui.label(RichText::new("any free one").color(DIM()));
                        }
                    });
                    ui.end_row();
                });
                hint(
                    ui,
                    "Right-click a clip and choose Send to phone, then scan the code with your phone. The clip goes straight from this computer to your phone over your own network, never through the internet. A phone-friendly copy is H.264 with all audio mixed into one track, at 1080p at most.",
                );
            });
        });
        card(ui, "Your setup", |ui| self.setups_card(ui));
    }

    fn page_cleanup(&mut self, ui: &mut egui::Ui) {
        let mut run_now = false;
        card(ui, "Automatic cleanup", |ui| {
            theme::switch(ui, &mut self.cfg.cleanup_enabled, "Move old clips to the trash automatically");
            when(ui, self.cfg.cleanup_enabled, |ui| {
                egui::Grid::new("cleanup").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                    ui.label("When clips use more than");
                    ui.add(
                        egui::DragValue::new(&mut self.cfg.cleanup_max_gb)
                            .range(0.0..=10000.0)
                            .speed(1.0)
                            .custom_formatter(|v, _| if v <= 0.0 { "no limit".into() } else { format!("{v:.0} GB") }),
                    );
                    ui.end_row();
                    ui.label("Or are older than");
                    ui.add(
                        egui::DragValue::new(&mut self.cfg.cleanup_max_days)
                            .range(0..=3650)
                            .speed(1.0)
                            .custom_formatter(|v, _| if v <= 0.0 { "never".into() } else { format!("{v:.0} days") }),
                    );
                    ui.end_row();
                });
                theme::switch(ui, &mut self.cfg.cleanup_sessions, "Clean up full session recordings too");
            });
            hint(
                ui,
                "Favourites (★) and exports are never touched and don't count toward the limit, clips from the last hour are left alone, and everything goes to your desktop's trash, so you can restore it.",
            );
            let list = self.cleanup_list();
            let bytes: u64 = list.iter().filter_map(|p| self.lib.clips.iter().find(|c| &c.path == p)).map(|c| c.size).sum();
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if list.is_empty() {
                        "Nothing to clean up right now.".to_string()
                    } else {
                        format!(
                            "Right now this would move {} clip{} ({}) to the trash.",
                            list.len(),
                            if list.len() == 1 { "" } else { "s" },
                            human_size(bytes)
                        )
                    })
                    .color(if list.is_empty() { DIM() } else { PINK() }),
                );
                if !list.is_empty() && self.cfg.cleanup_enabled && theme::ghost_button(ui, "Clean up now").clicked() {
                    run_now = true;
                }
            });
        });
        if run_now {
            self.run_cleanup();
        }
    }

    pub(super) fn cleanup_list(&self) -> Vec<PathBuf> {
        if !self.cfg.cleanup_enabled {
            return vec![];
        }
        let max_bytes = (self.cfg.cleanup_max_gb.max(0.0) as f64 * 1e9) as u64;
        let max_age = (self.cfg.cleanup_max_days > 0).then(|| std::time::Duration::from_secs(self.cfg.cleanup_max_days as u64 * 86400));
        crate::library::cleanup_candidates(
            &self.lib.clips,
            max_bytes,
            max_age,
            self.cfg.import.keep_from_cleanup,
            !self.cfg.cleanup_sessions,
            std::time::SystemTime::now(),
        )
    }

    pub(super) fn run_cleanup(&mut self) {
        let mut list = self.cleanup_list();
        list.retain(|p| self.editor.as_ref().is_none_or(|e| &e.clip.path != p));
        if list.is_empty() {
            return;
        }
        let n = list.len() - self.lib.trash(&list).len();
        if n > 0 {
            self.toast(format!("Auto-cleanup moved {n} old clip{} to the trash", if n == 1 { "" } else { "s" }), DIM());
        }
    }

    pub(super) fn poll_update_check(&mut self) {
        let Some(Ok(r)) = self.settings_ui.update_rx.as_ref().map(Receiver::try_recv) else { return };
        self.settings_ui.update_rx = None;
        if r.is_ok() {
            self.cfg.last_update_check = Some(jiff::Timestamp::now().as_second());
            self.cfg.save();
        }
        if let Ok(Some(rel)) = &r
            && std::mem::take(&mut self.settings_ui.update_auto)
            && self.cfg.skipped_version.as_deref() != Some(rel.version.as_str())
        {
            let msg = format!("MimiClip {} is available – see Settings › Updates", rel.version);
            hotkeys::notify("Update available", &msg, Some(&self.icon_path));
            self.toast(msg, PINK());
        }
        self.settings_ui.update_plan = match &r {
            Ok(Some(rel)) => std::env::current_exe().ok().map(|exe| crate::updater::plan(rel, &exe)),
            _ => None,
        };
        self.settings_ui.update_result = Some(r);
    }

    fn update_available(&mut self, ui: &mut egui::Ui, r: &Release) {
        let skipped = self.cfg.skipped_version.as_deref() == Some(r.version.as_str());
        ui.label(
            RichText::new(format!("MimiClip {} is available{}", r.version, if skipped { " (skipped)" } else { "" }))
                .font(font_semi(14.0))
                .color(PINK()),
        );
        let notes = plain_notes(&r.notes);
        if !notes.is_empty() {
            ui.label(RichText::new(notes).font(font(12.0)).color(DIM()));
        }
        ui.add_space(4.0);
        let stage = self.settings_ui.update_job.as_ref().filter(|j| j.version == r.version).map(|j| j.stage());
        let plan = self.settings_ui.update_plan.clone();
        let can_install = plan.as_ref().is_some_and(|p| !matches!(p, Plan::Manual(_)));
        let mut start = false;
        let mut cancel = false;
        match &stage {
            None => {
                theme::button_row(ui, |ui| {
                    if can_install && theme::primary_button(ui, "Download and install", PINK(), true).clicked() {
                        start = true;
                    }
                    if !r.url.is_empty() && theme::ghost_button(ui, "Open release page").clicked() {
                        open_external(&r.url);
                    }
                    if !skipped && theme::ghost_button(ui, "Skip this version").clicked() {
                        self.cfg.skipped_version = Some(r.version.clone());
                    }
                });
                if let Some(p) = &plan {
                    hint(ui, &p.summary());
                }
            }
            Some(Stage::Downloading { done, total }) => {
                let text = if *total > 0 {
                    format!("Downloading… {} of {}", crate::media::human_size(*done), crate::media::human_size(*total))
                } else {
                    format!("Downloading… {}", crate::media::human_size(*done))
                };
                let frac = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(frac).text(text).animate(*total == 0));
                cancel = ui.button("Cancel").clicked();
            }
            Some(Stage::Verifying) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking the download…");
                });
            }
            Some(Stage::Building(step)) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(step);
                });
                hint(ui, "You can keep using MimiClip while it builds.");
                cancel = ui.button("Cancel").clicked();
            }
            Some(Stage::Installing) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Installing…");
                });
            }
            Some(Stage::Ready(f)) => {
                let (msg, button) = match f {
                    Finish::Restart(_) => ("installed. Restart MimiClip to start using it.", "Restart now"),
                    Finish::Setup { .. } | Finish::Portable { .. } => {
                        ("downloaded. MimiClip will close, install it and open again.", "Install and restart")
                    }
                };
                ui.label(RichText::new(format!("MimiClip {} is {msg}", r.version)).color(GREEN()));
                if matches!(self.rec.state, RecState::Running { .. }) {
                    hint(ui, "Restarting ends the replay buffer. Save a clip first if you want to keep the last few minutes.");
                }
                if theme::primary_button(ui, button, PINK(), true).clicked() {
                    match crate::updater::finish(f, &r.version) {
                        Ok(()) => self.quit(ui.ctx()),
                        Err(e) => self.toast(e, RED()),
                    }
                }
            }
            Some(Stage::Failed(e)) => {
                ui.label(RichText::new(format!("The update didn't install: {e}")).color(RED()));
                ui.horizontal(|ui| {
                    if can_install && theme::ghost_button(ui, "Try again").clicked() {
                        start = true;
                    }
                    if !r.url.is_empty() && theme::ghost_button(ui, "Open release page").clicked() {
                        open_external(&r.url);
                    }
                });
            }
        }
        if cancel && let Some(j) = &self.settings_ui.update_job {
            j.cancel();
        }
        if start && let Some(p) = plan {
            self.settings_ui.update_failed = None;
            let key = r.private().then(|| self.cfg.beta_key.clone());
            self.settings_ui.update_job = Some(crate::updater::Job::start(p, r.version.clone(), key, ui.ctx().clone()));
        }
    }

    fn try_beta_key(&mut self, ctx: &egui::Context) {
        let key = self.settings_ui.beta_typed.trim().to_uppercase();
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(updates::private(&updates::beta_server(), &key).map(|_| key));
            c.request_repaint();
        });
        self.settings_ui.beta_rx = Some(rx);
        self.settings_ui.beta_trouble = None;
    }

    fn poll_beta_key(&mut self, ctx: &egui::Context) {
        let Some(Ok(r)) = self.settings_ui.beta_rx.as_ref().map(Receiver::try_recv) else { return };
        self.settings_ui.beta_rx = None;
        match r {
            Ok(key) => {
                self.settings_ui.beta_typed.clear();
                self.cfg.beta_key = key;
                self.cfg.update_channel = UpdateChannel::Beta;
                self.cfg.save();
                self.start_update_check(ctx);
            }
            Err(e) => self.settings_ui.beta_trouble = Some(e),
        }
    }

    fn beta_key_row(&mut self, ui: &mut egui::Ui) {
        self.poll_beta_key(ui.ctx());
        if !self.cfg.beta_key.is_empty() {
            ui.horizontal(|ui| {
                let ending: String = self.cfg.beta_key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
                ui.label(format!("Beta key ending in {ending}"));
                if theme::ghost_button(ui, "Remove").clicked() {
                    self.cfg.beta_key.clear();
                }
            });
            return;
        }
        let busy = self.settings_ui.beta_rx.is_some();
        let typed = &mut self.settings_ui.beta_typed;
        let used = ui.horizontal(|ui| {
            ui.label("Beta key");
            let field = egui::TextEdit::singleline(typed).id_salt("beta-key").hint_text("MIMI-XXXX-XXXX-XXXX-XXXX").char_limit(60);
            let r = ui.add_enabled(!busy, field.desired_width(240.0));
            let entered = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ready = !busy && !typed.trim().is_empty();
            theme::ghost_button_if(ui, ready, "Use this key").clicked() || (entered && ready)
        });
        if busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking the key…");
            });
        }
        if let Some(e) = &self.settings_ui.beta_trouble {
            ui.label(RichText::new(e).color(RED()));
        }
        if updates::is_beta() {
            hint(ui, "This is a private beta. Enter the key you downloaded it with to get the next one here.");
        } else {
            hint(ui, "Only for private betas. Without a key you get the early builds that are open to everyone.");
        }
        if used.inner {
            self.try_beta_key(ui.ctx());
        }
    }

    fn page_updates(&mut self, ui: &mut egui::Ui) {
        card(ui, "This version", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("MimiClip {}", updates::CURRENT)).font(font_bold(18.0)));
                let beta = updates::is_beta() || self.cfg.update_channel == UpdateChannel::Beta;
                theme::pill(ui, if beta { "Beta" } else { "Stable" }, BG0(), BLUE());
            });
            ui.add_space(6.0);
            if let Some(why) = &self.settings_ui.update_failed {
                ui.label(RichText::new(why).color(RED()));
                ui.add_space(6.0);
            }
            let available = match &self.settings_ui.update_result {
                Some(Ok(Some(r))) if self.settings_ui.update_rx.is_none() => Some(r.clone()),
                _ => None,
            };
            match (&self.settings_ui.update_rx, &self.settings_ui.update_result) {
                (Some(_), _) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Checking…");
                    });
                }
                (None, Some(Ok(None))) => {
                    ui.label(RichText::new("You're up to date.").color(GREEN()));
                }
                (None, Some(Ok(Some(_)))) => {}
                (None, Some(Err(e))) => {
                    ui.label(RichText::new(format!("Couldn't check: {e}")).color(RED()));
                }
                (None, None) => {
                    let when =
                        self.cfg.last_update_check.and_then(|t| jiff::Timestamp::from_second(t).ok()).map(crate::library::display_time);
                    ui.label(
                        RichText::new(match when {
                            Some(w) => format!("Last checked {w}"),
                            None => "Not checked yet".into(),
                        })
                        .color(DIM()),
                    );
                }
            }
            if let Some(r) = available {
                self.update_available(ui, &r);
            }
            ui.add_space(6.0);
            let busy = self.settings_ui.update_job.as_ref().is_some_and(|j| j.busy());
            if theme::ghost_button_if(ui, self.settings_ui.update_rx.is_none() && !busy, "Check for updates").clicked() {
                self.start_update_check(ui.ctx());
            }
        });
        let was = (self.cfg.update_channel, self.cfg.beta_key.clone());
        card(ui, "Update settings", |ui| {
            theme::switch(ui, &mut self.cfg.update_check, "Check for updates when MimiClip starts (at most once a day)");
            ui.horizontal(|ui| {
                ui.label("Channel");
                theme::segments(ui, |ui| {
                    ui.selectable_value(&mut self.cfg.update_channel, UpdateChannel::Stable, "Stable");
                    ui.selectable_value(&mut self.cfg.update_channel, UpdateChannel::Beta, "Beta (early builds)");
                });
            });
            let beta = self.cfg.update_channel == UpdateChannel::Beta;
            if beta || updates::is_beta() {
                self.beta_key_row(ui);
            }
            let asked = if beta && !self.cfg.beta_key.is_empty() { "GitHub, and mimiclip.cc with your beta key," } else { "GitHub" };
            hint(
                ui,
                &format!(
                    "Checks contact {asked} using curl. MimiClip only downloads and installs an update when you click Download and install, and checks every download against the release's checksums first.",
                ),
            );
        });
        let changed = was != (self.cfg.update_channel, self.cfg.beta_key.clone());
        if changed && !self.settings_ui.update_job.as_ref().is_some_and(|j| j.busy()) {
            self.settings_ui.update_result = None;
        }
        card(ui, "What's new", |ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            for (ver, items) in updates::CHANGELOG {
                ui.label(RichText::new(format!("Version {ver}")).font(font_semi(14.0)));
                for it in *items {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("•").color(PINK()));
                        ui.label(RichText::new(*it).color(DIM()));
                    });
                }
                ui.add_space(6.0);
            }
        });
    }

    pub(super) fn start_update_check(&mut self, ctx: &egui::Context) {
        if self.settings_ui.update_rx.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let (beta, key) = (self.cfg.update_channel == UpdateChannel::Beta, self.cfg.beta_key.clone());
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(updates::check(beta, &key));
            c.request_repaint();
        });
        self.settings_ui.update_rx = Some(rx);
        self.settings_ui.update_result = None;
        self.settings_ui.update_auto = false;
    }

    pub(super) fn maybe_auto_update_check(&mut self, ctx: &egui::Context) {
        let due = self.cfg.last_update_check.is_none_or(|t| jiff::Timestamp::now().as_second() - t > 86400);
        if self.cfg.update_check && due {
            self.start_update_check(ctx);
            self.settings_ui.update_auto = true;
        }
    }

    fn page_advanced(&mut self, ui: &mut egui::Ui) {
        card(ui, "Troubleshooting", |ui| {
            ui.horizontal_wrapped(|ui| {
                if theme::primary_button(ui, "Open log terminal", BLUE(), true).clicked() {
                    self.open_terminal(ui.ctx());
                }
                if theme::ghost_button(ui, "Open log folder").clicked() {
                    open_external(crate::diagnostics::folder());
                }
            });
            hint(
                ui,
                "Use Export log in the terminal to save recent events. The log folder holds the current and previous log, up to 1 MiB each.",
            );
            if theme::switch(ui, &mut self.cfg.debug_log, "Extra recorder output in the launching console").changed() {
                crate::recorder::set_debug(self.cfg.debug_log);
            }
            hint(ui, "The log terminal works independently of this setting.");
            ui.add_space(6.0);
            let log = self.rec.log_tail();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Recorder output").font(font_semi(13.0)));
                if !log.is_empty() && theme::mini_button(ui, "Copy").clicked() {
                    ui.ctx().copy_text(log.join("\n"));
                }
            });
            egui::Frame::new().fill(BG0()).corner_radius(CornerRadius::same(R_SM)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if log.is_empty() {
                    ui.label(RichText::new("Nothing yet. Start the replay buffer to see its output here.").font(mono(11.5)).color(FAINT()));
                } else {
                    egui::ScrollArea::vertical().max_height(160.0).stick_to_bottom(true).show(ui, |ui| {
                        for l in log.iter().rev().take(60).rev() {
                            ui.label(RichText::new(l).font(mono(11.0)).color(DIM()));
                        }
                    });
                }
            });
        });
        card(ui, "Folders & caches", |ui| {
            ui.horizontal_wrapped(|ui| {
                if theme::ghost_button(ui, "Open settings folder").clicked() {
                    open_external(crate::config::config_dir());
                }
                if theme::ghost_button(ui, "Open cache folder").clicked() {
                    let d = crate::config::cache_dir();
                    let _ = std::fs::create_dir_all(&d);
                    open_external(&d);
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if theme::ghost_button(ui, "Re-test encoders").clicked() {
                    self.test_encoders_again();
                    self.toast("Testing encoders…", DIM());
                }
                if theme::ghost_button(ui, "Clear thumbnail cache").clicked() {
                    let _ = std::fs::remove_dir_all(crate::config::cache_dir().join("thumbs"));
                    self.thumbs.clear();
                    self.thumb_missing.clear();
                    self.lib.rescan();
                    self.toast("Thumbnails will be rebuilt", DIM());
                }
                if theme::ghost_button(ui, "Clear drag-out files").clicked() {
                    let _ = std::fs::remove_dir_all(self.cfg.clips_dir.join(crate::editor::SHARE_DIR));
                    self.toast("Cleared", DIM());
                }
            });
        });
        card(ui, "Reset", |ui| {
            hint(ui, "Puts every setting back to how it was on first launch. Your clips, clip titles and favourites stay.");
            ui.add_space(4.0);
            if !self.settings_ui.confirm_reset {
                if theme::ghost_button(ui, "Reset all settings…").clicked() {
                    self.settings_ui.confirm_reset = true;
                }
            } else {
                theme::button_row(ui, |ui| {
                    if theme::primary_button(ui, "Yes, reset everything", RED(), true).clicked() {
                        let clips_dir = self.cfg.clips_dir.clone();
                        self.cfg = Config { clips_dir, ..Config::default() };
                        let _ = set_launch_at_login(false, false);
                        crate::recorder::set_debug(false);
                        self.controller.set(&self.cfg.controller);
                        #[cfg(windows)]
                        hotkeys::rebind(Some(&self.cfg.hotkeys));
                        self.apply_theme(ui.ctx());
                        ui.ctx().set_zoom_factor(1.0);
                        self.settings_ui.confirm_reset = false;
                        self.toast("Settings reset", DIM());
                    }
                    if theme::ghost_button(ui, "Cancel").clicked() {
                        self.settings_ui.confirm_reset = false;
                    }
                });
            }
        });
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_uninstall(&mut self, ctx: &egui::Context, clips: bool) {
        self.settings_page = SettingsPage::Uninstall;
        self.settings_ui.uninstall_clips = clips;
        self.uninstall(ctx);
    }

    pub(super) fn uninstall(&mut self, ctx: &egui::Context) {
        let program = self.settings_ui.uninstall_program.get_or_insert_with(crate::uninstall::this_program).clone();
        let root = self.cfg.clips_dir.clone();
        let paths: Vec<PathBuf> = self.lib.clips.iter().map(|c| c.path.clone()).collect();
        let clips = crate::uninstall::clip_files(&paths, &root);
        #[cfg(windows)]
        let real = crate::desktop::profile().is_none();
        #[cfg(unix)]
        let real = true;
        #[cfg_attr(unix, allow(unused_mut))]
        let mut registry = Vec::new();
        if real {
            let _ = set_launch_at_login(false, false);
            #[cfg(windows)]
            registry.push(format!(r"Software\Classes\AppUserModelId\{}", hotkeys::APP_ID));
        }
        let delete_clips = self.settings_ui.uninstall_clips.then_some(root.as_path());
        let steps = crate::uninstall::steps(&program, &crate::uninstall::own_folders(), &clips, delete_clips, &registry);
        log::info("App", format!("Uninstalling | {} steps | clips deleted={}", steps.len(), delete_clips.is_some()));
        match crate::uninstall::start(&steps) {
            Ok(()) => {
                self.disconnect_games();
                self.quit(ctx);
            }
            Err(e) => self.toast(e, RED()),
        }
    }

    fn page_uninstall(&mut self, ui: &mut egui::Ui) {
        let program = self.settings_ui.uninstall_program.get_or_insert_with(crate::uninstall::this_program).clone();
        let root = self.cfg.clips_dir.clone();
        let paths: Vec<PathBuf> = self.lib.clips.iter().map(|c| c.path.clone()).collect();
        let clips: HashSet<PathBuf> = crate::uninstall::clip_files(&paths, &root).into_iter().collect();
        let bytes: u64 = self.lib.clips.iter().filter(|c| clips.contains(&c.path)).map(|c| c.size).sum();
        card(ui, "Uninstall MimiClip", |ui| {
            hint(ui, "Removes MimiClip from this computer. MimiClip closes first, then these are removed:");
            ui.add_space(4.0);
            let keep = matches!(program, crate::uninstall::Program::Keep(_));
            let item = |ui: &mut egui::Ui, text: &str, color: Color32| {
                ui.label(RichText::new(format!("•  {text}")).color(color));
            };
            item(ui, &program.summary(), if keep { FAINT() } else { DIM() });
            item(ui, "Your settings, library details such as favourites and markers, and saved pictures", DIM());
            item(ui, "Thumbnails, logs and the replay buffer", DIM());
            item(ui, "Starting MimiClip when you log in", DIM());
            if self.placed_in_games() {
                item(ui, "What automatic clips added to your games' settings", DIM());
            }
            ui.add_space(10.0);

            let label = format!("Also delete my clips, screenshots and exports ({} files, {})", clips.len(), human_size(bytes));
            ui.checkbox(&mut self.settings_ui.uninstall_clips, RichText::new(label).font(font_semi(14.0)));
            if self.settings_ui.uninstall_clips {
                ui.label(
                    RichText::new(format!(
                        "They're deleted for good, not moved to the {}. Other files in {} stay.",
                        if cfg!(windows) { "Recycle Bin" } else { "trash" },
                        root.display()
                    ))
                    .color(RED()),
                );
            } else {
                hint(ui, &format!("Your clips stay in {}.", root.display()));
            }
            ui.add_space(10.0);

            if !self.settings_ui.confirm_uninstall {
                if theme::primary_button(ui, "Uninstall MimiClip…", RED(), true).clicked() {
                    self.settings_ui.confirm_uninstall = true;
                }
                return;
            }
            let warning = if self.settings_ui.uninstall_clips {
                format!("This can't be undone. MimiClip and {} of your clips ({}) will be deleted.", clips.len(), human_size(bytes))
            } else {
                "This can't be undone. Your clips are kept.".to_string()
            };
            ui.label(RichText::new(warning).font(font_semi(14.0)).color(RED()));
            ui.add_space(4.0);
            theme::button_row(ui, |ui| {
                if theme::primary_button(ui, "Yes, uninstall", RED(), true).clicked() {
                    self.uninstall(ui.ctx());
                }
                if theme::ghost_button(ui, "Cancel").clicked() {
                    self.settings_ui.confirm_uninstall = false;
                }
            });
        });
    }
}

fn pick_image() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
        .set_directory(dirs::picture_dir().unwrap_or_default())
        .pick_file()
}

const CLIP_SOUND: &[u8] = include_bytes!("../../assets/sounds/clip-saved.wav");

fn builtin_sound() -> Option<PathBuf> {
    let p = config::cache_dir().join("clip-saved.wav");
    if std::fs::metadata(&p).is_ok_and(|m| m.len() == CLIP_SOUND.len() as u64) {
        return Some(p);
    }
    std::fs::create_dir_all(p.parent()?).ok()?;
    let tmp = p.with_extension("part");
    std::fs::write(&tmp, CLIP_SOUND).ok()?;
    std::fs::rename(&tmp, &p).ok()?;
    Some(p)
}

#[cfg(windows)]
pub fn play_save_sound(cfg: &Config) {
    let volume = cfg.save_sound_volume.clamp(0.0, 1.0);
    let file = cfg.save_sound_file.clone().filter(|p| p.is_file());
    std::thread::spawn(move || {
        let Some(path) = file.or_else(builtin_sound) else { return };
        if let Ok(mut child) = crate::process::command("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(path)
            .args(["-vn", "-af", &format!("volume={volume}"), "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1"])
            .stdout(std::process::Stdio::piped())
            .spawn()
        {
            crate::audio::play(child.stdout.take().unwrap());
            let _ = child.wait();
        }
    });
}

#[cfg(unix)]
pub fn play_save_sound(cfg: &Config) {
    const SOUNDS: [&str; 4] = [
        "/usr/share/sounds/freedesktop/stereo/camera-shutter.oga",
        "/usr/share/sounds/freedesktop/stereo/screen-capture.oga",
        "/usr/share/sounds/freedesktop/stereo/complete.oga",
        "/usr/share/sounds/ocean/stereo/completion-success.oga",
    ];
    let vol = cfg.save_sound_volume.clamp(0.0, 1.0);
    let builtin = builtin_sound();
    let own = cfg.save_sound_file.as_deref().filter(|p| p.exists());
    let file = own.or(builtin.as_deref()).or_else(|| SOUNDS.iter().map(Path::new).find(|f| f.exists()));
    if let Some(f) = file {
        use std::process::Command;
        let pw = || crate::process::spawn_detached(Command::new("pw-play").arg(format!("--volume={vol:.2}")).arg(f));
        let pa = || crate::process::spawn_detached(Command::new("paplay").arg(format!("--volume={}", (vol * 65536.0) as u32)).arg(f));
        if pw() || pa() {
            return;
        }
    }
    crate::process::spawn_detached(std::process::Command::new("canberra-gtk-play").args(["-i", "camera-shutter"]));
}

const THEME_CARD: f32 = 196.0;
const THEME_GAP: f32 = 12.0;

fn theme_card(ui: &mut egui::Ui, t: &Theme, w: f32, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 164.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, t.name));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = ui.painter_at(rect.expand(1.0));
    let pal = &t.pal;
    let bar = |at: Pos2, w: f32, h: f32, col: Color32| p.rect_filled(Rect::from_min_size(at, Vec2::new(w, h)), h / 2.0, col);
    let view = Rect::from_min_size(rect.min, Vec2::new(w, 108.0));
    p.rect_filled(rect, CornerRadius::same(R_MD), if resp.hovered() { BG3() } else { BG2() });
    p.rect_filled(view, CornerRadius { nw: R_MD, ne: R_MD, sw: 0, se: 0 }, pal.bg0);

    let side = Rect::from_min_size(view.min, Vec2::new(40.0, view.height()));
    p.rect_filled(side, CornerRadius { nw: R_MD, ..Default::default() }, pal.bg1);
    let face = Pos2::new(side.center().x, side.top() + 24.0);
    if t.ears {
        for s in [-1.0f32, 1.0] {
            let ear = vec![face + Vec2::new(s * 6.5, -2.0), face + Vec2::new(s * 6.0, -11.0), face + Vec2::new(s * 1.0, -6.0)];
            p.add(egui::Shape::convex_polygon(ear, pal.accent, Stroke::NONE));
        }
    }
    p.circle_filled(face, 7.0, pal.accent);
    p.circle_filled(face, 3.5, pal.bg1);
    for i in 0..4 {
        let at = Pos2::new(side.left() + 9.0, side.top() + 42.0 + i as f32 * 14.0);
        bar(at, 22.0, 5.0, if i == 0 { pal.accent2 } else { pal.faint });
    }

    let main = Rect::from_min_max(Pos2::new(side.right(), view.top()), view.max);
    let art = ui.painter_at(main);
    let o = themes::DecoOpts { time: 0.0, animate: false, density: 1.0, strength: 0.5 };
    themes::header_art(&art, main, t, pal, &o);
    let marks = t.deco.iter().filter(|d| !d.is_scene()).cycle().take(if t.deco.iter().all(|d| d.is_scene()) { 0 } else { 3 });
    for (i, d) in marks.enumerate() {
        let at = main.left_top() + Vec2::new(main.width() * (0.44 + i as f32 * 0.19), 40.0 - (i % 2) as f32 * 13.0);
        let col = if i % 2 == 0 { pal.accent } else { pal.accent2 };
        themes::draw(&art, *d, at, 9.0, -0.3 + i as f32 * 0.4, col, pal.bg0);
    }
    bar(main.left_top() + Vec2::new(10.0, 15.0), 38.0, 6.0, pal.text);
    bar(main.left_top() + Vec2::new(10.0, 26.0), 26.0, 4.0, pal.dim);
    let tile = (main.width() - 28.0) / 2.0;
    for (i, col) in [pal.accent, pal.accent2].into_iter().enumerate() {
        let clip =
            Rect::from_min_size(Pos2::new(main.left() + 10.0 + i as f32 * (tile + 8.0), main.bottom() - 48.0), Vec2::new(tile, 38.0));
        p.rect(clip, CornerRadius::same(5), pal.bg2, Stroke::new(1.0, pal.line), egui::StrokeKind::Inside);
        bar(clip.left_top() + Vec2::new(7.0, 9.0), tile * 0.6, 5.0, pal.text);
        bar(clip.left_top() + Vec2::new(7.0, 23.0), tile * 0.42, 7.0, col);
    }

    let band = view.width() / t.ribbon.len() as f32;
    for (i, c) in t.ribbon.iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(view.left() + band * i as f32, view.bottom()), Vec2::new(band + 0.5, 4.0));
        p.rect_filled(r.intersect(rect), 0.0, *c);
    }
    p.text(Pos2::new(rect.left() + 12.0, view.bottom() + 11.0), egui::Align2::LEFT_TOP, t.name, font_semi(14.0), TEXT());
    let blurb = p.layout(t.blurb.to_string(), font(11.0), DIM(), w * 2.0);
    let fits = blurb.size().x <= w - 24.0;
    p.with_clip_rect(rect.shrink2(Vec2::new(12.0, 0.0))).galley(Pos2::new(rect.left() + 12.0, view.bottom() + 32.0), blurb, DIM());
    let edge = match (selected, resp.hovered() || resp.has_focus()) {
        (true, _) => Stroke::new(2.0, BLUE()),
        (_, true) => Stroke::new(1.0, BLUE()),
        _ => Stroke::new(1.0, LINE()),
    };
    theme::stroke_rect(&p, rect, R_MD, edge);
    if selected {
        let c = Pos2::new(rect.right() - 18.0, view.bottom() + 20.0);
        p.circle_filled(c, 9.0, BLUE());
        p.line_segment([c + Vec2::new(-4.0, 0.0), c + Vec2::new(-1.0, 3.0)], Stroke::new(2.0, BG0()));
        p.line_segment([c + Vec2::new(-1.0, 3.0), c + Vec2::new(4.5, -3.5)], Stroke::new(2.0, BG0()));
    }
    if fits { resp } else { resp.on_hover_text(t.blurb) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_built_in_clip_sound_is_a_wav() {
        assert_eq!(&super::CLIP_SOUND[..4], b"RIFF");
        assert_eq!(&super::CLIP_SOUND[8..12], b"WAVE");
    }
}

fn plain_notes(notes: &str) -> String {
    let lines: Vec<String> = notes
        .lines()
        .map(|l| {
            let l: String = l.chars().filter(|c| (*c as u32) < 0x2190 || ('\u{2190}'..='\u{21ff}').contains(c)).collect();
            let l = l.trim().trim_start_matches('#').trim();
            let l = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).map_or(l.to_string(), |b| format!("• {b}"));
            l.replace("**", "").replace('`', "")
        })
        .collect();
    let mut out: Vec<&str> = vec![];
    for l in &lines {
        if !(l.is_empty() && out.last().is_none_or(|p| p.is_empty())) {
            out.push(l);
        }
        if out.len() == 8 {
            break;
        }
    }
    out.join("\n").trim().to_string()
}

#[cfg(test)]
mod notes_tests {
    #[test]
    fn long_explanations_start_with_a_whole_sentence() {
        let long =
            "It saves the last minute of your game. Then it waits for the next one, and the one after that, until you tell it to stop.";
        assert_eq!(super::split_hint(long), Some("It saves the last minute of your game."));
        assert_eq!(super::split_hint("Short. Text stays whole."), None);
        let one = "One long sentence that never stops, with commas, and more commas, and even more commas, right until the very end of it.";
        assert_eq!(super::split_hint(one), None);
        assert_eq!(super::split_hint(&"ä".repeat(80)), None);
    }

    #[test]
    fn release_notes_read_as_plain_text() {
        let md = "# \u{1f3ac} MimiClip v0.1.0 \u{2014} First Public Release\n\n\nMimiClip is **free**.\n\n## \u{2728} Features\n- Save `replays`\n";
        assert_eq!(
            super::plain_notes(md),
            "MimiClip v0.1.0 \u{2014} First Public Release\n\nMimiClip is free.\n\nFeatures\n• Save replays"
        );
    }
}
