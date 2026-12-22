use crate::config::{TrackKind, data_dir};
use crate::media::{self, Probe};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::SystemTime;

pub const EXPORTS_DIR: &str = "Exports";
pub const SHOTS_DIR: &str = "Screenshots";

pub fn is_video(p: &Path) -> bool {
    matches!(p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("mp4" | "mkv" | "mov" | "webm"))
}

pub fn is_image(p: &Path) -> bool {
    matches!(p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("png" | "jpg" | "jpeg" | "webp"))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipMeta {
    pub title: String,
    pub game: String,
    pub favorite: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    pub tracks: Vec<TrackKind>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<f64>,
    pub probe: Option<Probe>,
    pub probe_key: Option<(u64, u64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_since: Option<i64>,
    /// The app it was imported from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub imported: Option<String>,
    /// The webcam saved with it, in the `.webcam` file beside it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webcam: Option<crate::config::WebcamLayer>,
}

const FORGET_MISSING_AFTER: i64 = 90 * 86400;

#[derive(Clone, Debug)]
pub struct Clip {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    pub is_export: bool,
    pub is_shot: bool,
    pub dims: Option<(u32, u32)>,
    pub meta: ClipMeta,
}

pub fn display_time(timestamp: jiff::Timestamp) -> String {
    timestamp.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%b %-d, %H:%M").to_string()
}

impl Clip {
    pub fn local_time(&self) -> String {
        jiff::Timestamp::try_from(self.modified).map(display_time).unwrap_or_else(|_| "Unknown date".to_owned())
    }

    pub fn title(&self) -> String {
        if !self.meta.title.is_empty() {
            return self.meta.title.clone();
        }
        self.path.file_stem().map_or_default(|s| s.to_string_lossy().into_owned())
    }
    pub fn game(&self) -> &str {
        if self.meta.game.is_empty() { "Unsorted" } else { &self.meta.game }
    }
    pub fn duration(&self) -> f64 {
        self.meta.probe.as_ref().map_or(0.0, |p| p.duration)
    }
    pub fn thumb_path(&self) -> PathBuf {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.path.hash(&mut h);
        self.size.hash(&mut h);
        crate::config::cache_dir().join("thumbs").join(format!("{:016x}.jpg", h.finish()))
    }
    /// The audio tracks that are a microphone, by what MimiClip saved or by
    /// the track's name in the file.
    pub fn mic_tracks(&self) -> Vec<usize> {
        let n = self.meta.probe.as_ref().map_or(self.meta.tracks.len(), |p| p.audio_streams);
        (0..n)
            .filter(|&i| match self.meta.tracks.get(i) {
                Some(k) => *k == TrackKind::Mic,
                None => self.meta.probe.as_ref().and_then(|p| p.audio_titles.get(i)).is_some_and(|t| {
                    let t = t.trim().to_ascii_lowercase();
                    t == "mic" || t == "microphone"
                }),
            })
            .collect()
    }

    pub fn track_label(&self, i: usize) -> String {
        if let Some(k) = self.meta.tracks.get(i) {
            return k.label().to_string();
        }
        if let Some(t) = self.meta.probe.as_ref().and_then(|p| p.audio_titles.get(i)).filter(|t| !t.is_empty()) {
            return t.clone();
        }
        format!("Track {}", i + 1)
    }
}

pub enum LibMsg {
    Probed(PathBuf, Probe, (u64, u64)),
    Thumb,
}

struct ProbeJob {
    path: PathBuf,
    stamp: Option<(u64, u64)>,
    duration: f64,
    thumb: PathBuf,
    image: bool,
}

pub struct Library {
    pub root: PathBuf,
    pub clips: Vec<Clip>,
    db: HashMap<String, ClipMeta>,
    tx: Sender<ProbeJob>,
    pub rx: Receiver<LibMsg>,
}

fn db_path() -> PathBuf {
    data_dir().join("library.json")
}

fn key_of(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

impl Library {
    pub fn new(root: PathBuf, ctx: eframe::egui::Context) -> Self {
        let db: HashMap<String, ClipMeta> =
            std::fs::read_to_string(db_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let db = db.into_iter().map(|(k, m)| if Path::new(&k).is_relative() { (key_of(&root.join(&k)), m) } else { (k, m) }).collect();
        let (job_tx, job_rx) = channel::<ProbeJob>();
        let (msg_tx, msg_rx) = channel::<LibMsg>();
        thread::spawn(move || {
            while let Ok(ProbeJob { path, stamp, mut duration, thumb, image }) = job_rx.recv() {
                if image {
                    if !thumb.exists() && image_thumbnail(&path, &thumb) {
                        let _ = msg_tx.send(LibMsg::Thumb);
                    }
                    ctx.request_repaint();
                    continue;
                }
                if let Some(k) = stamp
                    && let Some(p) = media::probe(&path)
                {
                    duration = p.duration;
                    let _ = msg_tx.send(LibMsg::Probed(path.clone(), p, k));
                }
                if !thumb.exists() && duration > 0.0 && media::make_thumbnail(&path, &thumb, duration) {
                    let _ = msg_tx.send(LibMsg::Thumb);
                }
                ctx.request_repaint();
            }
        });
        let mut lib = Library { root, clips: vec![], db, tx: job_tx, rx: msg_rx };
        lib.rescan();
        lib
    }

    pub fn set_root(&mut self, root: PathBuf) {
        self.root = root;
        self.rescan();
    }

    pub fn rescan(&mut self) {
        let _ = std::fs::create_dir_all(&self.root);
        let mut files = vec![];
        collect(&self.root, 0, &mut files);
        let mut clips = vec![];
        let shots_dir = self.root.join(SHOTS_DIR);
        for p in files {
            let top = p.strip_prefix(&self.root).ok().and_then(|r| r.components().next()).map(|c| c.as_os_str().to_owned());
            let is_export = top.as_deref().is_some_and(|c| c == EXPORTS_DIR);
            let is_shot = top.as_deref().is_some_and(|c| c == SHOTS_DIR) && is_image(&p);
            if !is_shot && !is_video(&p) {
                continue;
            }
            let Ok(m) = std::fs::metadata(&p) else { continue };
            let modified = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let key = key_of(&p);
            let mut meta = self.db.get(&key).cloned().unwrap_or_default();
            if meta.game.is_empty()
                && !is_export
                && let Some(parent) = p.parent().filter(|pp| *pp != self.root && *pp != shots_dir)
            {
                meta.game = parent.file_name().unwrap_or_default().to_string_lossy().into_owned();
            }
            let dims = if is_shot { image::image_dimensions(&p).ok() } else { None };
            let stamp = (m.len(), modified.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()));
            let clip = Clip { path: p.clone(), size: m.len(), modified, is_export, is_shot, dims, meta };
            let thumb = clip.thumb_path();
            if is_shot {
                if !thumb.exists() {
                    let _ = self.tx.send(ProbeJob { path: p, stamp: None, duration: 0.0, thumb, image: true });
                }
            } else {
                let need_probe = clip.meta.probe_key != Some(stamp) || clip.meta.probe.as_ref().is_none_or(|p| p.rev < media::PROBE_REV);
                if need_probe || !thumb.exists() {
                    let _ = self.tx.send(ProbeJob {
                        path: p,
                        stamp: need_probe.then_some(stamp),
                        duration: clip.duration(),
                        thumb,
                        image: false,
                    });
                }
            }
            clips.push(clip);
        }
        clips.sort_by_key(|c| std::cmp::Reverse(c.modified));
        crate::diagnostics::detail("Library", format!("Scan complete | {} clips", clips.len()));
        self.clips = clips;
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            match msg {
                LibMsg::Probed(path, probe, stamp) => {
                    if let Some(c) = self.clips.iter_mut().find(|c| c.path == path) {
                        c.meta.probe = Some(probe);
                        c.meta.probe_key = Some(stamp);
                        let k = key_of(&path);
                        self.db.insert(k, c.meta.clone());
                    }
                }
                LibMsg::Thumb => {}
            }
        }
        if changed {
            self.save_db();
        }
        changed
    }

    pub fn update_meta(&mut self, path: &Path, f: impl FnOnce(&mut ClipMeta)) {
        if let Some(c) = self.clips.iter_mut().find(|c| c.path == path) {
            f(&mut c.meta);
            let k = key_of(path);
            self.db.insert(k, c.meta.clone());
            self.save_db();
        }
    }

    pub fn add_new(&mut self, path: &Path, meta: ClipMeta) {
        self.db.insert(key_of(path), meta);
        self.save_db();
        self.rescan();
    }

    /// Adds many clips at once, with one scan.
    pub fn add_many(&mut self, clips: Vec<(PathBuf, ClipMeta)>) {
        for (path, meta) in clips {
            self.db.insert(key_of(&path), meta);
        }
        self.save_db();
        self.rescan();
    }

    pub fn rename(&mut self, path: &Path, new_title: &str) -> Option<PathBuf> {
        let ext = path.extension().map_or_else(|| "mp4".into(), |e| e.to_string_lossy().into_owned());
        let new = unique_path(path.parent()?, &crate::game::sanitize(new_title), &ext);
        std::fs::rename(path, &new).ok()?;
        // The webcam file goes with it.
        let _ = std::fs::rename(crate::webcam::sidecar(path), crate::webcam::sidecar(&new));
        let old_key = key_of(path);
        let mut meta = self.db.remove(&old_key).unwrap_or_default();
        meta.title.clear();
        self.db.insert(key_of(&new), meta);
        self.save_db();
        self.rescan();
        Some(new)
    }

    pub fn trash(&mut self, path: &Path) -> Result<(), String> {
        trash::delete(path).map_err(|e| e.to_string())?;
        let cam = crate::webcam::sidecar(path);
        if cam.is_file() {
            let _ = trash::delete(&cam);
        }
        self.db.remove(&key_of(path));
        self.save_db();
        self.clips.retain(|c| c.path != path);
        Ok(())
    }

    pub fn games(&self, shots: bool) -> Vec<(String, usize)> {
        let mut m: HashMap<String, usize> = HashMap::new();
        for c in self.clips.iter().filter(|c| !c.is_export && c.is_shot == shots) {
            *m.entry(c.game().to_string()).or_default() += 1;
        }
        let mut v: Vec<_> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    pub fn folder_counts(&self, shots: bool) -> HashMap<String, usize> {
        let mut m: HashMap<String, usize> = HashMap::new();
        for c in self.clips.iter().filter(|c| c.is_shot == shots) {
            for f in &c.meta.folders {
                *m.entry(f.clone()).or_default() += 1;
            }
        }
        m
    }

    pub fn rename_folder(&mut self, from: &str, to: Option<&str>) {
        let fix = |m: &mut ClipMeta| {
            if let Some(i) = m.folders.iter().position(|f| f == from) {
                m.folders.remove(i);
                if let Some(t) = to
                    && !m.folders.iter().any(|f| f == t)
                {
                    m.folders.insert(i, t.to_string());
                }
            }
        };
        for c in &mut self.clips {
            fix(&mut c.meta);
        }
        for m in self.db.values_mut() {
            fix(m);
        }
        self.save_db();
    }

    pub fn set_game(&mut self, path: &Path, game: &str) {
        self.update_meta(path, |m| m.game = game.to_string());
    }

    pub fn total_size(&self) -> u64 {
        self.clips.iter().map(|c| c.size).sum()
    }

    pub fn section_size(&self, shots: bool) -> u64 {
        self.clips.iter().filter(|c| c.is_shot == shots).map(|c| c.size).sum()
    }

    fn save_db(&mut self) {
        let _ = std::fs::create_dir_all(data_dir());
        forget_missing(&mut self.db, jiff::Timestamp::now().as_second(), |k| Path::new(k).exists());
        if let Ok(s) = serde_json::to_string(&self.db) {
            let tmp = db_path().with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(tmp, db_path());
            }
        }
    }
}

fn forget_missing(db: &mut HashMap<String, ClipMeta>, now: i64, exists: impl Fn(&str) -> bool) {
    db.retain(|k, m| {
        if exists(k) {
            m.missing_since = None;
            true
        } else {
            now - *m.missing_since.get_or_insert(now) < FORGET_MISSING_AFTER
        }
    });
}

fn collect(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            if depth < 2 {
                collect(&p, depth + 1, out);
            }
        } else if is_video(&p) || is_image(&p) {
            out.push(p);
        }
    }
}

