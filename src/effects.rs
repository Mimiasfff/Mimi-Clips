use crate::media::{RgbaFrame, Speed};
use serde::{Deserialize, Serialize};

pub type Segments = [(f64, f64, Speed)];

pub const MIN_LENGTH: f64 = 0.2;
pub const MIN_AREA: f32 = 0.02;
pub const MAX_ZOOM: f32 = 5.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zoom {
    pub start: f64,
    pub end: f64,
    pub x: f32,
    pub y: f32,
    pub amount: f32,
    pub ease: f32,
}

impl Default for Zoom {
    fn default() -> Self {
        Zoom { start: 0.0, end: 2.0, x: 0.5, y: 0.5, amount: 2.0, ease: 0.35 }
    }
}

impl Zoom {
    fn ramp(&self) -> f64 {
        f64::from(self.ease.max(0.0)).min((self.end - self.start) / 2.0).max(0.001)
    }

    pub fn scale_at(&self, t: f64) -> f32 {
        if t < self.start || t > self.end {
            return 1.0;
        }
        let ramp = self.ramp();
        let u = ((t - self.start) / ramp).min((self.end - t) / ramp).clamp(0.0, 1.0);
        1.0 + (self.amount.clamp(1.0, MAX_ZOOM) - 1.0) * (u * u * (3.0 - 2.0 * u)) as f32
    }

