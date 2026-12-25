use super::fade::Fade;
use crate::hold::Hold;
use eframe::egui::{Color32, ColorImage, Context, FontData, FontDefinitions, FontFamily, FontId, TextureHandle, TextureOptions};
use eframe::epaint::text::{FontTweak, Fonts, TextOptions};
use std::collections::HashMap;
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

const HEAVIEST: u64 = 32 * 1024 * 1024;
const WIDEST: u32 = 8192;
const SHARPEST: u32 = 2560;
pub const TRYING: &str = "theme-font";

#[derive(Clone)]
pub struct Letter {
    pub name: String,
    pub data: Arc<FontData>,
}

impl Letter {
    pub fn typewriter() -> Letter {
        let mut data = FontData::from_static(crate::theme::TYPEWRITER);
        data.tweak.scale = 0.93;
        Letter { name: "typewriter".into(), data: Arc::new(data) }
    }
}

type Stamp = (Option<SystemTime>, u64);
type Shown = (PathBuf, Stamp, u8, bool);
type Written = (PathBuf, Stamp, u32, u32);
type Asked = (String, u16);

#[derive(Clone)]
enum Slot<T> {
    Waiting,
    Here(T),
    Broken(String),
}

enum Done {
    Picture(Shown, Slot<TextureHandle>),
    Font(Written, Slot<Letter>),
    Installed(Asked, Slot<(PathBuf, u32)>),
}

struct Kept<K, T>(HashMap<K, (Slot<T>, u32)>);

impl<K: Eq + Hash + Clone, T: Clone> Kept<K, T> {
    fn new() -> Self {
        Self(HashMap::new())
    }

    fn get(&mut self, key: &K, round: u32) -> Option<Slot<T>> {
        let (slot, used) = self.0.get_mut(key)?;
        *used = round;
        Some(slot.clone())
    }

    fn arrive(&mut self, key: &K, slot: Slot<T>) {
        if let Some(kept) = self.0.get_mut(key) {
            kept.0 = slot;
        }
    }
}

pub struct Store {
    most: u32,
    ctx: Context,
    round: u32,
    fades: HashMap<String, (TextureHandle, u32)>,
    pictures: Kept<Shown, TextureHandle>,
    fonts: Kept<Written, Letter>,
    installed: Kept<Asked, (PathBuf, u32)>,
    done: Arc<Mutex<Vec<Done>>>,
}

fn stamp(file: &Path) -> Stamp {
    std::fs::metadata(file).map_or((None, 0), |m| (m.modified().ok(), m.len()))
}

impl Store {
    pub fn new(ctx: &Context) -> Store {
        Store {
            most: SHARPEST,
            ctx: ctx.clone(),
            round: 0,
            fades: HashMap::new(),
            pictures: Kept::new(),
            fonts: Kept::new(),
            installed: Kept::new(),
            done: Arc::default(),
        }
    }

    pub fn small(ctx: &Context) -> Store {
        Store { most: 640, ..Store::new(ctx) }
    }

    fn away(&self, name: &str, work: impl FnOnce() -> Done + Send + 'static) {
        let (done, ctx) = (self.done.clone(), self.ctx.clone());
        let work = move || {
            let got = work();
            done.hold().push(got);
            ctx.request_repaint();
        };
        let _ = std::thread::Builder::new().name(name.into()).spawn(work);
    }

    pub fn news(&mut self) -> bool {
        let all = std::mem::take(&mut *self.done.hold());
        let any = !all.is_empty();
        for one in all {
            match one {
                Done::Picture(k, s) => self.pictures.arrive(&k, s),
                Done::Font(k, s) => self.fonts.arrive(&k, s),
                Done::Installed(k, s) => self.installed.arrive(&k, s),
            }
        }
        any
    }

    pub fn waiting(&self) -> bool {
        self.pictures.0.values().any(|(s, _)| matches!(s, Slot::Waiting))
            || self.fonts.0.values().any(|(s, _)| matches!(s, Slot::Waiting))
            || self.installed.0.values().any(|(s, _)| matches!(s, Slot::Waiting))
    }