fn image_thumbnail(path: &Path, out: &Path) -> bool {
    let Ok(img) = image::open(path) else { return false };
    if let Some(dir) = out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let small = img.thumbnail(640, 360).to_rgb8();
    let tmp = out.with_extension("part");
    let ok = small.save_with_format(&tmp, image::ImageFormat::Jpeg).is_ok();
    ok && std::fs::rename(&tmp, out).is_ok()
}

/// Like `unique_path`, but creates the (empty) file so a second writer
/// running at the same moment can't pick the same name.
#[cfg(unix)]
pub fn claim_unique_path(dir: &Path, stem: &str, ext: &str) -> std::io::Result<PathBuf> {
    loop {
        let p = unique_path(dir, stem, ext);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

pub fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    p
}

const CLEANUP_GRACE: std::time::Duration = std::time::Duration::from_secs(3600);

/// The clips auto-cleanup would remove, oldest first. Favourites, exports,
/// screenshots and, with `keep_imported`, clips imported from other apps are
/// never removed and don't count towards the size limit.
pub fn cleanup_candidates(
    clips: &[Clip],
    max_bytes: u64,
    max_age: Option<std::time::Duration>,
    keep_imported: bool,
    now: SystemTime,
) -> Vec<PathBuf> {
    let mut eligible: Vec<&Clip> =
        clips.iter().filter(|c| !c.meta.favorite && !c.is_export && !c.is_shot && !(keep_imported && c.meta.imported.is_some())).collect();
    eligible.sort_by_key(|c| c.modified);
    let mut total: u64 = eligible.iter().map(|c| c.size).sum();
    eligible.retain(|c| now.duration_since(c.modified).is_ok_and(|age| age > CLEANUP_GRACE));
    let mut out = Vec::new();
    for c in eligible {
        let too_old = max_age.is_some_and(|a| now.duration_since(c.modified).is_ok_and(|d| d > a));
        let too_big = max_bytes > 0 && total > max_bytes;
        if too_old || too_big {
            total = total.saturating_sub(c.size);
            out.push(c.path.clone());
        }
    }
    out
}

#[cfg(test)]
mod cleanup_tests {
    use super::*;
    use std::time::Duration;

    fn clip(name: &str, size: u64, days_old: u64, fav: bool, export: bool) -> Clip {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86400);
        Clip {
            path: PathBuf::from(name),
            size,
            modified: now - Duration::from_secs(days_old * 86400),
            is_export: export,
            is_shot: false,
            dims: None,
            meta: ClipMeta { favorite: fav, ..Default::default() },
        }
    }

    #[test]
    fn keeps_favourites_and_exports_and_goes_oldest_first() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86400);
        let clips = vec![
            clip("new", 10, 1, false, false),
            clip("old-fav", 10, 50, true, false),
            clip("old-export", 10, 60, false, true),
            clip("oldest", 10, 40, false, false),
            clip("middle", 10, 20, false, false),
        ];
        assert_eq!(cleanup_candidates(&clips, 15, None, true, now), vec![PathBuf::from("oldest"), PathBuf::from("middle")]);
        assert!(cleanup_candidates(&clips, 30, None, true, now).is_empty());
        assert_eq!(cleanup_candidates(&clips, 0, Some(Duration::from_secs(30 * 86400)), true, now), vec![PathBuf::from("oldest")]);
        assert!(cleanup_candidates(&clips, 0, None, true, now).is_empty());
    }

    #[test]
    fn never_trashes_a_clip_that_was_just_saved() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86400);
        let mut fresh = clip("just-saved", 100, 0, false, false);
        fresh.modified = now - Duration::from_secs(5);
        let clips = vec![fresh, clip("fav", 1000, 9, true, false)];
        assert!(cleanup_candidates(&clips, 50, None, true, now).is_empty());
    }

    #[test]
    fn missing_clips_keep_their_details_for_a_while() {
        let mut db: HashMap<String, ClipMeta> = HashMap::new();
        db.insert("/drive/a.mp4".into(), ClipMeta { favorite: true, ..Default::default() });
        db.insert("/here/b.mp4".into(), ClipMeta::default());
        let on_drive = |k: &str| k.starts_with("/here");
        forget_missing(&mut db, 1_000, on_drive);
        assert_eq!(db.len(), 2);
        assert_eq!(db["/drive/a.mp4"].missing_since, Some(1_000));
        forget_missing(&mut db, 2_000, |_| true);
        assert_eq!(db["/drive/a.mp4"].missing_since, None);
        forget_missing(&mut db, 3_000, on_drive);
        forget_missing(&mut db, 3_000 + FORGET_MISSING_AFTER, on_drive);
        assert_eq!(db.keys().collect::<Vec<_>>(), vec!["/here/b.mp4"]);
    }
}

#[cfg(test)]
mod import_cleanup_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn imported_clips_are_kept_unless_the_user_says_otherwise() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86400);
        let old = |name: &str, imported: Option<&str>| Clip {
            path: PathBuf::from(name),
            size: 10,
            modified: now - Duration::from_secs(60 * 86400),
            is_export: false,
            is_shot: false,
            dims: None,
            meta: ClipMeta { imported: imported.map(Into::into), ..Default::default() },
        };
        let clips = vec![old("mine", None), old("from-medal", Some("Medal"))];
        let month = Some(Duration::from_secs(30 * 86400));
        assert_eq!(cleanup_candidates(&clips, 0, month, true, now), vec![PathBuf::from("mine")]);
        assert_eq!(cleanup_candidates(&clips, 0, month, false, now).len(), 2);
        // Kept clips don't count towards the size limit either.
        assert!(cleanup_candidates(&clips, 15, None, true, now).is_empty());
    }
}
