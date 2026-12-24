use super::share::{copy_reason, fresh_copy, kind_label, too_long};
use super::*;
use crate::library::{ClipMeta, is_gif, is_image};
use crate::social::pictures::decode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

pub(super) const TILE: Vec2 = Vec2::new(112.0, 66.0);
const MOST: usize = 10;
const SMALL: u32 = 240;
const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
const FILMS: [&str; 14] = ["mp4", "mkv", "mov", "webm", "avi", "m4v", "wmv", "flv", "ts", "mts", "m2ts", "mpg", "mpeg", "3gp"];

pub(super) enum Attach {
    File(Along),
    Post(Box<Post>),
}

#[derive(Default)]
struct Found {
    small: Option<image::RgbaImage>,
    clip: Option<Clip>,
    trouble: Option<String>,
}

impl Found {
    fn no(why: &str) -> Found {
        Found { trouble: Some(why.into()), ..Default::default() }
    }
}

pub(super) struct Along {
    pub file: PathBuf,
    pub is_shot: bool,
    name: String,
    own: bool,
    found: Arc<OnceLock<Found>>,
    pub checked: bool,
    picture: Option<TextureHandle>,
}

impl Drop for Along {
    fn drop(&mut self) {
        if self.own {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

impl Along {
    fn new(file: PathBuf, is_shot: bool, name: String, own: bool) -> Along {
        Along { file, is_shot, name, own, found: Arc::default(), checked: false, picture: None }
    }

    pub fn plain(file: PathBuf, is_shot: bool) -> Along {
        let mut a = Along::new(file, is_shot, String::new(), false);
        a.found = Arc::new(OnceLock::from(Found::default()));
        a
    }

    fn look(self, ctx: &egui::Context, look: impl FnOnce(&Path) -> Found + Send + 'static) -> Along {
        let (to, file, own, ctx) = (self.found.clone(), self.file.clone(), self.own, ctx.clone());
        std::thread::spawn(move || {
            let _ = to.set(look(&file));
            if own && Arc::strong_count(&to) == 1 {
                let _ = std::fs::remove_file(&file);
            }
            ctx.request_repaint();
        });
        self
    }

    fn of(file: PathBuf, known: Option<&Clip>, most: u64, ctx: &egui::Context) -> Along {
        let fits = is_gif(&file) && std::fs::metadata(&file).is_ok_and(|m| m.len() <= most);
        let is_shot = is_image(&file) || fits;
        let name = known.map_or_else(|| file.file_stem().map_or_default(|n| n.to_string_lossy().into_owned()), Clip::title);
        let thumb = known.map(Clip::thumb_path);
        Along::new(file, is_shot, name, false).look(ctx, move |file| match thumb {
            _ if is_shot => picture_at(file),
            Some(thumb) => Found { small: small_of(&thumb), ..Default::default() },
            None => film_at(file),
        })
    }

    fn pasted(picture: Arc<egui::ColorImage>, ctx: &egui::Context) -> Result<Along, String> {
        let a = Along::new(fresh_copy("png")?, true, "Pasted picture".into(), true);
        Ok(a.look(ctx, move |file| keep(&picture, file)))
    }

    pub fn is_ready(&self) -> bool {
        self.found.get().is_some()
    }

    pub fn trouble(&self) -> Option<&String> {
        self.found.get()?.trouble.as_ref()
    }

    pub fn is_outside(&self) -> bool {
        self.found.get().is_some_and(|f| f.clip.is_some())
    }

    fn show(&mut self, ui: &mut egui::Ui, secs: f64, says: Option<&String>) -> bool {
        let (rect, resp) = ui.allocate_exact_size(TILE, Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, CornerRadius::same(R_SM), BG3());
        let small = self.found.get().and_then(|f| f.small.as_ref());
        if let Some(small) = small.filter(|_| self.picture.is_none()) {
            self.picture = Some(ui.ctx().load_texture("along", media::pixels(small), egui::TextureOptions::LINEAR));
        }
        if let Some(t) = &self.picture {
            let ts = t.resolution_vec2().max(Vec2::splat(1.0));
            let scale = (rect.width() / ts.x).max(rect.height() / ts.y);
            let uv = Rect::from_center_size(Pos2::new(0.5, 0.5), rect.size() / (ts * scale));
            egui::Image::new(t).uv(uv).corner_radius(CornerRadius::same(R_SM)).paint_at(ui, rect);
        } else if self.is_ready() {
            icons::paint(&p, if self.is_shot { Icon::Picture } else { Icon::Play }, rect.center(), 20.0, FAINT());
        } else {
            ui.put(Rect::from_center_size(rect.center(), Vec2::splat(20.0)), egui::Spinner::new());
        }
        if secs > 0.0 {
            let g = p.layout_no_wrap(media::human_time(secs), mono(10.5), WHITE());
            let at = Rect::from_min_size(rect.right_bottom() - g.size() - Vec2::new(11.0, 7.0), g.size() + Vec2::new(8.0, 4.0));
            p.rect_filled(at, CornerRadius::same(4), Color32::from_black_alpha(190));
            p.galley(at.min + Vec2::new(4.0, 2.0), g, WHITE());
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &self.name));
        resp.on_hover_text(says.map_or_else(|| self.name.clone(), |s| format!("{}\n{s}", self.name)));
        off(ui, rect, &self.name)
    }
}

fn off(ui: &mut egui::Ui, tile: Rect, name: &str) -> bool {
    let c = tile.right_top() + Vec2::new(-13.0, 13.0);
    let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(24.0)), ui.scope_id().with((name, tile.left() as i32)), Sense::click());
    theme::named(&resp, &format!("Take {name} off"));
    let (p, s) = (ui.painter(), Vec2::new(3.4, 3.4));
    p.circle_filled(c, 9.0, if resp.hovered() { RED() } else { Color32::from_black_alpha(200) });
    let st = Stroke::new(1.6, if resp.hovered() { BG0() } else { WHITE() });
    p.line_segment([c - s, c + s], st);
    p.line_segment([c + Vec2::new(s.x, -s.y), c + Vec2::new(-s.x, s.y)], st);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn post_tile(ui: &mut egui::Ui, post: &Post) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(200.0, TILE.y), Sense::hover());
    let title = if post.title.is_empty() { kind_label(&post.kind) } else { &post.title };
    ui.painter().rect_filled(rect, CornerRadius::same(R_SM), BG3());
    let at = rect.left_center() + Vec2::new(12.0, 0.0);
    theme::one_line(ui.painter(), at - Vec2::new(0.0, 10.0), title, font_semi(13.0), WHITE(), 156.0);
    let about = format!("{} · {}", kind_label(&post.kind), post.by.shown());
    theme::one_line(ui.painter(), at + Vec2::new(0.0, 10.0), &about, font(11.5), DIM(), 176.0);
    off(ui, rect, title)
}

