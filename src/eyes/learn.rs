use super::cut::{Crop, grid_of};
use super::look::{Grid, Judge, Map};
use super::{MOST_NO, MOST_YES, Sign, Small, Stream, png};
use crate::config::Act;
use crate::effects::Area;
use crate::media::RgbaFrame;
use crate::mix::Film;
use eframe::egui;
use image::RgbImage;
use std::ops::Range;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

pub const LONGEST: f64 = 1200.0;
const EACH: f64 = 600.0;
const AT_ONCE: usize = 3;
const ENOUGH: f64 = 0.6;
const ONE_A_SECOND: &str = r"select=isnan(prev_selected_t)+gte(t-prev_selected_t\,0.98)";
const AROUND: f64 = 1.5;
const RATE: u32 = 8;
const SAME: f32 = 0.75;
const OTHER: f32 = 0.6;
const RARE: f32 = 0.9;
const NEAR: f64 = 2.5;
const UNSURE: f32 = -0.6;
const FACE: u32 = 160;
const CONTEXT: f32 = 1.6;

pub struct Shot {
    pub film: usize,
    pub at: f64,
    small: Small,
    map: Map,
}

pub struct Pictures {
    pub films: Vec<Film>,
    pub shots: Vec<Shot>,
    area: Area,
    size: (u32, u32),
    near: Vec<(Small, Map)>,
    face: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub shots: Range<usize>,
    pub best: usize,
    pub sure: f32,
}

pub struct Lesson {
    judge: Judge,
    yes: Vec<Small>,
    no: Vec<Small>,
    pub places: Vec<Place>,
}

pub type Answers = [(Range<usize>, bool)];

fn shape(size: (u32, u32)) -> f32 {
    size.0 as f32 / size.1.max(1) as f32
}

fn size_of(film: &Film) -> (u32, u32) {
    (film.probe.width, film.probe.height)
}

pub fn fits_with(film: &Film, first: &Film) -> bool {
    (shape(size_of(film)) / shape(size_of(first)) - 1.0).abs() < 0.01
}

fn ffmpeg(film: &Film, before: &[&str], after: &[&str]) -> Command {
    let mut cmd = crate::process::in_background("ffmpeg");
    cmd.args(["-hide_banner", "-nostats", "-nostdin", "-threads", "1"]).args(before).arg("-i").arg(&film.path);
    cmd.args(["-map", "0:v:0"]).args(after).args(["-f", "rawvideo", "pipe:1"]).stdin(Stdio::null()).stdout(Stdio::piped());
    cmd
}

fn cuts(film: &Film, (area, grid): (Area, Grid), from: f64, secs: Option<f64>) -> Vec<Small> {
    let crop = Crop::around(&[(area, grid)], size_of(film));
    let (from, filter) = (format!("{from:.3}"), crop.filter());
    let secs = secs.map(|s| format!("{s:.3}"));
    let done = match &secs {
        Some(secs) => ffmpeg(film, &["-v", "error", "-ss", &from, "-t", secs], &["-vf", &format!("fps={RATE},{filter}")])
            .stderr(Stdio::null())
            .output(),
        None => ffmpeg(film, &["-v", "error", "-ss", &from], &["-frames:v", "1", "-vf", &filter]).stderr(Stdio::null()).output(),
    };
    let all = done.map(|d| d.stdout).unwrap_or_default();
    all.chunks_exact(crop.bytes()).map(|rgb| crop.cut(rgb, size_of(film), area, grid)).collect()
}

