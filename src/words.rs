use crate::config::Sure;
use crate::hold::Hold;
use pattern::{BANDS, Ear, Finder, Lesson, Sound};
pub use pattern::{MOST, Said, Take};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

mod pattern;
#[cfg(test)]
mod tests;

const FILE: &str = "words.bin";
const FADES: f32 = 0.985;

impl Sure {
    fn by(self) -> f32 {
        match self {
            Sure::Easily => 1.8,
            Sure::Normal => 2.1,
            Sure::Strict => 2.5,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Kept {
    takes: Vec<Vec<Vec<i16>>>,
}

pub fn load(dir: &Path) -> Vec<Take> {
    let Some(kept) = crate::account::read_locked::<Kept>(&dir.join(FILE)) else { return Vec::new() };
    let sound = |row: &Vec<i16>| Some(<[i16; BANDS]>::try_from(&row[..]).ok()?.map(|v| (f32::from(v) / 100.0).exp()));
    let takes = kept.takes.iter().map(|t| t.iter().map(sound).collect::<Option<Take>>().filter(|t| !t.is_empty()));
    takes.collect::<Option<Vec<Take>>>().filter(|all| all.len() <= MOST).unwrap_or_default()
}

pub fn store(dir: &Path, takes: &[Take]) -> Result<(), String> {
    let row = |s: &Sound| s.iter().map(|v| ((v + 1e-9).ln() * 100.0) as i16).collect();
    crate::account::write_locked(&dir.join(FILE), &Kept { takes: takes.iter().map(|t| t.iter().map(row).collect()).collect() })
}

pub fn forget(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(FILE));
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    pub good: usize,
    pub wanted: usize,
    pub talking: bool,
    pub told: Option<Said>,
}

#[derive(Default)]
struct Hearing {
    ear: Ear,
    finder: Option<Finder>,
    lesson: Option<Lesson>,
    told: Option<Said>,
    sure: Sure,
    heard: Option<Instant>,
    like: f32,
}

pub struct Listener {
    on: AtomicBool,
    now: Mutex<Hearing>,
    wake: eframe::egui::Context,
}

impl Listener {
    pub fn new(wake: eframe::egui::Context) -> Listener {
        Listener { on: AtomicBool::new(false), now: Mutex::default(), wake }
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    pub fn set(&self, on: bool, sure: Sure) {
        self.on.store(on, Ordering::Relaxed);
        self.now.hold().sure = sure;
    }

    pub fn know(&self, takes: &[Take]) {
        let mut now = self.now.hold();
        now.finder = (!takes.is_empty()).then(|| Finder::new(takes));
        (now.lesson, now.told, now.like) = (None, None, 0.0);
    }

    pub fn teach(&self, known: Option<Vec<Take>>) {
        let mut now = self.now.hold();
        (now.lesson, now.told) = (known.map(Lesson::new), None);
    }

    pub fn progress(&self) -> Option<Progress> {
        let now = self.now.hold();
        let lesson = now.lesson.as_ref()?;
        Some(Progress { good: lesson.good().len(), wanted: lesson.wanted(), talking: lesson.talking(), told: now.told })
    }

    pub fn learned(&self) -> Option<Vec<Take>> {
        self.now.hold().lesson.as_ref()?.done()
    }

    pub fn like(&self) -> Option<(f32, f32)> {
        let now = self.now.hold();
        let finder = now.finder.as_ref()?;
        Some((now.like, finder.close(finder.line(now.sure.by()))))
    }

    pub fn heard(&self) -> Option<Instant> {
        self.now.hold().heard.take()
    }

    pub fn hear(&self, block: impl Iterator<Item = f32>) {
        let now = &mut *self.now.hold();
        let sound = now.ear.hear(&block.collect::<Vec<f32>>());
        if let Some(lesson) = &mut now.lesson {
            if let Some(said) = lesson.hear(&sound) {
                now.told = Some(said);
                self.wake.request_repaint();
            }
        } else if let Some(finder) = &mut now.finder {
            let heard = finder.hear(&sound, now.sure.by());
            now.like = (now.like * FADES).max(if heard { 1.0 } else { finder.closeness() });
            if heard {
                now.heard = Some(Instant::now());
                self.wake.request_repaint();
            }
        }
    }
}

const _: () = assert!(BANDS == 24 && pattern::BLOCK == crate::loud::FRAMES);

#[cfg(any(test, debug_assertions))]
pub fn made_up(which: u32, speed: f32, db: f32) -> Vec<f32> {
    let mut seed = which;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / 16_777_216.0
    };
    let mouth: Vec<[f32; 3]> = (0..6).map(|_| [300.0 + 600.0 * next(), 950.0 + 1300.0 * next(), 2500.0 + 1000.0 * next()]).collect();
    let sound = |i: usize| {
        let t = i as f32 / 48000.0;
        let at = t * speed / 0.16;
        let (k, part) = (at as usize, at.fract());
        let shape: [f32; 3] = std::array::from_fn(|j| mouth[k][j] * (1.0 - part) + mouth[k + 1][j] * part);
        let voice = |h: u32| {
            let hz = h as f32 * 140.0;
            shape.iter().map(|f| 1.0 / (1.0 + ((hz - f) / 90.0).powi(2))).sum::<f32>() * (hz * t * std::f32::consts::TAU).sin()
        };
        10f32.powf(db / 20.0) * (0.55 + 0.45 * (at * std::f32::consts::TAU).sin()) * (1..=50).map(voice).sum::<f32>()
    };
    (0..(5.0 * 0.16 / speed * 48000.0) as usize).map(sound).collect()
}
