use super::*;
use crate::config::{DressUp, FirstPage, OwnThemes, ThemeLink};
use crate::social::pictures::{Pictures, Size};
use crate::social::{Post, files};
use crate::themes::links::{self, Links};
use crate::themes::presets::{self, Preset};
use crate::themes::seasons;
use crate::themes::sheet::{self, Note};
use crate::themes::shelf::{self, Found, Shelf};
use crate::themes::skin::{Home, May, Worn};
use crate::themes::store::Store;
use crate::themes::{self, Skin, THEMES, Theme};

mod editor;
pub(super) mod glance;
mod page;
mod ready;
mod season;
mod start;

const PATIENCE: Duration = Duration::from_millis(350);
const SETTLED: Duration = Duration::from_secs(6);
const SAME_DAY: Duration = Duration::from_secs(20);
const MOST_GLANCES: usize = 90;
pub(super) const FELL_OVER: &str =
    "Your own themes are off, because MimiClip stopped twice right after starting with them. Settings › Themes has more";
const OFF_KEYS: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT), egui::Key::T);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Shown {
    #[default]
    BuiltIn,
    Mine,
    Links,
    Quick,
    Presets,
}

impl Shown {
    pub fn with(card: &str) -> Shown {
        match card {
            "My themes" | "Ready-made themes" | "What themes may change" => Shown::Mine,
            "Themes from links" => Shown::Links,
            "QuickCSS" => Shown::Quick,
            "Save this look" | "My presets" => Shown::Presets,
            _ => Shown::BuiltIn,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Which {
    File(String),
    Link(String),
    Ready(&'static str),
    Preset(PathBuf),
    Post(String),
    Trial,
    Quick,
}

#[derive(Clone)]
pub(super) struct Trial {
    pub name: String,
    pub text: Arc<str>,
    pub sheet: Arc<sheet::Sheet>,
    pub home: Home,
    pub mine: Option<String>,
}

struct Posted {
    edited: i64,
    sheet: Arc<sheet::Sheet>,
    picture: Option<String>,
    own: Option<Arc<str>>,
}

struct Glance {
    of: Arc<sheet::Sheet>,
    base: String,
    home: Home,
    store: Store,
    skin: Arc<Skin>,
    seen: u64,
}

pub(super) struct Looks {
    pub shown: Shown,
    pub group: Option<&'static str>,
    store: Store,
    shelf: Shelf,
    links: Links,
    notes: HashMap<Which, Vec<Note>>,
    glances: HashMap<Which, Glance>,
    posted: HashMap<String, Posted>,
    editor: Option<Box<editor::Editor>>,
    trial: Option<Trial>,
    season: Option<&'static Theme>,
    dated: Instant,
    presets: Option<Vec<Preset>>,
    ui: page::PageUi,
    starting: Option<Instant>,
    asked_links: bool,
    was_awake: bool,
    pub fell_over: bool,
}

fn mark() -> PathBuf {
    config::data_dir().join("themes-starting")
}

fn posted_as(post: &Post) -> String {
    if post.config.is_empty() { post.id.clone() } else { format!("{}+", post.id) }
}

fn chosen(cfg: &Config) -> &'static Theme {
    &THEMES[themes::find(&cfg.theme)]
}

fn dressed_up(cfg: &Config) -> bool {
    cfg.seasons.look == DressUp::Everything
}

fn may(own: &OwnThemes) -> May {
    May { shapes: own.shapes, fonts: own.fonts, pictures: own.pictures, extras: own.extras, readable: own.readable }
}

impl Looks {
    pub fn new(ctx: &egui::Context) -> Looks {
        Looks {
            shown: Shown::default(),
            group: None,
            store: Store::new(ctx),
            shelf: Shelf::new(),
            links: Links::default(),
            notes: HashMap::new(),
            glances: HashMap::new(),
            posted: HashMap::new(),
            editor: None,
            trial: None,
            season: None,
            dated: Instant::now(),
            presets: None,
            ui: page::PageUi::default(),
            starting: None,
            asked_links: false,
            was_awake: false,
            fell_over: false,
        }
    }

    fn season(&self, cfg: &Config) -> Option<&'static Theme> {
        let on = cfg.seasons.look != DressUp::Off && self.trial.is_none() && self.editor.is_none();
        on.then(|| seasons::now(&cfg.seasons))
    }

    fn worn(&mut self, cfg: &Config) -> Vec<(Which, Worn)> {
        let own = &cfg.own_themes;
        let mut all: Vec<(Which, Worn)> = Vec::new();
        if let Some(t) = &self.trial {
            all.push((Which::Trial, Worn { sheet: t.sheet.clone(), home: t.home.clone() }));
        } else if own.enabled && !(dressed_up(cfg) && self.season.is_some()) {
            for link in own.links.iter().filter(|l| l.on) {
                all.extend(
                    self.links
                        .get(&link.url)
                        .map(|f| (Which::Link(link.url.clone()), Worn { sheet: f.sheet.clone(), home: Home::Nowhere })),
                );
            }
            let files = shelf::active(&self.shelf.seen, &own.on);
            all.extend(files.into_iter().map(|f| (Which::File(f.id.clone()), Worn { sheet: f.sheet.clone(), home: f.home() })));
        }
        if let Some(f) = self.shelf.seen.quick.as_ref().filter(|_| own.enabled && own.quick) {
            all.push((Which::Quick, Worn { sheet: f.sheet.clone(), home: Home::Nowhere }));
        }
        if let Some(e) = &self.editor {
            let worn = e.worn();
            let last = all.len() - usize::from(all.last().is_some_and(|(w, _)| *w == Which::Quick));
            match all.iter_mut().find(|(w, _)| *w == e.which) {
                Some((_, old)) => *old = worn,
                None if e.which == Which::Quick => all.push((Which::Quick, worn)),
                None => all.insert(last, (e.which.clone(), worn)),
            }
        }
        all
    }

    fn make(&mut self, cfg: &Config) -> Skin {
        self.season = self.season(cfg);
        self.dated = Instant::now();
        let whole = self.season.filter(|_| dressed_up(cfg));
        let (which, worn): (Vec<Which>, Vec<Worn>) = self.worn(cfg).into_iter().unzip();
        self.store.start();
        let accents = if whole.is_some() { [None; 2] } else { [cfg.accent_override, cfg.accent2_override] };
        let mut skin = Skin::make(whole.unwrap_or_else(|| chosen(cfg)), &worn, may(&cfg.own_themes), accents, &mut self.store);
        self.store.end();
        if let Some(season) = self.season.filter(|_| whole.is_none()) {
            skin.deco = season.deco.to_vec();
        }
        self.notes = which.into_iter().zip(skin.notes.iter().cloned()).collect();
        skin
    }

    pub fn begin(&mut self, ctx: &egui::Context, cfg: &mut Config) {
        let own = &cfg.own_themes;
        let quick = own.quick && shelf::quick_file().is_file();
        let any = own.enabled && (!own.on.is_empty() || own.links.iter().any(|l| l.on) || quick);
        if any {
            let falls = std::fs::read_to_string(mark()).map_or(0, |n| n.trim().parse::<u32>().unwrap_or(1));
            if falls >= 2 {
                cfg.own_themes.enabled = false;
                self.fell_over = true;
                let _ = std::fs::remove_file(mark());
                log::warn("Themes", "Custom themes are off because MimiClip stopped twice right after starting with them");
            } else {
                let _ = std::fs::create_dir_all(config::data_dir()).and_then(|()| std::fs::write(mark(), (falls + 1).to_string()));
                self.starting = Some(Instant::now());
                self.shelf.look();
            }
        }
        let start = Instant::now();
        let mut skin = self.make(cfg);
        while self.store.waiting() && start.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(5));
            if self.store.news() {
                skin = self.make(cfg);
            }
        }
        themes::wear(ctx, skin);
    }

