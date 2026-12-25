use super::sheet::{self, LARGEST, Sheet};
use super::skin::{FONTS, Home, PICTURES, address, beside, inside};
use crate::config;
use eframe::egui::Context;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, SystemTime};

const MOST: usize = 200;
const MOST_ART: usize = 400;
const HEAVIEST: u64 = 64 << 20;

pub fn dir() -> PathBuf {
    config::config_dir().join("themes")
}

pub fn quick_file() -> PathBuf {
    config::config_dir().join("quick.css")
}

type Stamp = (Option<SystemTime>, u64);

#[derive(Clone, Debug)]
pub struct Found {
    pub id: String,
    pub path: PathBuf,
    pub text: Arc<str>,
    pub sheet: Arc<Sheet>,
    stamp: Stamp,
}

impl PartialEq for Found {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.stamp == other.stamp && self.text == other.text
    }
}

impl Found {
    pub fn name(&self) -> String {
        if self.sheet.about.name.is_empty() { plain_name(&self.id) } else { self.sheet.about.name.clone() }
    }

    pub fn home(&self) -> Home {
        self.path.parent().map_or(Home::Nowhere, |p| Home::Folder(p.to_path_buf()))
    }

    pub fn own_folder(&self) -> Option<&str> {
        self.id.split_once('/').map(|(folder, _)| folder)
    }
}

fn plain_name(id: &str) -> String {
    let (folder, file) = id.rsplit_once('/').unwrap_or(("", id));
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    if matches!(stem.to_ascii_lowercase().as_str(), "theme" | "index" | "style" | "main") && !folder.is_empty() {
        folder.to_string()
    } else {
        stem.trim_end_matches(".theme").to_string()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub themes: Vec<Arc<Found>>,
    pub quick: Option<Arc<Found>>,
    art: u64,
}

impl Seen {
    pub fn find(&self, id: &str) -> Option<&Arc<Found>> {
        self.themes.iter().find(|t| t.id == id)
    }
}

fn is_theme(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("css"))
}

fn is_art(path: &Path) -> bool {
    let end = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    PICTURES.contains(&end.as_str()) || FONTS.contains(&end.as_str())
}

fn listed(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten().take(2000);
    let mut all: Vec<PathBuf> = entries.filter(|e| !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()).collect();
    all.sort_by_key(|p| p.file_name().unwrap_or_default().to_string_lossy().to_lowercase());
    all
}

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
    Some((m.modified().ok(), m.len()))
}

pub fn read_text(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|_| "This file can't be opened.".to_string())?.len();
    if size > LARGEST as u64 {
        return Err("This file is too big for a theme.".into());
    }
    let bytes = std::fs::read(path).map_err(|_| "This file can't be opened.".to_string())?;
    let text = match bytes[..] {
        [0xFF, 0xFE, ..] => utf16(&bytes[2..], u16::from_le_bytes),
        [0xFE, 0xFF, ..] => utf16(&bytes[2..], u16::from_be_bytes),
        _ => String::from_utf8_lossy(&bytes).into_owned(),
    };
    Ok(text.trim_start_matches('\u{feff}').to_string())
}

fn utf16(bytes: &[u8], join: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes.as_chunks().0.iter().map(|b| join(*b)).collect();
    String::from_utf16_lossy(&units)
}

pub fn load(id: String, path: &Path, before: Option<&Arc<Found>>) -> Option<Arc<Found>> {
    let stamp = stamp(path)?;
    if let Some(same) = before.filter(|b| b.stamp == stamp && b.path == path) {
        return Some(same.clone());
    }
    let (text, sheet) = match read_text(path) {
        Ok(text) => {
            let sheet = sheet::read(&text);
            (text, sheet)
        }
        Err(why) => (String::new(), Sheet { notes: vec![sheet::Note { line: 1, text: why }], ..Default::default() }),
    };
    Some(Arc::new(Found { id, path: path.into(), text: text.into(), sheet: Arc::new(sheet), stamp }))
}

