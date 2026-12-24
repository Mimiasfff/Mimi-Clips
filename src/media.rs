use eframe::egui;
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
    pub bitrate: u64,
    pub audio_streams: usize,
    pub audio_titles: Vec<String>,
    #[serde(default)]
    pub hdr: Option<u32>,
    #[serde(default)]
    pub only_changes: bool,
    #[serde(default)]
    pub odd: bool,
    #[serde(default)]
    pub rev: u32,
}

pub const PROBE_REV: u32 = 2;
const MOST_PIXELS: &str = "40000000";
const TALLEST: f64 = 4096.0;

const RATE_NOTE: &str = "Recorded with MimiClip at ";

#[cfg_attr(unix, allow(dead_code))]
pub fn rate_note(fps: u32) -> String {
    format!("{RATE_NOTE}{fps} fps")
}

fn noted_rate(description: &str) -> Option<f64> {
    let fps = description.strip_prefix(RATE_NOTE)?.strip_suffix(" fps")?.parse().ok()?;
    (1.0..=240.0).contains(&fps).then_some(fps)
}

pub fn probe(path: &Path) -> Option<Probe> {
    let out = crate::process::command("ffprobe")
        .args(["-v", "error", "-max_pixels", MOST_PIXELS, "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let mut p = Probe { rev: PROBE_REV, ..Probe::default() };
    let fmt = &v["format"];
    p.odd = in_pieces(path);
    let noted = noted_rate(fmt["tags"]["description"].as_str().unwrap_or(""));
    p.only_changes = noted.is_some();
    p.duration = fmt["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    p.bitrate = fmt["bit_rate"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
    for s in v["streams"].as_array()? {
        match s["codec_type"].as_str() {
            Some("video") if p.width == 0 && s["disposition"]["attached_pic"] != 1 => {
                p.width = s["width"].as_u64().unwrap_or(0) as u32;
                p.height = s["height"].as_u64().unwrap_or(0) as u32;
                let turned = s["side_data_list"].as_array().into_iter().flatten().find_map(|d| d["rotation"].as_i64()).unwrap_or(0);
                p.odd |= turned % 360 != 0;
                if turned % 180 != 0 {
                    std::mem::swap(&mut p.width, &mut p.height);
                }
                if matches!(s["color_transfer"].as_str(), Some("smpte2084" | "arib-std-b67")) {
                    p.hdr = Some(crate::hdr::read_tag(fmt["tags"]["comment"].as_str().unwrap_or("")));
                }
                p.vcodec = s["codec_name"].as_str().unwrap_or("").to_string();
                let avg = parse_rate(s["avg_frame_rate"].as_str().unwrap_or("0/1"));
                let r = parse_rate(s["r_frame_rate"].as_str().unwrap_or("0/1"));
                p.fps = if let Some(fps) = noted {
                    fps
                } else if r > 0.0 && (avg - r).abs() < r * 0.01 {
                    snap_rate(r)
                } else {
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
                p.odd |= !matches!(s["codec_name"].as_str(), Some("aac" | "mp3" | "opus" | "flac"));
            }
            _ => p.odd = true,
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

fn in_pieces(path: &Path) -> bool {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let mut head = [0; 16];
    for n in 0..64 {
        if f.read_exact(&mut head[..8]).is_err() || (n == 0 && &head[4..8] != b"ftyp") {
            return false;
        }
        let size = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
            1 if f.read_exact(&mut head[8..]).is_ok() => u64::from_be_bytes(head[8..].try_into().unwrap_or_default()).saturating_sub(16),
            size => u64::from(size).saturating_sub(8),
        };
        if &head[4..8] == b"moof" {
            return true;
        }
        if size == 0 || f.seek(SeekFrom::Current(size as i64)).is_err() {
            return false;
        }
    }
    false
}

pub fn measured(path: &Path) -> Option<f64> {
    let out = crate::process::command("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().filter_map(|l| l.trim().trim_end_matches(',').parse().ok()).reduce(f64::max).filter(|d| *d > 0.0)
}

const COMMON_RATES: [f64; 18] =
    [23.976, 24.0, 25.0, 29.97, 30.0, 48.0, 50.0, 59.94, 60.0, 72.0, 75.0, 90.0, 100.0, 119.88, 120.0, 144.0, 165.0, 240.0];

fn snap_rate(fps: f64) -> f64 {
    let near = COMMON_RATES.iter().copied().min_by(|a, b| (a - fps).abs().total_cmp(&(b - fps).abs()));
    match near {
        Some(c) if (c - fps).abs() <= c * 0.03 => c,
        _ => fps.round().max(1.0),
    }
}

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

impl RgbaFrame {
    pub fn image(&self) -> egui::ColorImage {
        egui::ColorImage::from_rgba_premultiplied([self.w, self.h], &self.data)
    }
}

pub fn pixels(picture: &image::RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], picture.as_raw())
}

pub fn frame_at(path: &Path, t: f64, width: u32, src: &Probe) -> Option<RgbaFrame> {
    let (w, h) = scaled(width, src.width, src.height);
    let tone = crate::hdr::to_normal(src.hdr);
    let out = crate::process::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-ss", &format!("{:.3}", t.max(0.0))])
        .arg("-i")
        .arg(path)
        .args(["-frames:v", "1", "-vf", &format!("scale={w}:{h}:flags=bilinear,{tone}null"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    (out.stdout.len() >= w * h * 4).then(|| RgbaFrame { w, h, data: out.stdout[..w * h * 4].to_vec() })
}

pub fn scaled(width: u32, src_w: u32, src_h: u32) -> (usize, usize) {
    let tall = src_h.max(1) as f64 / src_w.max(1) as f64;
    let w = width.min(src_w.max(2)).min((TALLEST / tall) as u32) & !1;
    let h = ((w as f64 * tall).round() as u32) & !1;
    (w.max(2) as usize, h.max(2) as usize)
}

pub fn make_thumbnail(path: &Path, out: &Path, duration: f64, hdr: Option<u32>) -> bool {
    if let Some(dir) = out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let t = (duration * 0.35).min(duration - 0.1).max(0.0);
    let part = out.with_extension(format!("part.{}", out.extension().unwrap_or_default().to_string_lossy()));
    let made = crate::process::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-ss", &format!("{t:.2}")])
        .arg("-i")
        .arg(path)
        .args(["-frames:v", "1", "-vf", &format!("scale=480:-2,{}null", crate::hdr::to_normal(hdr)), "-q:v", "4"])
        .arg(&part)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let made = made && std::fs::rename(&part, out).is_ok();
    if !made {
        let _ = std::fs::remove_file(&part);
    }
    made
}

pub const CUT_PREROLL_MS: u64 = if cfg!(windows) { 2000 } else { 600 };
const AV_DELAY: f64 = 0.075;
#[cfg(unix)]
const PULSE_BUFFER_MS: u32 = 40;

pub struct Player {
    speed: f64,
    audio: Arc<Mutex<Option<Child>>>,
    #[cfg(windows)]
    audio_ready: Arc<AtomicBool>,
    #[cfg(unix)]
    audio_cmd: Mutex<Option<std::process::Command>>,
    mixer: Mutex<Mixer>,
    stop: Arc<AtomicBool>,
    queue: Arc<Mutex<std::collections::VecDeque<(f64, RgbaFrame)>>>,
    clock: Mutex<Option<(std::time::Instant, f64)>>,
    audio_at: Mutex<Option<std::time::Instant>>,
    reader_done: Arc<AtomicBool>,
    frame_dt: f64,
    pub start_pos: f64,
}

#[cfg(test)]
thread_local! {
    static TEST_AUDIO_WAV: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

struct Mixer {
    stdin: Option<std::process::ChildStdin>,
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

#[cfg(unix)]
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
    pub src: &'a Probe,
    pub fps: f64,
    pub volumes: Vec<f32>,
    pub duck: Option<&'a crate::export::Duck>,
}

fn lead(fps: f64) -> f64 {
    ((AV_DELAY * fps).round() + 0.5) / fps
}

impl Player {
    pub fn start(req: PlayRequest) -> Option<Player> {
        let (w, h) = scaled(req.width, req.src.width, req.src.height);
        let tone = crate::hdr::to_normal(req.src.hdr);
        let fps = req.fps.clamp(1.0, 240.0);
        let len = (req.end - req.start).max(0.05);
        let path = req.path.to_owned();
        let start = req.start;
        let seek = move |cmd: &mut std::process::Command, offset: f64| {
            cmd.args(["-hide_banner", "-loglevel", "error", "-max_pixels", MOST_PIXELS, "-ss", &format!("{:.6}", start + offset)]);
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
                    let format = if tone.is_empty() { "nv12" } else { "p010" };
                    format!("scale_vaapi=w={w}:h={h}:format={format},hwdownload,format={format}")
                } else {
                    format!("scale={w}:{h}:flags=bilinear")
                };
                seek(&mut cmd, n as f64 / fps * speed);
                let timing = if speed == 1.0 { String::new() } else { format!("setpts=(PTS-STARTPTS)/{speed},") };
                cmd.args(["-map", "0:v:0", "-vf", &format!("{scale},{tone}{timing}fps={fps:.3},format=rgba")]);
                cmd.args(["-frames:v", &frames.to_string(), "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
                cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
                cmd
            }
        };

        let tracks = req.volumes.len();
        let audio_cmd = (tracks > 0).then(|| {
            let mut cmd = crate::process::command("ffmpeg");
            cmd.args(["-nostats", "-stats_period", "0.02"]);
            seek(&mut cmd, 0.);
            let gains: Vec<(usize, f32)> = req.volumes.iter().copied().enumerate().collect();
            let mut fc = crate::export::audio_graph(&gains, None, req.duck, req.speed.audio());
            #[cfg(test)]
            if let Some(wav) = TEST_AUDIO_WAV.with(|w| w.borrow().clone()) {
                fc.push_str(",arealtime[aout]");
                cmd.args(["-filter_complex", &fc, "-map", "[aout]", "-ac", "2", "-y"]).arg(wav);
                cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
                return cmd;
            }
            fc.push_str("[aout]");
            cmd.args(["-filter_complex", &fc, "-map", "[aout]", "-ac", "2"]);
            #[cfg(unix)]
            cmd.args(["-f", "pulse", "-buffer_duration", &PULSE_BUFFER_MS.to_string()]);
            #[cfg(unix)]
            cmd.args(["-name", "MimiClip", "-stream_name", "Clip preview", "default"]);
            cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
            #[cfg(windows)]
            cmd.args(["-ar", "48000", "-f", "f32le", "pipe:1"]).stdout(Stdio::piped());
            cmd
        });

        let stop = Arc::new(AtomicBool::new(false));
        let queue: Arc<Mutex<std::collections::VecDeque<(f64, RgbaFrame)>>> = Arc::new(Mutex::new(Default::default()));
        let reader_done = Arc::new(AtomicBool::new(false));
        let (s2, q2, d2) = (stop.clone(), queue.clone(), reader_done.clone());
        let cap = ((lead(fps) + 0.1) * fps).ceil() as usize + 2;
        thread::spawn(move || {
            let size = w * h * 4;
            let mut n: u64 = 0;
            #[cfg(windows)]
            let gpu: Option<&Path> = None;
            #[cfg(unix)]
            use std::os::fd::AsRawFd;
            #[cfg(unix)]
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
                #[cfg(unix)]
                let mut fd = libc::pollfd { fd: out.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                'decode: while n < frames && !s2.load(Ordering::Relaxed) {
                    if q2.lock().unwrap().len() >= cap {
                        thread::sleep(std::time::Duration::from_secs_f64((0.5 / fps).clamp(0.002, 0.02)));
                        continue;
                    }
                    let mut buf = vec![0u8; size];
                    let mut rest = &mut buf[..];
                    while !rest.is_empty() {
                        if s2.load(Ordering::Relaxed) || (hardware && n == 0 && began.elapsed().as_secs() >= 1) {
                            break 'decode;
                        }
                        #[cfg(windows)]
                        {
                            match out.read(rest) {
                                Ok(0) | Err(_) => break 'decode,
                                Ok(k) => rest = &mut rest[k..],
                            }
                        }
                        #[cfg(unix)]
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
        let audio = Arc::new(Mutex::new(None));
        #[cfg(windows)]
        let audio_ready = Arc::new(AtomicBool::new(audio_cmd.is_none()));
        #[cfg(windows)]
        if let Some(mut cmd) = audio_cmd {
            let (slot, ready, cancelled) = (audio.clone(), audio_ready.clone(), stop.clone());
            thread::spawn(move || {
                if let Ok(mut child) = cmd.spawn() {
                    let mut slot = slot.lock().unwrap();
                    if cancelled.load(Ordering::Acquire) {
                        drop(slot);
                        let _ = child.kill();
                        let _ = child.wait();
                    } else {
                        *slot = Some(child);
                    }
                }
                ready.store(true, Ordering::Release);
            });
        }
        Some(Player {
            speed,
            audio,
            #[cfg(windows)]
            audio_ready,
            #[cfg(unix)]
            audio_cmd: Mutex::new(audio_cmd),
            mixer: Mutex::new(Mixer { stdin: None, sent: req.volumes, last: None }),
            stop,
            queue,
            clock: Mutex::new(None),
            audio_at: Mutex::new(None),
            reader_done,
            frame_dt: 1.0 / fps,
            start_pos: start,
        })
    }

    pub fn take_frame(&self) -> Option<(f64, RgbaFrame)> {
        #[cfg(windows)]
        if !self.audio_ready.load(Ordering::Acquire) {
            return None;
        }
        let now = std::time::Instant::now();
        let mut q = self.queue.lock().unwrap();
        let mut clock = self.clock.lock().unwrap();
        if clock.is_none() {
            let front_pts = q.front()?.0;
            *clock = Some((now, front_pts - self.speed * lead(1.0 / self.frame_dt)));
            *self.audio_at.lock().unwrap() = Some(now);
        }
        let (t0, p0) = (*clock)?;
        let start_audio = self.audio_at.lock().unwrap().take_if(|t| now >= *t).is_some();
        #[cfg(unix)]
        if start_audio
            && let Some(mut cmd) = self.audio_cmd.lock().unwrap().take()
            && let Ok(mut child) = cmd.spawn()
        {
            self.mixer.lock().unwrap().stdin = child.stdin.take();
            *self.audio.lock().unwrap() = Some(child);
        }
        #[cfg(windows)]
        if start_audio && let Some(child) = self.audio.lock().unwrap().as_mut() {
            self.mixer.lock().unwrap().stdin = child.stdin.take();
            if let Some(pcm) = child.stdout.take() {
                thread::spawn(move || crate::audio::play(pcm));
            }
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

    pub fn next_change(&self) -> std::time::Duration {
        use std::time::{Duration, Instant};
        let soon = Duration::from_millis(4);
        let Some(next) = self.queue.lock().unwrap().front().map(|f| f.0) else { return soon };
        let Some(picture) = self.wall_time_of(next) else { return soon };
        let sound = *self.audio_at.lock().unwrap();
        let at = sound.map_or(picture, |s| s.min(picture));
        at.saturating_duration_since(Instant::now()).min(Duration::from_millis(50))
    }

    pub fn schedule(&self, at: std::time::Instant) {
        *self.clock.lock().unwrap() = Some((at, self.start_pos));
        let audio = at.checked_sub(std::time::Duration::from_secs_f64(AV_DELAY)).unwrap_or(at);
        *self.audio_at.lock().unwrap() = Some(audio);
    }

    pub fn wall_time_of(&self, t: f64) -> Option<std::time::Instant> {
        let (t0, p0) = (*self.clock.lock().unwrap())?;
        Some(t0 + std::time::Duration::from_secs_f64((t - p0).max(0.0) / self.speed))
    }

    pub fn set_volumes(&self, gains: &[f32]) {
        let mut m = self.mixer.lock().unwrap();
        if m.last.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(100)) {
            return;
        }
        let Some(i) = gains.iter().zip(&m.sent).position(|(g, s)| (g - s).abs() > 0.004) else { return };
        let Some(stdin) = m.stdin.as_mut() else { return };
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
        self.stop.store(true, Ordering::Release);
        let audio = self.audio.lock().unwrap().take();
        if let Some(mut c) = audio {
            let _ = c.kill();
            thread::spawn(move || {
                let _ = c.wait();
            });
        }
    }
}

struct FrameRequest {
    path: PathBuf,
    t: f64,
    width: u32,
    src: Probe,
}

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
                    && let Some(f) = frame_at(&r.path, r.t, r.width, &r.src)
                {
                    *res2.lock().unwrap() = Some((r.t, f));
                    ctx.request_repaint();
                }
            }
        });
        FrameWorker { req, result, wake: tx }
    }

    pub fn request(&self, path: &Path, t: f64, width: u32, src: &Probe) {
        *self.req.lock().unwrap() = Some(FrameRequest { path: path.to_path_buf(), t, width, src: src.clone() });
        let _ = self.wake.send(());
    }
}

pub const WAVE_BUCKETS: usize = 800;

#[derive(Clone, Debug, PartialEq)]
pub struct FrameDrop {
    pub start: f64,
    pub end: f64,
    pub fps: f64,
}

#[derive(Default)]
pub struct Analysis {
    pub peaks: Vec<Vec<f32>>,
    pub drops: Vec<FrameDrop>,
}

pub fn analyze(path: &Path, probe: &Probe) -> Analysis {
    let tracks: Vec<usize> = (0..probe.audio_streams).collect();
    thread::scope(|s| {
        let drops = s.spawn(|| if probe.only_changes { vec![] } else { frame_drops(path, probe.fps) });
        let peaks = waveforms(path, &tracks, probe.duration).unwrap_or_else(|| {
            let alone = |t: &usize| waveforms(path, &[*t], probe.duration).and_then(|mut w| w.pop());
            tracks.iter().map(|t| alone(t).unwrap_or_default()).collect()
        });
        Analysis { peaks, drops: drops.join().unwrap_or_default() }
    })
}

fn waveforms(path: &Path, tracks: &[usize], duration: f64) -> Option<Vec<Vec<f32>>> {
    const RATE: f64 = 2000.0;
    if tracks.is_empty() {
        return Some(vec![]);
    }
    let duration = duration.max(0.05);
    let pad = if tracks.len() > 1 { format!(",apad=whole_dur={duration:.3}") } else { String::new() };
    let mut graph: String =
        tracks.iter().map(|t| format!("[0:a:{t}]aformat=sample_fmts=s16:sample_rates={RATE}:channel_layouts=mono{pad}[w{t}];")).collect();
    graph.extend(tracks.iter().map(|t| format!("[w{t}]")));
    graph += &if tracks.len() > 1 { format!("amerge=inputs={}[out]", tracks.len()) } else { "anull[out]".into() };
    let mut child = crate::process::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-filter_complex", &graph, "-map", "[out]", "-f", "s16le", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let total = ((duration * RATE) as usize).max(1);
    let mut peaks = vec![vec![0u16; WAVE_BUCKETS]; tracks.len()];
    let step = 2 * tracks.len();
    let mut chunk = vec![0u8; step * 8192];
    let (mut held, mut at) = (0, 0);
    while let Ok(n) = out.read(&mut chunk[held..])
        && n > 0
    {
        held += n;
        let whole = held - held % step;
        for moment in chunk[..whole].chunks_exact(step) {
            let b = (at * WAVE_BUCKETS / total).min(WAVE_BUCKETS - 1);
            for (peak, s) in peaks.iter_mut().zip(moment.as_chunks::<2>().0) {
                peak[b] = peak[b].max(i16::from_le_bytes(*s).unsigned_abs());
            }
            at += 1;
        }
        chunk.copy_within(whole..held, 0);
        held -= whole;
    }
    let _ = child.wait();
    (at > 0).then(|| peaks.into_iter().map(|p| p.into_iter().map(|v| f32::from(v) / 32768.0).collect()).collect())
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

fn drops_from_timestamps(pts: &mut [f64], fps: f64) -> Vec<FrameDrop> {
    if fps <= 0.0 || pts.len() < 2 {
        return vec![];
    }
    pts.sort_by(f64::total_cmp);
    let dt = 1.0 / fps;
    let mut out: Vec<FrameDrop> = vec![];
    let mut cur: Option<(f64, f64, usize, f64)> = None;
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
    if m >= 60 {
        clock(s)
    } else if m > 0 {
        format!("{m}:{r:04.1}")
    } else {
        format!("{r:.1}s")
    }
}

pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_shapes_stay_small() {
        assert_eq!(scaled(960, 1920, 1080), (960, 540));
        assert_eq!(scaled(1080, 1080, 1920), (1080, 1920));
        assert_eq!(scaled(960, 100, 30_000), (12, 3600));
        assert_eq!(scaled(960, 2, 60_000), (2, 2));
    }

    #[test]
    fn huge_pictures_are_refused() {
        let src = std::env::temp_dir().join(format!("mimiclip-huge-{}.mkv", std::process::id()));
        for (size, fine) in [("320x180", true), ("8200x5000", false)] {
            let made = std::process::Command::new("ffmpeg")
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("color=black:size={size}:rate=1:duration=1"),
                ])
                .args(["-c:v", "mjpeg"])
                .arg(&src)
                .status();
            assert!(made.unwrap().success());
            assert_eq!(probe(&src).is_some(), fine, "{size}");
        }
        std::fs::remove_file(src).unwrap();
    }

    #[test]
    fn sound_waves_are_the_same_read_together_or_alone() {
        let dir = std::env::temp_dir().join(format!("mimiclip-waves-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("w.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=30:duration=4"])
            .args([
                "-f",
                "lavfi",
                "-i",
                "aevalsrc=0.8*sin(880*t)*mod(t\\,1):d=4:s=48000",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=300:duration=2",
            ])
            .args(["-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"])
            .arg(&src)
            .status();
        assert!(made.unwrap().success());
        let p = probe(&src).unwrap();
        let a = analyze(&src, &p);
        assert!(a.drops.is_empty());
        assert_eq!(a.peaks.len(), 2);
        for (t, together) in a.peaks.iter().enumerate() {
            let alone = waveforms(&src, &[t], p.duration).unwrap().pop().unwrap();
            let most = together.iter().zip(&alone).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(most < 0.005, "track {t} is off by {most}");
        }
        let loud = |w: &[f32]| w.iter().copied().fold(0.0, f32::max);
        assert!(loud(&a.peaks[0]) > 0.7 && loud(&a.peaks[1][..380]) > 0.05);
        assert!(loud(&a.peaks[1][420..]) < 0.01, "the shorter track is silent after it ends");
        let _ = std::fs::remove_dir_all(dir);
    }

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
        let p = Player::start(PlayRequest {
            speed: Speed::Normal,
            path: &src,
            start: 0.0,
            end: 3.0,
            width: 320,
            src: &Probe { width: 320, height: 180, ..Default::default() },
            fps: 60.0,
            volumes: vec![1.0, 0.0],
            duck: None,
        })
        .unwrap();
        let t0 = std::time::Instant::now();
        let (mut frames, mut last, mut longest) = (0, None, 0.0f64);
        while !p.is_finished() && t0.elapsed().as_secs() < 10 {
            if p.take_frame().is_some() {
                frames += 1;
                let now = std::time::Instant::now();
                longest = longest.max(last.replace(now).map_or(0.0, |l: std::time::Instant| (now - l).as_secs_f64()));
            }
            if p.wall_time_of(0.0).is_some_and(|t| t.elapsed().as_secs_f64() > 1.0) {
                p.set_volumes(&[0.1, 0.0]);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        drop(p);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(frames > 90 && longest < 0.7, "video kept playing: {frames} frames, longest wait {longest:.2} s");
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
        let mut clean: Vec<f64> = (0..600).map(|i| i as f64 / 60.0).collect();
        assert!(drops_from_timestamps(&mut clean, 60.0).is_empty());
    }

    #[test]
    fn variable_rate_clips_get_the_rate_they_were_recorded_at() {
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
        TEST_AUDIO_WAV.with(|w| *w.borrow_mut() = Some(dir.join("a.wav")));
        let p = Player::start(PlayRequest {
            speed: Speed::Normal,
            path: &src,
            start: 1.0,
            end: 2.5,
            width: 640,
            src: &pr,
            fps: pr.fps,
            volumes: vec![0.0],
            duck: None,
        })
        .unwrap();
        let t0 = std::time::Instant::now();
        let mut first = None;
        let mut frames = 0;
        let mut last = 0.0;
        while !p.is_finished() && t0.elapsed().as_secs() < 6 {
            if let Some((pts, f)) = p.take_frame() {
                first.get_or_insert_with(std::time::Instant::now);
                assert_eq!((f.w, f.h), (640, 360));
                assert!(pts >= last);
                last = pts;
                frames += 1;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        #[cfg(windows)]
        let first = first.and_then(|_| p.wall_time_of(1.0));
        let first = first.expect("nothing was shown");
        let startup = first.duration_since(t0).as_secs_f64();
        println!("first frame after {startup:.2}s");
        assert!(startup < 3.0, "decoder startup took {startup}s");
        let wall = first.elapsed().as_secs_f64();
        println!("{frames} frames shown, last pts {last:.2}, wall {wall:.2}s");
        assert!(p.is_finished());
        assert!(last > 2.3 && last < 2.55, "pts {last}");
        assert!(wall > 1.4 && wall < 1.75, "should play in real time, took {wall}");
        let still = frame_at(&src, 3.0, 320, &pr).unwrap();
        assert_eq!((still.w, still.h), (320, 180));
        drop(p);
        let slow = Player::start(PlayRequest {
            path: &src,
            start: 1.,
            end: 1.25,
            speed: Speed::Quarter,
            width: 480,
            src: &pr,
            fps: pr.fps,
            volumes: vec![],
            duck: None,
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
                src: &pr,
                fps: pr.fps,
                volumes: vols.clone(),
                duck: None,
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
                && at.saturating_duration_since(std::time::Instant::now()) < std::time::Duration::from_millis(CUT_PREROLL_MS)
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

    #[test]
    fn redraws_follow_the_clip() {
        use std::time::{Duration, Instant};
        let dir = std::env::temp_dir().join(format!("mimiclip-redraws-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("clip.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=3"])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
            .arg(&src)
            .status();
        assert!(made.unwrap().success());
        let probe = probe(&src).unwrap();
        let request = PlayRequest {
            speed: Speed::Normal,
            path: &src,
            start: 0.0,
            end: 3.0,
            width: 640,
            src: &probe,
            fps: 30.0,
            volumes: vec![],
            duck: None,
        };
        let player = Player::start(request).unwrap();
        let refresh = Duration::from_secs_f64(1.0 / 165.0);
        let (mut shown, mut draws, mut refreshes, mut wake) = (0, 0, 0, Instant::now());
        let mut tick = Instant::now();
        while !player.is_finished() {
            tick += refresh;
            if shown > 0 {
                refreshes += 1;
            }
            if Instant::now() >= wake {
                let picture = player.take_frame().is_some();
                shown += u32::from(picture);
                draws += u32::from(shown > 0);
                wake = Instant::now() + player.next_change();
            }
            std::thread::sleep(tick.saturating_duration_since(Instant::now()));
        }
        println!("{shown} pictures shown with {draws} redraws in {refreshes} screen refreshes");
        assert!(shown >= 80, "{shown} of 90 pictures shown");
        assert!(draws * 2 < refreshes, "{draws} redraws in {refreshes} refreshes");
        let _ = std::fs::remove_dir_all(dir);
    }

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
            src: &pr,
            fps: pr.fps,
            volumes: vols,
            duck: None,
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
