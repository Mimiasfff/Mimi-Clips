use super::Film;
use std::f32::consts::TAU;
use std::process::Stdio;

const RATE: usize = 8000;
const HOP: usize = 80;
const WINDOW: usize = 256;
const BANDS: usize = 6;
const EDGES: [f32; BANDS + 1] = [120.0, 300.0, 600.0, 1100.0, 1800.0, 2700.0, 3800.0];
const ROUGH: usize = 2;
const LEAST_SECS: f64 = 2.0;
const SURE: f32 = 5.5;
const MAYBE: f32 = 4.6;
const NEARBY: f32 = 4.3;
const NEAR: f64 = 3.0;

type Step = [f32; BANDS];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match {
    pub ahead: f64,
    pub sure: bool,
}

fn listen(film: &Film) -> Option<Vec<f32>> {
    let graph = film.sound(0, ",aresample=8000,aformat=channel_layouts=mono[out]")?;
    let out = crate::process::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-vn", "-i"])
        .arg(&film.path)
        .args(["-filter_complex", &graph, "-map", "[out]", "-f", "f32le", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some(out.stdout.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect())
}

fn spectrum(re: &mut [f32; WINDOW], im: &mut [f32; WINDOW]) {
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
        let half = size / 2;
        for k in 0..half {
            let (s, c) = (-TAU * k as f32 / size as f32).sin_cos();
            for a in (k..WINDOW).step_by(size) {
                let b = a + half;
                let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        size *= 2;
    }
}

fn steps(sound: &[f32]) -> Vec<Step> {
    let shape: Vec<f32> = (0..WINDOW).map(|i| 0.5 - 0.5 * (TAU * i as f32 / WINDOW as f32).cos()).collect();
    let bin = |hz: f32| (hz * WINDOW as f32 / RATE as f32).round() as usize;
    let mut loud: Vec<Step> = Vec::with_capacity(sound.len() / HOP);
    for part in sound.windows(WINDOW).step_by(HOP) {
        let (mut re, mut im) = ([0.0; WINDOW], [0.0; WINDOW]);
        for i in 0..WINDOW {
            re[i] = part[i] * shape[i];
        }
        spectrum(&mut re, &mut im);
        loud.push(std::array::from_fn(|b| {
            let power: f32 = (bin(EDGES[b])..bin(EDGES[b + 1])).map(|i| re[i] * re[i] + im[i] * im[i]).sum();
            (power + 1e-4).ln()
        }));
    }
    let rise = |i: usize, b: usize| loud[i][b] - loud[i.saturating_sub(3)][b];
    let last = loud.len().saturating_sub(1);
    let around = |i: usize| [i.saturating_sub(1), i, (i + 1).min(last)];
    let mut rises: Vec<Step> = (0..loud.len()).map(|i| std::array::from_fn(|b| around(i).map(|n| rise(n, b)).iter().sum())).collect();
    even_out(&mut rises);
    rises
}

fn even_out(all: &mut [Step]) {
    let n = all.len().max(1) as f32;
    for b in 0..BANDS {
        let middle = all.iter().map(|s| s[b]).sum::<f32>() / n;
        let spread = (all.iter().map(|s| (s[b] - middle).powi(2)).sum::<f32>() / n).sqrt().max(1e-3);
        for s in all.iter_mut() {
            s[b] = ((s[b] - middle) / spread).clamp(-4.0, 4.0);
        }
    }
}

fn rough(all: &[Step]) -> Vec<Step> {
    let mut few: Vec<Step> =
        all.as_chunks::<ROUGH>().0.iter().map(|c| std::array::from_fn(|b| c.iter().map(|s| s[b]).sum::<f32>() / ROUGH as f32)).collect();
    even_out(&mut few);
    few
}

fn alike(a: &[Step], b: &[Step], lag: i64, least: usize) -> f32 {
    let (from_a, from_b) = ((-lag).max(0) as usize, lag.max(0) as usize);
    let n = a.len().saturating_sub(from_a).min(b.len().saturating_sub(from_b));
    if n < least {
        return 0.0;
    }
    let sum: f32 =
        a[from_a..from_a + n].iter().zip(&b[from_b..from_b + n]).map(|(x, y)| (0..BANDS).map(|i| x[i] * y[i]).sum::<f32>()).sum();
    sum / ((n * BANDS) as f32).sqrt()
}

fn peak(scores: &[(i64, f32)], apart: i64) -> Option<(i64, f32)> {
    let best = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let rest: Vec<f32> = scores.iter().filter(|s| (s.0 - best.0).abs() > apart && s.1 != 0.0).map(|s| s.1).collect();
    let n = rest.len().max(1) as f32;
    let middle = rest.iter().sum::<f32>() / n;
    let spread = (rest.iter().map(|s| (s - middle).powi(2)).sum::<f32>() / n).sqrt().max(0.2);
    Some((best.0, (best.1 - middle) / spread))
}

fn matching(a: &[f32], b: &[f32], guess: f64) -> Option<Match> {
    let (fine_a, fine_b) = (steps(a), steps(b));
    let (few_a, few_b) = (rough(&fine_a), rough(&fine_b));
    let step = (HOP * ROUGH) as f64 / RATE as f64;
    let shorter = few_a.len().min(few_b.len());
    let least = ((LEAST_SECS / step) as usize).max(shorter / 6);
    if shorter < least {
        return None;
    }
    let scores: Vec<(i64, f32)> = (-(few_a.len() as i64)..few_b.len() as i64).map(|l| (l, alike(&few_a, &few_b, l, least))).collect();
    let apart = (1.0 / step) as i64;
    let (anywhere, clear) = peak(&scores, apart)?;
    let near = |l: i64| (l as f64 * step - guess).abs() < NEAR;
    let (found, sure) = if clear >= SURE || (clear >= NEARBY && near(anywhere)) {
        (anywhere, true)
    } else if clear >= MAYBE {
        (anywhere, false)
    } else {
        return None;
    };
    let (middle, least) = (found * ROUGH as i64, least * ROUGH);
    let close: Vec<(i64, f32)> = (middle - 6..=middle + 6).map(|l| (l, alike(&fine_a, &fine_b, l, least))).collect();
    let at = close[1..close.len() - 1].iter().enumerate().max_by(|x, y| x.1.1.total_cmp(&y.1.1))?.0 + 1;
    let (left, here, right) = (close[at - 1].1, close[at].1, close[at + 1].1);
    let bend = left - 2.0 * here + right;
    let extra = if bend < -1e-3 { (0.5 * (left - right) / bend).clamp(-0.5, 0.5) } else { 0.0 };
    Some(Match { ahead: (close[at].0 as f64 + f64::from(extra)) * HOP as f64 / RATE as f64, sure })
}

pub fn line_up(main: &Film, other: &Film, guess: f64) -> Option<Match> {
    matching(&listen(main)?, &listen(other)?, guess)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn noise(seed: &mut u64) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed % 20001) as f32 / 10000.0 - 1.0
    }

    pub fn talking(secs: f64, seed: u64) -> Vec<f32> {
        let (mut seed, mut out) = (seed | 1, Vec::new());
        while out.len() < (secs * RATE as f64) as usize {
            let (long, pitch) = (600 + (noise(&mut seed).abs() * 1500.0) as usize, 130.0 + noise(&mut seed) * 40.0);
            let bright = 3 + (noise(&mut seed).abs() * 18.0) as usize;
            let quiet = if noise(&mut seed) > 0.3 { (noise(&mut seed).abs() * 5000.0) as usize } else { 200 };
            out.extend((0..long).map(|i| {
                let t = i as f32 / RATE as f32;
                let swell = (std::f32::consts::PI * i as f32 / long as f32).sin();
                (1..bright).map(|h| (TAU * pitch * h as f32 * t).sin() / h as f32).sum::<f32>() * 0.12 * swell
            }));
            out.resize(out.len() + quiet, 0.0);
        }
        out
    }

    fn game(secs: f64, seed: u64) -> Vec<f32> {
        let (mut seed, mut level) = (seed | 1, 0.0f32);
        (0..(secs * RATE as f64) as usize)
            .map(|_| {
                if noise(&mut seed) > 0.9996 {
                    level = 0.5;
                }
                level *= 0.9995;
                noise(&mut seed) * (level + 0.02)
            })
            .collect()
    }

    fn mixed(voice: &[f32], game: &[f32], loud: f32) -> Vec<f32> {
        game.iter().enumerate().map(|(i, g)| g + voice.get(i).unwrap_or(&0.0) * loud).collect()
    }

    #[test]
    fn two_recordings_of_the_same_voices_are_lined_up() {
        let voices = talking(70.0, 77);
        let from = |secs: f64| (secs * RATE as f64) as usize;
        for (starts, long, loud, clear) in [(12.34, 30.0, 1.0, true), (3.21, 40.0, 0.6, true), (25.0, 20.0, 0.8, false)] {
            let main = mixed(&voices[from(10.0)..], &game(30.0, 5), loud);
            let other = mixed(&voices[from(starts)..], &game(long, 9), loud);
            let found = matching(&main, &other, 99.0).expect("they're talking in both");
            assert!((found.ahead - (10.0 - starts)).abs() < 0.02, "{} for {}", found.ahead, 10.0 - starts);
            assert_eq!(found.sure, clear, "{starts}");
            assert!(matching(&main, &other, 9.0 - starts).unwrap().sure, "it's about where it should be");
        }
        let (one, two) = (mixed(&talking(30.0, 3), &game(30.0, 5), 1.0), mixed(&talking(30.0, 4), &game(30.0, 9), 1.0));
        assert_eq!(matching(&one, &two, 0.0), None, "nothing is the same in these");
        assert_eq!(matching(&one[..4000], &two, 0.0), None, "too short to tell");
        assert_eq!(matching(&vec![0.0; 160_000], &vec![0.0; 160_000], 0.0), None, "silence");
    }
}
