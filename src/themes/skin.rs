use super::colour::{self, light, number, readable};
use super::fade::Fade;
use super::sheet::{Note, Rule, Set, Sheet, is_everything, parts};
use super::store::{Letter, Store};
use super::{Deco, Palette, Theme};
use eframe::egui::{Color32, CornerRadius, Pos2, Rect, Shape, TextureHandle, Vec2, epaint::RectShape};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Window,
    Sidebar,
    Header,
    Card,
    Clip,
    Dialog,
    Menu,
    Button,
    Main,
    Danger,
    Quiet,
    Tab,
    Nav,
    Field,
    Switch,
    Box,
    Toast,
    Message,
    Mine,
    Big,
    Title,
    Small,
    Link,
    Picked,
    Code,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum State {
    #[default]
    Plain,
    Hot,
    On,
    Off,
}

const FILL: u8 = 1;
const ART: u8 = 2;
const INK: u8 = 4;
const EDGE: u8 = 8;
const ROUND: u8 = 16;
const GLOW: u8 = 32;
const FONT: u8 = 64;
const BOX: u8 = FILL | ART | EDGE | ROUND | GLOW;

pub struct Known {
    pub who: &'static str,
    pub what: &'static str,
    part: Part,
    takes: u8,
    states: &'static [(&'static str, State)],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    Fill,
    Ink,
    Edge,
    Round,
    Glow,
    Anything,
}

impl Known {
    pub fn takes(&self, what: Takes) -> bool {
        let need = match what {
            Takes::Fill => FILL,
            Takes::Ink => INK,
            Takes::Edge => EDGE,
            Takes::Round => ROUND,
            Takes::Glow => GLOW,
            Takes::Anything => FILL | INK | EDGE | ROUND | GLOW,
        };
        self.takes & need != 0
    }

    pub fn states(&self) -> impl Iterator<Item = (&'static str, State)> {
        self.states.iter().copied()
    }

    pub fn at(&self, state: usize) -> (Part, State) {
        (self.part, state.checked_sub(1).and_then(|i| self.states.get(i)).map_or(State::Plain, |(_, s)| *s))
    }
}

