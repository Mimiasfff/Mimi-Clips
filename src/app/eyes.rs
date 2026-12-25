use super::moments::Rank;
use super::settings::{card, hint};
use super::*;
use crate::config::{Act, data_dir};
use crate::eyes::{self, Eyes, Sighting, Sign};
use crate::speech::Work;
use std::sync::Arc;

const GOES_ON: f64 = 2.5;
const EARLIER: Duration = Duration::from_millis(500);
const LISTED: usize = 6;
const PICTURES: usize = 4;
const FACE: Vec2 = Vec2::new(84.0, 60.0);
const SMALL: f32 = 64.0;
const LONGEST_NAME: usize = 40;

struct Seen {
    id: String,
    at: f64,
    last: f64,
    pictures: Vec<Vec<u8>>,
    shown: Option<TextureHandle>,
}

pub(super) struct EyeState {
    eyes: Arc<Eyes>,
    signs: Vec<Sign>,
    seen: Vec<Seen>,
    times: HashMap<String, usize>,
    listed: Option<String>,
    learning: Option<Work<(Sign, bool)>>,
    faces: HashMap<String, TextureHandle>,
}

enum Deed {
    Keep,
    List,
    Wrong(usize),
    Forget,
}

impl EyeState {
    pub(super) fn new(eyes: Arc<Eyes>) -> EyeState {
        EyeState {
            eyes,
            signs: eyes::load(&data_dir()),
            seen: vec![],
            times: HashMap::new(),
            listed: None,
            learning: None,
            faces: HashMap::new(),
        }
    }

    pub(super) fn is_full(&self) -> bool {
        self.signs.len() >= eyes::MOST
    }

    #[cfg(debug_assertions)]
    pub(super) fn is_known(&self) -> bool {
        !self.signs.is_empty()
    }

    pub(super) fn knows(&self, name: &str, game: &str) -> bool {
        self.signs.iter().any(|s| s.name == name && s.game == game)
    }

    fn face(&mut self, ctx: &egui::Context, i: usize) -> TextureHandle {
        let sign = &self.signs[i];
        self.faces.entry(sign.id.clone()).or_insert_with(|| load_texture(ctx, &format!("sign:{}", sign.id), &sign.face)).clone()
    }
}

pub(super) fn paint_inside(ui: &egui::Ui, picture: &TextureHandle, rect: Rect) {
    ui.painter().rect_filled(rect, theme::corner(R_SM), BG3());
    let size = picture.resolution_vec2();
    let scale = (rect.width() / size.x).min(rect.height() / size.y);
    egui::Image::new(picture).corner_radius(theme::corner(R_SM)).paint_at(ui, Rect::from_center_size(rect.center(), size * scale));
}

fn when(at: f64) -> String {
    let at = jiff::Timestamp::from_second(at as i64).unwrap_or_default();
    at.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M:%S").to_string()
}

impl App {
    pub(super) fn poll_eyes(&mut self) {
        let s = &self.cfg.moments;
        let on = s.enabled && s.signs && self.rec.is_running() && !self.eyes.signs.is_empty();
        let game = if on { self.games.game_now() } else { None };
        let here = |s: &&Sign| on && s.act != Act::Off && (s.game.is_empty() || game.as_ref() == Some(&s.game));
        self.eyes.eyes.look_for(self.eyes.signs.iter().filter(here).map(Sign::wanted).collect());
        for seen in self.eyes.eyes.seen() {
            if on {
                self.sign_seen(seen);
            }
        }
        if self.view != View::Teaching {
            self.teaching = None;
        }
        if let Some(done) = self.eyes.learning.as_ref().and_then(Work::take) {
            self.eyes.learning = None;
            self.sign_learned(done);
        }
    }

    fn sign_seen(&mut self, s: Sighting) {
        let Some(i) = self.eyes.signs.iter().position(|x| x.id == s.id) else { return };
        let ago = Duration::from_secs_f64((crate::webcam::now() - s.at).clamp(0.0, 60.0));
        let at = Instant::now().checked_sub(ago).unwrap_or_else(Instant::now);
        let clips = self.eyes.signs[i].act == Act::Clip;
        let goes_on = self.eyes.seen.iter_mut().rfind(|e| e.id == s.id).filter(|e| s.at - e.last <= GOES_ON);
        if let Some(e) = goes_on {
            e.last = s.at;
            if e.pictures.len() < PICTURES {
                e.pictures.push(s.picture);
            }
            if !clips || !self.moments.is_waiting() {
                return;
            }
        } else {
            log::info("Moments", if clips { "Something to clip is on screen" } else { "Something to mark is on screen" });
            self.add_mark(at.checked_sub(EARLIER).unwrap_or(at));
            *self.eyes.times.entry(s.id.clone()).or_default() += 1;
            let older = self.eyes.seen.iter().filter(|e| e.id == s.id).count();
            if older >= LISTED
                && let Some(first) = self.eyes.seen.iter().position(|e| e.id == s.id)
            {
                self.eyes.seen.remove(first);
            }
            self.eyes.seen.push(Seen { id: s.id, at: s.at, last: s.at, pictures: vec![s.picture], shown: None });
        }
        if clips {
            self.moments.wait_for(at, Rank::Sign(i), &self.eyes.signs[i].name);
        }
    }

