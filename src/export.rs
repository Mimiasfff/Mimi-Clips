use crate::captions::{self, Captions, Strip};
use crate::config::{Ducking, GifDither, GifSettings, NoiseLevel, PressLook, TrackKind};
use crate::effects::{self, Effects, Segments};
use crate::encoders::{self, Codec, Encoder, RateControl};
use crate::hold::Hold;
use crate::image_overlay::{self, ImageOverlay};
use crate::library::Clip;
use crate::media::{Probe, Speed};
use crate::presses::{PressLog, Reel};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Preset {
    Original,
    High,
    Medium,
    Low,
    Target(f64),
    About { mb: f64, most: f64 },
}

impl Preset {
    fn goal(self) -> Option<(f64, f64)> {
        match self {
            Preset::Target(mb) => Some((mb, mb)),
            Preset::About { mb, most } => Some((mb.min(most), most)),
            _ => None,
        }
    }

    fn bpp(&self) -> f64 {
        match self {
            Preset::Medium => 0.055,
            Preset::Low => 0.03,
            _ => 0.09,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Res {
    #[default]
    Source,
    P1440,
    P1080,
    P720,
    P480,
}

impl Res {
    pub const ALL: [Res; 5] = [Res::Source, Res::P1440, Res::P1080, Res::P720, Res::P480];
    pub fn label(self) -> &'static str {
        match self {
            Res::Source => "Source",
            Res::P1440 => "1440p",
            Res::P1080 => "1080p",
            Res::P720 => "720p",
            Res::P480 => "480p",
        }
    }
    fn height(self) -> Option<u32> {
        match self {
            Res::Source => None,
            Res::P1440 => Some(1440),
            Res::P1080 => Some(1080),
            Res::P720 => Some(720),
            Res::P480 => Some(480),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Fps {
    #[default]
    Source,
    F60,
    F30,
}

impl Fps {
    pub const ALL: [Fps; 3] = [Fps::Source, Fps::F60, Fps::F30];
    pub fn label(self) -> &'static str {
        match self {
            Fps::Source => "Source",
            Fps::F60 => "60 fps",
            Fps::F30 => "30 fps",
        }
    }
}

type Placement = (f32, f32, f32, f32);

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CamLayer {
    pub file: PathBuf,
    pub layer: crate::config::WebcamLayer,
}

impl CamLayer {
    pub fn placement(layer: &crate::config::WebcamLayer, w: f32, h: f32) -> Placement {
        use crate::config::Corner;
        let cw = w * layer.size.clamp(0.05, 0.6);
        let ch = (cw / layer.aspect.clamp(0.3, 4.0)).min(h);
        let m = w * 0.02;
        let x = if matches!(layer.corner, Corner::TopLeft | Corner::BottomLeft) { m } else { w - cw - m };
        let y = if matches!(layer.corner, Corner::TopLeft | Corner::TopRight) { m } else { h - ch - m };
        (x.max(0.0), y.max(0.0), cw, ch)
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Denoise {
    pub level: NoiseLevel,
    pub tracks: Vec<usize>,
}

impl Denoise {
    pub fn new(level: NoiseLevel, tracks: Vec<usize>) -> Option<Denoise> {
        (!tracks.is_empty()).then_some(Denoise { level, tracks })
    }

    fn filters(denoise: Option<&Denoise>, i: usize) -> String {
        denoise.filter(|d| d.tracks.contains(&i)).map_or_else(String::new, |d| format!("{},", noise_filter(d.level)))
    }
}

pub fn noise_filter(level: NoiseLevel) -> &'static str {
    match level {
        NoiseLevel::Light => "highpass=f=80,afftdn=nr=12:nf=-50:rf=-60:tn=1",
        NoiseLevel::Medium => {
            "highpass=f=80,afftdn=nr=24:nf=-45:rf=-65:tn=1,agate=threshold=0.0025:ratio=2:range=0.25:attack=10:release=300"
        }
        NoiseLevel::Strong => {
            "highpass=f=100,afftdn=nr=36:nf=-40:rf=-75:tn=1,agate=threshold=0.006:ratio=3:range=0.06:attack=10:release=300"
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Duck {
    pub voices: Vec<usize>,
    pub lowered: Vec<usize>,
    filter: String,
}

impl Duck {
    pub fn new(how: &Ducking, clip: &Clip) -> Option<Duck> {
        let of = |kinds: &[TrackKind]| -> Vec<usize> { kinds.iter().flat_map(|k| clip.tracks_of(*k)).collect() };
        let voices = of(&how.voices);
        let mut lowered = of(&how.lowered);
        lowered.retain(|t| !voices.contains(t));
        Duck::between(how, voices, lowered)
    }

    pub fn between(how: &Ducking, voices: Vec<usize>, lowered: Vec<usize>) -> Option<Duck> {
        if voices.is_empty() || lowered.is_empty() {
            return None;
        }
        let mix = 1.0 - 10f64.powf(-f64::from(how.amount_db.clamp(1, 40)) / 20.0);
        let filter = format!(
            "sidechaincompress=threshold={:.5}:ratio=20:attack={}:release={}:detection=rms:mix={mix:.4}",
            how.sensitivity.threshold(),
            how.attack_ms.clamp(1, 2000),
            how.release_ms.clamp(10, 9000),
        );
        Some(Duck { voices, lowered, filter })
    }
}

pub fn audio_graph(tracks: &[(usize, f32)], denoise: Option<&Denoise>, duck: Option<&Duck>, out: &str) -> String {
    let mut graph = String::new();
    let has = |i: &usize| tracks.iter().any(|(t, _)| t == i);
    let duck = duck.filter(|d| d.voices.iter().any(has) && d.lowered.iter().any(has));
    let voices: Vec<usize> = duck.map_or_else(Vec::new, |d| d.voices.iter().copied().filter(|i| has(i)).collect());
    let lowered: Vec<usize> = duck.map_or_else(Vec::new, |d| d.lowered.iter().copied().filter(|i| has(i)).collect());
    for (i, v) in tracks {
        let clean = Denoise::filters(denoise, *i);
        let gain = v.max(0.0);
        if voices.contains(i) {
            graph.push_str(&format!("[0:a:{i}]{clean}aresample=48000,asplit=2[m{i}][k{i}];[m{i}]volume@t{i}=volume={gain:.3}[t{i}];"));
        } else {
            graph.push_str(&format!("[0:a:{i}]{clean}volume@t{i}=volume={gain:.3},aresample=48000[t{i}];"));
        }
    }
    if let Some(duck) = duck {
        let keys: String = voices.iter().map(|i| format!("[k{i}]")).collect();
        let outs: String = lowered.iter().map(|i| format!("[key{i}]")).collect();
        graph.push_str(&format!(
            "{keys}amix=inputs={}:normalize=0:duration=longest,aformat=channel_layouts=stereo,apad,asplit={}{outs};",
            voices.len(),
            lowered.len()
        ));
        for i in &lowered {
            graph.push_str(&format!("[t{i}]aformat=channel_layouts=stereo[u{i}];[u{i}][key{i}]{}[d{i}];", duck.filter));
        }
    }
    for (i, _) in tracks {
        graph.push_str(&if lowered.contains(i) { format!("[d{i}]") } else { format!("[t{i}]") });
    }
    graph.push_str(&format!("amix=inputs={}:normalize=0:duration=longest{out}", tracks.len()));
    graph
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PressLayer {
    pub log: Arc<PressLog>,
    pub look: PressLook,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Look {
    pub crop: Option<f32>,
    pub webcam: Option<CamLayer>,
    pub presses: Option<PressLayer>,
    pub denoise: Option<Denoise>,
    pub duck: Option<Duck>,
    pub overlays: Vec<ImageOverlay>,
    pub effects: Effects,
    pub captions: Option<Captions>,
}

impl Look {
    fn captions(&self) -> Option<&Captions> {
        self.captions.as_ref().filter(|c| c.is_seen())
    }

    fn is_plain(&self) -> bool {
        self.crop.is_none()
            && self.captions().is_none()
            && self.webcam.is_none()
            && self.presses.is_none()
            && self.denoise.is_none()
            && self.duck.is_none()
            && self.overlays.is_empty()
            && self.effects.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ExportSettings {
    pub look: Look,
    pub preset: Preset,
    pub res: Res,
    pub fps: Fps,
    pub codec: Codec,
    pub encoder_key: String,
    pub audio_kbps: u32,
    pub name: String,
    pub gif: Option<GifSettings>,
    pub keep_hdr: bool,
    pub gentle: bool,
    pub exact: bool,
}

impl ExportSettings {
    pub fn keeps_hdr(&self, probe: &Probe) -> bool {
        let look = &self.look;
        let plain = look.webcam.is_none()
            && look.presses.is_none()
            && look.overlays.is_empty()
            && look.effects.is_empty()
            && look.captions().is_none();
        self.keep_hdr && probe.hdr.is_some() && self.codec != Codec::H264 && self.gif.is_none() && plain
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Edit {
    pub segments: Vec<(f64, f64, Speed)>,
    pub volumes: Vec<f32>,
    pub settings: ExportSettings,
}

impl Edit {
    pub fn whole(probe: &Probe, settings: ExportSettings) -> Edit {
        Edit { segments: vec![(0.0, probe.duration, Speed::Normal)], volumes: vec![1.0; probe.audio_streams], settings }
    }

    pub fn seconds(&self) -> f64 {
        length(&self.segments)
    }
}

pub fn length(segments: &Segments) -> f64 {
    segments.iter().map(|(a, b, s)| (b - a) / s.rate()).sum()
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub look: Look,
    pub hdr: Option<u32>,
    pub keep_hdr: bool,
    pub gif: Option<GifSettings>,
    pub copy: bool,
    pub source: (u32, u32),
    pub source_fps: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub video_kbps: u32,
    pub audio_kbps: u32,
    pub duration: f64,
    pub est_bytes: u64,
    pub limit_bytes: Option<u64>,
    pub gentle: bool,
    pub names: Vec<String>,
}

impl Plan {
    pub fn summary(&self) -> String {
        if self.copy {
            return format!("{}p{:.0} · lossless cut", self.height, self.fps);
        }
        format!("{}p{:.0} · {:.1} Mbps", self.height, self.fps, self.video_kbps as f64 / 1000.0)
    }
}

pub fn even(x: f64) -> u32 {
    ((x.round() as u32) & !1).max(2)
}

fn dims(probe: &Probe, h: Option<u32>) -> (u32, u32) {
    match h {
        Some(h) if h < probe.height => {
            let w = probe.width as f64 * h as f64 / probe.height as f64;
            (even(w), h)
        }
        _ => (probe.width & !1, probe.height & !1),
    }
}

pub fn fitting(probe: &Probe, kbps: f64, fps: f64, codec_eff: f64) -> (u32, u32) {
    let sizes = [1440, 1080, 720, 540, 480, 360].map(|h| dims(probe, Some(h)));
    let enough = |(w, h): &(u32, u32)| kbps * 1000.0 / (f64::from(*w) * f64::from(*h) * fps) / codec_eff >= 0.045;
    sizes.into_iter().find(enough).unwrap_or(sizes[5])
}

fn gif_plan(s: &ExportSettings, gif: &GifSettings, probe: &Probe, base: Plan) -> Plan {
    let (sw, sh) = if s.look.crop.is_some() { (1080, 1920) } else { (probe.width, probe.height) };
    let width = even(f64::from(gif.width.clamp(80, 1920).min(sw)));
    let height = even(f64::from(width) * f64::from(sh) / f64::from(sw.max(1)));
    let fps = f64::from(gif.fps.clamp(5, 50)).min(base.fps);
    let limit = (gif.limit_mb > 0).then(|| u64::from(gif.limit_mb) * 1_000_000);
    let est = (f64::from(width) * f64::from(height) * fps * base.duration * 0.45) as u64;
    Plan {
        gif: Some(gif.clone()),
        copy: false,
        width,
        height,
        fps,
        video_kbps: 0,
        audio_kbps: 0,
        est_bytes: limit.map_or(est, |l| est.min(l)),
        limit_bytes: limit,
        ..base
    }
}

pub fn plan(s: &ExportSettings, probe: &Probe, file_size: u64, segments: &Segments, volumes: &[f32], codec_eff: f64) -> Plan {
    let duration = length(segments).max(0.05);
    let has_audio = volumes.iter().any(|v| *v > 0.001);
    let untouched_audio = volumes.iter().all(|v| (*v - 1.0).abs() < 0.001);
    let src_fps = if probe.fps > 0.0 { probe.fps } else { 60.0 };
    let mut fps = match s.fps {
        Fps::Source => src_fps,
        Fps::F60 => src_fps.min(60.0),
        Fps::F30 => src_fps.min(30.0),
    };
    let (mut w, mut h) = if s.look.crop.is_some() { (1080, 1920) } else { dims(probe, s.res.height()) };
    let base = Plan {
        look: s.look.clone(),
        hdr: probe.hdr,
        keep_hdr: s.keeps_hdr(probe),
        gif: None,
        copy: false,
        source: (probe.width, probe.height),
        source_fps: src_fps,
        width: w,
        height: h,
        fps,
        video_kbps: 0,
        audio_kbps: 0,
        duration,
        est_bytes: 0,
        limit_bytes: None,
        gentle: s.gentle,
        names: probe.audio_titles.clone(),
    };

    if let Some(gif) = &s.gif {
        return gif_plan(s, gif, probe, Plan { fps: src_fps, ..base });
    }

    if s.preset == Preset::Original
        && segments.len() == 1
        && segments[0].2 == Speed::Normal
        && !(s.exact && segments[0].0 > 0.01)
        && s.look.is_plain()
        && untouched_audio
        && s.res == Res::Source
        && s.fps == Fps::Source
    {
        let frac = duration / probe.duration.max(0.05);
        return Plan {
            look: Look::default(),
            copy: true,
            video_kbps: (probe.bitrate / 1000) as u32,
            est_bytes: (file_size as f64 * frac.min(1.0)) as u64,
            ..base
        };
    }

    let audio_kbps = if has_audio { s.audio_kbps } else { 0 };
    let src_kbps = (probe.bitrate as f64 / 1000.0).max(1000.0);

    if let Some((mb, most)) = s.preset.goal() {
        let limit = (most * 1e6) as u64;
        let budget_kbps = mb * 1e6 * 8.0 * 0.95 / duration / 1000.0;
        let a = if has_audio && budget_kbps < 1200.0 { 64.0 } else { audio_kbps as f64 };
        let v = (budget_kbps - a).max(150.0);
        if s.res == Res::Source && s.look.crop.is_none() {
            (w, h) = fitting(probe, v, fps, codec_eff);
        }
        if s.fps == Fps::Source && fps > 30.0 && v * 1000.0 / (w as f64 * h as f64 * fps) / codec_eff < 0.03 {
            fps = 30.0;
        }
        let v = v.min(src_kbps * 1.1);
        let est = ((v + a) * 1000.0 / 8.0 * duration) as u64;
        return Plan {
            width: w,
            height: h,
            fps,
            video_kbps: v as u32,
            audio_kbps: a as u32,
            est_bytes: est.min(limit),
            limit_bytes: Some(limit),
            ..base
        };
    }

    let pixels = w as f64 * h as f64;
    let v = if s.preset == Preset::Original {
        src_kbps * pixels / (probe.width as f64 * probe.height as f64).max(1.0)
    } else {
        (pixels * fps * s.preset.bpp() * codec_eff / 1000.0).min(src_kbps)
    }
    .max(300.0);
    Plan { video_kbps: v as u32, audio_kbps, est_bytes: ((v + audio_kbps as f64) * 1000.0 / 8.0 * duration) as u64, ..base }
}

#[derive(Clone, Debug, Default)]
pub struct JobStatus {
    pub progress: f32,
    pub stage: String,
    pub done: Option<Result<(PathBuf, u64), String>>,
    pub note: Option<String>,
}

pub struct Job {
    pub status: Arc<Mutex<JobStatus>>,
    cancel: Arc<AtomicBool>,
}

impl Job {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn progress(&self) -> f32 {
        self.status.hold().progress
    }

    pub fn done(&self) -> Option<Result<(PathBuf, u64), String>> {
        self.status.hold().done.clone()
    }
}

pub struct JobInput {
    pub src: PathBuf,
    pub out: PathBuf,
    pub plan: Plan,
    pub segments: Vec<(f64, f64, Speed)>,
    pub volumes: Vec<f32>,
    pub encoder: Option<Encoder>,
    pub fallback: Option<Encoder>,
}

pub fn partial_path(out: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let ext = out.extension().map_or_else(|| "mp4".into(), |e| e.to_string_lossy().into_owned());
    out.with_file_name(format!(".mimiclip-{}-{id}.partial.{ext}", std::process::id()))
}

#[cfg(windows)]
fn finish_export(part: &Path, destination: &Path) -> Result<(), String> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    if unsafe { MoveFileW(crate::desktop::wide(part).as_ptr(), crate::desktop::wide(destination).as_ptr()) } != 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.kind() == std::io::ErrorKind::AlreadyExists {
        Err("Another file already has that name. Choose a different export name.".into())
    } else {
        Err(format!("Couldn't save the export: {error}"))
    }
}

#[cfg(unix)]
fn finish_export(part: &Path, destination: &Path) -> Result<(), String> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, part, CWD, destination, RenameFlags::NOREPLACE).map_err(|error| {
        if error == rustix::io::Errno::EXIST {
            "Another file already has that name. Choose a different export name.".into()
        } else {
            format!("Couldn't save the export: {error}")
        }
    })
}

pub fn is_partial(p: &Path) -> bool {
    let name = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix(".mimiclip-"));
    name.and_then(|n| n.split_once(".partial.")).is_some_and(|(_, ext)| matches!(ext, "mp4" | "gif" | "mkv" | "mov"))
}

pub struct Work {
    status: Arc<Mutex<JobStatus>>,
    cancel: Arc<AtomicBool>,
    ctx: eframe::egui::Context,
}

pub fn run(ctx: eframe::egui::Context, make: impl FnOnce(&Work) -> Result<(PathBuf, u64), String> + Send + 'static) -> Job {
    let status = Arc::new(Mutex::new(JobStatus { stage: "Starting…".into(), ..Default::default() }));
    let cancel = Arc::new(AtomicBool::new(false));
    let work = Work { status: status.clone(), cancel: cancel.clone(), ctx };
    thread::spawn(move || {
        let start = Instant::now();
        let res = make(&work);
        match &res {
            Ok((_, bytes)) => crate::diagnostics::info("Export", format!("Saved {} bytes in {} ms", bytes, start.elapsed().as_millis())),
            Err(_) if work.cancelled() => crate::diagnostics::info("Export", "Cancelled"),
            Err(e) => crate::diagnostics::error("Export", crate::diagnostics::failure(e)),
        }
        let mut s = work.status.hold();
        s.done = Some(res);
        s.progress = 1.0;
        work.ctx.request_repaint();
    });
    Job { status, cancel }
}

pub fn launch(out: PathBuf, ctx: eframe::egui::Context, make: impl FnOnce(&Work, &Path) -> Result<u64, String> + Send + 'static) -> Job {
    run(ctx, move |work| {
        let part = Scratch(partial_path(&out));
        out.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(|e| e.to_string())?;
        let size = make(work, &part.0)?;
        finish_export(&part.0, &out)?;
        Ok((out, size))
    })
}

pub fn start(input: JobInput, ctx: eframe::egui::Context) -> Job {
    crate::diagnostics::info(
        "Export",
        format!(
            "{} segments | {} x {} | {:.2} FPS | {:.1} s | lossless={} | gif={}",
            input.segments.len(),
            input.plan.width,
            input.plan.height,
            input.plan.fps,
            input.plan.duration,
            input.plan.copy,
            input.plan.gif.is_some()
        ),
    );
    launch(input.out.clone(), ctx, move |on, part| {
        let input = JobInput { out: part.to_path_buf(), ..input };
        Run { input, on, buttons: OnceLock::new(), captions: OnceLock::new(), simple_audio: AtomicBool::new(false) }.export()
    })
}

pub fn keep_names(cmd: &mut Command, tracks: &[String]) {
    for (i, name) in tracks.iter().enumerate().filter(|(_, name)| !name.is_empty()) {
        cmd.arg(format!("-metadata:s:a:{i}")).arg(format!("title={name}"));
    }
}

pub fn output_size(path: &Path) -> Result<u64, String> {
    let bytes = std::fs::metadata(path).map_err(|e| format!("Cannot read encoded file: {e}"))?.len();
    if bytes == 0 {
        return Err("The encoder returned an empty file.".into());
    }
    Ok(bytes)
}

pub fn scratch_file(kind: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let _ = std::fs::create_dir_all(crate::config::cache_dir());
    crate::config::cache_dir().join(format!("{kind}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}

struct LayerInput {
    label: String,
    place: Placement,
}

fn video_chain(
    input: &str,
    plan: &Plan,
    segments: &Segments,
    filter_tail: &str,
    layers: &[LayerInput],
    captions: Option<&LayerInput>,
) -> String {
    let look = &plan.look;
    let (mut chain, from) = effects::hide_filters(input.to_string(), &look.effects.hides, segments, plan.source, plan.source_fps);
    chain.push_str(&from);
    if let Some(x) = look.crop {
        chain.push_str(&format!("crop=trunc(ih*9/32)*2:ih:(iw-ow)*{x:.6}:0,"));
    }
    let light = match plan.hdr {
        Some(_) if plan.keep_hdr => crate::hdr::to_hdr10().to_string(),
        white => crate::hdr::to_normal(white),
    };
    match effects::zoom_filter(&look.effects.zooms, segments, plan.width, plan.height, plan.fps) {
        Some(zoom) => chain.push_str(&(light + &zoom)),
        None => chain.push_str(&format!("scale={}:{}:flags=lanczos,{light}setsar=1,fps={:.3}", plan.width, plan.height, plan.fps)),
    }
    for (i, layer) in layers.iter().enumerate() {
        let (x, y, w, h) = layer.place;
        chain.push_str(&format!(
            "[bl{i}];{}scale={}:{}:flags=bicubic,setsar=1[ly{i}];[bl{i}][ly{i}]overlay=x={}:y={}:eof_action=pass",
            layer.label,
            even(f64::from(w)),
            even(f64::from(h)),
            x.round() as i32,
            y.round() as i32
        ));
    }
    for (i, overlay) in look.overlays.iter().enumerate() {
        let (left, top, w, h) = image_overlay::placement(overlay, plan.width as f32, plan.height as f32);
        let (ew, eh) = (even(f64::from(w)), even(f64::from(h)));
        let x = (left + w / 2.0 - ew as f32 / 2.0).round() as i32;
        let y = (top + h / 2.0 - eh as f32 / 2.0).round() as i32;
        let alpha = overlay.opacity.clamp(0.0, 1.0);
        chain.push_str(&format!(
            "[b{i}];[{}:v]scale={ew}:{eh}:flags=lanczos,format=rgba,colorchannelmixer=aa={alpha:.3}[o{i}];[b{i}][o{i}]overlay=x={x}:y={y}:eof_action=repeat",
            i + 1
        ));
    }
    if let Some(LayerInput { label, place: (_, y, w, h) }) = captions {
        chain.push_str(&format!(
            "[bc];{label}scale={}:{}:flags=lanczos,setsar=1[lc];[bc][lc]overlay=x=0:y={}:eof_action=pass",
            even(f64::from(*w)),
            even(f64::from(*h)),
            y.round() as i32
        ));
    }
    if !filter_tail.is_empty() {
        chain.push(',');
        chain.push_str(filter_tail);
    }
    chain
}

struct Graph {
    filters: String,
    audio: bool,
}

const STALLED: &str = "The encoder stopped responding.";
const MOST_INPUTS: usize = 6;
const STALL_AFTER: Duration = Duration::from_secs(180);

struct Layer {
    file: PathBuf,
    place: Placement,
    whole_clip: bool,
}

pub struct Scratch(pub PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct Run<'a> {
    input: JobInput,
    on: &'a Work,
    buttons: OnceLock<Scratch>,
    captions: OnceLock<Strip>,
    simple_audio: AtomicBool,
}

impl Work {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn set(&self, stage: impl Into<String>, progress: f32) {
        let mut s = self.status.hold();
        s.stage = stage.into();
        s.progress = progress;
        self.ctx.request_repaint();
    }

    pub fn note(&self, note: String) {
        self.status.hold().note = Some(note);
    }

    pub fn with_encoder(
        &self,
        first: &Encoder,
        fallback: Option<&Encoder>,
        make: impl Fn(&Encoder) -> Result<(), String>,
    ) -> Result<(), String> {
        let result = match make(first) {
            Err(e) if e == STALLED && !self.cancelled() => make(first),
            r => r,
        };
        match (result, fallback.filter(|f| f.key() != first.key())) {
            (Err(_), Some(other)) if !self.cancelled() => {
                self.note(format!("{} failed, using {} instead.", first.label(), other.label()));
                crate::diagnostics::warn("Export", format!("{} failed, retrying with {}", first.label(), other.label()));
                make(other)
            }
            (r, _) => r,
        }
    }
}

impl Run<'_> {
    fn export(&self) -> Result<u64, String> {
        let input = &self.input;
        if input.plan.copy {
            return self.cut();
        }
        if let Some(missing) = input.plan.look.overlays.iter().find(|o| !o.image.is_file()) {
            return Err(format!("The picture \u{201c}{}\u{201d} is missing. Remove it under Images and add it again.", missing.label));
        }
        if let Some(presses) = &input.plan.look.presses {
            let _ = self.buttons.set(self.draw_buttons(presses)?);
        }
        if let Some(captions) = input.plan.look.captions() {
            self.on.set("Drawing the captions…", 0.0);
            let size = (input.plan.width, input.plan.height);
            if let Some(strip) = captions::strip(captions, &input.segments, size, scratch_file("captions"), || self.on.cancelled())? {
                let _ = self.captions.set(strip);
            }
        }
        if let Some(gif) = &input.plan.gif { self.gif(gif) } else { self.video() }
    }

    fn draw_buttons(&self, presses: &PressLayer) -> Result<Scratch, String> {
        self.on.set("Drawing the buttons…", 0.0);
        let (plan, segments) = (&self.input.plan, &self.input.segments);
        let (_, _, w, h) = presses.log.board().place(&presses.look, plan.width as f32, plan.height as f32);
        let (w, h) = (even(f64::from(w)), even(f64::from(h)));
        let fps = plan.source_fps.clamp(10.0, 60.0);
        let (from, to) = (segments[0].0, segments[segments.len() - 1].1);
        let file = Scratch(scratch_file("buttons").with_extension("mkv"));
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}")]);
        cmd.args(["-r", &format!("{fps:.3}"), "-i", "pipe:0", "-c:v", "ffv1", "-pix_fmt", "bgra"]).arg(&file.0);
        let failed = |e: std::io::Error| format!("The buttons couldn't be drawn: {e}");
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(failed)?;
        let mut pipe = std::io::BufWriter::new(child.stdin.take().ok_or("The buttons couldn't be drawn.")?);
        let mut reel = Reel::new(&presses.log, &presses.look, w, h);
        let frames = ((to - from) * fps).ceil() as u64 + 1;
        let mut sent = Ok(());
        for i in 0..frames {
            if self.on.cancelled() {
                break;
            }
            sent = pipe.write_all(reel.frame(from + i as f64 / fps));
            if sent.is_err() {
                break;
            }
        }
        drop(pipe);
        let ended = child.wait().map_err(failed)?;
        if self.on.cancelled() {
            return Err("Export cancelled.".into());
        }
        sent.map_err(failed)?;
        if ended.success() { Ok(file) } else { Err("The buttons couldn't be drawn.".into()) }
    }

    fn layers(&self, plan: &Plan) -> Vec<Layer> {
        let (w, h) = (plan.width as f32, plan.height as f32);
        let cam =
            plan.look.webcam.iter().map(|c| Layer { file: c.file.clone(), place: CamLayer::placement(&c.layer, w, h), whole_clip: true });
        let buttons = plan.look.presses.iter().zip(self.buttons.get()).map(|(p, file)| Layer {
            file: file.0.clone(),
            place: p.log.board().place(&p.look, w, h),
            whole_clip: false,
        });
        cam.chain(buttons).collect()
    }

    fn cut(&self) -> Result<u64, String> {
        let input = &self.input;
        self.on.set("Cutting (lossless)…", 0.1);
        let (a, b, _) = input.segments[0];
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-ss", &format!("{a:.3}")]);
        cmd.arg("-i").arg(&input.src);
        cmd.args(["-t", &format!("{:.3}", b - a), "-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero", "-movflags", "+faststart"]);
        keep_names(&mut cmd, &input.plan.names);
        cmd.arg(&input.out);
        self.on.ffmpeg(cmd, input.plan.duration, 0.1, 1.0)?;
        output_size(&input.out)
    }

    fn video(&self) -> Result<u64, String> {
        let mut enc = self.input.encoder.clone().ok_or("No encoder available for this codec.")?;
        let mut plan = self.input.plan.clone();
        let mut retries = 0;
        for attempt in 0..4 {
            crate::diagnostics::detail("Export", format!("Attempt {} | {} | {} kbps", attempt + 1, enc.label(), plan.video_kbps));
            let res = self.encode(&plan, &enc, attempt);
            if self.on.cancelled() {
                return Err("Export cancelled.".into());
            }
            match res {
                Ok(()) => {
                    let size = output_size(&self.input.out)?;
                    let Some(limit) = plan.limit_bytes.filter(|l| size > *l) else { return Ok(size) };
                    if retries >= 2 {
                        return Err(format!(
                            "Export is still {} after two retries. Trim the clip or raise the {} size limit.",
                            crate::media::human_size(size),
                            crate::media::human_size(limit)
                        ));
                    }
                    retries += 1;
                    let ratio = limit as f64 / size as f64 * 0.95;
                    plan.video_kbps = ((plan.video_kbps as f64 * ratio) as u32).max(100);
                    self.on.note(format!("{} was over the limit, re-encoding smaller…", crate::media::human_size(size)));
                }
                Err(e) if e == STALLED && !self.simple_audio.swap(true, Ordering::Relaxed) => {
                    crate::diagnostics::warn("Export", "The encoder stalled, retrying with the simpler audio coder");
                    self.on.note("The encoder got stuck, trying again…".into());
                }
                Err(e) => {
                    let Some(fb) = self.input.fallback.as_ref().filter(|f| f.key() != enc.key()) else { return Err(e) };
                    self.on.note(format!("{} failed, using {} instead.", enc.label(), fb.label()));
                    crate::diagnostics::warn("Export", format!("{} failed, retrying with {}", enc.label(), fb.label()));
                    enc = fb.clone();
                }
            }
        }
        Err("The export failed with every encoder MimiClip tried.".into())
    }

    fn gif(&self, gif: &GifSettings) -> Result<u64, String> {
        let palette = Scratch(scratch_file("gif-palette").with_extension("png"));
        let mut plan = self.input.plan.clone();
        let mut result = Err("The GIF couldn't be made.".to_string());
        for attempt in 0..5 {
            result = self.gif_pass(gif, &plan, &palette.0, attempt);
            let (Ok(size), Some(limit)) = (&result, plan.limit_bytes) else { break };
            if *size <= limit {
                break;
            }
            let ratio = (limit as f64 / *size as f64).sqrt() * 0.94;
            let width = even(f64::from(plan.width) * ratio);
            if width < 96 || attempt == 4 {
                result = Err(format!(
                    "This GIF doesn't fit in {}. Trim it, lower the frame rate or raise the size limit.",
                    crate::media::human_size(limit)
                ));
                break;
            }
            self.on.note(format!("{} was over the limit, making it {width} pixels wide…", crate::media::human_size(*size)));
            plan.height = even(f64::from(plan.height) * f64::from(width) / f64::from(plan.width));
            plan.width = width;
        }
        result
    }

    fn gif_pass(&self, gif: &GifSettings, plan: &Plan, palette: &Path, attempt: u32) -> Result<u64, String> {
        let stage = if attempt == 0 { "Picking colours…" } else { "Trying a smaller size…" };
        self.on.set(stage, 0.0);
        let colors = gif.colors.clamp(8, 256);
        let drawn_on = self.captions.get().is_some() || !plan.look.overlays.is_empty() || !self.layers(plan).is_empty();
        let counted = if drawn_on { "full" } else { "diff" };
        let first = self.graph(plan, &format!("palettegen=max_colors={colors}:stats_mode={counted}"), false);
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
        self.add_inputs(&mut cmd, plan);
        cmd.args(["-filter_complex", &first.filters, "-map", "[vout]", "-frames:v", "1", "-update", "1"]).arg(palette);
        self.on.ffmpeg(cmd, plan.duration, 0.0, 0.4)?;

        self.on.set("Making the GIF…", 0.4);
        let inputs = self.captions_input(plan) + usize::from(self.captions.get().is_some());
        let dither = match gif.dither {
            GifDither::None => "none",
            GifDither::Pattern => "bayer:bayer_scale=3",
            GifDither::Smooth => "sierra2_4a",
        };
        let second = self.graph(plan, &format!("null[gx];[gx][{inputs}:v]paletteuse=dither={dither}:diff_mode=rectangle"), false);
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
        self.add_inputs(&mut cmd, plan);
        cmd.arg("-i").arg(palette);
        cmd.args(["-filter_complex", &second.filters, "-map", "[vout]", "-loop", if gif.repeat { "0" } else { "-1" }]).arg(&self.input.out);
        self.on.ffmpeg(cmd, plan.duration, 0.4, 1.0)?;
        output_size(&self.input.out)
    }

    fn far_apart(&self) -> bool {
        let segments = &self.input.segments;
        let span = segments[segments.len() - 1].1 - segments[0].0;
        let kept: f64 = segments.iter().map(|(a, b, _)| b - a).sum();
        (2..=MOST_INPUTS).contains(&segments.len()) && span - kept > kept.max(5.0)
    }

    fn captions_input(&self, plan: &Plan) -> usize {
        let parts = if self.far_apart() { self.input.segments.len() } else { 0 };
        1 + plan.look.overlays.len() + self.layers(plan).len() + parts
    }

    fn single(&self) -> bool {
        self.input.segments.len() == 1 && self.input.segments[0].2 == Speed::Normal
    }

    fn graph(&self, plan: &Plan, tail: &str, with_audio: bool) -> Graph {
        let segments = &self.input.segments;
        let audible: Vec<(usize, f32)> =
            if with_audio { self.input.volumes.iter().copied().enumerate().filter(|(_, v)| *v > 0.001).collect() } else { Vec::new() };
        let audio = !audible.is_empty();
        let first_layer = 1 + plan.look.overlays.len();
        let layers = self.layers(plan);
        let captions = self.captions.get().map(|strip| {
            let (w, h) = (plan.width as f32, plan.height as f32);
            LayerInput { label: format!("[{}:v]", self.captions_input(plan)), place: (0.0, strip.top * h, w, strip.height * h) }
        });
        let mut fc = String::new();
        if audio {
            fc.push_str(&audio_graph(&audible, plan.look.denoise.as_ref(), plan.look.duck.as_ref(), "[amix];"));
        }
        if self.single() {
            let layers: Vec<LayerInput> = layers
                .into_iter()
                .enumerate()
                .map(|(i, l)| LayerInput { label: format!("[{}:v]", first_layer + i), place: l.place })
                .collect();
            fc.push_str(&video_chain("[0:v:0]", plan, segments, tail, &layers, captions.as_ref()));
            fc.push_str("[vout]");
            if audio {
                fc.push_str(";[amix]anull[aout]");
            }
            return Graph { filters: fc, audio };
        }
        let n = segments.len();
        let first = segments[0].0;
        let local: Vec<(f64, f64, Speed)> = segments.iter().map(|(a, b, s)| (a - first, b - first, *s)).collect();
        let cut = |input: &str, tag: &str| {
            let split: String = (0..n).map(|i| format!("[{tag}s{i}]")).collect();
            let mut out = format!("{input}split={n}{split};");
            for (i, (a, b, speed)) in local.iter().enumerate() {
                out.push_str(&format!("[{tag}s{i}]trim=start={a:.3}:end={b:.3},{}[{tag}{i}];", speed.pictures(plan.fps)));
            }
            out
        };
        if self.far_apart() {
            let base = first_layer + layers.len();
            for (i, (a, b, speed)) in local.iter().enumerate() {
                fc.push_str(&format!("[{}:v:0]trim=end={:.3},{}[v{i}];", base + i, b - a, speed.pictures(plan.fps)));
            }
        } else {
            fc.push_str(&cut("[0:v:0]", "v"));
        }
        if audio {
            let split: String = (0..n).map(|i| format!("[as{i}]")).collect();
            fc.push_str(&format!("[amix]asplit={n}{split};"));
            for (i, (a, b, speed)) in local.iter().enumerate() {
                fc.push_str(&format!(
                    "[as{i}]atrim=start={a:.3}:end={b:.3},asetpts=PTS-STARTPTS{},apad,atrim=duration={:.6}[a{i}];",
                    speed.audio(),
                    (b - a) / speed.rate()
                ));
            }
        }
        let mut inputs = Vec::new();
        for (l, layer) in layers.into_iter().enumerate() {
            let tag = format!("c{l}x");
            fc.push_str(&cut(&format!("[{}:v]", first_layer + l), &tag));
            let parts: String = (0..n).map(|i| format!("[{tag}{i}]")).collect();
            fc.push_str(&format!("{parts}concat=n={n}:v=1:a=0[layer{l}];"));
            inputs.push(LayerInput { label: format!("[layer{l}]"), place: layer.place });
        }
        let parts: String = (0..n).map(|i| if audio { format!("[v{i}][a{i}]") } else { format!("[v{i}]") }).collect();
        fc.push_str(&format!("{parts}concat=n={n}:v=1:a={}[vc]{};", u8::from(audio), if audio { "[aout]" } else { "" }));
        fc.push_str(&video_chain("[vc]", plan, segments, tail, &inputs, captions.as_ref()));
        fc.push_str("[vout]");
        Graph { filters: fc, audio }
    }

    fn add_inputs(&self, cmd: &mut Command, plan: &Plan) {
        let (from, to) = (self.input.segments[0].0, self.input.segments[self.input.segments.len() - 1].1);
        let window = |cmd: &mut Command| {
            cmd.args(["-ss", &format!("{from:.3}"), "-t", &format!("{:.3}", to - from)]);
        };
        let apart = self.far_apart();
        window(cmd);
        if apart {
            cmd.arg("-vn");
        } else if plan.gentle {
            cmd.args(["-readrate", "1"]);
        }
        cmd.arg("-i").arg(&self.input.src);
        for overlay in &plan.look.overlays {
            cmd.arg("-i").arg(&overlay.image);
        }
        for layer in self.layers(plan) {
            if layer.whole_clip {
                window(cmd);
            }
            cmd.arg("-i").arg(layer.file);
        }
        for (a, b, _) in self.input.segments.iter().filter(|_| apart) {
            cmd.args(["-ss", &format!("{a:.3}"), "-t", &format!("{:.3}", b - a + 0.5), "-an"]);
            if plan.gentle {
                cmd.args(["-readrate", "1"]);
            }
            cmd.arg("-i").arg(&self.input.src);
        }
        if let Some(strip) = self.captions.get() {
            cmd.args(["-f", "concat", "-safe", "0", "-i"]).arg(&strip.list);
        }
    }

    fn encode(&self, plan: &Plan, enc: &Encoder, attempt: u32) -> Result<(), String> {
        let two_pass = plan.limit_bytes.is_some() && enc.name == "libx264";
        let mut args = encoders::encoder_args(
            enc,
            RateControl::Bitrate { kbps: plan.video_kbps, two_pass_ok: two_pass },
            plan.fps.round().max(1.0) as u32,
        );
        if plan.keep_hdr {
            encoders::keep_hdr(enc, &mut args);
        }
        let two_pass = two_pass && args.supports_two_pass;
        let graph = self.graph(plan, &args.filter_tail, true);
        let passlog = scratch_file("x264pass");
        let passes: &[Option<u8>] = if two_pass { &[Some(1), Some(2)] } else { &[None] };
        let count = passes.len() as f32;
        let mut result = Ok(());
        for (pi, pass) in passes.iter().enumerate() {
            let label = match (pass, attempt) {
                (Some(1), _) => "Analysing (pass 1/2)…".to_string(),
                (Some(_), _) => "Encoding (pass 2/2)…".to_string(),
                (None, 0) => format!("Encoding with {}…", enc.label()),
                (None, _) => format!("Re-encoding with {}…", enc.label()),
            };
            self.on.status.hold().stage = label;
            let mut cmd = enc.command();
            cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
            cmd.args(&args.global);
            self.add_inputs(&mut cmd, plan);
            cmd.args(["-filter_complex", &graph.filters, "-map", "[vout]"]);
            cmd.args(&args.codec);
            if let Some(p) = pass {
                cmd.args(["-pass", &p.to_string(), "-passlogfile"]).arg(&passlog);
            }
            if graph.audio {
                cmd.args(["-map", "[aout]", "-c:a", "aac", "-b:a", &format!("{}k", plan.audio_kbps.max(32)), "-ac", "2"]);
                if self.simple_audio.load(Ordering::Relaxed) {
                    cmd.args(["-aac_coder", "fast"]);
                }
            }
            if *pass == Some(1) {
                cmd.args(["-f", "null", "-"]);
            } else {
                cmd.args(["-metadata", "description=", "-movflags", "+faststart"]).arg(&self.input.out);
            }
            result = self.on.ffmpeg(cmd, plan.duration, pi as f32 / count, (pi + 1) as f32 / count);
            if result.is_err() {
                break;
            }
        }
        if two_pass {
            for ext in ["-0.log", "-0.log.mbtree", "-0.log.temp", "-0.log.mbtree.temp"] {
                let _ = std::fs::remove_file(format!("{}{ext}", passlog.display()));
            }
        }
        result
    }
}

impl Work {
    pub fn ffmpeg(&self, mut cmd: Command, duration: f64, lo: f32, hi: f32) -> Result<(), String> {
        cmd.args(["-progress", "pipe:1", "-nostats"]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("Could not run ffmpeg: {e}"))?;
        let out = child.stdout.take().unwrap();
        let err = child.stderr.take().unwrap();
        let errors = thread::spawn(move || crate::process::everything(err));
        let (mut reached, mut moved, mut stalled) = (0.0, Instant::now(), false);
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            stalled = reached > 0.0 && moved.elapsed() > STALL_AFTER;
            if self.cancelled() || stalled {
                let _ = child.kill();
                break;
            }
            if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
                if us > reached {
                    (reached, moved) = (us, Instant::now());
                }
                let f = (us / 1e6 / duration).clamp(0.0, 1.0) as f32;
                self.status.hold().progress = lo + (hi - lo) * f;
                self.ctx.request_repaint();
            }
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        let errors = errors.join().unwrap_or_default();
        if self.cancelled() {
            return Err("Export cancelled.".into());
        }
        if stalled {
            return Err(STALLED.into());
        }
        if status.success() { Ok(()) } else { Err(errors.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("ffmpeg failed").to_string()) }
    }
}

pub fn output_path(clips_dir: &Path, name: &str, ext: &str) -> PathBuf {
    let dir = clips_dir.join(crate::library::EXPORTS_DIR);
    crate::library::unique_path(&dir, &crate::game::sanitize(name), ext)
}

#[cfg(test)]
mod tests;
