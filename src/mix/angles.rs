use super::{Film, Quality, Shape, fitted, frame_size, quiet, seconds};
use crate::config::Corner;
use crate::encoders::Encoder;
use crate::export::{self, Job, Scratch, Work, even, output_size};
use crate::overlay::{Canvas, straight};
use crate::theme;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const MOST: usize = 4;
const TAIL: f64 = 0.2;
const SHORTEST: f64 = 0.3;

#[derive(Clone, Debug)]
pub struct Angle {
    pub film: Film,
    pub name: String,
    pub ahead: f64,
    pub volume: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    #[default]
    Side,
    Big,
    Switch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AngleLook {
    pub layout: Layout,
    pub shape: Shape,
    pub fills: bool,
    pub corner: Corner,
    pub names: bool,
    pub follow: bool,
}

impl Default for AngleLook {
    fn default() -> Self {
        AngleLook { layout: Layout::Side, shape: Shape::Wide, fills: true, corner: Corner::TopRight, names: true, follow: false }
    }
}

#[derive(Clone, Debug)]
pub struct Angles {
    pub all: Vec<Angle>,
    pub look: AngleLook,
    pub main: usize,
    pub cuts: Vec<(f64, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub skip: f64,
    pub wait: f64,
    pub take: f64,
    pub over: bool,
}

pub fn window(ahead: f64, secs: f64, from: f64, len: f64) -> Window {
    let begin = from + ahead;
    if begin > secs - TAIL {
        Window { skip: secs - TAIL, wait: 0.0, take: TAIL, over: true }
    } else if begin < 0.0 {
        let wait = (-begin).min(len);
        Window { skip: 0.0, wait, take: (len - wait).max(TAIL), over: wait >= len }
    } else {
        Window { skip: begin, wait: 0.0, take: len, over: false }
    }
}

pub fn tag(p: &egui::Painter, corner: Pos2, name: &str, letters: f32) -> Rect {
    let words = p.layout_no_wrap(name.to_string(), theme::font_bold(letters), Color32::WHITE);
    let pad = Vec2::new(letters * 0.55, letters * 0.3);
    let size = words.size() + pad * 2.0;
    let rect = Rect::from_min_size(corner - Vec2::new(0.0, size.y), size);
    p.rect_filled(rect, size.y * 0.3, Color32::from_black_alpha(170));
    p.galley(rect.min + pad, words, Color32::WHITE);
    rect
}

struct Tag {
    file: Scratch,
    at: (i32, i32),
}

impl Angles {
    pub fn secs(&self) -> f64 {
        self.all[0].film.secs()
    }

    pub fn size(&self) -> (u32, u32) {
        frame_size(self.look.shape, &[&self.all[0].film])
    }

    fn order(&self) -> Vec<usize> {
        let main = self.main.min(self.all.len() - 1);
        std::iter::once(main).chain((0..self.all.len()).filter(|i| *i != main)).collect()
    }

    pub fn places(&self) -> Vec<(usize, Rect)> {
        let (order, tall) = (self.order(), self.look.shape == Shape::Tall);
        let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
        let whole = at(0.0, 0.0, 1.0, 1.0);
        let spots: Vec<Rect> = match (self.look.layout, order.len()) {
            (_, 1) => vec![whole],
            (Layout::Switch, n) => return (0..n).map(|i| (i, whole)).collect(),
            (Layout::Big, n) => {
                let (fw, fh) = self.size();
                let (w, edge) = if tall { (0.44, 0.03) } else { (0.27, 0.018) };
                let frame = fw as f32 / fh as f32;
                let mut down = edge * frame;
                let mut spots = vec![whole];
                for i in &order[1..n] {
                    let probe = &self.all[*i].film.probe;
                    let h = (w * frame * probe.height as f32 / probe.width.max(1) as f32).min(0.3);
                    let left = matches!(self.look.corner, Corner::TopLeft | Corner::BottomLeft);
                    let top = matches!(self.look.corner, Corner::TopLeft | Corner::TopRight);
                    spots.push(at(if left { edge } else { 1.0 - w - edge }, if top { down } else { 1.0 - down - h }, w, h));
                    down += h + edge * frame * 0.7;
                }
                spots
            }
            (Layout::Side, 2) if tall => vec![at(0.0, 0.0, 1.0, 0.5), at(0.0, 0.5, 1.0, 0.5)],
            (Layout::Side, 2) => vec![at(0.0, 0.0, 0.5, 1.0), at(0.5, 0.0, 0.5, 1.0)],
            (Layout::Side, 3) if tall => (0..3).map(|i| at(0.0, i as f32 / 3.0, 1.0, 1.0 / 3.0)).collect(),
            (Layout::Side, 3) => vec![at(0.0, 0.0, 0.5, 1.0), at(0.5, 0.0, 0.5, 0.5), at(0.5, 0.5, 0.5, 0.5)],
            (Layout::Side, _) => (0..4).map(|i| at((i % 2) as f32 * 0.5, (i / 2) as f32 * 0.5, 0.5, 0.5)).collect(),
        };
        order.into_iter().zip(spots).collect()
    }