pub fn scan(dir: &Path, quick: &Path, before: &Seen) -> Seen {
    let mut out = Seen { quick: load(String::new(), quick, before.quick.as_ref()), ..Default::default() };
    let mut art = DefaultHasher::new();
    let mut arts = 0;
    let mut look = |path: &Path, folder: Option<&str>, out: &mut Seen| {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return };
        if is_theme(path) && out.themes.len() < MOST {
            let id = folder.map_or_else(|| name.to_string(), |f| format!("{f}/{name}"));
            let known = before.find(&id).cloned();
            out.themes.extend(load(id, path, known.as_ref()));
        } else if is_art(path) && arts < MOST_ART {
            arts += 1;
            (path, stamp(path)).hash(&mut art);
        }
    };
    let mut folders = 0;
    for path in listed(dir) {
        if !path.is_dir() {
            look(&path, None, &mut out);
        } else if folders < MOST
            && let Some(folder) = path.file_name().and_then(|n| n.to_str()).map(str::to_string)
        {
            folders += 1;
            for inner in listed(&path) {
                if inner.is_dir() {
                    listed(&inner).iter().filter(|p| is_art(p)).for_each(|p| look(p, None, &mut out));
                } else {
                    look(&inner, Some(&folder), &mut out);
                }
            }
        }
    }
    out.art = art.finish();
    out
}

pub struct Shelf {
    pub seen: Seen,
    news: Option<Receiver<Seen>>,
    ask: Option<Sender<()>>,
    awake: Arc<AtomicBool>,
}

impl Shelf {
    pub fn new() -> Shelf {
        Shelf { seen: Seen::default(), news: None, ask: None, awake: Arc::default() }
    }

    pub fn look(&mut self) {
        self.seen = scan(&dir(), &quick_file(), &self.seen);
    }

    pub fn is_open(&self) -> bool {
        self.ask.is_some()
    }

    pub fn open(&mut self, ctx: &Context) {
        if self.is_open() {
            return;
        }
        self.look();
        let ((news, there), (ask, asked)) = (channel(), channel());
        let (ctx, awake, mut last) = (ctx.clone(), self.awake.clone(), self.seen.clone());
        let watch = move || loop {
            match asked.recv_timeout(Duration::from_millis(1000)) {
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) if !awake.load(Ordering::Relaxed) => continue,
                _ => {}
            }
            let mut new = scan(&dir(), &quick_file(), &last);
            if new == last {
                continue;
            }
            std::thread::sleep(Duration::from_millis(80));
            new = scan(&dir(), &quick_file(), &new);
            last = new.clone();
            if news.send(new).is_err() {
                return;
            }
            ctx.request_repaint();
        };
        if std::thread::Builder::new().name("themes".into()).spawn(watch).is_ok() {
            (self.news, self.ask) = (Some(there), Some(ask));
        }
    }

    pub fn close(&mut self) {
        (self.news, self.ask) = (None, None);
    }

    pub fn awake(&self, on: bool) {
        self.awake.store(on, Ordering::Relaxed);
    }

    pub fn ask(&self) {
        if let Some(a) = &self.ask {
            let _ = a.send(());
        }
    }

    pub fn news(&mut self) -> bool {
        let Some(newest) = self.news.as_ref().and_then(|n| n.try_iter().last()) else { return false };
        let changed = newest != self.seen;
        self.seen = newest;
        changed
    }
}

fn is_reserved(stem: &str) -> bool {
    let stem = stem.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()))
}

fn stays_inside(name: &str) -> bool {
    let fine = |p: &str| {
        !p.is_empty()
            && !p.starts_with('.')
            && !p.ends_with(['.', ' '])
            && !p.contains(['\\', ':'])
            && !p.contains(char::is_control)
            && !is_reserved(p)
    };
    name.len() <= 200 && name.split('/').count() <= 3 && name.split('/').all(fine)
}

pub fn file_name(name: &str) -> String {
    let kept: String = name.chars().map(|c| if c.is_alphanumeric() || " -_()&'+!".contains(c) { c } else { ' ' }).collect();
    let words = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = words.chars().take(48).collect();
    let short = short.trim();
    match short {
        "" => "My theme".into(),
        s if is_reserved(s) => format!("{s} theme"),
        s => s.into(),
    }
}