    pub fn settled(&mut self) {
        if self.starting.take().is_some() {
            let _ = std::fs::remove_file(mark());
        }
    }

    fn glance(&mut self, ctx: &egui::Context, which: &Which, sheet: &Arc<sheet::Sheet>, home: &Home, cfg: &Config) -> Arc<Skin> {
        let seen = ctx.cumulative_frame_nr();
        let fresh = |g: &mut Glance| !g.store.news() && Arc::ptr_eq(&g.of, sheet) && g.base == cfg.theme && g.home == *home;
        if let Some(g) = self.glances.get_mut(which) {
            g.seen = seen;
            if fresh(g) {
                return g.skin.clone();
            }
        }
        if self.glances.len() > MOST_GLANCES {
            self.glances.retain(|w, g| g.seen + 2 >= seen || !matches!(w, Which::Post(_)));
        }
        let mut store = self.glances.remove(which).map_or_else(|| Store::small(ctx), |g| g.store);
        store.start();
        let worn = [Worn { sheet: sheet.clone(), home: home.clone() }];
        let may = May { fonts: false, readable: true, ..may(&cfg.own_themes) };
        let skin = Arc::new(Skin::make(chosen(cfg), &worn, may, [None, None], &mut store));
        store.end();
        let made = Glance { of: sheet.clone(), base: cfg.theme.clone(), home: home.clone(), store, skin: skin.clone(), seen };
        self.glances.insert(which.clone(), made);
        skin
    }