pub fn short(what: &'static str) -> &'static str {
    what.split(". ").next().unwrap_or(what)
}

pub fn long(what: &'static str) -> &'static str {
    what.split_once(". ").map_or(what, |(_, more)| more)
}

const fn known(who: &'static str, part: Part, takes: u8, states: &'static [(&'static str, State)], what: &'static str) -> Known {
    Known { who, what, part, takes, states }
}

const HOT: (&str, State) = (":hover", State::Hot);
const DOWN: (&str, State) = (":active", State::On);
const OFF: (&str, State) = (":disabled", State::Off);
const CHOSEN: (&str, State) = (".selected", State::On);

pub const PARTS: &[Known] = &[
    known("body", Part::Window, FILL | ART | INK | FONT, &[], "The page behind everything"),
    known(".sidebar", Part::Sidebar, FILL | ART | EDGE, &[], "The bar on the left"),
    known(".header", Part::Header, BOX, &[], "The banner on the Clips page"),
    known(".card", Part::Card, BOX, &[], "The boxes in Settings"),
    known(".clip", Part::Clip, BOX, &[HOT], "Clips, screenshots and posts"),
    known(".dialog", Part::Dialog, BOX, &[], "Dialogs. Windows that open on top"),
    known(".menu", Part::Menu, FILL | EDGE | ROUND | GLOW, &[], "Menus and lists that fold out"),
    known("button", Part::Button, BOX | INK, &[HOT, DOWN, OFF], "Normal buttons. Corners, edges and shadows count for all buttons"),
    known("button.main", Part::Main, BOX | INK, &[HOT, DOWN, OFF], "The big coloured buttons"),
    known("button.danger", Part::Danger, BOX | INK, &[HOT, DOWN, OFF], "Buttons that delete something"),
    known("button.quiet", Part::Quiet, BOX | INK, &[HOT, DOWN], "Buttons without a box"),
    known(".tab", Part::Tab, BOX | INK, &[HOT, CHOSEN], "Choices in a row"),
    known(".nav", Part::Nav, FILL | ART | INK | EDGE | ROUND, &[HOT, CHOSEN], "Entries in the sidebar"),
    known("input", Part::Field, FILL | EDGE | ROUND, &[HOT, (":focus", State::On)], "Text fields and lists"),
    known(".switch", Part::Switch, FILL | INK | EDGE, &[(".on", State::On)], "On and off switches"),
    known(".box", Part::Box, BOX, &[HOT], "Small boxes. The replay buffer in the sidebar, rows in lists"),
    known(".toast", Part::Toast, BOX | INK, &[], "Short messages in the corner"),
    known(".message", Part::Message, FILL | ART | INK | EDGE | ROUND, &[HOT], "Messages in a chat"),
    known(".message.mine", Part::Mine, FILL | ART | INK | EDGE | ROUND, &[HOT], "Messages you sent"),
    known("h1", Part::Big, INK | FONT, &[], "Page titles. The font counts for all titles"),
    known("h2", Part::Title, INK, &[], "Titles of boxes"),
    known("h3", Part::Small, INK, &[], "Small titles above lists"),
    known("a", Part::Link, INK, &[], "Links"),
    known("::selection", Part::Picked, FILL | EDGE, &[], "Selected text"),
    known("code", Part::Code, FONT, &[], "Times, sizes and code"),
];

pub struct Var {
    pub name: &'static str,
    pub what: &'static str,
    pub colour: Option<fn(&mut Palette) -> &mut Color32>,
}

macro_rules! colours {
    ($(($name:literal, $field:ident, $what:literal)),* $(,)?) => {
        [$(Var { name: $name, what: $what, colour: Some(|p| &mut p.$field) }),*]
    };
}

const fn plain(name: &'static str, what: &'static str) -> Var {
    Var { name, what, colour: None }
}

pub const COLOURS: [Var; 16] = colours![
    ("--background", bg0, "Background. The page behind everything"),
    ("--panel", bg1, "Panels. The sidebar, boxes and dialogs"),
    ("--field", bg2, "Fields. Buttons, text fields and lists"),
    ("--selected", bg3, "Selected row. The page or entry you're on"),
    ("--line", line, "Thin lines. The edges of everything"),
    ("--hover", hover, "Mouse over it. Buttons under the mouse"),
    ("--pressed", active, "Pressed. Buttons while you hold them down"),
    ("--text", text, "Text. Everything you read"),
    ("--text-bright", hi, "Titles. The brightest text"),
    ("--text-dim", dim, "Quiet text. Explanations and dates"),
    ("--text-faint", faint, "Quietest text. Hints in empty fields"),
    ("--accent", accent, "Main colour. Links, switches and what's selected"),
    ("--accent-2", accent2, "Second colour. Big buttons and highlights"),
    ("--red", red, "Red. Deleting, mistakes and recording"),
    ("--green", green, "Green. Good news"),
    ("--music", music, "Music. The music track in the editor"),
];

pub const MAIN: [&str; 4] = ["--background", "--text", "--accent", "--accent-2"];
const APART: [&str; 3] = ["--red", "--green", "--music"];
pub const MOST_DECOS: usize = 8;

pub fn follows(name: &str) -> bool {
    !MAIN.contains(&name) && !APART.contains(&name)
}

pub const EXTRAS: [Var; 6] = [
    plain("--roundness", "Roundness. 0 is square, 1 is normal, 2 is very round"),
    plain("--ribbon", "Stripe on top. One or more colours, or none"),
    plain("--decorations", "Decorations. What floats around, such as stars, or none"),
    plain("--ears", "Cat ears. On your picture: on or off"),
    plain("--picture-strength", "Picture strength. How strong the picture behind everything is"),
    plain("--picture-blur", "Picture blur. How soft the picture behind everything is"),
];

const FROM_DISCORD: &[(&str, &[&str])] = &[
    (
        "--background",
        &["--background-primary", "--bg-base-primary", "--background-base-lower", "--background-base-low", "--home-background"],
    ),
    (
        "--panel",
        &["--background-secondary", "--bg-base-secondary", "--background-base-lowest", "--background-tertiary", "--bg-base-tertiary"],
    ),
    ("--field", &["--channeltextarea-background", "--input-background", "--background-surface-high"]),
    ("--text", &["--text-normal", "--text-default", "--text-primary"]),
    ("--text-dim", &["--text-muted", "--text-secondary", "--channels-default"]),
    ("--text-bright", &["--header-primary", "--interactive-active", "--text-strong"]),
    ("--accent", &["--brand-experiment", "--brand-500", "--main-color", "--accent-color", "--text-link"]),
    ("--accent-2", &["--hover-color", "--brand-experiment-400", "--brand-400"]),
];

pub const DECOS: &[(&str, Deco)] = &[
    ("paws", Deco::Paws),
    ("fox", Deco::Fox),
    ("hearts", Deco::Hearts),
    ("sparkles", Deco::Sparkles),
    ("petals", Deco::Petals),
    ("stars", Deco::Stars),
    ("moons", Deco::Moons),
    ("bubbles", Deco::Bubbles),
    ("dots", Deco::Dots),
    ("fish", Deco::Fish),
    ("bows", Deco::Bows),
    ("notes", Deco::Notes),
    ("leaves", Deco::Leaves),
    ("snow", Deco::Snow),
    ("embers", Deco::Embers),
    ("rain", Deco::Rain),
    ("bolts", Deco::Bolts),
    ("planets", Deco::Planets),
    ("pixels", Deco::Pixels),
    ("combs", Deco::Combs),
    ("ghosts", Deco::Ghosts),
    ("suns", Deco::Suns),
    ("pumpkins", Deco::Pumpkins),
    ("bats", Deco::Bats),
    ("trees", Deco::Trees),
    ("baubles", Deco::Baubles),
    ("fireworks", Deco::Fireworks),
    ("stripes", Deco::Stripes),
    ("grid", Deco::Grid),
    ("waves", Deco::Waves),
    ("peaks", Deco::Peaks),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub shift: Vec2,
    pub blur: f32,
    pub spread: f32,
    pub colour: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    Cover,
    Contain,
    Size(f32),
}

#[derive(Clone)]
pub enum Layer {
    Fill(Color32),
    Fade { tex: TextureHandle, middle: Color32 },
    Picture { tex: TextureHandle, fit: Fit, at: Vec2, tile: bool, strength: f32 },
}

#[derive(Clone, Default)]
pub struct Dress {
    pub back: Option<Arc<[Layer]>>,
    pub ink: Option<Color32>,
    pub edge: Option<Color32>,
    pub line: Option<f32>,
    pub round: Option<f32>,
    pub glow: Option<Option<Glow>>,
}

impl Dress {
    fn over(self, under: &Dress) -> Dress {
        Dress {
            back: self.back.or_else(|| under.back.clone()),
            ink: self.ink.or(under.ink),
            edge: self.edge.or(under.edge),
            line: self.line.or(under.line),
            round: self.round.or(under.round),
            glow: self.glow.or(under.glow),
        }
    }

    pub fn small(mut self, by: f32) -> Dress {
        self.round = self.round.map(|r| r * by);
        self.line = self.line.map(|l| if l > 0.0 { (l * by).max(1.0) } else { 0.0 });
        self.glow = self.glow.map(|g| g.map(|g| Glow { shift: g.shift * by, blur: g.blur * by, spread: g.spread * by, ..g }));
        self
    }

    pub fn fill(&self) -> Option<Color32> {
        self.back.as_ref().map(|layers| layers.iter().fold(Color32::TRANSPARENT, |under, l| under.blend(l.middle())))
    }
}

impl Layer {
    fn middle(&self) -> Color32 {
        match self {
            Layer::Fill(c) | Layer::Fade { middle: c, .. } => *c,
            Layer::Picture { .. } => Color32::TRANSPARENT,
        }
    }
}

#[derive(Clone, Default)]
pub struct Letters {
    pub plain: Option<Letter>,
    pub semi: Option<Letter>,
    pub bold: Option<Letter>,
    pub code: Option<Letter>,
}

impl Letters {
    pub fn names(&self) -> [Option<String>; 4] {
        [&self.plain, &self.semi, &self.bold, &self.code].map(|l| l.as_ref().map(|l| l.name.clone()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct May {
    pub shapes: bool,
    pub fonts: bool,
    pub pictures: bool,
    pub extras: bool,
    pub readable: bool,
}

impl May {
    #[cfg(test)]
    pub const ALL: May = May { shapes: true, fonts: true, pictures: true, extras: true, readable: true };
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Home {
    #[default]
    Nowhere,
    Folder(PathBuf),
    Given(HashMap<String, PathBuf>),
}

#[derive(Clone)]
pub struct Worn {
    pub sheet: Arc<Sheet>,
    pub home: Home,
}

#[derive(Clone)]
pub struct Skin {
    pub pal: Palette,
    pub ribbon: Vec<Color32>,
    pub band: bool,
    pub deco: Vec<Deco>,
    pub ears: bool,
    pub round: f32,
    pub light: bool,
    pub letters: Letters,
    pub notes: Vec<Vec<Note>>,
    pub sets_accent: bool,
    dresses: HashMap<(Part, State), Dress>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Prop {
    Back,
    Colour,
    Size,
    At,
    Repeat,
    Ink,
    Edge,
    Line,
    Round,
    Glow,
    Font,
}

struct Said {
    value: String,
    strong: bool,
    from: (usize, usize),
}

struct Vars {
    all: HashMap<String, Said>,
    spent: Cell<u32>,
}

impl Vars {
    const DEEPEST: u32 = 12;
    const LONGEST: usize = 4096;
    const MOST: u32 = 20_000;

    fn put(&mut self, set: &Set, sheet: usize) {
        if self.all.get(&set.name).is_none_or(|old| set.strong || !old.strong) {
            self.all.insert(set.name.clone(), Said { value: set.value.clone(), strong: set.strong, from: (sheet, set.line) });
        }
    }

    fn open(&self, value: &str, deep: u32) -> Result<String, String> {
        self.spent.set(self.spent.get() + 1);
        if deep > Self::DEEPEST || self.spent.get() > Self::MOST {
            return Err("These values go round in circles.".into());
        }
        let (mut out, mut rest) = (String::new(), value);
        while let Some(at) = rest.find("var(") {
            out.push_str(&rest[..at]);
            let inner = &rest[at + 4..];
            let (mut open, mut end) = (1, None);
            for (i, c) in inner.bytes().enumerate() {
                match c {
                    b'(' => open += 1,
                    b')' => open -= 1,
                    _ => {}
                }
                if open == 0 {
                    end = Some(i);
                    break;
                }
            }
            let end = end.ok_or("A ) is missing.")?;
            let (name, instead) = inner[..end].split_once(',').map_or((&inner[..end], None), |(n, i)| (n, Some(i)));
            let name = name.trim().to_ascii_lowercase();
            out.push_str(&match (self.all.get(&name), instead) {
                (Some(said), _) => self.open(&said.value, deep + 1)?,
                (None, Some(i)) => self.open(i.trim(), deep + 1)?,
                (None, None) => return Err(format!("{name} isn't set anywhere.")),
            });
            if out.len() > Self::LONGEST {
                return Err("This value is too long.".into());
            }
            rest = &inner[end + 1..];
        }
        out.push_str(rest);
        Ok(out)
    }

    fn get(&self, name: &str) -> Option<(Result<String, String>, (usize, usize))> {
        let said = self.all.get(name)?;
        Some((self.open(&said.value, 0), said.from))
    }
}

pub fn length(word: &str) -> Option<f32> {
    let word = word.strip_suffix("px").unwrap_or(word);
    number(word).filter(|v| v.abs() <= 10_000.0)
}

fn percent(word: &str) -> Option<f32> {
    match word.strip_suffix('%') {
        Some(p) => Some(number(p)? / 100.0),
        None => number(word),
    }
}

pub fn unquoted(word: &str) -> &str {
    let word = word.trim();
    let inner = |q: char| word.strip_prefix(q).and_then(|w| w.strip_suffix(q));
    inner('"').or(inner('\'')).unwrap_or(word)
}

pub fn address(word: &str) -> Option<&str> {
    let inner = word.get(..4).filter(|w| w.eq_ignore_ascii_case("url(")).and_then(|_| word[4..].strip_suffix(')'))?;
    Some(unquoted(inner))
}

fn spelled(name: &str) -> String {
    let b = name.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let code = b.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| std::str::from_utf8(h).ok());
        if let Some(v) = code.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
pub const FONTS: [&str; 3] = ["ttf", "otf", "ttc"];

pub fn inside(name: &str, ends: &[&str]) -> Result<String, String> {
    let kind = if ends == FONTS { "Fonts" } else { "Pictures" };
    if name.starts_with("data:") || name.contains("://") || name.starts_with("//") {
        return Err(format!("{kind} from the internet aren't loaded. Put the file into the theme's folder."));
    }
    let name = spelled(name.split(['?', '#']).next().unwrap_or_default()).replace('\\', "/");
    let name = name.trim_start_matches("./");
    let end = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    if !ends.contains(&end.as_str()) {
        return Err(format!("{kind} can be {}.", ends.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(", ")));
    }
    if name.is_empty() || name.starts_with('/') || name.contains(':') || name.split('/').any(|p| p == ".." || p.is_empty()) {
        return Err(format!("{kind} have to be in the theme's own folder."));
    }
    Ok(name.to_string())
}

pub fn beside(home: &Home, name: &str, ends: &[&str]) -> Result<PathBuf, String> {
    let name = inside(name, ends)?;
    let kind = if ends == FONTS { "Fonts" } else { "Pictures" };
    let away = || format!("{kind} have to be in the theme's own folder.");
    let folder = match home {
        Home::Nowhere => return Err(format!("{kind} need a folder for the theme.")),
        Home::Given(files) => return files.get(&name).cloned().ok_or(format!("{name} isn't there.")),
        Home::Folder(f) => f,
    };
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let (file, folder) = (real(&folder.join(&name)).ok_or(format!("{name} isn't there."))?, real(folder).ok_or_else(away)?);
    if !file.starts_with(&folder) || !file.is_file() {
        return Err(away());
    }
    Ok(file)
}

fn find_part(who: &str) -> Option<(&'static Known, State)> {
    let exact = |who: &str| PARTS.iter().find(|k| k.who == who);
    let other = match who {
        "::-moz-selection" => "::selection",
        "input:focus-visible" | "input:focus-within" => "input:focus",
        "textarea" | "select" => "input",
        ".modal" | "dialog" => ".dialog",
        "aside" => ".sidebar",
        "header" => ".header",
        "button.main:focus" | "button:focus" => return None,
        w => w,
    };
    if let Some(k) = exact(other) {
        return Some((k, State::Plain));
    }
    PARTS.iter().find_map(|k| {
        let state = other.strip_prefix(k.who)?;
        let state = match state {
            ".selected:hover" | ".selected:active" => ".selected",
            ".on:hover" => ".on",
            s => s,
        };
        k.states.iter().find(|(word, _)| *word == state).map(|(_, s)| (k, *s))
    })
}

fn prop(name: &str) -> Option<(Prop, u8)> {
    Some(match name {
        "background" | "background-image" => (Prop::Back, FILL),
        "background-color" => (Prop::Colour, FILL),
        "background-size" => (Prop::Size, ART),
        "background-position" => (Prop::At, ART),
        "background-repeat" => (Prop::Repeat, ART),
        "color" => (Prop::Ink, INK),
        "border-color" => (Prop::Edge, EDGE),
        "border-width" => (Prop::Line, EDGE),
        "border-radius" => (Prop::Round, ROUND),
        "box-shadow" => (Prop::Glow, GLOW),
        "font-family" => (Prop::Font, FONT),
        _ => return None,
    })
}

fn near(word: &str) -> Option<&'static str> {
    let far = |a: &str, b: &str| {
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, x) in a.bytes().enumerate() {
            let mut last = row[0];
            row[0] = i + 1;
            for (j, y) in b.bytes().enumerate() {
                let new = (last + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
                last = std::mem::replace(&mut row[j + 1], new);
            }
        }
        row[b.len()]
    };
    let names = COLOURS.iter().chain(&EXTRAS).map(|v| v.name);
    names.map(|n| (far(word, n), n)).min().filter(|(d, _)| (1..=2).contains(d)).map(|(_, n)| n)
}

fn shades(bg: Color32, ink: Color32, from: &Palette) -> Palette {
    let mix = |t| bg.lerp_to_gamma(ink, t);
    let day = light(bg) > 0.35;
    Palette {
        bg0: bg,
        bg1: mix(0.035),
        bg2: mix(0.07),
        bg3: mix(0.12),
        line: mix(0.16),
        hover: mix(0.18),
        active: mix(0.23),
        text: ink,
        dim: mix(if day { 0.72 } else { 0.66 }),
        faint: mix(if day { 0.56 } else { 0.48 }),
        hi: ink.lerp_to_gamma(if day { Color32::BLACK } else { Color32::WHITE }, 0.8),
        red: if day { Color32::from_rgb(200, 36, 60) } else { from.red },
        green: if day { Color32::from_rgb(16, 122, 76) } else { from.green },
        ..*from
    }
}

struct Maker<'a> {
    vars: Vars,
    raw: HashMap<(Part, State, Prop), Said>,
    notes: Vec<Vec<Note>>,
    store: &'a mut Store,
    worn: &'a [Worn],
    may: May,
}

impl Maker<'_> {
    fn note(&mut self, (sheet, line): (usize, usize), text: impl Into<String>) {
        if let Some(list) = self.notes.get_mut(sheet) {
            let note = Note { line, text: text.into() };
            if list.len() < 200 && !list.contains(&note) {
                list.push(note);
            }
        }
    }

    fn var<T>(&mut self, name: &str, read: impl Fn(&str) -> Option<T>, wrong: &str) -> Option<T> {
        let (value, from) = self.vars.get(name)?;
        match value {
            Ok(v) => {
                let got = read(v.trim());
                if got.is_none() {
                    self.note(from, format!("“{}” isn't {wrong}.", v.chars().take(40).collect::<String>()));
                }
                got
            }
            Err(why) => {
                self.note(from, why);
                None
            }
        }
    }

    fn keep(&mut self, key: (Part, State, Prop), value: &str, set: &Set, sheet: usize) {
        let old = self.raw.get(&key);
        if old.is_none_or(|o| set.strong || !o.strong) {
            self.raw.insert(key, Said { value: value.into(), strong: set.strong, from: (sheet, set.line) });
        }
    }

    fn rule(&mut self, rule: &Rule, sheet: usize) {
        for who in &rule.who {
            if is_everything(who) {
                continue;
            }
            let Some((known, state)) = find_part(who) else {
                let shown: String = who.chars().take(40).collect();
                self.note((sheet, rule.line), format!("MimiClip has no “{shown}”."));
                continue;
            };
            for set in rule.sets.iter().filter(|s| !s.name.starts_with("--")) {
                self.set(known, state, set, sheet);
            }
        }
    }

    fn set(&mut self, known: &Known, state: State, set: &Set, sheet: usize) {
        let from = (sheet, set.line);
        let value = match self.vars.open(&set.value, 0) {
            Ok(v) => v,
            Err(why) => return self.note(from, why),
        };
        let part = known.part;
        if set.name == "border" && known.takes & EDGE != 0 {
            let words = parts(&value, char::is_whitespace);
            let none = words.iter().any(|w| matches!(*w, "none" | "0" | "hidden"));
            let wide = if none { Some("0") } else { words.iter().copied().find(|w| length(w).is_some()) };
            let tint = words.iter().copied().find(|w| colour::read(w).is_some());
            if wide.is_none() && tint.is_none() {
                return self.note(from, format!("“{value}” isn't a border. Try “1px solid #ff88aa”."));
            }
            for (prop, word) in [(Prop::Line, wide), (Prop::Edge, tint)] {
                if let Some(w) = word {
                    self.keep((part, state, prop), w, set, sheet);
                }
            }
            return;
        }
        match prop(&set.name) {
            Some((prop, need)) if known.takes & need != 0 => {
                if set.name == "background" {
                    for old in [Prop::Colour, Prop::Size, Prop::At, Prop::Repeat] {
                        if self.raw.get(&(part, state, old)).is_some_and(|o| set.strong || !o.strong) {
                            self.raw.remove(&(part, state, old));
                        }
                    }
                }
                self.keep((part, state, prop), &value, set, sheet);
            }
            _ => self.note(from, format!("“{}” does nothing for {}.", set.name, known.who)),
        }
    }

    fn read<T>(&mut self, key: (Part, State, Prop), read: impl Fn(&str) -> Option<T>, wrong: &str) -> Option<T> {
        let said = self.raw.get(&key)?;
        let (value, from) = (said.value.clone(), said.from);
        let got = read(value.trim());
        if got.is_none() {
            self.note(from, format!("“{}” isn't {wrong}.", value.chars().take(40).collect::<String>()));
        }
        got
    }

    fn back(&mut self, part: Part, state: State, art: bool) -> Option<Arc<[Layer]>> {
        let key = |p| (part, state, p);
        let mut layers = Vec::new();
        let tint = self.read(key(Prop::Colour), colour::read, "a colour");
        layers.extend(tint.map(Layer::Fill));
        let Some(said) = self.raw.get(&key(Prop::Back)) else { return (!layers.is_empty()).then(|| layers.into()) };
        let (value, from) = (said.value.clone(), said.from);
        let size = self.raw.get(&key(Prop::Size)).map(|s| s.value.clone());
        let place = self.raw.get(&key(Prop::At)).map(|s| s.value.clone());
        let repeat = self.raw.get(&key(Prop::Repeat)).map(|s| s.value.clone());
        for layer in parts(&value, |c| c == ',').into_iter().rev().take(12) {
            let words = parts(layer, |c| c.is_whitespace() || c == '/');
            let mut extra: Vec<String> = Vec::new();
            let mut shown = None;
            for word in &words {
                if let Some(name) = address(word) {
                    shown = Some(Ok(name.to_string()));
                } else if word.contains("gradient(") {
                    shown = Some(Err((*word).to_string()));
                } else if let Some(c) = colour::read(word) {
                    layers.push(Layer::Fill(c));
                } else if *word != "none" {
                    extra.push(word.to_ascii_lowercase());
                }
            }
            extra.extend([&size, &place, &repeat].into_iter().flatten().flat_map(|v| {
                let first = parts(v, |c| c == ',').first().copied().unwrap_or_default().to_ascii_lowercase();
                first.split_whitespace().map(str::to_string).collect::<Vec<_>>()
            }));
            match shown {
                Some(_) if !art => self.note(from, "Only a plain colour works here."),
                Some(Ok(name)) => layers.extend(self.picture(part, &name, &extra, from)),
                Some(Err(words)) => match Fade::read(&words) {
                    Some(f) => {
                        let tex = self.store.fade(&words, &f);
                        layers.push(Layer::Fade { tex, middle: f.middle() });
                    }
                    None => self.note(from, "This gradient can't be read. Try “linear-gradient(90deg, #ff0000, #0000ff)”."),
                },
                None if extra.iter().any(|w| !is_placing(w)) => {
                    self.note(from, format!("“{}” isn't a colour, picture or gradient.", layer.chars().take(40).collect::<String>()));
                }
                None => {}
            }
        }
        Some(layers.into())
    }

    fn picture(&mut self, part: Part, name: &str, words: &[String], from: (usize, usize)) -> Option<Layer> {
        if !self.may.pictures {
            return None;
        }
        let file = match beside(&self.worn[from.0].home, name, &PICTURES) {
            Ok(f) => f,
            Err(why) => {
                self.note(from, why);
                return None;
            }
        };
        let whole = part == Part::Window;
        let blur = if whole { self.var("--picture-blur", length, "a size, such as 8px").unwrap_or(0.0) } else { 0.0 };
        let strength = if whole { self.var("--picture-strength", percent, "a share, such as 40%").unwrap_or(1.0) } else { 1.0 };
        let has = |w: &str| words.iter().any(|x| x == w);
        let sides = |low: &str, high: &str| {
            if has(low) {
                0.0
            } else if has(high) {
                1.0
            } else {
                0.5
            }
        };
        let mut at = Vec2::new(sides("left", "right"), sides("top", "bottom"));
        let mut shares = words.iter().filter_map(|w| w.strip_suffix('%').and_then(number)).map(|v| (v / 100.0).clamp(0.0, 1.0));
        if let Some(x) = shares.next() {
            at.x = x;
            at.y = shares.next().unwrap_or(at.y);
        }
        let tile = words.iter().any(|w| matches!(w.as_str(), "repeat" | "repeat-x" | "repeat-y" | "round" | "space"));
        let size = words.iter().find(|w| w.ends_with("px")).and_then(|w| length(w)).filter(|v| *v >= 2.0);
        let fit = match size {
            Some(s) => Fit::Size(s),
            None if has("contain") => Fit::Contain,
            None if has("auto") || (tile && !has("cover")) => Fit::Size(0.0),
            None => Fit::Cover,
        };
        match self.store.picture(&file, blur.clamp(0.0, 60.0).round() as u8, tile) {
            Ok(tex) => Some(Layer::Picture { tex: tex?, fit, at, tile, strength: strength.clamp(0.0, 1.0) }),
            Err(why) => {
                self.note(from, why);
                None
            }
        }
    }

    fn dress(&mut self, part: Part, state: State, takes: u8) -> Dress {
        let key = |p| (part, state, p);
        let shapes = self.may.shapes;
        let thick = |v: &str| length(v.split_whitespace().next()?).filter(|n| *n >= 0.0).map(|n| n.min(8.0));
        let corner = |v: &str| {
            let word = v.split_whitespace().next()?;
            if word.ends_with('%') { percent(word).map(|p| p * 200.0) } else { length(word) }.filter(|n| *n >= 0.0)
        };
        Dress {
            back: self.back(part, state, takes & ART != 0),
            ink: self.read(key(Prop::Ink), colour::read, "a colour"),
            edge: self.read(key(Prop::Edge), colour::read, "a colour"),
            line: self.read(key(Prop::Line), thick, "a width, such as 2px").filter(|_| shapes),
            round: self.read(key(Prop::Round), corner, "a size, such as 12px").filter(|_| shapes),
            glow: self.read(key(Prop::Glow), glow, "a shadow, such as 0 4px 16px #000000").filter(|_| shapes),
        }
    }

    fn letter(&mut self, key: (Part, State, Prop), weight: u16) -> Option<Letter> {
        let said = self.raw.get(&key).filter(|_| self.may.fonts)?;
        let (value, from) = (said.value.clone(), said.from);
        for family in parts(&value, |c| c == ',').into_iter().take(8).map(unquoted) {
            let small = family.to_ascii_lowercase();
            let usual: &[&str] = match small.as_str() {
                "sans-serif" | "system-ui" | "ui-sans-serif" | "inherit" | "initial" => return None,
                "monospace" | "ui-monospace" => return (key.0 != Part::Code).then(Letter::typewriter),
                "serif" | "ui-serif" => &["Georgia", "Cambria", "Noto Serif", "DejaVu Serif", "Liberation Serif"],
                "cursive" => &["Comic Sans MS", "Segoe Print", "Comic Neue", "Comic Relief"],
                _ => &[],
            };
            for name in usual {
                if let Ok(found) = self.store.installed(name, weight) {
                    return found;
                }
            }
            if !usual.is_empty() {
                return None;
            }
            let mut faces: Vec<(u16, usize, Rule)> = Vec::new();
            for (i, w) in self.worn.iter().enumerate() {
                for f in &w.sheet.faces {
                    let get = |name: &str| f.sets.iter().rev().find(|s| s.name == name).map(|s| s.value.to_ascii_lowercase());
                    let slanted = get("font-style").is_some_and(|s| s != "normal");
                    if !slanted && get("font-family").is_some_and(|n| unquoted(&n) == small) {
                        faces.push((get("font-weight").map_or(400, |w| heavy(&w, weight)), i, f.clone()));
                    }
                }
            }
            faces.sort_by_key(|(w, ..)| (w.abs_diff(weight), u16::MAX - *w));
            if let Some((_, sheet, face)) = faces.first() {
                return self.face(*sheet, face);
            }
            match self.store.installed(family, weight) {
                Ok(Some(l)) => return Some(l),
                Ok(None) => return None,
                Err(()) => {
                    self.note(from, format!("The font “{}” isn't installed on this computer.", family.chars().take(40).collect::<String>()))
                }
            }
        }
        None
    }

    fn face(&mut self, sheet: usize, face: &Rule) -> Option<Letter> {
        let get = |name: &str| face.sets.iter().rev().find(|s| s.name == name);
        let Some(src) = get("src") else {
            self.note((sheet, face.line), "This font has no “src: url(…)”.");
            return None;
        };
        let from = (sheet, src.line);
        let size = get("size-adjust").and_then(|s| percent(&s.value)).filter(|v| (0.4..=2.5).contains(v)).unwrap_or(1.0);
        let mut why = "This font has no file MimiClip can read. Use .ttf or .otf.".to_string();
        for one in parts(&src.value, |c| c == ',') {
            let Some(name) = parts(one, char::is_whitespace).into_iter().find_map(address) else { continue };
            let small = name.to_ascii_lowercase();
            if small.contains(".woff") {
                why = "MimiClip reads .ttf and .otf fonts, not .woff or .woff2.".into();
                continue;
            }
            match beside(&self.worn[sheet].home, name, &FONTS).and_then(|f| self.store.font(&f, 0, size)) {
                Ok(l) => return l,
                Err(e) => why = e,
            }
        }
        self.note(from, why);
        None
    }
}

fn is_placing(word: &str) -> bool {
    word.ends_with(['%', 'x'])
        || matches!(
            word,
            "cover" | "contain" | "auto" | "center" | "top" | "bottom" | "left" | "right" | "fixed" | "scroll" | "local" | "0"
        )
        || word.starts_with("repeat")
        || word.starts_with("no-repeat")
        || word.ends_with("-box")
}

fn heavy(words: &str, wanted: u16) -> u16 {
    let one = |w: &str| match w {
        "normal" => Some(400),
        "bold" => Some(700),
        w => w.parse::<u16>().ok(),
    };
    let all: Vec<u16> = words.split_whitespace().filter_map(one).collect();
    match all[..] {
        [low, high, ..] => wanted.clamp(low.min(high), high.max(low)),
        [w] => w,
        [] => 400,
    }
}

fn glow(value: &str) -> Option<Option<Glow>> {
    if value.eq_ignore_ascii_case("none") {
        return Some(None);
    }
    let first = parts(value, |c| c == ',').into_iter().find(|s| !s.contains("inset"))?;
    let (mut sizes, mut colour) = (Vec::new(), None);
    for word in parts(first, char::is_whitespace) {
        match length(word) {
            Some(n) => sizes.push(n),
            None => colour = Some(colour::read(word)?),
        }
    }
    let [x, y, rest @ ..] = &sizes[..] else { return None };
    let most = |n: Option<&f32>, least: f32| n.copied().unwrap_or(0.0).clamp(least, 80.0);
    Some(Some(Glow {
        shift: Vec2::new(x.clamp(-60.0, 60.0), y.clamp(-60.0, 60.0)),
        blur: most(rest.first(), 0.0),
        spread: most(rest.get(1), -40.0),
        colour: colour.unwrap_or(Color32::from_black_alpha(140)),
    }))
}

fn decos(value: &str) -> Option<Vec<Deco>> {
    let words = parts(value, |c| c == ',' || c.is_whitespace());
    if words.iter().any(|w| w.eq_ignore_ascii_case("none")) {
        return Some(vec![]);
    }
    let all: Option<Vec<Deco>> = words.iter().map(|w| DECOS.iter().find(|(n, _)| w.eq_ignore_ascii_case(n)).map(|(_, d)| *d)).collect();
    all.filter(|a| !a.is_empty() && a.len() <= MOST_DECOS)
}

fn ribbon(value: &str) -> Option<Vec<Color32>> {
    if value.eq_ignore_ascii_case("none") {
        return Some(vec![]);
    }
    let all: Option<Vec<Color32>> = parts(value, |c| c == ',').into_iter().map(colour::read).collect();
    all.filter(|a| (1..=16).contains(&a.len()))
}

fn yes(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "on" | "yes" | "true" | "1" => Some(true),
        "off" | "no" | "false" | "0" | "none" => Some(false),
        _ => None,
    }
}

impl Skin {
    pub fn of(theme: &Theme) -> Skin {
        Skin {
            pal: theme.pal,
            ribbon: theme.ribbon.to_vec(),
            band: true,
            deco: theme.deco.to_vec(),
            ears: theme.ears,
            round: 1.0,
            light: false,
            letters: Letters::default(),
            notes: Vec::new(),
            sets_accent: false,
            dresses: HashMap::new(),
        }
    }

    pub fn sets(&self) -> Vec<(&'static str, String)> {
        let mut now = self.pal;
        let usual = &super::THEMES[0].pal;
        let mut then = shades(now.bg0, now.text, &Palette { red: usual.red, green: usual.green, ..now });
        let mut all: Vec<(&'static str, String)> = Vec::new();
        for v in &COLOURS {
            let Some(field) = v.colour else { continue };
            let c = *field(&mut now);
            if MAIN.contains(&v.name) || v.name == "--music" || !colour::alike(c, *field(&mut then)) {
                all.push((v.name, colour::write(c)));
            }
        }
        let listed = |words: Vec<String>| if words.is_empty() { "none".to_string() } else { words.join(", ") };
        let stripe = self.ribbon.iter().filter(|_| self.band).map(|c| colour::write(*c));
        let deco = self.deco.iter().filter_map(|d| DECOS.iter().find(|(_, k)| k == d)).map(|(n, _)| n.to_string()).take(MOST_DECOS);
        all.push(("--roundness", format!("{}", (self.round * 100.0).round() / 100.0)));
        all.push(("--ribbon", listed(stripe.collect())));
        all.push(("--decorations", listed(deco.collect())));
        all.push(("--ears", if self.ears { "on" } else { "off" }.into()));
        all
    }

    pub fn dress(&self, part: Part, state: State) -> Dress {
        if self.dresses.is_empty() {
            return Dress::default();
        }
        let plain = self.dresses.get(&(part, State::Plain));
        match (self.dresses.get(&(part, state)), plain) {
            (Some(own), Some(plain)) if state != State::Plain => own.clone().over(plain),
            (Some(own), _) => own.clone(),
            (None, plain) => plain.cloned().unwrap_or_default(),
        }
    }

    pub fn only(&self, part: Part, state: State) -> Option<&Dress> {
        self.dresses.get(&(part, state))
    }

    pub fn dresses(&self, part: Part) -> bool {
        !self.dresses.is_empty() && self.dresses.keys().any(|(p, _)| *p == part)
    }

    pub fn make(theme: &Theme, worn: &[Worn], may: May, accents: [Option<[u8; 3]>; 2], store: &mut Store) -> Skin {
        let mut skin = Skin::of(theme);
        if !worn.is_empty() {
            skin.wear(worn, may, store);
        }
        let own = accents.map(|a| a.map(|[r, g, b]| Color32::from_rgb(r, g, b)));
        skin.pal.accent = own[0].unwrap_or(skin.pal.accent);
        skin.pal.accent2 = own[1].unwrap_or(skin.pal.accent2);
        skin
    }

    fn wear(&mut self, worn: &[Worn], may: May, store: &mut Store) {
        let mut m = Maker {
            vars: Vars { all: HashMap::new(), spent: Cell::new(0) },
            raw: HashMap::new(),
            notes: worn.iter().map(|w| w.sheet.notes.clone()).collect(),
            store,
            worn,
            may,
        };
        for (i, w) in worn.iter().enumerate() {
            w.sheet.vars().for_each(|s| m.vars.put(s, i));
        }
        for (ours, others) in FROM_DISCORD {
            if !m.vars.all.contains_key(*ours)
                && let Some(name) = others.iter().find(|o| m.vars.get(o).is_some_and(|(v, _)| v.is_ok_and(|v| colour::read(&v).is_some())))
                && let Some((Ok(value), from)) = m.vars.get(name)
            {
                m.vars.all.insert((*ours).into(), Said { value, strong: false, from });
            }
        }
        m.unused(worn);
        for (i, w) in worn.iter().enumerate() {
            w.sheet.rules.iter().for_each(|r| m.rule(r, i));
        }
        for (name, prop) in [("--background", Prop::Colour), ("--background", Prop::Back), ("--text", Prop::Ink)] {
            if !m.vars.all.contains_key(name)
                && let Some(s) = m.raw.get(&(Part::Window, State::Plain, prop)).filter(|s| colour::read(&s.value).is_some())
            {
                m.vars.all.insert(name.into(), Said { value: s.value.clone(), strong: s.strong, from: s.from });
            }
        }
        self.colours(&mut m);
        if may.extras {
            self.extras(&mut m);
        }
        if may.shapes {
            self.round = m.var("--roundness", number, "a number, such as 0.5").unwrap_or(1.0).clamp(0.0, 3.0);
        }
        self.dress_all(&mut m);
        let words = (Part::Window, State::Plain, Prop::Font);
        let titles = (Part::Big, State::Plain, Prop::Font);
        self.letters = Letters {
            plain: m.letter(words, 400),
            semi: m.letter(words, 600),
            bold: if m.raw.contains_key(&titles) { m.letter(titles, 700) } else { m.letter(words, 700) },
            code: m.letter((Part::Code, State::Plain, Prop::Font), 500),
        };
        self.notes = m.notes;
        for list in &mut self.notes {
            list.sort_by_key(|n| n.line);
            list.dedup();
        }
    }

    fn colours(&mut self, m: &mut Maker) {
        let mut said: Vec<(usize, Color32)> = Vec::new();
        for (i, v) in COLOURS.iter().enumerate() {
            if let Some(c) = m.var(v.name, colour::read, "a colour") {
                said.push((i, c));
            }
        }
        let said_of = |name: &str| said.iter().find(|(i, _)| COLOURS[*i].name == name).map(|(_, c)| *c);
        let old = self.pal;
        let ground = said_of("--background").map(|c| Color32::BLACK.blend(c));
        if ground.is_some() || said_of("--text").is_some() {
            let bg = ground.unwrap_or(old.bg0);
            let usual = if light(bg) > 0.35 { bg.lerp_to_gamma(Color32::BLACK, 0.86) } else { bg.lerp_to_gamma(Color32::WHITE, 0.93) };
            let fits = |c: &Color32| colour::contrast(*c, bg) >= 4.5;
            let ink = said_of("--text").or(Some(old.text).filter(fits)).unwrap_or(usual);
            self.pal = shades(bg, bg.blend(ink), &old);
        }
        let bg = self.pal.bg0;
        for (i, c) in &said {
            let over = if *i == 0 { Color32::BLACK } else { bg };
            if let Some(field) = COLOURS[*i].colour {
                *field(&mut self.pal) = over.blend(*c);
            }
        }
        self.sets_accent = said_of("--accent").is_some();
        self.light = light(bg) > 0.35;
        for (part, name) in [
            (Part::Sidebar, "--panel"),
            (Part::Header, "--panel"),
            (Part::Card, "--panel"),
            (Part::Clip, "--panel"),
            (Part::Box, "--field"),
        ] {
            if let Some(c) = said_of(name).filter(|c| c.a() < 255) {
                self.dresses.insert((part, State::Plain), Dress { back: Some([Layer::Fill(c)].into()), ..Default::default() });
            }
        }
        if !m.may.readable {
            return;
        }
        let p = self.pal;
        let all = [p.bg0, p.bg1, p.bg2, p.bg3];
        let checks: [(&str, &[Color32], f32); 9] = [
            ("--text", &all, 4.5),
            ("--text-bright", &all, 4.5),
            ("--text-dim", &all[..3], 3.0),
            ("--text-faint", &all[..2], 2.0),
            ("--accent", &all[..3], 2.5),
            ("--accent-2", &all[..3], 2.5),
            ("--red", &all[..3], 2.5),
            ("--green", &all[..3], 2.5),
            ("--music", &all[..3], 2.0),
        ];
        for (name, backs, least) in checks {
            let Some(field) = COLOURS.iter().find(|v| v.name == name).and_then(|v| v.colour) else { continue };
            let now = *field(&mut self.pal);
            let better = readable(now, backs, least);
            if better != now {
                *field(&mut self.pal) = better;
                if said_of(name).is_some()
                    && let Some((_, from)) = m.vars.get(name)
                {
                    let how = if light(better) > light(now) { "lighter" } else { "darker" };
                    m.note(from, format!("This is hard to read on your background, so MimiClip shows it a bit {how}."));
                }
            }
        }
    }

    fn extras(&mut self, m: &mut Maker) {
        match m.var("--ribbon", ribbon, "a list of colours, such as #ff88aa, #ffffff") {
            Some(r) if r.is_empty() => self.band = false,
            Some(r) => self.ribbon = r.into_iter().map(|c| self.pal.bg0.blend(c)).collect(),
            None if self.sets_accent => {
                let p = &self.pal;
                self.ribbon = vec![p.accent, p.accent2, p.hi, p.accent2, p.accent];
            }
            None => {}
        }
        static NAMES: LazyLock<String> = LazyLock::new(|| {
            let all: Vec<&str> = DECOS.iter().map(|(name, _)| *name).collect();
            format!("a decoration. There's {} and none", all.join(", "))
        });
        if let Some(d) = m.var("--decorations", decos, &NAMES) {
            self.deco = d;
        }
        if let Some(e) = m.var("--ears", yes, "on or off") {
            self.ears = e;
        }
    }

    fn dress_all(&mut self, m: &mut Maker) {
        let mut used: Vec<(Part, State)> = m.raw.keys().map(|(p, s, _)| (*p, *s)).collect();
        used.sort_by_key(|(p, s)| (*p as u8, *s as u8));
        used.dedup();
        for (part, state) in used {
            let takes = PARTS.iter().find(|k| k.part == part).map_or(0, |k| k.takes);
            let mut own = m.dress(part, state, takes);
            let under = self.dresses.get(&(part, State::Plain)).cloned().unwrap_or_default();
            if m.may.readable
                && let Some(ink) = own.ink
                && let Some(back) = own.fill().or(if state == State::Plain { None } else { under.fill() })
            {
                own.ink = Some(readable(ink, &[self.pal.bg0.blend(back)], 2.5));
            }
            if state == State::Plain {
                own = own.over(&under);
            }
            self.dresses.insert((part, state), own);
        }
        if let Some(b) = self.dresses.get(&(Part::Button, State::Plain)).cloned() {
            let shape = Dress { back: None, ink: None, edge: None, ..b };
            if shape.line.is_some() || shape.round.is_some() || shape.glow.is_some() {
                for part in [Part::Main, Part::Danger, Part::Quiet, Part::Tab] {
                    let own = self.dresses.remove(&(part, State::Plain)).unwrap_or_default();
                    self.dresses.insert((part, State::Plain), own.over(&shape));
                }
            }
        }
        for state in [State::Plain, State::Hot] {
            if let Some(all) = self.dresses.get(&(Part::Message, state)).cloned() {
                let own = self.dresses.remove(&(Part::Mine, state)).unwrap_or_default();
                self.dresses.insert((Part::Mine, state), own.over(&all));
            }
        }
    }
}

impl Maker<'_> {
    fn unused(&mut self, worn: &[Worn]) {
        for (i, w) in worn.iter().enumerate() {
            for s in w.sheet.vars() {
                let used = || self.worn.iter().flat_map(|w| &w.sheet.rules).flat_map(|r| &r.sets).any(|o| o.value.contains(&s.name));
                if let Some(other) = near(&s.name).filter(|_| !used()) {
                    let known = COLOURS.iter().chain(&EXTRAS).any(|v| v.name == s.name);
                    if !known {
                        self.note((i, s.line), format!("Nothing uses {}. Did you mean {other}?", s.name));
                    }
                }
            }
        }
    }
}

impl Glow {
    pub fn shape(&self, rect: Rect, round: CornerRadius, fade: f32) -> Shape {
        let around = rect.translate(self.shift).expand(self.spread);
        let grown = |r: u8| if r == 0 { 0 } else { (f32::from(r) + self.spread).clamp(0.0, 255.0) as u8 };
        let round = CornerRadius { nw: grown(round.nw), ne: grown(round.ne), sw: grown(round.sw), se: grown(round.se) };
        RectShape::filled(around, round, self.colour.gamma_multiply(fade)).with_blur_width(self.blur).into()
    }
}

impl Layer {
    pub fn shape(&self, rect: Rect, round: CornerRadius, fade: f32) -> Option<Shape> {
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        Some(match self {
            Layer::Fill(c) => RectShape::filled(rect, round, c.gamma_multiply(fade)).into(),
            Layer::Fade { tex, .. } => {
                RectShape::filled(rect, round, Color32::WHITE.gamma_multiply(fade)).with_texture(tex.id(), whole).into()
            }
            Layer::Picture { tex, fit, at, tile, strength } => {
                let real = tex.resolution_vec2().max(Vec2::splat(1.0));
                let scale = match fit {
                    Fit::Cover => (rect.width() / real.x).max(rect.height() / real.y),
                    Fit::Contain => (rect.width() / real.x).min(rect.height() / real.y),
                    Fit::Size(w) if *w > 0.0 => w / real.x,
                    Fit::Size(_) => 1.0,
                };
                let size = (real * scale).max(Vec2::splat(0.5));
                let start = rect.min + (rect.size() - size) * *at;
                let tint = Color32::WHITE.gamma_multiply(*strength * fade);
                let shown = if *tile { rect } else { rect.intersect(Rect::from_min_size(start, size)) };
                if !shown.is_positive() {
                    return None;
                }
                let uv = Rect::from_min_max(((shown.min - start) / size).to_pos2(), ((shown.max - start) / size).to_pos2());
                let round = if shown == rect { round } else { CornerRadius::ZERO };
                RectShape::filled(shown, round, tint).with_texture(tex.id(), uv).into()
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{THEMES, find, sheet};
    use super::*;
    use eframe::egui;

    fn worn(texts: &[&str]) -> Vec<Worn> {
        texts.iter().map(|t| Worn { sheet: Arc::new(sheet::read(t)), home: Home::Nowhere }).collect()
    }

    fn look(texts: &[&str]) -> Skin {
        with(texts, May::ALL)
    }

    fn with(texts: &[&str], may: May) -> Skin {
        Skin::make(&THEMES[0], &worn(texts), may, [None, None], &mut Store::new(&egui::Context::default()))
    }

    fn c(words: &str) -> Color32 {
        colour::read(words).unwrap()
    }

    #[test]
    fn without_theme_files_every_theme_stays_as_it_is() {
        for t in THEMES {
            let s = Skin::make(t, &[], May::ALL, [None, None], &mut Store::new(&egui::Context::default()));
            assert_eq!((s.pal, &s.ribbon[..], &s.deco[..], s.ears, s.band, s.light), (t.pal, t.ribbon, t.deco, t.ears, true, false));
            let quiet = Skin::make(t, &worn(&["/* @name x */"]), May::ALL, [None, None], &mut Store::new(&egui::Context::default()));
            assert_eq!((quiet.pal, &quiet.ribbon[..]), (t.pal, t.ribbon), "{}", t.name);
            let same = Skin::make(
                t,
                &worn(&[&format!(":root {{ --background: {}; --text: {} }}", colour::write(t.pal.bg0), colour::write(t.pal.text))]),
                May::ALL,
                [None, None],
                &mut Store::new(&egui::Context::default()),
            );
            let near = |a: Color32, b: Color32| a.to_array().iter().zip(b.to_array()).all(|(x, y)| x.abs_diff(y) <= 1);
            assert!(near(same.pal.bg2, t.pal.bg2) && near(same.pal.line, t.pal.line) && near(same.pal.dim, t.pal.dim), "{}", t.name);
        }
    }

    #[test]
    fn every_theme_fits_into_a_few_lines_and_the_rest_follows() {
        let css = |s: &Skin| format!(":root {{ {} }}", s.sets().iter().map(|(n, v)| format!("{n}: {v}; ")).collect::<String>());
        let over =
            |base: &Theme, text: &str| Skin::make(base, &worn(&[text]), May::ALL, [None, None], &mut Store::new(&egui::Context::default()));
        for t in THEMES {
            let first = Skin::of(t);
            assert_eq!(first.sets().len(), MAIN.len() + 5, "{}", t.name);
            for base in [&THEMES[0], &THEMES[THEMES.len() / 2], t] {
                let mut again = over(base, &css(&first));
                let mut pal = t.pal;
                for v in &COLOURS {
                    let field = v.colour.unwrap();
                    assert!(colour::alike(*field(&mut again.pal), *field(&mut pal)), "{} of {}", v.name, t.name);
                }
                assert_eq!(
                    (&again.ribbon[..], &again.deco[..], again.ears, again.band, again.round),
                    (t.ribbon, t.deco, t.ears, true, 1.0)
                );
                assert_eq!(again.notes, vec![vec![]], "{}", t.name);
            }
        }
        let own = look(&[":root { --background: #101418; --text: #ffffff; --panel: #5a1020; --ribbon: none; --decorations: none }"]);
        let text = css(&own);
        assert!(text.contains("--panel: #5a1020") && text.contains("--ribbon: none") && text.contains("--decorations: none"));
        assert!(!text.contains("--field") && !text.contains("--text-dim"), "{text}");
        let lighter = over(&THEMES[0], &text.replace("#101418", "#f4f0ea").replace("--text: #ffffff", "--text: #1d1a16"));
        assert!(lighter.light && light(lighter.pal.bg2) > 0.5, "the other colours come along");
        assert!(follows("--field") && !follows("--accent") && !follows("--music"));
    }

    #[test]
    fn a_few_colours_are_enough() {
        let s = look(&[":root { --background: #fdf6f0; --accent: #b0305c }"]);
        assert!(s.light && s.sets_accent);
        assert_eq!((s.pal.bg0, s.pal.accent), (c("#fdf6f0"), c("#b0305c")));
        for (ink, least) in [(s.pal.text, 7.0), (s.pal.hi, 7.0), (s.pal.dim, 3.5), (s.pal.faint, 2.0), (s.pal.red, 4.0), (s.pal.green, 4.0)]
        {
            assert!(colour::contrast(ink, s.pal.bg1) >= least, "{ink:?}");
        }
        assert_eq!(s.ribbon[0], s.pal.accent);
        assert_eq!(s.notes, vec![vec![]]);
        let accent_only = look(&[":root { --accent: gold }"]);
        assert_eq!((accent_only.pal.bg0, accent_only.pal.accent), (THEMES[0].pal.bg0, c("gold")));
    }

    #[test]
    fn later_themes_win_and_names_reach_back() {
        let first =
            ":root { --accent: #ff0000; --mine: var(--accent) } button { color: var(--mine) } button.main { background: var(--accent) }";
        let s = look(&[first, ":root { --accent: #00ff00 }"]);
        assert_eq!(s.pal.accent, c("#00ff00"));
        assert_eq!(s.dress(Part::Button, State::Plain).ink, Some(c("#00ff00")));
        assert_eq!(s.dress(Part::Main, State::Plain).fill(), Some(c("#00ff00")));
        let strong = look(&[":root { --accent: #ff0000 !important }", ":root { --accent: #00ff00 }"]);
        assert_eq!(strong.pal.accent, c("#ff0000"));
        let mine = Skin::make(&THEMES[0], &worn(&[first]), May::ALL, [Some([1, 200, 3]), None], &mut Store::new(&egui::Context::default()));
        assert_eq!(mine.pal.accent, Color32::from_rgb(1, 200, 3), "your own accent colours win");
    }

    #[test]
    fn states_build_on_each_other() {
        let s = look(&[
            "button { background: #222222; color: #eeeeee; border: 2px solid #ff0000; border-radius: 3px } button:hover { color: #ffffff } .tab.selected { background: #ffffff; color: #000000 }",
        ]);
        let (plain, hot) = (s.dress(Part::Button, State::Plain), s.dress(Part::Button, State::Hot));
        assert_eq!((plain.ink, plain.edge, plain.line, plain.round), (Some(c("#eee")), Some(c("red")), Some(2.0), Some(3.0)));
        assert_eq!((hot.ink, hot.edge, hot.fill()), (Some(c("#fff")), Some(c("red")), Some(c("#222"))));
        assert_eq!(s.dress(Part::Tab, State::On).fill(), Some(c("white")));
        assert!(s.dress(Part::Tab, State::Plain).back.is_none() && s.only(Part::Button, State::Off).is_none());
        let main = s.dress(Part::Main, State::Plain);
        assert_eq!((main.round, main.line, main.fill(), main.ink), (Some(3.0), Some(2.0), None, None), "all buttons share their shape");
        let chat = look(&[".message { background: #222222; color: #ffffff } .message.mine { background: #114477 }"]);
        let mine = chat.dress(Part::Mine, State::Plain);
        assert_eq!((mine.fill(), mine.ink), (Some(c("#114477")), Some(c("white"))));
        let none = look(&[".card { border: none; box-shadow: none; } .clip { box-shadow: 0 8px 24px 2px rgba(0,0,0,.5) }"]);
        assert_eq!((none.dress(Part::Card, State::Plain).line, none.dress(Part::Card, State::Plain).glow), (Some(0.0), Some(None)));
        assert_eq!(none.dress(Part::Clip, State::Plain).glow.flatten().map(|g| (g.shift.y, g.blur, g.spread)), Some((8.0, 24.0, 2.0)));
    }

    #[test]
    fn backgrounds_can_have_layers() {
        let s = look(&[
            "body { background: linear-gradient(#0008, #0008), radial-gradient(circle at top, red, blue) #101010 } .card { background: rgba(255, 255, 255, 0.1) }",
        ]);
        let back = s.dress(Part::Window, State::Plain).back.unwrap();
        assert_eq!(back.len(), 3);
        assert!(matches!(back[0], Layer::Fill(x) if x == c("#101010")) && matches!(back[1], Layer::Fade { .. }));
        assert!(matches!(s.dress(Part::Card, State::Plain).back.unwrap()[0], Layer::Fill(x) if x.a() == 26));
        let see_through = look(&[":root { --background: #000; --panel: #ffffff20 }"]);
        assert_eq!(see_through.pal.bg1.a(), 255, "text needs something solid to be read on");
        assert!(matches!(see_through.dress(Part::Sidebar, State::Plain).back.unwrap()[0], Layer::Fill(x) if x.a() == 32));
        let page = look(&["body { background-color: #202040; color: #ffeedd }"]);
        assert_eq!((page.pal.bg0, page.pal.text), (c("#202040"), c("#ffeedd")));
    }

    #[test]
    fn unreadable_text_is_helped_unless_thats_switched_off() {
        let bad = ":root { --background: #101018;\n--text: #181820;\n--accent: #0a0a20 }";
        let s = look(&[bad]);
        assert!(colour::contrast(s.pal.text, s.pal.bg3) >= 4.5 && colour::contrast(s.pal.accent, s.pal.bg2) >= 2.5);
        assert_eq!(s.notes[0].len(), 2, "{:?}", s.notes);
        assert!(s.notes[0][0].text.contains("lighter"));
        let raw = with(&[bad], May { readable: false, ..May::ALL });
        assert_eq!((raw.pal.text, raw.pal.accent), (c("#181820"), c("#0a0a20")));
        let button = look(&["button { background: #ffffff; color: #ffff88 }"]);
        assert!(colour::contrast(button.dress(Part::Button, State::Plain).ink.unwrap(), Color32::WHITE) >= 2.5);
    }

    #[test]
    fn mistakes_have_a_line_and_a_hint() {
        let notes = |text: &str| look(&[text]).notes.remove(0).into_iter().map(|n| (n.line, n.text)).collect::<Vec<_>>();
        for (text, line, hint) in [
            (":root {\n--accent: blurple }", 2, "isn't a colour"),
            (":root {\n\n--acent: #fff }", 3, "Did you mean --accent"),
            ("button {\ncolor: var(--nope) }", 2, "--nope isn't set"),
            (".server {\ncolor: red }", 1, "no “.server”"),
            (".card {\ntransition: 1s }", 2, "does nothing for .card"),
            (".card { border-radius: round }", 1, "isn't a size"),
            (".card { border: ugly }", 1, "isn't a border"),
            (".card { background: linear-gradient(red) }", 1, "gradient can't be read"),
            (".card { background: url(a.png) }", 1, "need a folder"),
            (":root { --decorations: dragons }", 1, "isn't a decoration"),
            (":root { --ribbon: red, nope }", 1, "isn't a list of colours"),
            (":root { --roundness: big }", 1, "isn't a number"),
            (".menu { background: linear-gradient(red, blue) }", 1, "Only a plain colour"),
            ("@font-face { font-family: X; src: url(x.woff2) } body { font-family: X }", 1, "not .woff"),
        ] {
            let found = notes(text);
            assert_eq!(found.len(), 1, "{text}: {found:?}");
            assert!(found[0].0 == line && found[0].1.contains(hint), "{text}: {found:?}");
        }
        assert_eq!(notes(":root { --my-pink: #f0a } button { color: var(--my-pink, red); border-color: var(--none, #fff) }"), vec![]);
    }

    #[test]
    fn values_cant_be_a_trap() {
        let round = look(&[":root { --a: var(--b); --b: var(--a); --accent: var(--a) }"]);
        assert!(round.notes[0].iter().any(|n| n.text.contains("circles")));
        let mut bomb = String::from(":root { --z: 0;");
        for (a, b) in [("a", "b"), ("b", "c"), ("c", "d"), ("d", "e"), ("e", "f"), ("f", "g"), ("g", "h")] {
            bomb.push_str(&format!("--x{a}: {};", format!("var(--x{b},)").repeat(300)));
        }
        bomb.push_str("--accent: var(--xa) }");
        let start = std::time::Instant::now();
        look(&[&bomb]);
        look(&[&bomb.replace(",)", ", 0)")]);
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
        let huge =
            look(&[".card { border-radius: 9999px; border-width: 400px; box-shadow: 0 0 9000px 9000px red } :root { --roundness: 900 }"]);
        let d = huge.dress(Part::Card, State::Plain);
        assert!(d.line.unwrap() <= 8.0 && d.glow.unwrap().unwrap().blur <= 80.0 && huge.round <= 3.0);
    }

    #[test]
    fn what_themes_may_change_is_your_choice() {
        let text = ":root { --roundness: 0; --decorations: hearts; --ribbon: none; --ears: on; --accent: gold } .card { border-radius: 0; border-width: 3px; background: #333 }";
        let all = look(&[text]);
        assert_eq!((all.round, &all.deco[..], all.band, all.ears), (0.0, &[Deco::Hearts][..], false, true));
        let less = with(&[text], May { shapes: false, extras: false, ..May::ALL });
        assert_eq!((less.round, &less.deco[..], less.band, less.ears), (1.0, THEMES[0].deco, true, false));
        let card = less.dress(Part::Card, State::Plain);
        assert_eq!((card.round, card.line, card.fill(), less.pal.accent), (None, None, Some(c("#333")), c("gold")));
    }

    #[test]
    fn colours_of_discord_themes_are_understood() {
        let s = look(&[
            ".theme-dark { --background-primary: #1a1025; --background-secondary: #120a1c; --text-normal: #f0e6ff; --brand-experiment: hsl(280, 80%, 70%) } .chat-2 { color: red }",
        ]);
        assert_eq!((s.pal.bg0, s.pal.bg1, s.pal.text), (c("#1a1025"), c("#120a1c"), c("#f0e6ff")));
        assert_eq!(s.pal.accent, c("hsl(280, 80%, 70%)"));
        let ours = look(&[":root { --background-primary: #1a1025; --background: #000000 }"]);
        assert_eq!(ours.pal.bg0, Color32::BLACK, "MimiClip's own names come first");
    }

    #[test]
    fn files_only_come_from_the_themes_own_folder() {
        let top = std::env::temp_dir().join(format!("mimiclip-skin-{}", std::process::id()));
        let dir = top.join("My Theme");
        std::fs::create_dir_all(dir.join("art")).unwrap();
        for f in [top.join("secret.png"), dir.join("a b.png"), dir.join("art/x.JPG"), dir.join("theme.css")] {
            std::fs::write(f, b"x").unwrap();
        }
        let home = Home::Folder(dir.clone());
        for good in ["a%20b.png", "./a b.png", "art/x.JPG", "art\\x.JPG", "a b.png?v=2"] {
            assert!(beside(&home, good, &PICTURES).is_ok(), "{good}");
        }
        for bad in [
            "../secret.png",
            "..\\secret.png",
            "%2e%2e/secret.png",
            "art/../../secret.png",
            "/etc/x.png",
            "C:/x.png",
            "C:x.png",
            "\\\\server\\share\\x.png",
            "//server/x.png",
            "file:///C:/x.png",
            "https://example.com/x.png",
            "data:image/png;base64,AAAA",
            "theme.css",
            "a b.png:stream",
            "",
            "nope.png",
            "art",
            "CON.png",
            "NUL",
        ] {
            assert!(beside(&home, bad, &PICTURES).is_err(), "{bad}");
        }
        assert!(beside(&home, "https://example.com/x.png", &PICTURES).unwrap_err().contains("internet"));
        assert!(beside(&home, "nope.png", &PICTURES).unwrap_err().contains("isn't there"));
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn every_part_and_name_is_known() {
        for k in PARTS {
            assert_eq!(find_part(k.who).map(|(f, s)| (f.part, s)), Some((k.part, State::Plain)), "{}", k.who);
            for (word, state) in k.states {
                assert_eq!(find_part(&format!("{}{word}", k.who)).map(|(f, s)| (f.part, s)), Some((k.part, *state)), "{}{word}", k.who);
            }
        }
        assert_eq!(DECOS.len(), 31);
        assert!(find("trans") == 0 && COLOURS.iter().chain(&EXTRAS).all(|v| v.name.starts_with("--") && !v.what.is_empty()));
    }
}
