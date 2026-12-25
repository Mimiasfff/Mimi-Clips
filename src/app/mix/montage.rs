use super::*;
use crate::keep;
use crate::media::{PlayRequest, Shows, Speed};
use crate::mix::montage::{Join, Montage, MontageLook, Piece, SHORTEST, Song, loudest, sound_secs};
use crate::mix::preview::play_song;
use crate::mix::shown_part;
use serde::{Deserialize, Serialize};

const DRAFT: &str = "montage";
const CARD: Vec2 = Vec2::new(150.0, 84.0);
const GAP: f32 = 10.0;
const TRIM: f32 = 46.0;
const GRAB: f32 = 9.0;
const WIDE: u32 = 1280;
const SMALL: u32 = 300;
const LONG: f64 = 240.0;
const VIEW: f64 = 120.0;
const FROM_LONG: f64 = 30.0;
const MOSTLY: f64 = 0.6;
const MUSIC: [&str; 8] = ["mp3", "wav", "m4a", "aac", "flac", "ogg", "opus", "wma"];

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Draft {
    title: String,
    pieces: Vec<Kept>,
    song: Option<Song>,
    look: MontageLook,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    path: PathBuf,
    name: String,
    from: f64,
    to: f64,
    volume: f32,
    mark: Option<f64>,
    began: Option<f64>,
}

impl Draft {
    pub fn load() -> Option<Draft> {
        Some(keep::load::<Draft>(DRAFT)).filter(|d| !d.pieces.is_empty())
    }