fn small_of(file: &Path) -> Option<image::RgbaImage> {
    decode(&std::fs::read(file).ok()?, SMALL, false).map(|mut f| f.remove(0).0)
}

fn picture_at(file: &Path) -> Found {
    match small_of(file) {
        Some(small) => Found { small: Some(small), ..Default::default() },
        None => Found::no("That picture can't be read. Use a PNG, JPEG, WebP or GIF."),
    }
}

fn outside(file: &Path) -> Option<Clip> {
    let about = std::fs::metadata(file).ok()?;
    let mut probe = media::probe(file)?;
    if probe.duration <= 0.0 {
        probe.duration = media::measured(file)?;
    }
    let meta = ClipMeta { probe: Some(probe), ..Default::default() };
    Some(Clip {
        path: file.into(),
        size: about.len(),
        modified: about.modified().ok()?,
        is_export: false,
        is_shot: false,
        dims: None,
        meta,
    })
}

fn film_at(file: &Path) -> Found {
    static THREE_AT_A_TIME: [Mutex<()>; 3] = [const { Mutex::new(()) }; 3];
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let _turn = THREE_AT_A_TIME[NEXT.fetch_add(1, Ordering::Relaxed) % 3].lock();
    let Some(clip) = outside(file) else { return Found::no("That video can't be read.") };
    let hdr = clip.meta.probe.as_ref().and_then(|p| p.hdr);
    let small = fresh_copy("jpg").ok().and_then(|to| {
        let small = media::make_thumbnail(file, &to, clip.duration(), hdr).then(|| small_of(&to));
        let _ = std::fs::remove_file(&to);
        small.flatten()
    });
    Found { small, clip: Some(clip), trouble: None }
}

