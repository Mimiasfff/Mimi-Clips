use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

pub const BLOCK: usize = 480;
pub const BANDS: usize = 24;
pub const TAKES: usize = 4;
pub const MOST: usize = 8;
const WINDOW: usize = 1024;
const RATE: f32 = 48000.0;
const LOWEST: f32 = 120.0;
const HIGHEST: f32 = 7200.0;
const SHAPES: usize = 12;
const SIZE: usize = 2 * SHAPES + 1;
const REACH: usize = 3;
const STILL: usize = 55;
const EARLIER: usize = 12;
const LEAD: usize = 25;
const SPREAD: [f32; SHAPES] = [6.2, 4.6, 3.4, 2.9, 2.5, 2.2, 1.9, 1.7, 1.6, 1.45, 1.35, 1.25];
const FADE: f32 = 0.9;
const MOVES: f32 = 10.0;
const LOUDER: f32 = 5.0;
const BENDS: [f32; 3] = [1.0, 0.94, 1.06];
const FAR: f32 = 1e6;
const HELD: usize = 200;
const LISTENED: usize = 150;
const FIRST: usize = 20;
const START: f32 = 0.76;
const TOP: f32 = 0.92;
const RARE: f32 = 0.09;
const LEAST: f32 = 0.07;
const SAME: f32 = 0.9;
const RELATED: f32 = 1.05;

pub type Sound = [f32; BANDS];
pub type Take = Vec<Sound>;
type Shape = [f32; SHAPES + 1];
type Step = [f32; SIZE];

fn mel(hz: f32) -> f32 {
    1127.0 * (1.0 + hz / 700.0).ln()
}

fn band_at(hz: f32) -> f32 {
    (mel(hz) - mel(LOWEST)) / (mel(HIGHEST) - mel(LOWEST)) * (BANDS + 1) as f32
}

pub fn level(sound: &Sound) -> f32 {
    10.0 * (sound.iter().sum::<f32>() / WINDOW as f32 + 1e-10).log10()
}

pub struct Ear {
    last: VecDeque<f32>,
    slope: Vec<f32>,
    turns: Vec<(f32, f32)>,
    bands: Vec<Option<(usize, f32)>>,
}

impl Default for Ear {
    fn default() -> Ear {
        Ear::new()
    }
}

impl Ear {
    pub fn new() -> Ear {
        let inside = 0.0..(BANDS + 1) as f32;
        let bands = (0..WINDOW / 2).map(|i| band_at(i as f32 * RATE / WINDOW as f32));
        Ear {
            last: VecDeque::from(vec![0.0; WINDOW]),
            slope: (0..WINDOW).map(|i| 0.5 - 0.5 * (TAU * i as f32 / WINDOW as f32).cos()).collect(),
            turns: (0..WINDOW / 2).map(|i| (-TAU * i as f32 / WINDOW as f32).sin_cos()).collect(),
            bands: bands.map(|at| inside.contains(&at).then_some((at as usize, at.fract()))).collect(),
        }
    }

    pub fn hear(&mut self, block: &[f32]) -> Sound {
        self.last.extend(block);
        self.last.drain(..self.last.len() - WINDOW);
        let mut re: Vec<f32> = self.last.iter().zip(&self.slope).map(|(x, s)| x * s).collect();
        let mut im = vec![0.0; WINDOW];
        self.spectrum(&mut re, &mut im);
        let mut sound = [0.0; BANDS];
        for (i, (band, part)) in self.bands.iter().enumerate().filter_map(|(i, b)| Some((i, (*b)?))) {
            let power = re[i] * re[i] + im[i] * im[i];
            if band > 0 {
                sound[band - 1] += power * (1.0 - part);
            }
            if band < BANDS {
                sound[band] += power * part;
            }
        }
        sound
    }

