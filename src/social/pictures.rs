use super::files::{folder, name_of, trim};
use crate::account::Client;
use crate::hold::Hold;
use eframe::egui::{self, TextureHandle};
use image::codecs::{gif, png, webp};
use image::{AnimationDecoder, DynamicImage, Frames, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    Face,
    Card,
    Wide,
    Full,
}

impl Size {
    fn side(self) -> u32 {
        match self {
            Size::Face => 160,
            Size::Card => 480,
            Size::Wide => 960,
            Size::Full => 2560,
        }
    }
}

const WORKERS: usize = 3;
const BATCH: usize = 8;
const LARGEST_FILE: u64 = 24 << 20;
const MOST_MOVING: usize = 24 << 20;
const MOST_FRAMES: usize = 900;
const MOST_PIXELS: u64 = 1 << 30;
const MOST_HELD: usize = 128 << 20;
const TRY_AGAIN: Duration = Duration::from_secs(45);

type Key = (String, Size);
type Moving = Vec<(RgbaImage, f32)>;

struct Want {
    key: Key,
    url: Option<String>,
    moving: bool,
}

pub struct Picture {
    frames: Vec<(TextureHandle, f32)>,
    bytes: usize,
    seen: u64,
}

impl Picture {
    pub fn at(&self, time: f64) -> (&TextureHandle, Option<f32>) {
        let total: f32 = self.frames.iter().map(|f| f.1).sum();
        if self.frames.len() < 2 || total <= 0.0 {
            return (&self.frames[0].0, None);
        }
        let mut left = time.rem_euclid(f64::from(total)) as f32;
        for (picture, secs) in &self.frames {
            if left < *secs {
                return (picture, Some(*secs - left));
            }
            left -= secs;
        }
        (&self.frames[0].0, Some(0.05))
    }

    pub fn size(&self) -> egui::Vec2 {
        self.frames[0].0.resolution_vec2()
    }
}

enum Held {
    Waiting,
    Missing(Instant),
    Ready(Picture),
}

struct Desk {
    want: Sender<Want>,
    got: Receiver<(Key, Option<Moving>)>,
}

impl Desk {
    fn open(ctx: &egui::Context, client: Option<&Client>) -> Desk {
        let (want, wanted) = channel::<Want>();
        let (tx, got) = channel();
        let wanted = Arc::new(Mutex::new(wanted));
        for _ in 0..WORKERS {
            let (wanted, tx, client, ctx) = (wanted.clone(), tx.clone(), client.cloned(), ctx.clone());
            std::thread::spawn(move || {
                loop {
                    let batch: Vec<Want> = {
                        let rx = wanted.hold();
                        let Ok(first) = rx.recv() else { return };
                        std::iter::once(first).chain(rx.try_iter().take(BATCH - 1)).collect()
                    };
                    load(client.as_ref(), batch, |key, picture| {
                        let _ = tx.send((key, picture));
                        ctx.request_repaint();
                    });
                }
            });
        }
        Desk { want, got }
    }
}

pub struct Pictures {
    ctx: egui::Context,
    client: Option<Client>,
    desk: Option<Desk>,
    held: HashMap<Key, Held>,
    moving: bool,
}

impl Pictures {
    pub fn new(ctx: egui::Context, client: Option<Client>) -> Pictures {
        Pictures { ctx, client, desk: None, held: HashMap::new(), moving: true }
    }

    pub fn let_move(&mut self, moving: bool) {
        if self.moving != moving {
            self.moving = moving;
            self.held.clear();
        }
    }

    pub fn poll(&mut self) {
        let got: Vec<_> = self.desk.iter().flat_map(|d| d.got.try_iter()).collect();
        if got.is_empty() {
            return;
        }
        let now = self.ctx.cumulative_frame_nr();
        for (key, picture) in got {
            let made = picture.filter(|p| !p.is_empty()).map(|frames| {
                let bytes = frames.iter().map(|(f, _)| f.as_raw().len()).sum();
                let frames = frames
                    .into_iter()
                    .map(|(f, secs)| (self.ctx.load_texture("community", crate::media::pixels(&f), egui::TextureOptions::LINEAR), secs))
                    .collect();
                Held::Ready(Picture { frames, bytes, seen: now })
            });
            self.held.insert(key, made.unwrap_or_else(|| Held::Missing(Instant::now())));
        }
        self.make_room();
    }

