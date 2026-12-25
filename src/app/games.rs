use super::*;
use crate::config::CustomGame;

pub enum Edit {
    Folder(Option<String>, String),
    Game(Vec<PathBuf>, String),
    AddGame(PathBuf, String),
}

impl App {
    pub(super) fn sync_game_rules(&mut self) {
        self.game_rules_at = Some(Instant::now());
        let used = self.lib.clips.iter().map(|c| &c.meta.game).chain(self.cfg.game_profiles.iter().map(|p| &p.game));
        self.games.set_rules(crate::game::Rules {
            custom: self.cfg.custom_games.clone(),
            ignored: self.cfg.not_games.clone(),
            used: used.cloned().collect(),
        });
    }

    pub(super) fn game_icon(&mut self, ctx: &egui::Context, game: &str) -> Option<TextureHandle> {
        let generation = self.games.icon_generation();
        if generation != self.icon_gen {
            self.icon_gen = generation;
            self.game_icons.retain(|_, t| t.is_some());
        }
        if let Some(t) = self.game_icons.get(game) {
            return t.clone();
        }
        let path = crate::gameicon::path_for(game);
        let tex = image::open(&path).ok().map(|img| {
            let rgba = img.to_rgba8();
            let ci = media::pixels(&rgba);
            ctx.load_texture(format!("game-icon:{game}"), ci, egui::TextureOptions::LINEAR)
        });
        self.game_icons.insert(game.to_string(), tex.clone());
        tex
    }

    pub(super) fn in_game(&self) -> bool {
        self.games.game_now().is_some()
    }

