use super::eyes::paint_inside;
use super::mix::{panels, screen, show_frame};
use super::*;
use crate::config::{Act, data_dir};
use crate::editor::{area_rect, paint_frame, progress_bar, resize_handle};
use crate::effects::{Area, MIN_AREA};
use crate::eyes::Sign;
use crate::eyes::learn::{LONGEST, Lesson, Pictures, Place, fits_with};
use crate::media::{FrameWorker, RgbaFrame};
use crate::mix::Film;
use crate::speech::Work;
use std::ops::Range;
use std::sync::Arc;

const BELOW: f32 = 120.0;
const KEYS_WIDE: f32 = 290.0;
const LAST: f64 = 10.0;
const MOST_WIDE: u32 = 1920;
const MOST_FILMS: usize = 40;
const SURE: usize = 18;
const UNSURE: usize = 6;
const TILE: Vec2 = Vec2::new(148.0, 96.0);
const STILL: u32 = 296;
const LONGEST_NAME: usize = 40;

#[derive(Clone, Copy)]
enum Drag {
    New(Pos2),
    Size(Pos2),
    Move(Vec2),
}

struct Tile {
    place: Place,
    yes: bool,
    picture: Option<TextureHandle>,
}

struct Check {
    pictures: Arc<Pictures>,
    lesson: Arc<Lesson>,
    tiles: Vec<Tile>,
    told: Vec<(Range<usize>, bool)>,
    stills: Receiver<(usize, RgbaFrame)>,
    flipped: bool,
}

type Found = (Arc<Pictures>, Lesson);

enum Step {
    Show,
    Looking(Work<Found>),
    Check(Box<Check>),
    Again(Box<Check>, Work<Lesson>),
    Keeping(Box<Check>, Work<Sign>),
}

pub(super) struct Teaching {
    clip: Clip,
    film: Film,
    marks: Vec<f64>,
    at: f64,
    asked: Option<f64>,
    worker: FrameWorker,
    picture: Option<TextureHandle>,
    area: Option<Area>,
    drag: Option<Drag>,
    step: Step,
    trouble: Option<String>,
    kept: Option<Sign>,
    name: String,
    game: String,
    act: Act,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Press {
    Leave,
    Look,
    Stop,
    Back,
    Again,
    Save,
}

fn between(a: Vec2, b: Vec2) -> Area {
    let (min, max) = (a.min(b), a.max(b));
    Area { x: min.x, y: min.y, w: (max.x - min.x).max(MIN_AREA), h: (max.y - min.y).max(MIN_AREA) }.fitted()
}

fn starts_at(clip: &Clip) -> f64 {
    let secs = clip.duration();
    match clip.meta.marks.last() {
        Some(m) if *m < secs => secs - m,
        _ => (secs - LAST).max(0.0),
    }
}

impl Check {
    fn new(pictures: Arc<Pictures>, lesson: Lesson, told: Vec<(Range<usize>, bool)>, ctx: &egui::Context) -> Check {
        let (found, mut unsure): (Vec<&Place>, Vec<&Place>) = lesson.places.iter().partition(|p| p.sure > 0.0);
        unsure.truncate(UNSURE);
        let shown = found.iter().skip(found.len().saturating_sub(SURE)).chain(&unsure);
        let answer = |p: &Place| {
            let before = told.iter().rev().find(|(shots, _)| shots.start < p.shots.end && p.shots.start < shots.end);
            before.map_or(p.sure > 0.0, |(_, yes)| *yes)
        };
        let tiles: Vec<Tile> = shown.map(|p| Tile { yes: answer(p), place: (*p).clone(), picture: None }).collect();
        let stills = pictures.stills(tiles.iter().map(|t| t.place.best).collect(), STILL, ctx);
        Check { pictures, lesson: Arc::new(lesson), tiles, told, stills, flipped: false }
    }

