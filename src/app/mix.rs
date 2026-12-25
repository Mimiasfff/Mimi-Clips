use super::*;
use crate::library::ClipMeta;
use crate::media::{Deck, Picture, Player, Probe, RgbaFrame};
use crate::mix::reel::{self, Reel, Take};
use crate::mix::{Film, Quality, Shape};
use crate::speech::Work;

pub(super) mod angles;
pub(super) mod montage;

const TILE: Vec2 = Vec2::new(168.0, 95.0);
const PANEL: f32 = 340.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Angles,
    Montage,
    #[cfg(windows)]
    Teaching,
}

#[derive(Default)]
pub(super) struct MixState {
    angles: Option<angles::Page>,
    montage: Option<montage::Page>,
    draft: Option<montage::Draft>,
    picker: Option<Picker>,
    reading: Vec<(Kind, Work<(Film, String)>)>,
    leaving: Option<Kind>,
    adding: bool,
}

const LOVED: f64 = 3.0;
const EDITED: f64 = 0.5;

#[derive(Clone, Copy)]
pub(super) enum Since {
    LastTime,
    Days(u32),
}

impl Since {
    const ALL: [(&str, Since); 3] =
        [("The last time you played", Since::LastTime), ("The last 7 days", Since::Days(7)), ("The last 30 days", Since::Days(30))];
}

enum Adds {
    Clips,
    Highlights(Since),
}

#[derive(Default)]
struct Made {
    out: Option<PathBuf>,
    clip: Option<PathBuf>,
}

struct Picker {
    to: Kind,
    friends: bool,
    search: String,
    picked: Vec<PathBuf>,
    most: usize,
}

enum Leave {
    Back,
    Close,
}

enum Ask {
    Make,
    Stop,
    Open(PathBuf),
}

impl MixState {
    pub fn load() -> MixState {
        MixState { draft: montage::Draft::load(), ..Default::default() }
    }

    pub fn has_angles(&self) -> bool {
        self.angles.is_some()
    }

    pub fn has_montage(&self) -> bool {
        self.montage.is_some() || self.draft.is_some()
    }

    pub fn files(&self) -> Vec<PathBuf> {
        self.angles.iter().flat_map(angles::Page::files).collect()
    }

    pub fn is_open_for(&self, clip: &Path) -> bool {
        self.angles.as_ref().is_some_and(|p| p.clip.path == clip)
    }

    pub fn uses(&self, clip: &Path) -> bool {
        self.files().iter().any(|f| f == clip) || self.montage.as_ref().is_some_and(|m| m.has(clip))
    }

    pub fn hush(&mut self) {
        self.angles.iter_mut().for_each(angles::Page::stop);
        self.montage.iter_mut().for_each(montage::Page::stop);
    }
}

fn head(ui: &mut egui::Ui, title: &mut String, about: &str) -> Option<Leave> {
    let mut leave = None;
    ui.horizontal(|ui| {
        if theme::ghost_button(ui, "‹  Clips").on_hover_text("It stays open. You find it again in the sidebar.").clicked() {
            leave = Some(Leave::Back);
        }
        ui.add_space(6.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::ghost_button(ui, "Close").clicked() {
                leave = Some(Leave::Close);
            }
            ui.label(RichText::new(about).font(mono(12.0)).color(DIM()));
            theme::title_field(ui, title);
        });
    });
    ui.add_space(12.0);
    leave
}

pub(super) fn panels(ui: &mut egui::Ui, id: &str, foot: impl FnOnce(&mut egui::Ui), cards: impl FnOnce(&mut egui::Ui)) {
    let frame = |left, top| egui::Frame::new().inner_margin(egui::Margin { left, right: 0, top, bottom: 0 });
    egui::Panel::right(egui::Id::unique((id, "side")))
        .exact_size(PANEL)
        .resizable(false)
        .show_separator_line(false)
        .frame(frame(16, 0))
        .show(ui, |ui| {
            egui::Panel::bottom(egui::Id::unique((id, "foot")))
                .resizable(false)
                .show_separator_line(false)
                .frame(frame(0, 10))
                .show(ui, foot);
            theme::page(ui, egui::ScrollArea::vertical().id_salt((id, "cards")), cards);
        });
}

