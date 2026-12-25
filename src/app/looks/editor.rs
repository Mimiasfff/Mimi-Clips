use super::*;
use crate::social::capital;
use crate::themes::colour;
use crate::themes::sheet::Sheet;
use crate::themes::skin::{self, COLOURS, DECOS, EXTRAS, Known, MAIN, MOST_DECOS, PARTS, Takes, Var};
use std::cell::RefCell;

const SAVE_AFTER: Duration = Duration::from_millis(600);
const ONE_STEP: Duration = Duration::from_millis(1200);
const MOST_STEPS: usize = 200;
const ROOT: &str = ":root";
const PAGE: &str = "body";
const BEHIND: [&str; 5] = ["background", "background-image", "background-size", "background-position", "background-repeat"];
const KEPT: [&str; 3] = ["--roundness", "--picture-strength", "--picture-blur"];
const ACCENTS: [&str; 2] = ["--accent", "--accent-2"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Side {
    Presets,
    #[default]
    Colours,
    Shapes,
    Parts,
    Code,
}

pub(super) const SIDES: [(Side, &str); 5] =
    [(Side::Presets, "Presets"), (Side::Colours, "Colours"), (Side::Shapes, "Shapes"), (Side::Parts, "Parts"), (Side::Code, "Code")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ground {
    Plain,
    Fade,
    Picture,
    Other,
}

struct Painted {
    text: String,
    skin: Arc<Skin>,
    job: egui::text::LayoutJob,
}

pub(super) struct Editor {
    pub which: Which,
    path: PathBuf,
    home: Home,
    text: String,
    seen: String,
    disk: String,
    first: String,
    sheet: Arc<Sheet>,
    changed: Option<Instant>,
    undo: Vec<String>,
    redo: Vec<String>,
    step: Option<(&'static str, Instant)>,
    kind: &'static str,
    clash: Option<String>,
    trouble: Option<String>,
    pub side: Side,
    pub accents: [bool; 2],
    part: usize,
    state: usize,
    font: [Option<String>; 3],
    go_to: Option<usize>,
    painted: RefCell<Option<Painted>>,
}

fn plain(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn rows(ui: &mut egui::Ui, id: &str, show: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).min_col_width(104.0).spacing(Vec2::new(14.0, 8.0)).show(ui, show);
}

fn slider(
    ui: &mut egui::Ui,
    name: &str,
    shown: f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    unit: &str,
) -> (egui::Response, Option<f32>) {
    let start = ((shown / step).round() * step).clamp(*range.start(), *range.end());
    let mut now = start;
    let r = ui.add(egui::Slider::new(&mut now, range).step_by(f64::from(step)).suffix(unit));
    r.widget_info(|| egui::WidgetInfo::slider(r.enabled(), f64::from(now), name));
    (r, ((now - start).abs() > step / 4.0).then_some(now))
}

impl Editor {
    fn new(which: Which, path: PathBuf, home: Home, text: &str) -> Editor {
        let text = plain(text);
        Editor {
            which,
            path,
            home,
            seen: text.clone(),
            disk: text.clone(),
            first: text.clone(),
            sheet: Arc::new(sheet::read(&text)),
            text,
            changed: None,
            undo: Vec::new(),
            redo: Vec::new(),
            step: None,
            kind: "typing",
            clash: None,
            trouble: None,
            side: Side::default(),
            accents: [false; 2],
            part: 3,
            state: 0,
            font: Default::default(),
            go_to: None,
            painted: RefCell::default(),
        }
    }

    pub fn worn(&self) -> Worn {
        Worn { sheet: self.sheet.clone(), home: self.home.clone() }
    }

    pub fn tick(&mut self, ctx: &egui::Context) -> bool {
        let new = self.text != self.seen;
        if new {
            let old = std::mem::replace(&mut self.seen, self.text.clone());
            let kind = std::mem::replace(&mut self.kind, "typing");
            let same = self.step.is_some_and(|(k, at)| k == kind && at.elapsed() < ONE_STEP);
            if kind != "history" {
                if !same {
                    self.undo.push(old);
                    if self.undo.len() > MOST_STEPS {
                        self.undo.remove(0);
                    }
                }
                self.redo.clear();
            }
            self.step = Some((kind, Instant::now()));
            let before = std::mem::replace(&mut self.sheet, Arc::new(sheet::read(&self.text)));
            for (new, name) in self.accents.iter_mut().zip(ACCENTS) {
                let now = self.sheet.value(ROOT, name);
                *new |= now.is_some() && now != before.value(ROOT, name);
            }
            self.changed = Some(Instant::now());
        }
        if let Some(at) = self.changed {
            match SAVE_AFTER.checked_sub(at.elapsed()) {
                Some(left) => ctx.request_repaint_after(left),
                None => self.save(),
            }
        }
        new
    }

    pub fn save(&mut self) {
        self.changed = None;
        if self.text == self.disk || self.clash.is_some() {
            return;
        }
        match shelf::write(&self.path, &self.text) {
            Ok(()) => (self.disk, self.trouble) = (self.text.clone(), None),
            Err(why) => self.trouble = Some(why),
        }
    }

    pub fn file_changed(&mut self) {
        let Ok(now) = shelf::read_text(&self.path).map(|t| plain(&t)) else { return };
        if now == self.disk {
            return;
        }
        let mine = std::mem::replace(&mut self.disk, now.clone());
        if self.text == mine {
            self.kind = "file";
            self.text = now;
        } else if self.text != now {
            self.clash = Some(now);
        }
    }

    #[cfg(debug_assertions)]
    pub fn dev_code(&mut self, text: &str) {
        if !text.is_empty() {
            self.text = text.replace("\\n", "\n");
        }
    }

    fn put(&mut self, kind: &'static str, who: &str, name: &str, value: &str) {
        self.kind = kind;
        self.text = sheet::with(&self.text, who, name, value);
    }

    fn drop(&mut self, who: &str, name: &str) {
        self.kind = "reset";
        self.text = sheet::without(&self.text, who, name);
    }

    pub fn take(&mut self, skin: &Skin) {
        let ground = matches!(self.ground(), Ground::Fade | Ground::Other);
        for v in COLOURS.iter().chain(&EXTRAS).filter(|v| !KEPT.contains(&v.name)) {
            self.drop(ROOT, v.name);
        }
        for name in BEHIND.iter().filter(|_| ground) {
            self.drop(PAGE, name);
        }
        for (name, value) in skin.sets().into_iter().filter(|(n, _)| !KEPT.contains(n)) {
            self.text = sheet::with(&self.text, ROOT, name, &value);
        }
        self.kind = "preset";
    }

    fn travel(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(text) = from.pop() {
            to.push(std::mem::replace(&mut self.text, text));
            self.kind = "history";
        }
    }

    fn ground(&self) -> Ground {
        let value = self.sheet.value(PAGE, "background").or_else(|| self.sheet.value(PAGE, "background-image")).unwrap_or_default();
        match value {
            v if v.contains("url(") => Ground::Picture,
            v if v.contains("gradient(") => {
                if some_colours(v).is_some() {
                    Ground::Fade
                } else {
                    Ground::Other
                }
            }
            _ => Ground::Plain,
        }
    }

    fn copy_beside(&mut self, from: &Path) -> Option<String> {
        let folder = self.path.parent()?;
        let end = from.extension()?.to_string_lossy().to_ascii_lowercase();
        let to = folder.join(from.file_name()?);
        let same = |a: &Path| std::fs::canonicalize(a).ok();
        let to = if same(from) == same(&to) && to.is_file() {
            to
        } else {
            shelf::free(folder, &from.file_stem()?.to_string_lossy(), &format!(".{end}"))
        };
        if !to.is_file()
            && let Err(e) = std::fs::copy(from, &to)
        {
            self.trouble = Some(format!("The file couldn't be copied into your theme: {e}"));
            return None;
        }
        to.file_name().map(|n| n.to_string_lossy().into_owned())
    }

    fn own_folder(&self) -> bool {
        matches!(&self.which, Which::File(id) if id.contains('/'))
    }

    fn mistakes(&mut self, ui: &mut egui::Ui, notes: &[Note]) {
        if notes.is_empty() {
            return;
        }
        egui::ScrollArea::vertical().id_salt("theme-notes").max_height(92.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for n in notes.iter().take(60) {
                let words = RichText::new(format!("Line {}: {}", n.line, n.text)).font(font(12.0)).color(PINK());
                if ui.add(egui::Label::new(words).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    (self.side, self.go_to) = (Side::Code, Some(n.line));
                }
            }
        });
        ui.add_space(4.0);
    }

    fn foot(&mut self, ui: &mut egui::Ui) {
        if theme::mini_button_if(ui, !self.undo.is_empty(), "Undo").clicked() {
            self.travel(true);
        }
        if theme::mini_button_if(ui, !self.redo.is_empty(), "Redo").clicked() {
            self.travel(false);
        }
        let saved = self.changed.is_none() && self.text == self.disk;
        ui.label(RichText::new(if saved { "Saved" } else { "Saving…" }).font(font(12.0)).color(FAINT()));
    }

    fn more(&mut self, ui: &mut egui::Ui) {
        if ui.button("Copy the code").clicked() {
            ui.copy_text(self.text.clone());
        }
        if ui.button("Show the file").on_hover_text("Edit it with any other app. Changes show up here right away").clicked() {
            self.save();
            if !self.path.is_file() {
                let _ = shelf::write(&self.path, &self.text);
            }
            reveal(&self.path);
        }
        if ui.add_enabled(self.text != self.first, egui::Button::new("Back to how it was")).clicked() {
            self.kind = "back";
            self.text = self.first.clone();
        }
    }

    fn colours(&mut self, ui: &mut egui::Ui) {
        self.main_colours(ui);
        ui.add_space(10.0);
        theme::section_title(ui, "Stripe on top");
        ui.horizontal_wrapped(|ui| self.stripe(ui, &themes::now()));
        ui.add_space(10.0);
        self.background(ui);
        ui.add_space(10.0);
        let title = RichText::new("Every other colour").font(font_semi(13.5)).color(TEXT());
        egui::CollapsingHeader::new(title).id_salt("theme-others").show(ui, |ui| self.other_colours(ui));
        ui.add_space(8.0);
    }

    fn main_colours(&mut self, ui: &mut egui::Ui) {
        theme::section_title(ui, "Main colours");
        let mut pal = themes::palette();
        rows(ui, "theme-main", |ui| {
            for v in COLOURS.iter().filter(|v| MAIN.contains(&v.name)) {
                if let Some(field) = v.colour {
                    self.colour_row(ui, ROOT, v.name, v.what, *field(&mut pal), false);
                }
            }
        });
        ui.label(RichText::new("All the other colours follow these four until you pick them yourself.").font(font(12.5)).color(DIM()));
    }

    fn colour_row(&mut self, ui: &mut egui::Ui, who: &str, name: &'static str, what: &'static str, shown: Color32, clear: bool) {
        let said = self.sheet.value(who, name).map(str::to_string);
        let mut c = said.as_deref().and_then(colour::read).unwrap_or(shown);
        let short = skin::short(what);
        ui.label(short).on_hover_text(skin::long(what));
        ui.horizontal(|ui| {
            let picked = theme::colour_button(ui, &mut c, short, clear).changed();
            let typed = theme::colour_field(ui, &mut c, &format!("Code: {short}"), clear, 96.0);
            if picked || typed {
                self.put(name, who, name, &colour::write(c));
            }
            if said.is_some() && self.reset(ui, short) {
                self.drop(who, name);
            }
        });
        ui.end_row();
    }

    fn other_colours(&mut self, ui: &mut egui::Ui) {
        let mut pal = themes::palette();
        let wide = ui.available_width() >= 360.0;
        let half = if wide { (ui.available_width() - 16.0) / 2.0 } else { ui.available_width() };
        let others: Vec<&Var> = COLOURS.iter().filter(|v| !MAIN.contains(&v.name)).collect();
        for pair in others.chunks(if wide { 2 } else { 1 }) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for v in pair {
                    let Some(field) = v.colour else { continue };
                    let shown = *field(&mut pal);
                    ui.allocate_ui_with_layout(Vec2::new(half, 30.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_width(half);
                        self.colour(ui, v.name, v.what, shown);
                    });
                }
            });
        }
        let own: Vec<&str> = others.iter().map(|v| v.name).filter(|n| skin::follows(n) && self.sheet.value(ROOT, n).is_some()).collect();
        if !own.is_empty() && theme::mini_button(ui, "Let them all follow the main colours").clicked() {
            own.iter().for_each(|n| self.drop(ROOT, n));
        }
    }

    fn colour(&mut self, ui: &mut egui::Ui, name: &'static str, what: &'static str, shown: Color32) {
        let said = self.sheet.value(ROOT, name).map(str::to_string);
        let mut c = said.as_deref().and_then(colour::read).unwrap_or(shown);
        if theme::colour_button(ui, &mut c, skin::short(what), true).changed() {
            self.put(name, ROOT, name, &colour::write(c));
        }
        let words = RichText::new(skin::short(what)).font(font(13.0)).color(if said.is_some() { TEXT() } else { DIM() });
        ui.add(egui::Label::new(words)).on_hover_text(format!("{}\n{name}", skin::long(what)));
        if said.is_some() && self.reset(ui, skin::short(what)) {
            self.drop(ROOT, name);
        }
    }

    fn reset(&self, ui: &mut egui::Ui, what: &str) -> bool {
        let r = theme::quiet_button(ui, RichText::new("×").font(font(14.0)));
        theme::named(&r, &format!("Back to normal: {what}"));
        r.on_hover_text("Back to normal").clicked()
    }

    fn shapes(&mut self, ui: &mut egui::Ui) {
        theme::section_title(ui, "Shapes");
        let skin = themes::now();
        rows(ui, "theme-shapes", |ui| {
            ui.label("Roundness");
            ui.horizontal(|ui| {
                if let (_, Some(round)) = slider(ui, "Roundness", skin.round, 0.0..=3.0, 0.05, "") {
                    self.put("--roundness", ROOT, "--roundness", &format!("{}", (round * 100.0).round() / 100.0));
                }
                if self.sheet.value(ROOT, "--roundness").is_some() && self.reset(ui, "Roundness") {
                    self.drop(ROOT, "--roundness");
                }
            });
            ui.end_row();
            ui.label("Cat ears");
            ui.horizontal(|ui| {
                let mut ears = skin.ears;
                if theme::switch(ui, &mut ears, "").changed() {
                    self.put("--ears", ROOT, "--ears", if ears { "on" } else { "off" });
                }
                if self.sheet.value(ROOT, "--ears").is_some() && self.reset(ui, "Cat ears") {
                    self.drop(ROOT, "--ears");
                }
            });
            ui.end_row();
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            theme::section_title(ui, "Decorations");
            if self.sheet.value(ROOT, "--decorations").is_some() && self.reset(ui, "Decorations") {
                self.drop(ROOT, "--decorations");
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(5.0);
            for (name, deco) in DECOS {
                let on = skin.deco.contains(deco);
                if theme::choice(ui, &capital(name), on).clicked() {
                    let kept = DECOS.iter().filter(|(_, d)| if d == deco { !on } else { skin.deco.contains(d) });
                    let list: Vec<&str> = kept.map(|(n, _)| *n).take(MOST_DECOS).collect();
                    let value = if list.is_empty() { "none".to_string() } else { list.join(", ") };
                    self.put("--decorations", ROOT, "--decorations", &value);
                }
            }
        });
        ui.add_space(10.0);
        self.fonts(ui);
        ui.add_space(8.0);
    }

    fn stripe(&mut self, ui: &mut egui::Ui, skin: &Skin) {
        let mut list: Vec<Color32> = if skin.band { skin.ribbon.clone() } else { Vec::new() };
        let before = list.clone();
        let mut gone = None;
        for (i, c) in list.iter_mut().enumerate() {
            let r = theme::colour_button(ui, c, &format!("Stripe colour {}", i + 1), false);
            if r.on_hover_text("Click to change, right-click to take out").secondary_clicked() {
                gone = Some(i);
            }
        }
        if let Some(i) = gone {
            list.remove(i);
        }
        if list.len() < 16 && theme::mini_button(ui, "+").on_hover_text("Add a colour").clicked() {
            list.push(list.last().copied().unwrap_or(skin.pal.accent));
        }
        if !list.is_empty() && theme::mini_button(ui, "None").clicked() {
            list.clear();
        }
        if list != before {
            let words = list.iter().map(|c| colour::write(*c)).collect::<Vec<_>>().join(", ");
            self.put("--ribbon", ROOT, "--ribbon", if words.is_empty() { "none" } else { &words });
        }
        if self.sheet.value(ROOT, "--ribbon").is_some() && self.reset(ui, "Stripe on top") {
            self.drop(ROOT, "--ribbon");
        }
    }

    fn change_ground(&mut self, want: Ground) {
        if want == Ground::Picture {
            self.pick_picture();
            return;
        }
        BEHIND.iter().for_each(|name| self.drop(PAGE, name));
        if want == Ground::Fade {
            let pal = themes::palette();
            let from = colour::write(pal.bg0.lerp_to_gamma(pal.accent, 0.35));
            let to = colour::write(pal.bg0.lerp_to_gamma(pal.accent2, 0.35));
            self.put("ground", PAGE, "background", &format!("linear-gradient(135deg, {from}, {to})"));
        }
    }

    fn background(&mut self, ui: &mut egui::Ui) {
        theme::section_title(ui, "Behind everything");
        let now = self.ground();
        let mut want = now;
        theme::segments(ui, |ui| {
            ui.selectable_value(&mut want, Ground::Plain, "Colour");
            ui.selectable_value(&mut want, Ground::Fade, "Gradient");
            ui.selectable_value(&mut want, Ground::Picture, "Picture");
        });
        if want != now {
            self.change_ground(want);
            return;
        }
        match now {
            Ground::Fade => {
                let Some((mut angle, mut list)) = self.sheet.value(PAGE, "background").and_then(some_colours) else { return };
                let mut changed = false;
                ui.horizontal(|ui| {
                    for (i, c) in list.iter_mut().enumerate() {
                        changed |= theme::colour_button(ui, c, &format!("Gradient colour {}", i + 1), true).changed();
                    }
                    ui.label("Direction");
                    if let (_, Some(turned)) = slider(ui, "Direction", angle, 0.0..=360.0, 5.0, "°") {
                        (angle, changed) = (turned, true);
                    }
                });
                if changed {
                    let words = list.iter().map(|c| colour::write(*c)).collect::<Vec<_>>().join(", ");
                    self.put("ground", PAGE, "background", &format!("linear-gradient({}deg, {words})", angle.round()));
                }
            }
            Ground::Picture => {
                if theme::mini_button(ui, "Another picture…").clicked() {
                    self.pick_picture();
                }
                self.amount(ui, "How strong", "--picture-strength", 0.0..=100.0, 100.0, "%");
                self.amount(ui, "How soft", "--picture-blur", 0.0..=40.0, 0.0, "px");
            }
            Ground::Other => {
                ui.label(RichText::new("This one is special. Change it on the Code page.").font(font(12.5)).color(DIM()));
            }
            Ground::Plain => {
                ui.label(RichText::new("The background colour above fills the page.").font(font(12.5)).color(DIM()));
            }
        }
        if let Some(why) = self.no_files().filter(|_| now == Ground::Picture) {
            ui.label(RichText::new(why).font(font(12.0)).color(DIM()));
        }
    }

    fn no_files(&self) -> Option<&'static str> {
        (!self.own_folder())
            .then_some("Pictures and font files need a theme of their own. QuickCSS and single files have no folder for them.")
    }

    fn amount(&mut self, ui: &mut egui::Ui, label: &str, name: &'static str, range: std::ops::RangeInclusive<f32>, usual: f32, unit: &str) {
        ui.horizontal(|ui| {
            ui.label(label);
            let said = self.sheet.value(ROOT, name).map(|v| v.trim_end_matches(unit).trim().parse::<f32>().unwrap_or(usual));
            let id = ui.scope_id().with(name);
            let held: Option<f32> = ui.data(|d| d.get_temp(id));
            let (r, moved) = slider(ui, label, held.or(said).unwrap_or(usual), range, 1.0, unit);
            if r.dragged() {
                ui.data_mut(|d| d.insert_temp(id, moved.or(held).or(said).unwrap_or(usual)));
            } else if let Some(v) = moved.or(held) {
                ui.data_mut(|d| d.remove_temp::<f32>(id));
                self.put(name, ROOT, name, &format!("{}{unit}", v.round()));
            }
            if said.is_some() && self.reset(ui, label) {
                self.drop(ROOT, name);
            }
        });
    }

    fn pick_picture(&mut self) {
        if !self.own_folder() {
            self.trouble = self.no_files().map(str::to_string);
            return;
        }
        let Some(file) = rfd::FileDialog::new().add_filter("Pictures", &skin::PICTURES).pick_file() else { return };
        self.use_picture(&file);
    }

    fn use_picture(&mut self, file: &Path) {
        if let Some(name) = self.copy_beside(file) {
            self.use_picture_name(&name);
        }
    }

    fn use_picture_name(&mut self, name: &str) {
        if self.ground() != Ground::Picture {
            BEHIND.iter().for_each(|name| self.drop(PAGE, name));
        }
        self.put("ground", PAGE, "background", &format!("url(\"{}\") center / cover", name.replace('"', "%22")));
        if self.sheet.value(ROOT, "--picture-strength").is_none() {
            self.text = sheet::with(&self.text, ROOT, "--picture-strength", "35%");
        }
    }

    fn fonts(&mut self, ui: &mut egui::Ui) {
        theme::section_title(ui, "Fonts");
        rows(ui, "theme-fonts", |ui| {
            for (i, (label, who)) in [("Text", PAGE), ("Titles", "h1"), ("Numbers and code", "code")].into_iter().enumerate() {
                ui.label(label);
                ui.horizontal(|ui| {
                    let said = self.sheet.value(who, "font-family").map(|v| skin::unquoted(v.split(',').next().unwrap_or(v)).to_string());
                    let mut typed = self.font[i].clone().or(said.clone()).unwrap_or_default();
                    let field = egui::TextEdit::singleline(&mut typed).hint_text("Normal").desired_width(130.0).char_limit(60);
                    let r = ui.add(field).on_hover_text("The name of a font on your computer, such as Comic Sans MS");
                    theme::named_field(&r, &format!("Font: {label}"), &typed);
                    if r.lost_focus() && self.font[i].is_some() {
                        self.font[i] = None;
                        let name: String = typed.trim().chars().filter(|c| !matches!(c, '"' | '\\' | ';' | '{' | '}')).collect();
                        if name.is_empty() {
                            self.drop(who, "font-family");
                        } else if said.as_deref() != Some(&name) {
                            self.put("font", who, "font-family", &format!("\"{name}\""));
                        }
                    } else if r.changed() {
                        self.font[i] = Some(typed);
                    }
                    if self.own_folder() && theme::mini_button(ui, "File…").on_hover_text("Use a .ttf or .otf file").clicked() {
                        self.pick_font(who);
                    }
                    if said.is_some() && self.reset(ui, label) {
                        self.drop(who, "font-family");
                    }
                });
                ui.end_row();
            }
        });
    }

    fn pick_font(&mut self, who: &str) {
        let Some(file) = rfd::FileDialog::new().add_filter("Fonts", &skin::FONTS).pick_file() else { return };
        self.use_font(who, &file);
    }

    fn use_font(&mut self, who: &str, file: &Path) {
        let Some(name) = self.copy_beside(file) else { return };
        let family = name.rsplit_once('.').map_or(name.as_str(), |(n, _)| n).replace('"', " ");
        let known = self.sheet.faces.iter().any(|f| f.sets.iter().any(|s| s.name == "font-family" && skin::unquoted(&s.value) == family));
        self.kind = "font";
        if !known {
            let gap = if self.text.ends_with('\n') || self.text.is_empty() { "" } else { "\n" };
            self.text += &format!("{gap}\n@font-face {{\n  font-family: \"{family}\";\n  src: url(\"{name}\");\n}}\n");
        }
        self.text = sheet::with(&self.text, who, "font-family", &format!("\"{family}\""));
    }

    fn one_part(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Pick a part of the app and dress it on its own.").font(font(12.5)).color(DIM()));
        let known: &'static Known = &PARTS[self.part.min(PARTS.len() - 1)];
        egui::ComboBox::from_id_salt("theme-part").selected_text(skin::short(known.what)).width(260.0).show_ui(ui, |ui| {
            for (i, k) in PARTS.iter().enumerate().filter(|(_, k)| k.takes(Takes::Anything)) {
                if ui.selectable_value(&mut self.part, i, skin::short(k.what)).clicked() {
                    self.state = 0;
                }
            }
        });
        let states: Vec<&str> = std::iter::once("").chain(known.states().map(|(w, _)| w)).collect();
        if states.len() > 1 {
            theme::segments(ui, |ui| {
                for (i, s) in states.iter().enumerate() {
                    let label = match *s {
                        "" => "Normal",
                        ":hover" => "Mouse over it",
                        ":active" => "Pressed",
                        ":disabled" => "Off",
                        ":focus" => "Typing",
                        ".on" => "On",
                        _ => "Chosen",
                    };
                    ui.selectable_value(&mut self.state, i, label);
                }
            });
        }
        let who = format!("{}{}", known.who, states.get(self.state).copied().unwrap_or_default());
        let (part, state) = known.at(self.state);
        let (skin, pal) = (themes::now(), themes::palette());
        let dress = skin.dress(part, state);
        ui.add_space(4.0);
        rows(ui, "theme-one-part", |ui| {
            if known.takes(Takes::Fill) {
                self.colour_row(ui, &who, "background", "Background", dress.fill().unwrap_or(pal.bg1), true);
            }
            if known.takes(Takes::Ink) {
                self.colour_row(ui, &who, "color", "Text", dress.ink.unwrap_or(pal.text), true);
            }
            if known.takes(Takes::Edge) {
                self.colour_row(ui, &who, "border-color", "Border", dress.edge.unwrap_or(pal.line), true);
                self.size(ui, &who, "border-width", "Border width", 0.0..=6.0, dress.line.unwrap_or(1.0));
            }
            if known.takes(Takes::Round) {
                self.size(ui, &who, "border-radius", "Corners", 0.0..=40.0, dress.round.unwrap_or(12.0 * skin.round));
            }
            if known.takes(Takes::Glow) {
                self.shadow(ui, &who, dress.glow.flatten());
            }
        });
    }

    fn size(&mut self, ui: &mut egui::Ui, who: &str, name: &'static str, label: &str, range: std::ops::RangeInclusive<f32>, shown: f32) {
        ui.label(label);
        ui.horizontal(|ui| {
            if let (_, Some(v)) = slider(ui, label, shown, range, 0.5, "px") {
                self.put(name, who, name, &format!("{v}px"));
            }
            if self.sheet.value(who, name).is_some() && self.reset(ui, label) {
                self.drop(who, name);
            }
        });
        ui.end_row();
    }

    fn shadow(&mut self, ui: &mut egui::Ui, who: &str, now: Option<themes::Glow>) {
        ui.label("Shadow or glow");
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = 134.0;
            let (blur, mut tint) = now.map_or((0.0, Color32::from_black_alpha(160)), |g| (g.blur, g.colour));
            let painted = theme::colour_button(ui, &mut tint, "Shadow colour", true);
            let (_, sized) = slider(ui, "Shadow or glow", blur, 0.0..=60.0, 1.0, "px");
            if painted.changed() || sized.is_some() {
                let shift = now.map_or(Vec2::new(0.0, 4.0), |g| g.shift);
                let spread = now.map_or(0.0, |g| g.spread);
                let words =
                    format!("{}px {}px {}px {}px {}", shift.x, shift.y, sized.unwrap_or(blur).max(1.0), spread, colour::write(tint));
                self.put("box-shadow", who, "box-shadow", &words);
            }
            if self.sheet.value(who, "box-shadow").is_some() && self.reset(ui, "Shadow") {
                self.drop(who, "box-shadow");
            }
        });
        ui.end_row();
    }

    fn insert(&mut self, ui: &mut egui::Ui) {
        let mut pal = themes::palette();
        ui.set_min_width(300.0);
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            let mut add: Option<(&str, String, String)> = None;
            ui.label(RichText::new("Colours").font(font_semi(12.0)).color(DIM()));
            for v in &COLOURS {
                let now = v.colour.map(|f| colour::write(*f(&mut pal))).unwrap_or_default();
                if ui.button(format!("{}  ·  {}", v.name, skin::long(v.what))).clicked() {
                    add = Some((ROOT, v.name.into(), now));
                }
            }
            ui.label(RichText::new("Extras").font(font_semi(12.0)).color(DIM()));
            for (v, usual) in EXTRAS.iter().zip(["1", "#ff88aa, #ffffff", "stars, sparkles", "on", "40%", "8px"]) {
                if ui.button(format!("{}  ·  {}", v.name, skin::long(v.what))).clicked() {
                    add = Some((ROOT, v.name.into(), usual.into()));
                }
            }
            ui.label(RichText::new("Parts").font(font_semi(12.0)).color(DIM()));
            for k in PARTS {
                let states = std::iter::once("").chain(k.states().map(|(w, _)| w));
                for s in states {
                    let who = format!("{}{s}", k.who);
                    let words = if s.is_empty() { format!("{who}  ·  {}", skin::long(k.what)) } else { who.clone() };
                    if ui.button(words).clicked() {
                        let (name, value) = if k.takes(Takes::Fill) {
                            ("background", colour::write(pal.bg2))
                        } else if k.takes(Takes::Ink) {
                            ("color", colour::write(pal.text))
                        } else {
                            ("font-family", "\"Consolas\"".into())
                        };
                        add = Some(("", format!("{who}\u{0}{name}"), value));
                    }
                }
            }
            if let Some((who, name, value)) = add {
                let (who, name) = name.split_once('\u{0}').unwrap_or((who, &name));
                self.kind = "insert";
                self.text = sheet::with(&self.text, who, name, &value);
                let new = sheet::read(&self.text);
                self.go_to = new
                    .rules
                    .iter()
                    .rev()
                    .filter(|r| r.who.iter().any(|w| w == who))
                    .find_map(|r| r.sets.iter().rev().find(|s| s.name == name).map(|s| s.line));
                ui.close();
            }
        });
    }

    fn code(&mut self, ui: &mut egui::Ui) {
        let height = ui.available_height().max(60.0);
        let id = egui::Id::unique("theme-code");
        let skin = themes::now();
        let sheet = self.sheet.clone();
        let (painted, seen) = (&self.painted, &self.seen);
        let mut lay = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _: f32| {
            let (mut kept, text) = (painted.borrow_mut(), buf.as_str());
            if kept.as_ref().is_none_or(|k| k.text != text || !Arc::ptr_eq(&k.skin, &skin)) {
                let job = if text == seen { coloured(text, &sheet) } else { coloured(text, &sheet::read(text)) };
                *kept = Some(Painted { text: text.into(), skin: skin.clone(), job });
            }
            let job = kept.as_ref().map(|k| k.job.clone()).unwrap_or_default();
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let rows = self.text.matches('\n').count() + 1;
        let gutter = 14.0 + 7.5 * rows.to_string().len().max(2) as f32;
        let area = egui::ScrollArea::both().id_salt("theme-code-area").auto_shrink([false, false]);
        let go_to = self.go_to.take();
        area.show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (side, _) = ui.allocate_exact_size(Vec2::new(gutter, 10.0), Sense::hover());
                let edit = egui::TextEdit::multiline(&mut self.text)
                    .id(id)
                    .font(mono(12.5))
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .desired_rows(((height / 17.0) as usize).max(4))
                    .lock_focus(true)
                    .char_limit(sheet::LARGEST)
                    .layouter(&mut lay);
                let out = edit.show(ui);
                let p = ui.painter();
                let seen = ui.clip_rect();
                for (i, row) in out.galley.rows.iter().enumerate() {
                    let y = out.galley_pos.y + row.rect().center().y;
                    if (seen.top() - 20.0..seen.bottom() + 20.0).contains(&y) {
                        p.text(Pos2::new(side.right() - 8.0, y), egui::Align2::RIGHT_CENTER, (i + 1).to_string(), mono(11.0), FAINT());
                    }
                }
                if let Some(line) = go_to {
                    let start: usize = self.text.split_inclusive('\n').take(line.saturating_sub(1)).map(|l| l.chars().count()).sum();
                    let cursor = egui::text::CCursor::new(start);
                    let mut state = out.state;
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(cursor)));
                    state.store(ui.ctx(), id);
                    ui.ctx().memory_mut(|m| m.request_focus(id));
                    ui.scroll_to_rect(out.galley.pos_from_cursor(cursor).translate(out.galley_pos.to_vec2()), Some(Align::Center));
                }
            });
        });
    }
}