    fn make_room(&mut self) {
        let ready = |h: &Held| if let Held::Ready(p) = h { Some((p.seen, p.bytes)) } else { None };
        let mut sizes: Vec<(u64, usize)> = self.held.values().filter_map(ready).collect();
        if sizes.iter().map(|s| s.1).sum::<usize>() <= MOST_HELD {
            return;
        }
        sizes.sort_unstable_by_key(|s| std::cmp::Reverse(s.0));
        let newest = sizes[0].0;
        let mut sum = 0;
        let oldest = sizes.iter().find(|s| {
            sum += s.1;
            sum > MOST_HELD * 3 / 4
        });
        let limit = oldest.map_or(0, |s| s.0).min(newest.saturating_sub(1));
        self.held.retain(|_, h| !matches!(h, Held::Ready(p) if p.seen <= limit));
    }

    pub fn get(&mut self, url: Option<&String>, size: Size) -> Option<&Picture> {
        let url = url?;
        self.held(name_of(url)?.to_string(), Some(url), size)
    }

    pub fn local(&mut self, file: &Path, size: Size) -> Option<&Picture> {
        self.held(file.to_string_lossy().into_owned(), None, size)
    }

    fn held(&mut self, name: String, url: Option<&String>, size: Size) -> Option<&Picture> {
        let key = (name, size);
        let ask = match self.held.get(&key) {
            None => true,
            Some(Held::Missing(at)) => at.elapsed() > TRY_AGAIN,
            _ => false,
        };
        if ask {
            let moving = self.moving && size != Size::Full;
            let desk = self.desk.get_or_insert_with(|| Desk::open(&self.ctx, self.client.as_ref()));
            let _ = desk.want.send(Want { key: key.clone(), url: url.cloned(), moving });
            self.held.insert(key.clone(), Held::Waiting);
        }
        let now = self.ctx.cumulative_frame_nr();
        match self.held.get_mut(&key) {
            Some(Held::Ready(p)) => {
                p.seen = now;
                Some(p)
            }
            _ => None,
        }
    }

    pub fn failed(&self, url: &str, size: Size) -> bool {
        name_of(url).is_none_or(|n| matches!(self.held.get(&(n.to_string(), size)), Some(Held::Missing(_))))
    }
}

fn load(client: Option<&Client>, batch: Vec<Want>, mut tell: impl FnMut(Key, Option<Moving>)) {
    let dir = folder();
    let _ = std::fs::create_dir_all(&dir);
    let missing: Vec<(String, PathBuf)> =
        batch.iter().filter_map(|w| Some((w.url.clone()?, dir.join(&w.key.0)))).filter(|(_, to)| !to.is_file()).collect();
    if let Some(c) = client.filter(|_| !missing.is_empty()) {
        c.fetch(&missing, LARGEST_FILE);
    }
    for w in batch {
        let path = dir.join(&w.key.0);
        let picture = std::fs::read(&path).ok().and_then(|b| decode(&b, w.key.1.side(), w.moving));
        tell(w.key, picture);
    }
}

fn smaller(picture: DynamicImage, side: u32) -> DynamicImage {
    if picture.width().max(picture.height()) <= side { picture } else { picture.thumbnail(side, side) }
}

fn limits() -> Limits {
    let mut l = Limits::default();
    l.max_image_width = Some(16384);
    l.max_image_height = Some(16384);
    l.max_alloc = Some(320 << 20);
    l
}