    pub fn forget() {
        keep::forget(DRAFT);
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Note {
    pub mark: Option<f64>,
    pub began: Option<f64>,
    loud: Option<f64>,
    view: (f64, f64),
    waits: bool,
}

type Spot = (PathBuf, u64);

fn view_of(whole: f64, from: f64, to: f64) -> (f64, f64) {
    if whole <= LONG || to - from > VIEW * 0.8 {
        return (0.0, whole);
    }
    let start = ((from + to - VIEW) / 2.0).clamp(0.0, whole - VIEW);
    (start, start + VIEW)
}

#[derive(Clone, Copy)]
enum Grab {
    Start,
    End,
    Whole(f64),
}

#[derive(PartialEq)]
struct Cue {
    piece: usize,
    at: f64,
    film: PlayRequest,
    song: Option<(Song, f64, f32)>,
}

struct Show {
    at: f64,
    film: Player,
    song: Option<Player>,
}

impl Cue {
    fn start(&self, ctx: &egui::Context) -> Show {
        let song = self.song.as_ref().map(|(song, whole, volume)| play_song(song, self.at, *whole, *volume, ctx));
        Show { at: self.at, film: Player::start(&self.film, ctx), song }
    }
}

impl Shows for Show {
    fn film(&self) -> &Player {
        &self.film
    }

    fn begins(&self) -> f64 {
        self.at
    }
}

pub(in crate::app) struct Page {
    pub(super) made: Made,
    montage: Montage,
    notes: Vec<Note>,
    rest: Vec<(Piece, Note)>,
    pub(super) title: String,
    picked: usize,
    at: f64,
    now: Option<(usize, Player)>,
    next: Option<(usize, Player)>,
    retiring: Option<(Player, Instant)>,
    song: Option<(Player, bool)>,
    deck: Deck<Cue, Show>,
    picture: Option<TextureHandle>,
    carried: Option<usize>,
    grab: Option<Grab>,
    peaks: HashMap<Spot, Vec<f32>>,
    hearing: Option<(Spot, Work<Vec<f32>>)>,
    tiles: HashMap<Spot, Option<TextureHandle>>,
    drawing: Option<(Spot, Work<RgbaFrame>)>,
    pub(super) short: Option<f64>,
    waking: Option<Work<Vec<(Piece, Note)>>>,
    tune: Option<Work<Song>>,
    trouble: String,
    kept: Draft,
    looked: Instant,
}

impl Page {
    pub fn has(&self, clip: &Path) -> bool {
        self.montage.pieces.iter().any(|p| p.film.path == clip)
    }

    pub fn new(look: MontageLook, ctx: &egui::Context) -> Page {
        Page {
            made: Made::default(),
            montage: Montage { pieces: vec![], song: None, look },
            notes: vec![],
            rest: vec![],
            title: "Montage".into(),
            picked: 0,
            at: 0.0,
            now: None,
            next: None,
            retiring: None,
            song: None,
            deck: Deck::new(ctx),
            picture: None,
            carried: None,
            grab: None,
            peaks: HashMap::new(),
            hearing: None,
            tiles: HashMap::new(),
            drawing: None,
            short: None,
            waking: None,
            tune: None,
            trouble: String::new(),
            kept: Draft::default(),
            looked: Instant::now(),
        }
    }

    fn of(draft: Draft, known: HashMap<PathBuf, Probe>, ctx: &egui::Context) -> Page {
        let mut page = Page::new(draft.look.clone(), ctx);
        (page.title, page.montage.song) = (draft.title.clone(), draft.song.clone());
        page.kept = draft.clone();
        page.waking = Some(Work::start(ctx, move |_, _| {
            let part = |k: Kept| {
                let probe = known.get(&k.path).cloned().or_else(|| media::probe(&k.path)).filter(|_| k.path.is_file())?;
                let mut piece = Piece { film: Film { path: k.path, probe }, name: k.name, from: k.from, to: k.to, volume: k.volume };
                piece.trim(k.from, k.to);
                let view = view_of(piece.film.secs(), piece.from, piece.to);
                Some((piece, Note { mark: k.mark, began: k.began, view, ..Default::default() }))
            };
            Ok(draft.pieces.into_iter().filter_map(part).collect())
        }));
        page
    }

    fn draft(&self) -> Draft {
        let kept = self.montage.pieces.iter().zip(&self.notes).map(|(p, n)| Kept {
            path: p.film.path.clone(),
            name: p.name.clone(),
            from: p.from,
            to: p.to,
            volume: p.volume,
            mark: n.mark,
            began: n.began,
        });
        Draft { title: self.title.clone(), pieces: kept.collect(), song: self.montage.song.clone(), look: self.montage.look.clone() }
    }

    pub fn is_empty(&self) -> bool {
        self.montage.pieces.is_empty()
    }

    pub fn add(&mut self, film: Film, name: String, mark: Option<f64>, began: Option<f64>) {
        self.stop();
        let to = film.secs();
        self.montage.pieces.push(Piece { film, name, from: 0.0, to, volume: 1.0 });
        self.notes.push(Note { mark, began, view: (0.0, to), ..Default::default() });
        if let Some(secs) = self.short {
            self.shorten(self.notes.len() - 1, secs);
        }
    }

    pub fn add_part(&mut self, (film, name): (Film, String), pick: &crate::mix::reel::Pick, began: f64, inside: bool) {
        self.stop();
        let mut piece = Piece { film, name, from: 0.0, to: 0.0, volume: 1.0 };
        piece.trim(pick.from, pick.to);
        let view = view_of(piece.film.secs(), piece.from, piece.to);
        let note = Note { mark: pick.mark, began: Some(began), loud: None, view, waits: pick.mark.is_none() };
        if inside {
            self.montage.pieces.push(piece);
            self.notes.push(note);
        } else {
            self.rest.push((piece, note));
        }
    }

    pub fn shows(&self, pick: &crate::mix::reel::Pick) -> bool {
        let all = self.montage.pieces.iter().chain(self.rest.iter().map(|r| &r.0)).filter(|p| p.film.path == pick.path);
        let same = |p: &Piece| p.to.min(pick.to) - p.from.max(pick.from) > pick.secs().min(p.secs()) / 2.0;
        all.into_iter().any(|p| pick.mark.is_none() || same(p))
    }

    fn add_rest(&mut self) {
        let (pieces, notes): (Vec<Piece>, Vec<Note>) = self.rest.drain(..).unzip();
        self.montage.pieces.extend(pieces);
        self.notes.extend(notes);
        self.oldest_first();
    }

    pub fn stop(&mut self) {
        (self.now, self.next, self.song) = (None, None, None);
        self.deck.leave();
    }

    fn request(&self, i: usize, from: f64) -> PlayRequest {
        let p = &self.montage.pieces[i];
        PlayRequest {
            path: p.film.path.clone(),
            start: from,
            end: p.from + p.secs(),
            speed: Speed::Normal,
            width: WIDE,
            src: p.film.probe.clone(),
            fps: p.film.probe.fps,
            volumes: self.volumes(i),
            duck: None,
        }
    }

    fn cue(&self) -> Option<Cue> {
        let whole = self.montage.secs();
        let at = if self.at >= whole - 0.1 { 0.0 } else { self.at };
        let (piece, from) = self.montage.at(at)?;
        let song = self.montage.song.clone().map(|s| (s, whole, self.montage.look.song_volume));
        Some(Cue { piece, at, film: self.request(piece, from), song })
    }

    fn still(&self) -> Picture {
        let (i, t) = self.montage.at(self.at).unwrap_or_else(|| {
            let last = self.montage.pieces.len() - 1;
            (last, (self.montage.pieces[last].to - 0.05).max(0.0))
        });
        let film = &self.montage.pieces[i].film;
        media::still_at(&film.path, t, WIDE, &film.probe)
    }

    fn volumes(&self, i: usize) -> Vec<f32> {
        let p = &self.montage.pieces[i];
        vec![p.volume * self.montage.look.clips_volume; p.film.probe.audio_streams]
    }

    fn play(&mut self) {
        (self.now, self.next, self.song) = (None, None, None);
        if let Some(cue) = self.cue() {
            let show = self.deck.play(&cue, Cue::start);
            self.at = cue.at;
            self.now = Some((cue.piece, show.film));
            self.song = show.song.map(|s| (s, false));
        }
    }

    fn toggle(&mut self) {
        if self.now.is_some() { self.stop() } else { self.play() }
    }

    fn seek(&mut self, t: f64) {
        self.at = t.clamp(0.0, self.montage.secs());
        if self.now.is_some() {
            self.play();
        }
    }

    fn show_piece(&mut self, i: usize) {
        self.picked = i;
        self.seek(self.montage.begins(i));
    }

    fn update(&mut self, ctx: &egui::Context) {
        self.poll(ctx);
        if self.retiring.as_ref().is_some_and(|r| r.1.elapsed() > Duration::from_millis(300)) {
            self.retiring = None;
        }
        let Some((i, player)) = &self.now else {
            if !self.is_empty() {
                let (cue, still) = (self.cue(), self.still());
                if let Some((_, f)) = self.deck.rest(self.at, cue, Cue::start, still) {
                    show_frame(ctx, &mut self.picture, "montage", f);
                }
            }
            return;
        };
        let (i, last) = (*i, self.montage.pieces.len() - 1);
        if let Some((t, f)) = player.take_frame() {
            self.at = self.montage.begins(i) + t - self.montage.pieces[i].from;
            self.picked = i;
            show_frame(ctx, &mut self.picture, "montage", f);
        }
        player.set_volumes(&self.volumes(i));
        if let Some((song, set)) = &mut self.song {
            if !*set && let Some(at) = player.wall_time_of(player.start_pos) {
                song.schedule(at);
                *set = true;
            }
            song.take_frame();
            song.set_volumes(&[self.montage.look.song_volume]);
        }
        if self.next.is_none()
            && i < last
            && let Some(at) = player.wall_time_of(self.montage.pieces[i].from + self.montage.pieces[i].secs())
            && at.saturating_duration_since(Instant::now()) < Duration::from_millis(media::CUT_PREROLL_MS)
        {
            self.next = Some((i + 1, Player::start(&self.request(i + 1, self.montage.pieces[i + 1].from), ctx)));
            self.next.iter().for_each(|(_, n)| n.schedule(at));
        }
        ctx.request_repaint_after(player.next_change());
        if player.is_finished() {
            if self.next.is_some() {
                self.retiring = self.now.take().map(|(_, p)| (p, Instant::now()));
                self.now = self.next.take();
            } else {
                self.stop();
                self.at = self.montage.begins(i + 1);
                if i < last {
                    self.play();
                }
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(back) = self.waking.as_ref().and_then(Work::take) {
            self.waking = None;
            let (pieces, notes): (Vec<Piece>, Vec<Note>) = back.unwrap_or_default().into_iter().unzip();
            self.montage.pieces.splice(0..0, pieces);
            self.notes.splice(0..0, notes);
        }
        if let Some(done) = self.hearing.as_ref().and_then(|h| h.1.take())
            && let Some((spot, _)) = self.hearing.take()
        {
            let peaks = done.unwrap_or_default();
            for i in (0..self.notes.len()).filter(|i| self.heard_at(*i) == spot).collect::<Vec<_>>() {
                let (from, to) = self.notes[i].view;
                let note = &mut self.notes[i];
                note.loud = note.loud.or_else(|| loudest(&peaks, to - from).map(|t| from + t));
                if std::mem::take(&mut note.waits)
                    && let Some(secs) = self.short
                {
                    self.shorten(i, secs);
                }
            }
            self.peaks.insert(spot, peaks);
        }
        if self.hearing.is_none() {
            let all = std::iter::once(self.picked).chain(0..self.notes.len()).filter(|i| *i < self.notes.len());
            let new = all.map(|i| (i, self.heard_at(i))).find(|(_, spot)| !self.peaks.contains_key(spot));
            if let Some((i, spot)) = new {
                let (film, view) = (self.montage.pieces[i].film.clone(), self.notes[i].view);
                self.hearing = Some((spot, Work::start(ctx, move |_, _| Ok(media::loudness(&film.path, &film.probe, view)))));
            }
        }
        if let Some(done) = self.drawing.as_ref().and_then(|d| d.1.take())
            && let Some((spot, _)) = self.drawing.take()
        {
            let small = done.ok().map(|f| ctx.load_texture("montage-part", f.image(), egui::TextureOptions::LINEAR));
            self.tiles.insert(spot, small);
        }
        if self.drawing.is_none() && self.grab.is_none() {
            let new = (0..self.notes.len()).filter_map(|i| Some((i, self.tile_at(i)?))).find(|(_, spot)| !self.tiles.contains_key(spot));
            if let Some((i, spot)) = new {
                let (film, t) = (self.montage.pieces[i].film.clone(), spot.1 as f64);
                let work = Work::start(ctx, move |_, _| media::frame_at(&film.path, t, SMALL, &film.probe).ok_or_else(String::new));
                self.drawing = Some((spot, work));
            }
        }
    }

    fn heard_at(&self, i: usize) -> Spot {
        (self.montage.pieces[i].film.path.clone(), self.notes[i].view.0.to_bits())
    }

    fn tile_at(&self, i: usize) -> Option<Spot> {
        let p = &self.montage.pieces[i];
        let middle = self.notes[i].mark.filter(|m| (p.from..p.to).contains(m)).unwrap_or(p.from + p.secs() / 2.0);
        (p.secs() < p.film.secs() * MOSTLY).then(|| (p.film.path.clone(), middle as u64))
    }

    fn look_near(&mut self, i: usize) {
        let p = &self.montage.pieces[i];
        self.notes[i].view = view_of(p.film.secs(), p.from, p.to);
    }

    fn shorten(&mut self, i: usize, secs: f64) {
        let (p, note) = (&mut self.montage.pieces[i], &mut self.notes[i]);
        let middle = note.mark.or(note.loud);
        note.waits = middle.is_none() && !self.peaks.contains_key(&(p.film.path.clone(), note.view.0.to_bits()));
        p.keep_around(middle.unwrap_or(p.film.secs() - secs * 0.35), secs);
        if !note.waits {
            self.look_near(i);
        }
    }

    fn shorten_all(&mut self, secs: Option<f64>) {
        self.stop();
        self.short = secs;
        for i in 0..self.notes.len() {
            let long = self.montage.pieces[i].film.secs() > LONG;
            match (secs, self.notes[i].mark) {
                (Some(s), _) => self.shorten(i, s),
                (None, Some(_)) if long => self.shorten(i, FROM_LONG),
                (None, _) => {
                    self.montage.pieces[i].trim(0.0, f64::MAX);
                    self.look_near(i);
                }
            }
        }
        self.at = self.montage.begins(self.picked);
    }

    fn take_out(&mut self, i: usize) {
        self.stop();
        self.montage.pieces.remove(i);
        self.notes.remove(i);
        self.picked = self.picked.min(self.notes.len().saturating_sub(1));
        self.at = self.montage.begins(self.picked);
    }

    fn put(&mut self, from: usize, to: usize) {
        let to = if to > from { to - 1 } else { to };
        if to == from {
            return;
        }
        self.stop();
        let (piece, note) = (self.montage.pieces.remove(from), self.notes.remove(from));
        self.montage.pieces.insert(to, piece);
        self.notes.insert(to, note);
        self.picked = to;
        self.at = self.montage.begins(to);
    }

    fn oldest_first(&mut self) {
        self.stop();
        let file = |p: &Piece| std::fs::metadata(&p.film.path).and_then(|m| m.modified()).ok();
        let ended = |p: &Piece| file(p)?.duration_since(std::time::UNIX_EPOCH).ok().map(|t| t.as_secs_f64());
        let began = |p: &Piece, n: &Note| n.began.or_else(|| Some(ended(p)? - p.film.secs())).unwrap_or(0.0) + p.from;
        let all = self.montage.pieces.drain(..).zip(self.notes.drain(..));
        let mut all: Vec<(f64, (Piece, Note))> = all.map(|(p, n)| (began(&p, &n), (p, n))).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        (self.montage.pieces, self.notes) = all.into_iter().map(|x| x.1).unzip();
        (self.picked, self.at) = (0, 0.0);
    }

    fn preview(&mut self, ui: &mut egui::Ui, below: f32) {
        let (frame, resp) = screen(ui, self.montage.size(), below);
        if let Some(t) = &self.picture {
            let (at, uv) = shown_part(frame, t.resolution_vec2(), self.montage.look.fills);
            ui.painter().image(t.id(), at, uv, Color32::WHITE);
        }
        let dark = self.montage.dark(self.at);
        if dark > 0.0 {
            ui.painter().rect_filled(frame, 0.0, Color32::from_black_alpha((dark * 255.0) as u8));
        }
        theme::stroke_rect(ui.painter(), frame, 0, Stroke::new(1.0, LINE()));
        if resp.hovered() && self.now.is_none() {
            ui.painter().circle_filled(frame.center(), 32.0, Color32::from_black_alpha(160));
            icons::paint(ui.painter(), Icon::Play, frame.center() + Vec2::new(3.0, 0.0), 26.0, theme::on_dark());
        }
        if resp.clicked() {
            self.toggle();
        }
    }

    fn trim_bar(&mut self, ui: &mut egui::Ui) {
        let Some(p) = self.montage.pieces.get(self.picked) else { return };
        let (from, to, (begin, end)) = (p.from, p.from + p.secs(), self.notes[self.picked].view);
        let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
        let words = format!("{}  ·  {} to {}", media::human_time(to - from), media::clock(from), media::clock(to));
        let words = ui.painter().text(line.right_center(), egui::Align2::RIGHT_CENTER, words, mono(12.0), DIM());
        theme::one_line(ui.painter(), line.left_center(), &p.name, font_semi(13.0), WHITE(), words.left() - line.left() - 16.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), TRIM), Sense::click_and_drag());
        theme::named(&resp, "Which part of the clip is used");
        let x_of = |t: f64| rect.left() + ((t - begin) / (end - begin)) as f32 * rect.width();
        let t_of = |x: f32| begin + f64::from((x - rect.left()) / rect.width()) * (end - begin);
        let mut painter = ui.painter().clone();
        painter.set_clip_rect(rect.expand2(Vec2::new(8.0, 14.0)));
        painter.rect_filled(rect, theme::corner(R_SM), BG2());
        let used = Rect::from_x_y_ranges(x_of(from)..=x_of(to), rect.y_range());
        painter.rect_filled(used, theme::corner(R_SM), BLUE().gamma_multiply(0.22));
        if let Some(peaks) = self.peaks.get(&self.heard_at(self.picked)).filter(|p| !p.is_empty()) {
            for n in 0..(rect.width() / 3.0) as usize {
                let x = rect.left() + n as f32 * 3.0 + 1.5;
                let at = ((x - rect.left()) / rect.width() * peaks.len() as f32) as usize;
                let high = peaks[at.min(peaks.len() - 1)].sqrt() * (TRIM - 10.0) / 2.0;
                let ink = if used.x_range().contains(x) { BLUE() } else { FAINT() };
                let c = rect.center().y;
                painter.line_segment([Pos2::new(x, c - high.max(0.5)), Pos2::new(x, c + high.max(0.5))], Stroke::new(1.6, ink));
            }
        }
        if let Some(mark) = self.notes[self.picked].mark {
            painter.line_segment([Pos2::new(x_of(mark), rect.top()), Pos2::new(x_of(mark), rect.bottom())], Stroke::new(1.5, PINK()));
        }
        theme::stroke_rect(&painter, used, R_SM, Stroke::new(2.0, WHITE()));
        for x in [used.left(), used.right()] {
            let grip = Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::new(5.0, 20.0));
            painter.rect_filled(grip, theme::corner(3), WHITE());
        }
        if let Some((_, t)) = self.montage.at(self.at).filter(|x| x.0 == self.picked) {
            theme::draw_playhead(&painter, x_of(t), rect.y_range());
        }
        let near = |x: f32| match ((x - used.left()).abs(), (x - used.right()).abs()) {
            (a, b) if a.min(b) > GRAB => used.x_range().contains(x).then(|| Grab::Whole(t_of(x) - from)),
            (a, b) => Some(if a < b { Grab::Start } else { Grab::End }),
        };
        match self.grab.or_else(|| resp.hover_pos().and_then(|at| near(at.x))) {
            Some(Grab::Whole(_)) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
            Some(_) => ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal),
            None => {}
        }
        if resp.drag_started() {
            self.grab = ui.input(|i| i.pointer.press_origin()).and_then(|at| near(at.x));
            self.stop();
        }
        if let (Some(grab), Some(at)) = (self.grab, resp.interact_pointer_pos()) {
            let (t, p) = (t_of(at.x).clamp(begin, end), &mut self.montage.pieces[self.picked]);
            self.notes[self.picked].waits = false;
            match grab {
                Grab::Start => p.trim(t.min(to - SHORTEST), to),
                Grab::End => p.trim(from, t),
                Grab::Whole(off) => {
                    let start = (t - off).clamp(begin, (end - (to - from)).max(begin));
                    p.trim(start, start + to - from);
                }
            }
            let begins = self.montage.begins(self.picked);
            let secs = self.montage.pieces[self.picked].secs();
            self.at = if matches!(grab, Grab::End) { begins + secs - 0.05 } else { begins };
        } else if resp.clicked()
            && let Some(at) = resp.interact_pointer_pos()
            && used.x_range().contains(at.x)
        {
            self.seek(self.montage.begins(self.picked) + t_of(at.x) - from);
        }
        if resp.drag_stopped() {
            self.grab = None;
            let p = &self.montage.pieces[self.picked];
            if (p.from - begin).min(end - p.to) < VIEW * 0.1 {
                self.look_near(self.picked);
            }
        }
    }

