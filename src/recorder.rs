//! Replay buffer backends.
//!
//! * `Gsr` drives gpu-screen-recorder in replay mode (`-r`). Works on Wayland
//!   through the desktop portal and on X11. Encodes with NVENC on NVIDIA,
//!   VA-API on AMD / Intel, Vulkan Video, or x264 on the CPU, and records
//!   each audio channel (Game / Chat / Mic / Music) as its own track.
//! * `Ffmpeg` is a pure-ffmpeg ring buffer for X11 sessions: it writes short
//!   MPEG-TS segments into RAM and stitches the last N seconds on save. It can
//!   use any encoder ffmpeg detected (NVENC, AMF, QSV, VA-API, Vulkan, CPU).

use crate::config::{self, Backend, Config, GsrEncoder, TrackKind};
use crate::encoders::{self, Encoder, GsrInfo, RateControl};
use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub enum RecEvent {
    Saved(PathBuf),
    Error(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum RecState {
    Idle,
    Running { since: Instant },
    Failed(String),
}

pub struct Recorder {
    child: Option<Child>,
    backend: Backend,
    pub state: RecState,
    tx: Sender<RecEvent>,
    pub rx: Receiver<RecEvent>,
    log: Arc<Mutex<VecDeque<String>>>,
    staging: PathBuf,
    ring_dir: PathBuf,
    pending_save: Option<(SystemTime, Instant)>,
    seen: HashSet<PathBuf>,
    replay_seconds: u32,
    /// Track names recorded into the current buffer, in stream order.
    pub tracks: Vec<TrackKind>,
    /// Wakes the UI when a background thread has news.
    ctx: eframe::egui::Context,
    /// Waits for a stopped recorder to exit (and tidies up after it), so
    /// stopping never freezes the window.
    reaper: Option<thread::JoinHandle<()>>,
}

impl Recorder {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let (tx, rx) = channel();
        Recorder {
            ctx,
            child: None,
            backend: Backend::Gsr,
            state: RecState::Idle,
            tx,
            rx,
            log: Arc::new(Mutex::new(VecDeque::new())),
            staging: PathBuf::new(),
            ring_dir: PathBuf::new(),
            pending_save: None,
            seen: HashSet::new(),
            replay_seconds: 60,
            tracks: vec![],
            reaper: None,
        }
    }

    /// Stop and wait until the recorder has really exited (restart, quit).
    pub fn stop_and_wait(&mut self) {
        self.stop();
        self.wait_for_reaper();
    }

    fn wait_for_reaper(&mut self) {
        if let Some(h) = self.reaper.take() {
            let _ = h.join();
        }
    }

    pub fn save_pending(&self) -> bool {
        self.pending_save.is_some()
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, RecState::Running { .. })
    }

    pub fn start(&mut self, cfg: &Config, encoders: &[Encoder], gsr: &GsrInfo) {
        // The old recorder must be fully gone (it may hold the screen-capture
        // session or the ring folder) before a new one starts.
        self.stop_and_wait();
        self.log.lock().unwrap().clear();
        self.backend = cfg.backend;
        self.replay_seconds = cfg.replay_seconds;
        self.staging = cfg.clips_dir.join(".replays");
        let _ = std::fs::create_dir_all(&self.staging);
        self.seen = list_media(&self.staging).into_iter().collect();
        self.tracks = gsr_audio(cfg).into_iter().map(|(k, _)| k).collect();

        let result = match cfg.backend {
            Backend::Gsr => self.spawn_gsr(cfg, gsr),
            Backend::Ffmpeg => self.spawn_ffmpeg(cfg, encoders),
        };
        match result {
            Ok(child) => {
                self.child = Some(child);
                self.state = RecState::Running { since: Instant::now() };
            }
            Err(e) => self.state = RecState::Failed(e),
        }
    }

    /// Ask the recorder to stop (SIGINT) and let a background thread wait
    /// for it, killing it if it takes longer than 3 s.
    pub fn stop(&mut self) {
        let child = self.child.take();
        let ring = (self.backend == Backend::Ffmpeg && !self.ring_dir.as_os_str().is_empty()).then(|| self.ring_dir.clone());
        if child.is_some() || ring.is_some() {
            self.wait_for_reaper();
            self.reaper = Some(thread::spawn(move || {
                if let Some(mut c) = child {
                    unsafe {
                        libc::kill(c.id() as i32, libc::SIGINT);
                    }
                    let deadline = Instant::now() + Duration::from_secs(3);
                    while Instant::now() < deadline && !matches!(c.try_wait(), Ok(Some(_))) {
                        thread::sleep(Duration::from_millis(30));
                    }
                    let _ = c.kill();
                    let _ = c.wait();
                }
                if let Some(r) = ring {
                    let _ = std::fs::remove_dir_all(r);
                }
            }));
        }
        self.pending_save = None;
        if !matches!(self.state, RecState::Failed(_)) {
            self.state = RecState::Idle;
        }
    }

    /// Ask the backend to write out the replay buffer: all of it, or only
    /// the last `secs` seconds.
    pub fn save(&mut self, secs: Option<u32>) -> bool {
        let Some(child) = &self.child else { return false };
        match self.backend {
            Backend::Gsr if secs.is_some() => {
                let secs = secs.unwrap_or(self.replay_seconds);
                // A shorter save goes through gsr's control socket.
                self.pending_save = Some((SystemTime::now() - Duration::from_secs(1), Instant::now()));
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                thread::spawn(move || {
                    let _ = match gsr_save_seconds(secs) {
                        Ok(p) => tx.send(RecEvent::Saved(p)),
                        Err(e) => tx.send(RecEvent::Error(format!("Couldn't save a short clip: {e}"))),
                    };
                    ctx.request_repaint();
                });
            }
            Backend::Gsr => {
                unsafe {
                    libc::kill(child.id() as i32, libc::SIGUSR1);
                }
                self.pending_save = Some((SystemTime::now() - Duration::from_secs(1), Instant::now()));
            }
            Backend::Ffmpeg => {
                let ring = self.ring_dir.clone();
                let out_dir = self.staging.clone();
                let secs = secs.unwrap_or(self.replay_seconds).min(self.replay_seconds);
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                thread::spawn(move || {
                    let _ = match stitch_ring(&ring, &out_dir, secs) {
                        Ok(p) => tx.send(RecEvent::Saved(p)),
                        Err(e) => tx.send(RecEvent::Error(e)),
                    };
                    ctx.request_repaint();
                });
            }
        }
        true
    }

    /// Call every frame: notices crashed backends and finished saves.
    pub fn poll(&mut self) {
        if let Some(c) = &mut self.child
            && let Ok(Some(status)) = c.try_wait()
        {
            let tail: Vec<String> = self.log.lock().unwrap().iter().rev().take(6).rev().cloned().collect();
            let msg = if tail.is_empty() { format!("Recorder exited ({status})") } else { tail.join("\n") };
            self.child = None;
            self.state = RecState::Failed(msg);
        }
        // Fallback detection of gsr saves: a new file in the staging folder.
        if let Some((since, asked)) = self.pending_save {
            for p in list_media(&self.staging) {
                if self.seen.contains(&p) {
                    continue;
                }
                let Ok(meta) = std::fs::metadata(&p) else { continue };
                let fresh = meta.modified().map_or(true, |m| m >= since);
                let settled = meta.modified().is_ok_and(|m| m.elapsed().unwrap_or_default() > Duration::from_millis(700));
                if fresh && settled && meta.len() > 0 {
                    self.seen.insert(p.clone());
                    self.pending_save = None;
                    let _ = self.tx.send(RecEvent::Saved(p));
                    break;
                }
            }
            if asked.elapsed() > Duration::from_secs(20) {
                self.pending_save = None;
                let _ = self.tx.send(RecEvent::Error("The recorder did not write a clip. Check Settings › Recording.".into()));
            }
        }
    }

    /// A save was handled (via stdout): stop the folder-watch fallback.
    pub fn mark_handled(&mut self, p: &Path) {
        self.seen.insert(p.to_path_buf());
        self.pending_save = None;
    }

    pub fn log_tail(&self) -> Vec<String> {
        self.log.lock().unwrap().iter().cloned().collect()
    }

    // -- gpu-screen-recorder -------------------------------------------------

    /// The recorder's process id, for the usage readout.
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    fn spawn_gsr(&mut self, cfg: &Config, gsr: &GsrInfo) -> Result<Child, String> {
        let Tuning { codec, args } = gsr_tuning(cfg, gsr, config::is_wayland());
        let mut cmd = crate::process::command("gpu-screen-recorder");
        cmd.args(["-w", &cfg.gsr_capture]);
        cmd.args(["-c", "mp4"]);
        cmd.args(["-f", &cfg.fps.to_string()]);
        cmd.args(["-r", &cfg.replay_seconds.to_string()]);
        cmd.args(["-k", &codec]);
        cmd.args(["-q", cfg.quality.gsr()]);
        cmd.args(["-ac", "aac"]);
        cmd.args(["-cursor", if cfg.show_cursor { "yes" } else { "no" }]);
        cmd.args(["-encoder", if cfg.gsr_encoder == GsrEncoder::Cpu { "cpu" } else { "gpu" }]);
        cmd.args(["-replay-storage", if cfg.replay_in_ram { "ram" } else { "disk" }]);
        cmd.args(&args);
        if cfg.gsr_capture == "portal" {
            cmd.args(["-restore-portal-session", "yes"]);
            let tok = crate::config::config_dir().join("portal-session-token");
            cmd.args(["-portal-session-token-filepath", &tok.display().to_string()]);
        }
        for (_, a) in gsr_audio(cfg) {
            cmd.args(["-a", &a]);
        }
        cmd.args(["-o", &self.staging.display().to_string()]);
        let _ = std::fs::remove_file(gsr_socket());
        cmd.args(["-ipc", &gsr_socket().display().to_string()]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        debug_cmd(&cmd);
        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "gpu-screen-recorder is not installed.".to_string()
            } else {
                format!("Could not start gpu-screen-recorder: {e}")
            }
        })?;

        // stdout: one line per saved replay, the file path.
        let out = child.stdout.take().unwrap();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let p = PathBuf::from(line.trim());
                if p.is_absolute() && p.extension().is_some() {
                    let _ = tx.send(RecEvent::Saved(p));
                    ctx.request_repaint();
                }
            }
            // The recorder exited: let the UI notice.
            ctx.request_repaint();
        });
        self.spawn_log_reader(child.stderr.take().unwrap());
        Ok(child)
    }

    fn spawn_log_reader(&self, err: impl std::io::Read + Send + 'static) {
        let log = self.log.clone();
        thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if debug() {
                    eprintln!("[recorder] {line}");
                }
                let mut l = log.lock().unwrap();
                l.push_back(line);
                while l.len() > 60 {
                    l.pop_front();
                }
            }
        });
    }

    // -- ffmpeg ring buffer (X11) ---------------------------------------------

    fn spawn_ffmpeg(&mut self, cfg: &Config, encoders: &[Encoder]) -> Result<Child, String> {
        if crate::config::is_wayland() && std::env::var_os("MIMICLIP_FORCE_X11GRAB").is_none() {
            return Err("The ffmpeg backend only works on X11. On Wayland use gpu-screen-recorder.".into());
        }
        let enc = pick_encoder(encoders, &cfg.ffmpeg_encoder, cfg.codec)
            .ok_or_else(|| "No working video encoder found for that codec.".to_string())?;
        let (w, h) = x11_screen_size().unwrap_or((1920, 1080));
        let kbps = ((w * h) as f64 * cfg.fps as f64 * cfg.quality.bpp() * enc.codec.efficiency() / 1000.0) as u32;
        let args = encoders::encoder_args(&enc, RateControl::Bitrate { kbps, two_pass_ok: false }, cfg.fps);

        let shm = PathBuf::from("/dev/shm");
        let base = if cfg.replay_in_ram && shm.is_dir() { shm } else { crate::config::cache_dir() };
        self.ring_dir = base.join(format!("mimiclip-ring-{}", unsafe { libc::getuid() }));
        let _ = std::fs::remove_dir_all(&self.ring_dir);
        std::fs::create_dir_all(&self.ring_dir).map_err(|e| e.to_string())?;

        let seg = 2u32;
        let wrap = cfg.replay_seconds / seg + 3;
        let display = std::env::var("DISPLAY").unwrap_or_else(|_| ":0".into());

        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
        cmd.args(&args.global);
        cmd.args(["-f", "x11grab", "-framerate", &cfg.fps.to_string()]);
        cmd.args(["-draw_mouse", if cfg.show_cursor { "1" } else { "0" }, "-i", &display]);

        // ffmpeg can only grab whole devices, so Chat / Music (per-app) tracks
        // are gsr-only; here Game = desktop output, Mic = default input.
        let mut audio_inputs = vec![];
        let mut tracks = vec![];
        for t in cfg.audio_tracks.iter().filter(|t| t.enabled) {
            match t.kind {
                TrackKind::Game => {
                    audio_inputs.push("@DEFAULT_MONITOR@".to_string());
                    tracks.push(TrackKind::Game);
                }
                TrackKind::Mic => {
                    let d = if t.device.is_empty() || t.device == "default_input" { "default".to_string() } else { t.device.clone() };
                    audio_inputs.push(d);
                    tracks.push(TrackKind::Mic);
                }
                _ => {}
            }
        }
        for a in &audio_inputs {
            cmd.args(["-f", "pulse", "-i", a]);
        }
        cmd.args(["-map", "0:v"]);
        if cfg.merge_audio && audio_inputs.len() > 1 {
            let ins: String = (1..=audio_inputs.len()).map(|i| format!("[{i}:a]")).collect();
            cmd.args(["-filter_complex", &format!("{ins}amix=inputs={}:normalize=0[aout]", audio_inputs.len())]);
            cmd.args(["-map", "[aout]"]);
            tracks = vec![TrackKind::Game];
        } else {
            for i in 1..=audio_inputs.len() {
                cmd.args(["-map", &format!("{i}:a")]);
            }
        }
        self.tracks = tracks;
        cmd.args(["-vf", if args.filter_tail.is_empty() { "format=yuv420p" } else { &args.filter_tail }]);
        cmd.args(&args.codec);
        cmd.args(["-force_key_frames", &format!("expr:gte(t,n_forced*{seg})")]);
        if !audio_inputs.is_empty() {
            cmd.args(["-c:a", "aac", "-b:a", "160k"]);
        }
        cmd.args(["-f", "segment", "-segment_time", &seg.to_string(), "-segment_wrap", &wrap.to_string()]);
        cmd.args(["-reset_timestamps", "1", "-segment_format", "mpegts"]);
        cmd.arg(self.ring_dir.join("seg%04d.ts"));
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        debug_cmd(&cmd);
        let mut child = cmd.spawn().map_err(|e| format!("Could not start ffmpeg: {e}"))?;
        self.spawn_log_reader(child.stderr.take().unwrap());
        Ok(child)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop_and_wait();
    }
}