fn make_box(ui: &mut egui::Ui, made: &Made, now: Option<(String, f32)>, button: &str, why_not: Option<&str>) -> Option<Ask> {
    let mut ask = None;
    if let Some((stage, part)) = now {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{stage} {:.0} %", part * 100.0)).font(font(12.0)).color(DIM()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::mini_button(ui, "Stop").clicked() {
                    ask = Some(Ask::Stop);
                }
            });
        });
        crate::editor::progress_bar(ui, part);
        return ask;
    }
    if let Some(clip) = &made.clip {
        ui.horizontal(|ui| {
            ui.label(RichText::new("It's with your clips now").font(font(12.0)).color(GREEN()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let open = theme::mini_main(ui, "Open it", BLUE());
                if open.on_hover_text("Opens it in the editor, to cut it, zoom, write captions and post it").clicked() {
                    ask = Some(Ask::Open(clip.clone()));
                }
            });
        });
    }
    let main = theme::wide_button(ui, button, GREEN(), why_not.is_none());
    let main = main.on_hover_text("Makes a new clip in your library. The ones it's made from stay as they are.");
    if main.on_disabled_hover_text(why_not.unwrap_or_default()).clicked() {
        ask = Some(Ask::Make);
    }
    ask
}

fn shape_choice(ui: &mut egui::Ui, shape: &mut Shape, fills: &mut bool) {
    theme::segments(ui, |ui| {
        ui.selectable_value(shape, Shape::Wide, "Wide").on_hover_text("For PCs, YouTube and Discord");
        ui.selectable_value(shape, Shape::Tall, "Tall").on_hover_text("9:16, for phones, TikTok, Shorts and Reels");
    });
    theme::switch(ui, fills, "Fill the space")
        .on_hover_text("Cuts off the edges that don't fit. Without it you see everything, with black bars.");
}

pub(super) fn show_frame(ctx: &egui::Context, slot: &mut Option<TextureHandle>, name: &str, f: RgbaFrame) {
    match slot {
        Some(t) if t.resolution() == [f.w, f.h] => t.set(f.image(), egui::TextureOptions::LINEAR),
        _ => *slot = Some(ctx.load_texture(name, f.image(), egui::TextureOptions::LINEAR)),
    }
}

pub(super) fn screen(ui: &mut egui::Ui, size: (u32, u32), below: f32) -> (Rect, egui::Response) {
    let room = ui.available_size();
    let (high, aspect) = ((room.y - below).max(160.0), size.0 as f32 / size.1.max(1) as f32);
    let shown = if room.x / high > aspect { Vec2::new(high * aspect, high) } else { Vec2::new(room.x, room.x / aspect) };
    let (area, resp) = ui.allocate_exact_size(Vec2::new(room.x, shown.y), Sense::click());
    let rect = Rect::from_center_size(area.center(), shown);
    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
    (rect, resp)
}

fn keys(ctx: &egui::Context, at: f64, secs: f64) -> (bool, Option<f64>) {
    if ctx.egui_wants_keyboard_input() {
        return (false, None);
    }
    ctx.input(|i| {
        let step = if i.modifiers.shift { 5.0 } else { 1.0 };
        let to = [(egui::Key::ArrowLeft, at - step), (egui::Key::ArrowRight, at + step), (egui::Key::Home, 0.0), (egui::Key::End, secs)];
        let to = to.iter().find(|(k, _)| i.key_pressed(*k)).map(|(_, t)| t.clamp(0.0, secs));
        (i.key_pressed(egui::Key::Space), to)
    })
}

fn noted(c: &Clip) -> (Option<f64>, Option<f64>) {
    (c.meta.marks.last().map(|m| c.duration() - m), c.span().map(|s| s.0))
}

fn day_of(at: f64) -> String {
    let at = jiff::Timestamp::from_second(at as i64).unwrap_or_default();
    at.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%b %-d").to_string()
}

fn title_of(typed: &str, usual: &str) -> String {
    let typed = typed.trim();
    if typed.is_empty() { usual.to_string() } else { typed.to_string() }
}

