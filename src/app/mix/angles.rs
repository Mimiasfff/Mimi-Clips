use super::*;
use crate::config::Corner;
use crate::mix::angles::{Angle, AngleLook, Angles, Layout as Put, MOST, tag};
use crate::mix::hear::{self, Match};
use crate::mix::preview::{Cue, Sheet};
use crate::mix::shown_part;

const ROW: f32 = 26.0;
const NAMES: f32 = 104.0;
const NEAR: f64 = 0.15;
const EVERY: f64 = 5.0;

enum Place {
    Own,
    Listening(Work<Option<Match>>),
    Sure,
    Unsure,
    Unheard,
    Silent,
    ByHand,
}

impl Place {
    fn says(&self) -> (&'static str, Color32) {
        match self {
            Place::Own => ("The video gets this clip's length", DIM()),
            Place::Listening(_) => ("Listening for the same sounds in both…", DIM()),
            Place::Sure => ("Lined up by its sound", GREEN()),
            Place::Unsure => ("Probably lined up. Move it if it's off.", PINK()),
            Place::Unheard => ("Couldn't hear the same sounds in both. Move it until it fits.", PINK()),
            Place::Silent => ("There's no sound to go by. Move it until it fits.", PINK()),
            Place::ByHand => ("Moved by hand", DIM()),
        }
    }
}

pub(in crate::app) struct Page {
    pub clip: Clip,
    pub(super) made: Made,
    angles: Angles,
    places: Vec<Place>,
    title: String,
    at: f64,
    player: Option<Player>,
    deck: Deck<Cue>,
    picture: Option<TextureHandle>,
    cut: Option<usize>,
}

enum Deed {
    Drop(usize),
    First(usize),
    Main(usize),
    Listen(usize),
    Shift(usize, f64),
    Shifted,
}

fn colour(i: usize) -> Color32 {
    match i {
        0 => BLUE(),
        1 => PINK(),
        2 => GREEN(),
        _ => BLUE().lerp_to_gamma(PINK(), 0.5),
    }
}

impl Page {
    pub fn new(clip: Clip, film: Film, name: String, look: AngleLook, ctx: &egui::Context) -> Page {
        Page {
            title: format!("{} (all angles)", clip.title()),
            clip,
            made: Made::default(),
            angles: Angles { all: vec![Angle { film, name, ahead: 0.0, volume: 1.0 }], look, main: 0, cuts: vec![] },
            places: vec![Place::Own],
            at: 0.0,
            player: None,
            deck: Deck::new(ctx),
            picture: None,
            cut: None,
        }
    }

    pub fn is_alone(&self) -> bool {
        self.angles.all.len() < 2
    }

    pub fn room(&self) -> usize {
        MOST - self.angles.all.len()
    }

    pub fn files(&self) -> Vec<PathBuf> {
        self.angles.all.iter().map(|a| a.film.path.clone()).collect()
    }

    pub fn made_at(&self) -> i64 {
        jiff::Timestamp::try_from(self.clip.modified).map_or(0, |t| t.as_second())
    }

    pub fn add(&mut self, film: Film, name: String, ctx: &egui::Context) {
        if self.room() == 0 {
            return;
        }
        let ahead = film.secs() - self.angles.secs();
        let volume = if self.angles.look.follow { 1.0 } else { 0.0 };
        self.angles.all.push(Angle { film, name, ahead, volume });
        self.places.push(Place::Silent);
        self.listen(self.places.len() - 1, ctx);
        self.moved();
    }

    fn listen(&mut self, i: usize, ctx: &egui::Context) {
        let (main, other) = (self.angles.all[0].film.clone(), self.angles.all[i].film.clone());
        let guess = other.secs() - main.secs();
        self.places[i] = if main.probe.audio_streams == 0 || other.probe.audio_streams == 0 {
            Place::Silent
        } else {
            Place::Listening(Work::start(ctx, move |_, _| Ok(hear::line_up(&main, &other, guess))))
        };
    }

    fn name(&self, i: usize) -> String {
        let typed = self.angles.all[i].name.trim();
        if typed.is_empty() || hide::on() { format!("Angle {}", i + 1) } else { typed.to_string() }
    }

    fn has_names(&self) -> bool {
        self.angles.all.iter().any(|a| !a.name.trim().is_empty())
    }