    fn clips_card(&mut self, ui: &mut egui::Ui, reels: bool) -> Option<Adds> {
        let mut add = None;
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, "Clips");
            ui.horizontal(|ui| {
                if theme::ghost_button(ui, "+ Add clips").clicked() {
                    add = Some(Adds::Clips);
                }
                let order = theme::ghost_button_if(ui, self.notes.len() > 1, "Oldest first");
                if order.on_hover_text("Puts them in the order you recorded them").clicked() {
                    self.oldest_first();
                }
            });
            if reels || !self.rest.is_empty() {
                ui.horizontal(|ui| {
                    if reels {
                        theme::menu(ui, "+ Highlights", "+ Highlights", |ui| {
                            for (label, since) in Since::ALL {
                                if ui.button(label).clicked() {
                                    add = Some(Adds::Highlights(since));
                                }
                            }
                        });
                    }
                    let (n, tip) = (self.rest.len(), "Moments that didn't fit into the length you picked in the settings");
                    let more = if n == 1 { "+ 1 more moment".into() } else { format!("+ {n} more moments") };
                    if n > 0 && theme::ghost_button(ui, &more).on_hover_text(tip).clicked() {
                        self.add_rest();
                    }
                });
            }
            ui.add_space(4.0);
            ui.label("Shorten them all to");
            let now = self.short;
            theme::segments(ui, |ui| {
                for (secs, label) in [(Some(5.0), "5 s"), (Some(10.0), "10 s"), (Some(15.0), "15 s"), (None, "Whole clips")] {
                    if ui.selectable_label(now == secs, label).clicked() {
                        self.shorten_all(secs);
                    }
                }
            });
            settings::note(
                ui,
                "Keeps the part around your marker, or the loudest part. You can still change every clip under the preview.",
            );
        });
        add
    }

    fn picked_card(&mut self, ui: &mut egui::Ui) {
        let i = self.picked;
        let Some(p) = self.montage.pieces.get_mut(i) else { return };
        let mut out = false;
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, &format!("Clip {}", i + 1));
            settings::note(ui, &p.name);
            if p.film.probe.audio_streams > 0 {
                volume(ui, "Sound", &mut p.volume, 1.5);
            }
            out = theme::ghost_button(ui, "Take it out").on_hover_text("Only out of the montage. The clip stays. (Del)").clicked();
        });
        ui.add_space(4.0);
        if out {
            self.take_out(i);
        }
    }

    fn song_card(&mut self, ui: &mut egui::Ui) {
        if let Some(done) = self.tune.as_ref().and_then(Work::take) {
            self.tune = None;
            self.stop();
            match done {
                Ok(song) => self.montage.song = Some(song),
                Err(e) => self.trouble = e,
            }
        }
        let (mut pick, mut drop, mut again) = (false, false, false);
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, "Song");
            if self.tune.is_some() {
                ui.spinner();
                return;
            }
            if !self.trouble.is_empty() {
                ui.label(RichText::new(hide::text(&self.trouble)).color(RED()));
            }
            let Some(song) = &mut self.montage.song else {
                pick = theme::ghost_button(ui, "Pick a song…").clicked();
                settings::note(ui, "Any MP3, WAV, FLAC or other sound file. If you post the montage, use music you're allowed to use.");
                return;
            };
            let name = song.path.file_stem().map_or_default(|n| n.to_string_lossy().into_owned());
            ui.label(RichText::new(format!("{name} · {}", media::clock(song.secs))).color(WHITE()));
            ui.horizontal(|ui| {
                ui.label(RichText::new("Starts at").color(DIM()));
                let field = egui::DragValue::new(&mut song.from).speed(0.1).range(0.0..=(song.secs - 1.0).max(0.0)).fixed_decimals(1);
                let resp = ui.add(field.suffix(" s")).on_hover_text("Skips the beginning of the song. Drag it or type it.");
                again = resp.drag_stopped() || resp.lost_focus();
            });
            volume(ui, "Song", &mut self.montage.look.song_volume, 1.0);
            volume(ui, "Clips", &mut self.montage.look.clips_volume, 1.0);
            ui.horizontal(|ui| {
                pick = theme::ghost_button(ui, "Another one…").clicked();
                drop = theme::ghost_button(ui, "No song").clicked();
            });
        });
        if drop {
            self.stop();
            self.montage.song = None;
            self.montage.look.clips_volume = 1.0;
        }
        if again && self.now.is_some() {
            self.play();
        }
        if pick && let Some(path) = rfd::FileDialog::new().set_title("Pick a song").add_filter("Music", &MUSIC).pick_file() {
            self.take_song(path, ui.ctx());
        }
    }

    fn take_song(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.trouble.clear();
        self.tune = Some(Work::start(ctx, move |_, _| {
            let secs = sound_secs(&path).ok_or("There's no sound in that file.")?;
            Ok(Song { path, secs, from: 0.0 })
        }));
    }

    fn look_card(&mut self, ui: &mut egui::Ui) {
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::card_title(ui, "How it looks");
            let look = &mut self.montage.look;
            shape_choice(ui, &mut look.shape, &mut look.fills);
            ui.label("Between clips");
            theme::segments(ui, |ui| {
                ui.selectable_value(&mut look.join, Join::Cut, "Straight cut");
                ui.selectable_value(&mut look.join, Join::Fade, "Fade to black");
            });
        });
    }
}