fn play(frames: Frames, side: u32) -> Moving {
    let mut out: Moving = Vec::new();
    let (mut step, mut pixels) = (1, 0);
    for (i, frame) in frames.take(MOST_FRAMES).map_while(Result::ok).enumerate() {
        pixels += u64::from(frame.buffer().width()) * u64::from(frame.buffer().height());
        if pixels > MOST_PIXELS {
            break;
        }
        let (n, d) = frame.delay().numer_denom_ms();
        let ms = n as f32 / d.max(1) as f32;
        let secs = if ms < 20.0 { 0.1 } else { ms.min(10_000.0) / 1000.0 };
        let most = out.first().map_or(usize::MAX, |(p, _)| (MOST_MOVING / p.as_raw().len().max(1)).clamp(2, 240));
        if out.len() >= most {
            let mut kept: Moving = Vec::with_capacity(most);
            for (k, (picture, secs)) in out.drain(..).enumerate() {
                match kept.last_mut().filter(|_| k % 2 == 1) {
                    Some(last) => last.1 += secs,
                    None => kept.push((picture, secs)),
                }
            }
            out = kept;
            step *= 2;
        }
        match out.last_mut().filter(|_| i % step != 0) {
            Some(last) => last.1 += secs,
            None => out.push((smaller(DynamicImage::ImageRgba8(frame.into_buffer()), side).into_rgba8(), secs)),
        }
    }
    out
}

fn moving(bytes: &[u8], format: ImageFormat, side: u32) -> Option<Moving> {
    let from = Cursor::new(bytes);
    let frames = match format {
        ImageFormat::Gif => {
            let mut d = gif::GifDecoder::new(from).ok()?;
            d.set_limits(limits()).ok()?;
            d.into_frames()
        }
        ImageFormat::WebP => {
            let mut d = webp::WebPDecoder::new(from).ok()?;
            d.set_limits(limits()).ok()?;
            d.has_animation().then(|| d.into_frames())?
        }
        ImageFormat::Png => {
            let d = png::PngDecoder::with_limits(from, limits()).ok()?;
            d.is_apng().ok()?.then(|| d.apng().ok())??.into_frames()
        }
        _ => return None,
    };
    Some(play(frames, side)).filter(|f| f.len() > 1)
}

pub fn decode(bytes: &[u8], side: u32, may_move: bool) -> Option<Moving> {
    let format = image::guess_format(bytes).ok()?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif) {
        return None;
    }
    if let Some(frames) = may_move.then(|| moving(bytes, format, side)).flatten() {
        return Some(frames);
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits());
    Some(vec![(smaller(reader.decode().ok()?, side).into_rgba8(), 0.0)])
}

pub fn tidy(most_mb: u32, used: &[PathBuf]) -> u64 {
    trim(&folder(), u64::from(most_mb) << 20, used)
}

pub struct Crop {
    pub centre: (f32, f32),
    pub zoom: f32,
}

impl Crop {
    pub fn area(&self, w: u32, h: u32, aspect: f32) -> (u32, u32, u32, u32) {
        let (fw, fh) = (w as f32, h as f32);
        let (cw, ch) = if fw / fh > aspect { (fh * aspect, fh) } else { (fw, fw / aspect) };
        let zoom = self.zoom.clamp(1.0, 8.0);
        let (cw, ch) = ((cw / zoom).max(1.0), (ch / zoom).max(1.0));
        let x = (self.centre.0 * fw - cw / 2.0).clamp(0.0, fw - cw);
        let y = (self.centre.1 * fh - ch / 2.0).clamp(0.0, fh - ch);
        let (cw, ch) = (cw.round().max(1.0) as u32, ch.round().max(1.0) as u32);
        (x as u32, y as u32, cw.min(w - x as u32), ch.min(h - y as u32))
    }
}