fn keep(picture: &egui::ColorImage, file: &Path) -> Found {
    let [w, h] = picture.resolution();
    let raw = picture.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let Some(whole) = image::RgbaImage::from_raw(w as u32, h as u32, raw) else { return Found::no("That picture can't be read.") };
    if whole.pixels().all(|p| p.0[3] == 0) {
        return Found::no("The picture you copied is empty.");
    }
    let whole = image::DynamicImage::ImageRgba8(whole);
    let solid = picture.pixels().iter().all(|c| c.a() == 255);
    let saved = if solid { whole.to_rgb8().save(file) } else { whole.save(file) };
    match saved {
        Ok(()) => Found { small: Some(whole.thumbnail(SMALL, SMALL).into_rgba8()), ..Default::default() },
        Err(e) => Found::no(&format!("The picture couldn't be kept: {e}")),
    }
}

fn can_go(file: &Path) -> bool {
    let end = file.extension().map(|e| e.to_string_lossy().to_lowercase());
    end.is_some_and(|e| PICTURES.contains(&e.as_str()) || FILMS.contains(&e.as_str()))
}

fn unescaped(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        if *first == b'%' {
            let code = after.get(..2).and_then(|c| std::str::from_utf8(c).ok())?;
            out.push(u8::from_str_radix(code, 16).ok()?);
            rest = &after[2..];
        } else {
            out.push(*first);
            rest = after;
        }
    }
    String::from_utf8(out).ok()
}

fn file_at(line: &str) -> Option<PathBuf> {
    let path = match line.strip_prefix("file://") {
        Some(address) => unescaped(address)?,
        None if cfg!(unix) && line.starts_with('/') && can_go(Path::new(line)) => line.to_string(),
        None => return None,
    };
    let path = PathBuf::from(if cfg!(windows) { path.trim_start_matches('/') } else { &path });
    path.is_file().then_some(path)
}

fn files_in(text: &str) -> Option<Vec<PathBuf>> {
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let files: Vec<PathBuf> = lines.map(file_at).collect::<Option<_>>()?;
    (!files.is_empty()).then_some(files)
}

#[cfg(any(windows, test))]
fn pasted_nothing(events: &[egui::Event], typed: &mut bool) -> bool {
    let mut nothing = false;
    for e in events {
        match e {
            egui::Event::Key { key: egui::Key::V, pressed, .. } => {
                nothing |= !pressed && !*typed;
                *typed = *pressed;
            }
            egui::Event::Paste(_) | egui::Event::PasteImage(_) => *typed = true,
            _ => {}
        }
    }
    nothing
}

#[cfg(windows)]
fn copied_files(ui: &egui::Ui) -> Vec<PathBuf> {
    use clipboard_win::{Clipboard, formats, raw};
    let id = egui::Id::unique("typed-v");
    let was = ui.data(|d| d.get_temp(id).unwrap_or(false));
    let mut typed = was;
    let nothing = ui.input(|i| pasted_nothing(&i.events, &mut typed));
    if typed != was {
        ui.data_mut(|d| d.insert_temp(id, typed));
    }
    let mut files = Vec::new();
    if nothing
        && raw::is_format_avail(formats::CF_HDROP)
        && let Ok(_open) = Clipboard::new_attempts(5)
    {
        let _ = raw::get_file_list_path(&mut files);
    }
    files
}

#[cfg(unix)]
fn copied_files(_: &egui::Ui) -> Vec<PathBuf> {
    Vec::new()
}

impl App {
    pub(super) fn picture_limit(&self) -> u64 {
        self.accounts.about.as_ref().map_or(10 << 20, |a| a.picture_bytes.max(1 << 20))
    }

    pub(super) fn clip_along(&self, a: &Along) -> Option<Clip> {
        let outside = a.found.get().and_then(|f| f.clip.as_ref());
        outside.or_else(|| self.lib.clips.iter().find(|c| c.path == a.file && c.meta.probe.is_some())).cloned()
    }