    pub fn glance_of(&mut self, ctx: &egui::Context, found: &Arc<Found>, cfg: &Config) -> Arc<Skin> {
        self.glance(ctx, &Which::File(found.id.clone()), &found.sheet, &found.home(), cfg)
    }

    pub fn of_post(&mut self, ctx: &egui::Context, post: &Post, pics: &mut Pictures, load: bool, cfg: &Config) -> Option<Arc<Skin>> {
        if !post.is_theme() {
            return None;
        }
        let (whole, which) = (!post.config.is_empty(), posted_as(post));
        if self.posted.get(&which).is_none_or(|p| p.edited != post.edited) {
            if self.posted.len() > 4 * MOST_GLANCES {
                self.posted.clear();
            }
            let text = if whole { &post.config } else { &post.config_start };
            let made = Posted { edited: post.edited, sheet: Arc::new(sheet::read(text)), picture: shelf::first_picture(text), own: None };
            self.posted.insert(which.clone(), made);
        }
        let known = self.posted.get(&which)?;
        let sheet = known.sheet.clone();
        let file = post.file.as_ref().filter(|_| load);
        let home = known.picture.as_ref().zip(file).and_then(|(name, file)| {
            pics.get(Some(&file.url), Size::Card)?;
            Some(Home::Given(HashMap::from([(name.clone(), files::folder().join(files::name_of(&file.url)?))])))
        });
        Some(self.glance(ctx, &Which::Post(which), &sheet, &home.unwrap_or_default(), cfg))
    }

    pub fn sheet_of(&self, post: &Post) -> Option<Arc<sheet::Sheet>> {
        self.posted.get(&posted_as(post)).map(|p| p.sheet.clone())
    }

    pub fn own_text(&mut self, post: &Post, make: impl FnOnce() -> String) -> Option<Arc<str>> {
        self.posted.get_mut(&posted_as(post)).map(|p| p.own.get_or_insert_with(|| make().into()).clone())
    }

    pub fn look(&mut self) {
        self.shelf.look();
    }

    pub fn themes(&self) -> &[Arc<Found>] {
        &self.shelf.seen.themes
    }

    pub fn copy_of(&self, post: &str) -> Option<&Arc<Found>> {
        self.shelf.seen.themes.iter().find(|t| t.sheet.about.post == post)
    }

    pub fn presets(&mut self) -> &mut Vec<Preset> {
        self.presets.get_or_insert_with(|| presets::list(&presets::dir()))
    }
}

impl App {
    pub(super) fn apply_theme(&mut self, ctx: &egui::Context) {
        let skin = self.looks.make(&self.cfg);
        themes::wear(ctx, skin);
    }

    fn looks_changed(&mut self, ctx: &egui::Context) {
        self.cfg_changed = Some(Instant::now());
        self.apply_theme(ctx);
    }