    pub fn start(&mut self) {
        self.news();
        self.round += 1;
    }

    pub fn end(&mut self) {
        let round = self.round;
        self.fades.retain(|_, (_, used)| *used == round);
        self.pictures.0.retain(|_, (_, used)| *used == round);
        self.fonts.0.retain(|_, (_, used)| *used == round);
        self.installed.0.retain(|_, (_, used)| *used == round);
    }

    pub fn fade(&mut self, words: &str, fade: &Fade) -> TextureHandle {
        let (ctx, round) = (&self.ctx, self.round);
        let kept = self
            .fades
            .entry(words.to_string())
            .or_insert_with(|| (ctx.load_texture("theme-fade", fade.picture(), TextureOptions::LINEAR), round));
        kept.1 = round;
        kept.0.clone()
    }

    pub fn picture(&mut self, file: &Path, blur: u8, tile: bool) -> Result<Option<TextureHandle>, String> {
        let key = (file.to_path_buf(), stamp(file), blur, tile);
        match self.pictures.get(&key, self.round) {
            Some(Slot::Here(t)) => return Ok(Some(t)),
            Some(Slot::Broken(why)) => return Err(why),
            Some(Slot::Waiting) => return Ok(self.last(&key)),
            None => {}
        }
        self.pictures.0.insert(key.clone(), (Slot::Waiting, self.round));
        let (ctx, most, last) = (self.ctx.clone(), self.most, self.last(&key));
        self.away("theme-picture", move || {
            let most = most.min(ctx.input(|i| i.max_texture_side) as u32);
            let how = if key.3 { TextureOptions::LINEAR_REPEAT } else { TextureOptions::LINEAR };
            let got = picture(&key.0, most, blur).map(|p| ctx.load_texture("theme-picture", p, how));
            Done::Picture(key, got.map_or_else(Slot::Broken, Slot::Here))
        });
        Ok(last)
    }

    fn last(&mut self, new: &Shown) -> Option<TextureHandle> {
        let round = self.round;
        self.pictures.0.iter_mut().find_map(|(old, (slot, used))| match slot {
            Slot::Here(t) if old.0 == new.0 && old.3 == new.3 => {
                *used = round;
                Some(t.clone())
            }
            _ => None,
        })
    }

    pub fn font(&mut self, file: &Path, index: u32, size: f32) -> Result<Option<Letter>, String> {
        let key = (file.to_path_buf(), stamp(file), index, (size * 1000.0).round() as u32);
        match self.fonts.get(&key, self.round) {
            Some(Slot::Here(l)) => return Ok(Some(l)),
            Some(Slot::Broken(why)) => return Err(why),
            Some(Slot::Waiting) => return Ok(None),
            None => {}
        }
        self.fonts.0.insert(key.clone(), (Slot::Waiting, self.round));
        self.away(TRYING, move || {
            let got = std::panic::catch_unwind(|| letter(&key.0, index, size));
            let got = got.unwrap_or_else(|_| Err("MimiClip can't read this font file.".into()));
            Done::Font(key, got.map_or_else(Slot::Broken, Slot::Here))
        });
        Ok(None)
    }

    pub fn installed(&mut self, family: &str, weight: u16) -> Result<Option<Letter>, ()> {
        let key = (family.to_ascii_lowercase(), weight);
        match self.installed.get(&key, self.round) {
            Some(Slot::Here((file, index))) => return self.font(&file, index, 1.0).map_err(|_| ()),
            Some(Slot::Broken(_)) => return Err(()),
            Some(Slot::Waiting) => return Ok(None),
            None => {}
        }
        self.installed.0.insert(key.clone(), (Slot::Waiting, self.round));
        self.away("theme-fonts", move || {
            let got = look_up(&key.0, weight).map_or(Slot::Broken(String::new()), Slot::Here);
            Done::Installed(key, got)
        });
        Ok(None)
    }
}

