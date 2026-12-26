use crate::hold::Hold;
use eframe::egui;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
mod deck;
mod glimpses;
mod leash;
mod player;
pub use deck::{Deck, SAME, Shows};
pub use glimpses::{Glimpses, places};
use leash::Leash;
pub use player::*;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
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
                    rate_from_timestamps(&picture_times(path, &["-t", "60"]))
                        .or((avg > 0.0).then_some(avg))
                        .or((r > 0.0).then_some(r))
                        .unwrap_or(60.0)
                };
                p.fps = p.fps.clamp(1.0, 1000.0);
                if p.duration <= 0.0 {
                    p.duration = s["duration"].as_str().and_then(|x| x.parse().ok()).unwrap_or(0.0);
                }
            }
            Some("audio") => {
                p.audio_streams += 1;
                p.audio_titles.push(s["tags"]["title"].as_str().or(s["tags"]["name"].as_str()).unwrap_or("").to_string());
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

fn picture_times(path: &Path, part: &[&str]) -> Vec<f64> {
    let listed = crate::process::command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-copyts"])
        .args(part)
        .arg("-i")
        .arg(path)
        .args(["-map", "0:v:0", "-c", "copy", "-f", "framecrc", "-"])
        .stdin(Stdio::null())
        .output();
    listed.map_or_default(|out| times_in(&String::from_utf8_lossy(&out.stdout)))
}

fn times_in(list: &str) -> Vec<f64> {
    let unit = list.lines().find_map(|l| l.strip_prefix("#tb 0: ")).map_or(0.0, parse_rate);
    let time = |l: &str| l.split(',').nth(2)?.trim().parse().ok().filter(|n: &i64| *n != i64::MIN);
    let mut all: Vec<f64> = list.lines().filter(|l| !l.starts_with('#')).filter_map(time).map(|n| n as f64 * unit).collect();
    all.sort_by(f64::total_cmp);
    all
}

pub fn measured(path: &Path) -> Option<f64> {
    picture_times(path, &[]).last().copied().filter(|d| *d > 0.0)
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

fn rate_from_timestamps(pts: &[f64]) -> Option<f64> {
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

#[derive(Clone)]
pub struct RgbaFrame {
    pub w: usize,
    pub h: usize,
    pixels: egui::ColorImage,
}

impl RgbaFrame {
    pub fn black(w: usize, h: usize) -> RgbaFrame {
        RgbaFrame { w, h, pixels: egui::ColorImage::filled([w, h], egui::Color32::BLACK) }
    }

    pub fn read(w: usize, h: usize, from: &mut impl Read) -> Option<RgbaFrame> {
        let mut frame = RgbaFrame::black(w, h);
        from.read_exact(frame.data_mut()).ok()?;
        Some(frame)
    }

    pub fn made_by(cmd: &mut Command, w: usize, h: usize) -> Option<RgbaFrame> {
        let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let frame = child.stdout.take().and_then(|mut out| RgbaFrame::read(w, h, &mut out));
        let _ = child.kill();
        let _ = child.wait();
        frame
    }

    pub fn data(&self) -> &[u8] {
        self.pixels.as_raw()
    }

    pub fn data_mut(&mut self) -> &mut [u8] {
        self.pixels.as_raw_mut()
    }

    pub fn image(self) -> egui::ColorImage {
        self.pixels
    }
}

pub fn pixels(picture: &image::RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], picture.as_raw())
}

pub fn frame_at(path: &Path, t: f64, width: u32, src: &Probe) -> Option<RgbaFrame> {
    let (w, h) = scaled(width, src.width, src.height);
    let tone = crate::hdr::to_normal(src.hdr);
    let mut cmd = crate::process::command("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-ss", &format!("{:.3}", t.max(0.0)), "-i"]).arg(path);
    cmd.args(["-frames:v", "1", "-vf", &format!("scale={w}:{h}:flags=bilinear,{tone}null"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"]);
    RgbaFrame::made_by(&mut cmd, w, h)
}

pub fn still_at(path: &Path, t: f64, width: u32, src: &Probe) -> Picture {
    let (path, src) = (path.to_path_buf(), src.clone());
    Box::new(move || frame_at(&path, t, width, &src))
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

pub type Picture = Box<dyn FnOnce() -> Option<RgbaFrame> + Send>;

pub struct FrameWorker {
    req: Arc<Mutex<Option<(f64, Picture)>>>,
    pub result: Arc<Mutex<Option<(f64, RgbaFrame)>>>,
    wake: std::sync::mpsc::Sender<()>,
}

impl FrameWorker {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let req: Arc<Mutex<Option<(f64, Picture)>>> = Arc::new(Mutex::new(None));
        let result = Arc::new(Mutex::new(None));
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let (r2, res2) = (req.clone(), result.clone());
        thread::spawn(move || {
            while rx.recv().is_ok() {
                while rx.try_recv().is_ok() {}
                let job = r2.hold().take();
                if let Some((t, picture)) = job
                    && let Some(f) = picture()
                {
                    *res2.hold() = Some((t, f));
                    ctx.request_repaint();
                }
            }
        });
        FrameWorker { req, result, wake: tx }
    }

    pub fn ask(&self, t: f64, picture: Picture) {
        *self.req.hold() = Some((t, picture));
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
        let drops = s.spawn(|| if probe.only_changes { vec![] } else { drops_from_timestamps(&picture_times(path, &[]), probe.fps) });
        let peaks = every_track(path, &tracks, None, probe.duration);
        Analysis { peaks, drops: drops.join().unwrap_or_default() }
    })
}

pub fn loudness(path: &Path, probe: &Probe, (from, to): (f64, f64)) -> Vec<f32> {
    let tracks: Vec<usize> = (0..probe.audio_streams).collect();
    let part = (from > 0.0 || to < probe.duration).then_some(from);
    let all = every_track(path, &tracks, part, to - from);
    (0..WAVE_BUCKETS).map(|i| all.iter().filter_map(|t| t.get(i)).fold(0.0, |a: f32, b| a.max(*b))).collect()
}

fn every_track(path: &Path, tracks: &[usize], from: Option<f64>, duration: f64) -> Vec<Vec<f32>> {
    waveforms(path, tracks, from, duration).unwrap_or_else(|| {
        let alone = |t: &usize| waveforms(path, &[*t], from, duration).and_then(|mut w| w.pop());
        tracks.iter().map(|t| alone(t).unwrap_or_default()).collect()
    })
}

fn waveforms(path: &Path, tracks: &[usize], from: Option<f64>, duration: f64) -> Option<Vec<Vec<f32>>> {
    const RATE: f64 = 2000.0;
    if tracks.is_empty() {
        return Some(vec![]);
    }
    let duration = duration.max(0.05);
    let part = from.map(|t| [format!("{t:.3}"), format!("{duration:.3}")]);
    let part: Vec<&str> = part.iter().flat_map(|[t, secs]| ["-ss", t, "-t", secs]).collect();
    let pad = if tracks.len() > 1 { format!(",apad=whole_dur={duration:.3}") } else { String::new() };
    let mut graph: String =
        tracks.iter().map(|t| format!("[0:a:{t}]aformat=sample_fmts=s16:sample_rates={RATE}:channel_layouts=mono{pad}[w{t}];")).collect();
    graph.extend(tracks.iter().map(|t| format!("[w{t}]")));
    graph += &if tracks.len() > 1 { format!("amerge=inputs={}[out]", tracks.len()) } else { "anull[out]".into() };
    let mut child = crate::process::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(part)
        .arg("-i")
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

fn drops_from_timestamps(pts: &[f64], fps: f64) -> Vec<FrameDrop> {
    if fps <= 0.0 || pts.len() < 2 {
        return vec![];
    }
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
impl Probe {
    pub fn names_are(&self, tracks: &[&str]) -> bool {
        let old_ffmpeg = cfg!(not(windows)) && self.audio_titles.iter().all(String::is_empty);
        self.audio_titles == tracks || (old_ffmpeg && self.audio_titles.len() == tracks.len())
    }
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
            let alone = waveforms(&src, &[t], None, p.duration).unwrap().pop().unwrap();
            let most = together.iter().zip(&alone).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(most < 0.005, "track {t} is off by {most}");
        }
        let loud = |w: &[f32]| w.iter().copied().fold(0.0, f32::max);
        assert!(loud(&a.peaks[0]) > 0.7 && loud(&a.peaks[1][..380]) > 0.05);
        assert!(loud(&a.peaks[1][420..]) < 0.01, "the shorter track is silent after it ends");
        let _ = std::fs::remove_dir_all(dir);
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
        let d = drops_from_timestamps(&pts, 60.0);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!((d[0].start - 2.0).abs() < 0.05 && (d[0].end - 3.5).abs() < 0.1, "{d:?}");
        assert!((d[0].fps - 37.0).abs() < 2.0, "{d:?}");
        assert!(d[1].end - d[1].start < 0.2, "{d:?}");
        let clean: Vec<f64> = (0..600).map(|i| i as f64 / 60.0).collect();
        assert!(drops_from_timestamps(&clean, 60.0).is_empty());
    }

    #[test]
    fn picture_times_are_read_in_order() {
        let list = "#software: Lavf\n#tb 0: 1/1000\n#media_type 0: video\n0, -40, 0, 40, 900, 0x1\n0, 0, 120, 40, 90, 0x2\n\
                    0, 40, 40, 40, 80, 0x3\n0, 80, -9223372036854775808, 40, 70, 0x4\n";
        assert_eq!(times_in(list), [0.0, 0.04, 0.12]);
        assert!(times_in("").is_empty());

        let file = std::env::temp_dir().join(format!("mimiclip-times-{}.mkv", std::process::id()));
        let made = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=160x120:rate=20:duration=3"])
            .args(["-vf", "select='lt(n,20)+gte(n,40)'", "-fps_mode", "vfr", "-c:v", "libx264", "-bf", "3"])
            .arg(&file)
            .status();
        assert!(made.unwrap().success());
        let times = picture_times(&file, &[]);
        assert!(times.len() == 40 && times.is_sorted() && (times[20] - times[19] - 1.05).abs() < 0.01, "{times:?}");
        assert!((measured(&file).unwrap() - 2.95).abs() < 0.01);
        assert_eq!(drops_from_timestamps(&times, 20.0).len(), 1, "a second is missing");
        let _ = std::fs::remove_file(file);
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
        assert_eq!(rate_from_timestamps(&pts), Some(60.0));
        let ntsc: Vec<f64> = (0..300).map(|i| i as f64 * 1001.0 / 30000.0).collect();
        assert_eq!(rate_from_timestamps(&ntsc), Some(29.97));
        let odd: Vec<f64> = (0..300).map(|i| i as f64 / 37.0).collect();
        assert_eq!(rate_from_timestamps(&odd), Some(37.0));
        assert_eq!(rate_from_timestamps(&[0.0, 0.1]), None);
        assert_eq!(snap_rate(143.6), 144.0);
        assert_eq!(snap_rate(60.001), 60.0);
    }
}
