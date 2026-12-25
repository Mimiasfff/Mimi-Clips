use super::community::watch::{Cover, Playing};
use super::*;

const BELOW: f32 = 118.0;
const BEFORE: f64 = 8.0;
const LAST: f64 = 20.0;
const SKIP: f64 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    Keep,
    Star,
    Post,
    Trash,
}

impl Fate {
    fn color(self) -> Color32 {
        match self {
            Fate::Keep => GREEN(),
            Fate::Star => PINK(),
            Fate::Post => BLUE(),
            Fate::Trash => RED(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Press {
    Decide(Fate),
    Post,
    Discord,
    Back,
    Edit,
    Leave,
    Reel,
}

struct Row {
    path: PathBuf,
    fate: Option<Fate>,
}

struct Current {
    path: PathBuf,
    title: String,
    playing: Playing,
    waits: bool,
}

pub(super) struct Sorting {
    rows: Vec<Row>,
    at: usize,
    new: bool,
    current: Option<Current>,
    next: Option<Current>,
}

impl Sorting {
    fn with(&self, fate: Fate) -> Vec<PathBuf> {
        self.rows.iter().filter(|r| r.fate == Some(fate)).map(|r| r.path.clone()).collect()
    }

    fn decide(&mut self, fate: Fate) {
        if let Some(row) = self.rows.get_mut(self.at) {
            row.fate = Some(fate);
            self.at += 1;
        }
    }

    fn back(&mut self) {
        if self.at > 0 {
            self.at -= 1;
            self.rows[self.at].fate = None;
        }
    }

    pub fn hush(&mut self) {
        self.next = None;
        if let Some(c) = &mut self.current {
            c.playing.hush();
        }
    }

    fn strip(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let n = self.rows.len();
            let text = format!("Quick sort · {} of {n}", (self.at + 1).min(n));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(text).font(mono(12.0)).color(DIM()));
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
                let gap = if n > 60 { 1.0 } else { 4.0 };
                let wide = (rect.width() - gap * (n as f32 - 1.0)) / n as f32;
                for (i, row) in self.rows.iter().enumerate() {
                    let from = rect.min + Vec2::new(i as f32 * (wide + gap), 0.0);
                    let colour = row.fate.map_or(if i == self.at { WHITE() } else { BG3() }, Fate::color);
                    let part = Rect::from_min_size(from, Vec2::new(wide.max(1.0), rect.height()));
                    ui.painter().rect_filled(part, theme::corner(3), colour);
                }
            });
        });
    }
}

fn starts_at(clip: &Clip, moment: bool) -> f64 {
    let secs = clip.duration();
    let marks = clip.meta.marks.iter().map(|m| secs - m).filter(|t| *t >= 0.0);
    match marks.reduce(f64::min) {
        _ if !moment => 0.0,
        Some(first) => (first - BEFORE).max(0.0),
        None if clip.meta.session => 0.0,
        None => (secs - LAST).max(0.0),
    }
}

fn pressed(ctx: &egui::Context) -> (Option<Press>, f64) {
    use egui::Key;
    ctx.input(|i| {
        let hit = |keys: &[Key]| keys.iter().any(|k| i.key_pressed(*k));
        if i.modifiers.command {
            return (hit(&[Key::Z]).then_some(Press::Back), 0.0);
        }
        let press = [
            (&[Key::ArrowRight, Key::Enter][..], Press::Decide(Fate::Keep)),
            (&[Key::F], Press::Decide(Fate::Star)),
            (&[Key::X, Key::Delete], Press::Decide(Fate::Trash)),
            (&[Key::P], Press::Post),
            (&[Key::D], Press::Discord),
            (&[Key::ArrowLeft, Key::Backspace], Press::Back),
            (&[Key::E], Press::Edit),
            (&[Key::Escape], Press::Leave),
        ];
        let skip = if hit(&[Key::J]) { -SKIP } else { 0.0 } + if hit(&[Key::L]) { SKIP } else { 0.0 };
        (press.into_iter().find(|(keys, _)| hit(keys)).map(|(_, p)| p), skip)
    })
}