    fn spectrum(&self, re: &mut [f32], im: &mut [f32]) {
        let bits = WINDOW.trailing_zeros();
        for i in 0..WINDOW {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut size = 2;
        while size <= WINDOW {
            let (half, skip) = (size / 2, WINDOW / size);
            for from in (0..WINDOW).step_by(size) {
                for k in 0..half {
                    let (s, c) = self.turns[k * skip];
                    let (a, b) = (from + k, from + k + half);
                    let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                    (re[b], im[b]) = (re[a] - x, im[a] - y);
                    (re[a], im[a]) = (re[a] + x, im[a] + y);
                }
            }
            size *= 2;
        }
    }
}

struct Shaper([[f32; BANDS]; SHAPES]);

impl Shaper {
    fn new() -> Shaper {
        let wave = |c: usize, b: usize| (PI * (c + 1) as f32 * (b as f32 + 0.5) / BANDS as f32).cos() * (2.0 / BANDS as f32).sqrt();
        Shaper(std::array::from_fn(|c| std::array::from_fn(|b| wave(c, b) * FADE.powi(c as i32) / SPREAD[c])))
    }

    fn shape(&self, sound: &Sound) -> Shape {
        let logs = sound.map(|v| (v + 1e-7).ln());
        std::array::from_fn(|c| match self.0.get(c) {
            Some(wave) => wave.iter().zip(&logs).map(|(w, l)| w * l).sum(),
            None => logs.iter().sum::<f32>() / BANDS as f32,
        })
    }

    fn steps(&self, take: &[Sound]) -> Vec<Step> {
        let all: Vec<Shape> = take.iter().map(|s| self.shape(s)).collect();
        let last = all.len().saturating_sub(1);
        (0..all.len()).map(|i| step(|k| &all[(i + k).saturating_sub(REACH).min(last)])).collect()
    }
}

fn step<'a>(around: impl Fn(usize) -> &'a Shape) -> Step {
    let moves = |c: usize| (1..=REACH).map(|k| k as f32 * (around(REACH + k)[c] - around(REACH - k)[c])).sum::<f32>() / 28.0;
    std::array::from_fn(|d| match d {
        d if d < SHAPES => around(REACH)[d],
        d if d < 2 * SHAPES => MOVES * moves(d - SHAPES),
        _ => LOUDER * moves(SHAPES),
    })
}

fn apart(a: &Step, b: &Step) -> f32 {
    (a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>() / SHAPES as f32).sqrt()
}

fn bend(sound: &Sound, by: f32) -> Sound {
    let (low, wide) = (mel(LOWEST), (mel(HIGHEST) - mel(LOWEST)) / (BANDS + 1) as f32);
    std::array::from_fn(|b| {
        let hz = 700.0 * (((low + wide * (b + 1) as f32) / 1127.0).exp() - 1.0);
        let at = (band_at(hz * by) - 1.0).clamp(0.0, (BANDS - 1) as f32);
        let (k, part) = (at as usize, at.fract());
        let log = |k: usize| (sound[k.min(BANDS - 1)] + 1e-9).ln();
        (log(k) * (1.0 - part) + log(k + 1) * part).exp()
    })
}

struct Follow {
    steps: Vec<Step>,
    now: Vec<[f32; 2]>,
    before: Vec<[f32; 2]>,
    older: Vec<[f32; 2]>,
}

impl Follow {
    fn new(steps: Vec<Step>) -> Follow {
        let far = vec![[FAR; 2]; steps.len()];
        Follow { now: far.clone(), before: far.clone(), older: far, steps }
    }

    fn reset(&mut self) {
        for row in [&mut self.now, &mut self.before, &mut self.older] {
            row.fill([FAR; 2]);
        }
    }

    fn hear(&mut self, x: &Step) -> f32 {
        std::mem::swap(&mut self.older, &mut self.before);
        std::mem::swap(&mut self.before, &mut self.now);
        for i in 0..self.steps.len() {
            let d = apart(&self.steps[i], x);
            self.now[i] = if i == 0 {
                [d, FAR]
            } else {
                let [one, two] = [&self.before, &self.older].map(|row| row[i - 1][0].min(row[i - 1][1]));
                [one.min(two + 0.15 * d) + d, self.now[i - 1][0] + 1.1 * d]
            };
        }
        self.now.last().map_or(FAR, |end| end[0].min(end[1]) / self.steps.len() as f32)
    }
}

pub fn alike(a: &[Sound], b: &[Sound]) -> f32 {
    let shaper = Shaper::new();
    let b = shaper.steps(b);
    let closest = |by: &f32| {
        let bent: Take = a.iter().map(|s| bend(s, *by)).collect();
        let mut follow = Follow::new(shaper.steps(&bent));
        b.iter().map(|x| follow.hear(x)).fold(FAR, f32::min)
    };
    BENDS.iter().map(closest).fold(FAR, f32::min)
}