    pub fn within(&self, spot: Rect, frame: Rect) -> Rect {
        let gap = if self.look.layout == Layout::Side { frame.width().max(frame.height()) * 0.0016 } else { 0.0 };
        let r = Rect::from_min_size(frame.min + spot.min.to_vec2() * frame.size(), spot.size() * frame.size());
        let inner = |on: bool| if on { gap } else { 0.0 };
        Rect::from_min_max(
            r.min + Vec2::new(inner(spot.left() > 0.01), inner(spot.top() > 0.01)),
            r.max - Vec2::new(inner(spot.right() < 0.99), inner(spot.bottom() < 0.99)),
        )
    }

    pub fn fills(&self, angle: usize) -> bool {
        self.look.fills && !(self.look.layout == Layout::Big && angle != self.order()[0])
    }

    pub fn letters(frame_high: f32, spot: Rect) -> f32 {
        frame_high * (spot.height() * 0.06).clamp(0.018, 0.03)
    }

    pub fn covers(&self, i: usize) -> (f64, f64) {
        let a = &self.all[i];
        if i == 0 { (0.0, self.secs()) } else { (-a.ahead, a.film.secs() - a.ahead) }
    }

    pub fn turns(&self) -> Vec<(f64, f64, usize)> {
        let end = self.secs();
        let mut cuts: Vec<(f64, usize)> = self.cuts.iter().copied().filter(|(t, i)| *t < end && *i < self.all.len()).collect();
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        if cuts.first().is_none_or(|c| c.0 > 0.0) {
            cuts.insert(0, (0.0, 0));
        }
        let mut turns: Vec<(f64, f64, usize)> = Vec::new();
        let mut put = |a: f64, b: f64, i: usize| match turns.last_mut() {
            _ if b - a < 0.001 => {}
            Some(last) if last.2 == i => last.1 = b,
            _ => turns.push((a, b, i)),
        };
        for (n, (from, i)) in cuts.iter().enumerate() {
            let to = cuts.get(n + 1).map_or(end, |c| c.0);
            let (first, last) = self.covers(*i);
            let (a, b) = (first.clamp(*from, to), last.clamp(*from, to));
            put(*from, a, 0);
            put(a, b, *i);
            put(b, to, 0);
        }
        turns
    }

    pub fn turn_at(&self, t: f64) -> usize {
        self.turns().iter().rfind(|(a, _, _)| t >= *a).map_or(0, |x| x.2)
    }

    pub fn show_from(&mut self, t: f64, angle: usize) {
        self.cuts = self.turns().into_iter().map(|(a, _, i)| (a, i)).collect();
        let far = |c: &(f64, usize)| (c.0 - t).abs();
        match self.cuts.iter_mut().filter(|c| far(c) <= SHORTEST).min_by(|a, b| far(a).total_cmp(&far(b))) {
            Some(near) => near.1 = angle,
            None => self.cuts.insert(self.cuts.partition_point(|c| c.0 < t), (t, angle)),
        }
        let mut last = usize::MAX;
        self.cuts.retain(|(_, i)| std::mem::replace(&mut last, *i) != *i);
    }

    pub fn move_cut(&mut self, n: usize, to: f64) {
        let turns = self.turns();
        if n == 0 || n >= turns.len() {
            return;
        }
        self.cuts = turns.iter().map(|(a, _, i)| (*a, *i)).collect();
        self.cuts[n].0 = to.clamp(turns[n - 1].0 + SHORTEST, (turns[n].1 - SHORTEST).max(turns[n - 1].0 + SHORTEST));
    }

    pub fn take_turns(&mut self, every: f64) {
        self.cuts.clear();
        let (n, mut t) = (self.all.len(), every);
        while t < self.secs() - 1.0 {
            let there = |i: &usize| self.covers(*i).0 <= t && self.covers(*i).1 >= t + 1.0;
            let now = self.turn_at(t);
            if let Some(next) = (1..n).map(|k| (now + k) % n).find(there) {
                self.show_from(t, next);
            }
            t += every;
        }
    }