static DEBUG_LOG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Settings › Advanced › "Detailed logging" (or MIMICLIP_DEBUG=1).
/// gpu-screen-recorder's control socket (`-ipc`).
fn gsr_socket() -> PathBuf {
    crate::config::runtime_dir().join("mimiclip-gsr.sock")
}

/// Ask gsr to save the last `secs` seconds; returns the saved file once it
/// has been written.
fn gsr_save_seconds(secs: u32) -> Result<PathBuf, String> {
    use std::io::Write;
    let mut s = std::os::unix::net::UnixStream::connect(gsr_socket()).map_err(|e| format!("recorder not reachable ({e})"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
    writeln!(s, "{}", serde_json::json!({"id": 1, "name": "save-replay", "data": {"seconds": secs}})).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&line).map_err(|_| format!("unexpected reply: {}", line.trim()))?;
    match (v["result"].as_str(), v["data"].as_str()) {
        (Some("ok"), Some(p)) => Ok(PathBuf::from(p)),
        (_, Some(e)) => Err(e.to_string()),
        _ => Err(format!("unexpected reply: {}", line.trim())),
    }
}

pub fn set_debug(on: bool) {
    DEBUG_LOG.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn debug() -> bool {
    DEBUG_LOG.load(std::sync::atomic::Ordering::Relaxed) || std::env::var_os("MIMICLIP_DEBUG").is_some()
}

fn debug_cmd(cmd: &Command) {
    if debug() {
        let args: Vec<String> = cmd.get_args().map(|a| format!("{:?}", a.to_string_lossy())).collect();
        eprintln!("[recorder] {} {}", cmd.get_program().to_string_lossy(), args.join(" "));
    }
}

/// The gsr `-a` arguments, one per recorded track, with the channel each
/// track holds (so the editor labels them in the same order). Chat / Music
/// with no apps listed record nothing and are left out; a merged recording
/// is one track labelled Game.
/// What `gsr_tuning` picked.
#[derive(Debug, PartialEq)]
pub struct Tuning {
    pub codec: String,
    pub args: Vec<String>,
}

/// Codec and extra gpu-screen-recorder options for this GPU and settings.
///
/// Measured on an RX 9060 XT (RDNA 4): the encoder itself costs ~1 % of a
/// core; what grows in games is the encoding work per frame and the replay
/// held in RAM. With the resource saver on:
/// * `-fm content` encodes only frames that actually changed (portal and
///   X11 capture; monitor capture falls back to gsr's default `vfr`).
/// * `-bm vbr` caps the bitrate, so a fast game can't balloon the replay
///   in RAM the way constant-quality (QP) mode does, without padding still
///   scenes like CBR would.
/// * AMD: `-low-power yes` lets the GPU clock down between frames (gsr
///   recommends it together with `-fm content`).
/// * NVIDIA (GTX 10 series and newer): `-tune performance`, NVENC's fastest
///   preset.
///
/// Codecs the card can't encode (AV1 before RTX 40 / RX 7000, say) fall
/// back to HEVC, then H.264.
pub fn gsr_tuning(cfg: &Config, gsr: &GsrInfo, wayland: bool) -> Tuning {
    let vulkan = cfg.gsr_encoder == GsrEncoder::Vulkan;
    let name = |c: &str| if vulkan { format!("{c}_vulkan") } else { c.to_string() };
    let codec = [cfg.codec.gsr_name(), "hevc", "h264"].into_iter().map(name).find(|c| gsr.supports(c)).unwrap_or_else(|| name("h264"));

    let mut args: Vec<String> = Vec::new();
    let mut push = |k: &str, v: &str| args.extend([k.to_string(), v.to_string()]);
    match cfg.max_res.gsr() {
        Some(s) => push("-s", s),
        // gsr needs a size for the focused window.
        None if cfg.gsr_capture == "focused" => {
            let (w, h) = x11_screen_size().unwrap_or((1920, 1080));
            push("-s", &format!("{w}x{h}"));
        }
        None => {}
    }
    if cfg.resource_saver {
        let window = cfg.gsr_capture == "focused" || cfg.gsr_capture.chars().all(|c| c.is_ascii_digit() || c == 'x');
        let content = cfg.gsr_capture == "portal" || (!wayland && window);
        push("-fm", if content { "content" } else { "vfr" });
        if cfg.gsr_encoder != GsrEncoder::Cpu {
            // (gsr's CPU encoder only does QP.)
            push("-bm", "vbr");
            match gsr.gpu.as_ref().map(|g| g.family) {
                Some(f) if f.is_amd() => push("-low-power", "yes"),
                Some(f) if f.is_nvidia() => push("-tune", "performance"),
                _ => {}
            }
        }
    }
    Tuning { codec, args }
}

pub fn gsr_audio(cfg: &Config) -> Vec<(TrackKind, String)> {
    let enabled: Vec<_> = cfg.audio_tracks.iter().filter(|t| t.enabled).collect();
    let claimed: Vec<String> =
        enabled.iter().filter(|t| matches!(t.kind, TrackKind::Chat | TrackKind::Music)).flat_map(|t| t.apps.iter().cloned()).collect();
    let mut parts = vec![];
    for t in &enabled {
        let spec = match t.kind {
            TrackKind::Game => {
                if claimed.is_empty() {
                    "default_output".to_string()
                } else {
                    claimed.iter().map(|a| format!("app-inverse:{a}")).collect::<Vec<_>>().join("|")
                }
            }
            TrackKind::Mic => mic_source(&t.device),
            TrackKind::Chat | TrackKind::Music => {
                if t.apps.is_empty() {
                    continue;
                }
                t.apps.iter().map(|a| format!("app:{a}")).collect::<Vec<_>>().join("|")
            }
        };
        parts.push((t.kind, spec));
    }
    if cfg.merge_audio && parts.len() > 1 {
        vec![(TrackKind::Game, parts.into_iter().map(|(_, s)| s).collect::<Vec<_>>().join("|"))]
    } else {
        parts
    }
}

/// gsr wants `device:<name>` for a specific device (`default_input` and
/// already-prefixed values pass through).
fn mic_source(device: &str) -> String {
    match device {
        "" | "default_input" => "default_input".into(),
        d if d.contains(':') || d.starts_with("default_") => d.to_string(),
        d => format!("device:{d}"),
    }
}

pub fn pick_encoder(list: &[Encoder], key: &str, codec: crate::encoders::Codec) -> Option<Encoder> {
    if key != "auto"
        && let Some(e) = list.iter().find(|e| e.key() == key)
    {
        return Some(e.clone());
    }
    encoders::best_for(list, codec).cloned()
}

fn x11_screen_size() -> Option<(u32, u32)> {
    let out = crate::process::command("xrandr").arg("--current").output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let line = s.lines().next()?;
    let cur = line.split("current").nth(1)?;
    let mut it = cur.split(',').next()?.split('x').map(|p| p.trim().parse::<u32>().ok());
    Some((it.next()??, it.next()??))
}

pub fn list_media(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map_or_default(|rd| rd.flatten().map(|e| e.path()).filter(|p| crate::library::is_video(p)).collect())
}

fn stitch_ring(ring: &Path, out_dir: &Path, secs: u32) -> Result<PathBuf, String> {
    let mut segs: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(ring)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.extension().is_some_and(|x| x == "ts") {
                return None;
            }
            Some((e.metadata().ok()?.modified().ok()?, p))
        })
        .collect();
    segs.sort();
    if segs.is_empty() {
        return Err("The replay buffer is still empty.".into());
    }
    // Snapshot the newest segments (the live one included, so the last
    // second before the hotkey is kept). A segment ffmpeg has only just
    // opened is empty and would stop the concat, so skip those.
    let need = (secs as usize).div_ceil(2) + 1;
    // Own folder per save, so two quick saves can't trip over each other.
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let snap = ring.join(format!("snapshot-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&snap);
    std::fs::create_dir_all(&snap).map_err(|e| e.to_string())?;
    let mut take = vec![];
    for (i, (_, p)) in segs.iter().rev().enumerate() {
        if take.len() >= need {
            break;
        }
        let dst = snap.join(format!("{i:04}.ts"));
        let copied = std::fs::copy(p, &dst).is_ok();
        let has_video = copied && crate::media::probe(&dst).is_some_and(|m| m.duration > 0.2);
        if has_video {
            take.push(dst);
        }
    }
    take.reverse();
    if take.is_empty() {
        return Err("The replay buffer is still empty.".into());
    }
    let list = snap.join("concat.txt");
    let body: String = take.iter().map(|p| format!("file '{}'\n", p.display())).collect();
    std::fs::write(&list, body).map_err(|e| e.to_string())?;
    // Trim from the front so the clip is exactly the last `secs` seconds.
    let total: f64 = take.iter().filter_map(|p| crate::media::probe(p)).map(|p| p.duration).sum();
    let skip = (total - secs as f64).max(0.0);
    let name = chrono::Local::now().format("Replay_%Y-%m-%d_%H-%M-%S").to_string();
    let out = crate::library::claim_unique_path(out_dir, &name, "mp4").map_err(|e| e.to_string())?;
    let st = crate::process::command("ffmpeg")
        // Input-side seek lands on the keyframe at or before `skip`, so the
        // clip is never shorter than requested.
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-f", "concat", "-safe", "0"])
        .args(["-ss", &format!("{skip:.3}")])
        .arg("-i")
        .arg(&list)
        .args(["-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero", "-movflags", "+faststart"])
        .arg(&out)
        .status()
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&snap);
    if st.success() {
        Ok(out)
    } else {
        let _ = std::fs::remove_file(&out);
        Err("Could not stitch the replay buffer.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(family: crate::gpu::Family, codecs: &[&str]) -> GsrInfo {
        GsrInfo {
            video_codecs: codecs.iter().map(|c| c.to_string()).collect(),
            gpu: Some(crate::gpu::Gpu { family, vendor: 0, device: 0, sysfs: PathBuf::new() }),
            ..Default::default()
        }
    }

    fn args(t: &Tuning) -> String {
        t.args.join(" ")
    }

    #[test]
    fn rdna4_portal_gets_content_sync_vbr_and_low_power() {
        use crate::gpu::Family;
        let cfg = Config { gsr_capture: "portal".into(), ..Config::default() };
        let t = gsr_tuning(&cfg, &info(Family::Rdna4, &["h264", "hevc", "av1"]), true);
        assert_eq!(t.codec, "h264");
        assert_eq!(args(&t), "-fm content -bm vbr -low-power yes");

        // Monitor capture can't sync to content; a resolution cap is passed on.
        let cfg = Config { gsr_capture: "DP-1".into(), max_res: config::MaxRes::P1080, ..cfg };
        assert_eq!(args(&gsr_tuning(&cfg, &info(Family::Rdna4, &["h264"]), true)), "-s 1920x1080 -fm vfr -bm vbr -low-power yes");
    }

    #[test]
    fn nvidia_gets_performance_tune_and_codec_fallback() {
        use crate::gpu::Family;
        let cfg = Config { gsr_capture: "portal".into(), codec: crate::encoders::Codec::Av1, ..Config::default() };
        // A GTX 10 card has no AV1 encoder: HEVC is the next best.
        let t = gsr_tuning(&cfg, &info(Family::Pascal, &["h264", "hevc"]), true);
        assert_eq!(t.codec, "hevc");
        assert_eq!(args(&t), "-fm content -bm vbr -tune performance");
        // An RTX 40 card keeps AV1.
        assert_eq!(gsr_tuning(&cfg, &info(Family::Ada, &["h264", "hevc", "av1"]), true).codec, "av1");
    }

    #[test]
    fn saver_off_and_cpu_encoding_add_nothing_gsr_cant_use() {
        use crate::gpu::Family;
        let off = Config { gsr_capture: "portal".into(), resource_saver: false, ..Config::default() };
        assert!(gsr_tuning(&off, &info(Family::Rdna4, &["h264"]), true).args.is_empty());
        let cpu = Config { gsr_capture: "portal".into(), gsr_encoder: GsrEncoder::Cpu, ..Config::default() };
        assert_eq!(args(&gsr_tuning(&cpu, &info(Family::Rdna4, &["h264"]), true)), "-fm content");
    }

    #[test]
    fn stitch_last_n_seconds() {
        let dir = std::env::temp_dir().join(format!("mimiclip-ring-test-{}", std::process::id()));
        let ring = dir.join("ring");
        let out = dir.join("out");
        std::fs::create_dir_all(&ring).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        // 20 s of video as a wrapping 2 s segment ring, like the live recorder.
        let st = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=20"])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-g", "60", "-force_key_frames", "expr:gte(t,n_forced*2)"])
            .args(["-f", "segment", "-segment_time", "2", "-segment_wrap", "8", "-reset_timestamps", "1", "-segment_format", "mpegts"])
            .arg(ring.join("seg%04d.ts"))
            .status()
            .unwrap();
        assert!(st.success());
        // Two saves at once (hotkey pressed twice) both work.
        let (r2, o2) = (ring.clone(), out.clone());
        let other = std::thread::spawn(move || super::stitch_ring(&r2, &o2, 10));
        let clip = super::stitch_ring(&ring, &out, 10).expect("stitch");
        let clip2 = other.join().unwrap().expect("second stitch");
        assert_ne!(clip, clip2);
        for c in [&clip, &clip2] {
            let p = crate::media::probe(c).unwrap();
            println!("stitched {:.2}s", p.duration);
            assert!(p.duration >= 9.9 && p.duration <= 12.1, "got {}", p.duration);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
