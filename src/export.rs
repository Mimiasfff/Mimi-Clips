use crate::config::NoiseLevel;
use crate::encoders::{self, Codec, Encoder, RateControl};
use crate::image_overlay::{self, ImageOverlay};
use crate::media::Probe;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Preset {
    Original,
    High,
    Medium,
    Low,
    Target(f64),
}

impl Preset {
    fn bpp(&self) -> f64 {
        match self {
            Preset::High => 0.09,
            Preset::Medium => 0.055,
            Preset::Low => 0.03,
            _ => 0.09,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Res {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fps {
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

/// A webcam drawn over the video, from the file saved with the clip.
#[derive(Clone, Debug, PartialEq)]
pub struct CamLayer {
    pub file: PathBuf,
    pub layer: crate::config::WebcamLayer,
}

impl CamLayer {
    /// Left, top, width and height in a `w` by `h` frame.
    pub fn placement(layer: &crate::config::WebcamLayer, w: f32, h: f32) -> (f32, f32, f32, f32) {
        use crate::config::Corner;
        let cw = w * layer.size.clamp(0.05, 0.6);
        let ch = (cw / layer.aspect.clamp(0.3, 4.0)).min(h);
        let m = w * 0.02;
        let x = if matches!(layer.corner, Corner::TopLeft | Corner::BottomLeft) { m } else { w - cw - m };
        let y = if matches!(layer.corner, Corner::TopLeft | Corner::TopRight) { m } else { h - ch - m };
        (x.max(0.0), y.max(0.0), cw, ch)
    }
}

/// Background noise taken out of some audio tracks: the mic.
#[derive(Clone, Debug, PartialEq)]
pub struct Denoise {
    pub level: NoiseLevel,
    pub tracks: Vec<usize>,
}

impl Denoise {
    /// None when there's no track to clean.
    pub fn new(level: NoiseLevel, tracks: Vec<usize>) -> Option<Denoise> {
        (!tracks.is_empty()).then_some(Denoise { level, tracks })
    }

    /// The filters for audio track `i`, ending in a comma, or nothing.
    fn filters(denoise: Option<&Denoise>, i: usize) -> String {
        denoise.filter(|d| d.tracks.contains(&i)).map_or_else(String::new, |d| format!("{},", noise_filter(d.level)))
    }
}

/// FFmpeg filters for a mic track, tuned on fan, hum and hiss noise: a
/// high-pass for rumble, an FFT denoiser for steady noise and, for the
/// stronger levels, a gentle gate that lowers the room between words.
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

#[derive(Clone, Debug)]
pub struct ExportSettings {
    pub crop: Option<f32>,
    /// The webcam over the video.
    pub webcam: Option<CamLayer>,
    /// Noise taken out of the mic.
    pub denoise: Option<Denoise>,
    /// Pictures burned into the video, drawn in order (the last one on top).
    pub overlays: Vec<ImageOverlay>,
    pub preset: Preset,
    pub res: Res,
    pub fps: Fps,
    pub codec: Codec,
    pub encoder_key: String,
    pub audio_kbps: u32,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub crop: Option<f32>,
    pub webcam: Option<CamLayer>,
    pub denoise: Option<Denoise>,
    pub overlays: Vec<ImageOverlay>,
    pub copy: bool,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub video_kbps: u32,
    pub audio_kbps: u32,
    pub duration: f64,
    pub est_bytes: u64,
    pub limit_bytes: Option<u64>,
}

impl Plan {
    pub fn summary(&self) -> String {
        if self.copy {
            return format!("{}p{:.0} · lossless cut", self.height, self.fps);
        }
        format!("{}p{:.0} · {:.1} Mbps", self.height, self.fps, self.video_kbps as f64 / 1000.0)
    }
}

fn even(x: f64) -> u32 {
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

pub fn plan(
    s: &ExportSettings,
    probe: &Probe,
    file_size: u64,
    segments: &[(f64, f64, crate::media::Speed)],
    volumes: &[f32],
    codec_eff: f64,
) -> Plan {
    let duration: f64 = segments.iter().map(|(a, b, s)| (b - a) / s.rate()).sum::<f64>().max(0.05);
    let has_audio = volumes.iter().any(|v| *v > 0.001);
    let untouched_audio = volumes.iter().all(|v| (*v - 1.0).abs() < 0.001);
    let src_fps = if probe.fps > 0.0 { probe.fps } else { 60.0 };
    let mut fps = match s.fps {
        Fps::Source => src_fps,
        Fps::F60 => src_fps.min(60.0),
        Fps::F30 => src_fps.min(30.0),
    };
    let (mut w, mut h) = if s.crop.is_some() { (1080, 1920) } else { dims(probe, s.res.height()) };

    if s.preset == Preset::Original
        && segments.len() == 1
        && segments[0].2 == crate::media::Speed::Normal
        && s.crop.is_none()
        && s.overlays.is_empty()
        && untouched_audio
        && s.denoise.is_none()
        && s.webcam.is_none()
        && s.res == Res::Source
        && s.fps == Fps::Source
    {
        let frac = duration / probe.duration.max(0.05);
        return Plan {
            denoise: None,
            webcam: None,
            copy: true,
            crop: None,
            overlays: Vec::new(),
            width: w,
            height: h,
            fps,
            video_kbps: (probe.bitrate / 1000) as u32,
            audio_kbps: 0,
            duration,
            est_bytes: (file_size as f64 * frac.min(1.0)) as u64,
            limit_bytes: None,
        };
    }

    let audio_kbps = if has_audio { s.audio_kbps } else { 0 };
    let src_kbps = (probe.bitrate as f64 / 1000.0).max(1000.0);

    match s.preset {
        Preset::Target(mb) => {
            let limit = (mb * 1000.0 * 1000.0) as u64;
            let budget_kbps = limit as f64 * 8.0 * 0.95 / duration / 1000.0;
            let mut a = audio_kbps as f64;
            if has_audio && budget_kbps < 1200.0 {
                a = 64.0;
            }
            let v = (budget_kbps - a).max(150.0);
            if s.res == Res::Source && s.crop.is_none() {
                for cand in [Some(1440), Some(1080), Some(720), Some(540), Some(480), Some(360)] {
                    let (cw, ch) = dims(probe, cand);
                    if ch > probe.height {
                        continue;
                    }
                    let bpp = v * 1000.0 / (cw as f64 * ch as f64 * fps) / codec_eff;
                    w = cw;
                    h = ch;
                    if bpp >= 0.045 {
                        break;
                    }
                }
            }
            if s.fps == Fps::Source && fps > 30.0 {
                let bpp = v * 1000.0 / (w as f64 * h as f64 * fps) / codec_eff;
                if bpp < 0.03 {
                    fps = 30.0;
                }
            }
            let v = v.min(src_kbps * 1.1);
            let est = ((v + a) * 1000.0 / 8.0 * duration) as u64;
            Plan {
                denoise: s.denoise.clone(),
                webcam: s.webcam.clone(),
                copy: false,
                crop: s.crop,
                overlays: s.overlays.clone(),
                width: w,
                height: h,
                fps,
                video_kbps: v as u32,
                audio_kbps: a as u32,
                duration,
                est_bytes: est.min(limit),
                limit_bytes: Some(limit),
            }
        }
        _ => {
            let v = if s.preset == Preset::Original {
                src_kbps * (w as f64 * h as f64) / (probe.width as f64 * probe.height as f64).max(1.0)
            } else {
                let px = w as f64 * h as f64 * fps;
                (px * s.preset.bpp() * codec_eff / 1000.0).min(src_kbps)
            };
            let v = v.max(300.0);
            Plan {
                denoise: s.denoise.clone(),
                webcam: s.webcam.clone(),
                copy: false,
                crop: s.crop,
                overlays: s.overlays.clone(),
                width: w,
                height: h,
                fps,
                video_kbps: v as u32,
                audio_kbps,
                duration,
                est_bytes: ((v + audio_kbps as f64) * 1000.0 / 8.0 * duration) as u64,
                limit_bytes: None,
            }
        }
    }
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
}

pub struct JobInput {
    pub src: PathBuf,
    pub out: PathBuf,
    pub plan: Plan,
    pub segments: Vec<(f64, f64, crate::media::Speed)>,
    pub volumes: Vec<f32>,
    pub encoder: Option<Encoder>,
    pub fallback: Option<Encoder>,
}

fn partial_path(out: &Path) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    out.with_file_name(format!(".mimiclip-{}-{id}.partial.mp4", std::process::id()))
}

#[cfg(windows)]
fn finish_export(part: &Path, destination: &Path) -> Result<(), String> {
    // Unlike std::fs::rename, MoveFileW never replaces an existing file.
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
    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(".mimiclip-") && n.ends_with(".partial.mp4"))
}

pub fn start(mut input: JobInput, ctx: eframe::egui::Context) -> Job {
    crate::diagnostics::info(
        "Export",
        format!(
            "{} segments | {} x {} | {:.2} FPS | {:.1} s | lossless={}",
            input.segments.len(),
            input.plan.width,
            input.plan.height,
            input.plan.fps,
            input.plan.duration,
            input.plan.copy
        ),
    );
    let status = Arc::new(Mutex::new(JobStatus { stage: "Starting…".into(), ..Default::default() }));
    let cancel = Arc::new(AtomicBool::new(false));
    let (st, cc) = (status.clone(), cancel.clone());
    let final_out = std::mem::replace(&mut input.out, PathBuf::new());
    input.out = partial_path(&final_out);
    thread::spawn(move || {
        let start = std::time::Instant::now();
        let res = run(&input, &st, &cc, &ctx).and_then(|(part, size)| {
            finish_export(&part, &final_out)?;
            Ok((final_out, size))
        });
        match &res {
            Ok((_, bytes)) => crate::diagnostics::info("Export", format!("Saved {} bytes in {} ms", bytes, start.elapsed().as_millis())),
            Err(_) if cc.load(Ordering::Relaxed) => crate::diagnostics::info("Export", "Cancelled"),
            Err(e) => crate::diagnostics::error("Export", crate::diagnostics::failure(e)),
        }
        if res.is_err() {
            let _ = std::fs::remove_file(&input.out);
        }
        let mut s = st.lock().unwrap();
        s.done = Some(res);
        s.progress = 1.0;
        ctx.request_repaint();
    });
    Job { status, cancel }
}

fn output_size(path: &Path) -> Result<u64, String> {
    let bytes = std::fs::metadata(path).map_err(|e| format!("Cannot read encoded file: {e}"))?.len();
    if bytes == 0 {
        return Err("The encoder returned an empty file.".into());
    }
    Ok(bytes)
}

fn run(
    input: &JobInput,
    st: &Arc<Mutex<JobStatus>>,
    cancel: &Arc<AtomicBool>,
    ctx: &eframe::egui::Context,
) -> Result<(PathBuf, u64), String> {
    if let Some(dir) = input.out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let set = |stage: &str, p: f32| {
        let mut s = st.lock().unwrap();
        s.stage = stage.into();
        s.progress = p;
        ctx.request_repaint();
    };

    if input.plan.copy {
        set("Cutting (lossless)…", 0.1);
        let (a, b, _) = input.segments[0];
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-ss", &format!("{a:.3}")]);
        cmd.arg("-i").arg(&input.src);
        cmd.args(["-t", &format!("{:.3}", b - a), "-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero", "-movflags", "+faststart"]);
        cmd.arg(&input.out);
        run_ffmpeg(cmd, input.plan.duration, 0.1, 1.0, st, cancel, ctx)?;
        let size = output_size(&input.out)?;
        return Ok((input.out.clone(), size));
    }

    if let Some(missing) = input.plan.overlays.iter().find(|o| !o.image.is_file()) {
        return Err(format!("The picture \u{201c}{}\u{201d} is missing. Remove it under Images and add it again.", missing.label));
    }
    let mut enc = input.encoder.clone().ok_or("No encoder available for this codec.")?;
    let mut plan = input.plan.clone();
    let mut retries = 0;
    for attempt in 0..4 {
        crate::diagnostics::detail("Export", format!("Attempt {} | {} | {} kbps", attempt + 1, enc.label(), plan.video_kbps));
        let res = encode(input, &plan, &enc, st, cancel, ctx, attempt);
        if cancel.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&input.out);
            return Err("Export cancelled.".into());
        }
        match res {
            Ok(()) => {
                let size = output_size(&input.out)?;
                if let Some(limit) = plan.limit_bytes
                    && size > limit
                {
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
                    st.lock().unwrap().note = Some(format!("{} was over the limit, re-encoding smaller…", crate::media::human_size(size)));
                    continue;
                }
                return Ok((input.out.clone(), size));
            }
            Err(e) => {
                if let Some(fb) = &input.fallback
                    && fb.key() != enc.key()
                {
                    st.lock().unwrap().note = Some(format!("{} failed, using {} instead.", enc.label(), fb.label()));
                    crate::diagnostics::warn("Export", format!("{} failed, retrying with {}", enc.label(), fb.label()));
                    enc = fb.clone();
                    continue;
                }
                let _ = std::fs::remove_file(&input.out);
                return Err(e);
            }
        }
    }
    Err("The export failed with every encoder MimiClip tried.".into())
}

/// The video's filter chain from `input` to `[vout]`: crop, scale and frame rate, then each
/// picture on top, then the encoder's own steps (such as a hardware upload), which must come
/// last. Picture n is FFmpeg input n + 1; a still image is held for the whole clip.
fn video_chain(input: &str, plan: &Plan, filter_tail: &str, cam: Option<&str>) -> String {
    let crop = plan.crop.map_or_default(|x| format!("crop=trunc(ih*9/32)*2:ih:(iw-ow)*{x:.6}:0,"));
    let mut chain = format!("{input}{crop}scale={}:{}:flags=lanczos,setsar=1,fps={:.3}", plan.width, plan.height, plan.fps);
    if let (Some(label), Some(c)) = (cam, &plan.webcam) {
        let (x, y, w, h) = CamLayer::placement(&c.layer, plan.width as f32, plan.height as f32);
        let (ew, eh) = (even(f64::from(w)), even(f64::from(h)));
        chain.push_str(&format!(
            "[bcam];{label}scale={ew}:{eh}:flags=bicubic,setsar=1[camv];[bcam][camv]overlay=x={}:y={}:eof_action=pass",
            x.round() as i32,
            y.round() as i32
        ));
    }
    for (i, overlay) in plan.overlays.iter().enumerate() {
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
    if !filter_tail.is_empty() {
        chain.push(',');
        chain.push_str(filter_tail);
    }
    chain.push_str("[vout]");
    chain
}

#[allow(clippy::too_many_arguments)]
fn encode(
    input: &JobInput,
    plan: &Plan,
    enc: &Encoder,
    st: &Arc<Mutex<JobStatus>>,
    cancel: &Arc<AtomicBool>,
    ctx: &eframe::egui::Context,
    attempt: u32,
) -> Result<(), String> {
    let two_pass = plan.limit_bytes.is_some() && enc.name == "libx264";
    let args = encoders::encoder_args(enc, RateControl::Bitrate { kbps: plan.video_kbps, two_pass_ok: two_pass }, plan.fps.round() as u32);
    let two_pass = two_pass && args.supports_two_pass;

    let single = input.segments.len() == 1 && input.segments[0].2 == crate::media::Speed::Normal;
    let mut fc = String::new();
    let audible: Vec<(usize, f32)> = input.volumes.iter().copied().enumerate().filter(|(_, v)| *v > 0.001).collect();
    // The webcam is the input after the pictures.
    let cam_input = plan.webcam.as_ref().map(|_| 1 + plan.overlays.len());
    let n = input.segments.len();

    if !audible.is_empty() {
        for (i, v) in &audible {
            fc.push_str(&format!("[0:a:{i}]{}volume={v:.3},aresample=48000[t{i}];", Denoise::filters(plan.denoise.as_ref(), *i)));
        }
        let ins: String = audible.iter().map(|(i, _)| format!("[t{i}]")).collect();
        fc.push_str(&format!("{ins}amix=inputs={}:normalize=0:duration=longest[amix];", audible.len()));
    }
    if single {
        fc.push_str(&video_chain("[0:v:0]", plan, &args.filter_tail, cam_input.map(|w| format!("[{w}:v]")).as_deref()));
        if !audible.is_empty() {
            fc.push_str(";[amix]anull[aout]");
        }
    } else {
        let vs: String = (0..n).map(|i| format!("[vs{i}]")).collect();
        fc.push_str(&format!("[0:v:0]split={n}{vs};"));
        if !audible.is_empty() {
            let as_: String = (0..n).map(|i| format!("[as{i}]")).collect();
            fc.push_str(&format!("[amix]asplit={n}{as_};"));
        }
        let mut cat = String::new();
        for (i, (a, b, speed)) in input.segments.iter().enumerate() {
            fc.push_str(&format!("[vs{i}]trim=start={a:.3}:end={b:.3},setpts=(PTS-STARTPTS)/{}[v{i}];", speed.rate()));
            cat.push_str(&format!("[v{i}]"));
            if !audible.is_empty() {
                fc.push_str(&format!(
                    "[as{i}]atrim=start={a:.3}:end={b:.3},asetpts=PTS-STARTPTS{},apad,atrim=duration={:.6}[a{i}];",
                    speed.audio(),
                    (b - a) / speed.rate()
                ));
                cat.push_str(&format!("[a{i}]"));
            }
        }
        if let Some(w) = cam_input {
            // The webcam is cut and sped up just like the video.
            let cs: String = (0..n).map(|i| format!("[cs{i}]")).collect();
            fc.push_str(&format!("[{w}:v]split={n}{cs};"));
            for (i, (a, b, speed)) in input.segments.iter().enumerate() {
                fc.push_str(&format!("[cs{i}]trim=start={a:.3}:end={b:.3},setpts=(PTS-STARTPTS)/{}[c{i}];", speed.rate()));
            }
            let cc: String = (0..n).map(|i| format!("[c{i}]")).collect();
            fc.push_str(&format!("{cc}concat=n={n}:v=1:a=0[camc];"));
        }
        let a = if audible.is_empty() { 0 } else { 1 };
        fc.push_str(&format!("{cat}concat=n={n}:v=1:a={a}[vc]"));
        if a == 1 {
            fc.push_str("[aout]");
        }
        fc.push(';');
        fc.push_str(&video_chain("[vc]", plan, &args.filter_tail, cam_input.map(|_| "[camc]")));
    }

    let _ = std::fs::create_dir_all(crate::config::cache_dir());
    static NEXT_PASSLOG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let passlog =
        crate::config::cache_dir().join(format!("x264pass-{}-{}", std::process::id(), NEXT_PASSLOG.fetch_add(1, Ordering::Relaxed)));
    let passes: Vec<Option<u8>> = if two_pass { vec![Some(1), Some(2)] } else { vec![None] };
    let count = passes.len() as f32;
    for (pi, pass) in passes.iter().enumerate() {
        let label = match (pass, attempt) {
            (Some(1), _) => "Analysing (pass 1/2)…".to_string(),
            (Some(_), _) => "Encoding (pass 2/2)…".to_string(),
            (None, 0) => format!("Encoding with {}…", enc.label()),
            (None, _) => format!("Re-encoding with {}…", enc.label()),
        };
        st.lock().unwrap().stage = label;
        let mut cmd = enc.command();
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
        cmd.args(&args.global);
        if single {
            let (a, b, _) = input.segments[0];
            cmd.args(["-ss", &format!("{a:.3}"), "-t", &format!("{:.3}", b - a)]);
        }
        cmd.arg("-i").arg(&input.src);
        // Inputs 1, 2 … are the pictures, in the order video_chain uses them.
        for overlay in &plan.overlays {
            cmd.arg("-i").arg(&overlay.image);
        }
        if let Some(cam) = &plan.webcam {
            if single {
                let (a, b, _) = input.segments[0];
                cmd.args(["-ss", &format!("{a:.3}"), "-t", &format!("{:.3}", b - a)]);
            }
            cmd.arg("-i").arg(&cam.file);
        }
        cmd.args(["-filter_complex", &fc, "-map", "[vout]"]);
        cmd.args(&args.codec);
        if let Some(p) = pass {
            cmd.args(["-pass", &p.to_string(), "-passlogfile", &passlog.display().to_string()]);
        }
        let first_pass = *pass == Some(1);
        if !audible.is_empty() {
            cmd.args(["-map", "[aout]", "-c:a", "aac", "-b:a", &format!("{}k", plan.audio_kbps.max(32)), "-ac", "2"]);
        }
        if first_pass {
            // Audio is still mapped (the filter graph needs every output
            // connected) but goes to the null muxer.
            cmd.args(["-f", "null", "-"]);
        } else {
            cmd.args(["-movflags", "+faststart"]);
            cmd.arg(&input.out);
        }
        let lo = pi as f32 / count;
        let hi = (pi + 1) as f32 / count;
        run_ffmpeg(cmd, plan.duration, lo, hi, st, cancel, ctx)?;
    }
    if two_pass {
        for ext in ["-0.log", "-0.log.mbtree", "-0.log.temp", "-0.log.mbtree.temp"] {
            let _ = std::fs::remove_file(format!("{}{ext}", passlog.display()));
        }
    }
    Ok(())
}

fn run_ffmpeg(
    mut cmd: Command,
    duration: f64,
    lo: f32,
    hi: f32,
    st: &Arc<Mutex<JobStatus>>,
    cancel: &Arc<AtomicBool>,
    ctx: &eframe::egui::Context,
) -> Result<(), String> {
    cmd.args(["-progress", "pipe:1", "-nostats"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Could not run ffmpeg: {e}"))?;
    let out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let err_t = thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut err, &mut s);
        s
    });
    for line in BufReader::new(out).lines().map_while(Result::ok) {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            break;
        }
        if let Some(v) = line.strip_prefix("out_time_us=")
            && let Ok(us) = v.trim().parse::<f64>()
        {
            let f = (us / 1e6 / duration).clamp(0.0, 1.0) as f32;
            st.lock().unwrap().progress = lo + (hi - lo) * f;
            ctx.request_repaint();
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errs = err_t.join().unwrap_or_default();
    if cancel.load(Ordering::Relaxed) {
        return Err("Export cancelled.".into());
    }
    if status.success() {
        Ok(())
    } else {
        let msg = errs.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("ffmpeg failed").to_string();
        Err(msg)
    }
}

pub fn output_path(clips_dir: &Path, name: &str) -> PathBuf {
    let dir = clips_dir.join(crate::library::EXPORTS_DIR);
    crate::library::unique_path(&dir, &crate::game::sanitize(name), "mp4")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoders::Codec;
    use std::time::Duration;

    fn make_clip(dir: &Path) -> PathBuf {
        let p = dir.join("src.mp4");
        let st = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(["-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60:duration=12"])
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=12"])
            .args(["-f", "lavfi", "-i", "sine=frequency=880:duration=12"])
            .args(["-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "20M", "-g", "120"])
            .args(["-c:a", "aac", "-b:a", "160k"])
            .arg(&p)
            .status()
            .unwrap();
        assert!(st.success());
        p
    }

    fn run_job(input: JobInput) -> Result<(PathBuf, u64), String> {
        let job = start(input, eframe::egui::Context::default());
        loop {
            if let Some(r) = job.status.lock().unwrap().done.clone() {
                return r;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn settings(preset: Preset) -> ExportSettings {
        ExportSettings {
            denoise: None,
            webcam: None,
            preset,
            res: Res::Source,
            crop: None,
            overlays: Vec::new(),
            fps: Fps::Source,
            codec: Codec::H264,
            encoder_key: "auto".into(),
            audio_kbps: 160,
            name: "t".into(),
        }
    }

    #[test]
    #[ignore]
    fn export_real_clip() {
        let (Ok(src), Ok(out)) = (std::env::var("MIMICLIP_EXPORT_FILE"), std::env::var("MIMICLIP_EXPORT_OUT")) else { return };
        let (src, out) = (PathBuf::from(src), PathBuf::from(out));
        let probe = crate::media::probe(&src).expect("probe");
        let size = std::fs::metadata(&src).unwrap().len();
        let encs = crate::encoders::detect();
        let segs = vec![(12.0, 18.0, crate::media::Speed::Normal)];
        let vols = vec![1.0; probe.audio_streams];
        let plan = plan(&settings(Preset::High), &probe, size, &segs, &vols, 1.0);
        println!("plan: {}", plan.summary());
        let (_, bytes) = run_job(JobInput {
            src,
            out,
            plan,
            segments: segs,
            volumes: vols,
            encoder: crate::encoders::best_for(&encs, Codec::H264).cloned(),
            fallback: encs.iter().find(|e| e.name == "libx264").cloned(),
        })
        .expect("export");
        println!("exported {bytes} bytes");
    }

    fn overlay(image: PathBuf, x: f32, y: f32, size: f32, opacity: f32) -> ImageOverlay {
        ImageOverlay { label: "test".into(), image, aspect: 1.0, x, y, size, opacity }
    }

    #[test]
    fn pictures_go_between_scaling_and_the_encoder_steps() {
        let mut s = settings(Preset::Medium);
        s.overlays = vec![overlay("a.png".into(), 0.5, 0.5, 0.25, 1.0), overlay("b.png".into(), 0.0, 1.0, 0.1, 0.5)];
        let probe = Probe { width: 1920, height: 1080, fps: 60.0, duration: 10.0, ..Default::default() };
        let p = plan(&s, &probe, 1, &[(0.0, 10.0, crate::media::Speed::Normal)], &[1.0], 1.0);
        assert!(!p.copy, "pictures need a re-encode");
        let chain = video_chain("[0:v:0]", &p, "format=nv12,hwupload", None);
        assert_eq!(
            chain,
            "[0:v:0]scale=1920:1080:flags=lanczos,setsar=1,fps=60.000[b0];\
             [1:v]scale=480:480:flags=lanczos,format=rgba,colorchannelmixer=aa=1.000[o0];[b0][o0]overlay=x=720:y=300:eof_action=repeat[b1];\
             [2:v]scale=192:192:flags=lanczos,format=rgba,colorchannelmixer=aa=0.500[o1];[b1][o1]overlay=x=-96:y=984:eof_action=repeat,\
             format=nv12,hwupload[vout]"
        );
        let bare = plan(&settings(Preset::Medium), &probe, 1, &[(0.0, 10.0, crate::media::Speed::Normal)], &[1.0], 1.0);
        assert_eq!(video_chain("[vc]", &bare, "", None), "[vc]scale=1920:1080:flags=lanczos,setsar=1,fps=60.000[vout]");
    }

    /// Exports a black clip with a red picture on it and checks the pixels where it should
    /// be, with and without the vertical crop and with cut sections.
    #[test]
    fn pictures_are_burned_in_where_placed() {
        let dir = std::env::temp_dir().join(format!("mimiclip-overlay-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("black.mp4");
        let st = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=black:size=1280x720:rate=30:duration=3"])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(st.success());
        let red = dir.join("red.png");
        image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 0, 0, 255])).save(&red).unwrap();
        let probe = crate::media::probe(&src).expect("probe");
        let sw = crate::encoders::detect().into_iter().find(|e| e.name == "libx264");

        let pixel = |video: &Path, x: u32, y: u32, w: u32| -> [u8; 3] {
            let out = Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-ss", "1", "-i"])
                .arg(video)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
                .output()
                .unwrap();
            let i = ((y * w + x) * 3) as usize;
            [out.stdout[i], out.stdout[i + 1], out.stdout[i + 2]]
        };
        let is_red = |p: [u8; 3]| p[0] > 200 && p[1] < 60 && p[2] < 60;
        let is_black = |p: [u8; 3]| p.iter().all(|c| *c < 40);

        use crate::media::Speed;
        for (name, crop, segments) in [
            ("plain", None, vec![(0.0, 3.0, Speed::Normal)]),
            ("vertical", Some(0.5), vec![(0.0, 1.5, Speed::Normal), (2.0, 3.0, Speed::Normal)]),
        ] {
            let mut s = settings(Preset::Medium);
            s.crop = crop;
            s.overlays = vec![overlay(red.clone(), 0.25, 0.5, 0.2, 1.0)];
            let p = plan(&s, &probe, 1, &segments, &[], 1.0);
            let (w, h) = (p.width, p.height);
            let out = dir.join(format!("{name}.mp4"));
            run_job(JobInput {
                src: src.clone(),
                out: out.clone(),
                plan: p,
                segments,
                volumes: vec![],
                encoder: sw.clone(),
                fallback: None,
            })
            .expect("export with a picture");
            assert!(is_red(pixel(&out, w / 4, h / 2, w)), "{name}: picture at its centre");
            assert!(is_black(pixel(&out, w * 3 / 4, h / 2, w)), "{name}: rest of the frame untouched");
            assert!(is_black(pixel(&out, w / 4, h / 2 + w / 5, w)), "{name}: picture is its set size");
        }

        let mut s = settings(Preset::Medium);
        s.overlays = vec![overlay(dir.join("gone.png"), 0.5, 0.5, 0.2, 1.0)];
        let p = plan(&s, &probe, 1, &[(0.0, 3.0, Speed::Normal)], &[], 1.0);
        let err = run_job(JobInput {
            src,
            out: dir.join("x.mp4"),
            plan: p,
            segments: vec![(0.0, 3.0, Speed::Normal)],
            volumes: vec![],
            encoder: sw,
            fallback: None,
        })
        .unwrap_err();
        assert!(err.contains("missing"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn simultaneous_exports_keep_independent_files() {
        let dir = std::env::temp_dir().join(format!("mimiclip-exports-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = dir.join("clip.mp4");
        let one = partial_path(&output);
        let two = partial_path(&output);
        assert_ne!(one, two);
        std::fs::write(&one, b"first").unwrap();
        std::fs::write(&two, b"second").unwrap();
        finish_export(&one, &output).unwrap();
        assert!(finish_export(&two, &output).is_err());
        assert_eq!(std::fs::read(output).unwrap(), b"first");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn export_pipeline() {
        let dir = std::env::temp_dir().join(format!("mimiclip-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = make_clip(&dir);
        let probe = crate::media::probe(&src).expect("probe");
        assert_eq!(probe.audio_streams, 2);
        assert!((probe.duration - 12.0).abs() < 0.2, "duration {}", probe.duration);
        assert_eq!((probe.width, probe.height), (1920, 1080));
        let size = std::fs::metadata(&src).unwrap().len();
        let encs = crate::encoders::detect();
        let best = crate::encoders::best_for(&encs, Codec::H264).cloned();
        let sw = encs.iter().find(|e| e.name == "libx264").cloned();
        println!("hardware pick: {:?}", best.as_ref().map(super::super::encoders::Encoder::label));

        let segs = vec![(1.0, 4.0, crate::media::Speed::Normal), (6.0, 10.0, crate::media::Speed::Normal)];
        let vols = vec![1.0, 0.0];
        let plan1 = plan(&settings(Preset::Target(2.0)), &probe, size, &segs, &vols, 1.0);
        println!("target plan: {} est {}", plan1.summary(), plan1.est_bytes);
        let out1 = dir.join("target.mp4");
        let (_, s1) = run_job(JobInput {
            src: src.clone(),
            out: out1.clone(),
            plan: plan1,
            segments: segs,
            volumes: vols,
            encoder: best.clone(),
            fallback: sw.clone(),
        })
        .expect("target export");
        println!("target export: {s1} bytes");
        assert!(s1 <= 2_000_000, "over the 2 MB limit: {s1}");
        let p1 = crate::media::probe(&out1).unwrap();
        assert!((p1.duration - 7.0).abs() < 0.25, "segments joined to {}", p1.duration);
        assert_eq!(p1.audio_streams, 1, "tracks mixed into one");

        use crate::media::Speed;
        let mut vertical = settings(Preset::Original);
        vertical.crop = Some(0.75);
        for segments in [vec![(1., 1.5, Speed::Quarter)], vec![(0., 0.5, Speed::Normal), (1., 1.75, Speed::Half)]] {
            let volumes = vec![1., 1.];
            let slow = plan(&vertical, &probe, size, &segments, &volumes, 1.);
            assert!(!slow.copy);
            assert_eq!(slow.duration, 2.);
            let out = dir.join(format!("slow-{}.mp4", segments.len()));
            run_job(JobInput { src: src.clone(), out: out.clone(), plan: slow, segments, volumes, encoder: sw.clone(), fallback: None })
                .expect("portrait export");
            let result = crate::media::probe(&out).unwrap();
            assert_eq!((result.width, result.height, result.audio_streams), (1080, 1920, 1));
            assert!((result.duration - 2.).abs() < 0.08, "{result:?}");
        }

        let impossible = dir.join("too-small.mp4");
        let segments = vec![(0., 0.5, crate::media::Speed::Normal)];
        let volumes = vec![1., 0.];
        let mut tiny = plan(&settings(Preset::Target(1.)), &probe, size, &segments, &volumes, 1.);
        tiny.limit_bytes = Some(1);
        tiny.width = 320;
        tiny.height = 180;
        let err = run_job(JobInput {
            src: src.clone(),
            out: impossible.clone(),
            plan: tiny,
            segments,
            volumes,
            encoder: sw.clone(),
            fallback: None,
        })
        .unwrap_err();
        assert!(err.contains("size limit"), "{err}");
        assert!(!impossible.exists());

        let plan2 = plan(&settings(Preset::Target(1.0)), &probe, size, &[(0.0, 8.0, crate::media::Speed::Normal)], &[1.0, 1.0], 1.0);
        let out2 = dir.join("x264.mp4");
        let (_, s2) = run_job(JobInput {
            src: src.clone(),
            out: out2,
            plan: plan2,
            segments: vec![(0.0, 8.0, crate::media::Speed::Normal)],
            volumes: vec![1.0, 1.0],
            encoder: sw.clone(),
            fallback: None,
        })
        .expect("x264 export");
        println!("x264 two-pass: {s2} bytes");
        assert!(s2 <= 1_000_000 && s2 > 600_000, "two-pass size {s2}");

        let plan3 = plan(&settings(Preset::Medium), &probe, size, &[(0.0, 12.0, crate::media::Speed::Normal)], &[1.0, 0.5], 1.0);
        let est = plan3.est_bytes;
        let out3 = dir.join("medium.mp4");
        let (_, s3) = run_job(JobInput {
            src: src.clone(),
            out: out3,
            plan: plan3,
            segments: vec![(0.0, 12.0, crate::media::Speed::Normal)],
            volumes: vec![1.0, 0.5],
            encoder: best,
            fallback: sw,
        })
        .expect("medium export");
        println!("medium: estimate {est} actual {s3} ({:.0}%)", s3 as f64 / est as f64 * 100.0);

        let plan4 = plan(&settings(Preset::Original), &probe, size, &[(2.0, 10.0, crate::media::Speed::Normal)], &[1.0, 1.0], 1.0);
        assert!(plan4.copy);
        let out4 = dir.join("copy.mp4");
        let (_, s4) = run_job(JobInput {
            src,
            out: out4.clone(),
            plan: plan4.clone(),
            segments: vec![(2.0, 10.0, crate::media::Speed::Normal)],
            volumes: vec![1.0, 1.0],
            encoder: None,
            fallback: None,
        })
        .expect("copy");
        let p4 = crate::media::probe(&out4).unwrap();
        println!("copy: est {} actual {s4}, dur {}", plan4.est_bytes, p4.duration);
        assert_eq!(p4.audio_streams, 2);
        assert!((p4.duration - 8.0).abs() < 0.6);
        assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !is_partial(&e.path())));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn gsr_audio_tracks() {
        let cfg = crate::config::Config::default();
        let args = |c: &crate::config::Config| crate::recorder::gsr_audio(c).into_iter().map(|(_, a)| a).collect::<Vec<_>>();
        let kinds = |c: &crate::config::Config| crate::recorder::gsr_audio(c).into_iter().map(|(k, _)| k).collect::<Vec<_>>();
        let a = args(&cfg);
        assert_eq!(a.len(), 4);
        assert!(a[0].starts_with("app-inverse:discord|"));
        assert!(a[1].starts_with("app:discord|"));
        assert_eq!(a[2], "default_input");
        assert!(a[3].contains("app:spotify"));
        let mut d = cfg.clone();
        d.audio_tracks[2].device = "alsa_input.usb-fifine.mono-fallback".into();
        assert_eq!(args(&d)[2], "device:alsa_input.usb-fifine.mono-fallback");
        let mut e = cfg.clone();
        e.audio_tracks[1].apps.clear();
        use crate::config::TrackKind::{Game, Mic, Music};
        assert_eq!(kinds(&e), vec![Game, Mic, Music]);
        assert!(!args(&e)[0].contains("discord"), "Game no longer excludes chat apps");
        let mut p = cfg.clone();
        p.audio_tracks[3].device = "alsa_output.usb-headset.analog-stereo.monitor".into();
        let a = args(&p);
        assert_eq!(a[3], "device:alsa_output.usb-headset.analog-stereo.monitor");
        assert!(a[0].contains("app-inverse:discord"));
        assert!(!a[0].contains("spotify"), "Music records a device, so its apps play into Game");
        p.audio_tracks[0].device = "default_output".into();
        assert_eq!(args(&p)[0], "default_output");
        let mut m = cfg;
        m.merge_audio = true;
        assert_eq!(args(&m).len(), 1);
        assert_eq!(kinds(&m), vec![Game]);
    }

    #[cfg(unix)]
    #[test]
    fn ffmpeg_audio_inputs() {
        use crate::recorder::pulse_source;
        let mut tracks = crate::config::AudioTrack::defaults();
        assert_eq!(pulse_source(&tracks[0]).as_deref(), Some("@DEFAULT_MONITOR@"));
        assert_eq!(pulse_source(&tracks[1]), None, "chat apps need gpu-screen-recorder");
        assert_eq!(pulse_source(&tracks[2]).as_deref(), Some("default"));
        tracks[3].device = "alsa_output.usb-headset.analog-stereo.monitor".into();
        assert_eq!(pulse_source(&tracks[3]).as_deref(), Some("alsa_output.usb-headset.analog-stereo.monitor"));
        tracks[1].device = "default_output".into();
        assert_eq!(pulse_source(&tracks[1]).as_deref(), Some("@DEFAULT_MONITOR@"));
        tracks[2].device = "device:alsa_input.usb-fifine.mono-fallback".into();
        assert_eq!(pulse_source(&tracks[2]).as_deref(), Some("alsa_input.usb-fifine.mono-fallback"));
    }

    #[test]
    fn noise_comes_out_of_the_mic_track_only() {
        let d = Denoise::new(NoiseLevel::Medium, vec![1]);
        assert_eq!(Denoise::new(NoiseLevel::Medium, vec![]), None);
        assert_eq!(Denoise::filters(d.as_ref(), 0), "");
        let mic = Denoise::filters(d.as_ref(), 1);
        assert!(mic.starts_with("highpass=f=80,afftdn=") && mic.ends_with(','), "{mic}");
        let probe = Probe {
            duration: 10.0,
            width: 1920,
            height: 1080,
            fps: 60.0,
            vcodec: "h264".into(),
            bitrate: 8_000_000,
            audio_streams: 2,
            audio_titles: vec![],
            rev: 1,
        };
        let segs = [(0.0, 10.0, crate::media::Speed::Normal)];
        assert!(plan(&settings(Preset::Original), &probe, 10_000_000, &segs, &[1.0, 1.0], 1.0).copy);
        let cleaned = ExportSettings { denoise: d.clone(), ..settings(Preset::Original) };
        let p = plan(&cleaned, &probe, 10_000_000, &segs, &[1.0, 1.0], 1.0);
        assert!(!p.copy && p.denoise == d, "a cleaned clip can't be copied as it is");
    }

    /// The loudness of `path` between `a` and `b` seconds, in dB.
    fn rms_db(path: &Path, a: f64, b: f64) -> f64 {
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-nostats", "-i"])
            .arg(path)
            .args(["-af", &format!("atrim=start={a}:end={b},astats=metadata=0:measure_overall=RMS_level:measure_perchannel=none")])
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stderr);
        text.lines().filter_map(|l| l.split("RMS level dB:").nth(1)).next_back().and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
    }

    #[test]
    fn cleaned_mic_exports_with_less_noise() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("skipped: needs FFmpeg");
            return;
        }
        let dir = std::env::temp_dir().join(format!("mimiclip-denoise-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Track 0 is the game, track 1 a mic: a voice-like hum every other
        // second over steady fan noise.
        let src = dir.join("src.mp4");
        let voice = "aevalsrc='0.05*(sin(2*PI*150*t)+0.7*sin(2*PI*300*t)+0.35*sin(2*PI*900*t))*lt(mod(t\\,2)\\,1)':s=48000:d=6";
        let st = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(["-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30:duration=6"])
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=6"])
            .args(["-f", "lavfi", "-i", voice])
            .args(["-f", "lavfi", "-i", "anoisesrc=duration=6:color=pink:amplitude=0.01:sample_rate=48000:seed=3"])
            .args(["-filter_complex", "[2][3]amix=inputs=2:normalize=0[mic]"])
            .args(["-map", "0:v", "-map", "1:a", "-map", "[mic]", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-b:a", "192k"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(st.success());
        let probe = crate::media::probe(&src).expect("probe");
        let size = std::fs::metadata(&src).unwrap().len();
        let sw = crate::encoders::detect().into_iter().find(|e| e.name == "libx264");
        let segs = vec![(0.0, probe.duration, crate::media::Speed::Normal)];
        // Only the mic is heard, to measure it.
        let vols = vec![0.0, 1.0];
        let export = |denoise: Option<Denoise>, name: &str| {
            let s = ExportSettings { denoise, ..settings(Preset::High) };
            let plan = plan(&s, &probe, size, &segs, &vols, 1.0);
            let out = dir.join(name);
            run_job(JobInput {
                src: src.clone(),
                out,
                plan,
                segments: segs.clone(),
                volumes: vols.clone(),
                encoder: sw.clone(),
                fallback: None,
            })
            .expect("export")
            .0
        };
        let plain = export(None, "plain.mp4");
        for level in NoiseLevel::ALL {
            let cleaned = export(Denoise::new(level, vec![1]), &format!("{level:?}.mp4"));
            let (gap_before, gap_after) = (rms_db(&plain, 3.2, 3.8), rms_db(&cleaned, 3.2, 3.8));
            let (voice_before, voice_after) = (rms_db(&plain, 4.2, 4.8), rms_db(&cleaned, 4.2, 4.8));
            println!("{level:?}: noise {gap_before:.1} -> {gap_after:.1} dB, voice {voice_before:.1} -> {voice_after:.1} dB");
            assert!(gap_after < gap_before - 3.0, "{level:?} takes noise out");
            assert!((voice_after - voice_before).abs() < 1.5, "{level:?} keeps the voice");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// The brightness around (x, y) in the picture `t` seconds into a video.
    fn brightness_at(path: &Path, t: f64, x: u32, y: u32) -> u8 {
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{t:.3}"), "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-vf", &format!("crop=8:8:{x}:{y},scale=1:1"), "-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap();
        out.stdout[0]
    }

    #[test]
    fn webcam_sits_in_its_corner_and_follows_cuts() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("skipped: needs FFmpeg");
            return;
        }
        let dir = std::env::temp_dir().join(format!("mimiclip-webcam-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A black game, and a stand-in camera that gets brighter every second.
        let (src, cam) = (dir.join("src.mp4"), dir.join("src.webcam"));
        let make = |args: &[&str], out: &Path| {
            Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(out).status().unwrap().success()
        };
        let game =
            ["-f", "lavfi", "-i", "color=c=black:size=640x360:rate=30:duration=6", "-f", "lavfi", "-i", "sine=frequency=440:duration=6"];
        assert!(make(&[&game[..], &["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-shortest"]].concat(), &src));
        let lit = "nullsrc=size=320x180:rate=30:duration=6,format=yuv420p,geq=lum='30+30*floor(T)':cb=128:cr=128";
        assert!(make(&["-f", "lavfi", "-i", lit, "-c:v", "libx264", "-preset", "ultrafast", "-f", "mp4"], &cam));
        let probe = crate::media::probe(&src).expect("probe");
        let size = std::fs::metadata(&src).unwrap().len();
        let sw = crate::encoders::detect().into_iter().find(|e| e.name == "libx264");
        let layer = crate::config::WebcamLayer { show: true, corner: crate::config::Corner::BottomRight, size: 0.25, aspect: 16.0 / 9.0 };
        let export = |segs: Vec<(f64, f64, crate::media::Speed)>, name: &str| {
            let s = ExportSettings { webcam: Some(CamLayer { file: cam.clone(), layer: layer.clone() }), ..settings(Preset::High) };
            let vols = vec![1.0];
            let plan = plan(&s, &probe, size, &segs, &vols, 1.0);
            assert!(!plan.copy, "a webcam needs an encode");
            let input = JobInput {
                src: src.clone(),
                out: dir.join(name),
                plan,
                segments: segs,
                volumes: vols,
                encoder: sw.clone(),
                fallback: None,
            };
            run_job(input).expect("export").0
        };
        use crate::media::Speed::Normal;
        // In a 640x360 frame a quarter-wide camera in the bottom right
        // covers x 467-627, y 257-347.
        let whole = export(vec![(0.0, probe.duration, Normal)], "whole.mp4");
        let cam_at = |p: &Path, t: f64| brightness_at(p, t, 540, 296);
        let (game, left, there) = (brightness_at(&whole, 3.5, 40, 40), brightness_at(&whole, 3.5, 40, 296), cam_at(&whole, 3.5));
        assert!(there > game + 50, "the camera shows in its corner: {there} over {game}");
        assert!(left.abs_diff(game) <= 4, "and only there: {left}");
        let (early, late) = (cam_at(&whole, 1.5), cam_at(&whole, 4.5));
        assert!(late > early + 40, "it plays along: {early} then {late}");
        // Cut to 1-2 s and 4-5 s: the camera is cut the same way.
        let cut = export(vec![(1.0, 2.0, Normal), (4.0, 5.0, Normal)], "cut.mp4");
        let (first, second) = (cam_at(&cut, 0.5), cam_at(&cut, 1.5));
        assert!(first.abs_diff(early) <= 6 && second.abs_diff(late) <= 6, "it follows the cuts: {first} {second} vs {early} {late}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