    fn found(&self) -> (usize, usize) {
        let found = self.lesson.places.iter().filter(|p| p.sure > 0.0);
        let mut films: Vec<usize> = found.clone().map(|p| self.pictures.shots[p.best].film).collect();
        films.dedup();
        films.sort_unstable();
        films.dedup();
        (found.count(), films.len())
    }

    fn answers(&self) -> Vec<(Range<usize>, bool)> {
        let now = self.tiles.iter().map(|t| (t.place.shots.clone(), t.yes));
        let fresh = |old: &&(Range<usize>, bool)| !self.tiles.iter().any(|t| t.place.shots == old.0);
        self.told.iter().filter(fresh).cloned().chain(now).collect()
    }

    fn take_stills(&mut self, ctx: &egui::Context) {
        for (shot, frame) in self.stills.try_iter() {
            for tile in self.tiles.iter_mut().filter(|t| t.place.best == shot) {
                show_frame(ctx, &mut tile.picture, &format!("found:{shot}"), frame.clone());
            }
        }
    }
}

impl Teaching {
    fn new(clip: Clip, film: Film, name: String, ctx: &egui::Context) -> Teaching {
        let secs = film.secs();
        Teaching {
            marks: clip.meta.marks.iter().map(|m| secs - m).filter(|t| (0.0..=secs).contains(t)).collect(),
            at: starts_at(&clip),
            asked: None,
            worker: FrameWorker::new(ctx.clone()),
            picture: None,
            area: None,
            drag: None,
            step: Step::Show,
            trouble: None,
            kept: None,
            name,
            game: clip.meta.game.clone(),
            act: Act::Clip,
            clip,
            film,
        }
    }

    fn is_checking(&self) -> bool {
        matches!(self.step, Step::Check(_) | Step::Again(..) | Step::Keeping(..))
    }

    fn advance(&mut self, ctx: &egui::Context) {
        self.step = match std::mem::replace(&mut self.step, Step::Show) {
            Step::Looking(work) => match work.take() {
                Some(Ok((pictures, lesson))) => Step::Check(Box::new(Check::new(pictures, lesson, vec![], ctx))),
                Some(Err(why)) => {
                    self.trouble = Some(why);
                    Step::Show
                }
                None => Step::Looking(work),
            },
            Step::Again(check, work) => match work.take() {
                Some(Ok(lesson)) => Step::Check(Box::new(Check::new(check.pictures.clone(), lesson, check.answers(), ctx))),
                Some(Err(_)) => Step::Check(check),
                None => Step::Again(check, work),
            },
            Step::Keeping(check, work) => match work.take() {
                Some(Ok(sign)) => {
                    self.kept = Some(sign);
                    Step::Check(check)
                }
                Some(Err(why)) => {
                    self.trouble = Some(why);
                    Step::Check(check)
                }
                None => Step::Keeping(check, work),
            },
            other => other,
        };
    }

    fn look(&mut self, films: Vec<Film>, ctx: &egui::Context) {
        let (at, area) = (self.at, self.area.unwrap_or(Area::FULL));
        self.trouble = None;
        self.step = Step::Looking(Work::start(ctx, move |stop, tell| {
            let pictures = Pictures::read(films, at, area, stop, tell)?;
            let lesson = pictures.learn(None);
            Ok((Arc::new(pictures), lesson))
        }));
    }

    fn look_again(&mut self, ctx: &egui::Context) {
        self.step = match std::mem::replace(&mut self.step, Step::Show) {
            Step::Check(check) => {
                let (pictures, lesson, answers) = (check.pictures.clone(), check.lesson.clone(), check.answers());
                Step::Again(check, Work::start(ctx, move |_, _| Ok(pictures.learn(Some((&lesson, &answers))))))
            }
            other => other,
        };
    }