impl App {
    fn mix_quality(&mut self, size: (u32, u32), films: &[&Film]) -> Option<Quality> {
        let q = Quality::new(size, films, &self.encoders, &self.cfg.export_encoder, self.cfg.export_codec, self.cfg.export_audio_kbps);
        if q.encoder.is_none() {
            self.no_encoder();
        }
        q.encoder.is_some().then_some(q)
    }

    fn films_at(&mut self, paths: &[PathBuf]) -> Vec<(Clip, Film)> {
        let films = |p: &PathBuf| self.lib.clips.iter().find(|c| c.path == *p && !c.is_shot && !crate::library::is_gif(p));
        let clips: Vec<Clip> = paths.iter().filter_map(films).cloned().collect();
        let known = clips.iter().filter_map(|c| Some((c.clone(), Film { path: c.path.clone(), probe: c.meta.probe.clone()? })));
        let known: Vec<(Clip, Film)> = known.collect();
        if known.len() < clips.len() {
            self.toast("Some clips are still being read – try those again in a second", PINK());
        }
        known
    }

    pub(super) fn open_angles(&mut self, paths: &[PathBuf]) {
        if self.mix.angles.as_ref().is_some_and(|p| paths == [p.clip.path.clone()]) {
            self.view = View::Angles;
            return;
        }
        let mut clips = self.films_at(paths);
        if clips.is_empty() {
            return;
        }
        let (clip, film) = clips.remove(0);
        let mut page = angles::Page::new(clip, film, self.my_name(), self.cfg.mix.angle_look.clone(), &self.ctx);
        clips.into_iter().for_each(|(_, film)| page.add(film, String::new(), &self.ctx));
        let (alone, sent) = (page.is_alone(), self.answers_for(&page.clip));
        let own = page.clip.path.clone();
        (self.mix.angles, self.view) = (Some(page), View::Angles);
        if alone && sent.is_empty() {
            self.pick_for(Kind::Angles);
        }
        sent.into_iter().for_each(|m| self.get_angle(own.clone(), m));
    }

    pub(super) fn angle_came(&mut self, clip: &Path, film: Film, who: String) {
        let Some(page) = self.mix.angles.as_mut().filter(|p| p.clip.path == clip && !p.files().contains(&film.path)) else { return };
        if page.room() == 0 {
            let (most, who) = (crate::mix::angles::MOST, hide::them(&who));
            let text = format!("{most} angles are the most, so {who}'s isn't in there. Remove one to add it.");
            return self.toast(text, PINK());
        }
        page.add(film, who, &self.ctx);
        self.mix.picker.take_if(|p| p.to == Kind::Angles);
    }

    pub(super) fn open_montage(&mut self, paths: &[PathBuf]) {
        self.wake_montage();
        let mut clips = self.films_at(paths);
        clips.sort_by_key(|(c, _)| c.modified);
        let look = self.cfg.mix.montage_look.clone();
        let page = self.mix.montage.get_or_insert_with(|| montage::Page::new(look, &self.ctx));
        let (n, old) = (clips.len(), !page.is_empty());
        for (c, film) in clips {
            let (mark, began) = noted(&c);
            page.add(film, c.title(), mark, began);
        }
        self.view = View::Montage;
        if old && n > 0 {
            self.toast(if n == 1 { "Added it to your montage".into() } else { format!("Added {n} clips to your montage") }, GREEN());
        }
    }

    fn takes(&self, since: Since) -> Vec<(Clip, Take)> {
        let films = self.lib.clips.iter().filter(|c| c.is_film() && c.meta.probe.is_some());
        let all: Vec<(&Clip, (f64, f64))> = films.filter_map(|c| Some((c, c.span()?))).collect();
        let (from, to) = match since {
            Since::LastTime => reel::evening(all.iter().map(|x| x.1).collect()).unwrap_or_default(),
            Since::Days(n) => (crate::webcam::now() - f64::from(n) * 86_400.0, f64::MAX),
        };
        let take = |(c, span): (&Clip, (f64, f64))| {
            let marks = c.meta.marks.iter().map(|m| span.1 - m).collect();
            let extra = if c.meta.favorite { LOVED } else { 0.0 } + if c.meta.shows.is_some() { EDITED } else { 0.0 };
            (c.clone(), Take { path: c.path.clone(), from: span.0, to: span.1, marks, extra, session: c.meta.session })
        };
        all.into_iter().filter(|(_, s)| s.1 >= from && s.0 <= to).map(take).collect()
    }