fn some_colours(value: &str) -> Option<(f32, Vec<Color32>)> {
    let inner = value.trim().strip_prefix("linear-gradient(")?.strip_suffix(')')?;
    let words = sheet::parts(inner, |c| c == ',');
    let angle = words.first()?.strip_suffix("deg").and_then(|a| a.trim().parse::<f32>().ok());
    let list: Option<Vec<Color32>> = words[usize::from(angle.is_some())..].iter().map(|w| colour::read(w)).collect();
    list.filter(|l| (2..=6).contains(&l.len())).map(|l| (angle.unwrap_or(180.0).rem_euclid(360.0), l))
}

fn coloured(text: &str, sheet: &Sheet) -> egui::text::LayoutJob {
    const HEAD: u8 = 1;
    const NAME: u8 = 2;
    const VALUE: u8 = 3;
    const REMARK: u8 = 4;
    let mut kinds = vec![0u8; text.len()];
    let mut tints: HashMap<usize, Color32> = HashMap::new();
    for rule in sheet.rules.iter().chain(&sheet.faces) {
        kinds[rule.head.clone()].fill(HEAD);
        for set in &rule.sets {
            kinds[set.whole.start..set.at.start].fill(NAME);
            kinds[set.at.clone()].fill(VALUE);
            tints.extend(colour::read(&set.value).map(|c| (set.at.start, c)));
        }
    }
    sheet.quiet.iter().for_each(|q| kinds[q.clone()].fill(REMARK));
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let mut from = 0;
    while from < text.len() {
        let kind = kinds[from];
        let to = kinds[from..].iter().position(|k| *k != kind).map_or(text.len(), |n| from + n);
        let colour = match kind {
            HEAD => PINK(),
            NAME => BLUE(),
            VALUE => TEXT(),
            REMARK => FAINT(),
            _ => DIM(),
        };
        let mut format = egui::TextFormat::simple(mono(12.5), colour);
        if let Some(c) = tints.get(&from).filter(|_| kind == VALUE) {
            format.underline = Stroke::new(2.0, BG0().blend(*c));
        }
        job.append(&text[from..to], 0.0, format);
        from = to;
    }
    job
}

