use crate::config::{TrackKind, data_dir};
use crate::media::{self, Probe};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub const EXPORTS_DIR: &str = "Exports";
pub const SHOTS_DIR: &str = "Screenshots";

pub fn is_video(p: &Path) -> bool {
    matches!(p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("mp4" | "mkv" | "mov" | "webm"))
}

pub fn is_gif(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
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
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub session: bool,
    pub probe: Option<Probe>,
    pub probe_key: Option<(u64, u64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_since: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub imported: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webcam: Option<crate::config::WebcamLayer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presses: Option<crate::config::PressLook>,
}

const FORGET_MISSING_AFTER: i64 = 90 * 86400;
pub const SAVE_EVERY: Duration = Duration::from_secs(2);
const MOST_NESTED: usize = 2;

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
        jiff::Timestamp::try_from(self.modified).map_or_else(|_| "Unknown date".to_owned(), display_time)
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
    pub fn tracks_of(&self, kind: TrackKind) -> Vec<usize> {
        let n = self.meta.probe.as_ref().map_or(self.meta.tracks.len(), |p| p.audio_streams);
        (0..n).filter(|&i| self.track_kind(i) == Some(kind)).collect()
    }

    pub fn track_kind(&self, i: usize) -> Option<TrackKind> {
        if let Some(kind) = self.meta.tracks.get(i) {
            return Some(*kind);
        }
        let title = self.meta.probe.as_ref()?.audio_titles.get(i)?.trim().to_ascii_lowercase();
        match title.as_str() {
            "mic" | "microphone" => Some(TrackKind::Mic),
            "game" => Some(TrackKind::Game),
            "chat" | "voice" | "voice chat" | "discord" => Some(TrackKind::Chat),
            "music" | "media" | "spotify" => Some(TrackKind::Music),
            _ => None,
        }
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
    Listed(Vec<PathBuf>),
}

enum Job {
    Read(ProbeJob),
    List(PathBuf),
}

struct ProbeJob {
    path: PathBuf,
    stamp: Option<(u64, u64)>,
    duration: f64,
    hdr: Option<u32>,
    thumb: PathBuf,
    image: bool,
}

pub struct Library {
    pub root: PathBuf,
    pub clips: Vec<Clip>,
    db: HashMap<String, ClipMeta>,
    saved: Option<Instant>,
    unsaved: bool,
    tx: Sender<Job>,
    pub rx: Receiver<LibMsg>,
}

fn db_path() -> PathBuf {
    data_dir().join("library.json")
}

fn key_of(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub const SIDECARS: [fn(&Path) -> PathBuf; 2] = [crate::webcam::sidecar, crate::presses::sidecar];

fn read_db(file: &Path) -> HashMap<String, ClipMeta> {
    let Ok(text) = std::fs::read_to_string(file) else { return HashMap::new() };
    if let Ok(db) = serde_json::from_str(&text) {
        return db;
    }
    let _ = std::fs::copy(file, file.with_extension("json.broken"));
    crate::diagnostics::warn("Library", "Some clip details couldn't be read, the rest were kept");
    let all: HashMap<String, serde_json::Value> = serde_json::from_str(&text).unwrap_or_default();
    all.into_iter().filter_map(|(k, v)| Some((k, serde_json::from_value(v).ok()?))).collect()
}

impl Library {
    pub fn new(root: PathBuf, ctx: eframe::egui::Context) -> Self {
        let db = read_db(&db_path());
        let db = db.into_iter().map(|(k, m)| if Path::new(&k).is_relative() { (key_of(&root.join(&k)), m) } else { (k, m) }).collect();
        let (job_tx, job_rx) = channel::<Job>();
        let (msg_tx, msg_rx) = channel::<LibMsg>();
        thread::spawn(move || {
            while let Ok(job) = job_rx.recv() {
                let ProbeJob { path, stamp, mut duration, mut hdr, thumb, image } = match job {
                    Job::Read(job) => job,
                    Job::List(root) => {
                        let _ = msg_tx.send(LibMsg::Listed(clip_files(&root)));
                        ctx.request_repaint();
                        continue;
                    }
                };
                if image {
                    if !thumb.exists() {
                        image_thumbnail(&path, &thumb);
                    }
                    ctx.request_repaint();
                    continue;
                }
                if let Some(k) = stamp
                    && let Some(p) = media::probe(&path)
                {
                    duration = p.duration;
                    if p.hdr.is_some() && hdr.is_none() {
                        let _ = std::fs::remove_file(&thumb);
                    }
                    hdr = p.hdr;
                    let _ = msg_tx.send(LibMsg::Probed(path.clone(), p, k));
                }
                if !thumb.exists() && duration > 0.0 {
                    media::make_thumbnail(&path, &thumb, duration, hdr);
                }
                ctx.request_repaint();
            }
        });
        let mut lib = Library { root, clips: vec![], db, saved: None, unsaved: false, tx: job_tx, rx: msg_rx };
        lib.rescan();
        lib
    }

    pub fn set_root(&mut self, root: PathBuf) {
        self.root = root;
        self.rescan();
    }

    pub fn rescan(&mut self) {
        let _ = std::fs::create_dir_all(&self.root);
        let known: HashMap<PathBuf, Clip> =
            std::mem::take(&mut self.clips).into_iter().filter(|c| c.is_shot).map(|c| (c.path.clone(), c)).collect();
        let mut clips: Vec<Clip> = clip_files(&self.root).into_iter().filter_map(|p| self.read_clip(p, &known)).collect();
        clips.sort_by_key(|c| std::cmp::Reverse(c.modified));
        crate::diagnostics::detail("Library", format!("Scan complete | {} clips", clips.len()));
        self.clips = clips;
        self.forget_missing();
    }

    fn read_clip(&self, p: PathBuf, known: &HashMap<PathBuf, Clip>) -> Option<Clip> {
        let (is_export, is_shot) = kind(&self.root, &p)?;
        let m = std::fs::metadata(&p).ok()?;
        let modified = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let mut meta = self.db.get(&key_of(&p)).cloned().unwrap_or_default();
        if meta.game.is_empty()
            && !is_export
            && let Some(parent) = p.parent().filter(|pp| *pp != self.root && *pp != self.root.join(SHOTS_DIR))
        {
            meta.game = parent.file_name().unwrap_or_default().to_string_lossy().into_owned();
        }
        let same = known.get(&p).filter(|c| c.size == m.len() && c.modified == modified).and_then(|c| c.dims);
        let dims = if is_shot { same.or_else(|| image::image_dimensions(&p).ok()) } else { None };
        let clip = Clip { path: p, size: m.len(), modified, is_export, is_shot, dims, meta };
        self.prepare(&clip);
        Some(clip)
    }

    fn prepare(&self, clip: &Clip) {
        let stamp = (clip.size, clip.modified.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()));
        let probe = clip.meta.probe.as_ref();
        let need_probe = !clip.is_shot && (clip.meta.probe_key != Some(stamp) || probe.is_none_or(|p| p.rev < media::PROBE_REV));
        let thumb = clip.thumb_path();
        if need_probe || !thumb.exists() {
            let _ = self.tx.send(Job::Read(ProbeJob {
                path: clip.path.clone(),
                stamp: need_probe.then_some(stamp),
                duration: clip.duration(),
                hdr: probe.and_then(|p| p.hdr),
                thumb,
                image: clip.is_shot,
            }));
        }
    }

    pub fn show_file(&mut self, path: &Path) {
        self.clips.retain(|c| c.path != path);
        if !listed(&self.root, path) {
            return;
        }
        if let Some(clip) = self.read_clip(path.to_path_buf(), &HashMap::new()) {
            let at = self.clips.partition_point(|c| c.modified > clip.modified);
            self.clips.insert(at, clip);
        }
    }

    fn match_folder(&mut self, files: &[PathBuf]) {
        let found: HashSet<&PathBuf> = files.iter().collect();
        self.clips.retain(|c| found.contains(&c.path) || c.path.exists());
        let shown: HashSet<PathBuf> = self.clips.iter().map(|c| c.path.clone()).collect();
        for new in files.iter().filter(|f| !shown.contains(*f)) {
            self.show_file(new);
        }
    }

    pub fn poll(&mut self) -> bool {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                LibMsg::Probed(path, probe, stamp) => {
                    if let Some(c) = self.clips.iter_mut().find(|c| c.path == path) {
                        c.meta.probe = Some(probe);
                        c.meta.probe_key = Some(stamp);
                        self.db.insert(key_of(&path), c.meta.clone());
                        self.unsaved = true;
                    }
                }
                LibMsg::Listed(files) => self.match_folder(&files),
            }
        }
        if self.saved.is_none_or(|t| t.elapsed() >= SAVE_EVERY) {
            self.save_changes();
        }
        self.unsaved
    }

    pub fn save_changes(&mut self) {
        if self.unsaved {
            self.save_db();
        }
    }

    pub fn update_meta(&mut self, path: &Path, f: impl FnOnce(&mut ClipMeta)) {
        if let Some(c) = self.clips.iter_mut().find(|c| c.path == path) {
            f(&mut c.meta);
            self.db.insert(key_of(path), c.meta.clone());
            self.unsaved = true;
        }
    }

    pub fn update_many(&mut self, paths: &[PathBuf], f: impl Fn(&mut ClipMeta)) {
        let picked: HashSet<&PathBuf> = paths.iter().collect();
        for c in self.clips.iter_mut().filter(|c| picked.contains(&c.path)) {
            f(&mut c.meta);
            self.db.insert(key_of(&c.path), c.meta.clone());
        }
        self.unsaved = true;
    }

    pub fn add_new(&mut self, path: &Path, meta: ClipMeta) {
        self.add_many(vec![(path.to_path_buf(), meta)]);
    }

    pub fn add_many(&mut self, clips: Vec<(PathBuf, ClipMeta)>) {
        for (path, meta) in clips {
            self.db.insert(key_of(&path), meta);
            self.show_file(&path);
        }
        self.save_db();
        let _ = self.tx.send(Job::List(self.root.clone()));
    }

    pub fn rename(&mut self, path: &Path, new_title: &str) -> Option<PathBuf> {
        let ext = path.extension().map_or_else(|| "mp4".into(), |e| e.to_string_lossy().into_owned());
        let new = unique_path(path.parent()?, &crate::game::sanitize(new_title), &ext);
        std::fs::rename(path, &new).ok()?;
        for of in SIDECARS {
            let _ = std::fs::rename(of(path), of(&new));
        }
        let old_key = key_of(path);
        let mut meta = self.db.remove(&old_key).unwrap_or_default();
        meta.title.clear();
        self.clips.retain(|c| c.path != path);
        self.add_new(&new, meta);
        Some(new)
    }

    pub fn trash(&mut self, paths: &[PathBuf]) -> Vec<String> {
        let mut gone = HashSet::new();
        let mut failed = Vec::new();
        for path in paths {
            if let Err(e) = trash::delete(path) {
                failed.push(e.to_string());
                continue;
            }
            for file in SIDECARS.map(|of| of(path)).iter().filter(|f| f.is_file()) {
                let _ = trash::delete(file);
            }
            self.db.remove(&key_of(path));
            gone.insert(path);
        }
        if !gone.is_empty() {
            self.save_db();
            self.clips.retain(|c| !gone.contains(&c.path));
        }
        failed
    }

    pub fn games(&self, shots: bool) -> Vec<(String, usize)> {
        let mut m: HashMap<&str, usize> = HashMap::new();
        for c in self.clips.iter().filter(|c| !c.is_export && c.is_shot == shots) {
            *m.entry(c.game()).or_default() += 1;
        }
        let mut v: Vec<_> = m.into_iter().map(|(g, n)| (g.to_string(), n)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    pub fn folder_counts(&self, shots: bool) -> HashMap<String, usize> {
        let mut m: HashMap<&str, usize> = HashMap::new();
        for f in self.clips.iter().filter(|c| c.is_shot == shots).flat_map(|c| &c.meta.folders) {
            *m.entry(f).or_default() += 1;
        }
        m.into_iter().map(|(f, n)| (f.to_string(), n)).collect()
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

    pub fn total_size(&self) -> u64 {
        self.clips.iter().map(|c| c.size).sum()
    }

    pub fn section_size(&self, shots: bool) -> u64 {
        self.clips.iter().filter(|c| c.is_shot == shots).map(|c| c.size).sum()
    }

    pub fn drop_old_thumbs(&self) {
        let dir = crate::config::cache_dir().join("thumbs");
        let known: HashSet<PathBuf> = self.clips.iter().map(Clip::thumb_path).collect();
        if !known.is_empty() {
            std::thread::spawn(move || drop_old_thumbs(&dir, &known));
        }
    }

    fn forget_missing(&mut self) {
        let here: HashSet<String> = self.clips.iter().map(|c| key_of(&c.path)).collect();
        if forget_missing(&mut self.db, jiff::Timestamp::now().as_second(), |k| here.contains(k) || Path::new(k).exists()) {
            self.save_db();
        }
    }

    fn save_db(&mut self) {
        (self.saved, self.unsaved) = (Some(Instant::now()), false);
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(s) = serde_json::to_string(&self.db) {
            let tmp = db_path().with_extension("json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(tmp, db_path());
            }
        }
    }
}

fn drop_old_thumbs(dir: &Path, known: &HashSet<PathBuf>) {
    let day = Duration::from_secs(86_400);
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = file.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age > day));
        if old && !known.contains(&file.path()) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

fn forget_missing(db: &mut HashMap<String, ClipMeta>, now: i64, exists: impl Fn(&str) -> bool) -> bool {
    let mut changed = false;
    db.retain(|k, m| {
        if exists(k) {
            changed |= m.missing_since.take().is_some();
            return true;
        }
        changed |= m.missing_since.is_none();
        let keep = now - *m.missing_since.get_or_insert(now) < FORGET_MISSING_AFTER;
        changed |= !keep;
        keep
    });
    changed
}

fn listed(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|inside| {
        let parts: Vec<_> = inside.components().map(|c| c.as_os_str().to_string_lossy()).collect();
        parts.len() <= MOST_NESTED + 1 && !parts.iter().any(|p| p.starts_with('.'))
    })
}

