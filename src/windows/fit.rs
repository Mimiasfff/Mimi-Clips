use crate::{
    config::{Config, Effort, MaxRes},
    encoders::{Codec, Encoder},
};
use std::{
    collections::BTreeMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
};

const AUTO: [MaxRes; 5] = MaxRes::ALL;
const PATIENCE: u32 = 2;
const REMEMBERED: usize = 32;
const FULL_HD: f64 = 1920.0 * 1080.0;
pub const SLACK: f64 = 1.1;

type Known = BTreeMap<String, MaxRes>;

pub struct Fit {
    key: String,
    sizes: Vec<(MaxRes, f64)>,
    at: usize,
    limit: f64,
    over: u32,
}

pub fn scaled(screen: (u32, u32), size: MaxRes) -> (u32, u32) {
    let short = f64::from(screen.0.min(screen.1));
    let Some(k) = size.short_side().map(|s| f64::from(s) / short).filter(|k| *k < 1.0) else { return screen };
    let even = |v: u32| ((f64::from(v) * k / 2.0).round() as u32).max(1) * 2;
    (even(screen.0), even(screen.1))
}

fn file() -> PathBuf {
    crate::config::cache_dir().join("sizes.json")
}

fn known() -> Known {
    std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn usual_size(cfg: &Config, screen: (u32, u32)) -> MaxRes {
    Fit::with(String::new(), cfg, screen, &Known::new()).size()
}

fn usual(cfg: &Config) -> f64 {
    let light = match cfg.codec {
        Codec::H264 => 10.0,
        Codec::Hevc => 8.0,
        Codec::Av1 => 8.5,
    };
    let effort = if cfg.effort == Effort::Quality { 1.85 } else { 1.0 };
    light * effort * f64::from(cfg.fps) / 60.0
}

fn work((w, h): (u32, u32)) -> f64 {
    0.33 + 0.67 * f64::from(w) * f64::from(h) / FULL_HD
}

impl Fit {
    pub fn new(cfg: &Config, screen: (u32, u32), enc: &Encoder) -> Self {
        let mut h = DefaultHasher::new();
        let choices = (cfg.fps, cfg.effort, cfg.steady_fps, cfg.gpu_limit, cfg.smallest_size, cfg.full_speed);
        (screen, enc.key(), choices, crate::desktop::gpu_names()).hash(&mut h);
        Self::with(format!("{:016x}", h.finish()), cfg, screen, &known())
    }

    fn with(key: String, cfg: &Config, screen: (u32, u32), known: &Known) -> Self {
        let last = AUTO.iter().position(|s| *s == cfg.smallest_size).unwrap_or(0);
        let mut sizes: Vec<(MaxRes, f64)> = AUTO[..=last].iter().map(|s| (*s, work(scaled(screen, *s)))).collect();
        sizes.dedup_by(|b, a| scaled(screen, a.0) == scaled(screen, b.0));
        let limit = f64::from(cfg.gpu_limit);
        let expected = usual(cfg);
        let fits = sizes.iter().position(|(_, work)| expected * work <= limit * SLACK).unwrap_or(sizes.len() - 1);
        let worked = known.get(&key).and_then(|s| sizes.iter().position(|(size, _)| size == s));
        Self { key, at: worked.unwrap_or(fits), sizes, limit, over: 0 }
    }

    pub fn size(&self) -> MaxRes {
        self.sizes[self.at].0
    }

    pub fn judge(&mut self, percent: f64) -> bool {
        self.over = if percent > self.limit * SLACK { self.over + 1 } else { 0 };
        if self.over < PATIENCE || self.at + 1 >= self.sizes.len() {
            return false;
        }
        let now = self.sizes[self.at].1;
        let light_enough = |i: &usize| percent * self.sizes[*i].1 / now <= self.limit;
        self.at = (self.at + 1..self.sizes.len()).find(light_enough).unwrap_or(self.sizes.len() - 1);
        self.over = 0;
        true
    }

    pub fn remember(&self) {
        let mut all = known();
        if all.len() >= REMEMBERED {
            all.clear();
        }
        all.insert(self.key.clone(), self.size());
        if let Ok(s) = serde_json::to_string(&all) {
            let _ = std::fs::create_dir_all(crate::config::cache_dir());
            let _ = std::fs::write(file(), s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_follow_the_short_side_and_stay_even() {
        assert_eq!(scaled((2560, 1440), MaxRes::Native), (2560, 1440));
        assert_eq!(scaled((2560, 1440), MaxRes::P1080), (1920, 1080));
        assert_eq!(scaled((3840, 2160), MaxRes::P1440), (2560, 1440));
        assert_eq!(scaled((3440, 1440), MaxRes::P1080), (2580, 1080), "an ultrawide keeps its shape");
        assert_eq!(scaled((1440, 2560), MaxRes::P1080), (1080, 1920), "and so does a screen on its side");
        assert_eq!(scaled((1366, 768), MaxRes::P720), (1280, 720));
        assert_eq!(scaled((1920, 1080), MaxRes::P1440), (1920, 1080), "nothing is made bigger");
    }

    #[test]
    fn the_picture_shrinks_only_as_far_as_the_limit_needs() {
        use MaxRes::{Native, P720, P900, P1080, P1440};
        let new = |screen, fps, gpu_limit, smallest_size| {
            Fit::with("a".into(), &Config { fps, gpu_limit, smallest_size, ..Config::default() }, screen, &Known::new())
        };
        for (screen, fps, limit, smallest, wanted) in [
            ((2560, 1440), 60, 10, P900, P1080),
            ((1920, 1080), 60, 10, P900, Native),
            ((2560, 1440), 60, 15, P900, Native),
            ((2560, 1440), 30, 10, P900, Native),
            ((3840, 2160), 60, 15, P900, P1440),
            ((3840, 2160), 60, 5, P1080, P1080),
            ((3840, 2160), 60, 5, P900, P900),
            ((1920, 1080), 60, 6, P720, P720),
            ((1920, 1080), 240, 5, P1080, Native),
            ((1366, 768), 60, 3, P900, Native),
            ((1366, 768), 60, 3, P720, P720),
        ] {
            assert_eq!(new(screen, fps, limit, smallest).size(), wanted, "{screen:?} at {fps} fps under {limit} %, down to {smallest:?}");
        }

        let mut f = new((2560, 1440), 60, 15, P1080);
        assert!(!f.judge(20.0), "one busy moment isn't enough");
        assert!(!f.judge(6.0));
        assert!(!f.judge(20.0));
        assert!(f.judge(20.0), "this card needs more than most");
        assert_eq!(f.size(), P1080);
        assert!((0..9).all(|_| !f.judge(30.0)), "1080p is as small as it may go");

        let mut f = new((1920, 1080), 60, 10, P900);
        assert!((0..9).all(|_| !f.judge(10.9)), "close to the limit is fine");
        f.judge(14.0);
        assert!(f.judge(14.0));
        assert_eq!(f.size(), P900);

        let mut f = new((3840, 2160), 60, 30, P900);
        f.judge(35.0);
        assert!(f.judge(35.0));
        assert_eq!(f.size(), P1440, "a step is enough");
        let mut f = new((3840, 2160), 60, 30, P900);
        f.judge(62.0);
        assert!(f.judge(62.0));
        assert_eq!(f.size(), P1080, "or two at once");
    }

    #[test]
    fn lighter_work_gets_a_bigger_picture() {
        let size = |codec, effort| usual_size(&Config { codec, effort, gpu_limit: 12, ..Config::default() }, (2560, 1440));
        let light = [Codec::H264, Codec::Hevc, Codec::Av1].map(|codec| size(codec, Effort::Light));
        assert_eq!(light, [MaxRes::P1080, MaxRes::Native, MaxRes::Native]);
        assert_eq!(size(Codec::H264, Effort::Quality), MaxRes::P900);
        assert_eq!(size(Codec::H264, Effort::Balanced), MaxRes::P1080);
    }

    #[test]
    fn the_size_that_worked_is_used_again() {
        let known = Known::from([("a".to_string(), MaxRes::P1080), ("b".to_string(), MaxRes::P720)]);
        let cfg = Config { gpu_limit: 15, ..Config::default() };
        let size = |key: &str| Fit::with(key.into(), &cfg, (2560, 1440), &known).size();
        assert_eq!(size("a"), MaxRes::P1080);
        assert_eq!(size("b"), MaxRes::Native, "a size it can't pick is ignored");
        assert_eq!(size("c"), MaxRes::Native);
    }
}
