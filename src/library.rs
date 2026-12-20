//! The clip library: files on disk plus a small JSON database for titles,
//! game tags, favourites and audio track names.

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
/// Screenshots live in `<clips>/Screenshots/[<Game>/]`.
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
    /// Your folders this clip is in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<String>,
    /// Names of the audio tracks, in stream order.
    pub tracks: Vec<TrackKind>,
    /// Moments marked with the "mark" hotkey while recording, as seconds
    /// before the end of the clip (the end is when it was saved).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<f64>,
    pub probe: Option<Probe>,
    /// File size + mtime when `probe` was taken, to know when to re-probe.
    pub probe_key: Option<(u64, u64)>,
    /// Unix seconds since the file was first found missing. Details are only
    /// forgotten after `FORGET_MISSING_AFTER`, so an unmounted drive or a
    /// switched clips folder never wipes favourites and titles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_since: Option<i64>,
}

const FORGET_MISSING_AFTER: i64 = 90 * 86400;

#[derive(Clone, Debug)]
pub struct Clip {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    pub is_export: bool,
    /// A screenshot (an image in `Screenshots/`) rather than a video clip.
    pub is_shot: bool,
    /// Image size, for screenshots.
    pub dims: Option<(u32, u32)>,
    pub meta: ClipMeta,
}

