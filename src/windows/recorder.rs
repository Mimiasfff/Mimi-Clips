#[path = "fit.rs"]
pub mod fit;
#[path = "load.rs"]
mod load;
#[path = "nudge.rs"]
mod nudge;
#[path = "relay.rs"]
mod relay;
#[path = "ring.rs"]
mod ring;
#[cfg(test)]
#[path = "stage.rs"]
mod stage;
#[path = "tape.rs"]
mod tape;
#[cfg(not(test))]
use crate::audio::capture;
use crate::diagnostics as diag;
use crate::hold::Hold;
use crate::{
    config::{AudioTrack, Config, Effort, HdrMode, MaxRes, TrackKind},
    encoders::{self, Api, Encoder, RateControl},
    eyes::{Eye, Eyes},
    loud::{Ears, Tap},
    moments::Cause,
};
use eframe::egui::Context;
pub use ring::Fragment;
#[cfg(test)]
use stage::{capture, target};
use std::{
    collections::VecDeque,
    io::BufReader,
    os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::JobObjects::*;

const HEAD_START: f64 = 0.5;
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_STEADY_WAIT: Duration = Duration::from_secs(10);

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
    Resized,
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
        let mut l = self.0.hold();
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

#[derive(Default)]
struct Signs {
    ready: AtomicBool,
    fresh: AtomicBool,
    smaller: AtomicBool,
    load: AtomicU64,
}

struct Session {
    child: Child,
    _job: OwnedHandle,
    reader: thread::JoinHandle<Receiver<Order>>,
    orders: Sender<Order>,
    path: String,
    cfg: Config,
    enc: Encoder,
    route: Route,
    others: VecDeque<(Encoder, Route)>,
    size: (u32, u32),
    signs: Arc<Signs>,
}

struct View {
    screen: crate::desktop::Monitor,
    size: MaxRes,
    origin: f64,
    began: Instant,
}

impl View {
    fn picture(&self) -> (u32, u32) {
        fit::scaled((self.screen.width, self.screen.height), self.size)
    }
}

type Writers = Arc<Mutex<Vec<thread::JoinHandle<()>>>>;

fn clear_leftovers(ring: &std::path::Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        for old in std::fs::read_dir(ring).into_iter().flatten().flatten() {
            let _ = std::fs::remove_file(old.path());
        }
    });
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
    writers: Writers,
    recording: Arc<AtomicBool>,
    recorded: Arc<AtomicU64>,
    started_white: Option<u32>,
    longest_wait: Duration,
    pub ears: Arc<Ears>,
    pub eyes: Arc<Eyes>,
    #[cfg(any(test, debug_assertions))]
    pretends: bool,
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
        filters.push(format!("[{index}:a]pan=stereo|c0=c{}|c1=c{},asetpts=PTS+{HEAD_START}/TB[a{i}]", 2 * i, 2 * i + 1));
        labels.push(format!("[a{i}]"));
    }
    if merge && count > 1 {
        filters.push(format!("{}amix=inputs={count}:normalize=0[mix]", labels.join("")));
        labels = vec!["[mix]".into()];
    }
    (filters.join(";"), labels)
}

