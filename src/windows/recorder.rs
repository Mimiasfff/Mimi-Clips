#[path = "ring.rs"]
mod ring;
#[path = "tape.rs"]
mod tape;
use crate::diagnostics as diag;
use crate::{
    config::{AudioTrack, Config, HdrMode, TrackKind},
    encoders::{self, Api, Encoder, RateControl},
    moments::Cause,
};
use eframe::egui::Context;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader},
    os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Instant,
};
use windows_sys::Win32::System::JobObjects::*;

pub struct SaveRequest {
    pub game: String,
    pub tracks: Vec<TrackKind>,
    pub seconds: u32,
    pub marks: Vec<f64>,
    pub started: Option<f64>,
    pub cause: Cause,
}
enum Order {
    Save(SaveRequest),
    Keep(u32),
    Record { include: u32, split: u32 },
    Finish,
}

pub struct Recorded {
    pub path: PathBuf,
    pub started: Option<f64>,
    pub seconds: f64,
    pub tracks: Vec<TrackKind>,
    pub more: bool,
}

fn seconds_of(path: &std::path::Path) -> f64 {
    crate::media::probe(path).map_or(0.0, |p| p.duration)
}

pub enum RecEvent {
    Recorded(Recorded),
    SessionError(String),
    Saved(PathBuf, SaveRequest),
    Error(String),
    Notice { title: String, body: String },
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Hdr(u32),
    Gpu,
    Cpu,
}

struct Session {
    child: Child,
    _job: OwnedHandle,
    reader: thread::JoinHandle<()>,
    orders: Sender<Order>,
    path: String,
    retry: Option<(Config, VecDeque<(Encoder, Route)>)>,
    route: Route,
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
    recording: Arc<AtomicBool>,
    recorded: Arc<AtomicU64>,
    started_white: Option<u32>,
}

fn cpu_ticks(child: &OwnedHandle) -> Option<u64> {
    use windows_sys::Win32::{
        Foundation::{FILETIME, HANDLE},
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    fn ticks(handle: HANDLE) -> Option<u64> {
        let (mut start, mut end, mut kernel, mut user) =
            (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user) } == 0 {
            return None;
        }
        let count = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        Some(count(kernel) + count(user))
    }
    Some(ticks(unsafe { GetCurrentProcess() })? + ticks(child.as_raw_handle())?)
}

pub(crate) fn guard(child: &Child) -> std::io::Result<OwnedHandle> {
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

const AMF_CONVERT: &str = concat!(
    "vpp_amf=format=nv12:color_profile=bt709:in_color_range=full:out_color_range=studio,",
    "setparams=range=limited:colorspace=bt709:color_primaries=bt709:color_trc=bt709"
);

const NVENC_DIRECT: &str = "setparams=range=limited:colorspace=bt709:color_primaries=bt709:color_trc=bt709";
const QSV_CONVERT: &str = concat!(
    "hwmap=derive_device=qsv,format=qsv,",
    "vpp_qsv=format=nv12:out_range=limited:out_color_matrix=bt709,",
    "setparams=range=limited:colorspace=bt709:color_primaries=bt709:color_trc=bt709"
);

fn gpu_filter(api: Api) -> Option<&'static str> {
    match api {
        Api::Amf => Some(AMF_CONVERT),
        Api::Nvenc => Some(NVENC_DIRECT),
        Api::Qsv => Some(QSV_CONVERT),
        _ => None,
    }
}

fn candidates(cfg: &Config, list: &[Encoder], white: Option<u32>) -> VecDeque<(Encoder, Route)> {
    let mut encoders: Vec<_> = list.iter().filter(|e| e.codec == cfg.codec).collect();
    if let Some(chosen) = encoders.iter().find(|e| e.key() == cfg.ffmpeg_encoder).copied() {
        encoders = vec![chosen];
    } else {
        encoders.sort_by_key(|e| e.api.rank());
    }
    let mut queue = VecDeque::new();
    for e in encoders {
        if let Some(nits) = white {
            queue.push_back((e.clone(), Route::Hdr(nits)));
        }
        if !cfg.compatibility_capture && gpu_filter(e.api).is_some() {
            queue.push_back((e.clone(), Route::Gpu));
        }
        queue.push_back((e.clone(), Route::Cpu));
    }
    queue
}

