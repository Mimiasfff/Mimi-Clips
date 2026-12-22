use crate::config::ImportMode;
use crate::game::{DESKTOP, sanitize};
use crate::library::{is_video, unique_path};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Naming {
    GameFolders,
    #[cfg_attr(unix, allow(dead_code))]
    SteelSeries,
    #[cfg_attr(unix, allow(dead_code))]
    Discord,
    #[cfg_attr(unix, allow(dead_code))]
    GameBar,
    Plain,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub name: String,
    pub root: PathBuf,
    depth: usize,
    naming: Naming,
    suffix: Option<&'static str>,
}

impl Source {
    fn new(name: &str, root: PathBuf, depth: usize, naming: Naming) -> Self {
        Source { name: name.into(), root, depth, naming, suffix: None }
    }

    pub fn folder(root: PathBuf) -> Self {
        let name = root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into_owned());
        Source::new(&name, root, 4, Naming::GameFolders)
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    pub game: String,
    pub size: u64,
    pub modified: SystemTime,
    pub dest: PathBuf,
    pub done: bool,
}

#[derive(Clone, Debug)]
pub struct Found {
    pub source: Source,
    pub items: Vec<Item>,
}

impl Found {
    pub fn new_items(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| !i.done)
    }

    pub fn new_count(&self) -> usize {
        self.new_items().count()
    }

    pub fn new_bytes(&self) -> u64 {
        self.new_items().map(|i| i.size).sum()
    }

    pub fn games(&self) -> Vec<String> {
        let mut counts: Vec<(String, usize)> = vec![];
        for i in self.new_items() {
            match counts.iter_mut().find(|(g, _)| *g == i.game) {
                Some((_, n)) => *n += 1,
                None => counts.push((i.game.clone(), 1)),
            }
        }
        counts.sort_by_key(|c| std::cmp::Reverse(c.1));
        counts.into_iter().map(|(g, _)| g).collect()
    }
}

pub fn known_sources() -> Vec<Source> {
    let mut out = vec![];
    let videos = dirs::video_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Videos"));
    #[cfg(windows)]
    {
        out.push(Source::new("Medal", videos.join("Medal").join("Clips"), 2, Naming::GameFolders));
        out.push(Source::new("SteelSeries Moments", videos.join("SteelSeries Moments"), 0, Naming::SteelSeries));
        out.push(Source::new("Discord", videos.join("Discord Clips"), 0, Naming::Discord));
        out.push(Source::new("NVIDIA", videos.join("NVIDIA"), 2, Naming::GameFolders));
        out.push(Source { suffix: Some(".DVR.mp4"), ..Source::new("NVIDIA ShadowPlay", videos.clone(), 1, Naming::GameFolders) });
        out.push(Source::new("AMD", videos.join("Radeon ReLive"), 2, Naming::GameFolders));
        out.push(Source::new("Xbox Game Bar", videos.join("Captures"), 0, Naming::GameBar));
        out.push(Source::new("Outplayed", videos.join("Overwolf").join("Outplayed"), 3, Naming::GameFolders));
    }
    #[cfg(unix)]
    {
        out.push(Source::new("GPU Screen Recorder", videos.join("Replays"), 2, Naming::GameFolders));
    }
    let mut obs = vec![];
    for root in obs_folders() {
        if !obs.contains(&root) && !out.iter().any(|s| s.root == root && s.suffix.is_none()) {
            out.push(Source::new("OBS Studio", root.clone(), 0, Naming::Plain));
            obs.push(root);
        }
    }
    out
}

fn obs_folders() -> Vec<PathBuf> {
    let Some(config) = dirs::config_dir() else { return vec![] };
    let Ok(profiles) = std::fs::read_dir(config.join("obs-studio").join("basic").join("profiles")) else { return vec![] };
    let mut out = vec![];
    for p in profiles.flatten() {
        let Ok(ini) = std::fs::read_to_string(p.path().join("basic.ini")) else { continue };
        for line in ini.lines() {
            if let Some(v) = line.strip_prefix("FilePath=").or_else(|| line.strip_prefix("RecFilePath=")) {
                let path = PathBuf::from(v.trim().replace("\\\\", "\\"));
                if path.is_absolute() && !out.contains(&path) {
                    out.push(path);
                }
            }
        }
    }
    out
}