    fn highlights(&self, takes: &[(Clip, Take)], page: &montage::Page) -> Reel {
        let (m, takes) = (&self.cfg.mix, takes.iter().map(|t| t.1.clone()).collect::<Vec<_>>());
        let most = if m.reel_secs == 0 { f64::MAX } else { f64::from(m.reel_secs) };
        reel::reel(&takes, f64::from(m.reel_each), most, |p| page.shows(p))
    }

    fn add_highlights(&mut self, since: Since) {
        let takes = self.takes(since);
        let Some(found) = self.mix.montage.as_ref().map(|page| self.highlights(&takes, page)) else { return };
        let Some(page) = &mut self.mix.montage else { return };
        let mut added = 0;
        for (inside, picks) in [(true, found.picks), (false, found.rest)] {
            for pick in &picks {
                let Some((c, take)) = takes.iter().find(|t| t.0.path == pick.path) else { continue };
                let Some(probe) = c.meta.probe.clone() else { continue };
                let name = match pick.mark.filter(|_| c.meta.session) {
                    Some(at) => format!("{} · {}", c.title(), media::clock(at)),
                    None => c.title(),
                };
                page.add_part((Film { path: c.path.clone(), probe }, name), pick, take.from, inside);
                added += usize::from(inside);
            }
        }
        if added == 0 {
            self.toast("Nothing new to add. Highlights come from your clips and from markers in full recordings.", PINK());
        }
    }

    pub(super) fn open_reel(&mut self) {
        let open = self.mix.montage.as_ref().is_some_and(|p| !p.is_empty() && p.made.clip.is_none());
        if open || self.mix.draft.is_some() {
            self.mix.adding = true;
        } else {
            self.start_reel();
        }
    }

    fn start_reel(&mut self) {
        let takes = self.takes(Since::LastTime);
        let mut page = montage::Page::new(self.cfg.mix.montage_look.clone(), &self.ctx);
        if self.highlights(&takes, &page).picks.is_empty() {
            return self.toast("There's nothing to make a highlight reel from yet. Full recordings need markers.", PINK());
        }
        if self.mix.has_montage() {
            self.close_mix(Kind::Montage);
        }
        page.title = format!("Highlights {}", day_of(takes.iter().map(|t| t.1.from).fold(f64::MAX, f64::min)));
        page.short = Some(f64::from(self.cfg.mix.reel_each));
        self.mix.montage = Some(page);
        self.add_highlights(Since::LastTime);
        self.view = View::Montage;
        self.evening.reel_is_made();
    }

    fn pick_for(&mut self, to: Kind) {
        let most = match (to, &self.mix.angles) {
            (Kind::Angles, Some(p)) => p.room(),
            #[cfg(windows)]
            (Kind::Teaching, _) => 1,
            _ => usize::MAX,
        };
        let friends = to == Kind::Angles && self.has_friends_clips();
        self.mix.picker = Some(Picker { to, friends, search: String::new(), picked: vec![], most });
    }

    #[cfg(windows)]
    pub(super) fn pick_what_to_show(&mut self) {
        self.pick_for(Kind::Teaching);
    }

    pub(super) fn film_came(&mut self, film: Film, who: String) {
        if self.mix.picker.take_if(|p| p.to == Kind::Angles).is_some() {
            self.film_for(Kind::Angles, film, who);
        }
    }

    fn film_for(&mut self, to: Kind, film: Film, name: String) {
        match to {
            Kind::Angles => _ = self.mix.angles.as_mut().map(|p| p.add(film, name, &self.ctx)),
            Kind::Montage => {
                let ours = self.lib.clips.iter().find(|c| c.path == film.path);
                let (mark, began) = ours.map_or((None, None), noted);
                if let Some(page) = &mut self.mix.montage {
                    page.add(film, name, mark, began);
                }
            }
            #[cfg(windows)]
            Kind::Teaching => {
                if let Some(clip) = self.lib.clips.iter().find(|c| c.path == film.path).cloned() {
                    self.teach_from(clip, film);
                }
            }
        }
    }