fn volume(ui: &mut egui::Ui, name: &str, value: &mut f32, most: f32) {
    ui.horizontal(|ui| {
        ui.add_sized(Vec2::new(44.0, 18.0), egui::Label::new(RichText::new(name).color(DIM())).halign(Align::Min));
        let resp = ui.add(egui::Slider::new(value, 0.0..=most).show_value(false));
        theme::named(&resp, &format!("Volume: {name}"));
        let says = if *value < 0.005 { "off".to_string() } else { format!("{:.0} %", *value * 100.0) };
        ui.label(RichText::new(says).font(mono(12.0)).color(DIM()));
    });
}

impl App {
    pub(super) fn wake_montage(&mut self) {
        if self.mix.montage.is_none()
            && let Some(draft) = self.mix.draft.take()
        {
            let ours = |c: &&Clip| draft.pieces.iter().any(|k| k.path == c.path);
            let known = self.lib.clips.iter().filter(ours).filter_map(|c| Some((c.path.clone(), c.meta.probe.clone()?))).collect();
            self.mix.montage = Some(Page::of(draft, known, &self.ctx));
        }
    }

    pub(super) fn keep_montage(&mut self) {
        let Some(page) = &mut self.mix.montage else { return };
        if page.looked.elapsed() < Duration::from_secs(1) || page.waking.is_some() {
            return;
        }
        page.looked = Instant::now();
        let now = page.draft();
        if now != page.kept {
            if now.pieces.is_empty() {
                Draft::forget()
            } else {
                keep::save(DRAFT, &now)
            }
            page.kept = now;
        }
    }