fn counted(ui: &mut egui::Ui, fate: Fate, n: usize, what: &str) {
    if n > 0 {
        ui.horizontal(|ui| {
            ui.set_height(20.0);
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 5.0, fate.color());
            ui.label(format!("{n} {what}"));
        });
    }
}

impl App {
    pub(super) fn sort_clips(&mut self, paths: Vec<PathBuf>, new: bool) {
        self.finish_sorting();
        let film = |p: &PathBuf| self.lib.clips.iter().any(|c| c.path == *p && !c.is_shot && !crate::library::is_gif(p));
        let rows: Vec<Row> = paths.into_iter().filter(film).map(|path| Row { path, fate: None }).collect();
        if !rows.is_empty() {
            self.sorting = Some(Sorting { rows, at: 0, new, current: None, next: None });
            self.view = View::Sorting;
        }
    }

    pub(super) fn finish_sorting(&mut self) {
        let Some(s) = self.sorting.take() else { return };
        let decided = |c: &&Clip| s.rows.iter().any(|r| r.fate.is_some() && r.path == c.path);
        let until = self.lib.clips.iter().filter(decided).filter_map(|c| Some(c.span()?.1)).reduce(f64::max);
        if let Some(until) = until.filter(|_| s.new) {
            self.evening.sorted_until(until);
        }
        self.lib.update_many(&s.with(Fate::Star), |m| m.favorite = true);
        let mut gone = s.with(Fate::Trash);
        gone.retain(|p| self.lib.clips.iter().any(|c| c.path == *p));
        drop(s);
        if !gone.is_empty() {
            self.trash_clips(&gone);
        }
    }

    pub(super) fn sort_posted(&mut self, clip: &Path) {
        if let Some(s) = &mut self.sorting
            && s.rows.get(s.at).is_some_and(|r| r.path == clip)
        {
            s.decide(Fate::Post);
        }
    }

    pub(super) fn sort_view(&mut self, ui: &mut egui::Ui) {
        let Some(mut s) = self.sorting.take() else {
            self.view = View::Library;
            return;
        };
        let clip = loop {
            let Some(row) = s.rows.get(s.at) else { break None };
            match self.lib.clips.iter().find(|c| c.path == row.path) {
                Some(c) => break Some(c.clone()),
                None => _ = s.rows.remove(s.at),
            }
        };
        let press = match &clip {
            Some(clip) => {
                let press = self.sort_page(ui, &mut s, clip);
                self.sort_next(&mut s);
                press
            }
            None => {
                (s.current, s.next) = (None, None);
                self.sorted_page(ui, &s)
            }
        };
        match press {
            Some(Press::Decide(fate)) => s.decide(fate),
            Some(Press::Back) => s.back(),
            _ => {}
        }
        self.sorting = Some(s);
        match (press, clip) {
            (Some(Press::Post), Some(c)) => self.share_clip(&c),
            (Some(Press::Discord), Some(c)) => self.open_post(&c),
            (Some(Press::Edit), Some(c)) => {
                self.finish_sorting();
                self.open_editor(&c, &ui.ctx().clone());
            }
            (Some(Press::Leave), _) => {
                self.finish_sorting();
                self.view = View::Library;
            }
            (Some(Press::Reel), _) => {
                self.finish_sorting();
                self.view = View::Library;
                self.open_reel();
            }
            _ => {}
        }
    }

    fn to_sort(&self, clip: &Clip) -> Option<Current> {
        let probe = clip.meta.probe.clone()?;
        let secs = probe.duration;
        let marks = clip.meta.marks.iter().map(|m| secs - m).filter(|t| (0.0..=secs).contains(t)).collect();
        let playing = Playing::mine(&clip.path, probe, starts_at(clip, self.cfg.after.moment), marks, &self.ctx);
        Some(Current { path: clip.path.clone(), title: clip.title(), playing, waits: self.cfg.after.plays })
    }

    fn sort_next(&self, s: &mut Sorting) {
        let Some(now) = s.current.as_ref().filter(|c| c.playing.is_shown()) else { return };
        let next = s.rows.get(s.at + 1).and_then(|r| self.lib.clips.iter().find(|c| c.path == r.path));
        if s.next.as_ref().map(|n| &n.path) != next.map(|c| &c.path) {
            s.next = next.and_then(|c| self.to_sort(c));
        }
        if let Some(next) = &mut s.next {
            next.playing.come_after(&now.playing, &self.ctx, self.cfg.after.volume);
        }
    }