struct Floor {
    at: f32,
    blocks: usize,
}

impl Floor {
    fn new() -> Floor {
        Floor { at: 0.0, blocks: 0 }
    }

    fn hear(&mut self, now: f32) -> f32 {
        if self.blocks == 0 {
            self.at = now;
        }
        let step = if self.blocks < 100 { 0.5 } else { 0.2 };
        self.blocks += 1;
        self.at += if now > self.at { step * 0.15 } else { -step * 0.85 };
        self.at
    }
}

pub struct Finder {
    shaper: Shaper,
    around: VecDeque<Shape>,
    earlier: VecDeque<Step>,
    follows: Vec<Follow>,
    floor: Floor,
    still: usize,
    voiced: usize,
    lowest: f32,
    blocks: usize,
    first: Vec<f32>,
    learned: usize,
    usual: f32,
    low: f32,
    rest: usize,
    now: f32,
}

impl Finder {
    pub fn new(takes: &[Take]) -> Finder {
        let shaper = Shaper::new();
        let bent = BENDS.iter().flat_map(|by| takes.iter().map(|t| t.iter().map(|s| bend(s, *by)).collect::<Take>()));
        Finder {
            follows: bent.map(|t| Follow::new(shaper.steps(&t))).collect(),
            shaper,
            around: VecDeque::with_capacity(2 * REACH + 2),
            earlier: VecDeque::with_capacity(EARLIER + 1),
            floor: Floor::new(),
            still: 0,
            voiced: 0,
            lowest: FAR,
            blocks: 0,
            first: Vec::new(),
            learned: 0,
            usual: 1.2,
            low: 1.0,
            rest: 0,
            now: FAR,
        }
    }

    pub fn line(&self, sure: f32) -> f32 {
        match self.first.len() < FIRST {
            true => START,
            false => (self.usual - sure * (self.usual - self.low).max(LEAST)).min(TOP),
        }
    }

    pub fn closeness(&self) -> f32 {
        self.close(self.now)
    }

    pub fn close(&self, at: f32) -> f32 {
        ((self.usual - at) / (self.usual - 0.25).max(0.3)).clamp(0.0, 1.0)
    }

    pub fn hear(&mut self, sound: &Sound, sure: f32) -> bool {
        let now = level(sound);
        self.rest = self.rest.saturating_sub(1);
        let speaks = now > (self.floor.hear(now) + 10.0).max(-65.0);
        self.still = if now > (self.floor.at + 4.0).max(-72.0) { 0 } else { self.still + 1 };
        self.voiced += usize::from(speaks);
        self.around.push_back(self.shaper.shape(sound));
        if self.around.len() <= 2 * REACH {
            return false;
        }
        self.earlier.push_back(step(|k| &self.around[k]));
        self.around.pop_front();
        if self.still > STILL {
            if self.still == STILL + 1 {
                self.follows.iter_mut().for_each(Follow::reset);
            }
            if self.earlier.len() > EARLIER {
                self.earlier.pop_front();
            }
            self.now = FAR;
            return false;
        }
        for x in self.earlier.drain(..) {
            self.now = self.follows.iter_mut().map(|f| f.hear(&x)).fold(FAR, f32::min);
        }
        if self.rest > 0 {
            return false;
        }
        let line = self.line(sure);
        if self.now < line {
            self.learn(line);
            (self.rest, self.blocks, self.voiced, self.lowest) = (HELD, 0, 0, FAR);
            return true;
        }
        (self.blocks, self.lowest) = (self.blocks + 1, self.lowest.min(self.now));
        if self.blocks >= LISTENED {
            if self.voiced > LISTENED / 4 && self.lowest < 3.0 {
                self.learn(self.lowest);
            }
            (self.blocks, self.voiced, self.lowest) = (0, 0, FAR);
        }
        false
    }