pub fn free(dir: &Path, name: &str, end: &str) -> PathBuf {
    let name = file_name(name);
    let all = std::iter::once(name.clone()).chain((2..10_000).map(|n| format!("{name} {n}")));
    let mut spots = all.map(|n| dir.join(format!("{n}{end}")));
    spots.find(|p| std::fs::symlink_metadata(p).is_err()).unwrap_or_else(|| dir.join(format!("{name}{end}")))
}

fn said(e: &std::io::Error) -> String {
    format!("The theme couldn't be saved: {e}")
}

pub fn write(path: &Path, text: &str) -> Result<(), String> {
    if text.len() > LARGEST {
        return Err("This is too long for a theme.".into());
    }
    let old = std::fs::read(path).unwrap_or_default();
    let windows = old.windows(2).any(|w| w == b"\r\n");
    let text = if windows { text.replace("\r\n", "\n").replace('\n', "\r\n") } else { text.to_string() };
    if old == text.as_bytes() && path.is_file() {
        return Ok(());
    }
    crate::keep::put(path, text.as_bytes()).map_err(|e| said(&e))
}

pub fn wanted(text: &str) -> Vec<String> {
    let sheet = sheet::read(text);
    let sets = sheet.rules.iter().chain(&sheet.faces).flat_map(|r| &r.sets);
    let mut names = Vec::new();
    for word in sets.flat_map(|s| sheet::parts(&s.value, |c| c == ',' || c == '/' || c.is_whitespace())) {
        if let Some(name) = address(word).filter(|n| !names.contains(&n.to_string())) {
            names.push(name.to_string());
        }
    }
    names
}

pub fn first_picture(text: &str) -> Option<String> {
    let name = wanted(text).iter().find_map(|w| inside(w, &PICTURES).ok())?;
    (stays_inside(&name) && !name.contains(['<', '>', '"', '|', '?', '*'])).then_some(name)
}

fn copy_into(from: &Path, to: &Path, left: &mut u64) -> Result<(), String> {
    let size = std::fs::metadata(from).map_or(0, |m| m.len());
    *left = left.checked_sub(size).ok_or("There's too much in this theme. The most is 64 MB.")?;
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(|e| said(&e))?;
    }
    std::fs::copy(from, to).map_err(|e| said(&e)).map(|_| ())
}