    pub(super) fn mix_ended(&mut self, out: &Path, kept: Option<PathBuf>) {
        let pages = self.mix.angles.iter_mut().map(|p| &mut p.made).chain(self.mix.montage.iter_mut().map(|p| &mut p.made));
        for made in pages.filter(|m| m.out.as_deref() == Some(out)) {
            *made = Made { out: None, clip: kept.clone() };
        }
    }

    fn answer(&mut self, made: &mut Made, ask: Option<Ask>) -> bool {
        match ask {
            Some(Ask::Make) => return true,
            Some(Ask::Stop) => _ = made.out.take().map(|out| self.stop_mix(&out)),
            Some(Ask::Open(clip)) => self.pending_open = Some(clip),
            None => {}
        }
        false
    }

    pub(super) fn poll_mix(&mut self) {
        let done: Vec<_> = self.mix.reading.iter().map(|(_, w)| w.take()).collect();
        let mut kinds = vec![];
        let mut results = done.into_iter();
        self.mix.reading.retain(|(kind, _)| match results.next().flatten() {
            Some(r) => {
                kinds.push((*kind, r));
                false
            }
            None => true,
        });
        for (kind, r) in kinds {
            match r {
                Ok((film, name)) => self.film_for(kind, film, name),
                Err(e) => self.toast(e, RED()),
            }
        }
        self.keep_montage();
    }

    fn read_films(&mut self, to: Kind, files: Vec<PathBuf>) {
        for path in files {
            let name = path.file_stem().map_or_default(|n| n.to_string_lossy().into_owned());
            let work = Work::start(&self.ctx, move |_, _| match media::probe(&path) {
                Some(probe) if probe.width > 0 => Ok((Film { path, probe }, if to == Kind::Angles { String::new() } else { name })),
                _ => Err(format!("“{name}” isn't a video MimiClip can read.")),
            });
            self.mix.reading.push((to, work));
        }
    }

