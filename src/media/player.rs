use super::{Leash, MOST_PIXELS, Probe, RgbaFrame, scaled};
use crate::export::Duck;
use crate::hold::Hold;
use eframe::egui;
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

pub const CUT_PREROLL_MS: u64 = if cfg!(windows) { 2000 } else { 600 };
const AV_DELAY: f64 = 0.075;
const EASY_LOAD: f64 = 1920.0 * 1080.0 * 75.0;
const HELD: usize = 4;
const PATIENCE: Duration = Duration::from_secs(if cfg!(windows) { 2 } else { 1 });
#[cfg(unix)]
const PULSE_BUFFER_MS: u32 = 40;
#[cfg(test)]
mod tests;

#[derive(Default)]
struct Reeled {
    frames: Mutex<VecDeque<(f64, RgbaFrame)>>,
    moved: Condvar,
    rolling: AtomicBool,
    done: AtomicBool,
}

pub struct Player {
    speed: f64,
    fps: f64,
    video: Leash,
    audio: Leash,
    #[cfg(windows)]
    audio_ready: Arc<AtomicBool>,
    #[cfg(unix)]
    audio_cmd: Mutex<Option<Command>>,
    mixer: Mutex<Mixer>,
    reeled: Arc<Reeled>,
    clock: Mutex<Option<(Instant, f64)>>,
    audio_at: Mutex<Option<Instant>>,
    pub start_pos: f64,
}

