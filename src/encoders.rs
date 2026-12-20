//! Hardware/software encoder detection.
//!
//! MimiClip never assumes a GPU vendor. At startup it asks ffmpeg which
//! encoders it was built with, then runs a tiny real test encode for each
//! one so only encoders that actually work on *this* machine are offered.
//! This is the same idea OBS uses: NVENC, AMF, QSV, VAAPI and Vulkan Video
//! for H.264 / HEVC / AV1, with x264 / x265 / SVT-AV1 as software fallbacks.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Stdio;
use std::thread;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Codec {
    H264,
    Hevc,
    Av1,
}

impl Codec {
    pub const ALL: [Codec; 3] = [Codec::H264, Codec::Hevc, Codec::Av1];
    pub fn label(self) -> &'static str {
        match self {
            Codec::H264 => "H.264",
            Codec::Hevc => "HEVC",
            Codec::Av1 => "AV1",
        }
    }
    /// Rough bits needed relative to H.264 for the same visual quality.
    pub fn efficiency(self) -> f64 {
        match self {
            Codec::H264 => 1.0,
            Codec::Hevc => 0.7,
            Codec::Av1 => 0.6,
        }
    }
    pub fn gsr_name(self) -> &'static str {
        match self {
            Codec::H264 => "h264",
            Codec::Hevc => "hevc",
            Codec::Av1 => "av1",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Api {
    Nvenc,
    Amf,
    Qsv,
    Vaapi,
    Vulkan,
    Software,
}

impl Api {
    pub fn label(self) -> &'static str {
        match self {
            Api::Nvenc => "NVIDIA NVENC",
            Api::Amf => "AMD AMF",
            Api::Qsv => "Intel Quick Sync",
            Api::Vaapi => "VA-API",
            Api::Vulkan => "Vulkan Video",
            Api::Software => "Software (CPU)",
        }
    }
    /// Lower is preferred when picking "Auto".
    pub fn rank(self) -> u8 {
        match self {
            Api::Nvenc => 0,
            Api::Amf => 1,
            Api::Qsv => 2,
            Api::Vaapi => 3,
            Api::Vulkan => 4,
            Api::Software => 9,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Encoder {
    /// ffmpeg encoder name, e.g. `hevc_nvenc`.
    pub name: String,
    pub codec: Codec,
    pub api: Api,
    /// Render node for VAAPI / Vulkan (multi-GPU systems have several).
    pub device: Option<PathBuf>,
    /// Set only when a real test encode succeeded with the bundled older
    /// NVENC runtime. The user-facing encoder key stays driver-independent.
    #[cfg(windows)]
    #[serde(default)]
    pub compat: bool,
}

impl Encoder {
    fn candidate(name: &str, codec: Codec, api: Api, device: Option<PathBuf>) -> Self {
        Self {
            name: name.to_owned(),
            codec,
            api,
            device,
            #[cfg(windows)]
            compat: false,
        }
    }

    pub fn command(&self) -> std::process::Command {
        #[cfg(windows)]
        if self.api == Api::Nvenc && self.compat {
            return crate::process::compat_command();
        }
        crate::process::command("ffmpeg")
    }

    pub fn label(&self) -> String {
        let dev = self.device.as_ref().and_then(|d| d.file_name()).map_or_default(|d| format!(" · {}", d.to_string_lossy()));
        let label = format!("{} {}{}", self.api.label(), self.codec.label(), dev);
        #[cfg(windows)]
        if self.compat {
            return format!("{label} · compatibility");
        }
        label
    }
    pub fn key(&self) -> String {
        match &self.device {
            Some(d) => format!("{}@{}", self.name, d.display()),
            None => self.name.clone(),
        }
    }
}

/// How the encoder should spend bits.
#[derive(Clone, Copy, Debug)]
pub enum RateControl {
    /// Average bitrate in kbit/s, with a peak cap (target-size exports).
    Bitrate { kbps: u32, two_pass_ok: bool },
}

/// Pieces of an ffmpeg command line for one encoder.
#[derive(Default, Debug, Clone)]
pub struct EncoderArgs {
    /// Goes before `-i` (hardware device setup).
    pub global: Vec<String>,
    /// Appended to the end of the video filter chain (upload to GPU etc).
    pub filter_tail: String,
    /// `-c:v ...` and rate control options.
    pub codec: Vec<String>,
    pub supports_two_pass: bool,
}

const CANDIDATES: &[(&str, Codec, Api)] = &[
    ("h264_nvenc", Codec::H264, Api::Nvenc),
    ("hevc_nvenc", Codec::Hevc, Api::Nvenc),
    ("av1_nvenc", Codec::Av1, Api::Nvenc),
    ("h264_amf", Codec::H264, Api::Amf),
    ("hevc_amf", Codec::Hevc, Api::Amf),
    ("av1_amf", Codec::Av1, Api::Amf),
    ("h264_qsv", Codec::H264, Api::Qsv),
    ("hevc_qsv", Codec::Hevc, Api::Qsv),
    ("av1_qsv", Codec::Av1, Api::Qsv),
    ("h264_vaapi", Codec::H264, Api::Vaapi),
    ("hevc_vaapi", Codec::Hevc, Api::Vaapi),
    ("av1_vaapi", Codec::Av1, Api::Vaapi),
    ("h264_vulkan", Codec::H264, Api::Vulkan),
    ("hevc_vulkan", Codec::Hevc, Api::Vulkan),
    ("av1_vulkan", Codec::Av1, Api::Vulkan),
    ("libx264", Codec::H264, Api::Software),
    ("libx265", Codec::Hevc, Api::Software),
    ("libsvtav1", Codec::Av1, Api::Software),
    ("libaom-av1", Codec::Av1, Api::Software),
];

pub fn render_nodes() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir("/dev/dri").map_or_default(|rd| {
        rd.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("renderD"))).collect()
    });
    v.sort();
    v
}