    fn clip_tile(&mut self, ui: &mut egui::Ui, clip: &Clip, size: Vec2, on: bool, budget: &mut u32) -> egui::Response {
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        theme::named(&resp, &clip.title());
        ui.painter().rect_filled(r, theme::corner(R_SM), BG3());
        if let Some(t) = self.thumb(ui.ctx(), clip, budget) {
            egui::Image::new(&t).corner_radius(theme::corner(R_SM)).paint_at(ui, r);
        }
        let edge = if on { Stroke::new(3.0, PINK()) } else { Stroke::new(1.0, LINE()) };
        theme::stroke_rect(ui.painter(), r, R_SM, edge);
        resp.on_hover_text(clip.title()).on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn my_clips(&mut self, ui: &mut egui::Ui, p: &mut Picker) {
        let field = egui::TextEdit::singleline(&mut p.search).hint_text("Search clips…").desired_width(260.0);
        theme::named_field(&ui.add(field), "Search clips", &p.search);
        ui.add_space(8.0);
        let word = p.search.to_lowercase();
        let own = self.mix.angles.as_ref().filter(|_| p.to == Kind::Angles).map(angles::Page::files).unwrap_or_default();
        let fits = |c: &&Clip| {
            let named = word.is_empty() || c.title().to_lowercase().contains(&word) || c.game().to_lowercase().contains(&word);
            named && !c.is_shot && !crate::library::is_gif(&c.path) && !own.contains(&c.path)
        };
        let clips: Vec<Clip> = self.lib.clips.iter().filter(fits).cloned().collect();
        if clips.is_empty() {
            settings::note(ui, if word.is_empty() { "You don't have any other clips yet." } else { "No clip is called that." });
        }
        let (mut budget, gap, name_high) = (4, 10.0, 20.0);
        let across = (((ui.available_width() + gap) / (TILE.x + gap)) as usize).max(1);
        let area = egui::ScrollArea::vertical().id_salt("mix-clips").max_height(340.0).auto_shrink([false, true]);
        area.show_rows(ui, TILE.y + name_high, clips.len().div_ceil(across), |ui, rows| {
            for row in clips.chunks(across).skip(rows.start).take(rows.len()) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(gap, 0.0);
                    for clip in row {
                        ui.allocate_ui(Vec2::new(TILE.x, TILE.y + name_high), |ui| {
                            ui.vertical(|ui| self.pick_tile(ui, p, clip, &mut budget));
                        });
                    }
                });
            }
        });
        if budget == 0 {
            ui.ctx().request_repaint();
        }
    }

    fn pick_tile(&mut self, ui: &mut egui::Ui, p: &mut Picker, clip: &Clip, budget: &mut u32) {
        let at = p.picked.iter().position(|x| *x == clip.path);
        let resp = self.clip_tile(ui, clip, TILE, at.is_some(), budget);
        let painter = ui.painter();
        if let Some(n) = at {
            let c = resp.rect.right_top() + Vec2::new(-16.0, 16.0);
            painter.circle_filled(c, 11.0, PINK());
            painter.text(c, egui::Align2::CENTER_CENTER, (n + 1).to_string(), font_bold(12.0), BG0());
        }
        let below = resp.rect.left_bottom() + Vec2::new(2.0, 10.0);
        theme::one_line(painter, below, &format!("{} · {}", media::clock(clip.duration()), clip.title()), font(11.5), DIM(), TILE.x - 4.0);
        if resp.clicked() {
            match at {
                Some(n) => _ = p.picked.remove(n),
                None if p.most == 1 => p.picked = vec![clip.path.clone()],
                None if p.picked.len() < p.most => p.picked.push(clip.path.clone()),
                None => {}
            }
        }
    }

    pub(super) fn mix_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(mut p) = self.mix.picker.take() {
            let (mut done, mut files, mut asks) = (false, None, false);
            let angles = p.to == Kind::Angles;
            let (head, adds, files_too) = match p.to {
                Kind::Angles => ("Add another angle", "Add it", true),
                Kind::Montage => ("Add clips", "Add it", true),
                #[cfg(windows)]
                Kind::Teaching => ("Pick a clip where it's on screen", "Use this clip", false),
            };
            let own = self.mix.angles.as_ref().filter(|_| angles).map(|a| a.clip.clone());
            let ask = own.as_ref().is_some_and(|c| self.can_ask_about(c));
            let shown = theme::dialog(ctx, "mix-pick", 760.0, |ui| {
                ui.label(RichText::new(head).font(font_bold(18.0)));
                ui.add_space(6.0);
                if angles && self.can_have_friends_clips() {
                    theme::segments(ui, |ui| {
                        ui.selectable_value(&mut p.friends, true, "From friends");
                        ui.selectable_value(&mut p.friends, false, "My clips");
                    });
                    ui.add_space(8.0);
                }
                if p.friends {
                    let near = self.mix.angles.as_ref().map_or(0, angles::Page::made_at);
                    self.friends_clips(ui, near);
                } else {
                    self.my_clips(ui, &mut p);
                }
                ui.add_space(12.0);
                theme::button_row(ui, |ui| {
                    if !p.friends {
                        let n = p.picked.len();
                        let label = if n > 1 { format!("Add {n} clips") } else { adds.into() };
                        if theme::primary_button(ui, &label, PINK(), n > 0).clicked() {
                            done = true;
                        }
                    }
                    if ask
                        && theme::ghost_button(ui, "Ask for theirs…").on_hover_text("Friends get a button to send you their clip").clicked()
                    {
                        asks = true;
                    }
                    if files_too && theme::ghost_button(ui, "Choose a file…").on_hover_text("Any video on your computer").clicked() {
                        let ask = rfd::FileDialog::new().set_title("Pick a video").set_directory(&self.cfg.clips_dir);
                        files = ask.add_filter("Videos", &["mp4", "mkv", "mov", "webm"]).pick_files();
                    }
                    if theme::ghost_button(ui, "Cancel").clicked() {
                        done = true;
                        p.picked.clear();
                    }
                });
            });
            if let Some(files) = files {
                self.read_films(p.to, files.into_iter().take(p.most).collect());
            } else if let Some(clip) = own.filter(|_| asks) {
                self.open_asking(&clip);
            } else if done {
                for (clip, film) in self.films_at(&p.picked) {
                    self.film_for(p.to, film, if angles { String::new() } else { clip.title() });
                }
            } else if !shown.should_close() {
                self.mix.picker = Some(p);
            }
        }
        if self.mix.adding {
            self.reel_dialog(ctx);
        }
        let Some(kind) = self.mix.leaving else { return };
        let mut answer = None;
        let shown = theme::dialog(ctx, "mix-close", 380.0, |ui| {
            ui.label(RichText::new("Close it without making the video?").font(font_bold(17.0)).color(WHITE()));
            ui.label(RichText::new("What you set up here is gone then. Your clips stay as they are.").color(DIM()));
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                if theme::primary_button(ui, "Close it", RED(), true).clicked() {
                    answer = Some(true);
                }
                if theme::ghost_button(ui, "Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if answer == Some(true) {
            self.close_mix(kind);
        }
        if answer.is_some() || shown.should_close() {
            self.mix.leaving = None;
        }
    }

    fn reel_dialog(&mut self, ctx: &egui::Context) {
        let (mut add, mut new, mut stay) = (false, false, false);
        let shown = theme::dialog(ctx, "mix-reel", 420.0, |ui| {
            ui.label(RichText::new("You have a montage open").font(font_bold(17.0)).color(WHITE()));
            ui.label(
                RichText::new("Put the highlights into that one, or start a new one? The one you have open is gone then.").color(DIM()),
            );
            ui.add_space(8.0);
            theme::button_row(ui, |ui| {
                add = theme::primary_button(ui, "Add them to it", PINK(), true).clicked();
                new = theme::ghost_button(ui, "Start a new one").clicked();
                stay = theme::ghost_button(ui, "Cancel").clicked();
            });
        });
        self.mix.adding = !(add || new || stay || shown.should_close());
        if new {
            self.start_reel();
        } else if add {
            self.wake_montage();
            self.add_highlights(Since::LastTime);
            self.view = View::Montage;
            self.evening.reel_is_made();
        }
    }

    fn close_mix(&mut self, kind: Kind) {
        let made = match kind {
            Kind::Angles => self.mix.angles.take().map(|p| p.made),
            Kind::Montage => self.mix.montage.take().map(|p| p.made),
            #[cfg(windows)]
            Kind::Teaching => None,
        };
        if let Some(out) = made.and_then(|m| m.out) {
            self.stop_mix(&out);
        }
        if kind == Kind::Montage {
            self.mix.draft = None;
            montage::Draft::forget();
        }
        self.view = View::Library;
    }

    fn leave(&mut self, kind: Kind, how: &Leave, unsaved: bool) {
        match how {
            Leave::Back => self.view = View::Library,
            Leave::Close if unsaved => self.mix.leaving = Some(kind),
            Leave::Close => self.close_mix(kind),
        }
    }
}

