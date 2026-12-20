//! ffmpeg / ffprobe helpers: probing, still frames, and the preview player.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Probe {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub vcodec: String,
    /// Total bitrate in bits/s.
    pub bitrate: u64,
    pub audio_streams: usize,
    /// Stream titles if the file has them.
    pub audio_titles: Vec<String>,
}

pub fn probe(path: &Path) -> Option<Probe> {
    let out = crate::process::command("ffprobe")
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let mut p = Probe::default();
    let fmt = &v["format"];
    p.duration = fmt["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    p.bitrate = fmt["bit_rate"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
    for s in v["streams"].as_array()? {
        match s["codec_type"].as_str() {
            Some("video") if p.width == 0 => {
                p.width = s["width"].as_u64().unwrap_or(0) as u32;
                p.height = s["height"].as_u64().unwrap_or(0) as u32;
                p.vcodec = s["codec_name"].as_str().unwrap_or("").to_string();
                let rate = s["avg_frame_rate"].as_str().or(s["r_frame_rate"].as_str()).unwrap_or("0/1");
                p.fps = parse_rate(rate);
                if p.fps <= 0.0 || p.fps > 1000.0 {
                    p.fps = parse_rate(s["r_frame_rate"].as_str().unwrap_or("60/1"));
                }
                if p.duration <= 0.0 {
                    p.duration = s["duration"].as_str().and_then(|x| x.parse().ok()).unwrap_or(0.0);
                }
            }
            Some("audio") => {
                p.audio_streams += 1;
                p.audio_titles.push(s["tags"]["title"].as_str().unwrap_or("").to_string());
            }
            _ => {}
        }
    }
    if p.bitrate == 0
        && p.duration > 0.0
        && let Ok(m) = std::fs::metadata(path)
    {
        p.bitrate = (m.len() as f64 * 8.0 / p.duration) as u64;
    }
    (p.width > 0).then_some(p)
}

fn parse_rate(s: &str) -> f64 {
    match s.split_once('/') {
        Some((a, b)) => {
            let (a, b): (f64, f64) = (a.parse().unwrap_or(0.0), b.parse().unwrap_or(1.0));
            if b == 0.0 { 0.0 } else { a / b }
        }
        None => s.parse().unwrap_or(0.0),
    }
}

pub struct RgbaFrame {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

/// Decode one frame at `t` seconds, scaled to `width` (height keeps aspect).
pub fn frame_at(path: &Path, t: f64, width: u32, src_w: u32, src_h: u32) -> Option<RgbaFrame> {
    let (w, h) = scaled(width, src_w, src_h);
    let out = crate::process::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-ss", &format!("{:.3}", t.max(0.0))])
        .arg("-i")
        .arg(path)
        .args(["-frames:v", "1", "-vf", &format!("scale={w}:{h}:flags=bilinear"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    (out.stdout.len() >= w * h * 4).then(|| RgbaFrame { w, h, data: out.stdout[..w * h * 4].to_vec() })
}

pub fn scaled(width: u32, src_w: u32, src_h: u32) -> (usize, usize) {
    let w = width.min(src_w.max(2)) & !1;
    let h = ((w as f64 * src_h.max(1) as f64 / src_w.max(1) as f64).round() as u32) & !1;
    (w.max(2) as usize, h.max(2) as usize)
}

/// Write a JPEG thumbnail for the library grid.
pub fn make_thumbnail(path: &Path, out: &Path, duration: f64) -> bool {
    if let Some(dir) = out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let t = (duration * 0.35).min(duration - 0.1).max(0.0);
    crate::process::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-ss", &format!("{t:.2}")])
        .arg("-i")
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "4"])
        .arg(out)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

// ---------------------------------------------------------------------------
// Preview player: one ffmpeg process decodes video into RGBA for the UI and
// plays the mixed audio through PulseAudio/PipeWire, paced in real time by
// `-re`, so picture and sound stay together without an audio library.

pub struct Player {
    child: Option<Child>,
    stop: Arc<AtomicBool>,
    /// Decoded frames waiting for their presentation time.
    queue: Arc<Mutex<std::collections::VecDeque<(f64, RgbaFrame)>>>,
    clock: Mutex<Option<(std::time::Instant, f64)>>,
    reader_done: Arc<AtomicBool>,
    pub start_pos: f64,
}

pub struct PlayRequest<'a> {
    pub path: &'a Path,
    pub start: f64,
    pub end: f64,
    pub width: u32,
    pub src_w: u32,
    pub src_h: u32,
    pub fps: f64,
    /// Per-track gain (0.0 = muted), in stream order.
    pub volumes: Vec<f32>,
}

impl Player {
    pub fn start(req: PlayRequest) -> Option<Player> {
        let (w, h) = scaled(req.width, req.src_w, req.src_h);
        let fps = req.fps.clamp(1.0, 60.0);
        let len = (req.end - req.start).max(0.05);
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-re",
            "-readrate_initial_burst",
            "0",
            "-ss",
            &format!("{:.3}", req.start),
        ]);
        cmd.args(["-t", &format!("{len:.3}")]);
        cmd.arg("-i").arg(req.path);

        let mut fc = format!("[0:v:0]scale={w}:{h}:flags=bilinear,fps={fps:.3},format=rgba[v]");
        let audible: Vec<(usize, f32)> = req.volumes.iter().copied().enumerate().filter(|(_, v)| *v > 0.001).collect();
        if !audible.is_empty() {
            for (i, v) in &audible {
                fc.push_str(&format!(";[0:a:{i}]volume={v:.3},aresample=48000[a{i}]"));
            }
            let ins: String = audible.iter().map(|(i, _)| format!("[a{i}]")).collect();
            fc.push_str(&format!(";{ins}amix=inputs={}:normalize=0:duration=longest[aout]", audible.len()));
        }
        cmd.args(["-filter_complex", &fc]);
        cmd.args(["-map", "[v]", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
        if !audible.is_empty() {
            #[cfg(windows)]
            cmd.args(["-map", "[aout]", "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:2"]);
            #[cfg(unix)]
            // A short PulseAudio buffer makes the sound card pace the whole
            // pipeline, which keeps picture and sound together.
            cmd.args([
                "-map",
                "[aout]",
                "-ac",
                "2",
                "-f",
                "pulse",
                "-buffer_duration",
                "60",
                "-name",
                "MimiClip",
                "-stream_name",
                "Clip preview",
                "default",
            ]);
        }
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        if !audible.is_empty() {
            cmd.args(["-loglevel", "quiet"]).stderr(Stdio::piped());
        }
        let mut child = cmd.spawn().ok()?;
        #[cfg(windows)]
        if let Some(pcm) = child.stderr.take() {
            thread::spawn(move || crate::audio::play(pcm));
        }
        let mut out = child.stdout.take()?;
        let stop = Arc::new(AtomicBool::new(false));
        let queue: Arc<Mutex<std::collections::VecDeque<(f64, RgbaFrame)>>> = Arc::new(Mutex::new(Default::default()));
        let reader_done = Arc::new(AtomicBool::new(false));
        let (s2, q2, d2) = (stop.clone(), queue.clone(), reader_done.clone());
        let start = req.start;
        thread::spawn(move || {
            let size = w * h * 4;
            let mut n: u64 = 0;
            loop {
                if s2.load(Ordering::Relaxed) {
                    break;
                }
                // Back-pressure: keep at most a few frames decoded ahead.
                while q2.lock().unwrap().len() >= 6 && !s2.load(Ordering::Relaxed) {
                    thread::sleep(std::time::Duration::from_millis(2));
                }
                let mut buf = vec![0u8; size];
                if out.read_exact(&mut buf).is_err() {
                    break;
                }
                let pts = start + n as f64 / fps;
                n += 1;
                q2.lock().unwrap().push_back((pts, RgbaFrame { w, h, data: buf }));
            }
            d2.store(true, Ordering::Relaxed);
        });
        Some(Player { child: Some(child), stop, queue, clock: Mutex::new(None), reader_done, start_pos: start })
    }

    /// The newest frame that is due now (frames are paced by wall clock
    /// from the first one shown).
    pub fn take_frame(&self) -> Option<(f64, RgbaFrame)> {
        let mut q = self.queue.lock().unwrap();
        let front_pts = q.front()?.0;
        let mut clock = self.clock.lock().unwrap();
        let (t0, p0) = *clock.get_or_insert((std::time::Instant::now(), front_pts));
        let due = p0 + t0.elapsed().as_secs_f64();
        let mut out = None;
        while q.front().is_some_and(|f| f.0 <= due + 0.001) {
            out = q.pop_front();
        }
        out
    }

    pub fn is_finished(&self) -> bool {
        self.reader_done.load(Ordering::Relaxed) && self.queue.lock().unwrap().is_empty()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            thread::spawn(move || {
                let _ = c.wait();
            });
        }
    }
}

// ---------------------------------------------------------------------------

/// "Decode the frame at `t`, `width` pixels wide, of a `src_w`×`src_h` video."
struct FrameRequest {
    path: PathBuf,
    t: f64,
    width: u32,
    src_w: u32,
    src_h: u32,
}

/// Background worker that serves "frame at t" requests, newest wins.
pub struct FrameWorker {
    req: Arc<Mutex<Option<FrameRequest>>>,
    pub result: Arc<Mutex<Option<(f64, RgbaFrame)>>>,
    wake: std::sync::mpsc::Sender<()>,
}

impl FrameWorker {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let req: Arc<Mutex<Option<FrameRequest>>> = Arc::new(Mutex::new(None));
        let result = Arc::new(Mutex::new(None));
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let (r2, res2) = (req.clone(), result.clone());
        thread::spawn(move || {
            while rx.recv().is_ok() {
                while rx.try_recv().is_ok() {}
                let job = r2.lock().unwrap().take();
                if let Some(r) = job
                    && let Some(f) = frame_at(&r.path, r.t, r.width, r.src_w, r.src_h)
                {
                    *res2.lock().unwrap() = Some((r.t, f));
                    ctx.request_repaint();
                }
            }
        });
        FrameWorker { req, result, wake: tx }
    }

    pub fn request(&self, path: &Path, t: f64, width: u32, sw: u32, sh: u32) {
        *self.req.lock().unwrap() = Some(FrameRequest { path: path.to_path_buf(), t, width, src_w: sw, src_h: sh });
        let _ = self.wake.send(());
    }
}

pub fn human_size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} GB", b / 1024.0 / 1024.0 / 1024.0)
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / 1024.0 / 1024.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn human_time(secs: f64) -> String {
    let s = secs.max(0.0);
    let m = (s / 60.0).floor() as u64;
    let r = s - m as f64 * 60.0;
    if m > 0 { format!("{m}:{r:04.1}") } else { format!("{r:.1}s") }
}

pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_streams_frames_in_real_time() {
        let dir = std::env::temp_dir().join(format!("mimiclip-player-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("p.mp4");
        assert!(
            std::process::Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=60:duration=4"])
                .args(["-f", "lavfi", "-i", "sine=duration=4", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-shortest"])
                .arg(&src)
                .status()
                .unwrap()
                .success()
        );
        let pr = probe(&src).unwrap();
        // Muted so the test is silent (no pulse output is opened).
        let p = Player::start(PlayRequest {
            path: &src,
            start: 1.0,
            end: 2.5,
            width: 640,
            src_w: pr.width,
            src_h: pr.height,
            fps: pr.fps,
            volumes: vec![0.0],
        })
        .unwrap();
        let t0 = std::time::Instant::now();
        let mut frames = 0;
        let mut last = 0.0;
        while !p.is_finished() && t0.elapsed().as_secs() < 6 {
            if let Some((pts, f)) = p.take_frame() {
                assert_eq!((f.w, f.h), (640, 360));
                assert!(pts >= last);
                last = pts;
                frames += 1;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let wall = t0.elapsed().as_secs_f64();
        println!("{frames} frames shown, last pts {last:.2}, wall {wall:.2}s");
        assert!(p.is_finished());
        assert!(last > 2.3 && last < 2.55, "pts {last}");
        assert!(wall > 1.4 && wall < 1.75, "should play in real time, took {wall}");
        let still = frame_at(&src, 3.0, 320, pr.width, pr.height).unwrap();
        assert_eq!((still.w, still.h), (320, 180));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