pub fn cut(from: &Path, to: &Path, crop: &Crop, (w, h): (u32, u32), most: u64) -> Result<PathBuf, String> {
    let bytes = std::fs::read(from).map_err(|e| format!("The picture couldn't be read: {e}"))?;
    let frames = decode(&bytes, 4096, true).ok_or("That picture can't be read. Use a PNG, JPEG, WebP or GIF.")?;
    let cropped = |p: &RgbaImage, (w, h): (u32, u32)| {
        let (x, y, cw, ch) = crop.area(p.width(), p.height(), w as f32 / h as f32);
        let part = image::imageops::crop_imm(p, x, y, cw, ch).to_image();
        if cw <= w { part } else { image::imageops::resize(&part, w, h, image::imageops::FilterType::Triangle) }
    };
    let write = |e: image::ImageError| format!("The picture couldn't be written: {e}");
    if frames.len() == 1 {
        let picture = cropped(&frames[0].0, (w, h));
        let to = to.with_extension("png");
        picture.save(&to).map_err(write)?;
        if std::fs::metadata(&to).is_ok_and(|m| m.len() <= most) {
            return Ok(to);
        }
        let _ = std::fs::remove_file(&to);
        let to = to.with_extension("jpg");
        save_jpeg(&DynamicImage::ImageRgba8(picture), &to, 88).map_err(write)?;
        return Ok(to);
    }
    let to = to.with_extension("gif");
    for shrink in [1, 2, 3] {
        let size = (w / shrink, h / shrink);
        let file = std::fs::File::create(&to).map_err(|e| e.to_string())?;
        let mut out = gif::GifEncoder::new_with_speed(std::io::BufWriter::new(file), 20);
        out.set_repeat(gif::Repeat::Infinite).map_err(write)?;
        for (picture, secs) in &frames {
            let delay = image::Delay::from_saturating_duration(Duration::from_secs_f32(*secs));
            out.encode_frame(image::Frame::from_parts(cropped(picture, size), 0, 0, delay)).map_err(write)?;
        }
        drop(out);
        if std::fs::metadata(&to).is_ok_and(|m| m.len() <= most) {
            return Ok(to);
        }
    }
    let _ = std::fs::remove_file(&to);
    Err("That moving picture is too big. Try a shorter one.".into())
}

fn save_jpeg(picture: &DynamicImage, to: &Path, quality: u8) -> image::ImageResult<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(to)?);
    picture.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(file, quality))
}

pub fn preview(from: &Path, to: &Path) -> Option<()> {
    let bytes = std::fs::read(from).ok()?;
    let picture = decode(&bytes, 640, false)?.remove(0).0;
    save_jpeg(&DynamicImage::ImageRgba8(picture), to, 82).ok()
}