    pub fn window(&self, scale: f32) -> Area {
        let size = 1.0 / scale.max(1.0);
        let left = (self.x - size / 2.0).clamp(0.0, 1.0 - size);
        let top = (self.y - size / 2.0).clamp(0.0, 1.0 - size);
        Area { x: left, y: top, w: size, h: size }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for Area {
    fn default() -> Self {
        Area { x: 0.35, y: 0.42, w: 0.3, h: 0.16 }
    }
}

impl Area {
    pub const FULL: Area = Area { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };

    pub fn fitted(self) -> Area {
        let w = self.w.clamp(MIN_AREA, 1.0);
        let h = self.h.clamp(MIN_AREA, 1.0);
        Area { x: self.x.clamp(0.0, 1.0 - w), y: self.y.clamp(0.0, 1.0 - h), w, h }
    }

    fn pixels(self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        let a = self.fitted();
        let span = |from: f32, len: f32, total: u32| {
            let total = total & !1;
            let lo = ((from * total as f32).floor() as u32 & !1).min(total.saturating_sub(2));
            let hi = (((from + len) * total as f32).ceil() as u32).div_ceil(2) * 2;
            (lo, hi.min(total).saturating_sub(lo).max(2))
        };
        let (x, w) = span(a.x, a.w, width);
        let (y, h) = span(a.y, a.h, height);
        (x, y, w, h)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HideStyle {
    #[default]
    Blur,
    Pixels,
    Solid,
}

impl HideStyle {
    pub const ALL: [HideStyle; 3] = [HideStyle::Blur, HideStyle::Pixels, HideStyle::Solid];

    pub fn label(self) -> &'static str {
        match self {
            HideStyle::Blur => "Blur",
            HideStyle::Pixels => "Pixelate",
            HideStyle::Solid => "Solid box",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hide {
    pub start: f64,
    pub end: f64,
    pub whole: bool,
    pub area: Area,
    pub style: HideStyle,
    pub strength: f32,
    pub color: [u8; 3],
}

impl Default for Hide {
    fn default() -> Self {
        Hide { start: 0.0, end: 0.0, whole: true, area: Area::default(), style: HideStyle::Blur, strength: 0.6, color: [12, 12, 16] }
    }
}

impl Hide {
    pub fn shows_at(&self, t: f64, fps: f64) -> bool {
        let margin = 1.0 / fps.max(1.0);
        self.whole || (t >= self.start - margin && t <= self.end + margin)
    }

    fn sigma(&self, height: f32) -> f32 {
        (height * (0.008 + 0.042 * self.strength.clamp(0.0, 1.0))).max(1.0)
    }

    fn block(&self, height: f32) -> f32 {
        (height * (0.012 + 0.05 * self.strength.clamp(0.0, 1.0))).max(2.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub zooms: Vec<Zoom>,
    pub hides: Vec<Hide>,
}

impl Effects {
    pub fn is_empty(&self) -> bool {
        self.zooms.iter().all(|z| z.amount <= 1.001) && self.hides.is_empty()
    }

    pub fn view_at(&self, t: f64) -> Area {
        self.zooms.iter().find(|z| t >= z.start && t <= z.end).map_or(Area::FULL, |z| z.window(z.scale_at(t)))
    }

    pub fn hide_in(&self, frame: &mut RgbaFrame, t: f64, fps: f64) {
        for hide in self.hides.iter().filter(|h| h.shows_at(t, fps)) {
            cover(frame, hide);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub from: f64,
    pub to: f64,
    pub origin: f64,
    pub rate: f64,
}

impl Piece {
    fn output(&self, source: f64) -> f64 {
        self.origin + source / self.rate
    }
}

pub fn pieces(segments: &Segments, start: f64, end: f64) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut at = 0.0;
    for (a, b, speed) in segments {
        let rate = speed.rate();
        let origin = at - a / rate;
        let (from, to) = (start.max(*a), end.min(*b));
        if to > from {
            out.push(Piece { from: origin + from / rate, to: origin + to / rate, origin, rate });
        }
        at += (b - a) / rate;
    }
    out
}

fn enable(segments: &Segments, hide: &Hide, fps: f64) -> Option<String> {
    if hide.whole {
        return Some(String::new());
    }
    let margin = 1.0 / fps.max(1.0);
    let spans: Vec<String> = pieces(segments, hide.start - margin, hide.end + margin)
        .iter()
        .map(|p| format!("between(t,{:.4},{:.4})", (p.from - 0.0005).max(0.0), p.to + 0.0005))
        .collect();
    (!spans.is_empty()).then(|| format!(":enable='{}'", spans.join("+")))
}

pub fn hide_filters(mut input: String, hides: &[Hide], segments: &Segments, (width, height): (u32, u32), fps: f64) -> (String, String) {
    let mut chain = String::new();
    for (i, hide) in hides.iter().enumerate() {
        let Some(enable) = enable(segments, hide, fps) else { continue };
        let (x, y, w, h) = hide.area.pixels(width, height);
        if hide.style == HideStyle::Solid {
            let [r, g, b] = hide.color;
            chain.push_str(&format!("{input}drawbox=x={x}:y={y}:w={w}:h={h}:color=0x{r:02x}{g:02x}{b:02x}:t=fill{enable}[hd{i}];"));
        } else {
            let cover = if hide.style == HideStyle::Blur {
                format!("gblur=sigma={:.2}:steps=2", hide.sigma(height as f32))
            } else {
                let block = hide.block(height as f32);
                let cells = |len: u32| (len as f32 / block).round().max(1.0) as u32;
                format!("scale={}:{}:flags=area,scale={w}:{h}:flags=neighbor", cells(w), cells(h))
            };
            chain.push_str(&format!(
                "{input}split[ha{i}][hb{i}];[hb{i}]crop={w}:{h}:{x}:{y},{cover}[hc{i}];[ha{i}][hc{i}]overlay=x={x}:y={y}{enable}[hd{i}];"
            ));
        }
        input = format!("[hd{i}]");
    }
    (chain, input)
}

pub fn zoom_filter(zooms: &[Zoom], segments: &Segments, width: u32, height: u32, fps: f64) -> Option<String> {
    let (mut z, mut x, mut y) = ("1".to_string(), "0.5".to_string(), "0.5".to_string());
    let mut any = false;
    for zoom in zooms.iter().rev().filter(|z| z.amount > 1.001 && z.end > z.start) {
        for p in pieces(segments, zoom.start, zoom.end).iter().rev() {
            any = true;
            let (start, end, ramp) = (p.output(zoom.start), p.output(zoom.end), zoom.ramp() / p.rate);
            let within = format!("between(ot,{:.4},{:.4})", p.from, p.to);
            let more = f64::from(zoom.amount.clamp(1.0, MAX_ZOOM)) - 1.0;
            let u = format!("clip(min((ot-{start:.4})/{ramp:.4},({end:.4}-ot)/{ramp:.4}),0,1)");
            z = format!("if({within},st(0,{u})*0+1+{more:.4}*ld(0)*ld(0)*(3-2*ld(0)),{z})");
            x = format!("if({within},{:.4},{x})", zoom.x);
            y = format!("if({within},{:.4},{y})", zoom.y);
        }
    }
    any.then(|| {
        format!(
            "fps={fps:.3},zoompan=z='{z}':x='clip(({x})*iw-iw/zoom/2,0,iw-iw/zoom)':y='clip(({y})*ih-ih/zoom/2,0,ih-ih/zoom)':d=1:s={width}x{height}:fps={fps:.3},setsar=1"
        )
    })
}

fn cover(frame: &mut RgbaFrame, hide: &Hide) {
    let (x, y, w, h) = hide.area.pixels(frame.w as u32, frame.h as u32);
    let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
    if x + w > frame.w || y + h > frame.h {
        return;
    }
    let (wide, height) = (frame.w, frame.h as f32);
    match hide.style {
        HideStyle::Solid => {
            let [r, g, b] = hide.color;
            for row in y..y + h {
                let from = (row * frame.w + x) * 4;
                for px in frame.data_mut()[from..from + w * 4].as_chunks_mut::<4>().0 {
                    *px = [r, g, b, 255];
                }
            }
        }
        HideStyle::Pixels => {
            let block = hide.block(height);
            let (cols, rows) = ((w as f32 / block).round().max(1.0) as usize, (h as f32 / block).round().max(1.0) as usize);
            for row in 0..rows {
                for col in 0..cols {
                    let (x0, x1) = (x + col * w / cols, x + (col + 1) * w / cols);
                    let (y0, y1) = (y + row * h / rows, y + (row + 1) * h / rows);
                    average(frame, x0, x1, y0, y1);
                }
            }
        }
        HideStyle::Blur => {
            let sigma = hide.sigma(height);
            let radius = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round().max(1.0) as usize;
            let mut line = vec![[0u32; 3]; w.max(h)];
            for _ in 0..3 {
                for row in y..y + h {
                    soften(frame.data_mut(), (row * wide + x) * 4, 4, w, radius, &mut line);
                }
                for col in x..x + w {
                    soften(frame.data_mut(), (y * wide + col) * 4, wide * 4, h, radius, &mut line);
                }
            }
        }
    }
}

fn average(frame: &mut RgbaFrame, x0: usize, x1: usize, y0: usize, y1: usize) {
    let (count, wide) = (((x1 - x0) * (y1 - y0)) as u32, frame.w);
    if count == 0 {
        return;
    }
    let part = |row: usize| (row * wide + x0) * 4..(row * wide + x1) * 4;
    let mut sum = [0u32; 3];
    for row in y0..y1 {
        for px in frame.data()[part(row)].as_chunks::<4>().0 {
            for c in 0..3 {
                sum[c] += u32::from(px[c]);
            }
        }
    }
    let mean = sum.map(|s| (s / count) as u8);
    for row in y0..y1 {
        for px in frame.data_mut()[part(row)].as_chunks_mut::<4>().0 {
            px[..3].copy_from_slice(&mean);
        }
    }
}

fn soften(data: &mut [u8], start: usize, step: usize, len: usize, radius: usize, line: &mut [[u32; 3]]) {
    let at = |i: usize| start + i * step;
    let read = |data: &[u8], i: usize| {
        let p = at(i);
        [u32::from(data[p]), u32::from(data[p + 1]), u32::from(data[p + 2])]
    };
    for (i, slot) in line.iter_mut().enumerate().take(len) {
        *slot = read(data, i);
    }
    let size = (2 * radius + 1) as u32;
    let edge = |i: isize| line[i.clamp(0, len as isize - 1) as usize];
    let mut sum = [0u32; 3];
    for i in -(radius as isize)..=radius as isize {
        let v = edge(i);
        for c in 0..3 {
            sum[c] += v[c];
        }
    }
    for i in 0..len {
        let p = at(i);
        let (add, drop) = (edge(i as isize + radius as isize + 1), edge(i as isize - radius as isize));
        for c in 0..3 {
            data[p + c] = (sum[c] / size) as u8;
            sum[c] = sum[c] + add[c] - drop[c];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooms_ease_in_and_out_and_stay_inside_the_frame() {
        let z = Zoom { start: 1.0, end: 3.0, x: 0.95, y: 0.1, amount: 2.0, ease: 0.5 };
        assert_eq!(z.scale_at(0.9), 1.0);
        assert!((z.scale_at(1.25) - 1.5).abs() < 1e-3);
        assert_eq!(z.scale_at(2.0), 2.0);
        assert!((z.scale_at(2.75) - 1.5).abs() < 1e-3);
        assert_eq!(z.scale_at(3.1), 1.0);
        assert_eq!(z.window(2.0), Area { x: 0.5, y: 0.0, w: 0.5, h: 0.5 });
        let short = Zoom { start: 0.0, end: 0.2, ease: 5.0, ..z };
        assert!((short.scale_at(0.1) - 2.0).abs() < 1e-3);
    }

    #[test]
    fn source_times_follow_cuts_and_slow_motion() {
        let cuts = [(2.0, 4.0, Speed::Normal), (6.0, 7.0, Speed::Half)];
        let spans = |a, b| pieces(&cuts, a, b).iter().map(|p| (p.from, p.to)).collect::<Vec<_>>();
        assert_eq!(spans(0.0, 1.0), vec![]);
        assert_eq!(spans(3.0, 3.5), vec![(1.0, 1.5)]);
        assert_eq!(spans(3.0, 6.5), vec![(1.0, 2.0), (2.0, 3.0)]);
        assert_eq!(spans(4.5, 5.5), vec![]);
    }

    #[test]
    fn hidden_areas_become_even_pixels_inside_the_video() {
        let a = Area { x: 0.9, y: 0.95, w: 0.4, h: 0.4 };
        let (x, y, w, h) = a.pixels(1920, 1080);
        assert!(x + w <= 1920 && y + h <= 1080);
        assert!([x, y, w, h].iter().all(|v| v % 2 == 0));
        let (_, _, w, h) = Area { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }.pixels(1920, 1080);
        assert!(w >= 2 && h >= 2);
    }

    #[test]
    fn a_part_that_was_cut_out_adds_no_filter() {
        let cuts = [(0.0, 2.0, Speed::Normal)];
        let gone = Hide { whole: false, start: 5.0, end: 6.0, ..Default::default() };
        let (chain, out) = hide_filters("[in]".into(), &[gone], &cuts, (640, 360), 30.0);
        assert_eq!((chain.as_str(), out.as_str()), ("", "[in]"));
        let zoom = Zoom { start: 5.0, end: 6.0, ..Default::default() };
        assert_eq!(zoom_filter(&[zoom], &cuts, 640, 360, 30.0), None);
    }

    #[test]
    fn preview_hides_only_the_chosen_area() {
        let (w, h) = (64usize, 64usize);
        let data: Vec<u8> = (0..w * h).flat_map(|i| if (i % w + i / w) % 2 == 0 { [255, 255, 255, 255] } else { [0, 0, 0, 255] }).collect();
        for style in HideStyle::ALL {
            let mut f = RgbaFrame::read(w, h, &mut &data[..]).unwrap();
            let area = Area { x: 0.25, y: 0.25, w: 0.5, h: 0.5 };
            let fx =
                Effects { hides: vec![Hide { area, style, strength: 1.0, color: [9, 9, 9], ..Default::default() }], ..Default::default() };
            fx.hide_in(&mut f, 0.0, 60.0);
            let px = |x: usize, y: usize| f.data()[(y * w + x) * 4];
            assert_eq!((px(2, 2), px(3, 2)), (255, 0), "{style:?} leaves the rest alone");
            let (a, b) = (px(32, 32), px(33, 32));
            assert!(a.abs_diff(b) < 12, "{style:?} still shows detail: {a} {b}");
        }
    }
}