    pub(super) fn poll_looks(&mut self, ctx: &egui::Context) {
        if self.looks.starting.is_some_and(|t| t.elapsed() > SETTLED) {
            self.looks.settled();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&OFF_KEYS)) {
            self.themes_on_or_off(ctx);
        }
        let own = &self.cfg.own_themes;
        let page = match self.view {
            View::Settings => self.settings_page == SettingsPage::Themes,
            View::Community => self.community.tab == FirstPage::Themes,
            _ => false,
        };
        let l = &mut self.looks;
        if own.enabled && own.fresh_links && !l.asked_links && self.created.elapsed() > SETTLED {
            l.asked_links = true;
            l.links.refresh(ctx, own.links.iter().filter(|k| k.on).map(|k| k.url.as_str()));
        }
        let wears = own.enabled && (!own.on.is_empty() || (own.quick && l.shelf.seen.quick.is_some()));
        match (page || l.editor.is_some() || (own.live && wears), l.shelf.is_open()) {
            (true, false) => l.shelf.open(ctx),
            (false, true) => l.shelf.close(),
            _ => {}
        }
        let playing = !self.window_focused && self.games.game_now().is_some();
        let awake = !playing && ctx.input(|i| i.viewport().minimized != Some(true));
        l.shelf.awake(awake);
        if awake && !l.was_awake {
            l.shelf.ask();
        }
        l.was_awake = awake;
        if !page && l.editor.is_none() && !l.glances.is_empty() && self.view != View::Community {
            l.glances.clear();
            l.posted.clear();
        }
        let mut again = l.store.news();
        if l.season.is_some() && l.dated.elapsed() > SAME_DAY {
            l.dated = Instant::now();
            again |= l.season(&self.cfg).map(|t| t.id) != l.season.map(|t| t.id);
        }
        if l.shelf.news() {
            again = true;
            if let Some(e) = &mut l.editor {
                e.file_changed();
            }
        }
        again |= l.links.news().iter().any(|(url, new)| *new && own.links.iter().any(|k| k.on && k.url == *url));
        again |= l.editor.as_mut().is_some_and(|e| e.tick(ctx));
        let picked = l.editor.as_mut().map(|e| std::mem::take(&mut e.accents)).unwrap_or_default();
        for (own, _) in [&mut self.cfg.accent_override, &mut self.cfg.accent2_override].into_iter().zip(picked).filter(|(_, new)| *new) {
            if own.take().is_some() {
                self.cfg_changed = Some(Instant::now());
            }
        }
        if again {
            self.apply_theme(ctx);
        }
    }

    pub(super) fn looks_overlays(&mut self, ctx: &egui::Context) {
        self.theme_editor(ctx);
        self.trial_bar(ctx);
    }

    pub(super) fn looks_asleep(&mut self) {
        self.looks.shelf.awake(false);
        self.looks.was_awake = false;
    }

    fn themes_on_or_off(&mut self, ctx: &egui::Context) {
        let own = &mut self.cfg.own_themes;
        own.enabled = !own.enabled;
        let text = if own.enabled { "Your own themes are on" } else { "Your own themes are off. Ctrl+Shift+T switches them back on" };
        if own.enabled && !self.looks.shelf.is_open() {
            self.looks.shelf.look();
        }
        if own.enabled {
            self.undress();
        }
        self.looks_changed(ctx);
        self.toast(text, DIM());
    }

    pub(super) fn wear_theme(&mut self, ctx: &egui::Context, id: &str, on: bool) {
        let own = &mut self.cfg.own_themes;
        own.on.retain(|o| o != id);
        if on {
            own.enabled = true;
            own.on.push(id.into());
            self.undress();
            if let Some(f) = self.looks.shelf.seen.find(id).cloned()
                && self.looks.glance_of(ctx, &f, &self.cfg).sets_accent
            {
                (self.cfg.accent_override, self.cfg.accent2_override) = (None, None);
            }
        }
        self.looks_changed(ctx);
    }

    fn new_theme(&mut self, ctx: &egui::Context, name: &str, text: &str, files: &[(String, PathBuf)], alone: bool) -> Option<String> {
        match shelf::make(&shelf::dir(), name, text, files) {
            Ok(id) => {
                self.looks.shelf.look();
                self.looks.shelf.ask();
                if alone {
                    self.wear_alone(ctx, &id)
                } else {
                    self.wear_theme(ctx, &id, true)
                }
                Some(id)
            }
            Err(why) => {
                self.toast(why, RED());
                None
            }
        }
    }

    pub(super) fn add_theme_files(&mut self, ctx: &egui::Context, files: &[PathBuf]) {
        let mut last = None;
        for file in files {
            match shelf::add(&shelf::dir(), file) {
                Ok(id) => last = Some(id),
                Err(why) => self.toast(why, RED()),
            }
        }
        let Some(id) = last else { return };
        self.looks.shelf.look();
        self.looks.shelf.ask();
        self.looks.shown = Shown::Mine;
        self.wear_theme(ctx, &id, true);
        let name = self.looks.shelf.seen.find(&id).map(|f| f.name()).unwrap_or_default();
        self.toast(format!("\u{201c}{name}\u{201d} is in your themes and switched on"), GREEN());
    }

    fn use_preset(&mut self, ctx: &egui::Context, preset: &Preset) {
        let mut now = Preset::now(&format!("Before {}", preset.name), &self.cfg, &self.looks.shelf.seen);
        let quick = preset.quick.clone().unwrap_or_default();
        let mine = now.quick.clone().unwrap_or_default();
        if !mine.is_empty() && mine != quick && !self.looks.presets().iter().any(|p| p.quick == now.quick) {
            match now.save(&presets::dir()) {
                Ok(()) => self.looks.presets = None,
                Err(why) => return self.toast(why, RED()),
            }
        }
        self.close_theme_editor();
        let missing = preset.put_back(&shelf::dir());
        if mine != quick
            && let Err(why) = shelf::write(&shelf::quick_file(), &quick)
        {
            return self.toast(why, RED());
        }
        self.cfg = preset.config(&self.cfg);
        self.looks.trial = None;
        self.looks.shelf.look();
        self.looks.shelf.ask();
        ctx.set_zoom_factor(self.cfg.ui_scale);
        self.looks_changed(ctx);
        match missing.first() {
            Some(why) => self.toast(why.clone(), PINK()),
            None => self.toast(format!("Now using \u{201c}{}\u{201d}", preset.name), GREEN()),
        }
    }

    pub(super) fn own_css(&self) -> Vec<crate::setup::Css> {
        let own = &self.cfg.own_themes;
        if !own.enabled {
            return Vec::new();
        }
        let one = |name: String, text: &str| crate::setup::Css { name, css: text.to_string() };
        let mut all: Vec<_> =
            own.links.iter().filter(|l| l.on).filter_map(|l| self.looks.links.known(&l.url)).map(|f| one(f.name(), &f.text)).collect();
        all.extend(shelf::active(&self.looks.shelf.seen, &own.on).into_iter().map(|f| one(f.name(), &f.text)));
        all.extend(
            self.looks.shelf.seen.quick.iter().filter(|q| own.quick && !q.sheet.rules.is_empty()).map(|q| one("QuickCSS".into(), &q.text)),
        );
        all
    }

    pub(super) fn wear_shared(&mut self, ctx: &egui::Context, from: &str, shared: &[crate::setup::Css]) {
        self.looks.shelf.look();
        let mut on = Vec::new();
        for css in shared {
            let known = self.looks.shelf.seen.themes.iter().find(|t| *t.text == *css.css).map(|t| t.id.clone());
            let name = match css.name.trim() {
                "" => from.to_string(),
                "QuickCSS" => format!("{from} QuickCSS"),
                name => name.to_string(),
            };
            match known.map_or_else(|| shelf::make(&shelf::dir(), &name, &css.css, &[]), Ok) {
                Ok(id) => on.push(id),
                Err(why) => self.toast(why, RED()),
            }
        }
        let own = &mut self.cfg.own_themes;
        own.links.iter_mut().for_each(|l| l.on = false);
        own.enabled |= !on.is_empty();
        own.on = on;
        self.looks.shelf.look();
        self.looks.shelf.ask();
        self.looks_changed(ctx);
    }

    pub(super) fn wear_trial(&mut self, ctx: &egui::Context, trial: &Trial) {
        if let Some(id) = &trial.mine {
            self.wear_alone(ctx, id);
            return self.toast(format!("\u{201c}{}\u{201d} is on", trial.name), GREEN());
        }
        let files: Vec<(String, PathBuf)> = match &trial.home {
            Home::Given(files) => files.iter().map(|(n, p)| (n.clone(), p.clone())).collect(),
            _ => Vec::new(),
        };
        if self.new_theme(ctx, &trial.name, &trial.text, &files, true).is_some() {
            self.toast(format!("\u{201c}{}\u{201d} is on. It's in Settings › Themes now", trial.name), GREEN());
        }
    }

    fn wear_alone(&mut self, ctx: &egui::Context, id: &str) {
        let own = &mut self.cfg.own_themes;
        own.on.clear();
        own.links.iter_mut().for_each(|l| l.on = false);
        self.wear_theme(ctx, id, true);
    }

    pub(super) fn is_worn(&self, id: &str) -> bool {
        let own = &self.cfg.own_themes;
        own.enabled && own.on.iter().any(|o| o == id)
    }

    pub(super) fn try_theme(&mut self, ctx: &egui::Context, trial: Trial) {
        self.close_theme_editor();
        self.looks.trial = Some(trial);
        self.apply_theme(ctx);
    }

    fn trial_bar(&mut self, ctx: &egui::Context) {
        let Some(trial) = self.looks.trial.clone() else { return };
        let (mut keep, mut back) = (false, false);
        let area = egui::Area::new(egui::Id::unique("theme-trial")).order(egui::Order::Foreground);
        area.anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -18.0)).show(ctx, |ui| {
            let frame =
                egui::Frame::popup(ui.style()).fill(BG1()).stroke(Stroke::new(1.0, BLUE())).inner_margin(egui::Margin::symmetric(16, 10));
            theme::boxed(ui, Part::Dialog, R_LG, frame, |ui| {
                theme::button_row(ui, |ui| {
                    let name: String = trial.name.chars().take(40).collect();
                    ui.label(RichText::new(format!("Trying \u{201c}{name}\u{201d}")).font(font_semi(13.5)));
                    keep = theme::primary_button(ui, "Keep it", GREEN(), true).clicked();
                    back = theme::ghost_button(ui, "Go back").clicked();
                });
            });
        });
        if keep {
            self.looks.trial = None;
            self.wear_trial(ctx, &trial);
        } else if back {
            self.looks.trial = None;
        }
        if keep || back {
            self.apply_theme(ctx);
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_looks(&mut self, ctx: &egui::Context, view: &str) -> Option<String> {
        let (what, rest) = view.split_once(':').unwrap_or((view, ""));
        self.view = View::Settings;
        self.settings_page = SettingsPage::Themes;
        self.settings_ui.dev_scroll = rest.parse().ok();
        match what {
            "wear" | "edit" | "try" | "more" => {
                let (file, rest) = rest.split_once(':').unwrap_or((rest, ""));
                let r = ready::READY.iter().find(|r| r.file == file)?;
                let name = r.sheet.about.name.clone();
                if what == "try" {
                    self.try_theme(ctx, Trial { name, text: r.text.into(), sheet: r.sheet.clone(), home: Home::Nowhere, mine: None });
                } else if let Some(id) = self.new_theme(ctx, &name, r.text, &[], what != "more")
                    && what == "edit"
                {
                    self.edit_theme(Which::File(id), editor::Side::default());
                }
                return Some(rest.into()).filter(|r: &String| !r.is_empty());
            }
            "build" => {
                let (side, pick) = rest.split_once(':').unwrap_or((rest, ""));
                self.build_a_theme();
                self.start_theme(ctx);
                if let Some(e) = &mut self.looks.editor {
                    e.side = editor::SIDES.into_iter().find(|(_, n)| n.eq_ignore_ascii_case(side)).map_or(e.side, |s| s.0);
                }
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::unique("open-picker"), pick.to_string());
                });
            }
            "code" => {
                self.edit_theme(Which::Quick, editor::Side::Code);
                if let Some(e) = &mut self.looks.editor {
                    e.dev_code(rest);
                }
            }
            "link" => {
                self.looks.shown = Shown::Links;
                if let Err(why) = self.add_link(ctx, rest) {
                    self.toast(why, RED());
                }
            }
            "new" => self.build_a_theme(),
            "save" => {
                self.looks.shown = Shown::Presets;
                let _ = Preset::now(rest, &self.cfg, &self.looks.shelf.seen).save(&presets::dir());
            }
            "group" => self.looks.group = themes::GROUPS.into_iter().find(|g| g.eq_ignore_ascii_case(rest)),
            "mine" => self.looks.shown = Shown::Mine,
            "links" => self.looks.shown = Shown::Links,
            "quick" => self.looks.shown = Shown::Quick,
            "presets" => self.looks.shown = Shown::Presets,
            _ => {}
        }
        None
    }

    fn drop_link(&mut self, ctx: &egui::Context, url: &str) {
        self.cfg.own_themes.links.retain(|l| l.url != url);
        self.looks.links.forget(url);
        self.looks_changed(ctx);
    }

    fn add_link(&mut self, ctx: &egui::Context, typed: &str) -> Result<(), String> {
        let url = links::tidy(typed)?;
        let own = &mut self.cfg.own_themes;
        if own.links.iter().any(|l| l.url == url) {
            return Err("This link is already in your list.".into());
        }
        if own.links.len() >= OwnThemes::MOST {
            return Err(format!("{} links are the most.", OwnThemes::MOST));
        }
        own.enabled = true;
        own.links.push(ThemeLink { url: url.clone(), on: true });
        self.undress();
        self.looks.links.load(ctx, &url);
        self.looks_changed(ctx);
        Ok(())
    }
}