    pub(super) fn now_playing(&mut self, ui: &mut egui::Ui) {
        let game = if self.games_only() { self.games.game_now() } else { self.games.current() };
        let Some(game) = game else { return };
        let icon = self.game_icon(ui.ctx(), &game);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(t) = &icon {
                ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(16.0)).corner_radius(theme::corner(3)));
            }
            ui.label(RichText::new("Playing").font(font(11.5)).color(DIM()));
            ui.add(egui::Label::new(RichText::new(&game).font(font_semi(11.5)).color(GREEN())).truncate());
        });
    }

    pub(super) fn sidebar_folders(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            theme::section_title(ui, "Folders");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::quiet_button(ui, RichText::new("+").font(font_bold(15.0))).on_hover_text("New folder").clicked() {
                    self.edit = Some(Edit::Folder(None, String::new()));
                }
            });
        });
        let counts = self.lib.folder_counts(self.last_shots);
        let folders = self.cfg.folders.clone();
        if folders.is_empty() {
            ui.label(RichText::new("Press + to sort clips into folders").font(font(11.5)).color(FAINT()));
        }
        let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 2.0);
        for f in &folders {
            let sel = self.folder_filter.as_deref() == Some(f.as_str());
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
            let p = ui.painter();
            if sel {
                p.rect_filled(rect, theme::corner(R_SM), BG3());
            } else if resp.hovered() {
                p.rect_filled(rect, theme::corner(R_SM), BG2());
            }
            p.rect_filled(
                Rect::from_center_size(rect.left_center() + Vec2::new(12.0, 0.0), Vec2::new(9.0, 7.0)),
                theme::corner(2),
                folder_color(&self.cfg.folders, f),
            );
            let galley = ui.painter().layout_no_wrap(f.clone(), font(13.0), if sel { WHITE() } else { TEXT() });
            ui.painter_at(rect.with_max_x(rect.right() - 30.0)).galley(
                rect.left_center() + Vec2::new(24.0, -galley.size().y / 2.0),
                galley,
                TEXT(),
            );
            let n = counts.get(f).copied().unwrap_or(0);
            p.text(rect.right_center() - Vec2::new(8.0, 0.0), egui::Align2::RIGHT_CENTER, n.to_string(), mono(11.5), FAINT());
            if resp.clicked() {
                self.folder_filter = if sel { None } else { Some(f.clone()) };
                self.tab = Tab::All;
                self.view = self.home_view();
            }
            resp.context_menu(|ui| {
                if ui.button("Rename…").clicked() {
                    self.edit = Some(Edit::Folder(Some(f.clone()), f.clone()));
                    ui.close();
                }
                if ui.button(RichText::new("Delete folder (clips stay)").color(RED())).clicked() {
                    self.cfg.folders.retain(|x| x != f);
                    self.cfg.save();
                    self.lib.rename_folder(f, None);
                    if self.folder_filter.as_deref() == Some(f.as_str()) {
                        self.folder_filter = None;
                    }
                    ui.close();
                }
            });
        }
        ui.spacing_mut().item_spacing.y = spacing;
    }

    pub(super) fn home_view(&self) -> View {
        if self.last_shots { View::Screenshots } else { View::Library }
    }

    pub(super) fn selected_paths(&self) -> Vec<PathBuf> {
        self.lib.clips.iter().filter(|c| self.selected.contains(&c.path)).map(|c| c.path.clone()).collect()
    }

    pub(super) fn ask_trash(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.cfg.confirm_trash {
            self.confirm_trash = Some(paths);
        } else {
            self.trash_clips(&paths);
        }
    }

    pub(super) fn trash_clips(&mut self, paths: &[PathBuf]) {
        let (gone, failed) = self.lib.trash(paths);
        for p in paths.iter().filter(|p| !p.exists()) {
            self.selected.remove(p);
            if self.editor.as_ref().is_some_and(|e| &e.clip.path == p) {
                self.editor = None;
                self.view = View::Library;
            }
        }
        if let Some(e) = failed.first() {
            self.toast(format!("Couldn't trash {} clip(s): {e}", failed.len()), RED());
        }
        match gone.len() {
            0 => {}
            1 => self.trashed(gone, "Moved to trash".into(), true),
            n => self.trashed(gone, format!("Moved {n} clips to trash"), true),
        }
    }

    pub(super) fn selection_bar(&mut self, ui: &mut egui::Ui) {
        let films = self.lib.clips.iter().filter(|c| self.selected.contains(&c.path) && !c.is_shot).count();
        let (paths, all_fav, has, size, common) = {
            let picked: Vec<&Clip> = self.lib.clips.iter().filter(|c| self.selected.contains(&c.path)).collect();
            let has: Vec<(String, bool)> = self
                .cfg
                .folders
                .iter()
                .map(|f| (f.clone(), !picked.is_empty() && picked.iter().all(|c| c.meta.folders.contains(f))))
                .collect();
            let common = picked.first().map(|c| c.meta.game.clone()).filter(|g| picked.iter().all(|c| &c.meta.game == g));
            let paths: Vec<PathBuf> = picked.iter().map(|c| c.path.clone()).collect();
            (paths, picked.iter().all(|c| c.meta.favorite), has, picked.iter().map(|c| c.size).sum::<u64>(), common)
        };
        let mut act: Option<&str> = None;
        let mut folder: Option<(String, bool)> = None;
        egui::Frame::new()
            .fill(BLUE().gamma_multiply(0.12))
            .stroke(Stroke::new(1.0, BLUE().gamma_multiply(0.6)))
            .corner_radius(theme::corner(R_MD))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(RichText::new(format!("{} selected", paths.len())).font(font_bold(14.0)).color(WHITE()));
                    ui.label(RichText::new(human_size(size)).font(mono(12.0)).color(DIM()));
                    ui.add_space(8.0);
                    let (star, about) = if all_fav { ("☆", "Remove from favourites") } else { ("★", "Add to favourites") };
                    let star = ui.button(star);
                    theme::named(&star, about);
                    if star.on_hover_text(about).clicked() {
                        act = Some("fav");
                    }
                    ui.menu_button("Folders", |ui| {
                        for (f, on) in &has {
                            let mut v = *on;
                            if ui.checkbox(&mut v, f).clicked() {
                                folder = Some((f.clone(), v));
                            }
                        }
                        if !has.is_empty() {
                            ui.separator();
                        }
                        if ui.button("New folder…").clicked() {
                            act = Some("newfolder");
                            ui.close();
                        }
                    });
                    if ui.button("Game…").on_hover_text("Change which game they're from").clicked() {
                        act = Some("game");
                    }
                    if ui.button("Export…").on_hover_text("Export them all, one after another").clicked() {
                        act = Some("export");
                    }
                    if ui.button("Copy").on_hover_text("Ctrl+C · paste into Discord, a chat or a folder").clicked() {
                        act = Some("copy");
                    }
                    if films > 1 && ui.button("Sort").on_hover_text("Go through them one by one: keep, favourite, trash or post").clicked()
                    {
                        act = Some("sort");
                    }
                    if self.cfg.mix.montages && films > 0 {
                        let more = ui.button("Montage").on_hover_text("All of them in one video, one after the other, with a song");
                        if more.clicked() {
                            act = Some("montage");
                        }
                    }
                    if self.cfg.mix.angles && (2..=crate::mix::angles::MOST).contains(&films) {
                        let same = ui.button("All angles").on_hover_text("The same moment from everyone in one video");
                        if same.clicked() {
                            act = Some("angles");
                        }
                    }
                    if ui.button(RichText::new("Trash…").color(RED())).on_hover_text("Move them to the trash").clicked() {
                        act = Some("trash");
                    }
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let button = |text: &str| {
                        ui.painter().layout_no_wrap(text.into(), font.clone(), WHITE()).size().x + 2.0 * ui.spacing().button_padding.x + 8.0
                    };
                    let spare = ui.available_size_before_wrap().x - button("Select all") - button("×");
                    if spare > 0.0 {
                        ui.add_space(spare);
                    }
                    let all = ui.button("Select all").on_hover_text("Ctrl+A · Ctrl+click adds one, Shift+click adds a range");
                    self.select_all |= all.clicked();
                    let clear = ui.button("×");
                    theme::named(&clear, "Clear");
                    if clear.on_hover_text("Select nothing (Esc)").clicked() {
                        act = Some("clear");
                    }
                });
            });
        if let Some((f, add)) = folder {
            self.lib.update_many(&paths, |m| {
                m.folders.retain(|x| *x != f);
                if add {
                    m.folders.push(f.clone());
                }
            });
        }
        match act {
            Some("export") => self.open_batch(paths),
            Some("fav") => self.lib.update_many(&paths, |m| m.favorite = !all_fav),
            Some("newfolder") => self.edit = Some(Edit::Folder(None, String::new())),
            Some("game") => self.edit = Some(Edit::Game(paths, common.unwrap_or_default())),
            Some("trash") => self.ask_trash(paths),
            Some("copy") => self.copy_files(&paths),
            Some("sort") => {
                self.sort_clips(paths.into_iter().rev().collect(), false);
                self.selected.clear();
            }
            Some("montage") => {
                self.open_montage(&paths);
                self.selected.clear();
            }
            Some("angles") => {
                self.open_angles(&paths);
                self.selected.clear();
            }
            Some("clear") => self.selected.clear(),
            _ => {}
        }
    }

    pub(super) fn toggle_folder(&mut self, clip: &Path, folder: &str) {
        self.lib.update_meta(clip, |m| {
            if let Some(i) = m.folders.iter().position(|f| f == folder) {
                m.folders.remove(i);
            } else {
                m.folders.push(folder.to_string());
            }
        });
    }

    pub(super) fn games_dialogs(&mut self, ctx: &egui::Context) {
        let Some(edit) = self.edit.take() else { return };
        let mut keep = true;
        let mut commit = false;
        let (title, button, mut text) = match &edit {
            Edit::Folder(None, t) => ("New folder", "Create", t.clone()),
            Edit::Folder(Some(_), t) => ("Rename folder", "Rename", t.clone()),
            Edit::Game(_, t) => ("Change game", "Save", t.clone()),
            Edit::AddGame(_, t) => ("Add a game", "Add game", t.clone()),
        };
        let known: Vec<String> = match &edit {
            Edit::Game(..) => {
                let mut names: Vec<String> = Vec::new();
                for (g, _) in self.lib.games(false).into_iter().chain(self.lib.games(true)) {
                    if g != "Unsorted" && !names.contains(&g) {
                        names.push(g);
                    }
                }
                names.truncate(12);
                names
            }
            _ => Vec::new(),
        };
        let taken = |t: &str, cfg: &Config| match &edit {
            Edit::Folder(old, _) => cfg.folders.iter().any(|f| f.eq_ignore_ascii_case(t) && old.as_deref() != Some(f.as_str())),
            _ => false,
        };
        theme::dialog(ctx, "games-edit", 400.0, |ui| {
            ui.label(RichText::new(title).font(font_bold(18.0)));
            if let Edit::AddGame(p, _) = &edit {
                ui.label(RichText::new(hide::path(p)).font(mono(11.5)).color(DIM()));
                ui.label(
                    RichText::new("MimiClip will recognise this game whenever this file is running, and use its icon.")
                        .font(font(12.0))
                        .color(DIM()),
                );
            }
            ui.add_space(6.0);
            let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text("Name").desired_width(f32::INFINITY));
            r.request_focus();
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                commit = true;
            }
            if !known.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for g in &known {
                        if theme::mini_button(ui, g).clicked() {
                            text = g.clone();
                            commit = true;
                        }
                    }
                });
            }
            let clash = taken(text.trim(), &self.cfg);
            if clash {
                ui.label(RichText::new("There's already a folder with that name.").font(font(12.0)).color(PINK()));
            }
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                if theme::primary_button(ui, button, GREEN(), !text.trim().is_empty() && !clash).clicked() {
                    commit = true;
                }
                if theme::ghost_button(ui, "Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    keep = false;
                }
            });
        });
        let name = text.trim().to_string();
        if commit && !name.is_empty() && !taken(&name, &self.cfg) {
            match edit {
                Edit::Folder(None, _) => {
                    self.cfg.folders.push(name);
                    self.cfg.save();
                }
                Edit::Folder(Some(old), _) => {
                    if let Some(f) = self.cfg.folders.iter_mut().find(|f| **f == old) {
                        f.clone_from(&name);
                    }
                    self.cfg.save();
                    self.lib.rename_folder(&old, Some(&name));
                    if self.folder_filter.as_deref() == Some(old.as_str()) {
                        self.folder_filter = Some(name);
                    }
                }
                Edit::Game(paths, _) => {
                    self.lib.update_many(&paths, |m| m.game.clone_from(&name));
                    self.toast(format!("Game set to {name}"), GREEN());
                }
                Edit::AddGame(path, _) => {
                    let g = CustomGame { name: name.clone(), path: path.clone() };
                    self.cfg.custom_games.retain(|c| c.file_name() != g.file_name());
                    self.cfg.custom_games.push(g.clone());
                    self.cfg.not_games.retain(|n| !n.eq_ignore_ascii_case(&g.name));
                    self.cfg.save();
                    self.sync_game_rules();
                    let src = if g.file_name().ends_with(".exe") {
                        crate::gameicon::IconSrc::Exe(path)
                    } else {
                        crate::gameicon::IconSrc::Program(g.file_name())
                    };
                    let c = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = std::fs::remove_file(crate::gameicon::path_for(&name));
                        crate::gameicon::ensure(&name, &src);
                        c.request_repaint();
                    });
                    self.game_icons.remove(&g.name);
                    self.icon_retry = Some(Instant::now());
                }
            }
        } else if keep {
            self.edit = Some(match edit {
                Edit::Folder(o, _) => Edit::Folder(o, text),
                Edit::Game(p, _) => Edit::Game(p, text),
                Edit::AddGame(p, _) => Edit::AddGame(p, text),
            });
        }
    }

    pub(super) fn page_games(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if let Some(t) = self.icon_retry
            && t.elapsed() > std::time::Duration::from_millis(800)
        {
            self.icon_retry = None;
            self.game_icons.retain(|_, t| t.is_some());
        } else if self.icon_retry.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }

        settings::card(ui, "Automatic detection", |ui| {
            settings::hint(
                ui,
                if cfg!(windows) {
                    "MimiClip names each clip after the game you're playing. It knows games from Steam, Epic, GOG, EA, Ubisoft, Riot, Xbox and the Microsoft Store, Minecraft, Roblox and every game Windows recognises, even while you're in another window. Launchers and tools don't count."
                } else {
                    "While the replay buffer runs, MimiClip spots the game you're playing every few seconds: Steam games by their store name, Lutris, Heroic and other Wine / Proton games, and native Linux games by how hard they use the graphics card. Clips are tagged with it, and its icon is shown in the sidebar."
                },
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Right now").color(DIM()));
                match (self.rec.is_running() || self.games_only(), self.games.game_now().or_else(|| self.games.current())) {
                    (false, _) => {
                        ui.label(RichText::new("Start the replay buffer to detect games").color(FAINT()));
                    }
                    (true, None) => {
                        ui.label(RichText::new("No game running").color(FAINT()));
                    }
                    (true, Some(g)) => {
                        if let Some(t) = self.game_icon(&ctx, &g) {
                            ui.add(egui::Image::new(&t).fit_to_exact_size(Vec2::splat(20.0)).corner_radius(theme::corner(4)));
                        }
                        theme::pill(ui, &g, BG0(), GREEN());
                        if self.games.game_now().as_ref() == Some(&g)
                            && theme::ghost_button(ui, "Not a game").on_hover_text("Stop counting this as a game").clicked()
                        {
                            self.cfg.custom_games.retain(|c| c.name != g);
                            self.cfg.not_games.push(g);
                            self.sync_game_rules();
                        }
                    }
                }
            });
            if self.games_only()
                && let Some(g) = self.games.current()
                && self.games.game_now().is_none()
            {
                settings::hint(
                    ui,
                    &format!("Games only recording doesn't count {g} as a game. If it is one, add it under Your games below."),
                );
            }
        });
        if !self.cfg.not_games.is_empty() {
            settings::card(ui, "Not games", |ui| {
                settings::hint(ui, "MimiClip ignores these. Click one to count it as a game again.");
                let before = self.cfg.not_games.len();
                ui.horizontal_wrapped(|ui| self.cfg.not_games.retain(|name| !theme::ghost_button(ui, &format!("{name}  ×")).clicked()));
                if self.cfg.not_games.len() != before {
                    self.sync_game_rules();
                }
            });
        }
        self.profiles_card(ui);
        settings::card(ui, "Your games", |ui| {
            settings::hint(
                ui,
                "Something not detected, or detected with the wrong name? Add its program file (the game executable) and give it a name.",
            );
            ui.add_space(8.0);
            let mut remove = None;
            for (i, g) in self.cfg.custom_games.clone().iter().enumerate() {
                ui.horizontal(|ui| {
                    let icon = self.game_icon(&ctx, &g.name);
                    match &icon {
                        Some(t) => {
                            ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(28.0)).corner_radius(theme::corner(5)));
                        }
                        None => {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                            ui.painter().rect_filled(r, theme::corner(5), BG3());
                            icons::paint(ui.painter(), Icon::Play, r.center(), 12.0, DIM());
                        }
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&g.name).font(font_semi(13.5)));
                        ui.label(RichText::new(hide::path(&g.path)).font(mono(11.0)).color(FAINT()));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::ghost_button(ui, "Remove").clicked() {
                            remove = Some(i);
                        }
                        if theme::ghost_button(ui, "Rename").clicked() {
                            self.edit = Some(Edit::AddGame(g.path.clone(), g.name.clone()));
                        }
                    });
                });
                ui.add_space(6.0);
            }
            if let Some(i) = remove {
                self.cfg.custom_games.remove(i);
                self.sync_game_rules();
            }
            if theme::primary_button(ui, "Add a game…", PINK(), true).clicked()
                && let Some(path) = rfd::FileDialog::new().set_title("Pick the game's program file").pick_file()
            {
                let stem = path.file_stem().map_or_default(|s| s.to_string_lossy().replace(['_', '-', '.'], " "));
                self.edit = Some(Edit::AddGame(path, stem.trim().to_string()));
            }
        });
    }
}

pub(super) fn folder_color(all: &[String], f: &str) -> Color32 {
    let i = all.iter().position(|x| x == f).unwrap_or(0);
    let set = [
        BLUE(),
        PINK(),
        GREEN(),
        Color32::from_rgb(0xc4, 0xa7, 0xff),
        Color32::from_rgb(0xff, 0xc8, 0x7a),
        Color32::from_rgb(0x7a, 0xe0, 0xe8),
    ];
    set[i % set.len()]
}