    pub fn stop(&mut self) {
        self.player = None;
        self.deck.leave();
    }

    fn moved(&mut self) {
        if self.player.is_some() {
            self.play();
        }
    }

    fn cue(&self) -> Cue {
        Cue::of(&self.angles, if self.at >= self.angles.secs() - 0.1 { 0.0 } else { self.at })
    }

    fn play(&mut self) {
        self.player = None;
        self.player = Some(self.deck.play(&self.cue(), Cue::start));
    }

    fn seek(&mut self, t: f64) {
        self.at = t.clamp(0.0, self.angles.secs());
        if self.player.is_some() {
            self.play();
        }
    }

    fn toggle(&mut self) {
        if self.player.is_some() { self.player = None } else { self.play() }
    }

    fn pick(&mut self, i: usize) {
        if i >= self.angles.all.len() {
        } else if self.angles.look.layout == Put::Switch {
            self.angles.show_from(self.at, i);
        } else {
            self.angles.main = i;
        }
    }

    fn update(&mut self, ctx: &egui::Context) {
        for i in 1..self.places.len() {
            let Place::Listening(work) = &self.places[i] else { continue };
            let Some(done) = work.take() else { continue };
            self.places[i] = match done {
                Ok(Some(m)) => {
                    self.angles.all[i].ahead = m.ahead;
                    if m.sure { Place::Sure } else { Place::Unsure }
                }
                _ => Place::Unheard,
            };
            self.moved();
        }
        if let Some(p) = &self.player {
            p.set_volumes(&self.angles.gains(self.at));
            if let Some((t, f)) = p.take_frame() {
                self.at = t;
                show_frame(ctx, &mut self.picture, "angles", f);
            }
            ctx.request_repaint_after(p.next_change());
            if p.is_finished() {
                (self.player, self.at) = (None, self.angles.secs());
            }
            return;
        }
        let (cue, still) = (self.cue(), Sheet::of(&self.angles).still(&self.angles, self.at));
        if let Some((_, f)) = self.deck.rest(self.at, Some(cue), Cue::start, still) {
            show_frame(ctx, &mut self.picture, "angles", f);
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let (space, to) = keys(ctx, self.at, self.angles.secs());
        if space {
            self.toggle();
        }
        if let Some(t) = to {
            self.seek(t);
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        for (i, key) in [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4].into_iter().enumerate() {
            if ctx.input(|x| x.key_pressed(key)) {
                self.pick(i);
            }
        }
    }

    fn preview(&mut self, ui: &mut egui::Ui, below: f32) {
        let (frame, resp) = screen(ui, self.angles.size(), below);
        let (p, sheet) = (ui.painter().with_clip_rect(frame.intersect(ui.clip_rect())), Sheet::of(&self.angles));
        let look = &self.angles.look;
        let shown = (look.layout == Put::Switch).then(|| self.angles.turn_at(self.at));
        let picture = self.picture.as_ref().filter(|t| t.resolution() == <[usize; 2]>::from(sheet.size()));
        let mut spots = vec![];
        for (n, (i, spot)) in self.angles.places().into_iter().enumerate().filter(|(_, s)| shown.is_none_or(|x| x == s.0)) {
            let (r, film) = (self.angles.within(spot, frame), &self.angles.all[i].film);
            if let Some(t) = picture {
                let part = sheet.picture(film, i);
                let (at, uv) = shown_part(r, Vec2::new(film.probe.width as f32, film.probe.height as f32), self.angles.fills(i));
                let uv = Rect::from_min_size(part.min + uv.min.to_vec2() * part.size(), uv.size() * part.size());
                p.image(t.id(), at, uv, Color32::WHITE);
            }
            if look.layout == Put::Big && n > 0 {
                let edge = (frame.width().max(frame.height()) / 640.0).max(1.0);
                p.rect_stroke(r, 0.0, Stroke::new(edge, Color32::WHITE), egui::StrokeKind::Outside);
            }
            let name = hide::dots(self.angles.all[i].name.trim());
            if look.names && !name.is_empty() {
                let letters = Angles::letters(frame.height(), spot);
                tag(&p.with_clip_rect(r.intersect(p.clip_rect())), r.left_bottom() + Vec2::new(0.6, -0.6) * letters, name, letters);
            }
            spots.push((i, r));
        }
        if picture.is_none() {
            ui.put(Rect::from_center_size(frame.center(), Vec2::splat(28.0)), egui::Spinner::new());
        }
        theme::stroke_rect(ui.painter(), frame, 0, Stroke::new(1.0, LINE()));
        let small = |at: Pos2| spots.iter().skip(1).rfind(|s| s.1.contains(at)).map(|s| s.0).filter(|_| look.layout == Put::Big);
        let over = resp.hover_pos().and_then(small);
        if over.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if resp.hovered() && self.player.is_none() {
            ui.painter().circle_filled(frame.center(), 32.0, Color32::from_black_alpha(160));
            icons::paint(ui.painter(), Icon::Play, frame.center() + Vec2::new(3.0, 0.0), 26.0, theme::on_dark());
        }
        if resp.clicked() {
            match over {
                Some(i) => self.angles.main = i,
                None => self.toggle(),
            }
        }
    }

    fn rows_high(&self) -> f32 {
        (ROW + 3.0) * self.angles.all.len() as f32
    }

    fn rows(&mut self, ui: &mut egui::Ui) {
        let (n, secs, switches) = (self.angles.all.len(), self.angles.secs(), self.angles.look.layout == Put::Switch);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), self.rows_high()), Sense::click_and_drag());
        let bar = rect.with_min_x(rect.left() + NAMES);
        let x_of = |t: f64| bar.left() + (t / secs) as f32 * bar.width();
        let t_of = |x: f32| (f64::from((x - bar.left()) / bar.width()) * secs).clamp(0.0, secs);
        let p = ui.painter_at(rect.expand(10.0));
        let turns = if switches { self.angles.turns() } else { vec![] };
        for i in 0..n {
            let y = rect.top() + i as f32 * (ROW + 3.0);
            let row = Rect::from_x_y_ranges(bar.x_range(), y..=y + ROW);
            let part = |a: f64, b: f64| Rect::from_x_y_ranges(x_of(a.clamp(0.0, secs))..=x_of(b.clamp(0.0, secs)), row.y_range());
            theme::one_line(&p, Pos2::new(rect.left(), row.center().y), &self.name(i), font_semi(12.0), colour(i), NAMES - 10.0);
            p.rect_filled(row, theme::corner(R_SM), BG2());
            let (a, b) = self.angles.covers(i);
            if b > 0.0 && a < secs {
                p.rect_filled(part(a, b), theme::corner(R_SM), colour(i).gamma_multiply(if switches { 0.2 } else { 0.6 }));
            }
            for (a, b, _) in turns.iter().filter(|t| t.2 == i) {
                p.rect_filled(part(*a, *b), theme::corner(R_SM), colour(i).gamma_multiply(0.85));
            }
        }
        let near = |x: f32| (1..turns.len()).find(|n| (x_of(turns[*n].0) - x).abs() < 6.0);
        for (at, _, _) in turns.iter().skip(1) {
            let x = x_of(*at);
            p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom() - 3.0)], Stroke::new(2.0, WHITE()));
        }
        theme::draw_playhead(&p, x_of(self.at), egui::Rangef::new(rect.top(), rect.bottom() - 3.0));
        let over = resp.hover_pos().and_then(|at| near(at.x));
        if over.is_some() || self.cut.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if resp.drag_started() {
            self.cut = ui.input(|i| i.pointer.press_origin()).and_then(|at| near(at.x));
        }
        if let Some(at) = resp.interact_pointer_pos() {
            let t = t_of(at.x);
            if let Some(n) = self.cut.filter(|_| resp.dragged()) {
                self.angles.move_cut(n, t);
                (self.player, self.at) = (None, self.angles.turns().get(n).map_or(t, |x| x.0));
            } else if resp.double_clicked() && switches && at.x > bar.left() {
                self.angles.show_from(t, (((at.y - rect.top()) / (ROW + 3.0)) as usize).min(n - 1));
            } else if resp.dragged() {
                (self.player, self.at) = (None, t);
            } else if resp.clicked() {
                self.seek(over.map_or(t, |n| turns[n].0));
            }
        }
        if resp.drag_stopped() {
            self.cut = None;
        }
    }

    fn switches(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Show from here").color(DIM()));
            for i in 0..self.angles.all.len() {
                let (name, short) = (self.name(i), self.name(i).chars().take(12).collect::<String>());
                let more = if short == name { "" } else { "…" };
                let button = theme::mini_main(ui, &format!("{}  {short}{more}", i + 1), colour(i));
                if button.on_hover_text(format!("Or press {}, also while it plays", i + 1)).clicked() {
                    self.angles.show_from(self.at, i);
                }
            }
            let turns = self.angles.turns();
            let here = (1..turns.len()).find(|n| (turns[*n].0 - self.at).abs() < NEAR);
            let out = theme::mini_button_if(ui, here.is_some(), "Take this switch out");
            if out.on_disabled_hover_text("Click a white line first").clicked() {
                let n = here.unwrap_or(1);
                self.angles.show_from(turns[n].0, turns[n - 1].2);
            }
        });
    }

    fn stage(&mut self, ui: &mut egui::Ui) {
        let switches = self.angles.look.layout == Put::Switch;
        let tight = ui.available_width() < 600.0;
        self.preview(
            ui,
            96.0 + self.rows_high()
                + if !switches {
                    0.0
                } else if tight {
                    78.0
                } else {
                    40.0
                },
        );
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if theme::play_button(ui, self.player.is_some()).clicked() {
                self.toggle();
            }
            ui.add_space(6.0);
            ui.label(RichText::new(format!("{} / {}", media::clock(self.at), media::clock(self.angles.secs()))).font(mono(14.0)));
        });
        ui.add_space(12.0);
        self.rows(ui);
        ui.add_space(4.0);
        if switches {
            self.switches(ui);
        }
    }

    fn angle_row(&mut self, ui: &mut egui::Ui, i: usize) -> Option<Deed> {
        let mut deed = None;
        let (first, n) = (i == 0, self.angles.all.len());
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 5.0, colour(i));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !first {
                    theme::menu(ui, "…", &format!("More for angle {}", i + 1), |ui| {
                        if ui.button("Listen again").on_hover_text("Lines it up by its sound once more").clicked() {
                            deed = Some(Deed::Listen(i));
                        }
                        if ui.button("Use this clip's length").on_hover_text("The video starts and ends with this clip then").clicked() {
                            deed = Some(Deed::First(i));
                        }
                        if ui.button("Take it out").clicked() {
                            deed = Some(Deed::Drop(i));
                        }
                    });
                }
                let a = &mut self.angles.all[i];
                let hint = if first { "Your name" } else { "Whose clip is it?" };
                let wide = ui.available_width();
                let field = egui::TextEdit::singleline(&mut a.name).char_limit(30).hint_text(hint).password(hide::on());
                theme::named_field(&ui.add(field.desired_width(wide)), &format!("Name of angle {}", i + 1), hide::dots(&a.name));
            });
        });
        let (says, ink) = self.places[i].says();
        ui.horizontal_wrapped(|ui| {
            if matches!(self.places[i], Place::Listening(_)) {
                ui.add(egui::Spinner::new().size(12.0));
            }
            ui.label(RichText::new(says).font(font(12.0)).color(ink));
        });
        if !first && !matches!(self.places[i], Place::Listening(_)) {
            ui.horizontal(|ui| {
                let step = if ui.input(|x| x.modifiers.shift) { 0.02 } else { 0.1 };
                if theme::mini_button(ui, "Earlier").on_hover_text("0.1 s, or 0.02 s with Shift").clicked() {
                    deed = Some(Deed::Shift(i, step));
                }
                let mut late = (-self.angles.all[i].ahead * 100.0).round() / 100.0 + 0.0;
                let field = egui::DragValue::new(&mut late).speed(0.01).fixed_decimals(2).suffix(" s");
                let resp = ui.add(field).on_hover_text("How much later than the first clip it starts. Drag it or type it.");
                if resp.changed() {
                    self.angles.all[i].ahead = -late;
                    self.places[i] = Place::ByHand;
                }
                if resp.drag_stopped() || resp.lost_focus() {
                    deed = Some(Deed::Shifted);
                }
                if theme::mini_button(ui, "Later").on_hover_text("0.1 s, or 0.02 s with Shift").clicked() {
                    deed = Some(Deed::Shift(i, -step));
                }
            });
        }
        if self.angles.all[i].film.probe.audio_streams > 0 && !(self.angles.look.follow && self.angles.look.layout == Put::Switch) {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Sound").color(DIM()));
                let slider = egui::Slider::new(&mut self.angles.all[i].volume, 0.0..=1.5).show_value(false);
                theme::named(&ui.add(slider), &format!("Sound of angle {}", i + 1));
                let part = self.angles.all[i].volume;
                let says = if part < 0.005 { "off".to_string() } else { format!("{:.0} %", part * 100.0) };
                ui.label(RichText::new(says).font(mono(12.0)).color(DIM()));
            });
        }
        if n > 1 && self.angles.look.layout != Put::Switch && self.angles.main != i {
            let label = if self.angles.look.layout == Put::Big { "Make it the big one" } else { "Put it first" };
            if theme::mini_button(ui, label).clicked() {
                deed = Some(Deed::Main(i));
            }
        }
        deed
    }

    fn angles_card(&mut self, ui: &mut egui::Ui, coming: usize) -> bool {
        let (mut add, mut deed) = (false, None);
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, "Angles");
            for i in 0..self.angles.all.len() {
                if i > 0 {
                    ui.separator();
                }
                deed = self.angle_row(ui, i).or(deed.take());
            }
            if coming > 0 {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(if coming == 1 { "Getting one more angle…" } else { "Getting more angles…" }).color(DIM()));
                });
            }
            ui.add_space(4.0);
            let room = self.room() > 0;
            add = theme::ghost_button_if(ui, room, "+ Add an angle").on_disabled_hover_text(format!("{MOST} is the most")).clicked();
        });
        match deed {
            Some(Deed::Drop(i)) => {
                self.places.remove(i);
                self.angles.drop_angle(i);
                self.moved();
            }
            Some(Deed::First(i)) => {
                self.at += self.angles.all[i].ahead;
                self.angles.put_first(i);
                self.places.swap(0, i);
                self.places[0] = Place::Own;
                self.places[i] = Place::ByHand;
                self.at = self.at.clamp(0.0, self.angles.secs());
                self.moved();
            }
            Some(Deed::Main(i)) => self.angles.main = i,
            Some(Deed::Listen(i)) => self.listen(i, ui.ctx()),
            Some(Deed::Shift(i, by)) => {
                self.angles.all[i].ahead += by;
                self.places[i] = Place::ByHand;
                self.moved();
            }
            Some(Deed::Shifted) => self.moved(),
            None => {}
        }
        add
    }

    fn look_card(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, "How it looks");
            let look = &mut self.angles.look;
            theme::segments(ui, |ui| {
                ui.selectable_value(&mut look.layout, Put::Side, "Side by side");
                ui.selectable_value(&mut look.layout, Put::Big, "One big");
                ui.selectable_value(&mut look.layout, Put::Switch, "In turns");
            });
            let says = match look.layout {
                Put::Side => "All angles at once.",
                Put::Big => "One fills the picture, the others sit in a corner. Click a small one to make it the big one.",
                Put::Switch => "One at a time. You say who's shown from when.",
            };
            settings::note(ui, says);
            if look.layout == Put::Switch {
                let any = self.angles.cuts.is_empty();
                ui.horizontal(|ui| {
                    let every = theme::mini_button(ui, "Every 5 seconds");
                    if every.on_hover_text("Goes through all angles by itself. You can still move every switch.").clicked() {
                        self.angles.take_turns(EVERY);
                    }
                    if theme::mini_button_if(ui, !any, "Take all switches out").clicked() {
                        self.angles.cuts.clear();
                    }
                });
            }
            let look = &mut self.angles.look;
            shape_choice(ui, &mut look.shape, &mut look.fills);
            if look.layout == Put::Big {
                ui.horizontal(|ui| {
                    ui.label("Corner");
                    egui::ComboBox::from_id_salt("angle-corner").width(130.0).selected_text(look.corner.label()).show_ui(ui, |ui| {
                        for c in Corner::ALL {
                            ui.selectable_value(&mut look.corner, c, c.label());
                        }
                    });
                });
            }
            theme::switch(ui, &mut look.names, "Show the names").on_hover_text("Only the ones you filled in above");
            if look.layout == Put::Switch {
                let sound = theme::switch(ui, &mut look.follow, "The sound switches too");
                let sound = sound.on_hover_text("You hear whoever is shown. Without it you hear the clips that have their sound on.");
                if sound.changed() {
                    let follow = look.follow;
                    self.angles.all.iter_mut().skip(1).for_each(|a| a.volume = if follow { 1.0 } else { 0.0 });
                }
            }
        });
    }
}