    fn strip(&mut self, ui: &mut egui::Ui, page: &mut Page) {
        let (mut show, mut out, mut place) = (None, None, None);
        let area = egui::ScrollArea::horizontal().id_salt("montage-strip").auto_shrink([false, true]);
        area.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let pointer = ui.input(|i| i.pointer.latest_pos());
                let mut budget = 3;
                for i in 0..page.notes.len() {
                    let piece = page.montage.pieces[i].clone();
                    let (r, resp) = ui.allocate_exact_size(CARD, Sense::click_and_drag());
                    theme::named(&resp, &format!("Clip {}: {}", i + 1, piece.name));
                    let p = ui.painter();
                    p.rect_filled(r, theme::corner(R_SM), BG3());
                    let own = page.tile_at(i).and_then(|spot| page.tiles.get(&spot).cloned().flatten());
                    let clip = self.lib.clips.iter().find(|c| own.is_none() && c.path == piece.film.path).cloned();
                    match own.or_else(|| clip.and_then(|c| self.thumb(ui.ctx(), &c, &mut budget))) {
                        Some(t) => egui::Image::new(&t).corner_radius(theme::corner(R_SM)).paint_at(ui, r),
                        None => icons::paint(p, Icon::Film, r.center(), 22.0, DIM()),
                    }
                    let foot = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 24.0), r.max);
                    theme::vgradient(p, foot, Color32::TRANSPARENT, Color32::from_black_alpha(190));
                    let words = |at, side, text: String| _ = p.text(at, side, text, font_bold(12.0), theme::on_dark());
                    words(r.left_bottom() + Vec2::new(8.0, -5.0), egui::Align2::LEFT_BOTTOM, (i + 1).to_string());
                    words(r.right_bottom() + Vec2::new(-8.0, -5.0), egui::Align2::RIGHT_BOTTOM, media::human_time(piece.secs()));
                    let on = page.picked == i;
                    let edge = if on { Stroke::new(3.0, PINK()) } else { Stroke::new(1.0, LINE()) };
                    theme::stroke_rect(p, r, R_SM, edge);
                    if let Some((_, t)) = page.montage.at(page.at).filter(|x| x.0 == i && page.now.is_some()) {
                        let x = r.left() + ((t - piece.from) / piece.secs()) as f32 * r.width();
                        p.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], Stroke::new(2.0, theme::playhead()));
                    }
                    if resp.drag_started() {
                        page.carried = Some(i);
                    }
                    if page.carried == Some(i) {
                        p.rect_filled(r, theme::corner(R_SM), Color32::from_black_alpha(120));
                    }
                    if page.carried.is_some()
                        && let Some(at) = pointer
                    {
                        let last = i + 1 == page.notes.len();
                        if place.is_none() && at.x < r.center().x {
                            place = Some((i, r.left() - GAP / 2.0));
                        } else if place.is_none() && last {
                            place = Some((i + 1, r.right() + GAP / 2.0));
                        }
                    }
                    if resp.on_hover_text(format!("{}\nDrag it to another place", piece.name)).clicked() {
                        show = Some(i);
                    }
                }
                if budget == 0 {
                    ui.ctx().request_repaint();
                }
                if let (Some(from), Some((to, x))) = (page.carried, place) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    let y = ui.min_rect().y_range();
                    ui.painter().line_segment([Pos2::new(x, y.min), Pos2::new(x, y.max)], Stroke::new(3.0, PINK()));
                    if let Some(at) = pointer {
                        ui.scroll_to_rect(Rect::from_center_size(at, Vec2::new(80.0, 1.0)), None);
                    }
                    if ui.input(|i| i.pointer.any_released()) {
                        out = Some((from, to));
                    }
                }
            });
        });
        if let Some((from, to)) = out {
            page.put(from, to);
        } else if let Some(i) = show {
            page.show_piece(i);
        }
        if !ui.input(|i| i.pointer.any_down()) {
            page.carried = None;
        }
    }

    fn montage_stage(&mut self, ui: &mut egui::Ui, page: &mut Page) -> bool {
        if page.is_empty() {
            let mut add = false;
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.35);
                if page.waking.is_some() {
                    ui.spinner();
                    settings::note(ui, "Getting your montage back…");
                    return;
                }
                ui.label(RichText::new("No clips in it yet").font(font_semi(18.0)).color(WHITE()));
                ui.add_space(8.0);
                add = theme::primary_button(ui, "Add clips", PINK(), true).clicked();
            });
            return add;
        }
        page.preview(ui, 52.0 + CARD.y + 16.0 + TRIM + 64.0);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if theme::play_button(ui, page.now.is_some()).clicked() {
                page.toggle();
            }
            ui.add_space(6.0);
            let whole = page.montage.secs();
            ui.label(RichText::new(format!("{} / {}", media::clock(page.at), media::clock(whole))).font(mono(14.0)));
        });
        ui.add_space(8.0);
        self.strip(ui, page);
        ui.add_space(8.0);
        page.trim_bar(ui);
        false
    }

    pub(in crate::app) fn montage_view(&mut self, ui: &mut egui::Ui) {
        self.wake_montage();
        let Some(mut page) = self.mix.montage.take() else {
            self.view = View::Library;
            return;
        };
        let ctx = ui.ctx().clone();
        page.update(&ctx);
        if self.mix.picker.is_none() && self.mix.leaving.is_none() {
            let (space, to) = keys(&ctx, page.at, page.montage.secs());
            if space {
                page.toggle();
            }
            if let Some(t) = to {
                page.seek(t);
                page.picked = page.montage.at(page.at).map_or(page.picked, |x| x.0);
            }
            if !ctx.egui_wants_keyboard_input() && !page.is_empty() && ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                page.take_out(page.picked);
            }
        }
        let ((w, h), n) = (page.montage.size(), page.notes.len());
        let clips = if n == 1 { "1 clip".into() } else { format!("{n} clips") };
        let leave = head(ui, &mut page.title, &format!("{clips} · {w}×{h} · {}", media::human_time(page.montage.secs())));
        let (before, now) = (page.montage.look.clone(), page.made.out.as_ref().and_then(|o| self.mix_status(o)));
        let (mut ask, mut add, reels) = (None, None, self.cfg.mix.highlights);
        let mut made = std::mem::take(&mut page.made);
        let why_not = page.is_empty().then_some("Add some clips first");
        panels(
            ui,
            "montage",
            |ui| ask = make_box(ui, &made, now, "Make the montage", why_not),
            |ui| {
                add = page.clips_card(ui, reels);
                ui.add_space(4.0);
                page.picked_card(ui);
                page.song_card(ui);
                ui.add_space(4.0);
                page.look_card(ui);
            },
        );
        egui::CentralPanel::no_frame().show(ui, |ui| {
            theme::click_ends_typing(ui);
            if self.montage_stage(ui, &mut page) {
                add = Some(Adds::Clips);
            }
        });
        if page.montage.look != before {
            self.cfg.mix.montage_look = page.montage.look.clone();
            self.cfg_changed = Some(Instant::now());
        }
        if self.answer(&mut made, ask) {
            page.stop();
            made = Made { out: self.make_montage(&page), clip: None };
        }
        page.made = made;
        let unsaved = !page.is_empty() && page.made.clip.is_none();
        self.mix.montage = Some(page);
        match add {
            Some(Adds::Clips) => self.pick_for(Kind::Montage),
            Some(Adds::Highlights(since)) => self.add_highlights(since),
            None => {}
        }
        if let Some(how) = leave {
            self.leave(Kind::Montage, &how, unsaved);
        }
    }

    fn make_montage(&mut self, page: &Page) -> Option<PathBuf> {
        let montage = page.montage.clone();
        let films: Vec<&Film> = montage.pieces.iter().map(|p| &p.film).collect();
        let q = self.mix_quality(montage.size(), &films)?;
        let (needs, title) = (q.bytes(montage.secs()) * 2, title_of(&page.title, "Montage"));
        let ours = |p: &Piece| self.lib.clips.iter().find(|c| c.path == p.film.path);
        let clips: Vec<Option<&Clip>> = montage.pieces.iter().map(ours).collect();
        let first = clips[0].filter(|f| clips.iter().all(|c| c.is_some_and(|c| c.meta.game == f.meta.game)));
        let folder = first.map_or_else(|| self.cfg.clips_dir.clone(), |c| self.folder_for(c));
        let meta = ClipMeta { game: first.map_or_default(|c| c.meta.game.clone()), ..share::named(&title) };
        self.start_mix(&title, (folder, meta), needs, |out, ctx| crate::mix::montage::start(montage, q, out, ctx))
    }
}

#[cfg(all(test, windows))]
impl Page {
    pub fn strip(&self) -> Vec<(String, f64, f64)> {
        self.montage.pieces.iter().map(|p| (p.name.clone(), p.from, p.to)).collect()
    }

    pub fn now(&self) -> (f64, bool) {
        (self.at, self.now.is_some())
    }

    pub fn sing(&mut self, path: &Path, ctx: &egui::Context) {
        self.take_song(path.into(), ctx);
    }
}