#[cfg(all(test, windows))]
impl MixState {
    pub fn page(&self) -> &angles::Page {
        self.angles.as_ref().unwrap()
    }

    pub fn montage(&mut self) -> &mut montage::Page {
        self.montage.as_mut().unwrap()
    }
}

#[cfg(debug_assertions)]
impl App {
    pub(super) fn dev_mix(&mut self, how: &[&str]) -> bool {
        let films = self.lib.clips.iter().filter(|c| c.meta.probe.is_some() && !c.is_shot && !crate::library::is_gif(&c.path));
        let films: Vec<PathBuf> = films.take(4).map(|c| c.path.clone()).collect();
        let n = how.get(1).and_then(|n| n.parse().ok()).unwrap_or(3);
        if films.len() < n {
            return false;
        }
        if how.first() == Some(&"pick") {
            self.open_angles(&films[..1]);
            self.mix.picker.iter_mut().for_each(|p| (p.friends, p.picked) = (false, films[1..n].to_vec()));
        } else if how.first() == Some(&"montage") {
            self.open_montage(&films[..n]);
        } else if how.first() == Some(&"reel") {
            self.cfg.mix.reel_secs = 30;
            films.iter().zip([vec![5.0, 2.0], vec![4.0]]).for_each(|(p, marks)| self.lib.update_meta(p, |m| m.marks = marks));
            self.open_reel();
        } else {
            self.open_angles(&films[..n]);
            self.mix.angles.iter_mut().for_each(|p| p.dev_show(how.get(2).copied().unwrap_or_default()));
        }
        true
    }
}
