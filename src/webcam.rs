//! Webcam layer: records a camera next to the replay buffer, in its own
//! FFmpeg process, so the game recording never waits on it or breaks with it.
//! The camera goes into short rolling pieces stamped with the real time.
//! Saving a clip cuts the same stretch into a small `.webcam` file next to
//! the clip, and exports draw it over the video. Nothing else keeps it.
use crate::config::WebcamSettings;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Camera {
    /// What FFmpeg opens: the name on Windows, the /dev/video path on Linux.
    pub id: String,
    pub name: String,
}

/// The cameras on this computer. Listing them doesn't turn any on.
#[cfg(windows)]
pub fn cameras() -> Vec<Camera> {
    let out = crate::process::command("ffmpeg").args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"]).output();
    out.map(|o| parse_dshow(&String::from_utf8_lossy(&o.stderr))).unwrap_or_default()
}

#[cfg(unix)]
pub fn cameras() -> Vec<Camera> {
    let mut found = vec![];
    let Ok(dir) = std::fs::read_dir("/sys/class/video4linux") else { return found };
    for e in dir.flatten() {
        let sys = e.path();
        let read = |f: &str| std::fs::read_to_string(sys.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
        // A camera's first node takes pictures; the others carry metadata.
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

/// `[dshow @ 0123] "Integrated Camera" (video)` lines of `-list_devices`.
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

/// The camera file that goes with a clip.
pub fn sidecar(clip: &Path) -> PathBuf {
    clip.with_extension("webcam")
}

/// The real time now, in Unix seconds.
pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

const PIECE_SECS: u32 = 2;

/// What FFmpeg reads the camera from: the options before `-i`, then the input.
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

/// Records the camera while the replay buffer runs.
pub struct CamRecorder {
    dir: PathBuf,
    child: Option<Child>,
    #[cfg(windows)]
    _job: Option<std::os::windows::io::OwnedHandle>,
    since: Option<Instant>,
    errors: Arc<Mutex<Vec<String>>>,
    /// Why it stopped, if it stopped by itself.
    pub problem: Option<String>,
    /// Waits a while before trying again after a problem.
    retry_at: Option<Instant>,
    /// A camera that won't open as asked is tried once more as it likes.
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
            dir,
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

    /// Where the pieces are, for [`cut`].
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
        let said = self.errors.lock().map(|e| e.join(" ")).unwrap_or_default();
        crate::diagnostics::warn("Webcam", format!("The camera stopped: {}", if said.is_empty() { "no reason given" } else { &said }));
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

    /// Starts recording, keeping a little more than `keep_secs`.
    pub fn start(&mut self, cfg: &WebcamSettings, keep_secs: u32) {
        self.spawn(camera_input(cfg, self.plain), cfg.height, keep_secs);
    }

    fn spawn(&mut self, input: Input, height: u32, keep_secs: u32) {
        self.kill();
        let _ = std::fs::remove_dir_all(&self.dir);
        if let Err(e) = std::fs::create_dir_all(&self.dir) {
            self.problem = Some(e.to_string());
            self.retry_at = Some(Instant::now() + Duration::from_secs(60));
            return;
        }
        let wrap = (keep_secs + 20).div_ceil(PIECE_SECS) + 2;
        let height = height.clamp(240, 1080);
        // Every frame is stamped with the real time and the pieces keep it in
        // their list, so a clip finds its stretch of camera by the clock.
        let mut cmd = crate::process::command("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
            .args(&input.options)
            .args(["-use_wallclock_as_timestamps", "1", "-i", &input.source])
            .args(["-an", "-vf", &format!("scale=-2:{height}:flags=bicubic,format=yuv420p")])
            .args(["-c:v", "libx264", "-preset", "veryfast", "-tune", "zerolatency", "-crf", "26", "-g", "30"])
            .args(["-copyts", "-f", "segment", "-segment_time", &PIECE_SECS.to_string(), "-segment_format", "matroska"])
            .args(["-reset_timestamps", "1", "-segment_wrap", &wrap.to_string(), "-segment_list_type", "csv", "-segment_list"])
            .arg(self.dir.join("cam.csv"))
            .arg(self.dir.join("cam%03d.mkv"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        match cmd.spawn() {
            Ok(mut child) => {
                // The camera turns off with MimiClip, even if MimiClip crashes.
                // (On Linux the command already asks for that.)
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

    fn kill(&mut self) {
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

    /// Deletes the pieces once the camera is off.
    pub fn wipe(&self) {
        if self.child.is_none() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// Stops recording and forgets past problems, so the next start tries afresh.
    pub fn stop(&mut self) {
        self.kill();
        self.plain = false;
        self.retry_at = None;
    }
}

impl Drop for CamRecorder {
    fn drop(&mut self) {
        self.kill();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The finished pieces in the list: file, start and end in real time,
/// oldest first. A name used again counts by its newest entry. The very
/// first piece is listed as starting at 0.
fn pieces(csv: &str) -> Vec<(String, f64, f64)> {
    let mut latest: Vec<(String, f64, f64)> = vec![];
    for line in csv.lines() {
        let mut f = line.rsplitn(3, ',');
        let (Some(end), Some(start), Some(name)) = (f.next(), f.next(), f.next()) else { continue };
        let (Ok(start), Ok(end)) = (start.trim().parse::<f64>(), end.trim().parse::<f64>()) else { continue };
        let name = name.trim().trim_matches('"').to_string();
        latest.retain(|(n, ..)| *n != name);
        latest.push((name, start, end));
    }
    latest.sort_by(|a, b| a.2.total_cmp(&b.2));
    latest
}

/// When a file's first frame was recorded, from its own timestamps.
fn first_stamp(path: &Path) -> Option<f64> {
    let out = crate::process::command("ffprobe")
        .args(["-v", "error", "-show_entries", "format=start_time", "-of", "csv=p=0"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Cuts the camera from `start` (real time, Unix seconds) for `secs` into
/// `out`, from the pieces in `dir`. Waits a few seconds for the last piece.
/// Moments the camera missed show its nearest picture.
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
    // The first piece is listed from 0: read its start from the file.
    if let Some(first) = used.first_mut()
        && first.1 < 1.0
    {
        first.1 = first_stamp(&dir.join(&first.0)).filter(|s| *s > 1.0 && *s < first.2).unwrap_or(first.2 - f64::from(PIECE_SECS));
    }
    used.retain(|(_, a, _)| *a < end);
    let Some(begin) = used.first().map(|p| p.1) else { return Err("The camera has nothing for that moment".into()) };
    // Each piece lasts until the next begins, so the clock stays true.
    let mut list = String::from("ffconcat version 1.0\n");
    for (i, (name, a, b)) in used.iter().enumerate() {
        let until = used.get(i + 1).map_or(*b, |next| next.1);
        let path = dir.join(name).to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
        list += &format!("file '{path}'\nduration {:.6}\n", (until - a).max(0.001));
    }
    let list_file = dir.join(format!("cut-{}-{}.txt", std::process::id(), (start * 1000.0) as u64));
    std::fs::write(&list_file, list).map_err(|e| e.to_string())?;
    // The camera may have started after the clip did: hold its first picture.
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
        let csv = "cam000.mkv,0.000000,1700000002.000000\ncam001.mkv,1700000002.001000,1700000004.033000\ncam000.mkv,1700000004.034000,1700000006.000000\n";
        let p = pieces(csv);
        assert_eq!(p.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["cam001.mkv", "cam000.mkv"]);
        assert_eq!(p[1].1, 1700000004.034);
        assert_eq!(sidecar(Path::new("a/VALORANT 2026.mp4")), Path::new("a/VALORANT 2026.webcam"));
    }

    /// The brightness of a picture at `t` seconds into a video.
    fn brightness(path: &Path, t: f64) -> u8 {
        let out = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{t:.3}"), "-i"])
            .arg(path)
            .args(["-frames:v", "1", "-vf", "scale=1:1", "-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap();
        out.stdout[0]
    }

    /// A stand-in camera that gets brighter with every frame: no real camera is opened.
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
        let list = pieces(&std::fs::read_to_string(dir.join("pieces/cam.csv")).unwrap());
        assert!(list.len() >= 2, "pieces are listed while it records: {list:?}");
        // The first piece really starts after the recording did.
        let first = first_stamp(&dir.join("pieces").join(&list[0].0)).unwrap();
        assert!(first > before && first < before + 4.0, "{first} vs {before}");

        let (a, b) = (dir.join("a.mp4"), dir.join("b.mp4"));
        // Across the first piece and the next, then a second later.
        cut(rec.dir(), first + 1.0, 3.0, &a).unwrap();
        cut(rec.dir(), first + 2.0, 1.5, &b).unwrap();
        let len = crate::media::probe(&a).unwrap().duration;
        assert!((len - 3.0).abs() < 0.1, "cut to length: {len}");
        // Brightness climbs a little every frame, about 27 a second.
        let (later, same) = (brightness(&a, 1.0), brightness(&b, 0.0));
        assert!(later.abs_diff(same) <= 4, "the same moment in both cuts: {later} vs {same}");
        assert!(brightness(&a, 0.0).abs_diff(later) >= 20, "a second apart looks different");

        // Before the camera started, its first picture is held.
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
