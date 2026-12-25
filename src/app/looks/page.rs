use super::editor::Side;
use super::glance::{self, Tile};
use super::ready::READY;
use super::*;
use crate::app::settings::{card, hint, note};
use crate::themes::colour;

#[derive(Default)]
struct NewTheme {
    name: String,
    empty: bool,
}

#[derive(Default)]
pub(super) struct PageUi {
    link: String,
    link_trouble: Option<String>,
    name: String,
    new: Option<NewTheme>,
    delete: Option<(Which, String)>,
    rename: Option<(Which, String)>,
}

enum Deed {
    Wear(String, bool),
    Edit(Which),
    Copy(String),
    Show(PathBuf),
    Rename(Which, String),
    Delete(Which, String),
    Share(String),
    Move(usize, usize),
    Link(String, bool),
    Reload(String),
    Keep(String),
    Forget(String),
    Say(String),
}

struct Row<'a> {
    name: &'a str,
    under: String,
    text: &'a str,
    skin: &'a Skin,
    bad: Option<(String, Color32)>,
}

impl Row<'_> {
    const TALL: f32 = 78.0;

    fn show(self, ui: &mut egui::Ui, right: impl FnOnce(&mut egui::Ui)) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), Self::TALL), Sense::hover());
        let said = [self.name, self.under.as_str(), self.text];
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, true, said.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(". "))
        });
        if !ui.is_rect_visible(rect) {
            return;
        }
        let coat = theme::Coat::new(Part::Box, State::Plain, BG2(), Stroke::NONE, R_MD);
        coat.paint(ui.painter(), rect);
        let inner = rect.shrink(8.0);
        let mut side = ui
            .new_child(egui::UiBuilder::new().max_rect(inner.with_max_x(inner.right() - 4.0)).layout(Layout::right_to_left(Align::Center)));
        side.spacing_mut().item_spacing.x = 8.0;
        right(&mut side);
        let shown = Rect::from_min_size(inner.min, Vec2::new(inner.height() * 1.6, inner.height()));
        glance::view(ui, shown, self.skin, theme::corner(R_SM));
        theme::stroke_rect(ui.painter(), shown, R_SM, Stroke::new(1.0, LINE()));
        let left = shown.right() + 14.0;
        let most = (side.min_rect().left() - left - 10.0).max(20.0);
        let p = ui.painter();
        let under = self.bad.unwrap_or((self.under, DIM()));
        let mut lines = vec![(self.name.to_string(), font_semi(14.0), TEXT()), (under.0, font(12.0), under.1)];
        if !self.text.is_empty() {
            lines.push((self.text.to_string(), font(12.0), DIM()));
        }
        let top = inner.center().y - (lines.len() as f32 - 1.0) * 10.0;
        let mut cut = Vec::new();
        for (i, (words, font, ink)) in lines.into_iter().enumerate() {
            if p.layout_no_wrap(words.clone(), font.clone(), ink).size().x > most {
                cut.push(words.clone());
            }
            theme::one_line(p, Pos2::new(left, top + i as f32 * 20.0), &words, font, ink, most);
        }
        if !cut.is_empty() {
            let text = Rect::from_min_max(Pos2::new(left, inner.top()), Pos2::new(left + most, inner.bottom()));
            ui.interact(text, resp.id.with("words"), Sense::hover()).on_hover_text(cut.join("\n"));
        }
    }
}

fn typed<'t>(text: &'t mut String, hint: &'static str, most: usize, width: f32) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text).hint_text(hint).char_limit(most).desired_width(width).align(egui::Align2::LEFT_CENTER)
}

fn toggle(ui: &mut egui::Ui, on: bool, name: &str) -> bool {
    let mut now = on;
    let r = theme::switch(ui, &mut now, "");
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, name));
    r.changed()
}

fn dots(ui: &mut egui::Ui, name: &str, show: impl FnOnce(&mut egui::Ui)) {
    let r = theme::mini_button(ui, "•••");
    theme::named(&r, &format!("More: {name}"));
    egui::Popup::menu(&r).show(show);
}

fn about(a: &sheet::About) -> String {
    let by = (!a.author.is_empty()).then(|| format!("by {}", a.author));
    let all: Vec<String> = by.into_iter().chain((!a.version.is_empty()).then(|| a.version.clone())).collect();
    if all.is_empty() { "Your theme".into() } else { all.join(" · ") }
}

fn mistakes(n: usize) -> Option<(String, Color32)> {
    (n > 0).then(|| (format!("{n} {}. Edit shows where", if n == 1 { "thing to look at" } else { "things to look at" }), PINK()))
}