    fn keep(&mut self, ctx: &egui::Context) {
        self.trouble = None;
        self.step = match std::mem::replace(&mut self.step, Step::Show) {
            Step::Check(check) => {
                let (pictures, lesson, answers) = (check.pictures.clone(), check.lesson.clone(), check.answers());
                let (name, game, act) = (self.name.trim().to_string(), self.game.clone(), self.act);
                let work = Work::start(ctx, move |_, _| {
                    let sign = pictures.sign(&pictures.learn(Some((&lesson, &answers))), name, game, act);
                    sign.store(&data_dir()).map_err(|e| format!("This couldn't be kept: {e}"))?;
                    Ok(sign)
                });
                Step::Keeping(check, work)
            }
            other => other,
        };
    }

    fn move_to(&mut self, at: f64) {
        let last = 1.0 / self.film.probe.fps.max(1.0);
        self.at = at.clamp(0.0, (self.film.secs() - last).max(0.0));
    }

    fn frame(&mut self, ctx: &egui::Context) {
        if self.asked != Some(self.at) {
            self.asked = Some(self.at);
            let width = self.film.probe.width.clamp(2, MOST_WIDE);
            self.worker.ask(self.at, crate::media::still_at(&self.film.path, self.at, width, &self.film.probe));
        }
        let ready = self.worker.result.hold().take();
        if let Some((_, f)) = ready {
            show_frame(ctx, &mut self.picture, "teaching", f);
        }
    }

    fn drag_box(&mut self, ui: &egui::Ui, rect: Rect) {
        let resp = ui.interact(rect, ui.scope_id().with("teach-box"), Sense::click_and_drag());
        theme::named(&resp, "The picture");
        let part = |p: Pos2| ((p - rect.min) / rect.size()).clamp(Vec2::ZERO, Vec2::splat(1.0));
        let shown = self.area.map(|a| area_rect(a, rect));
        let grips = |at: Pos2| match shown {
            Some(r) if resize_handle(r).contains(at) => Drag::Size(r.min),
            Some(r) if r.contains(at) => Drag::Move(at - r.min),
            _ => Drag::New(at),
        };
        if resp.drag_started()
            && let Some(at) = ui.input(|i| i.pointer.press_origin())
        {
            self.drag = Some(grips(at));
        }
        if let (Some(drag), Some(at)) = (self.drag, resp.interact_pointer_pos()) {
            self.area = match drag {
                Drag::New(from) | Drag::Size(from) => Some(between(part(from), part(at))),
                Drag::Move(grip) => self.area.map(|a| {
                    let to = part(at - grip);
                    Area { x: to.x, y: to.y, ..a }.fitted()
                }),
            };
        }
        if resp.drag_stopped() {
            self.drag = None;
        }
        if let Some(at) = resp.hover_pos().filter(|_| self.drag.is_none()) {
            ui.ctx().set_cursor_icon(match grips(at) {
                Drag::Move(_) => egui::CursorIcon::Grab,
                Drag::Size(_) => egui::CursorIcon::ResizeNwSe,
                Drag::New(_) => egui::CursorIcon::Crosshair,
            });
        }
    }
}

fn small(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(font(12.5)).color(DIM()));
}

fn step_line(ui: &mut egui::Ui, n: u32, title: &str, text: &str) {
    ui.label(RichText::new(format!("{n}. {title}")).font(font_semi(14.5)).color(WHITE()));
    small(ui, text);
    ui.add_space(8.0);
}

impl Teaching {
    fn show_page(&mut self, ui: &mut egui::Ui) -> Option<Press> {
        let ctx = ui.ctx().clone();
        self.frame(&ctx);
        let looks = matches!(self.step, Step::Looking(_));
        let mut press = None;
        let this = &*self;
        panels(ui, "teach", |ui| press = this.look_button(ui), |ui| this.explain(ui));
        let probe = &self.film.probe;
        let (rect, _) = screen(ui, (probe.width, probe.height), BELOW);
        if let Some(t) = &self.picture {
            egui::Image::new(t).paint_at(ui, rect);
        }
        if !looks {
            self.drag_box(ui, rect);
        }
        if let Some(a) = self.area {
            paint_frame(ui.painter(), area_rect(a, rect), rect, true, PINK());
        }
        ui.add_space(8.0);
        ui.add_enabled_ui(!looks, |ui| self.timeline(ui));
        press
    }

