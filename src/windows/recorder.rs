//! Windows Graphics Capture or GDI feeds FFmpeg. The screen never leaves the
//! local machine. WASAPI stereo pairs are passed on stdin and MP4 on stdout.
#[path = "ring.rs"]
mod ring;
use crate::{
    config::{AudioTrack, Config, TrackKind},
    encoders::{self, Encoder, RateControl},
};
use eframe::egui::Context;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Instant,
};
use windows_sys::Win32::System::JobObjects::*;

pub enum RecEvent {
    Saved(PathBuf, String, Vec<TrackKind>),
    Error(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum RecState {
    Idle,
    Running { since: Instant },
    Failed(String),
}

static DEBUG: AtomicBool = AtomicBool::new(false);
pub fn set_debug(on: bool) {
    DEBUG.store(on, Ordering::Relaxed);
}
pub fn debug() -> bool {
    DEBUG.load(Ordering::Relaxed) || std::env::var_os("MIMICLIP_DEBUG").is_some()
}

#[derive(Default, Clone)]
struct Log(Arc<Mutex<VecDeque<String>>>);
impl Log {
    fn push(&self, msg: String) {
        if debug() {
            eprintln!("[recorder] {msg}");
        }
        let mut l = self.0.lock().unwrap();
        if l.len() >= 60 {
            l.pop_front();
        }
        l.push_back(msg);
    }
}

struct Session {
    child: Child,
    _job: OwnedHandle,
    reader: thread::JoinHandle<()>,
    saves: Sender<(String, Vec<TrackKind>)>,
    // Retry once through the original conversion path on drivers that cannot
    // share D3D11 textures with AMF. Never restart a live buffer silently.
    fallback: Option<(Config, Encoder)>,
    received_fragment: Arc<AtomicBool>,
}

pub struct Recorder {
    session: Option<Session>,
    pub state: RecState,
    pub tracks: Vec<TrackKind>,
    pub rx: Receiver<RecEvent>,
    tx: Sender<RecEvent>,
    ctx: Context,
    log: Log,
    pending: Arc<AtomicUsize>,
}

// A crash or forced app exit must also terminate the screen recorder.
fn guard(child: &Child) -> std::io::Result<OwnedHandle> {
    unsafe {
        let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if h.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(h);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of_val(&limits) as u32,
        ) == 0
            || AssignProcessToJobObject(h, child.as_raw_handle()) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(job)
    }
}

fn pair_filters(index: usize, count: usize, merge: bool) -> (String, Vec<String>) {
    let mut filters = Vec::new();
    let mut labels = Vec::new();
    for i in 0..count {
        filters.push(format!("[{index}:a]pan=stereo|c0=c{}|c1=c{}[a{i}]", 2 * i, 2 * i + 1));
        labels.push(format!("[a{i}]"));
    }
    if merge && count > 1 {
        filters.push(format!("{}amix=inputs={count}:normalize=0[mix]", labels.join("")));
        labels = vec!["[mix]".into()];
    }
    (filters.join(";"), labels)
}

fn output(cmd: &mut Command, mut graph: String, idx: usize, count: usize, merge: bool, enc: &encoders::EncoderArgs, fps: u32) {
    let (filters, labels) = pair_filters(idx, count, merge);
    if count > 0 {
        graph.push(';');
        graph.push_str(&filters);
    }
    cmd.args(["-filter_complex", &graph, "-map", "[video]"]);
    for name in labels {
        cmd.args(["-map", &name]);
    }
    if count > 0 {
        cmd.args(["-c:a", "aac", "-b:a", "160k"]);
    }
    // One-second keyframes keep saves responsive. Export uses the longer GOP.
    let mut codec = enc.codec.clone();
    if let Some(pair) = codec.windows(2).position(|v| v[0] == "-g") {
        codec[pair + 1] = fps.to_string();
    }
    cmd.args(codec);
    cmd.args([
        "-force_key_frames",
        "expr:gte(t,n_forced)",
        "-fps_mode",
        "cfr",
        "-r",
        &fps.to_string(),
        "-video_track_timescale",
        "90000",
        "-movflags",
        "+frag_keyframe+empty_moov+default_base_moof",
        "-flush_packets",
        "1",
        "-f",
        "mp4",
        "pipe:1",
    ]);
}

// Windows Graphics Capture produces full-range BGRA surfaces. Explicitly
// convert to video-range HD YUV and replace the RGB metadata inherited
// from those surfaces, so players decode the range and matrix correctly.
const AMF_CONVERT: &str = concat!(
    "vpp_amf=format=nv12:color_profile=bt709:in_color_range=full:out_color_range=studio,",
    "setparams=range=limited:colorspace=bt709:color_primaries=bt709:color_trc=bt709"
);

fn record_command(cfg: &Config, enc: &Encoder, count: usize, allow_gpu: bool) -> Result<(Command, bool), String> {
    let monitors = crate::desktop::monitors();
    let m = if cfg.monitor.is_empty() { monitors.first() } else { monitors.iter().find(|m| m.name == cfg.monitor) }
        .ok_or("Display unavailable. Select a connected monitor in Settings.")?;
    Ok(command_for_display(cfg, enc, count, allow_gpu, m))
}

fn command_for_display(cfg: &Config, enc: &Encoder, count: usize, allow_gpu: bool, m: &crate::desktop::Monitor) -> (Command, bool) {
    let fps = cfg.fps.clamp(1, 240);
    let kbps = (m.width as f64 * m.height as f64 * fps as f64 * cfg.quality.bpp() * enc.codec.efficiency() / 1000.) as u32;
    let mut args = encoders::encoder_args(enc, RateControl::Bitrate { kbps, two_pass_ok: false }, fps);
    let amf = enc.api == encoders::Api::Amf;
    let gpu = allow_gpu && amf && !cfg.compatibility_capture && m.width.is_multiple_of(2) && m.height.is_multiple_of(2);
    if amf
        && cfg.amf_balanced
        && let Some(i) = args.codec.iter().position(|s| s == "-quality")
    {
        args.codec[i + 1] = "balanced".into();
    }
    if enc.name == "libx264" || enc.name == "libx265" {
        for a in &mut args.codec {
            if a == "fast" {
                *a = "ultrafast".into();
            }
        }
        args.codec.extend(["-tune".into(), "zerolatency".into()]);
    }
    let mut cmd = crate::process::command("ffmpeg");
    cmd.args(["-hide_banner", "-v", "error", "-nostdin"]).args(&args.global);
    let cursor = u8::from(cfg.show_cursor);
    let (idx, source) = if cfg.compatibility_capture {
        cmd.args([
            "-f",
            "gdigrab",
            "-framerate",
            &fps.to_string(),
            "-draw_mouse",
            &cursor.to_string(),
            "-offset_x",
            &m.x.to_string(),
            "-offset_y",
            &m.y.to_string(),
            "-video_size",
            &format!("{}x{}", m.width, m.height),
            "-i",
            "desktop",
        ]);
        (1, "[0:v]".to_string())
    } else {
        (0, format!("gfxcapture=hmonitor={}:capture_cursor={cursor}:max_framerate={fps},", m.handle))
    };
    if count > 0 {
        cmd.args([
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-f",
            "f32le",
            "-ar",
            "48000",
            "-ac",
            &(count * 2).to_string(),
            "-i",
            "pipe:0",
        ]);
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let timing = format!("setpts=PTS-STARTPTS,fps={fps}");
    let graph = if gpu {
        format!("{source}{timing},{AMF_CONVERT}[video]")
    } else {
        let download = if cfg.compatibility_capture { "" } else { "hwdownload,format=bgra," };
        format!("{source}{download}{timing},crop=trunc(iw/2)*2:trunc(ih/2)*2,{}[video]", args.filter_tail)
    };
    output(&mut cmd, graph, idx, count, cfg.merge_audio, &args, fps);
    (cmd, gpu)
}

impl Recorder {
    pub fn new(ctx: Context) -> Self {
        let (tx, rx) = channel();
        Self { session: None, state: RecState::Idle, tracks: vec![], rx, tx, ctx, log: Log::default(), pending: Default::default() }
    }
    pub fn start(&mut self, cfg: &Config, list: &[Encoder]) {
        self.stop();
        self.log = Log::default();
        let Some(enc) = pick_encoder(list, &cfg.ffmpeg_encoder, cfg.codec) else {
            self.state = RecState::Failed("No encoder available for this codec.".into());
            return;
        };
        self.begin(cfg, &enc, true);
    }
    fn begin(&mut self, cfg: &Config, enc: &Encoder, allow_gpu: bool) {
        match self.launch(cfg, enc, allow_gpu) {
            Ok(session) => {
                self.session = Some(session);
                self.state = RecState::Running { since: Instant::now() };
            }
            Err(e) => self.state = RecState::Failed(e),
        }
    }
    fn launch(&mut self, cfg: &Config, enc: &Encoder, allow_gpu: bool) -> Result<Session, String> {
        let tracks: Vec<AudioTrack> = cfg.audio_tracks.iter().filter(|t| t.enabled).take(4).cloned().collect();
        self.tracks = if cfg.merge_audio && tracks.len() > 1 { vec![TrackKind::Game] } else { tracks.iter().map(|t| t.kind).collect() };
        let (mut cmd, gpu) = record_command(cfg, enc, tracks.len(), allow_gpu)?;
        let fallback = gpu.then(|| (cfg.clone(), enc.clone()));
        let received_fragment = Arc::new(AtomicBool::new(false));
        let ready = received_fragment.clone();
        let dir = cfg.clips_dir.join(".replays");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let disk = (!cfg.replay_in_ram).then(|| crate::config::cache_dir().join("ring"));
        if let Some(d) = &disk {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let mut ring = ring::Ring::new(cfg.replay_seconds.clamp(1, 600), disk);
        if debug() {
            self.log.push(format!("{cmd:?}"));
        }
        let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Could not start FFmpeg: {e}"))?;
        let job = guard(&child).map_err(|e| {
            let _ = child.kill();
            let _ = child.wait();
            format!("Cannot manage recording process: {e}")
        })?;
        let err = child.stderr.take().unwrap();
        let log = self.log.clone();
        thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                log.push(line);
            }
        });
        if let Some(pipe) = child.stdin.take() {
            let log = self.log.clone();
            thread::spawn(move || {
                if let Err(e) = crate::audio::capture(pipe, tracks, |s| log.push(s)) {
                    log.push(format!("Audio error: {e}"));
                }
            });
        }
        let mut input = BufReader::new(child.stdout.take().unwrap());
        let (saves, requests) = channel();
        let (tx, ctx, pending, log) = (self.tx.clone(), self.ctx.clone(), self.pending.clone(), self.log.clone());
        let reader = thread::spawn(move || {
            let mut writers: Vec<thread::JoinHandle<()>> = vec![];
            loop {
                let read = ring.read_fragment(&mut input);
                if read.is_ok() {
                    ready.store(true, Ordering::Release);
                }
                writers.retain(|h| !h.is_finished());
                for (game, tracks) in requests.try_iter() {
                    let (snap, dir, tx, ctx, pending) = (ring.snapshot(), dir.clone(), tx.clone(), ctx.clone(), pending.clone());
                    writers.push(thread::spawn(move || {
                        let result =
                            snap.ok_or_else(|| std::io::Error::other("The replay buffer is still empty.")).and_then(|s| s.save(&dir));
                        let _ = tx.send(match result {
                            Ok(path) => RecEvent::Saved(path, game, tracks),
                            Err(e) => RecEvent::Error(e.to_string()),
                        });
                        pending.fetch_sub(1, Ordering::Relaxed);
                        ctx.request_repaint();
                    }));
                }
                if let Err(e) = read {
                    if e.kind() != std::io::ErrorKind::UnexpectedEof {
                        log.push(format!("Replay buffer: {e}"));
                    }
                    break;
                }
            }
            for h in writers {
                let _ = h.join();
            }
            ctx.request_repaint();
        });
        Ok(Session { child, _job: job, reader, saves, fallback, received_fragment })
    }
    pub fn is_running(&self) -> bool {
        self.session.is_some()
    }
    pub fn save_pending(&self) -> bool {
        self.pending.load(Ordering::Relaxed) > 0
    }
    pub fn log_tail(&self) -> Vec<String> {
        self.log.0.lock().unwrap().iter().cloned().collect()
    }
    pub fn save(&mut self) -> bool {
        let Some(s) = &self.session else { return false };
        self.pending.fetch_add(1, Ordering::Relaxed);
        if s.saves.send((crate::game::detect(), self.tracks.clone())).is_err() {
            self.pending.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        true
    }
    pub fn stop_and_wait(&mut self) {
        self.stop();
    }
    pub fn stop(&mut self) {
        if let Some(mut s) = self.session.take() {
            let _ = s.child.kill();
            let _ = s.child.wait();
            let _ = s.reader.join();
        }
        self.state = RecState::Idle;
    }
    pub fn poll(&mut self) {
        if let Some(s) = &mut self.session
            && (s.reader.is_finished() || matches!(s.child.try_wait(), Ok(Some(_))))
        {
            let retry = s.fallback.take();
            let ready = s.received_fragment.clone();
            self.stop();
            if let Some((cfg, enc)) = retry
                && !ready.load(Ordering::Acquire)
            {
                self.log.push("AMF GPU conversion unavailable. Retrying with CPU conversion and hardware encoding.".into());
                self.begin(&cfg, &enc, false);
                return;
            }
            let tail = self.log_tail().into_iter().rev().take(6).rev().collect::<Vec<_>>().join("\n");
            self.state = RecState::Failed(format!("{tail}\nCheck the encoder and try compatibility mode."));
        }
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn pick_encoder(list: &[Encoder], key: &str, codec: encoders::Codec) -> Option<Encoder> {
    list.iter().find(|e| e.key() == key && e.codec == codec).or_else(|| encoders::best_for(list, codec)).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_rolls_and_preserves_audio() {
        let dir = tempfile::tempdir().unwrap();
        let enc = Encoder { name: "libx264".into(), api: encoders::Api::Software, codec: encoders::Codec::H264, device: None };
        let args = encoders::encoder_args(&enc, RateControl::Bitrate { kbps: 600, two_pass_ok: false }, 24);
        for (count, merge, expected) in [(0, false, 0), (4, false, 4), (2, true, 1)] {
            let mut cmd = crate::process::command("ffmpeg");
            cmd.args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=352x240:rate=24:duration=8"]);
            if count > 0 {
                cmd.args(["-f", "lavfi", "-i", if count == 4 { "anullsrc=r=48000:cl=7.1:d=8" } else { "anullsrc=r=48000:cl=quad:d=8" }]);
            }
            output(&mut cmd, "[0:v]format=yuv420p[video]".into(), 1, count, merge, &args, 24);
            let generated = cmd.output().unwrap();
            assert!(generated.status.success(), "{}", String::from_utf8_lossy(&generated.stderr));
            for disk in [true, false] {
                let mut ring = ring::Ring::new(3, disk.then(|| dir.path().to_owned()));
                let mut data = generated.stdout.as_slice();
                for _ in 0..8 {
                    ring.read_fragment(&mut data).unwrap();
                }
                let snap = ring.snapshot().unwrap();
                drop(ring);
                let clip = snap.save(dir.path()).unwrap();
                let other = snap.save(dir.path()).unwrap();
                assert_ne!(clip, other);
                let pr = crate::media::probe(&clip).unwrap();
                println!("{} tracks, disk={disk}, {}s", pr.audio_streams, pr.duration);
                assert_eq!(pr.audio_streams, expected);
                assert!((2.9..=4.1).contains(&pr.duration));
                assert!(crate::media::frame_at(&clip, 1.0, 160, pr.width, pr.height).is_some());
            }
        }
    }

    #[test]
    fn amf_recording_keeps_bitrate_and_exports_independent() {
        let cfg = Config::default();
        let enc = Encoder { name: "h264_amf".into(), api: encoders::Api::Amf, codec: encoders::Codec::H264, device: None };
        let monitor = crate::desktop::Monitor { name: String::new(), handle: 1, x: 0, y: 0, width: 2560, height: 1440 };
        let make = |cfg: &Config, allow_gpu| {
            let (cmd, gpu) = command_for_display(cfg, &enc, 4, allow_gpu, &monitor);
            let args: Vec<_> = cmd.get_args().map(|v| v.to_string_lossy().into_owned()).collect();
            let opt = |key: &str| args.windows(2).find(|w| w[0] == key).unwrap()[1].clone();
            assert_eq!(opt("-b:v"), "26542k");
            assert_eq!(opt("-r"), "60");
            assert_eq!(opt("-g"), "60");
            assert_eq!(opt("-quality"), if cfg.amf_balanced { "balanced" } else { "quality" });
            let graph = opt("-filter_complex");
            assert!(graph.contains("[a3]"));
            assert_eq!(gpu, allow_gpu && !cfg.compatibility_capture);
            assert_eq!(graph.contains("vpp_amf="), gpu);
            assert_eq!(graph.contains("hwdownload"), !gpu && !cfg.compatibility_capture);
            if gpu {
                assert!(graph.contains("colorspace=bt709"));
            }
        };
        make(&cfg, true);
        make(&cfg, false);
        make(&Config { amf_balanced: false, ..cfg.clone() }, true);
        make(&Config { compatibility_capture: true, ..cfg }, true);
        let export = encoders::encoder_args(&enc, RateControl::Bitrate { kbps: 26542, two_pass_ok: false }, 60);
        assert!(export.codec.windows(2).any(|w| w == ["-quality", "quality"]));
    }

    // Explicit opt-in only. Discard live display frames in memory, use
    // synthetic silent PCM instead of opening a microphone or speakers.
    #[test]
    #[ignore = "requires a logged-in Windows desktop and captures the display in RAM"]
    fn windows_capture_smoke() {
        use std::io::Write;
        use std::time::Duration;
        let list = encoders::detect_cached();
        let enc = encoders::best_for(&list, encoders::Codec::H264).unwrap();
        for (gdi, count) in [(false, 4), (true, 4), (false, 0)] {
            let cfg = Config { compatibility_capture: gdi, fps: 60, ..Default::default() };
            let (mut cmd, gpu) = record_command(&cfg, enc, count, true).unwrap();
            if enc.api == encoders::Api::Amf {
                assert_eq!(gpu, !gdi);
            }
            println!("{cmd:?}");
            let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
            let _guard = guard(&child).unwrap();
            if let Some(mut pipe) = child.stdin.take() {
                thread::spawn(move || {
                    while pipe.write_all(&[0; 480 * 8 * 4]).is_ok() {
                        thread::sleep(Duration::from_millis(10));
                    }
                });
            }
            let mut input = BufReader::new(child.stdout.take().unwrap());
            let (tx, rx) = channel();
            thread::spawn(move || {
                let mut buf = ring::Ring::new(2, None);
                for _ in 0..2 {
                    if let Err(e) = buf.read_fragment(&mut input) {
                        let _ = tx.send(Err(e));
                        return;
                    }
                }
                let _ = tx.send(Ok(()));
            });
            let result = rx.recv_timeout(Duration::from_secs(12));
            let _ = child.kill();
            let out = child.wait_with_output().unwrap();
            assert!(matches!(result, Ok(Ok(()))), "gdi={gdi} {result:?} {}", String::from_utf8_lossy(&out.stderr));
        }
    }
}