fn pictures(film: &Film, (area, grid): (Area, Grid), stop: &AtomicBool, only_full: bool) -> Vec<(f64, Small)> {
    let crop = Crop::around(&[(area, grid)], size_of(film));
    let (most, mut found) = (format!("{EACH}"), vec![]);
    let (before, filter) = match only_full {
        true => (&["-skip_frame", "nokey", "-t", &most][..], crop.filter()),
        false => (&["-t", &most][..], format!("{ONE_A_SECOND},{}", crop.filter())),
    };
    let Ok(mut child) = ffmpeg(film, before, &["-vf", &filter, "-fps_mode", "passthrough"]).stderr(Stdio::piped()).spawn() else {
        return found;
    };
    if let Some(mut stream) = Stream::of(&mut child, crop) {
        while let Some(at) = stream.next().filter(|_| !stop.load(Ordering::Relaxed)) {
            found.push((at, crop.cut(&stream.rgb, size_of(film), area, grid)));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    found
}

fn one_a_second(film: &Film, what: (Area, Grid), stop: &AtomicBool) -> Vec<(f64, Small)> {
    let full = pictures(film, what, stop, true);
    let enough = full.len() as f64 >= film.secs().min(EACH) * ENOUGH;
    if enough || stop.load(Ordering::Relaxed) { full } else { pictures(film, what, stop, false) }
}

pub fn still(film: &Film, at: f64, area: Area, width: u32) -> Option<RgbaFrame> {
    let (more, taller) = (area.w * (CONTEXT - 1.0) / 2.0, area.h * (CONTEXT - 1.0) / 2.0);
    let part = Area { x: area.x - more, y: area.y - taller, w: area.w * CONTEXT, h: area.h * CONTEXT }.fitted();
    let (w, h) = size_of(film);
    let even = |v: f32, all: u32| ((v * all as f32) as u32 & !1).max(2);
    let (x, y, cw, ch) = (even(part.x, w), even(part.y, h), even(part.w, w), even(part.h, h));
    let high = ((width as f32 * ch as f32 / cw as f32) as u32).clamp(2, width * 2);
    let tone = crate::hdr::to_normal(film.probe.hdr);
    let filter = format!("crop={cw}:{ch}:{x}:{y},{tone}scale={width}:{high}:flags=bicubic,format=rgba");
    let from = format!("{:.3}", at.max(0.0));
    let mut cmd = ffmpeg(film, &["-v", "error", "-ss", &from], &["-frames:v", "1", "-vf", &filter]);
    RgbaFrame::made_by(&mut cmd, width as usize, high as usize)
}

fn face(film: &Film, at: f64, area: Area) -> Option<Vec<u8>> {
    let f = still(film, at, area, FACE)?;
    let rgb = f.data().as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    png(&RgbImage::from_raw(f.w as u32, f.h as u32, rgb)?)
}

impl Pictures {
    pub fn read(films: Vec<Film>, at: f64, area: Area, stop: &AtomicBool, tell: &dyn Fn(&str, f32)) -> Result<Pictures, String> {
        let first = films.first().ok_or("There's no clip to look at.")?;
        let size = size_of(first);
        let grid = grid_of(area, size);
        let what = (area, grid);
        tell("Looking at the moment you picked…", 0.0);
        let picked = cuts(first, what, at, None).into_iter().next().ok_or("This moment couldn't be read. Try another one.")?;
        let around = cuts(first, what, (at - AROUND).max(0.0), Some(2.0 * AROUND));
        let chosen = Map::of(grid, &picked);
        let around = around.into_iter().map(|p| (Map::of(grid, &p), p)).filter(|(m, _)| m.alike(&chosen) > SAME);
        let mut near: Vec<(Small, Map)> = around.map(|(m, p)| (p, m)).collect();
        near.insert(0, (picked, chosen));
        let face = face(first, at, area).ok_or("This moment couldn't be read. Try another one.")?;

        let (next, mut shots) = (AtomicUsize::new(0), vec![]);
        let read = |done: Sender<Vec<Shot>>| {
            while let Some((i, film)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, films.get(i)?))) {
                let shot = |(at, small): (f64, Small)| Shot { film: i, at, map: Map::of(grid, &small), small };
                if done.send(one_a_second(film, what, stop).into_iter().map(shot).collect()).is_err() {
                    break;
                }
            }
        };
        std::thread::scope(|s| {
            let (done, ready) = channel();
            for _ in 0..AT_ONCE.min(films.len()) {
                let done = done.clone();
                s.spawn(|| read(done));
            }
            drop(done);
            for (n, mine) in ready.iter().enumerate() {
                shots.extend(mine);
                tell(&format!("Looking through your clips, {} of {}…", n + 1, films.len()), (n + 1) as f32 / films.len() as f32);
            }
        });
        shots.sort_by(|a, b| a.film.cmp(&b.film).then(a.at.total_cmp(&b.at)));
        let all = Pictures { films, shots, area, size, near, face };
        if all.is_always_there() {
            return Err("This looks the same all the time. Pick something that only shows up when it matters.".into());
        }
        Ok(all)
    }

    fn likeness(&self) -> Vec<f32> {
        self.shots.iter().map(|s| s.map.alike(&self.near[0].1)).collect()
    }

    fn is_always_there(&self) -> bool {
        let mut like = self.likeness();
        like.sort_by(f32::total_cmp);
        like.len() > 4 && like[like.len() / 2] > SAME
    }

    pub fn learn(&self, answered: Option<(&Lesson, &Answers)>) -> Lesson {
        let mut says: Vec<Option<bool>> = vec![None; self.shots.len()];
        if let Some((before, told)) = answered {
            for (says, s) in says.iter_mut().zip(&self.shots) {
                *says = (before.judge.sees(&s.map) <= UNSURE).then_some(false);
            }
            for (shots, yes) in told {
                let next = (shots.start.saturating_sub(1)..(shots.end + 1).min(says.len())).filter(|_| *yes);
                next.for_each(|i| says[i] = None);
            }
            for (shots, yes) in told {
                says[shots.clone()].fill(Some(*yes));
            }
        } else {
            let like = self.likeness();
            let mut sorted = like.clone();
            sorted.sort_by(f32::total_cmp);
            let line = sorted.get((sorted.len() as f32 * RARE) as usize).map_or(OTHER, |v| v.min(OTHER));
            says.iter_mut().zip(&like).filter(|(_, l)| **l < line).for_each(|(s, _)| *s = Some(false));
        }
        let with = |yes: bool| self.shots.iter().zip(&says).filter(move |(_, s)| **s == Some(yes)).map(|(s, _)| s);
        let yes: Vec<&Map> = self.near.iter().map(|(_, m)| m).chain(with(true).map(|s| &s.map)).collect();
        let no: Vec<&Map> = with(false).map(|s| &s.map).collect();
        let judge = Judge::learn(&yes, &no);
        let mut hardest: Vec<(f32, &Shot)> = with(false).map(|s| (judge.sees(&s.map), s)).collect();
        hardest.sort_by(|a, b| b.0.total_cmp(&a.0));
        let taught: Vec<&Shot> = with(true).collect();
        let room = MOST_YES - self.near.len().min(MOST_YES / 2);
        let step = taught.len().div_ceil(room).max(1);
        let near = self.near.iter().take(MOST_YES / 2).map(|(p, _)| p.clone());
        Lesson {
            yes: near.chain(taught.iter().step_by(step).map(|s| s.small.clone())).collect(),
            no: hardest.iter().take(MOST_NO).map(|(_, s)| s.small.clone()).collect(),
            places: self.places(&judge),
            judge,
        }
    }

    fn places(&self, judge: &Judge) -> Vec<Place> {
        let sure: Vec<f32> = self.shots.iter().map(|s| judge.sees(&s.map)).collect();
        let mut all: Vec<Place> = vec![];
        for (i, s) in self.shots.iter().enumerate().filter(|(i, _)| sure[*i] > UNSURE) {
            let goes_on = |p: &Place| {
                let last = &self.shots[p.shots.end - 1];
                last.film == s.film && s.at - last.at <= NEAR && (p.sure > 0.0) == (sure[i] > 0.0)
            };
            match all.last_mut().filter(|p| goes_on(p)) {
                Some(p) => {
                    p.shots.end = i + 1;
                    if sure[i] > p.sure {
                        (p.best, p.sure) = (i, sure[i]);
                    }
                }
                None => all.push(Place { shots: i..i + 1, best: i, sure: sure[i] }),
            }
        }
        let found: Vec<Range<usize>> = all.iter().filter(|p| p.sure > 0.0).map(|p| p.shots.clone()).collect();
        let beside = |p: &Place| found.iter().any(|f| f.start <= p.shots.end && p.shots.start <= f.end);
        all.retain(|p| p.sure > 0.0 || !beside(p));
        all.sort_by(|a, b| b.sure.total_cmp(&a.sure));
        all
    }

    pub fn stills(self: &Arc<Pictures>, which: Vec<usize>, width: u32, wake: &egui::Context) -> Receiver<(usize, RgbaFrame)> {
        let ((tell, told), next, which) = (channel(), Arc::new(AtomicUsize::new(0)), Arc::new(which));
        for _ in 0..AT_ONCE.min(which.len()) {
            let (all, tell, next, which, wake) = (self.clone(), tell.clone(), next.clone(), which.clone(), wake.clone());
            std::thread::spawn(move || {
                while let Some(i) = which.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let shot = &all.shots[*i];
                    if still(&all.films[shot.film], shot.at, all.area, width).is_some_and(|f| tell.send((*i, f)).is_err()) {
                        break;
                    }
                    wake.request_repaint();
                }
            });
        }
        told
    }

    pub fn sign(&self, lesson: &Lesson, name: String, game: String, act: Act) -> Sign {
        let id = format!("{:012x}", (crate::webcam::now() * 1000.0) as u64);
        let judge = Arc::new(lesson.judge.clone());
        let (yes, no, face) = (lesson.yes.clone(), lesson.no.clone(), self.face.clone());
        Sign { id, name, game, act, area: self.area, size: self.size, judge, yes, no, face }
    }
}