fn recording_preset(cfg: &Config, enc: &Encoder, args: &mut encoders::EncoderArgs) {
    let change = |args: &mut Vec<String>, flag: &str, value: &str| {
        if let Some(i) = args.iter().position(|s| s == flag) {
            args[i + 1] = value.into();
        }
    };
    match enc.api {
        Api::Amf if cfg.amf_balanced => change(&mut args.codec, "-quality", "balanced"),
        Api::Nvenc => {
            if cfg.nvenc_balanced {
                change(&mut args.codec, "-preset", "p4");
                change(&mut args.codec, "-multipass", "disabled");
                args.codec.extend(["-rc-lookahead".into(), "0".into()]);
            }
            args.codec.extend(["-forced-idr".into(), "1".into()]);
        }
        Api::Qsv => {
            if cfg.qsv_balanced {
                change(&mut args.codec, "-preset", "fast");
            }
            args.codec.extend(["-forced_idr".into(), "1".into()]);
        }
        _ => {}
    }
}

fn screen(cfg: &Config) -> Option<crate::desktop::Monitor> {
    crate::desktop::monitors().into_iter().find(|m| cfg.monitor.is_empty() || m.name == cfg.monitor)
}

pub fn hdr_white(cfg: &Config) -> Option<u32> {
    if cfg.hdr.mode == HdrMode::Off || cfg.compatibility_capture {
        return None;
    }
    crate::desktop::hdr_white(&screen(cfg)?.name)
}

fn record_command(cfg: &Config, enc: &Encoder, count: usize, route: Route) -> Result<(Command, Route), String> {
    let m = screen(cfg).ok_or("Display unavailable. Select a connected monitor in Settings.")?;
    diag::info(
        "Capture",
        format!(
            "{} x {} | {} fps | {} | cursor={} | {:?}",
            m.width,
            m.height,
            cfg.fps,
            if cfg.compatibility_capture { "GDI" } else { "Windows Graphics Capture" },
            cfg.show_cursor,
            cfg.quality
        ),
    );
    Ok(command_for_display(cfg, enc, count, route, &m))
}

fn command_for_display(cfg: &Config, enc: &Encoder, count: usize, route: Route, m: &crate::desktop::Monitor) -> (Command, Route) {
    let fps = cfg.fps.clamp(1, 240);
    let kbps = (m.width as f64 * m.height as f64 * fps as f64 * cfg.quality.bpp() * enc.codec.efficiency() / 1000.) as u32;
    let mut args = encoders::encoder_args(enc, RateControl::Bitrate { kbps, two_pass_ok: false }, fps);
    let filter = gpu_filter(enc.api)
        .filter(|_| route == Route::Gpu && !cfg.compatibility_capture && m.width.is_multiple_of(2) && m.height.is_multiple_of(2));
    recording_preset(cfg, enc, &mut args);
    let preset = args.codec.windows(2).find(|p| matches!(p[0].as_str(), "-preset" | "-quality")).map_or("default", |p| p[1].as_str());
    diag::detail("Encoder", format!("{} | target {kbps} kbps | preset {preset}", enc.label()));
    if enc.name == "libx264" || enc.name == "libx265" {
        for a in &mut args.codec {
            if a == "fast" {
                *a = "ultrafast".into();
            }
        }
        args.codec.extend(["-tune".into(), "zerolatency".into()]);
    }
    let keep = cfg.hdr.mode == HdrMode::Keep && enc.codec != encoders::Codec::H264;
    if keep && matches!(route, Route::Hdr(_)) {
        encoders::keep_hdr(enc, &mut args);
    }
    let mut cmd = enc.command();
    cmd.args(["-hide_banner", "-v", "error", "-nostdin"]).args(&args.global);
    if matches!(route, Route::Hdr(_)) && args.global.is_empty() {
        cmd.args(crate::hdr::VULKAN);
    }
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
    } else if let Route::Hdr(_) = route {
        let grab = format!(
            "gfxcapture=hmonitor={}:capture_cursor={cursor}:max_framerate={fps}:output_fmt=16bit,hwdownload,format=rgbaf16le",
            m.handle
        );
        cmd.args(["-f", "lavfi", "-i", &grab]);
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
    let even = "crop=trunc(iw/2)*2:trunc(ih/2)*2";
    let graph = if let Route::Hdr(nits) = route {
        let light = if keep { crate::hdr::live_to_hdr10() } else { crate::hdr::live_to_normal(nits, "nv12") };
        cmd.args(["-metadata", &format!("comment={}", crate::hdr::tag(nits))]);
        format!("{source}{timing},{even},{light},{}[video]", args.filter_tail)
    } else if let Some(convert) = filter {
        format!("{source}{timing},{convert}[video]")
    } else {
        let download = if cfg.compatibility_capture { "" } else { "hwdownload,format=bgra," };
        format!("{source}{download}{timing},{even},{}[video]", args.filter_tail)
    };
    output(&mut cmd, graph, idx, count, cfg.merge_audio, &args, fps);
    let used = match route {
        Route::Gpu if filter.is_none() => Route::Cpu,
        other => other,
    };
    (cmd, used)
}