pub fn picture(file: &Path, most: u32, blur: u8) -> Result<ColorImage, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.hold();
    let odd = |_| "MimiClip can't read this picture.".to_string();
    if std::fs::metadata(file).map_or(0, |m| m.len()) > HEAVIEST {
        return Err("This picture is bigger than 32 MB.".into());
    }
    let mut reader = image::ImageReader::open(file).and_then(image::ImageReader::with_guessed_format).map_err(|_| odd(()))?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(WIDEST), Some(WIDEST), Some(300 * 1024 * 1024));
    reader.limits(limits);
    let mut got = reader.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => format!("This picture is larger than {WIDEST} × {WIDEST}."),
        _ => odd(()),
    })?;
    let most = if blur > 0 { most.min(800) } else { most };
    let before = got.width().max(got.height());
    if before > most {
        got = got.resize(most, most, image::imageops::FilterType::Triangle);
    }
    let mut got = got.into_rgba8();
    if blur > 0 {
        got = image::imageops::fast_blur(&got, f32::from(blur) * got.width().max(got.height()) as f32 / 1400.0);
    }
    let size = [got.width() as usize, got.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, got.as_raw()))
}

fn letter(file: &Path, index: u32, size: f32) -> Result<Letter, String> {
    if std::fs::metadata(file).map_or(0, |m| m.len()) > HEAVIEST {
        return Err("This font is bigger than 32 MB.".into());
    }
    let bytes = std::fs::read(file).map_err(|_| "MimiClip can't read this font file.".to_string())?;
    let name = format!("theme-{:016x}-{index}-{}", hash(&bytes), (size * 1000.0).round());
    let mut data = FontData::from_owned(bytes).tweak(FontTweak { scale: size, ..Default::default() });
    data.index = index;
    let data = Arc::new(data);
    let mut all = FontDefinitions::empty();
    all.font_data.insert(name.clone(), data.clone());
    all.families.insert(FontFamily::Proportional, vec![name.clone()]);
    let mut fonts = Fonts::new(TextOptions::default(), all);
    let text: String = (' '..='~').chain('\u{a1}'..='\u{17f}').collect();
    let mut wide = 0.0f32;
    for (at, big) in [(1.0, 12.0), (1.0, 14.0), (1.5, 22.0), (2.0, 13.5)] {
        let mut view = fonts.with_pixels_per_point(at);
        wide = view.layout_no_wrap(text.clone(), FontId::proportional(big), Color32::WHITE).size().x;
    }
    if !(100.0..100_000.0).contains(&wide) {
        return Err("This font has no letters MimiClip can draw.".into());
    }
    Ok(Letter { name, data })
}

fn hash(bytes: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut h = DefaultHasher::new();
    h.write(bytes);
    h.finish()
}

fn spellings(family: &str, weight: u16) -> Vec<String> {
    let ends: &[&str] = match weight {
        650.. => &[" bold", " semibold", " demibold", " black", "", " regular", " medium"],
        500..650 => &[" semibold", " demibold", " medium", " bold", "", " regular"],
        _ => &["", " regular", " medium", " book", " light", " bold"],
    };
    ends.iter().map(|e| format!("{family}{e}")).collect()
}

#[cfg(windows)]
fn look_up(family: &str, weight: u16) -> Option<(PathBuf, u32)> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    let mut all: HashMap<String, (PathBuf, u32)> = HashMap::new();
    let fonts = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    for root in [LOCAL_MACHINE, CURRENT_USER] {
        let Ok(key) = root.open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts") else { continue };
        let Ok(values) = key.values() else { continue };
        for (names, value) in values {
            let Ok(file) = String::try_from(value) else { continue };
            let names = names.rsplit_once(" (").map_or(names.as_str(), |(n, _)| n).to_ascii_lowercase();
            for (i, name) in names.split(" & ").enumerate() {
                all.insert(name.trim().to_string(), (fonts.join(&file), i as u32));
            }
        }
    }
    spellings(family, weight).iter().find_map(|n| all.get(n)).filter(|(f, _)| usable(f)).cloned()
}