    fn timeline(&mut self, ui: &mut egui::Ui) {
        let (frame, end) = (1.0 / self.film.probe.fps.max(1.0), self.film.secs());
        let mut to = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} / {}", media::clock(self.at), media::clock(end))).font(mono(12.0)));
            let mut t = self.at;
            let wide = (ui.available_width() - 8.0).max(80.0);
            if rail(ui, &mut t, end, &self.marks, wide).changed() {
                to = Some(t);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (text, step) in [("−1 s", -1.0), ("‹ Picture", -frame), ("Picture ›", frame), ("+1 s", 1.0)] {
                if theme::ghost_button(ui, text).clicked() {
                    to = Some(self.at + step);
                }
            }
            if ui.available_size_before_wrap().x < KEYS_WIDE {
                ui.end_row();
            }
            small(ui, "Or use ← and →, with Shift for a whole second");
        });
        if !ui.ctx().egui_wants_keyboard_input() {
            let way = |k: egui::Key| ui.input(|i| i.key_pressed(k).then_some(if i.modifiers.shift { 1.0 } else { frame }));
            let keys = way(egui::Key::ArrowLeft).map(|s| -s).or(way(egui::Key::ArrowRight));
            to = keys.map(|s| self.at + s).or(to);
        }
        if let Some(to) = to {
            self.move_to(to);
        }
    }

    fn explain(&self, ui: &mut egui::Ui) {
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            step_line(ui, 1, "Find it", "Move to a moment where it's on screen, like the picture you get for a kill.");
            step_line(
                ui,
                2,
                "Draw a box around it",
                "Drag across the picture. Leave a little room at the edges, more if it moves or shakes. Pick something that only shows up when it matters.",
            );
            step_line(
                ui,
                3,
                "Let MimiClip look for it",
                "It goes through your clips of this game and shows you where it found the same thing.",
            );
        });
        ui.add_space(10.0);
        let (Some(a), Some(t)) = (self.area, &self.picture) else { return };
        let size = Vec2::new(a.w * self.film.probe.width as f32, a.h * self.film.probe.height as f32);
        let scale = (ui.available_width() / size.x).min(200.0 / size.y);
        let (room, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), size.y * scale), Sense::hover());
        let uv = Rect::from_min_size(Pos2::new(a.x, a.y), Vec2::new(a.w, a.h));
        ui.painter().image(t.id(), Rect::from_center_size(room.center(), size * scale), uv, Color32::WHITE);
    }

    fn look_button(&self, ui: &mut egui::Ui) -> Option<Press> {
        if let Step::Looking(work) = &self.step {
            return waiting(ui, work.now());
        }
        if let Some(why) = &self.trouble {
            ui.label(RichText::new(why).color(PINK()));
            ui.add_space(6.0);
        }
        let main = theme::wide_button(ui, "Look for it", GREEN(), self.area.is_some());
        main.on_disabled_hover_text("Draw a box around it first").clicked().then_some(Press::Look)
    }
}

fn waiting(ui: &mut egui::Ui, (says, part): (String, f32)) -> Option<Press> {
    let mut press = None;
    ui.horizontal(|ui| {
        small(ui, &says);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            press = theme::mini_button(ui, "Stop").clicked().then_some(Press::Stop);
        });
    });
    progress_bar(ui, part);
    press
}