pub fn make(dir: &Path, name: &str, text: &str, files: &[(String, PathBuf)]) -> Result<String, String> {
    if !files.iter().all(|(name, _)| stays_inside(name)) {
        return Err("A file of this theme has a name that can't be used.".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| said(&e))?;
    let folder = free(dir, name, "");
    std::fs::create_dir(&folder).map_err(|e| said(&e))?;
    let mut left = HEAVIEST;
    let filled = write(&folder.join("theme.css"), text)
        .and_then(|()| files.iter().try_for_each(|(name, from)| copy_into(from, &folder.join(name), &mut left)));
    if let Err(why) = filled {
        let _ = std::fs::remove_dir_all(&folder);
        return Err(why);
    }
    Ok(format!("{}/theme.css", folder.file_name().unwrap_or_default().to_string_lossy()))
}

pub fn add(dir: &Path, file: &Path) -> Result<String, String> {
    if file.is_dir() {
        return add_folder(dir, file);
    }
    if !is_theme(file) {
        return Err("Themes are .css files.".into());
    }
    let text = read_text(file)?;
    let home = file.parent().map_or(Home::Nowhere, |p| Home::Folder(p.to_path_buf()));
    let sheet = sheet::read(&text);
    let name =
        if sheet.about.name.is_empty() { plain_name(&file.file_name().unwrap_or_default().to_string_lossy()) } else { sheet.about.name };
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for want in wanted(&text) {
        let found = beside(&home, &want, &PICTURES).or_else(|_| beside(&home, &want, &FONTS));
        if let (Ok(from), Home::Folder(parent)) = (found, &home)
            && let Some(inner) = std::fs::canonicalize(parent).ok().and_then(|p| from.strip_prefix(p).ok().map(Path::to_path_buf))
        {
            files.push((inner.to_string_lossy().replace('\\', "/"), from));
        }
    }
    make(dir, &name, &text, &files)
}

fn add_folder(dir: &Path, folder: &Path) -> Result<String, String> {
    let (here, theirs) = (std::fs::canonicalize(dir).ok(), std::fs::canonicalize(folder).ok());
    if theirs.zip(here).is_some_and(|(t, h)| h.starts_with(&t) || t.starts_with(&h)) {
        return Err("This folder is already part of your themes.".into());
    }
    let all = listed(folder);
    let first = all.iter().find(|p| is_theme(p)).ok_or("There's no .css file in this folder.")?;
    let mut files: Vec<PathBuf> = all.iter().filter(|p| p.is_file()).cloned().collect();
    files.extend(all.iter().filter(|p| p.is_dir()).flat_map(|d| listed(d)).filter(|p| p.is_file()));
    files.retain(|p| is_theme(p) || is_art(p));
    std::fs::create_dir_all(dir).map_err(|e| said(&e))?;
    let to = free(dir, &folder.file_name().unwrap_or_default().to_string_lossy(), "");
    let mut left = HEAVIEST;
    let copied = files.iter().take(MOST_ART).try_for_each(|from| {
        let inner = from.strip_prefix(folder).map_err(|_| "This folder can't be read.".to_string())?;
        copy_into(from, &to.join(inner), &mut left)
    });
    if let Err(why) = copied {
        let _ = std::fs::remove_dir_all(&to);
        return Err(why);
    }
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(format!("{}/{}", name(&to), name(first)))
}

pub fn restore(dir: &Path, id: &str, text: &str) -> Result<(), String> {
    let parts: Vec<&str> = id.split('/').collect();
    if parts.len() > 2 || !stays_inside(id) || !is_theme(Path::new(id)) {
        return Err("This theme's name can't be used.".into());
    }
    let to = parts.iter().fold(dir.to_path_buf(), |d, p| d.join(p));
    if to.exists() { Ok(()) } else { write(&to, text) }
}

fn neighbours(found: &Found) -> usize {
    found.path.parent().map_or(0, |p| listed(p).iter().filter(|f| is_theme(f)).count())
}

pub fn art(found: &Found) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    if found.own_folder().is_some()
        && let Some(folder) = found.path.parent()
    {
        for p in listed(folder) {
            let inner = if p.is_dir() { listed(&p) } else { vec![p] };
            for f in inner.into_iter().filter(|f| f.is_file() && is_art(f)) {
                if let Ok(rest) = f.strip_prefix(folder) {
                    files.push((rest.to_string_lossy().replace('\\', "/"), f.clone()));
                }
            }
        }
    }
    files
}

pub fn duplicate(dir: &Path, found: &Found, name: &str) -> Result<String, String> {
    make(dir, name, &sheet::with_about(&found.text, "name", name), &art(found))
}

pub fn whole(found: &Found) -> &Path {
    match found.path.parent() {
        Some(folder) if found.own_folder().is_some() && neighbours(found) <= 1 => folder,
        _ => &found.path,
    }
}

pub fn remove(found: &Found) -> Result<(), String> {
    let what = whole(found);
    if !what.starts_with(dir()) || what == dir() {
        return Err("This theme isn't in your themes folder.".into());
    }
    trash::delete(what).map_err(|e| format!("The theme couldn't be deleted: {e}"))
}