fn ffmpeg_lists() -> String {
    crate::process::command("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .stderr(Stdio::null())
        .output()
        .map_or_default(|o| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Probe every encoder ffmpeg knows about. Runs test encodes in parallel;
/// takes about a second. The result is remembered for `detect_cached`.
pub fn detect() -> Vec<Encoder> {
    let listing = ffmpeg_lists();
    let list = detect_with(&listing);
    save_cache(&listing, &list);
    list
}

#[derive(Serialize, Deserialize)]
struct Cached {
    key: u64,
    at: i64,
    list: Vec<Encoder>,
}

const CACHE_MAX_AGE: i64 = 7 * 86400;

fn cache_path() -> PathBuf {
    crate::config::cache_dir().join("encoders.json")
}

/// What decides which encoders work: the ffmpeg build, the GPUs and (for
/// NVIDIA) the driver version.
fn fingerprint(listing: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    listing.hash(&mut h);
    #[cfg(windows)]
    {
        // Invalidate stale results after a driver update, compatibility helper
        // installation or a change to the hardware test.
        "windows-video-v2".hash(&mut h);
        crate::desktop::gpu_names().hash(&mut h);
        let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_default().join("System32");
        for file in
            [crate::process::compat_path(), system.join("nvEncodeAPI64.dll"), system.join("amfrt64.dll"), system.join("libmfxhw64.dll")]
        {
            std::fs::metadata(file).ok().map(|m| (m.len(), m.modified().ok())).hash(&mut h);
        }
    }
    #[cfg(unix)]
    render_nodes().hash(&mut h);
    #[cfg(unix)]
    std::fs::read_to_string("/proc/driver/nvidia/version").unwrap_or_default().lines().next().hash(&mut h);
    h.finish()
}

fn save_cache(listing: &str, list: &[Encoder]) {
    let c = Cached { key: fingerprint(listing), at: chrono::Utc::now().timestamp(), list: list.to_vec() };
    if let Ok(s) = serde_json::to_string(&c) {
        let _ = std::fs::create_dir_all(crate::config::cache_dir());
        let _ = std::fs::write(cache_path(), s);
    }
}

/// `detect`, but reuses the last result (no test encodes at every launch)
/// while ffmpeg and the GPUs are unchanged, for up to a week. Settings ›
/// Advanced › "Re-test encoders" forces a fresh check.
pub fn detect_cached() -> Vec<Encoder> {
    let listing = ffmpeg_lists();
    let cached = std::fs::read_to_string(cache_path()).ok().and_then(|s| serde_json::from_str::<Cached>(&s).ok());
    if let Some(c) = cached
        && c.key == fingerprint(&listing)
        && chrono::Utc::now().timestamp() - c.at < CACHE_MAX_AGE
        && !c.list.is_empty()
    {
        return c.list;
    }
    let list = detect_with(&listing);
    save_cache(&listing, &list);
    list
}

fn detect_with(listing: &str) -> Vec<Encoder> {
    let built: Vec<&(&str, Codec, Api)> = CANDIDATES.iter().filter(|(name, _, _)| listing.split_whitespace().any(|w| w == *name)).collect();

    #[cfg(unix)]
    let nodes = render_nodes();
    let mut jobs: Vec<Encoder> = Vec::new();
    for (name, codec, api) in built {
        match api {
            #[cfg(windows)]
            Api::Vulkan => jobs.push(Encoder::candidate(name, *codec, *api, None)),
            #[cfg(windows)]
            Api::Vaapi => (),
            #[cfg(unix)]
            Api::Vaapi | Api::Vulkan => {
                for n in &nodes {
                    jobs.push(Encoder::candidate(name, *codec, *api, Some(n.clone())));
                }
            }
            _ => jobs.push(Encoder::candidate(name, *codec, *api, None)),
        }
    }

    let handles: Vec<_> = jobs.into_iter().map(|e| thread::spawn(move || probe(e, test_encode))).collect();
    let mut ok: Vec<Encoder> = handles.into_iter().filter_map(|h| h.join().ok().flatten()).collect();
    ok.sort_by_key(|e| (e.api.rank(), e.codec as u8, e.device.clone()));
    // libaom is very slow; only keep it when SVT-AV1 is missing.
    if ok.iter().any(|e| e.name == "libsvtav1") {
        ok.retain(|e| e.name != "libaom-av1");
    }
    ok
}

#[cfg(unix)]
fn probe(e: Encoder, test: impl Fn(&Encoder) -> bool) -> Option<Encoder> {
    test(&e).then_some(e)
}

#[cfg(windows)]
fn probe(e: Encoder, test: impl Fn(&Encoder) -> bool) -> Option<Encoder> {
    let available = e.api == Api::Nvenc && crate::process::compat_path().is_file();
    probe_windows(e, available, test)
}

#[cfg(windows)]
fn probe_windows(mut e: Encoder, available: bool, test: impl Fn(&Encoder) -> bool) -> Option<Encoder> {
    if test(&e) {
        return Some(e);
    }
    if e.api != Api::Nvenc || !available {
        return None;
    }
    e.compat = true;
    test(&e).then_some(e)
}

fn test_encode(e: &Encoder) -> bool {
    let args = encoder_args(e, RateControl::Bitrate { kbps: 2000, two_pass_ok: false }, 30);
    let mut cmd = e.command();
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    cmd.args(&args.global);
    cmd.args(["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=0.3"]);
    let vf = if args.filter_tail.is_empty() { "format=yuv420p".to_string() } else { args.filter_tail.clone() };
    cmd.args(["-vf", &vf]);
    cmd.args(&args.codec);
    cmd.args(["-f", "null", "-"]);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    // Guard against drivers that hang.
    match cmd.spawn() {
        Ok(mut child) => {
            let start = std::time::Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(st)) => return st.success(),
                    Ok(None) if start.elapsed().as_secs() > 8 => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return false;
                    }
                    Ok(None) => thread::sleep(std::time::Duration::from_millis(20)),
                    Err(_) => return false,
                }
            }
        }
        Err(_) => false,
    }
}