    pub fn put_first(&mut self, i: usize) {
        let (shift, turns) = (self.all[i].ahead, self.turns());
        self.all.iter_mut().for_each(|a| a.ahead -= shift);
        self.all.swap(0, i);
        let swapped = |n: usize| match n {
            0 => i,
            n if n == i => 0,
            n => n,
        };
        let end = self.secs();
        self.cuts = turns.into_iter().map(|(t, _, n)| ((t + shift).max(0.0), swapped(n))).filter(|c| c.0 < end).collect();
        self.main = swapped(self.main);
    }

    pub fn drop_angle(&mut self, i: usize) {
        self.all.remove(i);
        self.cuts.retain(|c| c.1 != i);
        for c in &mut self.cuts {
            c.1 -= usize::from(c.1 > i);
        }
        self.main = if self.main == i { 0 } else { self.main - usize::from(self.main > i) };
    }

    pub fn gains(&self, t: f64) -> Vec<f32> {
        let follows = self.follows().then(|| self.turn_at(t));
        self.all.iter().enumerate().map(|(i, a)| if follows.is_some_and(|f| f != i) { 0.0 } else { a.volume }).collect()
    }

    fn follows(&self) -> bool {
        self.look.follow && self.look.layout == Layout::Switch
    }

    pub fn own_tracks(&self) -> usize {
        if self.follows() || self.all[0].volume <= 0.001 { 0 } else { self.all[0].film.probe.audio_streams }
    }

    fn tags(&self, q: &Quality) -> Result<Vec<Option<Tag>>, String> {
        if !self.look.names {
            return Ok(self.all.iter().map(|_| None).collect());
        }
        let frame = Rect::from_min_size(Pos2::ZERO, Vec2::new(q.size.0 as f32, q.size.1 as f32));
        let failed = "The names couldn't be drawn.";
        let mut tags: Vec<Option<Tag>> = self.all.iter().map(|_| None).collect();
        for (i, spot) in self.places() {
            let name = self.all[i].name.trim();
            if name.is_empty() {
                continue;
            }
            let (r, letters) = (self.within(spot, frame), Angles::letters(frame.height(), spot));
            let size = Vec2::new((r.width() - letters * 1.2).max(8.0).floor(), (letters * 3.0).ceil());
            let mut canvas = Canvas::new(size, 1.0);
            let drawn = std::cell::Cell::new(Rect::ZERO);
            let px = canvas.draw(|p, screen| drawn.set(tag(p, screen.left_bottom(), name, letters)));
            let picture = image::RgbaImage::from_raw(size.x as u32, size.y as u32, straight(px)).ok_or(failed)?;
            let (w, h) = (drawn.get().width().ceil().min(size.x) as u32, drawn.get().height().ceil().min(size.y) as u32);
            let file = Scratch(export::scratch_file("name").with_extension("png"));
            image::imageops::crop_imm(&picture, 0, picture.height() - h, w, h).to_image().save(&file.0).map_err(|_| failed)?;
            let at = r.left_bottom() + Vec2::new(letters * 0.6, -letters * 0.6 - h as f32);
            tags[i] = Some(Tag { file, at: (at.x.round() as i32, at.y.round() as i32) });
        }
        Ok(tags)
    }