fn game_of(naming: Naming, root: &Path, path: &Path) -> String {
    let stem = path.file_stem().map_or_default(|s| s.to_string_lossy().into_owned());
    let game = match naming {
        Naming::GameFolders => {
            let rel = path.strip_prefix(root).unwrap_or(path);
            let mut parts = rel.components();
            match (parts.next(), parts.next()) {
                (Some(dir), Some(_)) => dir.as_os_str().to_string_lossy().into_owned(),
                _ => String::new(),
            }
        }
        Naming::SteelSeries => {
            let g = stem.split("__").next().unwrap_or_default().replace('_', " ");
            if g.eq_ignore_ascii_case("DESKTOPCAPTURE") {
                String::new()
            } else if !g.contains(' ') && g.matches('-').count() >= 2 {
                g.replace('-', " ")
            } else {
                g
            }
        }
        Naming::Discord => {
            let cut = stem.len().checked_sub(37).filter(|&i| {
                stem.is_char_boundary(i) && stem[i..].starts_with('_') && stem[i + 1..].chars().filter(|c| *c == '-').count() == 4
            });
            cut.map_or_default(|i| stem[..i].replace('_', " "))
        }
        Naming::GameBar => {
            let cut = stem.len().checked_sub(20).filter(|&i| {
                stem.is_char_boundary(i)
                    && stem[i..].starts_with(' ')
                    && stem[i + 1..].chars().all(|c| c.is_ascii_digit() || c == '-' || c == ' ')
            });
            cut.map_or_default(|i| stem[..i].to_string())
        }
        Naming::Plain => String::new(),
    };
    let game = game.trim();
    if game.is_empty() { DESKTOP.to_string() } else { game.to_string() }
}

fn dest_for(clips: &Path, by_game: bool, game: &str, when: SystemTime, ext: &str) -> PathBuf {
    let clean = sanitize(game);
    let dir = if by_game { clips.join(&clean) } else { clips.to_path_buf() };
    let stamp = jiff::Timestamp::try_from(when).map_or_else(
        |_| "imported".into(),
        |t| t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H-%M-%S").to_string(),
    );
    dir.join(format!("{clean} {stamp}.{ext}"))
}

fn already_there(dest: &Path, size: u64) -> bool {
    let same = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.len() == size);
    if same(dest) {
        return true;
    }
    let (Some(dir), Some(stem), Some(ext)) = (dest.parent(), dest.file_stem(), dest.extension()) else { return false };
    let (stem, ext) = (stem.to_string_lossy(), ext.to_string_lossy());
    (2..10).map(|n| dir.join(format!("{stem} ({n}).{ext}"))).take_while(|p| p.exists()).any(|p| same(&p))
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() && depth > 0 {
            collect(&e.path(), depth - 1, out);
        } else if kind.is_file() && is_video(&e.path()) {
            out.push(e.path());
        }
    }
}

fn scan(source: &Source, clips: &Path) -> Vec<Item> {
    let mut files = vec![];
    collect(&source.root, source.depth, &mut files);
    let now = SystemTime::now();
    let mut out = vec![];
    for path in files {
        if path.starts_with(clips) || source.suffix.is_some_and(|s| !path.to_string_lossy().ends_with(s)) {
            continue;
        }
        let Ok(m) = std::fs::metadata(&path) else { continue };
        let modified = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if m.len() == 0 || now.duration_since(modified).is_ok_and(|age| age < Duration::from_secs(30)) {
            continue;
        }
        let game = game_of(source.naming, &source.root, &path);
        out.push(Item { path, game, size: m.len(), modified, dest: PathBuf::new(), done: false });
    }
    out.sort_by_key(|i| i.modified);
    out
}