    fn sort_page(&mut self, ui: &mut egui::Ui, s: &mut Sorting, clip: &Clip) -> Option<Press> {
        let ctx = ui.ctx().clone();
        let covered = ctx.memory(|m| m.top_modal_layer().is_some());
        if let Some(now) = &mut s.current {
            now.playing.leaves_full(&ctx, self.cfg.after.volume);
        }
        let (mut press, skip) = if covered || ctx.egui_wants_keyboard_input() { (None, 0.0) } else { pressed(&ctx) };
        let (community, discord) = (self.account().is_some(), self.cfg.post.enabled && !self.cfg.post.channels.is_empty());
        press = press.filter(|p| !(*p == Press::Post && !community || *p == Press::Discord && !discord));

        if s.current.as_ref().is_none_or(|c| c.path != clip.path) {
            let before = s.current.take();
            s.current = s.next.take().filter(|n| n.path == clip.path).or_else(|| self.to_sort(clip));
            if let (Some(now), Some(before)) = (&mut s.current, before) {
                now.playing.come_after(&before.playing, &ctx, self.cfg.after.volume);
            }
        }
        let Some(now) = &mut s.current else {
            s.strip(ui);
            ui.add_space(ui.available_height() * 0.3);
            ui.vertical_centered(|ui| {
                ui.spinner();
                ui.add_space(8.0);
                ui.label(format!("“{}” isn't ready yet. If this takes long, its file is damaged.", clip.title()));
                ui.add_space(8.0);
                if theme::ghost_button(ui, "Keep it and go on").clicked() {
                    press = Some(Press::Decide(Fate::Keep));
                }
                if theme::ghost_button(ui, "‹  Clips").clicked() {
                    press = Some(Press::Leave);
                }
            });
            return press.filter(|p| matches!(p, Press::Leave | Press::Back | Press::Decide(_)));
        };
        ui.horizontal(|ui| {
            let about = "Everything you decided so far counts. The rest waits on the Clips page.";
            if theme::ghost_button(ui, "‹  Clips").on_hover_text(about).clicked() {
                press = Some(Press::Leave);
            }
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::ghost_button(ui, "Edit").on_hover_text("Opens the editor (E). Sorting goes on afterwards.").clicked() {
                    press = Some(Press::Edit);
                }
                let about = format!("{} · {} · {}", clip.game(), clip.local_time(), human_size(clip.size));
                ui.label(RichText::new(about).font(mono(12.0)).color(DIM()));
                if theme::title_field(ui, &mut now.title).changed() {
                    let title = now.title.trim().to_string();
                    self.lib.update_meta(&clip.path, |m| m.title = title);
                }
            });
        });
        ui.add_space(8.0);
        s.strip(ui);
        ui.add_space(8.0);

        let place = format!("{} of {} · {}", s.at + 1, s.rows.len(), clip.title());
        let Some(now) = &mut s.current else { return press };
        if covered || matches!(press, Some(Press::Post | Press::Discord | Press::Edit | Press::Leave)) {
            now.playing.leave_full();
        } else if now.playing.is_full() {
            now.playing.over = [place, "X trash   ·   F favourite   ·   → keep   ·   ← back".into()];
        }
        if covered {
            now.playing.pause();
        } else if skip != 0.0 {
            now.playing.skip(skip, self.cfg.after.volume);
        } else if self.window_focused && std::mem::take(&mut now.waits) {
            now.playing.play(self.cfg.after.volume);
        }
        let still = self.thumb(&ctx, clip, &mut 1);
        let cover = still.as_ref().map_or(Cover::None, Cover::Still);
        let size = (ui.available_width(), (ui.available_height() - BELOW).max(120.0));
        if now.playing.show(ui, size, &mut self.cfg.after.volume, &cover) {
            self.cfg_changed = Some(Instant::now());
        }
        ui.add_space(8.0);
        let star = if clip.meta.favorite { "★ Favourite" } else { "☆ Favourite" };
        let mut buttons =
            vec![("Back", "← or Backspace", TEXT(), Press::Back), ("Trash", "X or Delete", RED(), Press::Decide(Fate::Trash))];
        buttons.extend(discord.then_some(("Discord", "D", BLUE(), Press::Discord)));
        buttons.extend(community.then_some(("Post", "P", BLUE(), Press::Post)));
        buttons.push((star, "F", PINK(), Press::Decide(Fate::Star)));
        buttons.push(("Keep", "→ or Enter", GREEN(), Press::Decide(Fate::Keep)));
        let gap = 10.0;
        let wide = (ui.available_width() - gap * (buttons.len() as f32 - 1.0)) / buttons.len() as f32;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (text, key, colour, does) in buttons {
                ui.vertical(|ui| {
                    ui.set_width(wide);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let main = does == Press::Decide(Fate::Keep);
                    let can = does != Press::Back || s.at > 0;
                    let r = if main { theme::wide_button(ui, text, colour, true) } else { theme::tall_button(ui, text, colour, can) };
                    if r.clicked() {
                        press = Some(does);
                    }
                    ui.vertical_centered(|ui| ui.label(RichText::new(key).font(mono(11.0)).color(FAINT())));
                });
            }
        });
        press
    }

    fn sorted_page(&mut self, ui: &mut egui::Ui, s: &Sorting) -> Option<Press> {
        let ctx = ui.ctx().clone();
        let covered = ctx.memory(|m| m.top_modal_layer().is_some());
        let mut press = match pressed(&ctx).0 {
            _ if covered => None,
            Some(Press::Decide(Fate::Keep)) => Some(Press::Leave),
            other => other.filter(|p| matches!(p, Press::Back | Press::Leave)),
        };
        let gone = s.with(Fate::Trash);
        let frees: u64 = self.lib.clips.iter().filter(|c| gone.contains(&c.path)).map(|c| c.size).sum();
        let reels = s.new && self.can_reel();
        s.strip(ui);
        ui.add_space(ui.available_height() * 0.16);
        let side = ((ui.available_width() - 420.0) / 2.0).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                theme::card(ui, |ui| {
                    ui.set_width(380.0);
                    ui.label(RichText::new("All sorted").font(font_bold(24.0)).color(WHITE()));
                    ui.add_space(8.0);
                    for (fate, what) in [(Fate::Keep, "kept"), (Fate::Star, "in your favourites"), (Fate::Post, "posted")] {
                        counted(ui, fate, s.with(fate).len(), what);
                    }
                    counted(ui, Fate::Trash, gone.len(), &format!("for the trash · {}", human_size(frees)));
                    if !gone.is_empty() {
                        settings::note(ui, "Nothing is trashed until you click Done. You can still go back.");
                    }
                    ui.add_space(10.0);
                    theme::button_row(ui, |ui| {
                        if theme::primary_button(ui, "Done", GREEN(), true).clicked() {
                            press = Some(Press::Leave);
                        }
                        if reels && theme::ghost_button(ui, "Highlight reel").clicked() {
                            press = Some(Press::Reel);
                        }
                        if theme::ghost_button(ui, "Back").clicked() {
                            press = Some(Press::Back);
                        }
                    });
                });
            });
        });
        press
    }
}

#[cfg(all(test, windows))]
impl Sorting {
    pub fn now(&self) -> (f64, bool) {
        self.current.as_ref().map_or((0.0, false), |c| (c.playing.at(), c.playing.is_on()))
    }
}

#[cfg(debug_assertions)]
impl App {
    pub(super) fn dev_sort(&mut self, decided: usize) -> bool {
        (self.cfg.after.plays, self.cfg.after.volume) = (false, 0);
        let all: Vec<PathBuf> = self.lib.clips.iter().filter(|c| c.meta.probe.is_some()).map(|c| c.path.clone()).collect();
        if all.len() < 4 {
            return false;
        }
        self.sort_clips(all.into_iter().rev().collect(), true);
        let Some(s) = &mut self.sorting else { return false };
        (0..decided).for_each(|i| s.decide([Fate::Keep, Fate::Trash, Fate::Star, Fate::Post][i % 4]));
        true
    }
}