/// Build the ffmpeg arguments for one encoder. `fps` sets the keyframe
/// interval (2 s), which keeps seeking and lossless cuts snappy.
pub fn encoder_args(e: &Encoder, rc: RateControl, fps: u32) -> EncoderArgs {
    let RateControl::Bitrate { kbps, two_pass_ok } = rc;
    let gop = (fps.max(1) * 2).to_string();
    let b = format!("{kbps}k");
    let max = format!("{}k", (kbps as f64 * 1.5) as u32);
    let buf = format!("{}k", kbps * 2);
    let mut a = EncoderArgs::default();
    let s = |v: &[&str]| v.iter().map(std::string::ToString::to_string).collect::<Vec<_>>();

    match e.api {
        Api::Nvenc => {
            a.filter_tail = "format=yuv420p".into();
            a.codec = s(&["-c:v", &e.name, "-preset", "p5", "-tune", "hq", "-rc", "vbr", "-multipass", "qres"]);
        }
        Api::Amf => {
            a.filter_tail = "format=nv12".into();
            a.codec = s(&["-c:v", &e.name, "-quality", "quality", "-rc", "vbr_peak"]);
        }
        Api::Qsv => {
            a.filter_tail = "format=nv12".into();
            a.codec = s(&["-c:v", &e.name, "-preset", "medium"]);
        }
        Api::Vaapi => {
            let dev = e.device.as_ref().map_or_else(|| "/dev/dri/renderD128".into(), |d| d.display().to_string());
            a.global = s(&["-vaapi_device", &dev]);
            a.filter_tail = "format=nv12,hwupload".into();
            a.codec = s(&["-c:v", &e.name, "-rc_mode", "VBR"]);
        }
        Api::Vulkan => {
            let dev = e.device.as_ref().map_or_default(|d| d.display().to_string());
            a.global = if dev.is_empty() {
                s(&["-init_hw_device", "vulkan=vk", "-filter_hw_device", "vk"])
            } else {
                // Vulkan selects devices by index/name, not render node; pick by
                // node order which matches Mesa's enumeration on most systems.
                let idx = render_nodes().iter().position(|n| n.display().to_string() == dev).unwrap_or(0);
                s(&["-init_hw_device", &format!("vulkan=vk:{idx}"), "-filter_hw_device", "vk"])
            };
            a.filter_tail = "format=nv12,hwupload".into();
            a.codec = s(&["-c:v", &e.name]);
        }
        Api::Software => {
            a.filter_tail = "format=yuv420p".into();
            match e.name.as_str() {
                "libx264" => {
                    a.codec = s(&["-c:v", "libx264", "-preset", "fast"]);
                    a.supports_two_pass = two_pass_ok;
                }
                "libx265" => {
                    a.codec = s(&["-c:v", "libx265", "-preset", "fast", "-x265-params", "log-level=error"]);
                }
                "libsvtav1" => a.codec = s(&["-c:v", "libsvtav1", "-preset", "8"]),
                _ => a.codec = s(&["-c:v", &e.name, "-cpu-used", "6", "-row-mt", "1"]),
            }
        }
    }
    if e.name == "libsvtav1" {
        // SVT-AV1 rejects -maxrate in VBR mode.
        a.codec.extend(s(&["-b:v", &b, "-g", &gop]));
    } else {
        a.codec.extend(s(&["-b:v", &b, "-maxrate", &max, "-bufsize", &buf, "-g", &gop]));
    }
    a
}