impl App {
    pub(in crate::app) fn angles_view(&mut self, ui: &mut egui::Ui) {
        let Some(mut page) = self.mix.angles.take() else {
            self.view = View::Library;
            return;
        };
        let ctx = ui.ctx().clone();
        page.update(&ctx);
        if self.mix.picker.is_none() {
            page.keys(&ctx);
        }
        let (w, h) = page.angles.size();
        let leave = head(ui, &mut page.title, &format!("{w}×{h} · {}", media::human_time(page.angles.secs())));
        let _open = page.has_names().then(|| self.streamer.uncover(ui, "angles", "Names are")).flatten();
        let (before, now) = (page.angles.look.clone(), page.made.out.as_ref().and_then(|o| self.mix_status(o)));
        let why_not = page.is_alone().then_some("Add another angle first");
        let (mut ask, mut add, coming) = (None, false, self.angles_coming());
        let mut made = std::mem::take(&mut page.made);
        panels(
            ui,
            "angles",
            |ui| ask = make_box(ui, &made, now, "Make the video", why_not),
            |ui| {
                add = page.angles_card(ui, coming);
                ui.add_space(4.0);
                page.look_card(ui);
            },
        );
        egui::CentralPanel::no_frame().show(ui, |ui| {
            theme::click_ends_typing(ui);
            page.stage(ui);
        });
        if page.angles.look != before {
            self.cfg.mix.angle_look = page.angles.look.clone();
            self.cfg_changed = Some(Instant::now());
        }
        if self.answer(&mut made, ask) {
            page.stop();
            made = Made { out: self.make_angles(&page), clip: None };
        }
        page.made = made;
        let unsaved = !page.is_alone() && page.made.clip.is_none();
        self.mix.angles = Some(page);
        if add {
            self.pick_for(Kind::Angles);
        }
        if let Some(how) = leave {
            self.leave(Kind::Angles, &how, unsaved);
        }
    }