    fn learn(&mut self, low: f32) {
        if self.first.len() < FIRST {
            let at = self.first.partition_point(|v| *v < low);
            self.first.insert(at, low);
            (self.usual, self.low) = (self.first[self.first.len() / 2], self.first[(self.first.len() as f32 * RARE) as usize]);
            return;
        }
        self.learned += 1;
        let pace = (0.6 / (FIRST + self.learned) as f32).max(0.002);
        self.usual += pace * if low > self.usual { 0.5 } else { -0.5 };
        self.low += pace * if low > self.low { RARE } else { RARE - 1.0 };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Good,
    Different,
    Short,
    Long,
}

pub struct Lesson {
    known: Vec<Take>,
    tries: Vec<(u32, Take)>,
    pairs: Vec<(u32, u32)>,
    told: u32,
    wanted: usize,
    before: VecDeque<Sound>,
    floor: Floor,
    take: Take,
    loud: usize,
    quiet: usize,
    talking: bool,
}

impl Lesson {
    pub fn new(known: Vec<Take>) -> Lesson {
        Lesson {
            wanted: if known.is_empty() { TAKES } else { 1 },
            known,
            tries: Vec::new(),
            pairs: Vec::new(),
            told: 0,
            before: VecDeque::new(),
            floor: Floor::new(),
            take: Vec::new(),
            loud: 0,
            quiet: 0,
            talking: false,
        }
    }

    pub fn talking(&self) -> bool {
        self.talking
    }

    pub fn wanted(&self) -> usize {
        self.wanted
    }

    pub fn good(&self) -> Vec<&Take> {
        let fits = |a: u32, b: u32| a == b || !self.known.is_empty() || self.pairs.contains(&(a.min(b), a.max(b)));
        let near = |(a, _): &(u32, Take)| self.tries.iter().filter(|(b, _)| fits(*a, *b)).map(|(_, t)| t).collect::<Vec<_>>();
        self.tries.iter().rev().map(near).max_by_key(Vec::len).unwrap_or_default()
    }

    pub fn done(&self) -> Option<Vec<Take>> {
        let good = self.good();
        (good.len() >= self.wanted).then(|| self.known.iter().chain(good).cloned().collect())
    }

    pub fn hear(&mut self, sound: &Sound) -> Option<Said> {
        let now = level(sound);
        let floor = if self.talking { self.floor.at } else { self.floor.hear(now) };
        self.before.push_back(*sound);
        if !self.talking {
            self.loud = if now > (floor + 12.0).max(-55.0) { self.loud + 1 } else { 0 };
            if self.loud < 6 || self.floor.blocks < 40 {
                if self.before.len() > LEAD {
                    self.before.pop_front();
                }
                return None;
            }
            (self.talking, self.loud, self.quiet) = (true, 0, 0);
            self.take = self.before.drain(..).collect();
            return None;
        }
        self.take.push(*sound);
        self.before.clear();
        self.quiet = if now > (floor + 8.0).max(-60.0) { 0 } else { self.quiet + 1 };
        if self.quiet < STILL && self.take.len() < 400 {
            return None;
        }
        self.talking = false;
        let take = trim(&std::mem::take(&mut self.take));
        let said = match take.len() {
            0..30 => Said::Short,
            250.. => Said::Long,
            _ => self.add(take),
        };
        Some(said)
    }

    fn add(&mut self, take: Take) -> Said {
        let near = |other: &Take, line: f32| alike(other, &take).min(alike(&take, other)) < line;
        let before = self.good().len();
        if self.known.is_empty() {
            let fits = self.tries.iter().filter(|(_, t)| near(t, SAME)).map(|(id, _)| (*id, self.told));
            let fits: Vec<(u32, u32)> = fits.collect();
            self.pairs.extend(fits);
        } else if !self.known.iter().any(|k| near(k, RELATED)) {
            return Said::Different;
        }
        self.tries.push((self.told, take));
        self.told += 1;
        if self.tries.len() > 2 * TAKES {
            self.tries.remove(0);
        }
        if self.good().len() > before { Said::Good } else { Said::Different }
    }
}

fn trim(take: &[Sound]) -> Take {
    let levels: Vec<f32> = take.iter().map(level).collect();
    let top = levels.iter().copied().fold(f32::MIN, f32::max);
    let still = levels.iter().copied().fold(f32::MAX, f32::min);
    let line = (top - 30.0).max(still + 6.0);
    let Some(from) = levels.iter().position(|l| *l > line) else { return Vec::new() };
    let to = levels.iter().rposition(|l| *l > line).unwrap_or(from);
    take[from.saturating_sub(2)..(to + 4).min(take.len())].to_vec()
}