pub(super) fn written(name: &str, author: &str, skin: Option<&Skin>) -> String {
    let mut text = sheet::with_about("", "name", name);
    if !author.trim().is_empty() {
        text = sheet::with_about(&text, "author", author);
    }
    text = sheet::with_about(&text, "version", "1.0");
    let lines: String = skin.map(Skin::sets).unwrap_or_default().iter().map(|(name, value)| format!("  {name}: {value};\n")).collect();
    format!("{text}\n:root {{\n{lines}}}\n")
}

impl App {
    pub(in crate::app) fn build_button(&mut self, ui: &mut egui::Ui) {
        let build = fresh::spot(ui, "Build a theme", |ui| theme::primary_button(ui, "Build a theme", PINK(), true));
        if build.on_hover_text("Start with any look, pick your own colours and see all of MimiClip change with them").clicked() {
            self.build_a_theme();
        }
    }

    pub(in crate::app) fn page_themes(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        theme::segments(ui, |ui| {
            for (shown, name) in [
                (Shown::BuiltIn, "Built-in"),
                (Shown::Mine, "Mine"),
                (Shown::Links, "Links"),
                (Shown::Quick, "QuickCSS"),
                (Shown::Presets, "Presets"),
            ] {
                ui.selectable_value(&mut self.looks.shown, shown, name);
            }
        });
        ui.add_space(8.0);
        if self.looks.fell_over {
            self.fell_over_card(ui);
        }
        match self.looks.shown {
            Shown::BuiltIn => self.built_in(ui),
            Shown::Mine => self.my_themes(ui),
            Shown::Links => self.theme_links(ui),
            Shown::Quick => self.quick_css(ui),
            Shown::Presets => self.theme_presets(ui),
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() && self.looks.editor.is_none() {
            self.add_theme_files(&ctx, &dropped);
        }
        self.new_theme_dialog(&ctx);
        self.delete_theme_dialog(&ctx);
        self.rename_dialog(&ctx);
    }

    fn fell_over_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Your themes were switched off", |ui| {
            ui.label("MimiClip stopped twice right after it started with your own themes, so it started without them this time.");
            theme::button_row(ui, |ui| {
                if theme::ghost_button(ui, "Switch them on again").clicked() {
                    self.looks.fell_over = false;
                    self.cfg.own_themes.enabled = true;
                    self.looks_changed(ui.ctx());
                }
                if theme::ghost_button(ui, "Leave them off").clicked() {
                    self.looks.fell_over = false;
                }
            });
        });
    }

    fn built_in(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.seasons_card(ui);
        ui.horizontal_wrapped(|ui| {
            for group in std::iter::once(None).chain(themes::GROUPS.map(Some)) {
                if theme::choice(ui, group.unwrap_or("All"), self.looks.group == group).clicked() {
                    self.looks.group = group;
                }
            }
        });
        ui.add_space(6.0);
        let picked = self.looks.group;
        let worn = self.looks.season.filter(|_| dressed_up(&self.cfg)).map_or_else(|| chosen(&self.cfg).id, |t| t.id);
        for group in themes::GROUPS.into_iter().filter(|g| picked.is_none_or(|p| p == *g)) {
            if picked.is_none() {
                theme::section_title(ui, group);
                ui.add_space(2.0);
            }
            let list: Vec<&themes::Theme> = THEMES.iter().filter(|t| t.group == group).collect();
            glance::grid(ui, &list, Tile::WIDTH, |ui, t, w| {
                let tile = Tile { name: t.name, text: t.blurb, skin: &Skin::of(t), on: worn == t.id };
                if tile.show(ui, w).clicked() && worn != t.id {
                    self.undress();
                    self.cfg.theme = t.id.to_string();
                    (self.cfg.accent_override, self.cfg.accent2_override) = (None, None);
                    self.looks_changed(&ctx);
                }
            });
            ui.add_space(10.0);
        }
        note(ui, "Sizes, decorations and your own pictures are in Settings › Appearance.");
    }

    fn my_themes(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut deed = None;
        card(ui, "My themes", |ui| {
            if theme::switch(ui, &mut self.cfg.own_themes.enabled, "Use my own themes").changed() {
                self.looks.fell_over = false;
                if self.cfg.own_themes.enabled {
                    self.undress();
                }
                self.looks_changed(&ctx);
            }
            hint(
                ui,
                "A theme is a small script, a .css file in your themes folder, the same way Vencord does it. Switch on as many as you like: they go on top of the built-in theme, and changes to a file show up right away. Ctrl+Shift+T switches all of them off if one makes MimiClip hard to use.",
            );
            theme::button_row(ui, |ui| {
                if theme::ghost_button(ui, "Add a file…").clicked()
                    && let Some(files) = rfd::FileDialog::new().set_title("Add themes").add_filter("Themes", &["css"]).pick_files()
                {
                    self.add_theme_files(&ctx, &files);
                }
                if theme::ghost_button(ui, "Open themes folder").clicked() {
                    let dir = shelf::dir();
                    let _ = std::fs::create_dir_all(&dir);
                    open_external(&dir);
                }
            });
            ui.add_space(4.0);
            let all = self.looks.shelf.seen.themes.clone();
            if all.is_empty() {
                note(ui, "Nothing here yet. Build a theme, take a ready-made one from below, or drop a .css file on this page.");
            }
            let can_post = self.cant_post_themes().is_none();
            for f in &all {
                let skin = self.looks.glance_of(&ctx, f, &self.cfg);
                let on = self.cfg.own_themes.on.contains(&f.id);
                let name = f.name();
                let row = Row {
                    name: &name,
                    under: about(&f.sheet.about),
                    text: &f.sheet.about.text,
                    skin: &skin,
                    bad: mistakes(skin.notes.first().map_or(0, Vec::len)),
                };
                row.show(ui, |ui| {
                    if toggle(ui, on, &name) {
                        deed = Some(Deed::Wear(f.id.clone(), !on));
                    }
                    dots(ui, &name, |ui| {
                        if ui.button("Rename…").clicked() {
                            deed = Some(Deed::Rename(Which::File(f.id.clone()), name.clone()));
                        }
                        if ui.button("Make a copy").clicked() {
                            deed = Some(Deed::Copy(f.id.clone()));
                        }
                        if ui.button("Show in folder").clicked() {
                            deed = Some(Deed::Show(f.path.clone()));
                        }
                        if can_post && ui.button("Post it in the Community…").clicked() {
                            deed = Some(Deed::Share(f.id.clone()));
                        }
                        if ui.button("Delete…").clicked() {
                            deed = Some(Deed::Delete(Which::File(f.id.clone()), name.clone()));
                        }
                    });
                    let edit = theme::mini_button(ui, "Edit");
                    theme::named(&edit, &format!("Edit {name}"));
                    if edit.clicked() {
                        deed = Some(Deed::Edit(Which::File(f.id.clone())));
                    }
                });
            }
            self.theme_order(ui, &mut deed);
        });
        self.ready_card(ui);
        self.may_card(ui);
        self.theme_deed(&ctx, deed);
    }

    fn theme_order(&mut self, ui: &mut egui::Ui, deed: &mut Option<Deed>) {
        let on = shelf::active(&self.looks.shelf.seen, &self.cfg.own_themes.on);
        if on.len() < 2 {
            return;
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Order").font(font_semi(12.5)));
            let last = on.len() - 1;
            for (i, f) in on.iter().enumerate() {
                let at = |id: &str| self.cfg.own_themes.on.iter().position(|o| o == id).unwrap_or_default();
                if i > 0 {
                    let r = theme::mini_button(ui, "⇄");
                    theme::named(&r, &format!("Swap {} and {}", on[i - 1].name(), f.name()));
                    if r.on_hover_text("Swap these two").clicked() {
                        *deed = Some(Deed::Move(at(&on[i - 1].id), at(&f.id)));
                    }
                }
                ui.label(RichText::new(f.name()).font(font(12.5)).color(if i == last { TEXT() } else { DIM() }));
            }
        });
        note(ui, "Where two of them change the same thing, the later one wins.");
    }

    fn ready_card(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut take = None;
        card(ui, "Ready-made themes", |ui| {
            hint(ui, "These change more than colours. Pick one and it's copied into your themes, where you can change anything about it.");
            ui.add_space(6.0);
            let list: Vec<&'static ready::Ready> = READY.iter().collect();
            glance::grid(ui, &list, Tile::WIDTH, |ui, r, w| {
                let skin = self.looks.glance(&ctx, &Which::Ready(r.file), &r.sheet, &Home::Nowhere, &self.cfg);
                let mine = self
                    .looks
                    .shelf
                    .seen
                    .themes
                    .iter()
                    .find(|t| t.sheet.about.name == r.sheet.about.name && t.sheet.about.author == r.sheet.about.author);
                let on = mine.is_some_and(|t| self.is_worn(&t.id));
                let tile = Tile { name: &r.sheet.about.name, text: &r.sheet.about.text, skin: &skin, on };
                if tile.show(ui, w).clicked() {
                    take = Some((*r, mine.map(|t| t.id.clone()), on));
                }
            });
        });
        let Some((r, mine, on)) = take else { return };
        if let Some(id) = mine {
            self.wear_theme(&ctx, &id, !on);
        } else if self.new_theme(&ctx, &r.sheet.about.name, r.text, &[], true).is_some() {
            self.toast(format!("\u{201c}{}\u{201d} is on. It's yours to change", r.sheet.about.name), GREEN());
        }
    }

    fn may_card(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let before = self.cfg.own_themes.clone();
        card(ui, "What themes may change", |ui| {
            let own = &mut self.cfg.own_themes;
            theme::switch(ui, &mut own.shapes, "Corners, borders and shadows");
            theme::switch(ui, &mut own.fonts, "Fonts");
            theme::switch(ui, &mut own.pictures, "Pictures");
            theme::switch(ui, &mut own.extras, "Decorations, the stripe on top and cat ears");
            theme::switch(ui, &mut own.readable, "Keep text readable when a theme's colours are too close together");
            theme::switch(ui, &mut own.live, "Show changes to theme files right away");
            hint(
                ui,
                "Colours always change. A theme can't run anything, can't load anything from the internet and can only use files from its own folder.",
            );
        });
        if before != self.cfg.own_themes {
            self.looks_changed(&ctx);
        }
    }

    fn switched_off(&mut self, ui: &mut egui::Ui) {
        if self.cfg.own_themes.enabled {
            return;
        }
        theme::button_row(ui, |ui| {
            ui.label(RichText::new("Your own themes are switched off.").color(PINK()));
            if theme::mini_button(ui, "Switch them on").clicked() {
                (self.cfg.own_themes.enabled, self.looks.fell_over) = (true, false);
                self.looks_changed(ui.ctx());
            }
        });
    }

    fn theme_links(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut deed = None;
        self.switched_off(ui);
        card(ui, "Themes from links", |ui| {
            hint(
                ui,
                "Paste a link to a .css file, for example from GitHub. MimiClip keeps a copy, so the theme also works without internet. The website behind the link sees your network address when MimiClip loads it.",
            );
            theme::button_row(ui, |ui| {
                let width = (ui.available_width() - 90.0).clamp(120.0, 460.0);
                let r = ui.add(typed(&mut self.looks.ui.link, "https://…/theme.css", 500, width));
                theme::named_field(&r, "Link to a theme", &self.looks.ui.link);
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let ready = !self.looks.ui.link.trim().is_empty();
                if (theme::primary_button(ui, "Add", PINK(), ready).clicked() || enter) && ready {
                    let link = self.looks.ui.link.clone();
                    match self.add_link(&ctx, &link) {
                        Ok(()) => (self.looks.ui.link, self.looks.ui.link_trouble) = (String::new(), None),
                        Err(why) => self.looks.ui.link_trouble = Some(why),
                    }
                }
            });
            if let Some(why) = &self.looks.ui.link_trouble {
                ui.label(RichText::new(why).color(RED()));
            }
            ui.add_space(4.0);
            for link in self.cfg.own_themes.links.clone() {
                let (url, found) = (&link.url, self.looks.links.get(&link.url));
                let nothing = || Arc::new(sheet::Sheet::default());
                let made = found.as_ref().map_or_else(nothing, |f| f.sheet.clone());
                let skin = match &found {
                    Some(_) => self.looks.glance(&ctx, &Which::Link(url.clone()), &made, &Home::Nowhere, &self.cfg),
                    None => Arc::new(Skin::of(chosen(&self.cfg))),
                };
                let name = made.about.name.clone();
                let name = if name.is_empty() { url.rsplit('/').next().unwrap_or(url).to_string() } else { name };
                let loading = self.looks.links.loading(url);
                let under = if loading {
                    "Loading…".to_string()
                } else {
                    format!("{} · {}", about(&made.about), links::host(url)).replace("Your theme · ", "")
                };
                let bad = self.looks.links.trouble(url).filter(|_| !loading).map(|w| (w.to_string(), PINK()));
                Row { name: &name, under, text: &made.about.text, skin: &skin, bad }.show(ui, |ui| {
                    if toggle(ui, link.on, &name) {
                        deed = Some(Deed::Link(url.clone(), !link.on));
                    }
                    dots(ui, &name, |ui| {
                        if ui.button("Load it again").clicked() {
                            deed = Some(Deed::Reload(url.clone()));
                        }
                        if found.is_some() && ui.button("Copy it into my themes").clicked() {
                            deed = Some(Deed::Keep(url.clone()));
                        }
                        if ui.button("Copy the link").clicked() {
                            deed = Some(Deed::Say(url.clone()));
                        }
                        if ui.button("Remove").clicked() {
                            deed = Some(Deed::Forget(url.clone()));
                        }
                    });
                });
            }
            ui.add_space(4.0);
            if theme::switch(ui, &mut self.cfg.own_themes.fresh_links, "Look for newer versions when MimiClip starts").changed() {
                self.cfg_changed = Some(Instant::now());
            }
        });
        self.theme_deed(&ctx, deed);
    }

    fn quick_css(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut deed = None;
        self.switched_off(ui);
        card(ui, "QuickCSS", |ui| {
            if theme::switch(ui, &mut self.cfg.own_themes.quick, "Use my QuickCSS").changed() {
                self.looks_changed(&ctx);
            }
            hint(ui, "One file for small changes of your own. It goes on top of every theme, so what you write here always wins.");
            theme::button_row(ui, |ui| {
                if theme::primary_button(ui, "Edit QuickCSS", PINK(), true).clicked() {
                    deed = Some(Deed::Edit(Which::Quick));
                }
                if theme::ghost_button(ui, "Show the file").clicked() {
                    let file = shelf::quick_file();
                    if !file.is_file() {
                        let _ = shelf::write(&file, "");
                    }
                    deed = Some(Deed::Show(file));
                }
            });
            let text = self.looks.shelf.seen.quick.as_ref().map(|q| q.text.clone()).unwrap_or_default();
            let start: Vec<&str> = text.lines().take(14).collect();
            if start.iter().all(|l| l.trim().is_empty()) {
                note(ui, "It's empty. Try this in it:  :root { --accent: hotpink; }");
            } else {
                egui::Frame::new().fill(BG0()).corner_radius(theme::corner(R_SM)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(start.join("\n")).font(mono(12.0)).color(DIM())).truncate());
                });
            }
        });
        self.theme_deed(&ctx, deed);
    }

    fn theme_presets(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (mut wear, mut renew, mut deed) = (None, None, None);
        card(ui, "Save this look", |ui| {
            hint(
                ui,
                "A preset remembers the theme, your own themes and QuickCSS, colours, decorations, sizes and pictures. Switch between them with one click.",
            );
            theme::button_row(ui, |ui| {
                let width = (ui.available_width() - 100.0).clamp(120.0, 300.0);
                let r = ui.add(typed(&mut self.looks.ui.name, "My look", 60, width));
                theme::named_field(&r, "Name of the preset", &self.looks.ui.name);
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if theme::primary_button(ui, "Save", GREEN(), true).clicked() || enter {
                    let typed = std::mem::take(&mut self.looks.ui.name);
                    let name = if typed.trim().is_empty() { "My look".to_string() } else { typed };
                    let mut preset = Preset::now(&name, &self.cfg, &self.looks.shelf.seen);
                    match preset.save(&presets::dir()) {
                        Ok(()) => self.toast(format!("Saved as \u{201c}{}\u{201d}", preset.name), GREEN()),
                        Err(why) => self.toast(why, RED()),
                    }
                    self.looks.presets = None;
                }
            });
        });
        card(ui, "My presets", |ui| {
            let all = self.looks.presets().clone();
            if all.is_empty() {
                note(ui, "None yet. Make MimiClip look the way you like, then save it here.");
            }
            let now = Preset::now("", &self.cfg, &self.looks.shelf.seen);
            for p in &all {
                let cfg = p.config(&self.cfg);
                let (skin, text) = self.preset_glance(&ctx, p, &cfg);
                let using = p.same_look(&now);
                let under = match (using, dressed_up(&cfg)) {
                    (true, _) => "In use",
                    (_, true) => "The look of the season",
                    _ => chosen(&cfg).name,
                };
                let under = under.to_string();
                Row { name: &p.name, under, text: &text, skin: &skin, bad: None }.show(ui, |ui| {
                    dots(ui, &p.name, |ui| {
                        if ui.button("Save the look of right now into it").clicked() {
                            renew = Some(p.clone());
                        }
                        if ui.button("Rename…").clicked() {
                            deed = Some(Deed::Rename(Which::Preset(p.file.clone()), p.name.clone()));
                        }
                        if ui.button("Delete…").clicked() {
                            deed = Some(Deed::Delete(Which::Preset(p.file.clone()), p.name.clone()));
                        }
                    });
                    let r = theme::mini_button_if(ui, !using, "Use");
                    theme::named(&r, &format!("Use {}", p.name));
                    if r.clicked() {
                        wear = Some(p.clone());
                    }
                });
            }
            note(ui, "To give a look to a friend, share your setup in Settings › Sharing, or post a theme in the Community.");
        });
        if let Some(p) = wear {
            self.use_preset(&ctx, &p);
        }
        if let Some(old) = renew {
            let mut new = Preset::now(&old.name, &self.cfg, &self.looks.shelf.seen);
            new.file = old.file;
            match new.save(&presets::dir()) {
                Ok(()) => self.toast(format!("\u{201c}{}\u{201d} is up to date", new.name), GREEN()),
                Err(why) => self.toast(why, RED()),
            }
            self.looks.presets = None;
        }
        self.theme_deed(&ctx, deed);
    }

    pub(super) fn preset_glance(&mut self, ctx: &egui::Context, p: &Preset, cfg: &Config) -> (Arc<Skin>, String) {
        if dressed_up(cfg) {
            return (Arc::new(Skin::of(seasons::now(&cfg.seasons))), String::new());
        }
        let own = &cfg.own_themes;
        let files: Vec<Arc<sheet::Sheet>> = own
            .on
            .iter()
            .filter(|_| own.enabled)
            .filter_map(|id| {
                let now = self.looks.shelf.seen.find(id).map(|f| f.sheet.clone());
                now.or_else(|| p.theme(id).map(|t| Arc::new(sheet::read(t))))
            })
            .collect();
        let quick = p.quick.as_deref().filter(|_| own.enabled && own.quick);
        let count = match files.len() {
            0 => String::new(),
            1 => "1 own theme".into(),
            n => format!("{n} own themes"),
        };
        let words: Vec<&str> =
            [count.as_str(), if quick.is_some() { "QuickCSS" } else { "" }].into_iter().filter(|w| !w.is_empty()).collect();
        let text = words.join(" · ");
        let which = Which::Preset(p.file.clone());
        let base = format!("{}{:?}{:?}{:?}{}", cfg.theme, cfg.accent_override, cfg.accent2_override, own.on, quick.map_or(0, str::len));
        if let Some(g) = self.looks.glances.get_mut(&which)
            && g.base == base
            && !g.store.news()
        {
            return (g.skin.clone(), text);
        }
        let mut worn: Vec<Worn> = files.into_iter().map(|sheet| Worn { sheet, home: Home::Nowhere }).collect();
        worn.extend(quick.map(|q| Worn { sheet: Arc::new(sheet::read(q)), home: Home::Nowhere }));
        let mut store = Store::small(ctx);
        store.start();
        let may = May { fonts: false, pictures: false, ..may(own) };
        let skin = Arc::new(Skin::make(chosen(cfg), &worn, may, [cfg.accent_override, cfg.accent2_override], &mut store));
        store.end();
        let made = Glance { of: Arc::default(), base, home: Home::Nowhere, store, skin: skin.clone(), seen: 0 };
        self.looks.glances.insert(which, made);
        (skin, text)
    }

    fn theme_deed(&mut self, ctx: &egui::Context, deed: Option<Deed>) {
        let Some(deed) = deed else { return };
        let found = |app: &App, id: &str| app.looks.shelf.seen.find(id).cloned();
        match deed {
            Deed::Wear(id, on) => self.wear_theme(ctx, &id, on),
            Deed::Edit(which) => {
                self.edit_theme(which, Side::default());
                self.apply_theme(ctx);
            }
            Deed::Copy(id) => {
                let Some(f) = found(self, &id) else { return };
                match shelf::duplicate(&shelf::dir(), &f, &format!("{} copy", f.name())) {
                    Ok(_) => self.looks.shelf.look(),
                    Err(why) => self.toast(why, RED()),
                }
                self.looks.shelf.ask();
            }
            Deed::Show(path) => reveal(&path),
            Deed::Rename(which, name) => self.looks.ui.rename = Some((which, name)),
            Deed::Delete(which, name) => self.looks.ui.delete = Some((which, name)),
            Deed::Share(id) => self.share_theme(&id),
            Deed::Move(a, b) => {
                self.cfg.own_themes.on.swap(a, b);
                self.looks_changed(ctx);
            }
            Deed::Link(url, on) => {
                let own = &mut self.cfg.own_themes;
                own.links.iter_mut().filter(|l| l.url == url).for_each(|l| l.on = on);
                own.enabled |= on;
                if on {
                    self.undress();
                }
                if on && self.looks.links.get(&url).is_none() {
                    self.looks.links.load(ctx, &url);
                }
                self.looks_changed(ctx);
            }
            Deed::Reload(url) => self.looks.links.load(ctx, &url),
            Deed::Keep(url) => {
                let Some(f) = self.looks.links.get(&url) else { return };
                let name = if f.sheet.about.name.is_empty() {
                    url.rsplit('/').next().unwrap_or("Theme").trim_end_matches(".css").to_string()
                } else {
                    f.name()
                };
                match shelf::make(&shelf::dir(), &name, &f.text, &[]) {
                    Ok(_) => {
                        self.looks.shelf.look();
                        self.looks.shelf.ask();
                        self.toast(format!("\u{201c}{name}\u{201d} is in your themes"), GREEN());
                    }
                    Err(why) => self.toast(why, RED()),
                }
            }
            Deed::Forget(url) => self.drop_link(ctx, &url),
            Deed::Say(url) => {
                ctx.copy_text(url);
                self.toast("Copied", GREEN());
            }
        }
    }

    fn new_theme_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut new) = self.looks.ui.new.take() else { return };
        let (mut make, mut close) = (false, false);
        let shown = theme::dialog(ctx, "new-theme", 420.0, |ui| {
            theme::card_title(ui, "Build a theme");
            egui::Grid::new("new-theme-fields").num_columns(2).spacing(theme::GRID).show(ui, |ui| {
                theme::field_row(
                    ui,
                    "Name",
                    egui::TextEdit::singleline(&mut new.name).hint_text("My theme").char_limit(48).desired_width(240.0),
                );
                let author = &mut self.cfg.own_themes.author;
                theme::field_row(
                    ui,
                    "Made by",
                    egui::TextEdit::singleline(author).hint_text("Only if you want to").char_limit(48).desired_width(240.0),
                );
                ui.label("Start with");
                theme::segments(ui, |ui| {
                    ui.selectable_value(&mut new.empty, false, "My look right now");
                    ui.selectable_value(&mut new.empty, true, "Nothing");
                });
                ui.end_row();
            });
            note(ui, "You can switch to any other look in the builder.");
            ui.add_space(6.0);
            theme::button_row(ui, |ui| {
                make = theme::primary_button(ui, "Start building", GREEN(), true).clicked();
                close = theme::ghost_button(ui, "Cancel").clicked();
            });
        });
        if make || !(close || shown.should_close()) {
            self.looks.ui.new = Some(new);
        }
        if make {
            self.start_theme(ctx);
        }
    }

    pub(in crate::app) fn build_a_theme(&mut self) {
        (self.view, self.settings_page) = (View::Settings, SettingsPage::Themes);
        self.looks.ui.new = Some(NewTheme::default());
    }

    pub(super) fn start_theme(&mut self, ctx: &egui::Context) {
        let Some(new) = self.looks.ui.new.take() else { return };
        let name = if new.name.trim().is_empty() { "My theme" } else { new.name.trim() };
        let worn = self.looks.worn(&self.cfg);
        let only = match &worn[..] {
            [(Which::File(id), _)] => self.looks.shelf.seen.find(id).filter(|_| !new.empty).cloned(),
            _ => None,
        };
        let author = &self.cfg.own_themes.author;
        let (text, files) = match &only {
            Some(f) => (self.copy_of_look(f, name), shelf::art(f)),
            None => (written(name, author, (!new.empty).then(themes::now).as_deref()), Vec::new()),
        };
        if let Some(id) = self.new_theme(ctx, name, &text, &files, only.is_some()) {
            let side = if new.empty { Side::Code } else { Side::Presets };
            self.edit_theme(Which::File(id), side);
            self.apply_theme(ctx);
        }
    }

    fn copy_of_look(&self, worn: &Found, name: &str) -> String {
        let mut text = sheet::with_about(&worn.text, "name", name);
        for (name, own) in [("--accent", self.cfg.accent_override), ("--accent-2", self.cfg.accent2_override)] {
            if let Some([r, g, b]) = own {
                text = sheet::with(&text, ":root", name, &colour::write(Color32::from_rgb(r, g, b)));
            }
        }
        text
    }

    fn delete_theme_dialog(&mut self, ctx: &egui::Context) {
        let Some((which, name)) = self.looks.ui.delete.take() else { return };
        let (mut yes, mut no) = (false, false);
        let shown = theme::dialog(ctx, "delete-theme", 400.0, |ui| {
            theme::card_title(ui, "Delete this?");
            ui.label(format!("\u{201c}{name}\u{201d} goes to the trash, so you can still get it back from there."));
            ui.add_space(6.0);
            theme::button_row(ui, |ui| {
                yes = theme::primary_button(ui, "Move to trash", RED(), true).clicked();
                no = theme::ghost_button(ui, "Cancel").clicked();
            });
        });
        if yes {
            let gone = match &which {
                Which::File(id) => {
                    if self.looks.editor.as_ref().is_some_and(|e| e.which == which) {
                        self.looks.editor = None;
                    }
                    let found = self.looks.shelf.seen.find(id).cloned();
                    self.cfg.own_themes.on.retain(|o| o != id);
                    found.map_or(Ok(()), |f| shelf::remove(&f))
                }
                Which::Preset(file) => {
                    self.looks.presets = None;
                    trash::delete(file).map_err(|e| format!("The preset couldn't be deleted: {e}"))
                }
                _ => Ok(()),
            };
            if let Err(why) = gone {
                self.toast(why, RED());
            }
            self.looks.shelf.look();
            self.looks.shelf.ask();
            self.looks_changed(ctx);
        } else if !(no || shown.should_close()) {
            self.looks.ui.delete = Some((which, name));
        }
    }

    fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some((which, mut name)) = self.looks.ui.rename.take() else { return };
        let (mut yes, mut no) = (false, false);
        let shown = theme::dialog(ctx, "rename-look", 380.0, |ui| {
            theme::card_title(ui, if matches!(which, Which::Preset(_)) { "Rename this preset" } else { "Rename this theme" });
            let r = ui.add(egui::TextEdit::singleline(&mut name).char_limit(60).desired_width(f32::INFINITY));
            theme::named_field(&r, "New name", &name);
            yes = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(6.0);
            theme::button_row(ui, |ui| {
                yes |= theme::primary_button(ui, "Rename", GREEN(), !name.trim().is_empty()).clicked();
                no = theme::ghost_button(ui, "Cancel").clicked();
            });
        });
        if yes && !name.trim().is_empty() {
            let name = name.trim();
            let done = match &which {
                Which::Preset(file) => {
                    let old = self.looks.presets().iter().find(|p| p.file == *file).cloned();
                    self.looks.presets = None;
                    old.map_or(Ok(()), |mut p| {
                        p.name = name.into();
                        p.save(&presets::dir())
                    })
                }
                Which::File(id) => {
                    self.close_theme_editor();
                    let old = self.looks.shelf.seen.find(id).cloned();
                    old.map_or(Ok(()), |f| shelf::write(&f.path, &sheet::with_about(&f.text, "name", name)))
                }
                _ => Ok(()),
            };
            if let Err(why) = done {
                self.toast(why, RED());
            }
            self.looks.shelf.look();
            self.looks.shelf.ask();
        } else if !(no || shown.should_close()) {
            self.looks.ui.rename = Some((which, name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_theme_looks_like_what_it_starts_from() {
        let ctx = egui::Context::default();
        let sakura = THEMES.iter().find(|t| t.id == "sakura").unwrap();
        let text = written("Mine */", " mimi ", Some(&Skin::of(sakura)));
        let sheet = Arc::new(sheet::read(&text));
        assert_eq!((sheet.about.name.as_str(), sheet.about.author.as_str(), sheet.about.version.as_str()), ("Mine * /", "mimi", "1.0"));
        let worn = [Worn { sheet, home: Home::Nowhere }];
        let may = May { shapes: true, fonts: true, pictures: true, extras: true, readable: true };
        let skin = Skin::make(&THEMES[0], &worn, may, [None, None], &mut Store::new(&ctx));
        assert_eq!((skin.pal.bg0, skin.pal.accent, skin.pal.text), (sakura.pal.bg0, sakura.pal.accent, sakura.pal.text));
        assert_eq!((&skin.ribbon[..], &skin.deco[..], &skin.notes[..]), (sakura.ribbon, sakura.deco, &[vec![]][..]));
        let empty = sheet::read(&written("Mine", "", None));
        assert_eq!((empty.about.author.as_str(), empty.vars().count(), &empty.notes[..]), ("", 0, &[][..]));
    }
}