fn paint_answer(p: &egui::Painter, c: Pos2, yes: bool, colour: Color32) {
    let at = |x: f32, y: f32| c + Vec2::new(x, y);
    let lines = match yes {
        true => [[at(-4.0, 0.5), at(-1.0, 3.5)], [at(-1.0, 3.5), at(4.5, -3.5)]],
        false => [[at(-3.5, -3.5), at(3.5, 3.5)], [at(-3.5, 3.5), at(3.5, -3.5)]],
    };
    p.circle_filled(c, 10.0, colour);
    lines.into_iter().for_each(|l| _ = p.line_segment(l, Stroke::new(2.0, BG0())));
}

fn found_tile(ui: &mut egui::Ui, tile: &mut Tile, below: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(TILE + Vec2::new(0.0, 20.0), Sense::click());
    let picture = Rect::from_min_size(rect.min, TILE);
    match &tile.picture {
        Some(t) => paint_inside(ui, t, picture),
        None => _ = ui.painter().rect_filled(picture, theme::corner(R_SM), BG3()),
    }
    let colour = if tile.yes { GREEN() } else { RED() };
    if !tile.yes {
        ui.painter().rect_filled(picture, theme::corner(R_SM), Color32::from_black_alpha(130));
    }
    theme::stroke_rect(ui.painter(), picture, R_SM, Stroke::new(2.0, colour));
    paint_answer(ui.painter(), picture.right_top() + Vec2::new(-15.0, 15.0), tile.yes, colour);
    let at = rect.left_bottom() + Vec2::new(2.0, -9.0);
    theme::one_line(ui.painter(), at, below, font(11.5), DIM(), TILE.x - 4.0);
    let about = if tile.yes { "This is it. Click if it isn't." } else { "This isn't it. Click if it is." };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, tile.yes, below));
    let clicked = resp.on_hover_text(about).on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
    if clicked {
        tile.yes = !tile.yes;
    }
    clicked
}

impl App {
    pub(super) fn teach_from(&mut self, clip: Clip, film: Film) {
        let name = if self.eyes.knows("Kill", &clip.meta.game) { "" } else { "Kill" };
        self.teaching = Some(Teaching::new(clip, film, name.into(), &self.ctx));
        self.view = View::Teaching;
    }

    fn films_like(&self, clip: &Clip, film: &Film) -> Vec<Film> {
        let same = |c: &&Clip| c.is_film() && c.path != clip.path && c.game() == clip.game();
        let mut all: Vec<&Clip> = self.lib.clips.iter().filter(same).collect();
        all.sort_by_key(|c| std::cmp::Reverse(c.modified));
        let films = all.into_iter().filter_map(|c| Some(Film { path: c.path.clone(), probe: c.meta.probe.clone()? }));
        let (mut left, mut out) = (LONGEST - film.secs(), vec![film.clone()]);
        for f in films.filter(|f| fits_with(f, film)).take(MOST_FILMS) {
            if left > 0.0 {
                left -= f.secs();
                out.push(f);
            }
        }
        out
    }