/// Pick the best encoder for a codec ("Auto").
pub fn best_for(list: &[Encoder], codec: Codec) -> Option<&Encoder> {
    list.iter().filter(|e| e.codec == codec).min_by_key(|e| e.api.rank())
}

// ---------------------------------------------------------------------------
// gpu-screen-recorder capabilities

#[derive(Clone, Debug, Default)]
pub struct GsrInfo {
    pub installed: bool,
    #[cfg(unix)]
    pub version: String,
    /// Codec names gsr reports it can encode (h264, hevc, av1, *_vulkan …).
    pub video_codecs: Vec<String>,
    pub capture_options: Vec<(String, String)>,
    pub audio_devices: Vec<(String, String)>,
}

#[cfg(windows)]
pub fn gsr_info() -> GsrInfo {
    GsrInfo { audio_devices: crate::audio::microphones(), ..Default::default() }
}

#[cfg(unix)]
pub fn gsr_info() -> GsrInfo {
    let mut info = GsrInfo::default();
    let Ok(out) = crate::process::command("gpu-screen-recorder").arg("--version").output() else {
        return info;
    };
    info.installed = true;
    info.version = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if info.version.is_empty() {
        info.version = String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("").trim().to_string();
    }

    if let Ok(o) = crate::process::command("gpu-screen-recorder").arg("--info").output() {
        let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
        let mut in_codecs = false;
        for line in text.lines() {
            let l = line.trim();
            if l.starts_with("section=") {
                in_codecs = l.contains("video_codecs");
                continue;
            }
            if in_codecs && !l.is_empty() {
                info.video_codecs.push(l.to_string());
            }
        }
    }
    let pairs = |arg: &str| -> Vec<(String, String)> {
        crate::process::command("gpu-screen-recorder").arg(arg).output().map_or_default(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| match l.split_once('|') {
                    Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
                    None => (l.trim().to_string(), String::new()),
                })
                .collect()
        })
    };
    info.capture_options = pairs("--list-capture-options");
    info.audio_devices = pairs("--list-audio-devices");
    info
}

