//! ffmpeg / ffprobe helpers: probing, still frames, and the preview player.

use std::io::{Read, Write};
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
    /// `PROBE_REV` when this was taken; older cached probes are redone.
    #[serde(default)]
    pub rev: u32,
}

/// Bump when `probe` learns something new, so cached probes are redone.
/// 1: `fps` is the rate the clip was recorded at, not its average.
pub const PROBE_REV: u32 = 1;

pub fn probe(path: &Path) -> Option<Probe> {
    let out = crate::process::command("ffprobe")
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let mut p = Probe { rev: PROBE_REV, ..Probe::default() };
    let fmt = &v["format"];
    p.duration = fmt["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    p.bitrate = fmt["bit_rate"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
    for s in v["streams"].as_array()? {
        match s["codec_type"].as_str() {
            Some("video") if p.width == 0 => {
                p.width = s["width"].as_u64().unwrap_or(0) as u32;
                p.height = s["height"].as_u64().unwrap_or(0) as u32;
                p.vcodec = s["codec_name"].as_str().unwrap_or("").to_string();
                let avg = parse_rate(s["avg_frame_rate"].as_str().unwrap_or("0/1"));
                let r = parse_rate(s["r_frame_rate"].as_str().unwrap_or("0/1"));
                p.fps = if r > 0.0 && (avg - r).abs() < r * 0.01 {
                    snap_rate(r)
                } else {
                    // Variable frame rate (gpu-screen-recorder writes these):
                    // the average is dragged down wherever the game ran slow,
                    // and showing a 60 fps clip at, say, 56.6 fps drops a
                    // frame every few hundred ms.
                    recorded_rate(path).or((avg > 0.0).then_some(avg)).or((r > 0.0).then_some(r)).unwrap_or(60.0)
                };
                p.fps = p.fps.clamp(1.0, 1000.0);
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

/// Frame rates recordings are usually made at.
const COMMON_RATES: [f64; 18] =
    [23.976, 24.0, 25.0, 29.97, 30.0, 48.0, 50.0, 59.94, 60.0, 72.0, 75.0, 90.0, 100.0, 119.88, 120.0, 144.0, 165.0, 240.0];

/// The nearest common rate if `fps` is within 3 % of one, else `fps`
/// rounded.
fn snap_rate(fps: f64) -> f64 {
    let near = COMMON_RATES.iter().copied().min_by(|a, b| (a - fps).abs().total_cmp(&(b - fps).abs()));
    match near {
        Some(c) if (c - fps).abs() <= c * 0.03 => c,
        _ => fps.round().max(1.0),
    }
}

/// The rate a variable-frame-rate video was recorded at, from the frame
/// timestamps of its first minute.
fn recorded_rate(path: &Path) -> Option<f64> {
    let out = crate::process::command("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-read_intervals", "%+60"])
        .args(["-show_entries", "packet=pts_time", "-of", "csv=p=0"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let mut pts: Vec<f64> =
        String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim().trim_end_matches(',').parse().ok()).collect();
    rate_from_timestamps(&mut pts)
}

/// The usual gap between frames, taken at the lower quartile: slow
/// stretches (a game hitching, a loading screen) only make gaps longer,
/// so most of the short gaps are frames at the full rate.
fn rate_from_timestamps(pts: &mut [f64]) -> Option<f64> {
    pts.sort_by(f64::total_cmp);
    let mut gaps: Vec<f64> = pts.windows(2).map(|w| w[1] - w[0]).filter(|g| *g > 0.0005).collect();
    if gaps.len() < 8 {
        return None;
    }
    gaps.sort_by(f64::total_cmp);
    Some(snap_rate(1.0 / gaps[gaps.len() / 4]))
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
// Preview player. Picture and sound are two ffmpeg processes:
//
// * video is decoded to RGBA at real time (`-re`) into a short queue, and
//   the UI shows each frame when the wall clock says it is due;
// * sound is mixed and played through PulseAudio/PipeWire, paced by the
//   sound card.
//
// They used to share one process, but then the sound card's bursty pacing
// held up the picture and frames arrived late (about one in five dropped).
// The sound process starts when the first frame is ready, and pictures are
// shown `AV_DELAY` later than that, which is about how long the sound takes
// to come out of the speakers.

/// How long after the first frame is ready the sound is heard: ffmpeg
/// start-up plus the PulseAudio buffer below.
const AV_DELAY: f64 = 0.075;
/// PulseAudio buffer for the sound process, in ms.
const PULSE_BUFFER_MS: u32 = 40;

pub struct Player {
    speed: f64,
    audio: Mutex<Option<Child>>,
    /// The sound process, spawned once the first frame is ready.
    audio_cmd: Mutex<Option<std::process::Command>>,
    /// Volume changes for the sound process (see `set_volumes`).
    mixer: Mutex<Mixer>,
    stop: Arc<AtomicBool>,
    /// Decoded frames waiting for their presentation time.
    queue: Arc<Mutex<std::collections::VecDeque<(f64, RgbaFrame)>>>,
    /// (wall time, clip time) the clock is anchored at.
    clock: Mutex<Option<(std::time::Instant, f64)>>,
    /// When to start the sound process.
    audio_at: Mutex<Option<std::time::Instant>>,
    reader_done: Arc<AtomicBool>,
    /// Seconds a frame lasts.
    frame_dt: f64,
    pub start_pos: f64,
}

#[cfg(test)]
thread_local! {
    /// Tests: players started on this thread write their sound here.
    static TEST_AUDIO_WAV: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

struct Mixer {
    stdin: Option<std::process::ChildStdin>,
    /// Gains the sound process has now.
    sent: Vec<f32>,
    last: Option<std::time::Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    Normal,
    Half,
    Quarter,
}
impl Speed {
    pub fn rate(self) -> f64 {
        match self {
            Self::Normal => 1.,
            Self::Half => 0.5,
            Self::Quarter => 0.25,
        }
    }
    pub fn audio(self) -> &'static str {
        match self {
            Self::Normal => "",
            Self::Half => ",atempo=0.5",
            Self::Quarter => ",atempo=0.5,atempo=0.5",
        }
    }
}

// Prefer the discrete AMD card on hybrid desktops. Other drivers may
// not expose VRAM size, so retain render node order as a tie-breaker.
fn preview_device() -> Option<&'static Path> {
    static DEVICE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DEVICE
        .get_or_init(|| {
            let mut nodes = crate::encoders::render_nodes();
            nodes.sort_by_cached_key(|p| {
                let mem = Path::new("/sys/class/drm").join(p.file_name().unwrap()).join("device/mem_info_vram_total");
                std::cmp::Reverse(std::fs::read_to_string(mem).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or_default())
            });
            nodes.into_iter().next()
        })
        .as_deref()
}

pub struct PlayRequest<'a> {
    pub path: &'a Path,
    pub start: f64,
    pub end: f64,
    pub speed: Speed,
    pub width: u32,
    pub src_w: u32,
    pub src_h: u32,
    pub fps: f64,
    /// Per-track gain (0.0 = muted), in stream order.
    pub volumes: Vec<f32>,
}

/// Frames shown this much after the clock starts: the sound delay rounded
/// to whole frames, plus half a frame so each frame falls due halfway
/// between two screen refreshes (when the screen runs at the clip's rate)
/// and timer jitter can't push it a refresh early or late.
fn lead(fps: f64) -> f64 {
    ((AV_DELAY * fps).round() + 0.5) / fps
}

impl Player {
    pub fn start(req: PlayRequest) -> Option<Player> {
        let (w, h) = scaled(req.width, req.src_w, req.src_h);
        let fps = req.fps.clamp(1.0, 240.0);
        let len = (req.end - req.start).max(0.05);
        let path = req.path.to_owned();
        let start = req.start;
        let seek = move |cmd: &mut std::process::Command, offset: f64| {
            cmd.args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{:.6}", start + offset)]);
            cmd.args(["-t", &format!("{:.6}", len - offset)]);
            cmd.arg("-i").arg(&path);
        };

        let speed = req.speed.rate();
        let frames = ((len * fps / speed) - 1e-6).ceil().max(1.0) as u64;
        let video = {
            let seek = seek.clone();
            move |device: Option<&Path>, n: u64| {
                let mut cmd = crate::process::command("ffmpeg");
                cmd.args(["-nostdin", "-readrate", &speed.to_string()]);
                let scale = if let Some(node) = device {
                    cmd.args(["-hwaccel", "vaapi", "-hwaccel_device"]).arg(node).args(["-hwaccel_output_format", "vaapi"]);
                    format!("scale_vaapi=w={w}:h={h}:format=nv12,hwdownload,format=nv12")
                } else {
                    format!("scale={w}:{h}:flags=bilinear")
                };
                seek(&mut cmd, n as f64 / fps * speed);
                let timing = if speed == 1.0 { String::new() } else { format!("setpts=(PTS-STARTPTS)/{speed},") };
                cmd.args(["-map", "0:v:0", "-vf", &format!("{scale},{timing}fps={fps:.3},format=rgba")]);
                cmd.args(["-frames:v", &frames.to_string(), "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
                cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
                cmd
            }
        };

        // Every track goes into the mix, muted ones at 0, so volume and mute
        // changes are sent to the running process (`set_volumes`) instead of
        // restarting playback.
        let tracks = req.volumes.len();
        let audio_cmd = (tracks > 0).then(|| {
            let mut cmd = crate::process::command("ffmpeg");
            // ffmpeg reads filter commands from stdin; check it often.
            cmd.args(["-nostats", "-stats_period", "0.02"]);
            seek(&mut cmd, 0.);
            let mut fc = String::new();
            for (i, v) in req.volumes.iter().enumerate() {
                fc.push_str(&format!("[0:a:{i}]volume@t{i}=volume={:.3},aresample=48000[a{i}];", v.max(0.0)));
            }
            let ins: String = (0..tracks).map(|i| format!("[a{i}]")).collect();
            fc.push_str(&format!("{ins}amix=inputs={tracks}:normalize=0:duration=longest"));
            fc.push_str(req.speed.audio());
            #[cfg(test)]
            if let Some(wav) = TEST_AUDIO_WAV.with(|w| w.borrow().clone()) {
                // Tests: write the sound to a file, paced like a sound card.
                fc.push_str(",arealtime[aout]");
                cmd.args(["-filter_complex", &fc, "-map", "[aout]", "-ac", "2", "-y"]).arg(wav);
                cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
                return cmd;
            }
            fc.push_str("[aout]");
            cmd.args(["-filter_complex", &fc, "-map", "[aout]", "-ac", "2"]);
            cmd.args(["-f", "pulse", "-buffer_duration", &PULSE_BUFFER_MS.to_string()]);
            cmd.args(["-name", "MimiClip", "-stream_name", "Clip preview", "default"]);
            cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
            cmd
        });

        let stop = Arc::new(AtomicBool::new(false));
        let queue: Arc<Mutex<std::collections::VecDeque<(f64, RgbaFrame)>>> = Arc::new(Mutex::new(Default::default()));
        let reader_done = Arc::new(AtomicBool::new(false));
        let (s2, q2, d2) = (stop.clone(), queue.clone(), reader_done.clone());
        // Room for the frames decoded while the clock waits out the lead,
        // plus slack for decoding hiccups.
        let cap = ((lead(fps) + 0.1) * fps).ceil() as usize + 2;
        thread::spawn(move || {
            let size = w * h * 4;
            let mut n: u64 = 0;
            // The spawning thread owns the decoder until it is reaped.
            // Poll even during partial reads so cancellation and a stalled
            // hardware startup never block the UI.
            use std::os::fd::AsRawFd;
            // At thumbnail sizes device setup costs more than the short decode.
            let gpu = if w > 640 { preview_device() } else { None };
            for device in gpu.map(Some).into_iter().chain([None]) {
                let hardware = device.is_some();
                if s2.load(Ordering::Relaxed) || n >= frames {
                    break;
                }
                let mut cmd = video(device, n);
                let Ok(mut child) = cmd.spawn() else { continue };
                let mut out = child.stdout.take().unwrap();
                let began = std::time::Instant::now();
                let mut fd = libc::pollfd { fd: out.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                'decode: while n < frames && !s2.load(Ordering::Relaxed) {
                    if q2.lock().unwrap().len() >= cap {
                        thread::sleep(std::time::Duration::from_millis(2));
                        continue;
                    }
                    let mut buf = vec![0u8; size];
                    let mut rest = &mut buf[..];
                    while !rest.is_empty() {
                        if s2.load(Ordering::Relaxed) || (hardware && n == 0 && began.elapsed().as_secs() >= 1) {
                            break 'decode;
                        }
                        // SAFETY: fd points to one live pollfd and out owns its descriptor.
                        match unsafe { libc::poll(&mut fd, 1, 40) } {
                            0 => continue,
                            -1 => break 'decode,
                            _ => match out.read(rest) {
                                Ok(0) | Err(_) => break 'decode,
                                Ok(k) => rest = &mut rest[k..],
                            },
                        }
                    }

                    let pts = start + n as f64 / fps * speed;
                    n += 1;
                    q2.lock().unwrap().push_back((pts, RgbaFrame { w, h, data: buf }));
                }
                if n == frames || s2.load(Ordering::Relaxed) || n == 0 {
                    let _ = child.kill();
                }
                let status = child.wait().ok();
                if n > 0 && status.is_some_and(|s| s.success()) {
                    break;
                }
            }
            d2.store(true, Ordering::Relaxed);
        });
        Some(Player {
            speed,
            audio: Mutex::new(None),
            audio_cmd: Mutex::new(audio_cmd),
            mixer: Mutex::new(Mixer { stdin: None, sent: req.volumes.clone(), last: None }),
            stop,
            queue,
            clock: Mutex::new(None),
            audio_at: Mutex::new(None),
            reader_done,
            frame_dt: 1.0 / fps,
            start_pos: start,
        })
    }

    /// The newest frame that is due now. The clock starts (and the sound
    /// with it) the first time this is called with a frame ready; call it
    /// from the UI thread, which outlives the sound process.
    pub fn take_frame(&self) -> Option<(f64, RgbaFrame)> {
        let now = std::time::Instant::now();
        let mut q = self.queue.lock().unwrap();
        let mut clock = self.clock.lock().unwrap();
        if clock.is_none() {
            let front_pts = q.front()?.0;
            *clock = Some((now, front_pts - self.speed * lead(1.0 / self.frame_dt)));
            *self.audio_at.lock().unwrap() = Some(now);
        }
        let (t0, p0) = (*clock)?;
        // The sound starts AV_DELAY before it should be heard.
        let start_audio = self.audio_at.lock().unwrap().is_some_and(|t| now >= t);
        if start_audio
            && let Some(mut cmd) = self.audio_cmd.lock().unwrap().take()
            && let Ok(mut child) = cmd.spawn()
        {
            self.mixer.lock().unwrap().stdin = child.stdin.take();
            *self.audio.lock().unwrap() = Some(child);
        }
        if now < t0 {
            return None;
        }
        let due = p0 + (now - t0).as_secs_f64() * self.speed;
        let mut out = None;
        while q.front().is_some_and(|f| f.0 <= due) {
            out = q.pop_front();
        }
        out
    }

    /// Start playing exactly at `at` (instead of when the first frame is
    /// ready): the first frame is shown then and the sound is heard then.
    /// Used to join the next kept section on seamlessly at a cut. Call it
    /// before the first `take_frame`.
    pub fn schedule(&self, at: std::time::Instant) {
        *self.clock.lock().unwrap() = Some((at, self.start_pos));
        let audio = at.checked_sub(std::time::Duration::from_secs_f64(AV_DELAY)).unwrap_or(at);
        *self.audio_at.lock().unwrap() = Some(audio);
    }

    /// When the picture reaches clip time `t` (once the clock runs).
    pub fn wall_time_of(&self, t: f64) -> Option<std::time::Instant> {
        let (t0, p0) = (*self.clock.lock().unwrap())?;
        Some(t0 + std::time::Duration::from_secs_f64((t - p0).max(0.0) / self.speed))
    }

    /// Apply per-track gains (0 = muted) to the sound that is playing. Call
    /// it every frame: ffmpeg takes about one command per 100 ms, so changes
    /// are sent one track at a time at that pace and the newest value wins
    /// (dragging a slider never builds up a backlog).
    pub fn set_volumes(&self, gains: &[f32]) {
        let mut m = self.mixer.lock().unwrap();
        if m.last.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(100)) {
            return;
        }
        let Some(i) = gains.iter().zip(&m.sent).position(|(g, s)| (g - s).abs() > 0.004) else { return };
        let Some(stdin) = m.stdin.as_mut() else { return };
        // `c` is ffmpeg's "send a command to a filter" key.
        let line = format!("cvolume@t{i} -1 volume {:.3}\n", gains[i].max(0.0));
        if stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()).is_ok() {
            m.sent[i] = gains[i];
            m.last = Some(std::time::Instant::now());
        } else {
            m.stdin = None;
        }
    }

    pub fn is_finished(&self) -> bool {
        self.reader_done.load(Ordering::Relaxed) && self.queue.lock().unwrap().is_empty()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let audio = self.audio.get_mut().unwrap().take();
        if let Some(mut c) = audio {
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

// ---------------------------------------------------------------------------
// Timeline extras: audio waveforms and the places the recording dropped frames.

/// Waveform resolution: peaks per track across the whole clip.
pub const WAVE_BUCKETS: usize = 800;

/// A stretch where the recording has fewer frames than its rate (the game
/// or the PC was running slow, or the recorder skipped frames).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameDrop {
    pub start: f64,
    pub end: f64,
    /// Frames per second actually recorded there.
    pub fps: f64,
}

#[derive(Default)]
pub struct Analysis {
    /// Per audio track, `WAVE_BUCKETS` peak levels from 0 to 1.
    pub peaks: Vec<Vec<f32>>,
    pub drops: Vec<FrameDrop>,
}

/// Waveforms and frame drops for the editor timeline (a second or so of
/// work; run it on a background thread).
pub fn analyze(path: &Path, probe: &Probe) -> Analysis {
    let mut a = Analysis { drops: frame_drops(path, probe.fps), ..Default::default() };
    for i in 0..probe.audio_streams {
        a.peaks.push(waveform(path, i, probe.duration).unwrap_or_default());
    }
    a
}

/// Peak level of audio track `track` in `WAVE_BUCKETS` slices.
fn waveform(path: &Path, track: usize, duration: f64) -> Option<Vec<f32>> {
    const RATE: f64 = 2000.0;
    let out = crate::process::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-map", &format!("0:a:{track}"), "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let samples: Vec<i16> = out.stdout.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
    if samples.is_empty() {
        return None;
    }
    let total = (duration.max(0.05) * RATE) as usize;
    let mut peaks = vec![0f32; WAVE_BUCKETS];
    for (i, s) in samples.iter().enumerate() {
        let b = (i * WAVE_BUCKETS / total.max(1)).min(WAVE_BUCKETS - 1);
        peaks[b] = peaks[b].max((*s as f32).abs() / 32768.0);
    }
    Some(peaks)
}

fn frame_drops(path: &Path, fps: f64) -> Vec<FrameDrop> {
    let Ok(out) = crate::process::command("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
    else {
        return vec![];
    };
    let mut pts: Vec<f64> =
        String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim().trim_end_matches(',').parse().ok()).collect();
    drops_from_timestamps(&mut pts, fps)
}

/// Stretches with frames missing: gaps longer than 1.5 frames, merged when
/// less than a quarter second apart, kept if they last at least 0.3 s or
/// hold a hitch of 3+ frames.
fn drops_from_timestamps(pts: &mut [f64], fps: f64) -> Vec<FrameDrop> {
    if fps <= 0.0 || pts.len() < 2 {
        return vec![];
    }
    pts.sort_by(f64::total_cmp);
    let dt = 1.0 / fps;
    let mut out: Vec<FrameDrop> = vec![];
    // (start, end of the last slow gap, frames, biggest gap)
    let mut cur: Option<(f64, f64, usize, f64)> = None;
    // Normal frames since the last slow gap: part of the stretch only if
    // another slow gap follows soon.
    let mut pending = 0;
    let flush = |c: (f64, f64, usize, f64), out: &mut Vec<FrameDrop>| {
        let len = c.1 - c.0;
        if len >= 0.3 || c.3 >= 3.0 * dt {
            out.push(FrameDrop { start: c.0, end: c.1, fps: (c.2 as f64 / len.max(dt)).min(fps) });
        }
    };
    for w in pts.windows(2) {
        let gap = w[1] - w[0];
        if gap > 1.5 * dt {
            cur = Some(match cur {
                Some(c) if w[0] - c.1 < 0.7 => (c.0, w[1], c.2 + pending + 1, c.3.max(gap)),
                Some(c) => {
                    flush(c, &mut out);
                    (w[0], w[1], 1, gap)
                }
                None => (w[0], w[1], 1, gap),
            });
            pending = 0;
        } else {
            pending += 1;
        }
    }
    if let Some(c) = cur {
        flush(c, &mut out);
    }
    out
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
    fn volume_changes_reach_the_playing_sound() {
        let dir = std::env::temp_dir().join(format!("mimiclip-mix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("m.mp4");
        assert!(
            std::process::Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=60:duration=4"])
                .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=4", "-f", "lavfi", "-i", "sine=frequency=880:duration=4"])
                .args(["-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"])
                .arg(&src)
                .status()
                .unwrap()
                .success()
        );
        let wav = dir.join("out.wav");
        TEST_AUDIO_WAV.with(|w| *w.borrow_mut() = Some(wav.clone()));
        // Track 2 starts muted, track 1 at full volume.
        let p = Player::start(PlayRequest {
            speed: Speed::Normal,
            path: &src,
            start: 0.0,
            end: 3.0,
            width: 320,
            src_w: 320,
            src_h: 180,
            fps: 60.0,
            volumes: vec![1.0, 0.0],
        })
        .unwrap();
        let t0 = std::time::Instant::now();
        let mut frames = 0;
        while !p.is_finished() && t0.elapsed().as_secs() < 6 {
            if p.take_frame().is_some() {
                frames += 1;
            }
            // At 1 s, turn track 1 down to 10 %.
            if t0.elapsed().as_secs_f64() > 1.0 {
                p.set_volumes(&[0.1, 0.0]);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        drop(p);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(frames > 170, "video kept playing: {frames} frames");
        let peak = |from: f64| -> f64 {
            let out = std::process::Command::new("ffmpeg")
                .args(["-hide_banner", "-ss", &from.to_string(), "-t", "0.3", "-i"])
                .arg(&wav)
                .args(["-af", "volumedetect", "-f", "null", "-"])
                .output()
                .unwrap();
            let e = String::from_utf8_lossy(&out.stderr);
            e.split("max_volume: ").nth(1).and_then(|r| r.split(' ').next()).and_then(|v| v.parse().ok()).unwrap()
        };
        let (before, after) = (peak(0.4), peak(2.0));
        println!("peak before {before} dB, after {after} dB");
        assert!(before - after > 15.0, "volume change didn't apply: {before} -> {after}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slow_stretches_are_found() {
        // 2 s at 60, 1.5 s at 37, 2 s at 60, one 100 ms hitch, 1 s at 60.
        let mut pts = vec![];
        let mut t = 0.0;
        for (n, step, pause) in [(120, 1.0 / 60.0, 0.0), (55, 1.0 / 37.0, 0.0), (120, 1.0 / 60.0, 0.1), (60, 1.0 / 60.0, 0.0)] {
            for _ in 0..n {
                pts.push(t);
                t += step;
            }
            t += pause;
        }
        let d = drops_from_timestamps(&mut pts, 60.0);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!((d[0].start - 2.0).abs() < 0.05 && (d[0].end - 3.5).abs() < 0.1, "{d:?}");
        assert!((d[0].fps - 37.0).abs() < 2.0, "{d:?}");
        assert!(d[1].end - d[1].start < 0.2, "{d:?}");
        // A clean recording has none.
        let mut clean: Vec<f64> = (0..600).map(|i| i as f64 / 60.0).collect();
        assert!(drops_from_timestamps(&mut clean, 60.0).is_empty());
    }

    #[test]
    fn variable_rate_clips_get_the_rate_they_were_recorded_at() {
        // 11 s of a game at 37 fps, then 50 s at a steady 60 (with jitter):
        // the average is about 56.6, which is what made exports stutter.
        let mut pts = Vec::new();
        let mut t = 0.0;
        for i in 0..407 {
            pts.push(t);
            t += 1.0 / 37.0 + if i % 3 == 0 { 0.004 } else { -0.002 };
        }
        for i in 0..3000 {
            pts.push(t);
            t += 1.0 / 60.0 + if i % 7 == 0 { 0.0012 } else { -0.0002 };
        }
        assert_eq!(rate_from_timestamps(&mut pts), Some(60.0));
        let mut ntsc: Vec<f64> = (0..300).map(|i| i as f64 * 1001.0 / 30000.0).collect();
        assert_eq!(rate_from_timestamps(&mut ntsc), Some(29.97));
        let mut odd: Vec<f64> = (0..300).map(|i| i as f64 / 37.0).collect();
        assert_eq!(rate_from_timestamps(&mut odd), Some(37.0));
        assert_eq!(rate_from_timestamps(&mut [0.0, 0.1]), None);
        assert_eq!(snap_rate(143.6), 144.0);
        assert_eq!(snap_rate(60.001), 60.0);
    }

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
        // Sound goes to a file, not the speakers.
        TEST_AUDIO_WAV.with(|w| *w.borrow_mut() = Some(dir.join("a.wav")));
        let p = Player::start(PlayRequest {
            speed: Speed::Normal,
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
        drop(p);
        // A muted quarter-speed preview advances the source by 250 ms per
        // second of wall time, with no sound process.
        let slow = Player::start(PlayRequest {
            path: &src,
            start: 1.,
            end: 1.25,
            speed: Speed::Quarter,
            width: 480,
            src_w: pr.width,
            src_h: pr.height,
            fps: pr.fps,
            volumes: vec![],
        })
        .unwrap();
        let began = std::time::Instant::now();
        let mut last = 0.;
        while !slow.is_finished() && began.elapsed().as_secs() < 4 {
            if let Some((pts, _)) = slow.take_frame() {
                last = pts;
            }
            thread::sleep(std::time::Duration::from_millis(4));
        }
        assert!(slow.is_finished() && (1.22..1.25).contains(&last), "last pts {last}");
        let elapsed = slow.wall_time_of(1.25).unwrap() - slow.wall_time_of(1.).unwrap();
        assert!((elapsed.as_secs_f64() - 1.).abs() < 0.001);
        assert!(slow.audio.lock().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod pacing {
    use super::*;

    /// Plays 10–12 s then 15–17 s of `MIMICLIP_PACE_FILE` joined like the
    /// editor joins kept sections, and counts 60 Hz ticks with no new frame.
    #[test]
    #[ignore]
    fn seamless_cut() {
        let Ok(f) = std::env::var("MIMICLIP_PACE_FILE") else { return };
        let src = std::path::PathBuf::from(f);
        let pr = probe(&src).unwrap();
        let audio = std::env::var("MIMICLIP_PACE_AUDIO").is_ok();
        let vols: Vec<f32> = (0..pr.audio_streams).map(|i| if audio && i == 0 { 0.0011 } else { 0.0 }).collect();
        let start = |a: f64, b: f64| {
            Player::start(PlayRequest {
                speed: Speed::Normal,
                path: &src,
                start: a,
                end: b,
                width: 1280,
                src_w: pr.width,
                src_h: pr.height,
                fps: pr.fps,
                volumes: vols.clone(),
            })
            .unwrap()
        };
        let mut cur = start(10.0, 12.0);
        let mut next: Option<Player> = None;
        let mut joined = false;
        let tick = std::time::Duration::from_secs_f64(1.0 / 60.0);
        let mut t = std::time::Instant::now();
        let (mut shown, mut empty, mut last) = (0, 0, None::<f64>);
        let mut around_cut = vec![];
        loop {
            t += tick;
            if !joined
                && next.is_none()
                && let Some(at) = cur.wall_time_of(12.0)
                && at.saturating_duration_since(std::time::Instant::now()) < std::time::Duration::from_millis(600)
            {
                let n = start(15.0, 17.0);
                n.schedule(at);
                next = Some(n);
            }
            if cur.is_finished() {
                match next.take() {
                    Some(n) => {
                        cur = n;
                        joined = true;
                    }
                    None => break,
                }
            }
            match cur.take_frame() {
                Some((pts, _)) => {
                    if last.is_some_and(|l| (11.8..15.2).contains(&l)) || (14.9..15.2).contains(&pts) {
                        around_cut.push(format!("{pts:.3}"));
                    }
                    last = Some(pts);
                    shown += 1;
                }
                None if last.is_some() => {
                    empty += 1;
                    if last.is_some_and(|l| l > 11.9 && l < 15.1) {
                        around_cut.push("·".into());
                    }
                }
                None => {}
            }
            std::thread::sleep(t.saturating_duration_since(std::time::Instant::now()));
        }
        println!("shown {shown}, ticks with no new frame {empty}; around the cut: {}", around_cut.join(" "));
    }

    /// Plays `MIMICLIP_PACE_FILE` (from 10 s, 8 s long) the way the editor
    /// does on a 60 Hz screen and counts ticks that show no new frame or
    /// skip one. Run with `cargo test --release pacing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn preview_pacing() {
        let Ok(f) = std::env::var("MIMICLIP_PACE_FILE") else { return };
        let src = std::path::PathBuf::from(f);
        let pr = probe(&src).unwrap();
        let audio = std::env::var("MIMICLIP_PACE_AUDIO").is_ok();
        let vols = (0..pr.audio_streams).map(|i| if audio && i == 0 { 0.0011 } else { 0.0 }).collect();
        println!("fps {:.3}", pr.fps);
        if std::env::var("MIMICLIP_ANALYZE").is_ok() {
            let t = std::time::Instant::now();
            let a = analyze(&src, &pr);
            let loud: Vec<String> = a.peaks.iter().map(|p| format!("{:.2}", p.iter().cloned().fold(0.0, f32::max))).collect();
            println!("analyze took {:.2}s; drops {:?}; track peaks {loud:?}", t.elapsed().as_secs_f64(), a.drops);
            return;
        }
        let p = Player::start(PlayRequest {
            speed: Speed::Normal,
            path: &src,
            start: std::env::var("MIMICLIP_PACE_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(10.0),
            end: 18.0,
            width: 1280,
            src_w: pr.width,
            src_h: pr.height,
            fps: pr.fps,
            volumes: vols,
        })
        .unwrap();
        let tick = std::time::Duration::from_secs_f64(1.0 / 60.0);
        let begun = std::time::Instant::now();
        let mut next = std::time::Instant::now();
        let (mut shown, mut empty, mut skips, mut last) = (0, 0, 0, None::<f64>);
        let mut started = false;
        while !p.is_finished() {
            next += tick;
            if let Some((pts, _)) = p.take_frame() {
                if let Some(l) = last
                    && pts - l > 1.5 / pr.fps
                {
                    skips += 1;
                }
                if last.is_none() {
                    let e = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
                    println!("first frame shown at {e:.3}, {:.0} ms after start", begun.elapsed().as_secs_f64() * 1000.0);
                }
                last = Some(pts);
                shown += 1;
                started = true;
            } else if started {
                empty += 1;
            }
            std::thread::sleep(next.saturating_duration_since(std::time::Instant::now()));
        }
        println!("shown {shown}, ticks with no new frame {empty}, skipped frames {skips}");
    }
}