    fn takes_files(&self) -> bool {
        let c = &self.community;
        let covered = c.open.is_some()
            || c.person.is_some()
            || c.confirm.is_some()
            || c.link.is_some()
            || c.report.is_some()
            || c.sharing.is_some()
            || c.making.is_some()
            || c.panel.is_some();
        self.cfg.account.paste && !covered && !c.edit.cropping()
    }

    pub(super) fn attach(&mut self, to: &str, new: Attach) {
        let all = self.community.outbox.along.entry(to.to_string()).or_default();
        if all.len() < MOST {
            all.push(new);
        } else {
            self.toast(format!("{MOST} at a time is the most"), PINK());
        }
    }

    pub(super) fn attach_files(&mut self, to: &str, files: Vec<PathBuf>) {
        let most = self.picture_limit();
        let (good, bad): (Vec<PathBuf>, Vec<PathBuf>) = files.into_iter().partition(|f| can_go(f) && f.is_file());
        let room = MOST - self.community.outbox.along.get(to).map_or(0, Vec::len);
        if good.len() > room {
            self.toast(format!("{MOST} at a time is the most"), PINK());
        }
        for file in good.into_iter().take(room) {
            let known = self.lib.clips.iter().find(|c| c.path == file);
            let new = Along::of(file, known, most, &self.ctx);
            self.attach(to, Attach::File(new));
        }
        if !bad.is_empty() {
            self.toast("Only pictures (PNG, JPEG, WebP, GIF) and videos can go along", PINK());
        }
    }

    pub(super) fn pick_along(&mut self, to: &str) -> bool {
        let from = self.community.outbox.from.clone().filter(|f| f.is_dir()).unwrap_or_else(|| self.cfg.clips_dir.clone());
        let all: Vec<&str> = FILMS.iter().chain(&PICTURES).copied().collect();
        let picked = rfd::FileDialog::new()
            .set_title("Send clips, videos or pictures")
            .set_directory(from)
            .add_filter("Videos and pictures", &all)
            .pick_files();
        let Some(files) = picked else { return false };
        self.community.outbox.from = files.first().and_then(|f| f.parent()).map(Path::to_path_buf);
        self.attach_files(to, files);
        true
    }