impl GsrInfo {
    /// Whether gsr supports this codec name. When `--info` could not be
    /// parsed we optimistically allow everything and let gsr report errors.
    pub fn supports(&self, codec: &str) -> bool {
        self.video_codecs.is_empty() || self.video_codecs.iter().any(|c| c == codec)
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn driver_compatibility_uses_a_successful_probe_not_the_gpu_name() {
        let h264 = Encoder::candidate("h264_nvenc", Codec::H264, Api::Nvenc, None);
        let old = probe_windows(h264.clone(), true, |e| e.compat).unwrap();
        assert!(old.compat);
        assert_eq!(old.key(), h264.key());
        assert!(std::path::Path::new(old.command().get_program()).ends_with("ffmpeg-nvenc.exe"));
        let encoded = serde_json::to_string(&old).unwrap();
        assert_eq!(serde_json::from_str::<Encoder>(&encoded).unwrap(), old);
        assert!(!probe_windows(h264.clone(), true, |_| true).unwrap().compat);
        assert!(probe_windows(h264.clone(), false, |e| e.compat).is_none());
        assert!(probe_windows(h264, true, |_| false).is_none());
        let amd = Encoder::candidate("h264_amf", Codec::H264, Api::Amf, None);
        assert!(probe_windows(amd, true, |e| e.compat).is_none());
    }

    #[test]
    fn only_supported_codecs_are_offered() {
        // Simulated probe results cover hardware without NVENC, H.264-only,
        // H.264 + HEVC, and newer AV1-capable hardware.
        for count in 0..=3 {
            let supported = &Codec::ALL[..count];
            let list: Vec<_> = CANDIDATES
                .iter()
                .filter(|c| c.2 == Api::Nvenc)
                .filter_map(|&(name, codec, api)| {
                    probe_windows(Encoder::candidate(name, codec, api, None), true, |e| supported.contains(&e.codec))
                })
                .collect();
            for codec in Codec::ALL {
                assert_eq!(best_for(&list, codec).is_some(), supported.contains(&codec));
            }
        }
    }
}