    fn command(&self, q: &Quality, enc: &Encoder, tags: &[Option<Tag>], out: &Path) -> Command {
        let (args, len) = (q.args(enc), self.secs());
        let mut cmd = quiet(enc.command(), &args);
        let windows: Vec<Window> = self.all.iter().map(|a| window(a.ahead, a.film.secs(), 0.0, len)).collect();
        for (a, w) in self.all.iter().zip(&windows) {
            seconds(&mut cmd, w.skip, w.take);
            cmd.arg("-i").arg(&a.film.path);
        }
        for t in tags.iter().flatten() {
            cmd.arg("-i").arg(&t.file.0);
        }
        let (frame_w, frame_h) = q.size;
        let frame = Rect::from_min_size(Pos2::ZERO, Vec2::new(frame_w as f32, frame_h as f32));
        let turns = if self.look.layout == Layout::Switch { self.turns() } else { vec![] };
        let when = |i: usize| -> String {
            let times: Vec<String> = turns.iter().filter(|t| t.2 == i).map(|(a, b, _)| format!("gte(t,{a:.4})*lt(t,{b:.4})")).collect();
            if times.is_empty() { "0".into() } else { times.join("+") }
        };
        let only = |i: usize| if turns.is_empty() { String::new() } else { format!(":enable='{}'", when(i)) };
        let mut fc = format!("color=black:s={frame_w}x{frame_h}:r={:.3}[c0];", q.fps);
        let mut layer = 0;
        for (i, spot) in self.places() {
            let (r, w) = (self.within(spot, frame), &windows[i]);
            let small = self.look.layout == Layout::Big && i != self.order()[0];
            let edge = if small { (frame_w.max(frame_h) / 1280).max(1) * 2 } else { 0 };
            let (tw, th) = (even(f64::from(r.width())), even(f64::from(r.height())));
            let border = if small { format!("pad={}:{}:{edge}:{edge}:white,", tw + 2 * edge, th + 2 * edge) } else { String::new() };
            fc.push_str(&format!(
                "[{i}:v:0]{},{}{border}setsar=1,fps={:.3},tpad=start_mode=clone:start_duration={:.4}:stop_mode=clone:stop=-1[v{i}];",
                fitted(tw, th, self.fills(i)),
                crate::hdr::to_normal(self.all[i].film.probe.hdr),
                q.fps,
                w.wait
            ));
            let spot = |at: f32| ((at - edge as f32) / 2.0).round() as i32 * 2;
            let (x, y) = (spot(r.left()), spot(r.top()));
            fc.push_str(&format!("[c{layer}][v{i}]overlay=x={x}:y={y}:eof_action=repeat{}[c{}];", only(i), layer + 1));
            layer += 1;
        }
        let mut input = self.all.len();
        for (i, t) in tags.iter().enumerate() {
            let Some(t) = t else { continue };
            fc.push_str(&format!("[c{layer}][{input}:v]overlay=x={}:y={}:eof_action=repeat{}[c{}];", t.at.0, t.at.1, only(i), layer + 1));
            (layer, input) = (layer + 1, input + 1);
        }
        fc.push_str(&format!("[c{layer}]{}[vout]", args.filter_tail));

        let mut tracks: Vec<(String, String)> = vec![];
        let base = &self.all[0];
        for k in 0..self.own_tracks() {
            fc.push_str(&format!(";[0:a:{k}]aresample=48000,volume={:.3}[own{k}]", base.volume));
            tracks.push((format!("[own{k}]"), base.film.probe.audio_titles.get(k).cloned().unwrap_or_default()));
        }
        let follows = self.follows();
        for (i, a) in self.all.iter().enumerate().filter(|(i, a)| (follows || *i > 0) && a.volume > 0.001 && !windows[*i].over) {
            let Some(sound) = a.film.sound(i, "") else { continue };
            let late = (windows[i].wait * 1000.0).round();
            let late = if late > 0.0 { format!(",adelay={late}:all=1") } else { String::new() };
            let gate = if follows { format!(",volume=0:enable='not({})'", when(i)) } else { String::new() };
            fc.push_str(&format!(";{sound}{late},volume={:.3}{gate}[mix{i}]", a.volume));
            tracks.push((format!("[mix{i}]"), a.name.clone()));
        }
        if follows && !tracks.is_empty() {
            let all: String = tracks.iter().map(|t| t.0.as_str()).collect();
            fc.push_str(&format!(";{all}amix=inputs={}:normalize=0:duration=longest[all]", tracks.len()));
            tracks = vec![("[all]".into(), String::new())];
        }
        cmd.args(["-filter_complex", &fc, "-map", "[vout]"]).args(&args.codec);
        for (k, (label, title)) in tracks.iter().enumerate() {
            cmd.args(["-map", label, &format!("-metadata:s:a:{k}"), &format!("title={title}")]);
        }
        if !tracks.is_empty() {
            cmd.args(["-c:a", "aac", "-b:a", &format!("{}k", q.audio_kbps.max(96)), "-ac", "2"]);
        }
        cmd.args(["-map_metadata", "-1", "-t", &format!("{len:.4}"), "-movflags", "+faststart"]).arg(out);
        cmd
    }

    fn make(&self, on: &Work, q: &Quality, out: &Path) -> Result<u64, String> {
        if let Some(gone) = self.all.iter().find(|a| !a.film.path.is_file()) {
            return Err(format!("{}'s clip isn't there any more.", gone.name));
        }
        let tags = self.tags(q)?;
        q.with_encoder(on, |enc| {
            on.set("Putting the angles together…", 0.0);
            on.ffmpeg(self.command(q, enc, &tags, out), self.secs(), 0.0, 1.0)
        })?;
        output_size(out)
    }
}

pub fn start(angles: Angles, q: Quality, out: PathBuf, ctx: egui::Context) -> Job {
    crate::diagnostics::info("Export", format!("{} angles | {:?} | {:.1} s", angles.all.len(), angles.look.layout, angles.secs()));
    export::launch(out, ctx, move |on, part| angles.make(on, &q, part))
}