fn kind(root: &Path, p: &Path) -> Option<(bool, bool)> {
    let top = p.strip_prefix(root).ok().and_then(|r| r.components().next()).map(|c| c.as_os_str());
    let is_export = top.is_some_and(|c| c == EXPORTS_DIR);
    let is_shot = top.is_some_and(|c| c == SHOTS_DIR) && is_image(p);
    (is_shot || is_video(p) || (is_export && is_gif(p))).then_some((is_export, is_shot))
}

fn clip_files(root: &Path) -> Vec<PathBuf> {
    let mut files = vec![];
    collect(root, 0, &mut files);
    files.retain(|p| kind(root, p).is_some());
    files
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir() || (t.is_symlink() && p.is_dir())) {
            if depth < MOST_NESTED {
                collect(&p, depth + 1, out);
            }
        } else if is_video(&p) || is_image(&p) || is_gif(&p) {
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

const CLEANUP_GRACE: Duration = Duration::from_secs(3600);

pub fn cleanup_candidates(
    clips: &[Clip],
    max_bytes: u64,
    max_age: Option<Duration>,
    keep_imported: bool,
    keep_sessions: bool,
    now: SystemTime,
) -> Vec<PathBuf> {
    let kept = |c: &Clip| {
        c.meta.favorite || c.is_export || c.is_shot || (keep_imported && c.meta.imported.is_some()) || (keep_sessions && c.meta.session)
    };
    let mut eligible: Vec<&Clip> = clips.iter().filter(|c| !kept(c)).collect();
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
        assert_eq!(cleanup_candidates(&clips, 15, None, true, true, now), vec![PathBuf::from("oldest"), PathBuf::from("middle")]);
        assert!(cleanup_candidates(&clips, 30, None, true, true, now).is_empty());
        assert_eq!(cleanup_candidates(&clips, 0, Some(Duration::from_secs(30 * 86400)), true, true, now), vec![PathBuf::from("oldest")]);
        assert!(cleanup_candidates(&clips, 0, None, true, true, now).is_empty());
        let mut session = clip("session", 500, 30, false, false);
        session.meta.session = true;
        let clips = [clips, vec![session]].concat();
        assert!(cleanup_candidates(&clips, 30, None, true, true, now).is_empty(), "a long recording doesn't push clips out");
        assert_eq!(cleanup_candidates(&clips, 30, None, true, false, now), vec![PathBuf::from("oldest"), PathBuf::from("session")]);
    }

    #[test]
    fn never_trashes_a_clip_that_was_just_saved() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86400);
        let mut fresh = clip("just-saved", 100, 0, false, false);
        fresh.modified = now - Duration::from_secs(5);
        let clips = vec![fresh, clip("fav", 1000, 9, true, false)];
        assert!(cleanup_candidates(&clips, 50, None, true, true, now).is_empty());
    }

    #[test]
    fn missing_clips_keep_their_details_for_a_while() {
        let mut db: HashMap<String, ClipMeta> = HashMap::new();
        db.insert("/drive/a.mp4".into(), ClipMeta { favorite: true, ..Default::default() });
        db.insert("/here/b.mp4".into(), ClipMeta::default());
        let on_drive = |k: &str| k.starts_with("/here");
        assert!(forget_missing(&mut db, 1_000, on_drive));
        assert!(!forget_missing(&mut db, 1_500, on_drive), "nothing new to save");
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
        assert_eq!(cleanup_candidates(&clips, 0, month, true, true, now), vec![PathBuf::from("mine")]);
        assert_eq!(cleanup_candidates(&clips, 0, month, false, true, now).len(), 2);
        assert!(cleanup_candidates(&clips, 15, None, true, true, now).is_empty());
    }
}