pub fn active<'a>(seen: &'a Seen, on: &[String]) -> Vec<&'a Arc<Found>> {
    let mut used = HashSet::new();
    on.iter().filter(|id| used.insert(id.as_str())).filter_map(|id| seen.find(id)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Place {
            let dir = std::env::temp_dir().join(format!("mimiclip-shelf-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("themes")).unwrap();
            Place(dir)
        }

        fn themes(&self) -> PathBuf {
            self.0.join("themes")
        }

        fn put(&self, name: &str, text: &str) -> PathBuf {
            let file = self.0.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
            file
        }

        fn scan(&self, before: &Seen) -> Seen {
            scan(&self.themes(), &self.0.join("quick.css"), before)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn themes_are_found_in_the_folder_and_one_level_below() {
        let p = Place::new("find");
        p.put("themes/neon.css", "/** @name Neon */");
        p.put("themes/Berry/theme.css", ":root { --accent: red }");
        p.put("themes/Berry/bg.png", "x");
        p.put("themes/Berry/deep/hidden.css", "");
        p.put("themes/notes.txt", "hello");
        p.put("themes/.hidden.css", "");
        p.put("quick.css", "body { color: red }");
        let seen = p.scan(&Seen::default());
        assert_eq!(
            seen.themes.iter().map(|t| (t.id.as_str(), t.name())).collect::<Vec<_>>(),
            [("Berry/theme.css", "Berry".to_string()), ("neon.css", "Neon".to_string())]
        );
        assert!(seen.quick.is_some() && p.scan(&seen) == seen);
        assert!(Arc::ptr_eq(&p.scan(&seen).themes[0], &seen.themes[0]), "unchanged files aren't read again");
        p.put("themes/Berry/bg.png", "other picture");
        assert!(p.scan(&seen) != seen, "a new picture counts as a change");
        p.put("themes/neon.css", "/** @name Neon Two */");
        assert_eq!(p.scan(&seen).find("neon.css").unwrap().name(), "Neon Two");
        assert!(scan(&p.0.join("nowhere"), &p.0.join("nothing"), &Seen::default()).themes.is_empty());
    }

    #[test]
    fn a_theme_brings_the_files_it_uses() {
        let p = Place::new("add");
        let css = "/** @name Night: Sky? */ body { background: url('art/sky.png') } .card { background: url(../secret.png), url(gone.png) } \
                   @font-face { font-family: X; src: url(x.ttf) }";
        let file = p.put("download/sky.css", css);
        p.put("download/art/sky.png", "sky");
        p.put("download/x.ttf", "font");
        p.put("download/unused.png", "no");
        p.put("secret.png", "secret");
        let id = add(&p.themes(), &file).unwrap();
        assert_eq!(id, "Night Sky/theme.css");
        let folder = p.themes().join("Night Sky");
        assert!(folder.join("art/sky.png").is_file() && folder.join("x.ttf").is_file());
        assert!(!folder.join("unused.png").exists() && !p.themes().join("secret.png").exists());
        assert_eq!(add(&p.themes(), &file).unwrap(), "Night Sky 2/theme.css", "nothing is written over");
        assert!(add(&p.themes(), &p.put("a.txt", "")).is_err());
        let id = add(&p.themes(), &p.0.join("download")).unwrap();
        assert_eq!(id, "download/sky.css");
        assert!(p.themes().join("download/unused.png").is_file());
        assert!(add(&p.themes(), &p.themes().join("download")).is_err() && add(&p.themes(), &p.0).is_err());
    }

    #[test]
    fn nothing_is_written_outside_a_theme() {
        let p = Place::new("outside");
        let from = p.put("from.png", "x");
        for bad in [
            "../up.png",
            "a/../../up.png",
            "/up.png",
            "C:/up.png",
            "a\\b.png",
            "a//b.png",
            ".hidden.png",
            "nul.png",
            "COM1",
            "x.png.",
            "a\nb.png",
            "",
        ] {
            assert!(make(&p.themes(), "Bad", "a {}", &[(bad.into(), from.clone())]).is_err(), "{bad:?}");
        }
        assert!(listed(&p.themes()).is_empty() && !p.0.join("up.png").exists());
        let id = make(&p.themes(), "Good", "a {}", &[("art/sky 1.png".into(), from)]).unwrap();
        assert!(p.themes().join(id).with_file_name("art").join("sky 1.png").is_file());

        let first = |css: &str| first_picture(css);
        assert_eq!(first("body { background: url('art/sky.png') } .card { background: url(b.jpg) }").as_deref(), Some("art/sky.png"));
        assert_eq!(
            first("@font-face { font-family: X; src: url(x.ttf) } .card { background: url(\"./b.JPG?v=2\") }").as_deref(),
            Some("b.JPG")
        );
        for none in [
            "body { color: red }",
            "body { background: url(https://example.com/a.png) }",
            "body { background: url(../a.png) }",
            "body { background: url('a|b.png') }",
        ] {
            assert_eq!(first(none), None, "{none}");
        }
    }

    #[test]
    fn copies_and_changes_stay_apart() {
        let p = Place::new("copy");
        let id = make(&p.themes(), "Berry", "/** @name Berry */\r\nbody { color: red }\r\n", &[]).unwrap();
        p.put("themes/Berry/bg.png", "x");
        let seen = p.scan(&Seen::default());
        let berry = seen.find(&id).unwrap();
        let copy = duplicate(&p.themes(), berry, "Berry copy").unwrap();
        assert_eq!(copy, "Berry copy/theme.css");
        assert!(p.themes().join("Berry copy/bg.png").is_file());
        assert_eq!(p.scan(&seen).find(&copy).unwrap().name(), "Berry copy");
        write(&berry.path, "body { color: blue }\n").unwrap();
        assert_eq!(std::fs::read(&berry.path).unwrap(), b"body { color: blue }\r\n", "line ends stay as they were");
        assert!(!p.themes().join("Berry/theme.css.part").exists() && write(&berry.path, &"x".repeat(LARGEST + 1)).is_err());
        assert_eq!(whole(berry), p.themes().join("Berry"));
        p.put("themes/Berry/second.css", "");
        assert_eq!(whole(berry), berry.path);
        assert!(remove(berry).is_err(), "only what's in the real themes folder can be deleted");
    }

    #[test]
    fn a_missing_theme_can_come_back_but_only_into_the_folder() {
        let p = Place::new("restore");
        restore(&p.themes(), "Berry/theme.css", "a{b:c}").unwrap();
        restore(&p.themes(), "Berry/theme.css", "other").unwrap();
        assert_eq!(std::fs::read_to_string(p.themes().join("Berry/theme.css")).unwrap(), "a{b:c}");
        for bad in
            ["../x.css", "a/../x.css", "/x.css", "C:/x.css", "a\\..\\..\\x.css", "a/b/c.css", "x.exe", "", ".css", "a/.css", "a:b.css"]
        {
            assert!(restore(&p.themes(), bad, "a{b:c}").is_err(), "{bad}");
        }
        assert_eq!(std::fs::read_dir(&p.0).unwrap().count(), 1);
    }

    #[test]
    fn names_make_safe_files() {
        for (name, file) in [
            ("Neon Night", "Neon Night"),
            ("../../evil", "evil"),
            ("a/b\\c:d*e", "a b c d e"),
            ("con", "con theme"),
            ("COM1", "COM1 theme"),
            ("   ", "My theme"),
            ("...", "My theme"),
            ("桜", "桜"),
            ("tail. ", "tail"),
        ] {
            assert_eq!(file_name(name), file, "{name}");
        }
        assert_eq!(file_name(&"x".repeat(300)).len(), 48);
    }

    #[test]
    fn files_from_other_editors_are_read() {
        let p = Place::new("text");
        let read = |bytes: &[u8]| {
            let file = p.0.join("t.css");
            std::fs::write(&file, bytes).unwrap();
            read_text(&file)
        };
        assert_eq!(read(b"\xEF\xBB\xBFbody{}").unwrap(), "body{}");
        assert_eq!(read(b"\xFF\xFEb\0o\0").unwrap(), "bo");
        assert_eq!(read(b"\xFE\xFF\0b\0o").unwrap(), "bo");
        assert_eq!(read(b"a\xFFb").unwrap(), "a\u{fffd}b");
        assert!(read(&vec![b' '; LARGEST + 1]).is_err());
    }

    #[test]
    fn looking_at_a_full_folder_is_quick() {
        let p = Place::new("full");
        for i in 0..300 {
            p.put(&format!("themes/t{i:03}.css"), ":root { --accent: red }");
        }
        let seen = p.scan(&Seen::default());
        assert_eq!(seen.themes.len(), MOST);
        let start = Instant::now();
        assert!(p.scan(&seen) == seen);
        assert!(start.elapsed() < Duration::from_millis(1500), "{:?}", start.elapsed());
    }
}