fn output(cmd: &mut Command, graph: &str, idx: usize, count: usize, merge: bool, enc: &encoders::EncoderArgs, fps: u32) {
    let (filters, labels) = pair_filters(idx, count, merge);
    cmd.args(["-filter_complex", graph]);
    if count > 0 {
        cmd.args(["-filter_complex", &filters]);
    }
    cmd.args(["-map", "[video]"]);
    for name in labels {
        cmd.args(["-map", &name]);
    }
    if count > 0 {
        cmd.args(["-c:a", "aac", "-b:a", "160k", "-bsf:a", &format!("setts=ts=TS-{HEAD_START}/TB")]);
    }
    let mut codec = enc.codec.clone();
    if let Some(pair) = codec.windows(2).position(|v| v[0] == "-g") {
        codec[pair + 1] = fps.to_string();
    }
    cmd.args(codec);
    cmd.args([
        "-force_key_frames",
        "expr:if(isnan(prev_forced_t),1,gte(floor(t),floor(prev_forced_t)+1))",
        "-fps_mode",
        "vfr",
        "-enc_time_base:v",
        &format!("1:{fps}"),
        "-metadata",
        &format!("description={}", crate::media::rate_note(fps)),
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
        Api::Amf => {
            match cfg.effort {
                Effort::Light => change(&mut args.codec, "-quality", "speed"),
                Effort::Balanced => change(&mut args.codec, "-quality", "balanced"),
                Effort::Quality => {}
            }
            if cfg.full_speed {
                let fastest = if enc.codec == encoders::Codec::Av1 { "lowest_latency" } else { "1" };
                args.codec.extend(["-latency".into(), fastest.into()]);
            }
            args.codec.extend(["-forced_idr".into(), "1".into()]);
        }
        Api::Nvenc => {
            if cfg.effort != Effort::Quality {
                change(&mut args.codec, "-preset", if cfg.effort == Effort::Light { "p1" } else { "p4" });
                change(&mut args.codec, "-multipass", "disabled");
                args.codec.extend(["-rc-lookahead".into(), "0".into()]);
            }
            args.codec.extend(["-forced-idr".into(), "1".into(), "-delay".into(), "1".into()]);
        }
        Api::Qsv => {
            match cfg.effort {
                Effort::Light => change(&mut args.codec, "-preset", "veryfast"),
                Effort::Balanced => change(&mut args.codec, "-preset", "fast"),
                Effort::Quality => {}
            }
            args.codec.extend(["-forced_idr".into(), "1".into(), "-async_depth".into(), "2".into()]);
        }
        _ if enc.name == "libx265" => args.codec.extend(["-forced-idr".into(), "1".into()]),
        _ => {}
    }
}

fn capture_rate(refresh: u32, fps: u32) -> u32 {
    let every = ((refresh + 1) / fps).max(1);
    (f64::from(refresh) / f64::from(every) * 1.1).ceil() as u32
}

#[cfg(not(test))]
fn target(m: &crate::desktop::Monitor) -> (String, String) {
    (format!("hmonitor={}", m.handle), "desktop".into())
}

fn screen(cfg: &Config) -> Option<crate::desktop::Monitor> {
    #[cfg(test)]
    if let Some(stage) = stage::screen() {
        return Some(stage);
    }
    crate::desktop::monitors().into_iter().find(|m| cfg.monitor.is_empty() || m.name == cfg.monitor)
}

pub fn hdr_white(cfg: &Config) -> Option<u32> {
    if cfg.hdr.mode == HdrMode::Off || cfg.compatibility_capture {
        return None;
    }
    crate::desktop::hdr_white(&screen(cfg)?.name)
}

fn view(cfg: &Config, enc: &Encoder) -> Result<(View, Option<fit::Fit>), String> {
    let screen = screen(cfg).ok_or("Display unavailable. Select a connected monitor in Settings.")?;
    let auto = cfg.auto_size.then(|| fit::Fit::new(cfg, (screen.width, screen.height), enc));
    let size = auto.as_ref().map_or(cfg.max_res, fit::Fit::size);
    let view = View { screen, size, origin: crate::webcam::now(), began: Instant::now() };
    let (w, h) = view.picture();
    diag::info(
        "Capture",
        format!(
            "{} x {} at {} Hz as {w} x {h} | {} fps{} | {} | cursor={} | {:?} | {:?} effort",
            view.screen.width,
            view.screen.height,
            view.screen.refresh,
            cfg.fps,
            if cfg.steady_fps { " steady" } else { "" },
            if cfg.compatibility_capture { "GDI" } else { "Windows Graphics Capture" },
            cfg.show_cursor,
            cfg.quality,
            cfg.effort
        ),
    );
    Ok((view, auto))
}

fn command_for_display(cfg: &Config, enc: &Encoder, count: usize, route: Route, view: &View) -> (Command, Route) {
    let m = &view.screen;
    let (w, h) = view.picture();
    let resized = (w, h) != (m.width, m.height);
    let fps = cfg.fps.clamp(1, 240);
    let kbps = (w as f64 * h as f64 * fps as f64 * cfg.quality.bpp() * enc.codec.efficiency() / 1000.) as u32;
    let mut args = encoders::encoder_args(enc, RateControl::Bitrate { kbps, two_pass_ok: false }, fps);
    let filter =
        gpu_filter(enc.api).filter(|_| route == Route::Gpu && !cfg.compatibility_capture && w.is_multiple_of(2) && h.is_multiple_of(2));
    recording_preset(cfg, enc, &mut args);
    let preset = args.codec.windows(2).find(|p| matches!(p[0].as_str(), "-preset" | "-quality")).map_or("default", |p| p[1].as_str());
    let speed = if args.codec.iter().any(|a| a == "-latency") { " | full speed" } else { "" };
    diag::detail("Encoder", format!("{} | target {kbps} kbps | preset {preset}{speed}", enc.label()));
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
    let began = (view.origin * 1e6) as u64;
    let resize = if resized { format!(":width={w}:height={h}:resize_mode=scale:scale_mode=bicubic") } else { String::new() };
    let (window, desktop) = target(m);
    let grab = format!("gfxcapture={window}:capture_cursor={cursor}:max_framerate={}{resize}", capture_rate(m.refresh, fps));
    let stamp = format!("setpts='PTS-STARTPTS+if(eq(N,0),st(0,(RTCTIME-{began})/1000000/TB),ld(0))':strip_fps=1");
    let pace = if cfg.steady_fps {
        format!("fps={fps}")
    } else {
        format!("select='isnan(prev_selected_t)+gt(round(t*{fps}),round(prev_selected_t*{fps}))'")
    };
    let (idx, source) = if cfg.compatibility_capture {
        cmd.args([
            "-copyts",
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
            &desktop,
        ]);
        let scale = if resized { format!(",scale={w}:{h}:flags=bilinear") } else { String::new() };
        (1, format!("[0:v]setpts='PTS-{began}/1000000/TB':strip_fps=1,fps={fps}{scale}"))
    } else if let Route::Hdr(_) = route {
        cmd.args(["-copyts", "-f", "lavfi", "-i", &format!("{grab}:output_fmt=16bit,{stamp},{pace},hwdownload,format=rgbaf16le")]);
        (1, "[0:v]null".to_string())
    } else {
        (0, format!("{grab},{stamp},{pace}"))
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
    let even = "crop=trunc(iw/2)*2:trunc(ih/2)*2";
    let graph = if let Route::Hdr(nits) = route {
        let light = if keep { crate::hdr::live_to_hdr10() } else { crate::hdr::live_to_normal(nits, "nv12") };
        cmd.args(["-metadata", &format!("comment={}", crate::hdr::tag(nits))]);
        format!("{source},{even},{light},{}[video]", args.filter_tail)
    } else if let Some(convert) = filter {
        format!("{source},{convert}[video]")
    } else {
        let download = if cfg.compatibility_capture { "" } else { "hwdownload,format=bgra," };
        format!("{source},{download}{even},{}[video]", args.filter_tail)
    };
    output(&mut cmd, &graph, idx, count, cfg.merge_audio, &args, fps);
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
            ears: Ears::new(ctx.clone()),
            eyes: Eyes::new(ctx.clone()),
            ctx,
            log: Log::default(),
            pending: Default::default(),
            writers: Default::default(),
            recording: Default::default(),
            recorded: Default::default(),
            started_white: None,
            longest_wait: LONGEST_WAIT,
            #[cfg(any(test, debug_assertions))]
            pretends: false,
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
    pub fn size(&self) -> Option<(u32, u32)> {
        self.session.as_ref().map(|s| s.size)
    }
    pub fn load(&self) -> Option<f64> {
        let load = f64::from_bits(self.session.as_ref()?.signs.load.load(Ordering::Relaxed));
        (load > 0.0).then_some(load)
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
        let (view, auto) = view(cfg, enc)?;
        let mut auto = auto.filter(|_| cfg.full_speed || enc.api != Api::Amf);
        let began = view.began;
        let (mut cmd, route) = command_for_display(cfg, enc, tracks.len(), wanted, &view);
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
        let signs = Arc::new(Signs::default());
        let wait = if cfg.steady_fps { self.longest_wait.min(LONGEST_STEADY_WAIT) } else { self.longest_wait };
        let dir = cfg.clips_dir.join(crate::config::REPLAYS_DIR);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let disk = (!cfg.replay_in_ram).then(|| crate::config::cache_dir().join("ring"));
        if let Some(d) = &disk {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            clear_leftovers(d);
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
            for line in crate::process::lines(err) {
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
            let (ours, wake) = (signs.clone(), self.ctx.clone());
            let relay = relay::Relay::new(pipe, crate::audio::blocks(wait), move || {
                ours.fresh.store(true, Ordering::Release);
                wake.request_repaint();
            });
            let kinds = tracks.iter().map(|t| t.kind).collect();
            let heard = Tap { to: relay, ears: self.ears.clone(), tracks: kinds };
            thread::spawn(move || {
                let notice = |title, body| {
                    let _ = tx.send(RecEvent::Notice { title, body });
                    ctx.request_repaint();
                };
                if let Err(e) = capture(
                    heard,
                    &tracks,
                    began,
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
        let (tracks, writers) = (self.tracks.clone(), self.writers.clone());
        let (tx, ctx, pending, log) = (self.tx.clone(), self.ctx.clone(), self.pending.clone(), self.log.clone());
        let process = child.as_handle().try_clone_to_owned().ok();
        let size = view.picture();
        let ours = signs.clone();
        let mut eye = Eye::new(self.eyes.clone(), size);
        let corner = (!cfg.compatibility_capture).then_some((view.screen.x, view.screen.y));
        let reader = thread::spawn(move || {
            let start = Instant::now();
            let nudge = corner.map(|(x, y)| nudge::Nudge::start(x, y));
            let graphics = process.as_ref().and_then(|p| p.try_clone().ok()).map(load::Watch::start);
            let window = load::ourselves().map(load::Watch::start);
            let mut sample = start;
            let mut last = start;
            let mut ticks = process.as_ref().and_then(cpu_ticks);
            let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;
            let mut received = 0u64;
            let write = |h| writers.hold().push(h);
            let mut clock = ring::Clock::new(view.origin);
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
                        eye.see(ring.header(), ring.newest(), clock.real(0.0));
                    }
                    ours.ready.store(true, Ordering::Release);
                    if let (Some(nudge), Some(fragment)) = (&nudge, ring.newest()) {
                        nudge.saw(fragment.pictures(), fragment.seconds());
                    }
                    let stale = ours.fresh.load(Ordering::Acquire) || last.elapsed() >= wait;
                    if stale {
                        ours.fresh.store(true, Ordering::Release);
                        ctx.request_repaint();
                    }
                    received += 1;
                    if received == 1 {
                        diag::info("Replay", format!("First fragment after {} ms", start.elapsed().as_millis()));
                    } else if last.elapsed().as_secs() >= 3 {
                        diag::warn("Replay", format!("Fragment gap {} ms", last.elapsed().as_millis()));
                    }
                    last = Instant::now();
                    if !stale && let (Some((tape, split)), Some(fragment), Some(at)) = (session.take(), ring.newest(), ring.newest_start())
                    {
                        let full = split > 0 && at - tape.first >= f64::from(split) * 60.0;
                        let started = Some(clock.real(tape.first));
                        if full && let Some(begin) = ring.snapshot(1) {
                            write(hand_over(tape, started, true));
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
                            write(hand_over(tape, started, false));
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
                        let load = graphics.as_ref().and_then(load::Watch::read);
                        let busy = |l: Option<load::Load>| l.map_or("unknown".into(), |l| format!("{:.1}% {}", l.percent, l.engine));
                        diag::detail(
                            "Replay",
                            format!(
                                "{received} fragments | {count} buffered | {:.1} MiB | app + recorder CPU {cpu} | graphics {} | window {} | {} saves pending",
                                bytes as f64 / 1048576.,
                                busy(load),
                                busy(window.as_ref().and_then(load::Watch::read)),
                                pending.load(Ordering::Relaxed)
                            ),
                        );
                        if let Some(load) = load {
                            ours.load.store(load.percent.to_bits(), Ordering::Relaxed);
                            if let Some(auto) = &mut auto
                                && auto.judge(load.percent)
                            {
                                auto.remember();
                                ours.smaller.store(true, Ordering::Release);
                                ctx.request_repaint();
                            }
                        }
                        ticks = current;
                        sample = last;
                    }
                }
                writers.hold().retain(|h| !h.is_finished());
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
                                let started = Some(clock.real(tape.first));
                                write(hand_over(tape, started, false));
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
                    request.started = snap.as_ref().and_then(|s| s.start()).map(|s| clock.real(s));
                    write(thread::spawn(move || {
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
                let started = Some(clock.real(tape.first));
                write(hand_over(tape, started, false));
            }
            recording.store(false, Ordering::Relaxed);
            ctx.request_repaint();
            requests
        });
        Ok(Session { child, _job: job, reader, orders, path, cfg: cfg.clone(), enc: enc.clone(), route, others: queue, size, signs })
    }
    pub fn is_running(&self) -> bool {
        #[cfg(any(test, debug_assertions))]
        if self.pretends {
            return true;
        }
        self.session.is_some()
    }
    #[cfg(any(test, debug_assertions))]
    pub fn pretend(&mut self, runs: bool) {
        self.pretends = runs;
        self.state = if runs { RecState::Running { since: Instant::now() } } else { RecState::Idle };
    }
    pub fn save_pending(&self) -> bool {
        self.pending.load(Ordering::Relaxed) > 0
    }
    pub fn log_tail(&self) -> Vec<String> {
        self.log.0.hold().iter().cloned().collect()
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
        self.recording.store(true, Ordering::Relaxed);
        let ok = self.order(Order::Record { include, split });
        if !ok {
            self.recording.store(false, Ordering::Relaxed);
        }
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
        let writers = std::mem::take(&mut *self.writers.hold());
        for h in writers {
            let _ = h.join();
        }
    }
    pub fn stop(&mut self) {
        if let Some(mut s) = self.session.take() {
            diag::info("Recorder", format!("Stopping | {}", s.path));
            let _ = s.child.kill();
            let _ = s.child.wait();
            for order in s.reader.join().iter().flat_map(Receiver::try_iter) {
                if matches!(order, Order::Save(_)) {
                    self.pending.fetch_sub(1, Ordering::Relaxed);
                    let _ = self.tx.send(RecEvent::Error("Recording stopped before that clip could be saved.".into()));
                }
            }
            self.recording.store(false, Ordering::Relaxed);
        }
        self.state = RecState::Idle;
    }
    fn start_again(&mut self) {
        let Some(s) = &self.session else { return };
        let (cfg, mut plan) = (s.cfg.clone(), s.others.clone());
        plan.push_front((s.enc.clone(), s.route));
        self.stop();
        self.begin(&cfg, plan);
    }
    pub fn poll(&mut self) {
        let sign = |f: fn(&Signs) -> &AtomicBool| self.session.as_ref().is_some_and(|s| f(&s.signs).load(Ordering::Acquire));
        if sign(|s| &s.fresh) {
            diag::info("Recorder", "The screen was off or locked for a while, so the buffer starts fresh");
            self.start_again();
            return;
        }
        if sign(|s| &s.smaller) && !self.save_pending() && !self.recording() {
            diag::info("Recorder", "Over the graphics limit, so the picture gets smaller");
            self.start_again();
            let _ = self.tx.send(RecEvent::Resized);
            return;
        }
        if let Some(s) = &mut self.session
            && (s.reader.is_finished() || matches!(s.child.try_wait(), Ok(Some(_))))
        {
            let code = s.child.try_wait().ok().flatten().and_then(|status| status.code());
            diag::error("Recorder", format!("Unexpected stream end | exit code {code:?} | {}", s.path));
            let (cfg, queue) = (s.cfg.clone(), std::mem::take(&mut s.others));
            let was_hdr = matches!(s.route, Route::Hdr(_));
            let signs = s.signs.clone();
            self.stop();
            if !queue.is_empty() && !signs.ready.load(Ordering::Acquire) {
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
        self.stop_and_wait();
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
            output(&mut cmd, "[0:v]format=yuv420p[video]", 1, count, merge, &args, 24);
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
        output(&mut cmd, "[0:v]format=yuv420p[video]", 1, 2, false, &args, 24);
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
    fn what_is_on_screen_is_noticed_while_recording() {
        let dir = tempfile::tempdir().unwrap();
        let sign = crate::eyes::tests::taught(dir.path());
        let shown = crate::eyes::tests::game_with_faces(8, 14, &[(4.4, 7.2), (10.3, 12.8)]);
        let watched = |codec: encoders::Codec| {
            let name = match codec {
                encoders::Codec::H264 => "libx264",
                encoders::Codec::Hevc => "libx265",
                encoders::Codec::Av1 => "libsvtav1",
            };
            let args = encoders::encoder_args(
                &Encoder::candidate(name, codec, encoders::Api::Software, None),
                RateControl::Bitrate { kbps: 3000, two_pass_ok: false },
                30,
            );
            let mut cmd = crate::process::command("ffmpeg");
            cmd.args(["-v", "error", "-f", "lavfi", "-i", &shown]);
            output(&mut cmd, "[0:v]format=yuv420p[video]", 1, 0, false, &args, 30);
            let generated = cmd.output().unwrap();
            assert!(generated.status.success(), "{}", String::from_utf8_lossy(&generated.stderr));
            let mut ring = ring::Ring::new(5, None);
            let mut feed = generated.stdout.as_slice();
            let eyes = Eyes::new(Context::default());
            let mut eye = Eye::new(eyes.clone(), (640, 360));
            let mut seen = vec![];
            let mut late: f64 = 0.0;
            for second in 0..14 {
                ring.read_fragment(&mut feed).unwrap();
                let at = ring.newest_start().unwrap();
                eyes.look_for(if second > 0 { vec![sign.wanted()] } else { vec![] });
                eye.see(ring.header(), ring.newest(), 1000.0);
                thread::sleep(Duration::from_secs(1));
                for s in eyes.seen() {
                    late = late.max(1000.0 + at - s.at);
                    seen.push(s.at.round());
                }
            }
            drop(eye);
            thread::sleep(Duration::from_secs(2));
            seen.extend(eyes.seen().iter().map(|s| s.at.round()));
            println!("{name}: {seen:?}, at most {late:.0} s late");
            assert_eq!(seen, [1005.0, 1006.0, 1007.0, 1011.0, 1012.0], "{name}");
            assert!(late <= 3.0, "{name} was {late:.1} s late");
        };
        thread::scope(|s| encoders::Codec::ALL.iter().for_each(|c| _ = s.spawn(|| watched(*c))));
    }

    #[test]
    fn a_still_screen_adds_no_pictures() {
        let enc = Encoder::candidate("libx264", encoders::Codec::H264, encoders::Api::Software, None);
        let mut args = encoders::encoder_args(&enc, RateControl::Bitrate { kbps: 600, two_pass_ok: false }, 24);
        args.codec.extend(["-bf".into(), "0".into()]);
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=352x240:rate=24:duration=6"]);
        cmd.args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=6"]);
        output(&mut cmd, "[0:v]select='lt(t,2)+gte(t,4.5)',format=yuv420p[video]", 1, 1, false, &args, 24);
        let made = cmd.output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        let mut feed = made.stdout.as_slice();
        let mut ring = ring::Ring::new(60, None);
        let mut seen = vec![];
        while ring.read_fragment(&mut feed).is_ok() {
            let f = ring.newest().unwrap();
            seen.push((f.pictures(), (f.seconds() * 10.0).round() / 10.0));
        }
        assert_eq!(seen, [(24, 1.0), (24, 3.5), (12, 0.5), (24, 1.0)]);
        let dir = tempfile::tempdir().unwrap();
        let clip = crate::media::probe(&ring.snapshot(60).unwrap().save(dir.path()).unwrap()).unwrap();
        assert!(clip.only_changes && clip.fps == 24.0 && (clip.duration - 6.0).abs() < 0.1, "{clip:?}");
        ring.keep(3);
        assert_eq!(ring.stats().0, 3, "the still stretch counts for as long as it lasted");
    }

    #[test]
    fn clock_finds_when_fragments_were_recorded() {
        let mut clock = ring::Clock::new(1000.0);
        assert_eq!(clock.real(2.5), 1002.5, "known from the start");
        let mut at = |from: usize, slip: f64| {
            for k in from..from + 130 {
                let lag = [0.52, 0.45, 0.48, 0.6][k % 4];
                clock.arrived(k as f64, 1000.0 + (k + 1) as f64 + lag + slip);
            }
            clock.real(0.0)
        };
        assert!((at(0, 0.0) - 1000.0).abs() < 1e-6, "the usual delay is not taken for lost time");
        assert!((at(130, 0.2) - 1000.2).abs() < 1e-6, "a clock that slips is followed");
    }

    #[test]
    fn capture_keeps_ahead_of_the_frame_rate() {
        for (refresh, fps, wanted) in
            [(170, 60, 94), (144, 60, 80), (59, 60, 65), (60, 60, 66), (240, 120, 132), (60, 30, 33), (60, 144, 66)]
        {
            assert_eq!(capture_rate(refresh, fps), wanted, "{fps} fps on {refresh} Hz");
        }
    }

    fn seen_on(width: u32, height: u32, size: MaxRes) -> View {
        let screen = crate::desktop::Monitor { name: "Display".into(), handle: 7, x: 0, y: 0, width, height, refresh: 60 };
        View { screen, size, origin: 1000.0, began: Instant::now() }
    }

    fn words(cmd: &Command) -> Vec<String> {
        cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
        &args[args.iter().position(|a| a == flag).unwrap_or_else(|| panic!("no {flag}")) + 1]
    }

    #[test]
    fn a_smaller_picture_is_made_before_anything_else() {
        let cfg = Config::default();
        let enc = fake_encoder(Api::Amf, encoders::Codec::H264);
        let args = |cfg: &Config, route, size| words(&command_for_display(cfg, &enc, 0, route, &seen_on(2560, 1440, size)).0);
        let full = args(&cfg, Route::Gpu, MaxRes::Native);
        assert!(!after(&full, "-filter_complex").contains("resize_mode"));
        for route in [Route::Gpu, Route::Cpu] {
            let small = args(&cfg, route, MaxRes::P1080);
            assert!(after(&small, "-filter_complex").contains(":width=1920:height=1080:resize_mode=scale"));
            assert_eq!(after(&small, "-b:v"), "14929k", "fewer pixels need fewer bits");
        }
        let hdr = args(&cfg, Route::Hdr(200), MaxRes::P1080);
        assert!(after(&hdr, "-i").contains(":width=1920:height=1080:resize_mode=scale"));
        let old = args(&Config { compatibility_capture: true, ..cfg }, Route::Cpu, MaxRes::P1080);
        assert!(after(&old, "-filter_complex").contains("scale=1920:1080"));
    }

    #[test]
    fn steady_timing_is_a_choice() {
        let enc = fake_encoder(Api::Nvenc, encoders::Codec::H264);
        let graph = |steady_fps| {
            let cfg = Config { steady_fps, ..Config::default() };
            after(&words(&command_for_display(&cfg, &enc, 2, Route::Gpu, &seen_on(1920, 1080, MaxRes::Native)).0), "-filter_complex")
                .to_string()
        };
        assert!(graph(false).contains("select=") && !graph(false).contains("fps=60"));
        assert!(!graph(true).contains("select=") && graph(true).contains(",fps=60,"));
    }

    #[test]
    fn amf_recording_keeps_bitrate_and_exports_independent() {
        let cfg = Config::default();
        let enc = Encoder { name: "h264_amf".into(), api: encoders::Api::Amf, codec: encoders::Codec::H264, device: None, compat: false };
        let view = seen_on(2560, 1440, MaxRes::Native);
        let make = |cfg: &Config, allow_gpu| {
            let (cmd, used) = command_for_display(cfg, &enc, 4, if allow_gpu { Route::Gpu } else { Route::Cpu }, &view);
            let gpu = used == Route::Gpu;
            let args = words(&cmd);
            assert_eq!(after(&args, "-b:v"), "26542k");
            assert_eq!(after(&args, "-enc_time_base:v"), "1:60");
            assert_eq!(after(&args, "-g"), "60");
            assert_eq!(after(&args, "-forced_idr"), "1");
            assert_eq!(after(&args, "-quality"), ["speed", "balanced", "quality"][cfg.effort as usize]);
            assert!(args.iter().any(|a| a.contains("[a3]")));
            let graph = after(&args, "-filter_complex");
            assert_eq!(gpu, allow_gpu && !cfg.compatibility_capture);
            assert_eq!(graph.contains("vpp_amf="), gpu);
            assert_eq!(graph.contains("hwdownload"), !gpu && !cfg.compatibility_capture);
            if gpu {
                assert!(graph.contains("colorspace=bt709"));
            }
        };
        make(&cfg, true);
        make(&cfg, false);
        make(&Config { effort: Effort::Balanced, ..cfg.clone() }, true);
        make(&Config { effort: Effort::Quality, ..cfg.clone() }, true);
        make(&Config { compatibility_capture: true, ..cfg }, true);
        let export = encoders::encoder_args(&enc, RateControl::Bitrate { kbps: 26542, two_pass_ok: false }, 60);
        assert!(export.codec.windows(2).any(|w| w == ["-quality", "quality"]) && !export.codec.contains(&"-latency".to_string()));
    }

    #[test]
    fn hdr_is_tried_first_and_never_the_only_way() {
        use encoders::Codec::{H264, Hevc};
        let mut cfg = Config::default();
        let view = seen_on(2560, 1440, MaxRes::Native);
        let routes =
            |cfg: &Config, white| candidates(cfg, &[fake_encoder(Api::Amf, H264)], white).into_iter().map(|(_, r)| r).collect::<Vec<_>>();
        assert_eq!(routes(&cfg, Some(200)), [Route::Hdr(200), Route::Gpu, Route::Cpu]);
        assert_eq!(routes(&cfg, None), [Route::Gpu, Route::Cpu], "normal monitors record like before");
        let args = |cfg: &Config, codec| {
            let (cmd, used) = command_for_display(cfg, &fake_encoder(Api::Amf, codec), 2, Route::Hdr(200), &view);
            assert_eq!(used, Route::Hdr(200));
            words(&cmd).join(" ")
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
        let mut view = seen_on(1920, 1080, MaxRes::Native);
        for api in [Api::Nvenc, Api::Qsv, Api::Amf] {
            for codec in encoders::Codec::ALL {
                let enc = fake_encoder(api, codec);
                for effort in Effort::ALL {
                    let cfg = Config { codec, effort, ..Config::default() };
                    let (cmd, used) = command_for_display(&cfg, &enc, 4, Route::Gpu, &view);
                    let gpu = used == Route::Gpu;
                    let args = words(&cmd);
                    let get = |flag: &str| after(&args, flag);
                    let pick = |light, balanced, quality| [light, balanced, quality][effort as usize];
                    let graph = get("-filter_complex");
                    assert!(gpu && !graph.contains("hwdownload") && graph.contains("bt709"));
                    assert_eq!(get("-c:v"), enc.name);
                    assert_eq!(get("-enc_time_base:v"), "1:60");
                    assert_eq!(get("-g"), "60");
                    match api {
                        Api::Nvenc => {
                            assert_eq!(get("-preset"), pick("p1", "p4", "p5"));
                            assert_eq!(get("-multipass"), pick("disabled", "disabled", "qres"));
                            assert_eq!(get("-forced-idr"), "1");
                            assert!(!args.iter().any(|a| a == "-bf"));
                            if effort != Effort::Quality {
                                assert_eq!(get("-rc-lookahead"), "0");
                            }
                        }
                        Api::Qsv => {
                            assert!(graph.contains("hwmap=derive_device=qsv") && graph.contains("vpp_qsv"));
                            assert_eq!(get("-preset"), pick("veryfast", "fast", "medium"));
                        }
                        _ => {
                            assert!(graph.contains("vpp_amf"));
                            assert_eq!(get("-quality"), pick("speed", "balanced", "quality"));
                            assert_eq!(get("-latency"), if codec == encoders::Codec::Av1 { "lowest_latency" } else { "1" });
                            let saving = Config { full_speed: false, ..cfg.clone() };
                            let slower = words(&command_for_display(&saving, &enc, 4, Route::Gpu, &view).0);
                            assert!(!slower.contains(&"-latency".to_string()), "the driver decides");
                        }
                    }
                    let (fallback, slow) = command_for_display(&cfg, &enc, 4, Route::Cpu, &view);
                    assert!(slow == Route::Cpu && fallback.get_args().any(|a| a.to_string_lossy().contains("hwdownload")));
                }
            }
        }
        view.screen.width = 1919;
        let (_, used) = command_for_display(&Config::default(), &fake_encoder(Api::Nvenc, encoders::Codec::H264), 0, Route::Gpu, &view);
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
            let (mut cmd, used) = command_for_display(&cfg, enc, count, Route::Gpu, &view(&cfg, enc).unwrap().0);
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