#[cfg(test)]
mod reading_tests {
    use super::*;

    #[test]
    fn one_bad_entry_doesnt_lose_the_library() {
        let dir = std::env::temp_dir().join(format!("mimiclip-library-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("library.json");
        std::fs::write(&file, r#"{"a.mp4":{"title":"Ace","favorite":true},"b.mp4":{"title":7}}"#).unwrap();
        let db = read_db(&file);
        assert_eq!(db.len(), 1);
        assert!(db["a.mp4"].favorite && db["a.mp4"].title == "Ace");
        assert!(dir.join("library.json.broken").is_file());
        std::fs::write(&file, "{\"a.mp4\":{\"title\":\"Ace\"").unwrap();
        assert!(read_db(&file).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_file_lands_where_a_full_scan_would_put_it() {
        let root = std::env::temp_dir().join(format!("mimiclip-listing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (tx, jobs) = channel();
        let (_, rx) = channel();
        let mut lib = Library { root: root.clone(), clips: vec![], db: HashMap::new(), saved: None, unsaved: false, tx, rx };
        let make = |name: &str, age: u64| {
            let p = root.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "x").unwrap();
            let f = std::fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age)).unwrap();
            p
        };
        let names = [
            ("VALORANT/old.mp4", 90),
            ("VALORANT/new.mp4", 10),
            ("Exports/a.gif", 50),
            ("middle.mkv", 40),
            ("one/two/deep.mp4", 30),
            ("one/two/three/deeper.mp4", 20),
            (".hidden/part.mp4", 5),
            ("VALORANT/notes.txt", 1),
            ("VALORANT/moving.gif", 1),
        ];
        for (name, age) in names {
            let p = make(name, age);
            lib.show_file(&p);
        }
        let list = |lib: &Library| lib.clips.iter().map(|c| (c.path.clone(), c.meta.game.clone(), c.is_export)).collect::<Vec<_>>();
        let shown = list(&lib);
        let files: Vec<_> = shown.iter().map(|(p, ..)| p.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(files, ["new.mp4", "deep.mp4", "middle.mkv", "a.gif", "old.mp4"]);
        lib.show_file(&root.join("middle.mkv"));
        assert_eq!(list(&lib), shown, "showing it again doesn't add it twice");
        assert_eq!(jobs.try_iter().count(), 6, "each one gets read for its length and picture");
        lib.rescan();
        assert_eq!(list(&lib), shown);
        std::fs::remove_file(root.join("middle.mkv")).unwrap();
        make("VALORANT/copied in.mp4", 25);
        lib.match_folder(&clip_files(&root));
        let files: Vec<_> = lib.clips.iter().map(|c| c.path.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(files, ["new.mp4", "copied in.mp4", "deep.mp4", "a.gif", "old.mp4"], "changes made outside the app are noticed");
        lib.match_folder(&[]);
        assert_eq!(lib.clips.len(), 5, "a clip saved after the folder was read stays");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn thumbnails_nobody_needs_go_after_a_day() {
        let dir = std::env::temp_dir().join(format!("mimiclip-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = SystemTime::now() - Duration::from_secs(200_000);
        let file = |name: &str, aged: bool| {
            let f = std::fs::File::create(dir.join(name)).unwrap();
            if aged {
                f.set_modified(old).unwrap();
            }
        };
        file("kept.jpg", true);
        file("gone.jpg", true);
        file("half.part.jpg", true);
        file("new.jpg", false);
        drop_old_thumbs(&dir, &[dir.join("kept.jpg")].into());
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["kept.jpg", "new.jpg"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
