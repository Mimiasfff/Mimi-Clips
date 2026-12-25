use super::{Leash, MOST_PIXELS, Probe, RgbaFrame, scaled};
use crate::hold::Hold;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

const MOST: f64 = 96.0;
const WIDE: u32 = 256;
const SHORT: f64 = 2000.0;
const BEARABLE: f64 = 8000.0;
const LONG: f64 = 600.0;
const FEW: usize = 6;

struct Glimpse {
    from: f64,
    to: f64,
    frame: RgbaFrame,
}

#[derive(Default)]
struct Seen {
    all: Vec<Glimpse>,
    upto: f64,
    done: bool,
}

pub struct Glimpses {
    seen: Arc<Mutex<Seen>>,
    leash: Leash,
}

impl Drop for Glimpses {
    fn drop(&mut self) {
        self.leash.cut();
    }
}

pub fn places(n: usize, secs: f64) -> impl Iterator<Item = f64> {
    (0..n).map(move |i| secs * (i as f64 + 0.5) / n as f64)
}

impl Glimpses {
    pub fn new(path: &Path, src: &Probe, jumps: usize, ctx: &egui::Context) -> Glimpses {
        let all = Glimpses { seen: Arc::default(), leash: Leash::default() };
        let (path, src, ctx) = (path.to_path_buf(), src.clone(), ctx.clone());
        let reader = Reader { path, src, ctx, seen: all.seen.clone(), leash: all.leash.clone() };
        std::thread::spawn(move || reader.look(jumps));
        all
    }

    pub fn near(&self, t: f64, than: f64) -> Option<(f64, RgbaFrame)> {
        let seen = self.seen.hold();
        if !seen.done && seen.upto < t {
            return None;
        }
        let after = seen.all.partition_point(|g| g.from <= t);
        let far = |g: &Glimpse| (t.clamp(g.from, g.to) - t).abs();
        let both = seen.all.get(after.saturating_sub(1)..(after + 1).min(seen.all.len()))?;
        let best = both.iter().min_by(|a, b| far(a).total_cmp(&far(b))).filter(|g| far(g) < than)?;
        Some((t.clamp(best.from, best.to), best.frame.clone()))
    }
}

struct Reader {
    path: PathBuf,
    src: Probe,
    ctx: egui::Context,
    seen: Arc<Mutex<Seen>>,
    leash: Leash,
}

impl Reader {
    fn look(&self, jumps: usize) {
        let pictures = self.src.duration * self.src.fps;
        if self.src.duration > LONG {
            self.jump(jumps);
        } else if pictures <= SHORT || (self.pass(true) < FEW && pictures <= BEARABLE) {
            self.pass(false);
        }
        self.seen.hold().done = true;
        self.ctx.request_repaint();
    }

    fn pass(&self, whole_only: bool) -> usize {
        let rate = (MOST / self.src.duration.max(0.05)).min(self.src.fps.max(1.0));
        let mut cmd = reader();
        if whole_only {
            cmd.args(["-discard:v", "nokey", "-skip_frame", "nokey"]);
        }
        cmd.arg("-i").arg(&self.path);
        cmd.args(["-map", "0:v:0", "-vf", &format!("fps={rate:.6}:start_time=0:round=up,{}", self.small())]);
        self.read(cmd, |i| i as f64 / rate, !whole_only)
    }

    fn jump(&self, jumps: usize) -> usize {
        let (mut cmd, mut graph, mut parts) = (reader(), String::new(), String::new());
        let all: Vec<f64> = places(jumps, self.src.duration).collect();
        for (i, t) in all.iter().enumerate() {
            cmd.args(["-threads", "1", "-skip_frame", "nokey", "-noaccurate_seek", "-ss", &format!("{t:.3}"), "-i"]).arg(&self.path);
            graph += &format!("[{i}:v:0]trim=end_frame=1,setpts=0,{}[p{i}];", self.small());
            parts += &format!("[p{i}]");
        }
        cmd.args(["-filter_complex", &format!("{graph}{parts}concat=n={jumps}[out]"), "-map", "[out]"]);
        self.read(cmd, |i| all.get(i).copied().unwrap_or(self.src.duration), false)
    }

    fn small(&self) -> String {
        let (w, h) = scaled(WIDE, self.src.width, self.src.height);
        format!("scale={w}:{h}:flags=bilinear,{}null", crate::hdr::to_normal(self.src.hdr))
    }