#[cfg(unix)]
fn look_up(family: &str, weight: u16) -> Option<(PathBuf, u32)> {
    let plain: String = family.chars().flat_map(|c| (!c.is_alphanumeric() && c != ' ').then_some('\\').into_iter().chain([c])).collect();
    let weight_there = match weight {
        650.. => 200,
        500..650 => 180,
        _ => 80,
    };
    let out = crate::process::command("fc-match")
        .args(["-f", "%{file}\t%{index}\t%{family}"])
        .arg(format!("{plain}:weight={weight_there}"))
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let [file, index, names] = text.splitn(3, '\t').collect::<Vec<_>>()[..] else { return None };
    let wanted = spellings(family, weight);
    let same = names.split(',').any(|n| wanted.contains(&n.trim().to_ascii_lowercase()));
    let file = PathBuf::from(file);
    (same && usable(&file)).then(|| (file, index.trim().parse::<u32>().unwrap_or(0) & 0xFFFF))
}

fn usable(file: &Path) -> bool {
    let end = file.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    super::skin::FONTS.contains(&end.as_str()) && file.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mimiclip-store-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wait<T>(s: &mut Store, mut ask: impl FnMut(&mut Store) -> Result<Option<T>, String>) -> Result<T, String> {
        let start = Instant::now();
        loop {
            s.start();
            let got = ask(s);
            s.end();
            match got {
                Ok(None) if start.elapsed() < Duration::from_secs(20) => std::thread::sleep(Duration::from_millis(10)),
                Ok(None) => panic!("it never came"),
                Ok(Some(t)) => return Ok(t),
                Err(e) => return Err(e),
            }
        }
    }

    #[test]
    fn pictures_come_from_the_background_and_leave_when_unused() {
        let dir = folder("pictures");
        let (good, bad) = (dir.join("a.png"), dir.join("b.png"));
        image::RgbaImage::from_pixel(3000, 40, image::Rgba([200, 10, 90, 255])).save(&good).unwrap();
        std::fs::write(&bad, b"not a picture").unwrap();
        let mut s = Store::new(&Context::default());
        let tex = wait(&mut s, |s| s.picture(&good, 0, false)).unwrap();
        assert!(tex.resolution()[0] <= 2560 && tex.resolution()[0] > 1000, "{:?}", tex.resolution());
        assert!(wait(&mut s, |s| s.picture(&bad, 0, false)).is_err_and(|e| e.contains("can't read")));
        assert!(s.pictures.0.len() == 1 && !s.waiting());
        let soft = wait(&mut s, |s| s.picture(&good, 12, false)).unwrap();
        assert!(soft.resolution()[0] <= 800);
        s.start();
        s.end();
        assert!(s.pictures.0.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_fonts_never_reach_the_window() {
        let dir = folder("fonts");
        let real = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/Inter-Regular.ttf")).unwrap();
        let mut s = Store::new(&Context::default());
        let good = dir.join("good.ttf");
        std::fs::write(&good, &real).unwrap();
        let l = wait(&mut s, |s| s.font(&good, 0, 1.1)).unwrap();
        assert!(l.name.starts_with("theme-") && l.data.tweak.scale == 1.1);
        for (name, bytes) in
            [("empty", vec![]), ("text", b"hello".to_vec()), ("cut", real[..real.len() / 3].to_vec()), ("zeros", vec![0; 5000])]
        {
            let file = dir.join(format!("{name}.ttf"));
            std::fs::write(&file, bytes).unwrap();
            assert!(wait(&mut s, |s| s.font(&file, 0, 1.0)).is_err(), "{name}");
        }
        assert!(wait(&mut s, |s| s.font(&good, 7, 1.0)).is_err(), "a face that isn't in the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn installed_fonts_are_found_by_name() {
        assert_eq!(look_up("no such font 123", 400), None);
        assert_eq!(look_up("", 400), None);
        if cfg!(windows) {
            let (plain, bold) = (look_up("arial", 400).unwrap(), look_up("arial", 700).unwrap());
            assert_ne!(plain, bold);
            let mut s = Store::new(&Context::default());
            wait(&mut s, |s| s.installed("Arial", 700).map_err(|()| "missing".into())).unwrap();
        }
    }
}
