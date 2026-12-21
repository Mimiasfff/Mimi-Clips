use crate::encoders::{self, Codec, Encoder, RateControl};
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

#[derive(Clone, Debug)]
pub struct ExportSettings {
    pub crop: Option<f32>,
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
        && untouched_audio
        && s.res == Res::Source
        && s.fps == Fps::Source
    {
        let frac = duration / probe.duration.max(0.05);
        return Plan {
            copy: true,
            crop: None,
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
                copy: false,
                crop: s.crop,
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
                copy: false,
                crop: s.crop,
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
    let status = Arc::new(Mutex::new(JobStatus { stage: "Starting…".into(), ..Default::default() }));
    let cancel = Arc::new(AtomicBool::new(false));
    let (st, cc) = (status.clone(), cancel.clone());
    let final_out = std::mem::replace(&mut input.out, PathBuf::new());
    input.out = partial_path(&final_out);
    thread::spawn(move || {
        let res = run(&input, &st, &cc, &ctx).and_then(|(part, size)| {
            finish_export(&part, &final_out)?;
            Ok((final_out, size))
        });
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

    let mut enc = input.encoder.clone().ok_or("No encoder available for this codec.")?;
    let mut plan = input.plan.clone();
    let mut retries = 0;
    for attempt in 0..4 {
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
    let crop = plan.crop.map_or_default(|x| format!("crop=trunc(ih*9/32)*2:ih:(iw-ow)*{x:.6}:0,"));
    let tail = format!(
        "{crop}scale={}:{}:flags=lanczos,setsar=1,fps={:.3}{}",
        plan.width,
        plan.height,
        plan.fps,
        if args.filter_tail.is_empty() { String::new() } else { format!(",{}", args.filter_tail) }
    );
    let audible: Vec<(usize, f32)> = input.volumes.iter().copied().enumerate().filter(|(_, v)| *v > 0.001).collect();
    let n = input.segments.len();

    if !audible.is_empty() {
        for (i, v) in &audible {
            fc.push_str(&format!("[0:a:{i}]volume={v:.3},aresample=48000[t{i}];"));
        }
        let ins: String = audible.iter().map(|(i, _)| format!("[t{i}]")).collect();
        fc.push_str(&format!("{ins}amix=inputs={}:normalize=0:duration=longest[amix];", audible.len()));
    }
    if single {
        fc.push_str(&format!("[0:v:0]{tail}[vout]"));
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
        let a = if audible.is_empty() { 0 } else { 1 };
        fc.push_str(&format!("{cat}concat=n={n}:v=1:a={a}[vc]"));
        if a == 1 {
            fc.push_str("[aout]");
        }
        fc.push_str(&format!(";[vc]{tail}[vout]"));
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
            preset,
            res: Res::Source,
            crop: None,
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
        let mut m = cfg;
        m.merge_audio = true;
        assert_eq!(args(&m).len(), 1);
        assert_eq!(kinds(&m), vec![Game]);
    }
}