#[cfg(test)]
thread_local! {
    static TEST_AUDIO_WAV: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub fn write_sound_to(wav: Option<PathBuf>) {
    TEST_AUDIO_WAV.with(|w| *w.borrow_mut() = wav);
}

struct Mixer {
    stdin: Option<ChildStdin>,
    sent: Vec<f32>,
    last: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Speed {
    Normal,
    Half,
    Quarter,
    Double,
    Four,
}

impl Speed {
    pub const ALL: [Speed; 5] = [Self::Quarter, Self::Half, Self::Normal, Self::Double, Self::Four];

    pub fn rate(self) -> f64 {
        match self {
            Self::Normal => 1.,
            Self::Half => 0.5,
            Self::Quarter => 0.25,
            Self::Double => 2.,
            Self::Four => 4.,
        }
    }

    pub fn audio(self) -> &'static str {
        match self {
            Self::Normal => "",
            Self::Half => ",atempo=0.5",
            Self::Quarter => ",atempo=0.5,atempo=0.5",
            Self::Double => ",atempo=2",
            Self::Four => ",atempo=2,atempo=2",
        }
    }

    pub fn pictures(self, fps: f64) -> String {
        let rate = self.rate();
        let thin = if rate > 1.0 { format!(",fps={fps:.3}") } else { String::new() };
        format!("setpts=(PTS-STARTPTS)/{rate}{thin}")
    }
}

#[cfg(windows)]
fn preview_device() -> Option<&'static Path> {
    Some(Path::new("d3d11va"))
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

#[cfg(windows)]
fn has_data(pipe: &impl std::os::windows::io::AsRawHandle) -> Option<bool> {
    let (null, mut ready) = (std::ptr::null_mut(), 0);
    let peek = windows_sys::Win32::System::Pipes::PeekNamedPipe;
    if unsafe { peek(pipe.as_raw_handle(), null, 0, null.cast(), &mut ready, null.cast()) } == 0 {
        return None;
    }
    Some(ready > 0)
}

#[cfg(unix)]
fn has_data(pipe: &impl std::os::fd::AsRawFd) -> Option<bool> {
    let mut fd = libc::pollfd { fd: pipe.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    match unsafe { libc::poll(&mut fd, 1, 0) } {
        -1 => None,
        n => Some(n > 0),
    }
}

#[derive(Clone, PartialEq)]
pub struct PlayRequest {
    pub path: PathBuf,
    pub start: f64,
    pub end: f64,
    pub speed: Speed,
    pub width: u32,
    pub src: Probe,
    pub fps: f64,
    pub volumes: Vec<f32>,
    pub duck: Option<Duck>,
}

fn lead(fps: f64) -> f64 {
    ((AV_DELAY * fps).round() + 0.5) / fps
}

type Pictures = dyn Fn(Option<&Path>, u64) -> Command + Send;

pub struct Reel {
    pub size: (usize, usize),
    pub start: f64,
    pub speed: f64,
    pub fps: f64,
    pub frames: u64,
    pub hardware: bool,
    pub video: Box<Pictures>,
    pub audio: Option<Command>,
    pub volumes: Vec<f32>,
}

pub fn player_input(cmd: &mut Command, path: &Path, from: f64, secs: f64) {
    cmd.args(["-max_pixels", MOST_PIXELS, "-ss", &format!("{from:.6}"), "-t", &format!("{secs:.6}"), "-i"]).arg(path);
}

pub fn to_speakers(mut cmd: Command, mut graph: String) -> Command {
    #[cfg(test)]
    if let Some(wav) = TEST_AUDIO_WAV.with(|w| w.borrow().clone()) {
        graph.push_str(",arealtime[aout]");
        cmd.args(["-filter_complex", &graph, "-map", "[aout]", "-ac", "2", "-y"]).arg(wav);
        cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        return cmd;
    }
    graph.push_str("[aout]");
    cmd.args(["-filter_complex", &graph, "-map", "[aout]", "-ac", "2"]);
    #[cfg(unix)]
    cmd.args(["-f", "pulse", "-buffer_duration", &PULSE_BUFFER_MS.to_string()]);
    #[cfg(unix)]
    cmd.args(["-name", "MimiClip", "-stream_name", "Clip preview", "default"]);
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    cmd.args(["-ar", "48000", "-f", "f32le", "pipe:1"]).stdout(Stdio::piped());
    cmd
}

pub fn sound_command() -> Command {
    let mut cmd = crate::process::command("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostats", "-stats_period", "0.02"]);
    cmd
}

impl Reeled {
    fn waits_for_room(&self, cap: usize, video: &Leash) -> bool {
        let full = |q: &mut VecDeque<_>| q.len() >= if self.rolling.load(Ordering::Relaxed) { cap } else { cap.min(HELD) };
        let waits = |q: &mut VecDeque<_>| full(q) && !video.is_cut();
        drop(self.moved.wait_while(self.frames.hold(), waits).unwrap_or_else(PoisonError::into_inner));
        !video.is_cut()
    }

    fn push(&self, at: f64, frame: RgbaFrame) -> bool {
        let mut q = self.frames.hold();
        q.push_back((at, frame));
        q.len() == 1
    }
}

fn starts_in_time(pipe: &std::process::ChildStdout, video: &Leash) -> bool {
    let began = Instant::now();
    while began.elapsed() < PATIENCE && !video.is_cut() {
        match has_data(pipe) {
            Some(false) => thread::sleep(Duration::from_millis(3)),
            ready => return ready.is_some(),
        }
    }
    false
}

impl Player {
    pub fn start(req: &PlayRequest, wake: &egui::Context) -> Player {
        let (w, h) = scaled(req.width, req.src.width, req.src.height);
        let tone = crate::hdr::to_normal(req.src.hdr);
        let fps = req.fps.clamp(1.0, 240.0);
        let len = (req.end - req.start).max(0.05);
        let (path, start) = (req.path.clone(), req.start);
        let speed = req.speed.rate();
        let frames = ((len * fps / speed) - 1e-6).ceil().max(1.0) as u64;
        let (before, after) = match req.speed {
            Speed::Normal => (String::new(), format!("fps={fps:.3},")),
            Speed::Double | Speed::Four => (req.speed.pictures(fps) + ",", String::new()),
            Speed::Half | Speed::Quarter => (String::new(), format!("{},fps={fps:.3},", req.speed.pictures(fps))),
        };
        let load = f64::from(req.src.width) * f64::from(req.src.height) * req.src.fps * speed;
        let hardware = if cfg!(windows) { load > EASY_LOAD } else { w > 640 };
        let video = move |device: Option<&Path>, n: u64| {
            let mut cmd = crate::process::command("ffmpeg");
            cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-readrate", &speed.to_string()]);
            let scale = match device {
                Some(api) if cfg!(windows) => {
                    cmd.arg("-hwaccel").arg(api).args(["-hwaccel_output_format", "d3d11"]);
                    format!("hwdownload,format=nv12|p010le,scale={w}:{h}:flags=bilinear")
                }
                Some(node) => {
                    cmd.args(["-hwaccel", "vaapi", "-hwaccel_device"]).arg(node).args(["-hwaccel_output_format", "vaapi"]);
                    let format = if tone.is_empty() { "nv12" } else { "p010" };
                    format!("scale_vaapi=w={w}:h={h}:format={format},hwdownload,format={format}")
                }
                None => format!("scale={w}:{h}:flags=bilinear"),
            };
            let done = n as f64 / fps * speed;
            player_input(&mut cmd, &path, start + done, len - done);
            cmd.args(["-map", "0:v:0", "-vf", &format!("{before}{scale},{tone}{after}format=rgba")]);
            cmd.args(["-frames:v", &frames.to_string(), "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
            cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
            cmd
        };

        let audio = (!req.volumes.is_empty()).then(|| {
            let mut cmd = sound_command();
            player_input(&mut cmd, &req.path, start, len);
            let gains: Vec<(usize, f32)> = req.volumes.iter().copied().enumerate().collect();
            to_speakers(cmd, crate::export::audio_graph(&gains, None, req.duck.as_ref(), req.speed.audio()))
        });
        let volumes = req.volumes.clone();
        Player::run(Reel { size: (w, h), start, speed, fps, frames, hardware, video: Box::new(video), audio, volumes }, wake)
    }

    pub fn run(reel: Reel, wake: &egui::Context) -> Player {
        let (speed, fps, start_pos, volumes) = (reel.speed, reel.fps, reel.start, reel.volumes.clone());
        let (video, audio, reeled) = (Leash::default(), Leash::default(), Arc::<Reeled>::default());
        #[cfg(windows)]
        let audio_ready = Arc::new(AtomicBool::new(reel.audio.is_none()));
        #[cfg(windows)]
        if let Some(mut cmd) = reel.audio {
            let (audio, ready, wake) = (audio.clone(), audio_ready.clone(), wake.clone());
            thread::spawn(move || {
                audio.start(&mut cmd);
                ready.store(true, Ordering::Release);
                wake.request_repaint();
            });
        }
        #[cfg(unix)]
        let audio_cmd = Mutex::new(reel.audio);
        let (pictures, leash, out, wake) = (reel.video, video.clone(), reeled.clone(), wake.clone());
        let (size, frames, hardware) = (reel.size, reel.frames, reel.hardware);
        thread::spawn(move || {
            let cap = ((lead(fps) + 0.1) * fps).ceil() as usize + 2;
            let mut n: u64 = 0;
            let device = if hardware { preview_device() } else { None };
            for device in device.map(Some).into_iter().chain([None]) {
                if n >= frames || leash.is_cut() {
                    break;
                }
                if !leash.start(&mut pictures(device, n)) {
                    continue;
                }
                let Some(mut pipe) = leash.output().filter(|p| device.is_none() || starts_in_time(p, &leash)) else {
                    leash.end(true);
                    continue;
                };
                while n < frames && out.waits_for_room(cap, &leash) {
                    let Some(frame) = RgbaFrame::read(size.0, size.1, &mut pipe) else { break };
                    let at = start_pos + n as f64 / fps * speed;
                    n += 1;
                    if out.push(at, frame) {
                        wake.request_repaint();
                    }
                }
                if leash.end(n == frames || n == 0) && n > 0 {
                    break;
                }
            }
            out.done.store(true, Ordering::Release);
            wake.request_repaint();
        });
        Player {
            speed,
            fps,
            video,
            audio,
            #[cfg(windows)]
            audio_ready,
            #[cfg(unix)]
            audio_cmd,
            mixer: Mutex::new(Mixer { stdin: None, sent: volumes, last: None }),
            reeled,
            clock: Mutex::new(None),
            audio_at: Mutex::new(None),
            start_pos,
        }
    }

    pub fn first(&self) -> Option<(f64, RgbaFrame)> {
        self.reeled.frames.hold().front().cloned()
    }

    pub fn take_frame(&self) -> Option<(f64, RgbaFrame)> {
        #[cfg(windows)]
        if !self.audio_ready.load(Ordering::Acquire) {
            return None;
        }
        let now = Instant::now();
        let mut q = self.reeled.frames.hold();
        if !self.reeled.rolling.swap(true, Ordering::Relaxed) {
            self.reeled.moved.notify_all();
        }
        let mut clock = self.clock.hold();
        if clock.is_none() {
            let front_pts = q.front()?.0;
            *clock = Some((now, front_pts - self.speed * lead(self.fps)));
            *self.audio_at.hold() = Some(now);
        }
        let (t0, p0) = (*clock)?;
        if self.audio_at.hold().take_if(|t| now >= *t).is_some() {
            self.start_audio();
        }
        if now < t0 {
            return None;
        }
        let due = p0 + (now - t0).as_secs_f64() * self.speed;
        let mut out = None;
        while q.front().is_some_and(|f| f.0 <= due) {
            out = q.pop_front();
        }
        if out.is_some() {
            self.reeled.moved.notify_all();
        }
        out
    }

    #[cfg(windows)]
    fn start_audio(&self) {
        self.mixer.hold().stdin = self.audio.input();
        if let Some(pcm) = self.audio.output() {
            thread::spawn(move || crate::audio::play(pcm));
        }
    }

    #[cfg(unix)]
    fn start_audio(&self) {
        if self.audio_cmd.hold().take().is_some_and(|mut cmd| self.audio.start(&mut cmd)) {
            self.mixer.hold().stdin = self.audio.input();
        }
    }

    pub fn next_change(&self) -> Duration {
        let next = self.reeled.frames.hold().front().map(|f| f.0);
        let Some(picture) = next.and_then(|t| self.wall_time_of(t)) else { return Duration::from_millis(250) };
        let sound = *self.audio_at.hold();
        let at = sound.map_or(picture, |s| s.min(picture));
        at.saturating_duration_since(Instant::now()).min(Duration::from_millis(50))
    }

    pub fn schedule(&self, at: Instant) {
        *self.clock.hold() = Some((at, self.start_pos));
        *self.audio_at.hold() = Some(at.checked_sub(Duration::from_secs_f64(AV_DELAY)).unwrap_or(at));
    }

    pub fn wall_time_of(&self, t: f64) -> Option<Instant> {
        let (t0, p0) = (*self.clock.hold())?;
        Some(t0 + Duration::from_secs_f64((t - p0).max(0.0) / self.speed))
    }

    pub fn set_volumes(&self, gains: &[f32]) {
        let mut m = self.mixer.hold();
        if m.last.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) {
            return;
        }
        let Some(i) = gains.iter().zip(&m.sent).position(|(g, s)| (g - s).abs() > 0.004) else { return };
        let Some(stdin) = m.stdin.as_mut() else { return };
        let line = format!("cvolume@t{i} -1 volume {:.3}\n", gains[i].max(0.0));
        if stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()).is_ok() {
            m.sent[i] = gains[i];
            m.last = Some(Instant::now());
        } else {
            m.stdin = None;
        }
    }

    pub fn is_finished(&self) -> bool {
        self.reeled.done.load(Ordering::Acquire) && self.reeled.frames.hold().is_empty()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.video.cut();
        self.audio.cut();
        drop(self.reeled.frames.hold());
        self.reeled.moved.notify_all();
    }
}