impl Recorder {
    pub fn new(ctx: Context) -> Self {
        let (tx, rx) = channel();
        Self {
            session: None,
            state: RecState::Idle,
            tracks: vec![],
            rx,
            tx,
            ctx,
            log: Log::default(),
            pending: Default::default(),
            recording: Default::default(),
            recorded: Default::default(),
            started_white: None,
        }
    }
    pub fn start(&mut self, cfg: &Config, list: &[Encoder]) {
        self.stop();
        self.log = Log::default();
        let white = hdr_white(cfg);
        self.started_white = white;
        let plan = candidates(cfg, list, white);
        diag::info(
            "Recorder",
            format!(
                "Starting {:?} | {} s | {} | {} paths | auto={}",
                cfg.codec,
                cfg.replay_seconds,
                if cfg.replay_in_ram { "RAM" } else { "disk" },
                plan.len(),
                cfg.ffmpeg_encoder == "auto"
            ),
        );
        self.begin(cfg, plan);
    }
    pub fn hdr_changed(&self, cfg: &Config) -> bool {
        self.session.is_some() && hdr_white(cfg).is_some() != self.started_white.is_some()
    }
    pub fn active_path(&self) -> Option<&str> {
        self.session.as_ref().map(|s| s.path.as_str())
    }
    fn begin(&mut self, cfg: &Config, mut queue: VecDeque<(Encoder, Route)>) {
        let Some((enc, route)) = queue.pop_front() else {
            diag::error("Recorder", "No compatible encoder for selected codec");
            self.state = RecState::Failed("No encoder available for this codec.".into());
            return;
        };
        match self.launch(cfg, &enc, route, queue) {
            Ok(session) => {
                diag::info("Recorder", format!("Started FFmpeg | {}", session.path));
                self.log.push(format!("Recording with {}", session.path));
                self.session = Some(session);
                self.state = RecState::Running { since: Instant::now() };
            }
            Err(e) => {
                diag::error("Recorder", format!("Start failed | {}", diag::failure(&e)));
                self.state = RecState::Failed(e);
            }
        }
    }
    fn launch(&mut self, cfg: &Config, enc: &Encoder, wanted: Route, mut queue: VecDeque<(Encoder, Route)>) -> Result<Session, String> {
        let tracks: Vec<AudioTrack> = cfg.audio_tracks.iter().filter(|t| t.enabled).take(4).cloned().collect();
        self.tracks = if cfg.merge_audio && tracks.len() > 1 { vec![TrackKind::Game] } else { tracks.iter().map(|t| t.kind).collect() };
        diag::detail("Audio", format!("Enabled {:?} | merge={}", tracks.iter().map(|t| t.kind).collect::<Vec<_>>(), cfg.merge_audio));
        let (mut cmd, route) = record_command(cfg, enc, tracks.len(), wanted)?;
        if wanted == Route::Gpu && route == Route::Cpu {
            queue.pop_front();
        }
        let path = format!(
            "{} · {}",
            enc.label(),
            match route {
                Route::Hdr(_) if cfg.hdr.mode == HdrMode::Keep && enc.codec != encoders::Codec::H264 => "HDR",
                Route::Hdr(_) => "HDR to normal",
                Route::Gpu => "Direct3D 11",
                Route::Cpu if cfg.compatibility_capture => "GDI",
                Route::Cpu => "CPU conversion",
            }
        );
        let retry = (!queue.is_empty()).then(|| (cfg.clone(), queue));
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
            let mut last = None;
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let reason = diag::failure(&line);
                if last != Some(reason) {
                    diag::error("FFmpeg", reason);
                    last = Some(reason);
                }
                log.push(line);
            }
        });
        if let Some(pipe) = child.stdin.take() {
            let (log, tx, ctx) = (self.log.clone(), self.tx.clone(), self.ctx.clone());
            thread::spawn(move || {
                let notice = |title, body| {
                    let _ = tx.send(RecEvent::Notice { title, body });
                    ctx.request_repaint();
                };
                if let Err(e) = crate::audio::capture(
                    pipe,
                    &tracks,
                    |s| {
                        let reason = if s.starts_with("Mic unavailable") {
                            "Microphone unavailable"
                        } else if s.starts_with("Cannot isolate") {
                            "Session isolation unavailable, using desktop audio"
                        } else if s.starts_with("Desktop audio") {
                            "Desktop audio unavailable"
                        } else if s.contains("device unavailable") {
                            "Picked audio device unavailable"
                        } else if s.starts_with("Sound missing") {
                            "App sound taken before it could be recorded"
                        } else {
                            "Audio device lost"
                        };
                        diag::warn("Audio", reason);
                        log.push(s);
                    },
                    notice,
                ) {
                    diag::error("Audio", format!("WASAPI capture stopped | {}", diag::failure(&e.to_string())));
                    log.push(format!("Audio error: {e}"));
                }
            });
        }
        let mut input = BufReader::new(child.stdout.take().unwrap());
        let (orders, requests) = channel::<Order>();
        let (recording, recorded) = (self.recording.clone(), self.recorded.clone());
        let tracks = self.tracks.clone();
        let (tx, ctx, pending, log) = (self.tx.clone(), self.ctx.clone(), self.pending.clone(), self.log.clone());
        let process = child.as_handle().try_clone_to_owned().ok();
        let reader = thread::spawn(move || {
            let start = Instant::now();
            let mut sample = start;
            let mut last = start;
            let mut ticks = process.as_ref().and_then(cpu_ticks);
            let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;
            let mut received = 0u64;
            let mut writers: Vec<thread::JoinHandle<()>> = vec![];
            let mut clock = ring::Clock::default();
            let mut session: Option<(tape::Tape, u32)> = None;
            let hand_over = |tape: tape::Tape, started: Option<f64>, more: bool| {
                let (tx, ctx, tracks) = (tx.clone(), ctx.clone(), tracks.clone());
                thread::spawn(move || {
                    let result = tape.finish();
                    diag::info("Session", format!("Recording closed | success={}", result.is_ok()));
                    let _ = tx.send(match result {
                        Ok(path) => RecEvent::Recorded(Recorded { seconds: seconds_of(&path), path, started, tracks, more }),
                        Err(e) => RecEvent::SessionError(e.to_string()),
                    });
                    ctx.request_repaint();
                })
            };
            loop {
                let read = ring.read_fragment(&mut input);
                if read.is_ok() {
                    if let Some(at) = ring.newest_start() {
                        clock.arrived(at, crate::webcam::now());
                    }
                    ready.store(true, Ordering::Release);
                    received += 1;
                    if received == 1 {
                        diag::info("Replay", format!("First fragment after {} ms", start.elapsed().as_millis()));
                    } else if last.elapsed().as_secs() >= 3 {
                        diag::warn("Replay", format!("Fragment gap {} ms", last.elapsed().as_millis()));
                    }
                    last = Instant::now();
                    if let (Some((tape, split)), Some(fragment), Some(at)) = (session.take(), ring.newest(), ring.newest_start()) {
                        let full = split > 0 && at - tape.first >= f64::from(split) * 60.0;
                        let started = clock.real(tape.first);
                        if full && let Some(begin) = ring.snapshot(1) {
                            writers.push(hand_over(tape, started, true));
                            match tape::Tape::start(&dir, begin, recorded.clone()) {
                                Ok(next) => session = Some((next, split)),
                                Err(e) => {
                                    let _ = tx.send(RecEvent::SessionError(format!("Cannot go on recording: {e}")));
                                }
                            }
                        } else if tape.push(fragment) {
                            session = Some((tape, split));
                        } else {
                            diag::error("Session", "The drive can't keep up, recording stopped");
                            let _ = tx.send(RecEvent::SessionError("Recording stopped, because the drive couldn't keep up.".into()));
                            writers.push(hand_over(tape, started, false));
                        }
                        recording.store(session.is_some(), Ordering::Relaxed);
                    }
                    if sample.elapsed().as_secs() >= 10 {
                        let (count, bytes) = ring.stats();
                        let current = process.as_ref().and_then(cpu_ticks);
                        let elapsed = sample.elapsed().as_secs_f64();
                        let cpu = match (current, ticks) {
                            (Some(now), Some(before)) => format!("{:.2}%", now.saturating_sub(before) as f64 / 100000.0 / elapsed / cores),
                            _ => "unknown".into(),
                        };
                        diag::detail(
                            "Replay",
                            format!(
                                "{received} fragments | {count} buffered | {:.1} MiB | app + recorder CPU {cpu} | {} saves pending",
                                bytes as f64 / 1048576.,
                                pending.load(Ordering::Relaxed)
                            ),
                        );
                        ticks = current;
                        sample = last;
                    }
                }
                writers.retain(|h| !h.is_finished());
                for order in requests.try_iter() {
                    let mut request = match order {
                        Order::Save(request) => request,
                        Order::Keep(seconds) => {
                            ring.keep(seconds);
                            continue;
                        }
                        Order::Record { include, split } => {
                            if session.is_none() {
                                let begin = ring.snapshot(include.max(1));
                                match begin.map(|b| tape::Tape::start(&dir, b, recorded.clone())) {
                                    Some(Ok(tape)) => session = Some((tape, split)),
                                    Some(Err(e)) => {
                                        let _ = tx.send(RecEvent::SessionError(format!("Cannot start recording: {e}")));
                                    }
                                    None => {}
                                }
                            }
                            recording.store(session.is_some(), Ordering::Relaxed);
                            continue;
                        }
                        Order::Finish => {
                            if let Some((tape, _)) = session.take() {
                                let started = clock.real(tape.first);
                                writers.push(hand_over(tape, started, false));
                            }
                            recording.store(false, Ordering::Relaxed);
                            continue;
                        }
                    };
                    let (count, bytes) = ring.stats();
                    diag::detail(
                        "Clip",
                        format!("Snapshot | {} s requested | {count} fragments buffered | {bytes} bytes", request.seconds),
                    );
                    let (snap, dir, tx, ctx, pending) =
                        (ring.snapshot(request.seconds), dir.clone(), tx.clone(), ctx.clone(), pending.clone());
                    request.started = snap.as_ref().and_then(|s| s.start()).and_then(|s| clock.real(s));
                    writers.push(thread::spawn(move || {
                        let now = Instant::now();
                        let result =
                            snap.ok_or_else(|| std::io::Error::other("The replay buffer is still empty.")).and_then(|s| s.save(&dir));
                        diag::detail(
                            "Clip",
                            format!("Save worker finished in {} ms | success={}", now.elapsed().as_millis(), result.is_ok()),
                        );
                        let _ = tx.send(match result {
                            Ok(path) => RecEvent::Saved(path, request),
                            Err(e) => RecEvent::Error(e.to_string()),
                        });
                        pending.fetch_sub(1, Ordering::Relaxed);
                        ctx.request_repaint();
                    }));
                }
                if let Err(e) = read {
                    if e.kind() != std::io::ErrorKind::UnexpectedEof {
                        diag::error("Replay", format!("Fragment read failed ({:?})", e.kind()));
                        log.push(format!("Replay buffer: {e}"));
                    }
                    break;
                }
            }
            if let Some((tape, _)) = session.take() {
                let started = clock.real(tape.first);
                writers.push(hand_over(tape, started, false));
            }
            recording.store(false, Ordering::Relaxed);
            for h in writers {
                let _ = h.join();
            }
            ctx.request_repaint();
        });
        Ok(Session { child, _job: job, reader, orders, path, retry, route, received_fragment })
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
    pub fn save(&mut self, request: SaveRequest) -> bool {
        let Some(s) = &self.session else { return false };
        self.pending.fetch_add(1, Ordering::Relaxed);
        if s.orders.send(Order::Save(request)).is_err() {
            self.pending.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        true
    }
    fn order(&self, order: Order) -> bool {
        self.session.as_ref().is_some_and(|s| s.orders.send(order).is_ok())
    }
    pub fn keep(&mut self, seconds: u32) -> bool {
        self.order(Order::Keep(seconds.clamp(1, 600)))
    }
    pub fn record(&mut self, include: u32, split: u32) -> bool {
        self.recorded.store(0, Ordering::Relaxed);
        let ok = self.order(Order::Record { include, split });
        self.recording.store(ok, Ordering::Relaxed);
        ok
    }
    pub fn finish_recording(&mut self) {
        self.order(Order::Finish);
    }
    pub fn recording(&self) -> bool {
        self.recording.load(Ordering::Relaxed)
    }
    pub fn recorded_bytes(&self) -> u64 {
        self.recorded.load(Ordering::Relaxed)
    }
    pub fn stop_and_wait(&mut self) {
        self.stop();
    }
    pub fn stop(&mut self) {
        if let Some(mut s) = self.session.take() {
            diag::info("Recorder", format!("Stopping | {}", s.path));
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
            let code = s.child.try_wait().ok().flatten().and_then(|status| status.code());
            diag::error("Recorder", format!("Unexpected stream end | exit code {code:?} | {}", s.path));
            let retry = s.retry.take();
            let was_hdr = matches!(s.route, Route::Hdr(_));
            let ready = s.received_fragment.clone();
            self.stop();
            if let Some((cfg, queue)) = retry
                && !ready.load(Ordering::Acquire)
            {
                diag::warn("Recorder", format!("Startup failed | retrying with {} remaining paths", queue.len()));
                self.log.push("Encoder startup failed. Retrying with the next compatible recording path.".into());
                if was_hdr && !queue.iter().any(|(_, r)| matches!(r, Route::Hdr(_))) {
                    let _ = self.tx.send(RecEvent::Notice {
                        title: "HDR couldn't be converted".into(),
                        body: "MimiClip is recording without it, so colours may look off. Updating the graphics driver can help.".into(),
                    });
                }
                self.begin(&cfg, queue);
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
        let enc =
            Encoder { name: "libx264".into(), api: encoders::Api::Software, codec: encoders::Codec::H264, device: None, compat: false };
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
                let newest = ring.newest_start().unwrap();
                assert!((newest - 7.0).abs() < 0.1, "newest fragment at {newest} s");
                let short = ring.snapshot(1).unwrap().save(dir.path()).unwrap();
                let short = crate::media::probe(&short).unwrap();
                assert!((0.9..1.2).contains(&short.duration), "short replay: {}", short.duration);
                assert_eq!(short.audio_streams, expected);
                let snap = ring.snapshot(3).unwrap();
                let from = snap.start().unwrap();
                assert!((newest - from - 2.0).abs() < 0.1, "a 3 s replay starts 2 s before the newest fragment: {from}");
                drop(ring);
                let clip = snap.save(dir.path()).unwrap();
                let other = snap.save(dir.path()).unwrap();
                assert_ne!(clip, other);
                let pr = crate::media::probe(&clip).unwrap();
                println!("{} tracks, disk={disk}, {}s", pr.audio_streams, pr.duration);
                assert_eq!(pr.audio_streams, expected);
                assert!((2.9..=4.1).contains(&pr.duration));
                assert!(crate::media::frame_at(&clip, 1.0, 160, &pr).is_some());
            }
        }
    }

    #[test]
    fn a_session_keeps_every_frame_and_splits_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let enc = Encoder::candidate("libx264", encoders::Codec::H264, encoders::Api::Software, None);
        let args = encoders::encoder_args(&enc, RateControl::Bitrate { kbps: 600, two_pass_ok: false }, 24);
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=352x240:rate=24:duration=12"]);
        cmd.args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=quad:d=12"]);
        output(&mut cmd, "[0:v]format=yuv420p[video]".into(), 1, 2, false, &args, 24);
        let generated = cmd.output().unwrap();
        assert!(generated.status.success(), "{}", String::from_utf8_lossy(&generated.stderr));
        for disk in [None, Some(dir.path().to_owned())] {
            let mut ring = ring::Ring::new(3, disk);
            let mut feed = generated.stdout.as_slice();
            for _ in 0..4 {
                ring.read_fragment(&mut feed).unwrap();
            }
            let written = Arc::new(AtomicU64::new(0));
            let tape = tape::Tape::start(dir.path(), ring.snapshot(1).unwrap(), written.clone()).unwrap();
            for _ in 0..5 {
                ring.read_fragment(&mut feed).unwrap();
                assert!(tape.push(ring.newest().unwrap()));
            }
            let first = tape.first;
            let path = tape.finish().unwrap();
            let made = crate::media::probe(&path).unwrap();
            assert!((first - 3.0).abs() < 0.1, "{first}");
            assert!((made.duration - 6.0).abs() < 0.15 && made.audio_streams == 2, "longer than the replay: {made:?}");
            assert!(written.load(Ordering::Relaxed) > 0);
            assert!(path.file_name().unwrap().to_string_lossy().starts_with(crate::config::SESSION_PREFIX));
            ring.keep(2);
            assert_eq!(ring.stats().0, 2, "a shorter replay takes effect at once");
        }
    }

    #[test]
    fn clock_finds_when_fragments_were_recorded() {
        let mut clock = ring::Clock::default();
        assert_eq!(clock.real(0.0), None);
        for (k, lag) in [0.09, 0.03, 0.05, 0.07, 0.04].into_iter().enumerate() {
            clock.arrived(k as f64, 1000.0 + (k + 1) as f64 + lag);
        }
        let t = clock.real(2.5).unwrap();
        assert!((t - 1002.53).abs() < 1e-6, "{t}");
        clock.arrived(5.0, 1005.46);
        clock.arrived(5.4, 1006.05);
        clock.arrived(6.0, 1007.05);
        assert!((clock.real(0.0).unwrap() - 1000.03).abs() < 1e-6);
    }

    #[test]
    fn amf_recording_keeps_bitrate_and_exports_independent() {
        let cfg = Config::default();
        let enc = Encoder { name: "h264_amf".into(), api: encoders::Api::Amf, codec: encoders::Codec::H264, device: None, compat: false };
        let monitor = crate::desktop::Monitor { name: String::new(), handle: 1, x: 0, y: 0, width: 2560, height: 1440 };
        let make = |cfg: &Config, allow_gpu| {
            let (cmd, used) = command_for_display(cfg, &enc, 4, if allow_gpu { Route::Gpu } else { Route::Cpu }, &monitor);
            let gpu = used == Route::Gpu;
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

    #[test]
    fn hdr_is_tried_first_and_never_the_only_way() {
        use encoders::Codec::{H264, Hevc};
        let mut cfg = Config::default();
        let monitor = crate::desktop::Monitor { name: String::new(), handle: 7, x: 0, y: 0, width: 2560, height: 1440 };
        let routes =
            |cfg: &Config, white| candidates(cfg, &[fake_encoder(Api::Amf, H264)], white).into_iter().map(|(_, r)| r).collect::<Vec<_>>();
        assert_eq!(routes(&cfg, Some(200)), [Route::Hdr(200), Route::Gpu, Route::Cpu]);
        assert_eq!(routes(&cfg, None), [Route::Gpu, Route::Cpu], "normal monitors record like before");
        let args = |cfg: &Config, codec| {
            let (cmd, used) = command_for_display(cfg, &fake_encoder(Api::Amf, codec), 2, Route::Hdr(200), &monitor);
            assert_eq!(used, Route::Hdr(200));
            cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")
        };
        let normal = args(&cfg, Hevc);
        assert!(normal.contains("output_fmt=16bit") && normal.contains("[1:a]") && normal.contains("MimiClip white 200"));
        assert!(!normal.contains("main10") && normal.contains("format=nv12"));
        cfg.hdr.mode = HdrMode::Keep;
        let kept = args(&cfg, Hevc);
        assert!(kept.contains("main10") && kept.contains("smpte2084") && kept.contains("format=p010le"));
        assert!(!args(&cfg, H264).contains("main10"), "H.264 can't hold HDR");
        cfg.hdr.mode = HdrMode::Off;
        assert_eq!(hdr_white(&cfg), None);
    }

    fn fake_encoder(api: Api, codec: encoders::Codec) -> Encoder {
        let name = match api {
            Api::Nvenc => format!("{}_nvenc", codec.gsr_name()),
            Api::Qsv => format!("{}_qsv", codec.gsr_name()),
            Api::Amf => format!("{}_amf", codec.gsr_name()),
            _ => "libx264".into(),
        };
        Encoder { name, api, codec, device: None, compat: false }
    }

    #[test]
    fn automatic_retry_plan_exhausts_hardware_before_cpu_and_never_changes_codec() {
        use encoders::Codec::{H264, Hevc};
        let cfg = Config::default();
        let nv = fake_encoder(Api::Nvenc, H264);
        let intel = fake_encoder(Api::Qsv, H264);
        let cpu = fake_encoder(Api::Software, H264);
        let list = [cpu.clone(), intel.clone(), fake_encoder(Api::Nvenc, Hevc), nv.clone()];
        let plan = |cfg: &Config, list: &[Encoder]| {
            candidates(cfg, list, None).into_iter().map(|(e, r)| (e.api, r == Route::Gpu)).collect::<Vec<_>>()
        };
        assert_eq!(
            plan(&cfg, &list),
            vec![(Api::Nvenc, true), (Api::Nvenc, false), (Api::Qsv, true), (Api::Qsv, false), (Api::Software, false)]
        );
        assert_eq!(plan(&cfg, &[cpu.clone(), intel]), vec![(Api::Qsv, true), (Api::Qsv, false), (Api::Software, false)]);
        assert_eq!(plan(&cfg, &[cpu]), vec![(Api::Software, false)]);
        assert_eq!(plan(&Config { ffmpeg_encoder: nv.key(), ..cfg.clone() }, &list), vec![(Api::Nvenc, true), (Api::Nvenc, false)]);
        assert_eq!(
            plan(&Config { compatibility_capture: true, ..cfg }, &list),
            vec![(Api::Nvenc, false), (Api::Qsv, false), (Api::Software, false)]
        );
    }

    #[test]
    fn windows_capture_paths_across_codec_families() {
        let mut monitor = crate::desktop::Monitor { name: "Display".into(), handle: 3, x: 0, y: 0, width: 1920, height: 1080 };
        for api in [Api::Nvenc, Api::Qsv, Api::Amf] {
            for codec in encoders::Codec::ALL {
                let enc = fake_encoder(api, codec);
                for balanced in [true, false] {
                    let cfg =
                        Config { codec, amf_balanced: balanced, nvenc_balanced: balanced, qsv_balanced: balanced, ..Config::default() };
                    let (cmd, used) = command_for_display(&cfg, &enc, 4, Route::Gpu, &monitor);
                    let gpu = used == Route::Gpu;
                    let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
                    let get = |flag: &str| args.windows(2).find(|a| a[0] == flag).unwrap()[1];
                    let graph = get("-filter_complex");
                    assert!(gpu && !graph.contains("hwdownload") && graph.contains("bt709"));
                    assert_eq!(get("-c:v"), enc.name);
                    assert_eq!(get("-r"), "60");
                    assert_eq!(get("-g"), "60");
                    match api {
                        Api::Nvenc => {
                            assert_eq!(get("-preset"), if balanced { "p4" } else { "p5" });
                            assert_eq!(get("-multipass"), if balanced { "disabled" } else { "qres" });
                            assert_eq!(get("-forced-idr"), "1");
                            assert!(!args.contains(&"-bf"));
                            if balanced {
                                assert_eq!(get("-rc-lookahead"), "0");
                            }
                        }
                        Api::Qsv => {
                            assert!(graph.contains("hwmap=derive_device=qsv") && graph.contains("vpp_qsv"));
                            assert_eq!(get("-preset"), if balanced { "fast" } else { "medium" });
                        }
                        _ => assert!(graph.contains("vpp_amf")),
                    }
                    let (fallback, slow) = command_for_display(&cfg, &enc, 4, Route::Cpu, &monitor);
                    assert!(slow == Route::Cpu && fallback.get_args().any(|a| a.to_string_lossy().contains("hwdownload")));
                }
            }
        }
        monitor.width = 1919;
        let (_, used) = command_for_display(&Config::default(), &fake_encoder(Api::Nvenc, encoders::Codec::H264), 0, Route::Gpu, &monitor);
        assert_eq!(used, Route::Cpu);
    }

    #[test]
    #[ignore = "requires a logged-in Windows desktop and captures the display in RAM"]
    fn windows_capture_smoke() {
        use std::io::Write;
        use std::time::Duration;
        let list = encoders::detect_cached();
        let enc = encoders::best_for(&list, encoders::Codec::H264).unwrap();
        for (gdi, count) in [(false, 4), (true, 4), (false, 0)] {
            let cfg = Config { compatibility_capture: gdi, fps: 60, ..Default::default() };
            let (mut cmd, used) = record_command(&cfg, enc, count, Route::Gpu).unwrap();
            let gpu = used == Route::Gpu;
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