    fn make_angles(&mut self, page: &Page) -> Option<PathBuf> {
        let angles = page.angles.clone();
        let films: Vec<&Film> = angles.all.iter().map(|a| &a.film).collect();
        let q = self.mix_quality(angles.size(), &films)?;
        let (needs, title) = (q.bytes(angles.secs()), title_of(&page.title, "All angles"));
        let mut meta = Self::meta_like(&page.clip, &title);
        if angles.all[0].film.path == page.clip.path {
            meta.marks = page.clip.meta.marks.clone();
            meta.tracks = if angles.own_tracks() > 0 { page.clip.meta.tracks.clone() } else { vec![] };
        }
        let folder = self.folder_for(&page.clip);
        self.start_mix(&title, (folder, meta), needs, |out, ctx| crate::mix::angles::start(angles, q, out, ctx))
    }
}

#[cfg(debug_assertions)]
impl Page {
    pub fn dev_show(&mut self, how: &str) {
        for (a, name) in self.angles.all.iter_mut().zip(["Mimi", "Ana", "Kai", "Bo"]) {
            a.name = name.into();
        }
        self.at = 2.0;
        let look = &mut self.angles.look;
        look.shape = if how.ends_with("tall") { Shape::Tall } else { Shape::Wide };
        look.layout = match how.split('-').next() {
            Some("big") => Put::Big,
            Some("switch") => Put::Switch,
            _ => Put::Side,
        };
        if look.layout == Put::Switch {
            self.angles.take_turns(1.5);
        }
    }
}

#[cfg(all(test, windows))]
impl Page {
    pub fn lined_up(&self) -> Vec<(String, f64)> {
        self.angles.all.iter().map(|a| (a.name.clone(), a.ahead)).collect()
    }

    pub fn shown(&self) -> (usize, Vec<(f64, f64, usize)>) {
        (self.angles.main, self.angles.turns())
    }

    pub fn now(&self) -> (f64, bool) {
        (self.at, self.player.is_some())
    }
}