    fn sign_learned(&mut self, done: Result<(Sign, bool), String>) {
        match done {
            Ok((mut new, sure)) => {
                let Some(i) = self.eyes.signs.iter().position(|s| s.id == new.id) else {
                    return new.forget(&data_dir());
                };
                let old = &self.eyes.signs[i];
                let changed = (&new.name, new.act) != (&old.name, old.act);
                (new.name, new.act) = (old.name.clone(), old.act);
                self.eyes.signs[i] = new;
                if changed {
                    self.do_with_sign(i, Deed::Keep);
                }
                if sure {
                    self.toast("Got it. It won't fall for that one again.", GREEN());
                } else {
                    self.toast(
                        "That looks just like the real one, so nothing changed. If it isn't, teach it again with a bigger box.",
                        PINK(),
                    );
                }
            }
            Err(e) => self.toast(e, RED()),
        }
    }

    pub(super) fn keep_sign(&mut self, sign: Sign) {
        let name = sign.name.clone();
        self.eyes.signs.push(sign);
        self.toast(format!("MimiClip looks out for “{name}” from now on"), GREEN());
    }

    pub(super) fn signs_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Things on screen", |ui| {
            theme::switch(ui, &mut self.cfg.moments.signs, "Look out for things I've shown MimiClip");
            hint(
                ui,
                "Works in every game. Show MimiClip something that only appears when it matters, like the picture you get for a kill, and it notices every time it's there. It only looks at the recording it makes anyway, about once a second. It never touches the game, and everything it looks at stays on this computer.",
            );
            if !self.cfg.moments.signs {
                return;
            }
            for i in 0..self.eyes.signs.len() {
                ui.add_space(8.0);
                let id = self.eyes.signs[i].id.clone();
                if let Some(deed) = ui.push_id(id, |ui| self.sign_row(ui, i)).inner
                    && self.do_with_sign(i, deed)
                {
                    break;
                }
            }
            ui.add_space(8.0);
            if self.eyes.is_full() {
                hint(ui, "That's as many as MimiClip can look out for. Forget one to make room.");
            } else if theme::mini_main(ui, "Show it something…", BLUE()).clicked() {
                self.pick_what_to_show();
            }
            if self.eyes.signs.len() > 1 {
                hint(ui, "If several show up in one clip, it's named after the one you taught last.");
            }
        });
    }

    fn sign_row(&mut self, ui: &mut egui::Ui, i: usize) -> Option<Deed> {
        let mut deed = None;
        let face = self.eyes.face(ui.ctx(), i);
        let sign = &mut self.eyes.signs[i];
        let listed = self.eyes.listed.as_ref() == Some(&sign.id);
        let times = self.eyes.times.get(&sign.id).copied().unwrap_or_default();
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(FACE, Sense::hover());
            paint_inside(ui, &face, rect);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    let field = egui::TextEdit::singleline(&mut sign.name).char_limit(LONGEST_NAME).desired_width(150.0);
                    let r = ui.add(field);
                    theme::named_field(&r, "What it's called", &sign.name);
                    if r.lost_focus() {
                        deed = Some(Deed::Keep);
                    }
                    for a in Act::ALL {
                        if ui.selectable_value(&mut sign.act, a, a.label()).changed() {
                            deed = Some(Deed::Keep);
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let place = if sign.game.is_empty() { "In every game" } else { &sign.game };
                    let seen = match times {
                        0 => "not seen since MimiClip started".to_string(),
                        1 => "seen once since MimiClip started".to_string(),
                        n => format!("seen {n} times since MimiClip started"),
                    };
                    ui.label(RichText::new(format!("{place} · {seen}")).font(font(12.5)).color(DIM()));
                    if times > 0 && theme::mini_button(ui, if listed { "Hide" } else { "Show" }).clicked() {
                        deed = Some(Deed::List);
                    }
                    if theme::mini_button(ui, "Forget it").clicked() {
                        deed = Some(Deed::Forget);
                    }
                });
            });
        });
        if listed {
            deed = self.sightings(ui, i).or(deed);
        }
        deed
    }

    fn sightings(&mut self, ui: &mut egui::Ui, i: usize) -> Option<Deed> {
        let mut deed = None;
        let (id, size) = (self.eyes.signs[i].id.clone(), self.eyes.signs[i].small_size());
        let learns = self.eyes.learning.is_some();
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (n, seen) in self.eyes.seen.iter_mut().enumerate().filter(|(_, s)| s.id == id) {
                if seen.shown.is_none() && seen.pictures[0].len() == size[0] * size[1] * 3 {
                    let picture = egui::ColorImage::from_rgb(size, &seen.pictures[0]);
                    seen.shown = Some(ui.ctx().load_texture(format!("seen:{id}:{}", seen.at), picture, egui::TextureOptions::LINEAR));
                }
                let time = when(seen.at);
                ui.vertical(|ui| {
                    ui.set_width(SMALL + 8.0);
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(SMALL), Sense::hover());
                    if let Some(t) = &seen.shown {
                        paint_inside(ui, t, rect);
                    }
                    ui.label(RichText::new(&time).font(mono(11.0)).color(DIM()));
                    let wrong = theme::mini_button_if(ui, !learns, "Wrong");
                    theme::named(&wrong, &format!("Wrong at {time}"));
                    if wrong.on_hover_text("MimiClip learns that this wasn't it").clicked() {
                        deed = Some(Deed::Wrong(n));
                    }
                });
            }
        });
        deed
    }

    fn do_with_sign(&mut self, i: usize, deed: Deed) -> bool {
        match deed {
            Deed::Keep => {
                let sign = &mut self.eyes.signs[i];
                sign.name = sign.name.trim().to_string();
                if sign.name.is_empty() {
                    sign.name = "On screen".into();
                }
                if let Err(e) = sign.store(&data_dir()) {
                    self.toast(format!("This couldn't be kept: {e}"), RED());
                }
            }
            Deed::List => {
                let id = &self.eyes.signs[i].id;
                self.eyes.listed = if self.eyes.listed.as_ref() == Some(id) { None } else { Some(id.clone()) };
            }
            Deed::Wrong(n) => {
                let seen = self.eyes.seen.remove(n);
                if let Some(times) = self.eyes.times.get_mut(&seen.id) {
                    *times = times.saturating_sub(1);
                }
                let mut sign = self.eyes.signs[i].clone();
                self.eyes.learning = Some(Work::start(&self.ctx, move |_, _| {
                    let sure = sign.was_wrong(&seen.pictures);
                    sign.store(&data_dir()).map_err(|e| format!("This couldn't be kept: {e}"))?;
                    Ok((sign, sure))
                }));
            }
            Deed::Forget => {
                let sign = self.eyes.signs.remove(i);
                sign.forget(&data_dir());
                self.eyes.faces.remove(&sign.id);
                self.eyes.times.remove(&sign.id);
                self.eyes.seen.retain(|s| s.id != sign.id);
                return true;
            }
        }
        false
    }

    #[cfg(any(all(test, windows), debug_assertions))]
    pub(super) fn pretend_to_see(&mut self, i: usize, at: f64, right: bool) {
        self.eyes.eyes.pretend(&self.eyes.signs[i], at, right);
    }
}

#[cfg(all(test, windows))]
impl EyeState {
    pub fn signs(&self) -> &[Sign] {
        &self.signs
    }

    pub fn looks_for(&self) -> usize {
        self.eyes.looks_for()
    }
}

#[cfg(debug_assertions)]
impl App {
    pub(super) fn dev_signs(&mut self) {
        let mut twin = self.eyes.signs[0].clone();
        (twin.id, twin.name, twin.act) = ("2".into(), "Ace".into(), Act::Mark);
        self.eyes.signs.push(twin);
        self.eyes.signs[0].act = Act::Mark;
        self.rec.pretend(true);
        self.games.pretend(Some(&self.eyes.signs[0].game.clone()));
        let now = crate::webcam::now();
        [150.0, 95.0, 31.0].iter().for_each(|ago| self.pretend_to_see(0, now - ago, true));
        self.pretend_to_see(0, now - 8.0, false);
        self.eyes.listed = Some(self.eyes.signs[0].id.clone());
    }
}
