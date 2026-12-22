use crate::config::WebcamSettings;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Camera {
    pub id: String,
    pub name: String,
}

#[cfg(windows)]
pub fn cameras() -> Vec<Camera> {
    let out = crate::process::command("ffmpeg").args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"]).output();
    out.map_or_default(|o| parse_dshow(&String::from_utf8_lossy(&o.stderr)))
}

#[cfg(unix)]
pub fn cameras() -> Vec<Camera> {
    let mut found = vec![];
    let Ok(dir) = std::fs::read_dir("/sys/class/video4linux") else { return found };
    for e in dir.flatten() {
        let sys = e.path();
        let read = |f: &str| std::fs::read_to_string(sys.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
        if read("index") != "0" {
            continue;
        }
        let id = format!("/dev/{}", e.file_name().to_string_lossy());
        let name = read("name");
        found.push(Camera { name: if name.is_empty() { id.clone() } else { name }, id });
    }
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

#[cfg_attr(unix, allow(dead_code))]
fn parse_dshow(text: &str) -> Vec<Camera> {
    text.lines()
        .filter(|l| l.trim_end().ends_with("(video)"))
        .filter_map(|l| {
            let (a, b) = (l.find('"')?, l.rfind('"')?);
            (b > a + 1).then(|| l[a + 1..b].to_string())
        })
        .map(|name| Camera { id: name.clone(), name })
        .collect()
}

pub fn sidecar(clip: &Path) -> PathBuf {
    clip.with_extension("webcam")
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

const PIECE_SECS: u32 = 2;

struct Input {
    options: Vec<String>,
    source: String,
}

fn camera_input(cfg: &WebcamSettings, plain: bool) -> Input {
    let mut options: Vec<String> = vec![];
    #[cfg(windows)]
    {
        options.extend(["-f", "dshow", "-rtbufsize", "256M"].map(String::from));
        if !plain {
            options.extend(["-video_size", "1280x720", "-framerate", "30"].map(String::from));
        }
        Input { options, source: format!("video={}", cfg.device) }
    }
    #[cfg(unix)]
    {
        options.extend(["-f", "v4l2"].map(String::from));
        if !plain {
            options.extend(["-framerate", "30", "-video_size", "1280x720"].map(String::from));
        }
        Input { options, source: cfg.device.clone() }
    }
}

#[derive(Default)]
struct Keep {
    secs: f64,
    hold: Option<f64>,
}

impl Keep {
    fn cutoff(&self, now: f64) -> f64 {
        let usual = now - self.secs - 20.0;
        self.hold.map_or(usual, |h| usual.min(h - 10.0))
    }
}

fn prune(dir: &Path, cutoff: f64, gone: &mut usize) {
    for (name, _, end) in pieces(&std::fs::read_to_string(dir.join("cam.csv")).unwrap_or_default()).into_iter().skip(*gone) {
        if end >= cutoff {
            break;
        }
        let _ = std::fs::remove_file(dir.join(name));
        *gone += 1;
    }
}

pub struct CamRecorder {
    base: PathBuf,
    dir: PathBuf,
    keep: Arc<Mutex<Keep>>,
    pruning: Option<Arc<()>>,
    child: Option<Child>,
    #[cfg(windows)]
    _job: Option<std::os::windows::io::OwnedHandle>,
    since: Option<Instant>,
    errors: Arc<Mutex<Vec<String>>>,
    pub problem: Option<String>,
    retry_at: Option<Instant>,
    plain: bool,
}

impl Default for CamRecorder {
    fn default() -> Self {
        CamRecorder::in_dir(crate::config::cache_dir().join("webcam"))
    }
}

impl CamRecorder {
    pub fn in_dir(dir: PathBuf) -> Self {
        CamRecorder {
            dir: dir.clone(),
            base: dir,
            keep: Arc::default(),
            pruning: None,
            child: None,
            #[cfg(windows)]
            _job: None,
            since: None,
            errors: Arc::default(),
            problem: None,
            retry_at: None,
            plain: false,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn running(&mut self) -> bool {
        let Some(child) = &mut self.child else { return false };
        if let Ok(None) = child.try_wait() {
            return true;
        }
        self.child = None;
        let quick = self.since.is_some_and(|s| s.elapsed() < Duration::from_secs(5));
        let said = self.errors.lock().map_or_default(|e| e.join(" "));
        crate::diagnostics::warn("Webcam", format!("The camera stopped: {}", crate::diagnostics::failure(&said)));
        if quick && !self.plain {
            self.plain = true;
        } else {
            self.problem = Some(if said.is_empty() { "The camera stopped.".into() } else { said });
            self.retry_at = Some(Instant::now() + Duration::from_secs(60));
        }
        false
    }

    pub fn may_start(&self) -> bool {
        self.retry_at.is_none_or(|t| Instant::now() >= t)
    }

    pub fn start(&mut self, cfg: &WebcamSettings, keep_secs: u32) {
        self.spawn(camera_input(cfg, self.plain), cfg.height, keep_secs);
    }

    fn spawn(&mut self, input: Input, height: u32, keep_secs: u32) {
        self.kill();
        self.dir = self.base.join(format!("run-{}", (now() * 1000.0) as u64));
        if let Err(e) = std::fs::create_dir_all(&self.dir) {
            self.problem = Some(e.to_string());
            self.retry_at = Some(Instant::now() + Duration::from_secs(60));
            return;
        }
        if let Ok(mut k) = self.keep.lock() {
            k.secs = f64::from(keep_secs);
        }
        let height = height.clamp(240, 1080);
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
            .args(&input.options)
            .args(["-use_wallclock_as_timestamps", "1", "-i", &input.source])
            .args(["-an", "-vf", &format!("scale=-2:{height}:flags=bicubic,format=yuv420p")])
            .args(["-c:v", "libx264", "-preset", "veryfast", "-tune", "zerolatency", "-crf", "26", "-g", "30"])
            .args(["-copyts", "-f", "segment", "-segment_time", &PIECE_SECS.to_string(), "-segment_format", "matroska"])
            .args(["-reset_timestamps", "1", "-segment_list_type", "csv", "-segment_list"])
            .arg(self.dir.join("cam.csv"))
            .arg(self.dir.join("cam%06d.mkv"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        match cmd.spawn() {
            Ok(mut child) => {
                #[cfg(windows)]
                {
                    self._job = crate::recorder::guard(&child).ok();
                }
                let errors = Arc::new(Mutex::new(Vec::new()));
                if let Some(err) = child.stderr.take() {
                    let keep = errors.clone();
                    std::thread::spawn(move || {
                        for line in BufReader::new(err).lines().map_while(Result::ok) {
                            if let Ok(mut k) = keep.lock() {
                                k.push(line.trim().to_string());
                                let extra = k.len().saturating_sub(3);
                                k.drain(..extra);
                            }
                        }
                    });
                }
                self.errors = errors;
                self.prune_in_background();
                self.child = Some(child);
                self.since = Some(Instant::now());
                self.problem = None;
                crate::diagnostics::info("Webcam", format!("Recording the camera at {height}p"));
            }
            Err(e) => {
                self.problem = Some(format!("Couldn't start FFmpeg: {e}"));
                self.retry_at = Some(Instant::now() + Duration::from_secs(60));
            }
        }
    }

    fn prune_in_background(&mut self) {
        let alive = Arc::new(());
        let (watch, keep, dir) = (Arc::downgrade(&alive), self.keep.clone(), self.dir.clone());
        self.pruning = Some(alive);
        std::thread::spawn(move || {
            let mut gone = 0;
            loop {
                std::thread::sleep(Duration::from_secs(10));
                if watch.upgrade().is_none() {
                    break;
                }
                let cutoff = keep.lock().map_or(0.0, |k| k.cutoff(now()));
                prune(&dir, cutoff, &mut gone);
            }
        });
    }

    pub fn keep(&self, secs: u32, hold: Option<f64>) {
        if let Ok(mut k) = self.keep.lock() {
            *k = Keep { secs: f64::from(secs), hold };
        }
    }

    fn kill(&mut self) {
        self.pruning = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
            crate::diagnostics::info("Webcam", "Stopped recording the camera");
        }
        #[cfg(windows)]
        {
            self._job = None;
        }
    }

    pub fn wipe(&self) {
        for run in std::fs::read_dir(&self.base).into_iter().flatten().flatten().map(|e| e.path()) {
            if self.child.is_none() || run != self.dir {
                let _ = std::fs::remove_dir_all(run);
            }
        }
    }

    pub fn stop(&mut self) {
        self.kill();
        self.plain = false;
        self.retry_at = None;
    }
}

impl Drop for CamRecorder {
    fn drop(&mut self) {
        self.kill();
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn pieces(csv: &str) -> Vec<(String, f64, f64)> {
    let mut latest: Vec<(String, f64, f64)> = vec![];
    for line in csv.lines() {
        let mut f = line.rsplitn(3, ',');
        let (Some(end), Some(start), Some(name)) = (f.next(), f.next(), f.next()) else { continue };
        let (Ok(start), Ok(end)) = (start.trim().parse::<f64>(), end.trim().parse::<f64>()) else { continue };
        let name = name.trim().trim_matches('"').to_string();
        latest.push((name, start, end));
    }
    latest.sort_by(|a, b| a.2.total_cmp(&b.2));
    latest
}

fn first_stamp(path: &Path) -> Option<f64> {
    let out = crate::process::command("ffprobe")
        .args(["-v", "error", "-show_entries", "format=start_time", "-of", "csv=p=0"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

pub fn cut(dir: &Path, start: f64, secs: f64, out: &Path) -> Result<(), String> {
    let end = start + secs;
    let deadline = Instant::now() + Duration::from_secs(8);
    let list = loop {
        let list = pieces(&std::fs::read_to_string(dir.join("cam.csv")).unwrap_or_default());
        if list.last().is_some_and(|p| p.2 >= end - 0.05) || Instant::now() >= deadline {
            break list;
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    let mut used: Vec<(String, f64, f64)> = list.into_iter().filter(|(n, _, b)| *b > start && dir.join(n).is_file()).collect();
    if let Some(first) = used.first_mut()
        && first.1 < 1.0
    {
        first.1 = first_stamp(&dir.join(&first.0)).filter(|s| *s > 1.0 && *s < first.2).unwrap_or(first.2 - f64::from(PIECE_SECS));
    }
    used.retain(|(_, a, _)| *a < end);
    let Some(begin) = used.first().map(|p| p.1) else { return Err("The camera has nothing for that moment".into()) };
    let mut list = String::from("ffconcat version 1.0\n");
    for (i, (name, a, b)) in used.iter().enumerate() {
        let until = used.get(i + 1).map_or(*b, |next| next.1);
        let path = dir.join(name).to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
        list += &format!("file '{path}'\nduration {:.6}\n", (until - a).max(0.001));
    }
    let list_file = dir.join(format!("cut-{}-{}.txt", std::process::id(), (start * 1000.0) as u64));
    std::fs::write(&list_file, list).map_err(|e| e.to_string())?;
    let late = begin - start;
    let skip = (-late).max(0.0);
    let pad = if late > 0.02 { format!("start_duration={late:.3}:start_mode=clone:") } else { String::new() };
    let vf = format!("tpad={pad}stop=-1:stop_mode=clone,format=yuv420p");
    let status = crate::process::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list_file)
        .args(["-ss", &format!("{skip:.3}"), "-t", &format!("{secs:.3}"), "-an", "-vf", &vf])
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-movflags", "+faststart", "-f", "mp4"])
        .arg(out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = std::fs::remove_file(&list_file);
    match status {
        Ok(s) if s.success() && out.is_file() => Ok(()),
        _ => {
            let _ = std::fs::remove_file(out);
            Err("Couldn't cut the camera for this clip".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_camera_lists_and_pieces() {
        let text = "[dshow @ 000001] \"Integrated Camera\" (video)\n[dshow @ 000001]   Alternative name \"@device_pnp_\\\\?\\usb\"\n[dshow @ 000001] \"Microphone (Realtek)\" (audio)\n[dshow @ 000001] \"OBS Virtual Camera\" (video)";
        let names: Vec<String> = parse_dshow(text).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["Integrated Camera", "OBS Virtual Camera"]);
        let csv = "cam000.mkv,0.000000,1700000002.000000\ncam001.mkv,1700000002.001000,1700000004.033000\ncam002.mkv,1700000004.034000,1700000006.000000\n";
        let p = pieces(csv);
        assert_eq!(p.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["cam000.mkv", "cam001.mkv", "cam002.mkv"]);
        assert_eq!(p[2].1, 1700000004.034);
        assert_eq!(sidecar(Path::new("a/VALORANT 2026.mp4")), Path::new("a/VALORANT 2026.webcam"));
    }

    #[test]
    fn old_pieces_go_unless_a_recording_needs_them() {
        let dir = std::env::temp_dir().join(format!("mimiclip-prune-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let list: String = (0..10).map(|i| format!("cam{i:06}.mkv,{}.0,{}.0\n", 1000 + i * 2, 1002 + i * 2)).collect();
        std::fs::write(dir.join("cam.csv"), list).unwrap();
        for i in 0..10 {
            std::fs::write(dir.join(format!("cam{i:06}.mkv")), b"x").unwrap();
        }
        let left = || std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "mkv")).count();
        let mut gone = 0;
        prune(&dir, Keep { secs: 5.0, hold: Some(1012.0) }.cutoff(1100.0), &mut gone);
        assert_eq!(left(), 10, "a recording since 1012 s keeps its pieces and a little before");
        prune(&dir, Keep { secs: 85.0, hold: None }.cutoff(1115.0), &mut gone);
        assert_eq!((left(), gone), (6, 4));
        prune(&dir, Keep { secs: 85.0, hold: None }.cutoff(1117.0), &mut gone);
        assert_eq!((left(), gone), (5, 5), "carries on where it stopped");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn brightness(path: &Path, t: f64) -> u8 {
        let out = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{t:.3}"), "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-vf", "scale=1:1", "-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap();
        out.stdout[0]
    }

    #[test]
    fn records_and_cuts_a_stand_in_camera() {
        if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("skipped: needs FFmpeg");
            return;
        }
        let dir = std::env::temp_dir().join(format!("mimiclip-cam-{}", std::process::id()));
        let mut rec = CamRecorder::in_dir(dir.join("pieces"));
        let before = now();
        let fake = Input {
            options: vec!["-f".into(), "lavfi".into()],
            source: "nullsrc=size=320x240:rate=30,format=yuv420p,geq=lum='min(20+N*0.9\\,230)':cb=128:cr=128,realtime".into(),
        };
        rec.spawn(fake, 240, 10);
        std::thread::sleep(Duration::from_millis(7500));
        assert!(rec.running(), "the stand-in camera keeps recording");
        let list = pieces(&std::fs::read_to_string(rec.dir().join("cam.csv")).unwrap());
        assert!(list.len() >= 2, "pieces are listed while it records: {list:?}");
        let first = first_stamp(&rec.dir().join(&list[0].0)).unwrap();
        assert!(first > before && first < before + 4.0, "{first} vs {before}");

        let (a, b) = (dir.join("a.mp4"), dir.join("b.mp4"));
        cut(rec.dir(), first + 1.0, 3.0, &a).unwrap();
        cut(rec.dir(), first + 2.0, 1.5, &b).unwrap();
        let len = crate::media::probe(&a).unwrap().duration;
        assert!((len - 3.0).abs() < 0.1, "cut to length: {len}");
        let (later, same) = (brightness(&a, 1.0), brightness(&b, 0.0));
        assert!(later.abs_diff(same) <= 4, "the same moment in both cuts: {later} vs {same}");
        assert!(brightness(&a, 0.0).abs_diff(later) >= 20, "a second apart looks different");

        let c = dir.join("c.mp4");
        cut(rec.dir(), first - 1.0, 2.0, &c).unwrap();
        assert!((crate::media::probe(&c).unwrap().duration - 2.0).abs() < 0.1);
        assert!(brightness(&c, 0.2) < 30, "held first picture: {}", brightness(&c, 0.2));
        rec.stop();
        drop(rec);
        assert!(!dir.join("pieces").exists(), "pieces go when it stops");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