    pub(super) fn teach_view(&mut self, ui: &mut egui::Ui) {
        let Some(mut t) = self.teaching.take() else {
            self.view = View::Settings;
            return;
        };
        t.advance(ui.ctx());
        let mut press = None;
        ui.horizontal(|ui| {
            if theme::ghost_button(ui, "‹  Settings").clicked() {
                press = Some(Press::Leave);
            }
            ui.add_space(6.0);
            let title = if t.is_checking() { "Is this right?" } else { "What should MimiClip look out for?" };
            ui.label(RichText::new(title).font(font_bold(20.0)).color(WHITE()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(t.clip.title()).font(mono(12.0)).color(DIM()));
            });
        });
        ui.add_space(12.0);
        press = if t.is_checking() { self.check_page(ui, &mut t) } else { t.show_page(ui) }.or(press);
        match press {
            Some(Press::Look) => t.look(self.films_like(&t.clip, &t.film), &self.ctx),
            Some(Press::Save) => t.keep(&self.ctx),
            Some(Press::Again) => t.look_again(&self.ctx),
            Some(Press::Stop | Press::Back) => t.step = Step::Show,
            Some(Press::Leave) | None => {}
        }
        match t.kept.take() {
            Some(sign) => {
                self.keep_sign(sign);
                self.open_setting(&ui.ctx().clone(), SettingsPage::Moments, "Things on screen");
            }
            None if press == Some(Press::Leave) => {
                self.open_setting(&ui.ctx().clone(), SettingsPage::Moments, "Things on screen");
            }
            None => self.teaching = Some(t),
        }
    }

    fn check_page(&mut self, ui: &mut egui::Ui, t: &mut Teaching) -> Option<Press> {
        let ctx = ui.ctx().clone();
        let mut games: Vec<String> = self.lib.games(false).into_iter().map(|(g, _)| g).filter(|g| g != "Unsorted").collect();
        games.sort();
        let Teaching { step, name, game, act, trouble, .. } = t;
        let (check, busy) = match step {
            Step::Check(c) => (c, None),
            Step::Again(c, work) => (c, Some(work.now())),
            Step::Keeping(c, work) => (c, Some(work.now())),
            Step::Show | Step::Looking(_) => return None,
        };
        check.take_stills(&ctx);
        let unnamed = name.trim().is_empty();
        let mut press = None;
        let foot = |ui: &mut egui::Ui| {
            if let Some(why) = trouble {
                ui.label(RichText::new(&*why).color(PINK()));
                ui.add_space(6.0);
            }
            if busy.is_some() {
                ui.vertical_centered(|ui| ui.spinner());
                return;
            }
            let any = check.tiles.iter().any(|t| t.yes);
            if check.flipped {
                let again = theme::wide_ghost(ui, "Look again with your answers");
                press = again.on_hover_text("Shows you what it finds after learning from them").clicked().then_some(Press::Again);
                ui.add_space(6.0);
            }
            let why_not = match any {
                _ if unnamed => Some("Give it a name first"),
                false => Some("Nothing is ticked. Go back and draw another box."),
                true => None,
            };
            let save = theme::wide_button(ui, "Save", GREEN(), why_not.is_none());
            if save.on_disabled_hover_text(why_not.unwrap_or_default()).clicked() {
                press = Some(Press::Save);
            }
        };
        let mut back = false;
        let cards = |ui: &mut egui::Ui| {
            theme::card(ui, |ui| {
                ui.set_width(ui.available_width());
                let label = ui.label("What is it called?");
                let field = egui::TextEdit::singleline(name).hint_text("Kill").char_limit(LONGEST_NAME).desired_width(f32::INFINITY);
                ui.add(field).labelled_by(label.id);
                small(ui, "Clips are named after it.");
                ui.add_space(8.0);
                ui.label("Look out for it");
                let shown = if game.is_empty() { "In every game".to_string() } else { format!("In {game}") };
                egui::ComboBox::from_id_salt("teach-game").width(ui.available_width() - 8.0).selected_text(shown).show_ui(ui, |ui| {
                    ui.selectable_value(game, String::new(), "In every game");
                    for g in &games {
                        ui.selectable_value(game, g.clone(), format!("In {g}"));
                    }
                });
                ui.add_space(8.0);
                ui.label("When it's there");
                ui.horizontal(|ui| {
                    for a in [Act::Mark, Act::Clip] {
                        ui.selectable_value(act, a, a.label());
                    }
                });
            });
            ui.add_space(8.0);
            back = theme::wide_ghost(ui, "Back to the picture").clicked();
        };
        panels(ui, "teach-check", foot, cards);
        let (n, films) = check.found();
        let places = check.pictures.films.len();
        let head = match (n, films) {
            (0, _) if check.tiles.is_empty() => "MimiClip couldn't find it again. Go back and try another box.".to_string(),
            (0, _) => "MimiClip isn't sure yet.".to_string(),
            (1, _) => format!("Found once in {}.", community::some(places, "clip", "clips")),
            _ => format!("Found {n} times in {films} of {}.", community::some(places, "clip", "clips")),
        };
        ui.label(RichText::new(head).font(font_semi(15.0)).color(WHITE()));
        let shown = check.tiles.iter().filter(|t| t.place.sure > 0.0).count();
        small(
            ui,
            match () {
                _ if n > shown => "These are the ones it's least sure about. Click the ones that are wrong. Your answers make it better.",
                _ if n > 1 => "Click the ones that are wrong. Your answers make it better.",
                _ if n == 1 => "It gets better with more clips. If it misses some later, teach it again.",
                _ if check.tiles.is_empty() => "It helps to pick something with clear shapes, and to leave a little room around it.",
                _ => "Click the ones below that show it. Your answers make it better.",
            },
        );
        ui.add_space(8.0);
        ui.add_enabled_ui(busy.is_none(), |ui| {
            egui::ScrollArea::vertical().id_salt("teach-found").auto_shrink(false).show(ui, |ui| {
                let Check { tiles, pictures, flipped, .. } = &mut **check;
                let below = |p: &Place| {
                    let shot = &pictures.shots[p.best];
                    let path = &pictures.films[shot.film].path;
                    let title = self.lib.clips.iter().find(|c| c.path == *path).map(Clip::title).unwrap_or_default();
                    format!("{} · {title}", media::clock(shot.at))
                };
                for sure in [true, false] {
                    if !sure && tiles.iter().any(|t| t.place.sure <= 0.0) {
                        ui.add_space(10.0);
                        ui.label(RichText::new("Not sure about these").font(font_semi(15.0)).color(WHITE()));
                        small(ui, "They only count if you click them.");
                        ui.add_space(8.0);
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(12.0);
                        for tile in tiles.iter_mut().filter(|t| (t.place.sure > 0.0) == sure) {
                            let text = below(&tile.place);
                            *flipped |= found_tile(ui, tile, &text);
                        }
                    });
                }
            });
        });
        press.or(back.then_some(Press::Back))
    }
}