impl Clip {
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
    /// Label for audio track `i`.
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

/// Background work for one clip: probe it (when `stamp` is set because the
/// file is new or changed) and make its thumbnail if it has none.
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

/// Database key: the clip's full path, so details survive a change of the
/// clips folder.
fn key_of(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

impl Library {
    pub fn new(root: PathBuf, ctx: eframe::egui::Context) -> Self {
        let db: HashMap<String, ClipMeta> =
            std::fs::read_to_string(db_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        // Older databases stored paths relative to the clips folder.
        let db = db.into_iter().map(|(k, m)| if Path::new(&k).is_relative() { (key_of(&root.join(&k)), m) } else { (k, m) }).collect();
        let (job_tx, job_rx) = channel::<ProbeJob>();
        let (msg_tx, msg_rx) = channel::<LibMsg>();
        // One worker: probing / thumbnails are I/O bound and should never
        // compete with a game for CPU.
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
            // Only screenshots are images we show; videos are always clips.
            if !is_shot && !is_video(&p) {
                continue;
            }
            let Ok(m) = std::fs::metadata(&p) else { continue };
            let modified = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let key = key_of(&p);
            let mut meta = self.db.get(&key).cloned().unwrap_or_default();
            if meta.game.is_empty() && !is_export {
                // Files sorted into <root>/<Game>/ or Screenshots/<Game>/
                // get their folder as game.
                if let Some(parent) = p.parent().filter(|pp| *pp != self.root && *pp != shots_dir) {
                    meta.game = parent.file_name().unwrap_or_default().to_string_lossy().into_owned();
                }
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

    /// Register a freshly written file with known metadata.
    pub fn add_new(&mut self, path: &Path, meta: ClipMeta) {
        self.db.insert(key_of(path), meta);
        self.save_db();
        self.rescan();
    }

    pub fn rename(&mut self, path: &Path, new_title: &str) -> Option<PathBuf> {
        let ext = path.extension().map_or_else(|| "mp4".into(), |e| e.to_string_lossy().into_owned());
        let new = unique_path(path.parent()?, &crate::game::sanitize(new_title), &ext);
        std::fs::rename(path, &new).ok()?;
        let old_key = key_of(path);
        let mut meta = self.db.remove(&old_key).unwrap_or_default();
        meta.title.clear();
        self.db.insert(key_of(&new), meta);
        self.save_db();
        self.rescan();
        Some(new)
    }

    /// Move to the desktop trash (recoverable).
    pub fn trash(&mut self, path: &Path) -> Result<(), String> {
        trash::delete(path).map_err(|e| e.to_string())?;
        self.db.remove(&key_of(path));
        self.save_db();
        self.clips.retain(|c| c.path != path);
        Ok(())
    }

    /// Games and how many clips (or, with `shots`, screenshots) each has.
    pub fn games(&self, shots: bool) -> Vec<(String, usize)> {
        let mut m: HashMap<String, usize> = HashMap::new();
        for c in self.clips.iter().filter(|c| !c.is_export && c.is_shot == shots) {
            *m.entry(c.game().to_string()).or_default() += 1;
        }
        let mut v: Vec<_> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    /// How many clips (or, with `shots`, screenshots) are in each folder.
    pub fn folder_counts(&self, shots: bool) -> HashMap<String, usize> {
        let mut m: HashMap<String, usize> = HashMap::new();
        for c in self.clips.iter().filter(|c| c.is_shot == shots) {
            for f in &c.meta.folders {
                *m.entry(f.clone()).or_default() += 1;
            }
        }
        m
    }

    /// Rename (or with `to` = None, remove) a folder on every clip, and
    /// for clips whose files are gone too, so nothing is lost.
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

    /// Change a clip's game tag (the file stays where it is).
    pub fn set_game(&mut self, path: &Path, game: &str) {
        self.update_meta(path, |m| m.game = game.to_string());
    }

    pub fn total_size(&self) -> u64 {
        self.clips.iter().map(|c| c.size).sum()
    }

    /// Size of just the clips, or just the screenshots.
    pub fn section_size(&self, shots: bool) -> u64 {
        self.clips.iter().filter(|c| c.is_shot == shots).map(|c| c.size).sum()
    }

    fn save_db(&mut self) {
        let _ = std::fs::create_dir_all(data_dir());
        forget_missing(&mut self.db, chrono::Utc::now().timestamp(), |k| Path::new(k).exists());
        if let Ok(s) = serde_json::to_string(&self.db) {
            let tmp = db_path().with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(tmp, db_path());
            }
        }
    }
}

/// Note when clips went missing and forget their details only after
/// `FORGET_MISSING_AFTER` (files that come back are un-marked).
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

/// A small JPEG of a screenshot for the grid.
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

/// Clips from the last hour are never cleaned up, so a save can't trash itself.
const CLEANUP_GRACE: std::time::Duration = std::time::Duration::from_secs(3600);

/// Clips that Storage › auto-cleanup would move to the trash, oldest first.
/// Favourites and exports are never touched and don't count toward the size
/// limit. `max_bytes == 0` / `max_age == None` switch that limit off.
pub fn cleanup_candidates(clips: &[Clip], max_bytes: u64, max_age: Option<std::time::Duration>, now: SystemTime) -> Vec<PathBuf> {
    // Screenshots are tiny and never cleaned up automatically.
    let mut eligible: Vec<&Clip> = clips.iter().filter(|c| !c.meta.favorite && !c.is_export && !c.is_shot).collect();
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
        // removable clips use 30, limit 15 -> drop the two oldest
        assert_eq!(cleanup_candidates(&clips, 15, None, now), vec![PathBuf::from("oldest"), PathBuf::from("middle")]);
        // favourites and exports alone are over the limit: nothing to do
        assert!(cleanup_candidates(&clips, 30, None, now).is_empty());
        // age: older than 30 days -> only "oldest" (favourite and export are kept)
        assert_eq!(cleanup_candidates(&clips, 0, Some(Duration::from_secs(30 * 86400)), now), vec![PathBuf::from("oldest")]);
        // both off -> nothing
        assert!(cleanup_candidates(&clips, 0, None, now).is_empty());
    }

    #[test]
    fn never_trashes_a_clip_that_was_just_saved() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86400);
        let mut fresh = clip("just-saved", 100, 0, false, false);
        fresh.modified = now - Duration::from_secs(5);
        let clips = vec![fresh, clip("fav", 1000, 9, true, false)];
        assert!(cleanup_candidates(&clips, 50, None, now).is_empty());
    }

    #[test]
    fn missing_clips_keep_their_details_for_a_while() {
        let mut db: HashMap<String, ClipMeta> = HashMap::new();
        db.insert("/drive/a.mp4".into(), ClipMeta { favorite: true, ..Default::default() });
        db.insert("/here/b.mp4".into(), ClipMeta::default());
        let on_drive = |k: &str| k.starts_with("/here");
        // the drive is unplugged: nothing is forgotten, the clip is marked
        forget_missing(&mut db, 1_000, on_drive);
        assert_eq!(db.len(), 2);
        assert_eq!(db["/drive/a.mp4"].missing_since, Some(1_000));
        // it comes back: unmarked
        forget_missing(&mut db, 2_000, |_| true);
        assert_eq!(db["/drive/a.mp4"].missing_since, None);
        // gone for good: forgotten after the grace period
        forget_missing(&mut db, 3_000, on_drive);
        forget_missing(&mut db, 3_000 + FORGET_MISSING_AFTER, on_drive);
        assert_eq!(db.keys().collect::<Vec<_>>(), vec!["/here/b.mp4"]);
    }
}