pub fn fits(from: &Path, to: &Path, most: u64) -> Result<PathBuf, String> {
    let size = std::fs::metadata(from).map_err(|e| format!("The picture couldn't be read: {e}"))?.len();
    let bytes = std::fs::read(from).map_err(|e| format!("The picture couldn't be read: {e}"))?;
    let format = image::guess_format(&bytes).map_err(|_| "That picture can't be read.")?;
    let known = matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif);
    if known && size <= most {
        return Ok(from.to_path_buf());
    }
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    reader.limits(limits());
    let mut picture = reader.decode().map_err(|_| "That picture can't be read.")?;
    let to = to.with_extension("jpg");
    for (side, quality) in [(8192, 92), (3840, 88), (2560, 82)] {
        picture = smaller(picture, side);
        save_jpeg(&picture, &to, quality).map_err(|e| e.to_string())?;
        if std::fs::metadata(&to).is_ok_and(|m| m.len() <= most) {
            return Ok(to);
        }
    }
    Err("That picture is too big.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moving_gif(count: u32, w: u32, h: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut out = gif::GifEncoder::new_with_speed(&mut bytes, 30);
        for i in 0..count {
            let shade = (i * 255 / count.max(1)) as u8;
            let picture = RgbaImage::from_pixel(w, h, image::Rgba([shade, 0, 255 - shade, 255]));
            out.encode_frame(image::Frame::from_parts(picture, 0, 0, image::Delay::from_numer_denom_ms(50, 1))).unwrap();
        }
        drop(out);
        bytes
    }

    fn folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mimiclip-pictures-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn moving_pictures_move_and_still_ones_dont() {
        let gif = moving_gif(6, 40, 20);
        let all = decode(&gif, 160, true).unwrap();
        assert_eq!((all.len(), all[0].0.dimensions()), (6, (40, 20)));
        assert!((all.iter().map(|f| f.1).sum::<f32>() - 0.3).abs() < 0.01);
        assert_eq!(decode(&gif, 160, false).unwrap().len(), 1);
        assert_eq!(decode(&gif, 10, true).unwrap()[0].0.dimensions(), (10, 5));
        for bad in [&b"nope"[..], b"GIF89a", b"\x89PNG\r\n\x1a\nxx", b""] {
            assert!(decode(bad, 100, true).is_none());
        }
    }

    #[test]
    fn long_moving_pictures_stay_small_in_memory() {
        let all = decode(&moving_gif(300, 160, 160), 160, true).unwrap();
        assert!(all.len() <= 240, "{}", all.len());
        assert!((all.iter().map(|f| f.1).sum::<f32>() - 15.0).abs() < 0.2, "it still takes as long");
    }

    #[test]
    fn a_crop_stays_inside_the_picture() {
        let c = |x, y, zoom| Crop { centre: (x, y), zoom };
        assert_eq!(c(0.5, 0.5, 1.0).area(200, 100, 1.0), (50, 0, 100, 100));
        assert_eq!(c(1.0, 1.0, 2.0).area(200, 100, 1.0), (150, 50, 50, 50));
        assert_eq!(c(-3.0, 9.0, 1.0).area(100, 200, 1.0), (0, 100, 100, 100));
        for (w, h) in [(1, 1), (3, 5000), (5000, 3), (17, 31)] {
            for a in [1.0, 2.5] {
                let (x, y, cw, ch) = c(0.9, 0.1, 5.0).area(w, h, a);
                assert!(cw >= 1 && ch >= 1 && x + cw <= w && y + ch <= h, "{w}x{h}: {x} {y} {cw} {ch}");
            }
        }
    }

    #[test]
    fn pictures_are_made_ready_to_send() {
        let dir = folder();
        let still = dir.join("still.png");
        RgbaImage::from_fn(900, 600, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, (x * y % 251) as u8, 255]))
            .save(&still)
            .unwrap();
        let whole = Crop { centre: (0.5, 0.5), zoom: 1.0 };
        let face = cut(&still, &dir.join("face"), &whole, (256, 256), 4 << 20).unwrap();
        assert_eq!(image::open(&face).unwrap().to_rgba8().dimensions(), (256, 256));
        let tight = cut(&still, &dir.join("tight"), &whole, (256, 256), 60_000).unwrap();
        assert_eq!(tight.extension().unwrap(), "jpg", "a smaller kind when it's too big");
        std::fs::write(dir.join("m.gif"), moving_gif(5, 120, 60)).unwrap();
        let gif = cut(&dir.join("m.gif"), &dir.join("moving"), &whole, (64, 64), 4 << 20).unwrap();
        assert_eq!(decode(&std::fs::read(&gif).unwrap(), 500, true).unwrap().len(), 5, "it still moves");
        assert!(cut(&dir.join("m.gif"), &dir.join("no"), &whole, (64, 64), 10).is_err());

        assert_eq!(fits(&still, &dir.join("x"), 50 << 20).unwrap(), still, "it goes as it is when it fits");
        let most = std::fs::metadata(&still).unwrap().len() - 1;
        let small = fits(&still, &dir.join("x"), most).unwrap();
        assert!(small != still && std::fs::metadata(&small).unwrap().len() <= most);
        assert!(fits(&still, &dir.join("x"), 2000).is_err());
        preview(&still, &dir.join("p.jpg")).unwrap();
        assert_eq!(image::open(dir.join("p.jpg")).unwrap().to_rgb8().dimensions(), (640, 427));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