impl App {
    pub(super) fn edit_theme(&mut self, which: Which, side: Side) {
        self.close_theme_editor();
        self.looks.trial = None;
        self.looks.shelf.look();
        let mut editor = match &which {
            Which::File(id) => {
                let Some(f) = self.looks.shelf.seen.find(id).cloned() else { return };
                Editor::new(which, f.path.clone(), f.home(), &f.text)
            }
            Which::Quick => {
                let text = self.looks.shelf.seen.quick.as_ref().map(|q| q.text.to_string()).unwrap_or_default();
                Editor::new(which, shelf::quick_file(), Home::Nowhere, &text)
            }
            _ => return,
        };
        editor.side = side;
        self.looks.editor = Some(Box::new(editor));
    }

    pub(in crate::app) fn close_theme_editor(&mut self) {
        if let Some(mut e) = self.looks.editor.take() {
            e.save();
            self.looks.shelf.look();
            if let Some(why) = e.trouble {
                self.toast(why, RED());
            }
        }
    }

    pub(super) fn theme_editor(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.looks.editor.take() else { return };
        let notes = self.looks.notes.get(&e.which).cloned().unwrap_or_default();
        let on = match &e.which {
            Which::File(id) => self.cfg.own_themes.enabled && self.cfg.own_themes.on.contains(id),
            _ => self.cfg.own_themes.enabled && self.cfg.own_themes.quick,
        };
        let quick = e.which == Which::Quick;
        let title = match e.sheet.about.name.as_str() {
            _ if quick => "QuickCSS".to_string(),
            "" => "Theme builder".into(),
            name if name.chars().count() > 30 => format!("Theme builder · {}…", name.chars().take(29).collect::<String>().trim_end()),
            name => format!("Theme builder · {name}"),
        };
        let screen = ctx.content_rect().shrink2(Vec2::new(0.0, 8.0));
        let size = Vec2::new(452.0, (screen.height() - 150.0).clamp(300.0, 860.0));
        let frame = egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::symmetric(16, 12));
        let (mut open, mut done, mut post, mut turn) = (true, false, false, None);
        egui::Window::new(RichText::new(title).font(font_bold(15.0)))
            .id(egui::Id::unique("theme-editor"))
            .open(&mut open)
            .default_pos(screen.right_top() + Vec2::new(-size.x - 48.0, 36.0))
            .default_size(size)
            .min_width(390.0)
            .min_height(260.0)
            .max_height((screen.height() - 70.0).max(260.0))
            .constrain_to(screen)
            .frame(frame)
            .show(ctx, |ui| {
                theme::segments(ui, |ui| {
                    for (side, name) in SIDES.into_iter().filter(|(s, _)| !(quick && *s == Side::Presets)) {
                        ui.selectable_value(&mut e.side, side, name);
                    }
                });
                if !on {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("It's off. You only see it while this is open.").font(font(12.5)).color(DIM()));
                        if theme::mini_button(ui, "Switch it on").clicked() {
                            turn = Some(e.which.clone());
                        }
                    });
                }
                if e.clash.is_some() {
                    ui.label(RichText::new("Another app changed this file too.").font(font_semi(12.5)).color(PINK()));
                    ui.horizontal(|ui| {
                        if theme::mini_button(ui, "Use the other one").clicked()
                            && let Some(other) = e.clash.take()
                        {
                            e.kind = "file";
                            e.text = other;
                        }
                        if theme::mini_button(ui, "Keep mine").clicked() {
                            e.clash = None;
                            e.changed = Some(Instant::now());
                        }
                    });
                }
                if let Some(why) = &e.trouble {
                    ui.label(RichText::new(why).font(font(12.5)).color(RED()));
                }
                egui::Panel::bottom("theme-editor-foot").resizable(false).frame(egui::Frame::NONE).show(ui, |ui| {
                    ui.add_space(8.0);
                    e.mistakes(ui, &notes);
                    ui.horizontal(|ui| {
                        done = theme::mini_main(ui, "Done", GREEN()).clicked();
                        e.foot(ui);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let r = theme::mini_button(ui, "•••");
                            theme::named(&r, "More for this theme");
                            egui::Popup::menu(&r).show(|ui| e.more(ui));
                            if !quick {
                                let why = self.cant_post_themes();
                                let r = theme::mini_button_if(ui, why.is_none(), "Post it…");
                                post =
                                    r.on_hover_text("Share it in the Community").on_disabled_hover_text(why.unwrap_or_default()).clicked();
                            }
                        });
                    });
                });
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    if e.side == Side::Code {
                        ui.horizontal(|ui| {
                            let r = theme::mini_button(ui, "Insert…");
                            egui::Popup::menu(&r).show(|ui| e.insert(ui));
                            ui.label(RichText::new("Everything you can change is in this list").font(font(12.0)).color(DIM()));
                        });
                        return e.code(ui);
                    }
                    let area = egui::ScrollArea::vertical().id_salt(("theme-side", e.side as u8)).auto_shrink([false, false]);
                    area.show(ui, |ui| {
                        ui.set_max_width(ui.available_width() - 14.0);
                        match e.side {
                            Side::Presets => self.builder_presets(ui, &mut e),
                            Side::Colours => e.colours(ui),
                            Side::Shapes => e.shapes(ui),
                            _ => e.one_part(ui),
                        }
                    });
                });
            });
        if e.text != e.seen {
            ctx.request_repaint();
        }
        self.looks.editor = Some(e);
        match turn {
            Some(Which::File(id)) => self.wear_theme(ctx, &id, true),
            Some(_) => {
                (self.cfg.own_themes.enabled, self.cfg.own_themes.quick) = (true, true);
                self.looks_changed(ctx);
            }
            None => {}
        }
        let shared = self.looks.editor.as_ref().filter(|_| post).and_then(|e| match &e.which {
            Which::File(id) => Some(id.clone()),
            _ => None,
        });
        if done || post || !open {
            self.close_theme_editor();
            self.apply_theme(ctx);
        }
        if let Some(id) = shared {
            self.share_theme(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(name: &str, text: &str) -> (PathBuf, Editor) {
        let dir = std::env::temp_dir().join(format!("mimiclip-editor-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Mine")).unwrap();
        let file = dir.join("Mine/theme.css");
        std::fs::write(&file, text).unwrap();
        let home = Home::Folder(dir.join("Mine"));
        (dir, Editor::new(Which::File("Mine/theme.css".into()), file, home, text))
    }

    #[test]
    fn changes_are_saved_and_can_be_taken_back() {
        let ctx = egui::Context::default();
        let (dir, mut e) = editor("undo", ":root {\n  --accent: red;\n}\n");
        assert!(!e.tick(&ctx));
        e.put("--accent", ROOT, "--accent", "#00ff00");
        assert!(e.tick(&ctx) && !e.tick(&ctx));
        e.put("--accent", ROOT, "--accent", "#0000ff");
        e.tick(&ctx);
        assert_eq!(e.undo.len(), 1, "one drag on a picker is one step");
        e.put("--text", ROOT, "--text", "white");
        e.tick(&ctx);
        e.travel(true);
        e.tick(&ctx);
        assert_eq!((e.sheet.value(ROOT, "--text"), e.sheet.value(ROOT, "--accent")), (None, Some("#0000ff")));
        e.travel(true);
        e.tick(&ctx);
        assert_eq!((e.text.as_str(), e.redo.len()), (e.first.as_str(), 2));
        e.travel(false);
        e.tick(&ctx);
        e.save();
        assert!(std::fs::read_to_string(&e.path).unwrap().contains("#0000ff"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_preset_brings_its_colours_and_leaves_the_rest() {
        let ctx = egui::Context::default();
        let mine = "/**\n * @name Mine\n */\n:root {\n  --background: #000000;\n  --field: #111111;\n  --roundness: 2;\n  --own: 4px;\n}\n\
                    body {\n  background: linear-gradient(red, blue);\n  font-family: \"Georgia\";\n}\n.card {\n  border-radius: 3px;\n}\n";
        let (dir, mut e) = editor("preset", mine);
        let sakura = THEMES.iter().find(|t| t.id == "sakura").unwrap();
        e.take(&Skin::of(sakura));
        assert!(e.tick(&ctx));
        let value = |e: &Editor, who, name| e.sheet.value(who, name).map(str::to_string);
        assert_eq!(value(&e, ROOT, "--background"), Some(colour::write(sakura.pal.bg0)));
        assert_eq!((value(&e, ROOT, "--field"), value(&e, PAGE, "background")), (None, None), "these follow the new colours");
        assert_eq!((value(&e, ROOT, "--roundness").as_deref(), value(&e, ROOT, "--own").as_deref()), (Some("2"), Some("4px")));
        assert_eq!(
            (value(&e, PAGE, "font-family").as_deref(), value(&e, ".card", "border-radius").as_deref()),
            (Some("\"Georgia\""), Some("3px"))
        );
        assert_eq!((e.sheet.about.name.as_str(), &e.sheet.notes[..]), ("Mine", &[][..]));
        assert_eq!(std::mem::take(&mut e.accents), [true, true], "accent colours picked in Settings make room");
        e.travel(true);
        e.tick(&ctx);
        assert_eq!((e.text.as_str(), e.accents), (mine, [false, false]), "one step back brings all of it back");
        e.use_picture_name("sky.png");
        e.tick(&ctx);
        e.take(&Skin::of(sakura));
        e.tick(&ctx);
        assert_eq!(e.ground(), Ground::Picture, "your own picture stays");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn changes_from_other_apps_come_in_but_never_write_over_yours() {
        let ctx = egui::Context::default();
        let (dir, mut e) = editor("clash", "a {}\r\n");
        assert_eq!(e.text, "a {}\n");
        std::fs::write(&e.path, "b {}\r\n").unwrap();
        e.file_changed();
        assert!(e.tick(&ctx) && e.text == "b {}\n" && e.clash.is_none());
        e.text = "mine {}\n".into();
        e.tick(&ctx);
        std::fs::write(&e.path, "theirs {}\r\n").unwrap();
        e.file_changed();
        assert_eq!((e.text.as_str(), e.clash.as_deref()), ("mine {}\n", Some("theirs {}\n")));
        e.save();
        assert_eq!(std::fs::read_to_string(&e.path).unwrap(), "theirs {}\r\n", "it waits for your answer");
        e.clash = None;
        e.save();
        assert_eq!(std::fs::read_to_string(&e.path).unwrap(), "mine {}\r\n");
        e.file_changed();
        assert!(e.clash.is_none() && e.text == "mine {}\n");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pictures_and_fonts_are_copied_into_the_theme() {
        let ctx = egui::Context::default();
        let (dir, mut e) = editor("files", "");
        std::fs::write(dir.join("my sky.PNG"), "sky").unwrap();
        std::fs::write(dir.join("Nice Font.ttf"), "font").unwrap();
        e.use_picture(&dir.join("my sky.PNG"));
        e.tick(&ctx);
        assert_eq!((e.ground(), e.sheet.value(ROOT, "--picture-strength")), (Ground::Picture, Some("35%")));
        assert!(e.text.contains("url(\"my sky.png\")") && dir.join("Mine/my sky.png").is_file());
        e.use_picture(&dir.join("Mine/my sky.png"));
        assert!(!dir.join("Mine/my sky 2.png").exists(), "a picture that's already there isn't copied again");
        e.use_font("h1", &dir.join("Nice Font.ttf"));
        e.tick(&ctx);
        e.use_font(PAGE, &dir.join("Mine/Nice Font.ttf"));
        e.tick(&ctx);
        assert_eq!((e.sheet.faces.len(), e.sheet.value("h1", "font-family")), (1, Some("\"Nice Font\"")));
        assert_eq!(e.sheet.notes, vec![]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_background_stays_until_there_is_a_picture() {
        let ctx = egui::Context::default();
        let (dir, mut e) = editor("ground", "body {\n  background: linear-gradient(red, blue);\n  background-size: 50%;\n}\n");
        e.which = Which::Quick;
        e.change_ground(Ground::Picture);
        assert!(!e.tick(&ctx) && e.trouble.is_some(), "QuickCSS has no folder for pictures");
        e.use_picture_name("sky.png");
        e.tick(&ctx);
        assert_eq!((e.ground(), e.sheet.value(PAGE, "background-size")), (Ground::Picture, None));
        e.change_ground(Ground::Fade);
        e.tick(&ctx);
        assert_eq!(e.ground(), Ground::Fade);
        e.change_ground(Ground::Plain);
        e.tick(&ctx);
        assert_eq!((e.ground(), e.sheet.value(PAGE, "background")), (Ground::Plain, None));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn simple_gradients_can_be_changed_with_pickers() {
        let (angle, list) = some_colours("linear-gradient(45deg, #ff0000, blue)").unwrap();
        assert_eq!((angle, list), (45.0, vec![Color32::from_rgb(255, 0, 0), Color32::from_rgb(0, 0, 255)]));
        assert_eq!(some_colours("linear-gradient(red, blue)").unwrap().0, 180.0);
        for other in ["radial-gradient(red, blue)", "linear-gradient(red 20%, blue)", "linear-gradient(red, blue), url(x.png)", "red"] {
            assert!(some_colours(other).is_none(), "{other}");
        }
    }

    #[test]
    fn code_keeps_every_letter_when_its_coloured() {
        for text in ["", "/* é */ :root { --a: #fff; } h1{color:red}", "{{{", "a{b:c;;;d}", "/* open"] {
            let job = coloured(text, &sheet::read(text));
            assert_eq!(job.text, text);
        }
    }
}