    fn read(&self, mut cmd: Command, when: impl Fn(usize) -> f64, exact: bool) -> usize {
        cmd.args(["-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        if !self.leash.start(&mut cmd) {
            return 0;
        }
        let Some(mut out) = self.leash.output() else { return 0 };
        *self.seen.hold() = Seen::default();
        let (w, h) = scaled(WIDE, self.src.width, self.src.height);
        for i in 0.. {
            let Some(frame) = RgbaFrame::read(w, h, &mut out) else { break };
            let (at, mut seen) = (when(i), self.seen.hold());
            seen.upto = at;
            match seen.all.last_mut().filter(|g| g.frame.data() == frame.data()) {
                Some(same) if exact => same.to = at,
                Some(_) => {}
                None => seen.all.push(Glimpse { from: at, to: at, frame }),
            }
            drop(seen);
            self.ctx.request_repaint();
        }
        self.leash.end(true);
        self.seen.hold().all.len()
    }
}

fn reader() -> Command {
    let mut cmd = crate::process::in_background("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-max_pixels", MOST_PIXELS]);
    cmd
}

#[cfg(test)]
mod tests {
    use super::super::probe;
    use super::*;
    use std::time::{Duration, Instant};

    fn film(name: &str, picture: &str, more: &[&str]) -> (PathBuf, Probe) {
        let to = std::env::temp_dir().join(format!("mimiclip-{name}-{}.mp4", std::process::id()));
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", picture, "-c:v", "libx264"]);
        cmd.args(["-preset", "ultrafast", "-pix_fmt", "yuv420p"]).args(more).arg(&to);
        assert!(cmd.status().unwrap().success());
        let src = probe(&to).unwrap();
        (to, src)
    }

    fn all(path: &Path, src: &Probe, jumps: usize) -> Glimpses {
        let glimpses = Glimpses::new(path, src, jumps, &egui::Context::default());
        let began = Instant::now();
        while !glimpses.seen.hold().done && began.elapsed().as_secs() < 30 {
            std::thread::sleep(Duration::from_millis(10));
        }
        println!("{} pictures in {:?}", glimpses.seen.hold().all.len(), began.elapsed());
        glimpses
    }

    fn grey(g: &Glimpses, t: f64, than: f64) -> Option<(f64, u8)> {
        g.near(t, than).map(|(at, f)| (at, f.data()[(f.h / 2 * f.w + f.w / 2) * 4]))
    }

    const STEPS: &str = "color=black:s=640x360:r=30:d=20,format=gray,geq=lum='16+20*floor(T)/2',format=yuv420p";

    #[test]
    fn short_clips_are_seen_picture_by_picture() {
        let (path, src) = film("glimpses-short", STEPS, &[]);
        let g = all(&path, &src, 14);
        let mut last = None;
        for t in [0.0, 3.0, 7.5, 12.2, 19.9] {
            let (at, now) = grey(&g, t, 0.3).unwrap_or_else(|| panic!("nothing at {t}"));
            assert!((at - t).abs() < 0.3 && last.replace(now).is_none_or(|l| now > l), "{t}: {at}, {now} after {last:?}");
        }
        assert_eq!(grey(&g, 5.0, 0.0), None, "nothing is nearer than the same picture");
        let still: usize = g.seen.hold().all.iter().filter(|g| g.to > g.from).count();
        assert!(still >= 15, "pictures that stay the same are kept once: {still}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn long_clips_are_seen_in_whole_pictures() {
        let (path, src) = film("glimpses-long", &STEPS.replace("d=20", "d=80").replace("20*", "5*"), &["-g", "60"]);
        let g = all(&path, &src, 14);
        for t in [1.0, 33.0, 79.0] {
            let (at, now) = grey(&g, t, 4.0).unwrap();
            assert!((f64::from(now) - (16.0 + 2.5 * at.floor())).abs() < 6.0, "{t}: the picture of {at} is {now}");
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn sessions_are_seen_at_a_few_places() {
        let (path, src) =
            film("glimpses-session", "color=black:s=64x36:r=2:d=900,format=gray,geq=lum='16+T/5',format=yuv420p", &["-g", "8"]);
        let g = all(&path, &src, 5);
        assert_eq!(g.seen.hold().all.len(), 5);
        let greys: Vec<u8> = places(5, src.duration).map(|t| grey(&g, t, 1.0).unwrap().1).collect();
        assert!(greys.is_sorted() && greys[4] > greys[0] + 100, "{greys:?}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn reading_ends_with_the_page() {
        let (path, src) = film("glimpses-gone", "testsrc2=size=1280x720:rate=60:duration=20", &[]);
        let g = Glimpses::new(&path, &src, 14, &egui::Context::default());
        while g.seen.hold().all.is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let (seen, began) = (g.seen.clone(), Instant::now());
        drop(g);
        while Arc::strong_count(&seen) > 1 && began.elapsed().as_secs() < 3 {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(began.elapsed() < Duration::from_millis(500), "it stopped after {:?}", began.elapsed());
        std::thread::sleep(Duration::from_millis(100));
        let _ = std::fs::remove_file(path);
    }
}
