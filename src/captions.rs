use crate::config::{Behind, CaptionLook};
use crate::effects::{Segments, pieces};
use crate::overlay::{Canvas, straight};
use eframe::egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const PAGE: f32 = 1080.0;
const ROW: f32 = 1.24;
const ACROSS: f32 = 0.9;
const LARGEST: u64 = 16 << 20;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub friend: bool,
}

impl Line {
    pub fn track(friend: bool) -> crate::config::TrackKind {
        if friend { crate::config::TrackKind::Chat } else { crate::config::TrackKind::Mic }
    }

    fn is_empty(&self) -> bool {
        self.text.trim().is_empty() || self.end <= self.start
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Captions {
    pub show: bool,
    pub look: CaptionLook,
    pub lines: Vec<Line>,
}

impl Default for Captions {
    fn default() -> Self {
        Captions { show: true, look: CaptionLook::default(), lines: Vec::new() }
    }
}

pub fn sidecar(clip: &Path) -> PathBuf {
    clip.with_extension("captions")
}

impl Captions {
    pub fn read(clip: &Path) -> Option<Captions> {
        let file = sidecar(clip);
        if std::fs::metadata(&file).ok()?.len() > LARGEST {
            return None;
        }
        let mut read: Captions = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        read.look.tidy();
        read.lines.retain(|l| l.start.is_finite() && l.end.is_finite());
        Some(read)
    }

    pub fn write(&self, clip: &Path) -> std::io::Result<()> {
        let file = sidecar(clip);
        if !self.lines.is_empty() {
            return crate::keep::put(&file, &serde_json::to_vec(self)?);
        }
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn is_seen(&self) -> bool {
        self.show && self.lines.iter().any(|l| !l.is_empty())
    }

    pub fn at(&self, t: f64) -> Vec<&Line> {
        self.lines.iter().filter(|l| !l.is_empty() && l.start <= t && t < l.end).collect()
    }
}

pub fn family() -> FontFamily {
    FontFamily::Name("captions".into())
}

fn rows(p: &Painter, text: &str, size: f32, most: f32) -> Vec<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let whole_pixels = p.pixels_per_point();
    let cut = |wide: f32| -> Vec<String> {
        let laid = p.layout(text.clone(), FontId::new(size / whole_pixels, family()), Color32::WHITE, wide / whole_pixels);
        laid.rows.iter().map(|r| r.text().trim().to_string()).filter(|r| !r.is_empty()).collect()
    };
    let mut best = cut(most);
    if best.len() < 2 {
        return best;
    }
    let between_words = best.join(" ") == text;
    let (mut low, mut high) = (most / best.len() as f32 * 0.8, most);
    for _ in 0..6 {
        let middle = (low + high) / 2.0;
        let now = cut(middle);
        if now.len() <= best.len() && (!between_words || now.join(" ") == text) {
            (high, best) = (middle, now);
        } else {
            low = middle;
        }
    }
    best
}

fn edge(colour: Color32) -> Color32 {
    let bright = u32::from(colour.r()) * 3 + u32::from(colour.g()) * 6 + u32::from(colour.b());
    if bright > 700 { Color32::BLACK } else { Color32::WHITE }
}

pub fn paint(p: &Painter, frame: Rect, look: &CaptionLook, lines: &[&Line]) -> Option<Rect> {
    let unit = frame.width().min(frame.height()) / PAGE;
    if lines.is_empty() || unit <= 0.0 {
        return None;
    }
    let size = look.size.clamp(0.02, 0.2) * PAGE;
    let row = size * ROW * unit;
    let texts: Vec<(Vec<String>, Color32)> = lines
        .iter()
        .map(|l| {
            let [r, g, b] = if l.friend { look.friends } else { look.mine };
            let text = if look.capitals { l.text.to_uppercase() } else { l.text.clone() };
            (rows(p, &text, size, frame.width() / unit * ACROSS), Color32::from_rgb(r, g, b))
        })
        .collect();
    let gap = row * 0.18;
    let tall = texts.iter().map(|(rows, _)| rows.len() as f32 * row + gap).sum::<f32>();
    let down = if frame.height() > frame.width() { look.down_tall } else { look.down };
    let mut bottom = (frame.top() + frame.height() * down.clamp(0.0, 1.0)).max(frame.top() + tall).min(frame.bottom() - gap / 2.0);
    let font = FontId::new(size * unit, family());
    let mut all = Rect::NOTHING;
    for (rows, colour) in texts {
        let top = bottom - rows.len() as f32 * row;
        let galleys: Vec<_> = rows.into_iter().map(|r| p.layout_no_wrap(r, font.clone(), colour)).collect();
        let wide = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max);
        let pad = Vec2::new(size * unit * 0.32, size * unit * 0.1);
        let place = Rect::from_min_max(Pos2::new(frame.center().x - wide / 2.0, top), Pos2::new(frame.center().x + wide / 2.0, bottom));
        if look.behind == Behind::Box {
            let round = (size * unit * 0.22).min(120.0) as u8;
            p.rect_filled(place.expand2(pad), round, Color32::from_black_alpha(if edge(colour) == Color32::BLACK { 175 } else { 60 }));
        }
        for (i, galley) in galleys.into_iter().enumerate() {
            let at = Pos2::new(frame.center().x - galley.size().x / 2.0, top + i as f32 * row + (row - galley.size().y) / 2.0);
            if look.behind == Behind::Outline {
                let far = (size * unit * 0.075).max(1.0);
                for k in 0..16 {
                    let turn = Vec2::angled(k as f32 * std::f32::consts::TAU / 16.0);
                    p.galley_with_override_text_color(at + turn * far, galley.clone(), edge(colour));
                }
            }
            p.galley(at, galley, colour);
        }
        all = all.union(place.expand2(pad));
        bottom = top - gap;
    }
    Some(all)
}

fn moments(lines: &[Line], segments: &Segments) -> Vec<(i64, Vec<usize>)> {
    let ms = |t: f64| (t * 1000.0).round() as i64;
    let shown = lines.iter().enumerate().filter(|(_, l)| !l.is_empty());
    let spans: Vec<(i64, i64, usize)> =
        shown.flat_map(|(i, l)| pieces(segments, l.start, l.end).into_iter().map(move |p| (ms(p.from), ms(p.to), i))).collect();
    let mut times: Vec<i64> = spans.iter().flat_map(|(from, to, _)| [*from, *to]).chain([0]).collect();
    times.sort_unstable();
    times.dedup();
    let mut out: Vec<(i64, Vec<usize>)> = Vec::new();
    for t in times {
        let now: Vec<usize> = spans.iter().filter(|(from, to, _)| *from <= t && t < *to).map(|(.., i)| *i).collect();
        if out.last().is_none_or(|(_, before)| *before != now) {
            out.push((t, now));
        }
    }
    out
}

pub struct Strip {
    folder: PathBuf,
    pub list: PathBuf,
    pub top: f32,
    pub height: f32,
}

impl Drop for Strip {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

pub fn strip(
    captions: &Captions,
    segments: &Segments,
    (w, h): (u32, u32),
    folder: PathBuf,
    stopped: impl Fn() -> bool,
) -> Result<Option<Strip>, String> {
    let moments = moments(&captions.lines, segments);
    if moments.iter().all(|(_, lines)| lines.is_empty()) {
        return Ok(None);
    }
    let failed = |e: String| format!("The captions couldn't be drawn: {e}");
    std::fs::create_dir_all(&folder).map_err(|e| failed(e.to_string()))?;
    let page = Rect::from_min_size(Pos2::ZERO, Vec2::new(w as f32, h as f32));
    let lines = |which: &[usize]| -> Vec<&Line> { which.iter().map(|i| &captions.lines[*i]).collect() };
    let mut canvas = Canvas::new(Vec2::splat(8.0), 1.0);
    let bounds = Cell::new(Rect::NOTHING);
    canvas.draw(|p, _| {
        let mut unseen = p.clone();
        unseen.set_invisible();
        for (_, which) in &moments {
            if let Some(place) = paint(&unseen, page, &captions.look, &lines(which)) {
                bounds.set(bounds.get().union(place));
            }
        }
    });
    let top = ((bounds.get().top() - 4.0).max(0.0) as u32) & !1;
    let tall =
        ((bounds.get().bottom() + 4.0).min(h as f32).ceil() as u32).saturating_sub(top).next_multiple_of(2).min((h - top) & !1).max(2);
    let list = folder.join("list.ffconcat");
    let strip = Strip { folder, list, top: top as f32 / h as f32, height: tall as f32 / h as f32 };
    canvas.resize(Vec2::new(w as f32, tall as f32));
    let mut drawn: HashMap<&[usize], usize> = HashMap::new();
    let mut listed = String::from("ffconcat version 1.0\n");
    for (i, (from, which)) in moments.iter().enumerate() {
        if stopped() {
            return Err("Export cancelled.".into());
        }
        let next = drawn.len();
        let n = *drawn.entry(which).or_insert(next);
        if n == next {
            let picture = canvas.draw(|p, _| _ = paint(p, page.translate(Vec2::new(0.0, -(top as f32))), &captions.look, &lines(which)));
            let to = strip.folder.join(format!("{n}.png"));
            image::save_buffer(to, &straight(picture), w, tall, image::ColorType::Rgba8).map_err(|e| failed(e.to_string()))?;
        }
        listed += &format!("file {n}.png\noption framerate 1000\n");
        if let Some((to, _)) = moments.get(i + 1) {
            listed += &format!("duration {:.3}\n", (to - from) as f64 / 1000.0);
        }
    }
    std::fs::write(&strip.list, listed).map_err(|e| failed(e.to_string()))?;
    Ok(Some(strip))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Speed;

    fn line(start: f64, end: f64, text: &str) -> Line {
        Line { start, end, text: text.into(), friend: false }
    }

    #[test]
    fn captions_follow_cuts_and_speed() {
        let lines = [line(1.0, 2.0, "one"), line(1.5, 3.0, "two"), line(4.0, 4.5, "  "), line(5.0, 5.5, "slow"), line(8.0, 9.0, "cut")];
        let whole = moments(&lines, &[(0.0, 10.0, Speed::Normal)]);
        let expected = [
            (0, vec![]),
            (1000, vec![0]),
            (1500, vec![0, 1]),
            (2000, vec![1]),
            (3000, vec![]),
            (5000, vec![3]),
            (5500, vec![]),
            (8000, vec![4]),
            (9000, vec![]),
        ];
        assert_eq!(whole, expected);
        let cut = moments(&lines, &[(1.2, 1.8, Speed::Normal), (5.0, 6.0, Speed::Half)]);
        assert_eq!(cut, [(0, vec![0]), (300, vec![0, 1]), (600, vec![3]), (1600, vec![])]);
        assert_eq!(moments(&lines, &[(3.0, 4.9, Speed::Normal)]), [(0, vec![])], "nothing is said in this part");
        let fast = moments(&lines, &[(0.0, 4.0, Speed::Four), (5.0, 9.0, Speed::Double)]);
        assert_eq!(
            fast,
            [
                (0, vec![]),
                (250, vec![0]),
                (375, vec![0, 1]),
                (500, vec![1]),
                (750, vec![]),
                (1000, vec![3]),
                (1250, vec![]),
                (2500, vec![4]),
                (3000, vec![])
            ]
        );
    }

    #[test]
    fn rows_break_the_same_in_the_preview_and_the_export() {
        let text = "I can't believe that he just did that with a knife, look at his health";
        let broken = |ppp: f32, most: f32| {
            let got = Cell::new(vec![]);
            Canvas::new(Vec2::splat(8.0), ppp).draw(|p, _| got.set(rows(p, text, 65.0, most)));
            got.into_inner()
        };
        for most in [1728.0, 972.0] {
            let once = broken(1.0, most);
            assert_eq!(once.join(" "), text, "words stay whole");
            assert!(once.len() > 1);
            assert_eq!((once.clone(), once.clone()), (broken(1.25, most), broken(2.0, most)));
            let (short, long) = (once.iter().map(String::len).min().unwrap(), once.iter().map(String::len).max().unwrap());
            assert!(short * 2 > long, "no lonely word on the last row: {once:?}");
        }
        assert_eq!(broken(1.0, 100_000.0), [text]);
    }

    #[test]
    fn captions_stay_with_their_clip() {
        let dir = std::env::temp_dir().join(format!("mimiclip-captions-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("Clip.mp4");
        assert_eq!(Captions::read(&clip), None);
        let mut made =
            Captions { lines: vec![line(1.0, 2.0, "héllo"), Line { friend: true, ..line(2.0, 3.0, "你好") }], ..Default::default() };
        made.write(&clip).unwrap();
        assert_eq!(Captions::read(&clip).unwrap(), made);
        assert!(made.is_seen());
        made.show = false;
        assert!(!made.is_seen());
        made.lines.clear();
        made.write(&clip).unwrap();
        assert!(!sidecar(&clip).exists(), "no captions, no file");
        made.write(&clip).unwrap();
        std::fs::write(sidecar(&clip), r#"{"look":{"size":900,"down":null},"lines":[]}"#).unwrap();
        assert_eq!(Captions::read(&clip), None, "a broken file is left alone");
        std::fs::write(sidecar(&clip), r#"{"look":{"size":900},"lines":[{"start":1,"end":2,"text":"hi"}]}"#).unwrap();
        assert_eq!(Captions::read(&clip).unwrap().look.size, 0.2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
