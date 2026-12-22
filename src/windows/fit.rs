use crate::{
    config::{Config, MaxRes},
    encoders::Encoder,
};
use std::{
    collections::BTreeMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
};

const AUTO: [MaxRes; 3] = [MaxRes::Native, MaxRes::P1440, MaxRes::P1080];
const PATIENCE: u32 = 2;
const REMEMBERED: usize = 32;
const FULL_HD: f64 = 1920.0 * 1080.0;
const USUAL: f64 = 8.5;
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

pub fn usual_size(screen: (u32, u32), fps: u32, limit: u32) -> MaxRes {
    Fit::with(String::new(), screen, fps, f64::from(limit), &Known::new()).size()
}

fn work((w, h): (u32, u32)) -> f64 {
    0.49 + 0.51 * f64::from(w) * f64::from(h) / FULL_HD
}

impl Fit {
    pub fn new(cfg: &Config, screen: (u32, u32), enc: &Encoder) -> Self {
        let mut h = DefaultHasher::new();
        (screen, cfg.fps, enc.key(), cfg.effort, cfg.steady_fps, cfg.gpu_limit, crate::desktop::gpu_names()).hash(&mut h);
        Self::with(format!("{:016x}", h.finish()), screen, cfg.fps, f64::from(cfg.gpu_limit), &known())
    }

    fn with(key: String, screen: (u32, u32), fps: u32, limit: f64, known: &Known) -> Self {
        let mut sizes: Vec<(MaxRes, f64)> = AUTO.iter().map(|s| (*s, work(scaled(screen, *s)))).collect();
        sizes.dedup_by(|b, a| scaled(screen, a.0) == scaled(screen, b.0));
        let expected = USUAL * f64::from(fps) / 60.0;
        let fits = sizes.iter().position(|(_, work)| expected * work <= limit).unwrap_or(sizes.len() - 1);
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
        let new = |screen, fps, limit| Fit::with("a".into(), screen, fps, limit, &Known::new());
        for (screen, fps, limit, wanted) in [
            ((2560, 1440), 60, 10.0, MaxRes::P1080),
            ((2560, 1440), 60, 15.0, MaxRes::Native),
            ((2560, 1440), 30, 10.0, MaxRes::Native),
            ((3840, 2160), 60, 13.0, MaxRes::P1440),
            ((3840, 2160), 60, 5.0, MaxRes::P1080),
            ((1920, 1080), 240, 5.0, MaxRes::Native),
        ] {
            assert_eq!(new(screen, fps, limit).size(), wanted, "{screen:?} at {fps} fps under {limit} %");
        }

        let mut f = new((2560, 1440), 60, 15.0);
        assert!(!f.judge(20.0), "one busy moment isn't enough");
        assert!(!f.judge(6.0));
        assert!(!f.judge(20.0));
        assert!(f.judge(20.0), "this card needs more than most");
        assert_eq!(f.size(), MaxRes::P1080);
        assert!((0..9).all(|_| !f.judge(30.0)), "1080p is as small as it goes by itself");

        let mut f = new((3840, 2160), 60, 25.0);
        f.judge(35.0);
        assert!(f.judge(35.0));
        assert_eq!(f.size(), MaxRes::P1440, "a step is enough");
        let mut f = new((3840, 2160), 60, 25.0);
        f.judge(60.0);
        assert!(f.judge(60.0));
        assert_eq!(f.size(), MaxRes::P1080, "or straight to the smallest");
    }

    #[test]
    fn the_size_that_worked_is_used_again() {
        let known = Known::from([("a".to_string(), MaxRes::P1080), ("b".to_string(), MaxRes::P720)]);
        let size = |key: &str| Fit::with(key.into(), (2560, 1440), 60, 15.0, &known).size();
        assert_eq!(size("a"), MaxRes::P1080);
        assert_eq!(size("b"), MaxRes::Native, "a size it can't pick is ignored");
        assert_eq!(size("c"), MaxRes::Native);
    }
}