#[cfg(debug_assertions)]
impl App {
    pub(super) fn dev_teach(&mut self, how: &[&str]) -> bool {
        let n: Vec<f32> = how.iter().skip(1).filter_map(|v| v.parse().ok()).collect();
        let (Some(what), &[at, x, y, w, h]) = (how.first(), &n[..]) else { return true };
        self.cfg.moments.enabled = true;
        let Some(t) = &mut self.teaching else {
            if self.eyes.is_known() {
                self.dev_signs();
                return true;
            }
            let first = self.lib.clips.iter().find(|c| c.is_film() && c.meta.probe.is_some()).cloned();
            let Some(clip) = first.filter(|_| self.lib.clips.iter().all(|c| c.meta.probe.is_some())) else { return false };
            let probe = clip.meta.probe.clone().unwrap_or_default();
            self.teach_from(clip.clone(), Film { path: clip.path, probe });
            return false;
        };
        match &t.step {
            Step::Show if t.area.is_none() => {
                t.area = Some(Area { x, y, w, h }.fitted());
                t.move_to(at.into());
                return *what == "show";
            }
            Step::Show if t.trouble.is_none() => {
                let (clip, film) = (t.clip.clone(), t.film.clone());
                let films = self.films_like(&clip, &film);
                let ctx = self.ctx.clone();
                self.teaching.iter_mut().for_each(|t| t.look(films.clone(), &ctx));
                return *what == "look";
            }
            Step::Check(_) if *what == "check" => return true,
            Step::Check(_) => t.keep(&self.ctx.clone()),
            _ => {}
        }
        false
    }
}

#[cfg(all(test, windows))]
impl Teaching {
    pub fn now(&self) -> (f64, Option<Area>) {
        (self.at, self.area)
    }
}