fn norm(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn spellings(found: &[Found], known: &[String]) -> HashMap<String, String> {
    let score = |n: &str| (n.contains(' '), n.chars().any(char::is_lowercase));
    let mut best: HashMap<String, String> = HashMap::new();
    for i in found.iter().flat_map(|f| &f.items) {
        let k = norm(&i.game);
        if best.get(&k).is_none_or(|b| score(&i.game) > score(b)) {
            best.insert(k, i.game.clone());
        }
    }
    for k in known {
        best.insert(norm(k), k.clone());
    }
    best
}

fn place(found: &mut [Found], known: &[String], clips: &Path, by_game: bool) {
    let names = spellings(found, known);
    for i in found.iter_mut().flat_map(|f| &mut f.items) {
        let k = norm(&i.game);
        if let Some(n) = names.get(&k).filter(|_| !k.is_empty()) {
            i.game = n.clone();
        }
        let ext = i.path.extension().map_or_else(|| "mp4".into(), |e| e.to_string_lossy().to_lowercase());
        i.dest = dest_for(clips, by_game, &i.game, i.modified, &ext);
        i.done = already_there(&i.dest, i.size);
    }
}

pub fn find(sources: Vec<Source>, clips: &Path, by_game: bool, known: &[String]) -> Vec<Found> {
    let mut found: Vec<Found> = sources
        .into_iter()
        .filter(|s| s.root.is_dir())
        .map(|source| Found { items: scan(&source, clips), source })
        .filter(|f| !f.items.is_empty())
        .collect();
    place(&mut found, known, clips, by_game);
    found
}

pub enum Event {
    Clip { item: Item, source: String, result: Result<Option<PathBuf>, String> },
    Finished,
}

pub struct Job {
    rx: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    pub total: usize,
    pub total_bytes: u64,
    pub done: usize,
    pub done_bytes: u64,
    pub imported: usize,
    pub skipped: usize,
    pub failed: Vec<String>,
    pub finished: bool,
    pub cancelled: bool,
}

impl Job {
    pub fn start(items: Vec<(Item, String)>, mode: ImportMode, ctx: eframe::egui::Context) -> Self {
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let total = items.len();
        let total_bytes = items.iter().map(|(i, _)| i.size).sum();
        let stop = cancel.clone();
        std::thread::Builder::new()
            .name("import".into())
            .spawn(move || {
                for (item, source) in items {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let result = bring(&item, mode);
                    if tx.send(Event::Clip { item, source, result }).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                let _ = tx.send(Event::Finished);
                ctx.request_repaint();
            })
            .expect("spawn import thread");
        Job {
            rx,
            cancel,
            total,
            total_bytes,
            done: 0,
            done_bytes: 0,
            imported: 0,
            skipped: 0,
            failed: vec![],
            finished: false,
            cancelled: false,
        }
    }

    pub fn cancel(&mut self) {
        self.cancelled = true;
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn poll(&mut self) -> Vec<(PathBuf, Item, String)> {
        let mut out = vec![];
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Event::Clip { item, source, result } => {
                    self.done += 1;
                    self.done_bytes += item.size;
                    match result {
                        Ok(Some(dest)) => {
                            self.imported += 1;
                            out.push((dest, item, source));
                        }
                        Ok(None) => self.skipped += 1,
                        Err(e) => {
                            crate::diagnostics::warn("Import", format!("Couldn't import a clip ({e})"));
                            self.failed.push(e);
                        }
                    }
                }
                Event::Finished => self.finished = true,
            }
        }
        out
    }
}

fn bring(item: &Item, mode: ImportMode) -> Result<Option<PathBuf>, String> {
    let Some(dir) = item.dest.parent() else { return Err("no folder".into()) };
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut dest = item.dest.clone();
    if let Ok(m) = std::fs::metadata(&dest) {
        if m.len() == item.size {
            return Ok(None);
        }
        let stem = dest.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let ext = dest.extension().unwrap_or_default().to_string_lossy().into_owned();
        dest = unique_path(dir, &stem, &ext);
    }
    if mode == ImportMode::Move && std::fs::rename(&item.path, &dest).is_ok() {
        return Ok(Some(dest));
    }
    let part = dest.with_extension("part");
    let copied = std::fs::copy(&item.path, &part).map_err(|e| e.to_string()).and_then(|n| {
        if n != item.size {
            return Err("the copy came out short".into());
        }
        let file = std::fs::OpenOptions::new().write(true).open(&part).map_err(|e| e.to_string())?;
        let _ = file.set_modified(item.modified);
        drop(file);
        std::fs::rename(&part, &dest).map_err(|e| e.to_string())
    });
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    if mode == ImportMode::Move {
        let _ = std::fs::remove_file(&item.path);
    }
    Ok(Some(dest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_game_from_each_apps_names() {
        let root = Path::new("/v");
        let g = |n: Naming, p: &str| game_of(n, root, Path::new(p));
        assert_eq!(g(Naming::GameFolders, "/v/Valorant/MedalTVValorant20261125115011614.mp4"), "Valorant");
        assert_eq!(g(Naming::GameFolders, "/v/Valorant/Valorant_05-12-2023/clip.mp4"), "Valorant");
        assert_eq!(g(Naming::GameFolders, "/v/loose.mp4"), DESKTOP);
        assert_eq!(g(Naming::SteelSeries, "/v/Rust__2026-12-20__01-02-49.mp4"), "Rust");
        assert_eq!(g(Naming::SteelSeries, "/v/Counter-Strike_2__2026-12-20__01-02-49.mp4"), "Counter-Strike 2");
        assert_eq!(g(Naming::SteelSeries, "/v/DESKTOPCAPTURE__2026-12-16__01-50-50.mp4"), DESKTOP);
        assert_eq!(g(Naming::SteelSeries, "/v/Grand-Theft-Auto-V-Enhanced__2026-12-16__01-50-50.mp4"), "Grand Theft Auto V Enhanced");
        assert_eq!(g(Naming::Discord, "/v/Counter-Strike_2_2ba9d6a5-1be4-4589-bb93-372b1da3b7bb.mp4"), "Counter-Strike 2");
        assert_eq!(g(Naming::Discord, "/v/whatever.mp4"), DESKTOP);
        assert_eq!(g(Naming::GameBar, "/v/Halo Infinite 2026-12-20 01-02-49.mp4"), "Halo Infinite");
        assert_eq!(g(Naming::GameBar, "/v/2026-12-20 01-02-49.mp4"), DESKTOP);
        assert_eq!(g(Naming::Plain, "/v/2026-12-20 01-02-49.mkv"), DESKTOP);
    }

    #[test]
    fn imports_copies_with_their_dates_and_skips_repeats() {
        let dir = std::env::temp_dir().join(format!("mimiclip-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (src, clips) = (dir.join("Medal").join("Valorant"), dir.join("MimiClip"));
        std::fs::create_dir_all(&src).unwrap();
        let clip = src.join("MedalTVValorant1.mp4");
        std::fs::write(&clip, b"not really a video").unwrap();
        let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        std::fs::OpenOptions::new().write(true).open(&clip).unwrap().set_modified(when).unwrap();
        std::fs::create_dir_all(&clips).unwrap();

        let source = Source::new("Medal", dir.join("Medal"), 2, Naming::GameFolders);
        let items = find(vec![source.clone()], &clips, true, &[]).remove(0).items;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].game, "Valorant");
        assert!(items[0].dest.starts_with(clips.join("Valorant")));
        assert!(!items[0].done);

        let dest = bring(&items[0], ImportMode::Copy).unwrap().unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"not really a video");
        assert_eq!(std::fs::metadata(&dest).unwrap().modified().unwrap(), when);
        assert!(clip.exists(), "copying keeps the original");
        assert!(!dest.with_extension("part").exists());

        let again = find(vec![source], &clips, true, &[]).remove(0).items;
        assert!(again[0].done);
        assert_eq!(bring(&again[0], ImportMode::Copy).unwrap(), None);

        let moved = bring(&Item { dest: clips.join("Valorant").join("moved.mp4"), ..again[0].clone() }, ImportMode::Move).unwrap().unwrap();
        assert!(moved.exists() && !clip.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_obs_and_skips_mimiclips_own_folder() {
        let dir = std::env::temp_dir().join(format!("mimiclip-import-obs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let clips = dir.join("MimiClip");
        std::fs::create_dir_all(clips.join("Valorant")).unwrap();
        std::fs::write(clips.join("Valorant").join("mine.mp4"), b"x").unwrap();
        std::fs::write(dir.join("2026-12-20 01-02-49.mkv"), b"x").unwrap();
        let when = SystemTime::now() - Duration::from_secs(3600);
        for f in [dir.join("2026-12-20 01-02-49.mkv"), clips.join("Valorant").join("mine.mp4")] {
            std::fs::OpenOptions::new().write(true).open(f).unwrap().set_modified(when).unwrap();
        }
        let found = find(vec![Source::folder(dir.clone())], &clips, true, &[]).remove(0).items;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].game, DESKTOP);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod spelling_tests {
    use super::*;

    fn found(games: &[&str]) -> Found {
        let items = games
            .iter()
            .map(|g| Item {
                path: PathBuf::from("/x.mp4"),
                game: g.to_string(),
                size: 1,
                modified: SystemTime::UNIX_EPOCH,
                dest: PathBuf::new(),
                done: false,
            })
            .collect();
        Found { source: Source::folder(PathBuf::from("/x")), items }
    }

    #[test]
    fn one_spelling_per_game() {
        let all = [found(&["Valorant", "Counter-Strike 2"]), found(&["VALORANT", "Counter-Strike-2", "Rust"])];
        let names = spellings(&all, &[]);
        assert_eq!(names[&norm("VALORANT")], "Valorant");
        assert_eq!(names[&norm("Counter-Strike-2")], "Counter-Strike 2");
        assert_eq!(names[&norm("rust")], "Rust");
        let names = spellings(&all, &["VALORANT".to_string()]);
        assert_eq!(names[&norm("Valorant")], "VALORANT");
    }
}