    pub(super) fn take_pasted(&mut self, ui: &egui::Ui, to: &str) -> bool {
        let mut files = copied_files(ui);
        if !self.takes_files() {
            return false;
        }
        let mut pictures = Vec::new();
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::PasteImage(p) => {
                    pictures.push(p.clone());
                    false
                }
                egui::Event::Paste(text) => files_in(text).is_none_or(|mut f| {
                    files.append(&mut f);
                    false
                }),
                _ => true,
            });
            files.extend(i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()));
        });
        let took = !files.is_empty() || !pictures.is_empty();
        if !files.is_empty() {
            self.attach_files(to, files);
        }
        for p in pictures {
            match Along::pasted(p, &self.ctx) {
                Ok(new) => self.attach(to, Attach::File(new)),
                Err(e) => self.toast(e, RED()),
            }
        }
        took
    }

    pub(super) fn drop_here(&self, ui: &egui::Ui, rect: Rect, name: &str) {
        if ui.input(|i| i.raw.hovered_files.is_empty()) || !self.takes_files() {
            return;
        }
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop-here")));
        p.rect_filled(rect, CornerRadius::same(R_LG), Color32::from_black_alpha(200));
        theme::stroke_rect(&p, rect.shrink(3.0), R_LG, Stroke::new(2.0, PINK()));
        let text = format!("Drop it here to send it to {name}");
        p.text(rect.center(), egui::Align2::CENTER_CENTER, text, font_semi(16.0), WHITE());
    }

    fn why_not(&self, a: &Along) -> Option<String> {
        let secs = || self.clip_along(a).map_or(0.0, |c| c.duration());
        a.trouble().cloned().or_else(|| too_long(secs(), self.most_minutes(), !a.is_outside()).filter(|_| !a.is_shot))
    }

    pub(super) fn along_row(&mut self, ui: &mut egui::Ui, to: &str) {
        let Some(mut all) = self.community.outbox.along.remove(to) else { return };
        let mut said = Vec::new();
        all.retain_mut(|x| match x {
            Attach::File(a) if !a.checked && a.is_ready() => {
                a.checked = true;
                let why = self.why_not(a);
                let fine = why.is_none();
                said.extend(why);
                fine
            }
            _ => true,
        });
        let mut gone = None;
        let mut note_of = None;
        egui::ScrollArea::horizontal().id_salt("along").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, x) in all.iter_mut().enumerate() {
                    let out = match x {
                        Attach::Post(p) => post_tile(ui, p),
                        Attach::File(a) => {
                            let clip = self.clip_along(a).filter(|_| !a.is_shot);
                            let says = clip.as_ref().and_then(|c| copy_reason(c, self.most_mb()));
                            let out = a.show(ui, clip.map_or(0.0, |c| c.duration()), says.as_ref());
                            note_of = note_of.take().or(says);
                            out
                        }
                    };
                    if out {
                        gone = Some(i);
                    }
                }
            });
        });
        if let Some(text) = note_of {
            note(ui, &text);
        }
        if let Some(i) = gone {
            all.remove(i);
        }
        if !all.is_empty() {
            self.community.outbox.along.insert(to.to_string(), all);
        }
        for why in said {
            self.toast(why, PINK());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_file_addresses_become_files() {
        let dir = std::env::temp_dir().join(format!("mimiclip along ✨ {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("my clip #1.mp4");
        std::fs::write(&file, "x").unwrap();
        let plain = file.to_string_lossy().replace('\\', "/");
        let escaped: String = plain
            .bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"/:._-".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") })
            .collect();
        let address = format!("file://{}{escaped}", if cfg!(windows) { "/" } else { "" });
        let found = files_in(&format!("{address}\r\n{address}\n")).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].canonicalize().unwrap(), file.canonicalize().unwrap());
        assert!(files_in(&format!("look at {address}")).is_none(), "words stay words");
        assert!(files_in("https://example.com/a.mp4").is_none());
        assert!(files_in("file:///nowhere/at/all.mp4").is_none());
        assert_eq!(files_in(&plain).is_some(), cfg!(unix), "file managers on Linux copy the plain path");
        assert!(files_in("file:///%zz").is_none() && files_in("file:///%4").is_none() && files_in("").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_paste_without_words_or_a_picture_is_noticed() {
        let v =
            |pressed| egui::Event::Key { key: egui::Key::V, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        let mut typed = false;
        assert!(!pasted_nothing(&[v(true)], &mut typed) && !pasted_nothing(&[v(false)], &mut typed), "just a letter");
        assert!(pasted_nothing(&[v(false)], &mut typed), "a paste that brought nothing only lets go of the key");
        assert!(!pasted_nothing(&[egui::Event::Paste("hi".into())], &mut typed) && !pasted_nothing(&[v(false)], &mut typed), "words came");
        assert!(!pasted_nothing(&[], &mut typed) && pasted_nothing(&[v(false)], &mut typed));
    }

    #[test]
    fn a_pasted_picture_is_kept_until_it_is_taken_off() {
        let ctx = egui::Context::default();
        let colour = Color32::from_rgb(200, 40, 90);
        let picture = Arc::new(egui::ColorImage::filled([300, 200], colour));
        let a = Along::pasted(picture.clone(), &ctx).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        while !a.is_ready() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(a.trouble().is_none() && a.is_shot && !a.is_outside());
        let kept = image::open(&a.file).unwrap().into_rgba8();
        assert_eq!((kept.dimensions(), kept.get_pixel(7, 9).0), ((300, 200), [200, 40, 90, 255]));
        let file = a.file.clone();
        drop(a);
        assert!(!file.exists());
        let empty = keep(&egui::ColorImage::filled([4, 4], Color32::TRANSPARENT), &file);
        assert!(empty.trouble.is_some() && !file.exists(), "nothing to see, nothing to send");
    }

    #[test]
    fn only_pictures_and_videos_go_along() {
        assert!(["a.PNG", "b.jpeg", "c.gif", "d.MP4", "e.mkv", "f.avi"].iter().all(|f| can_go(Path::new(f))));
        assert!(["a.exe", "b.zip", "c", "d.txt", "mp4"].iter().all(|f| !can_go(Path::new(f))));
    }
}
