use crate::config::{PressLook, PressSettings};
use crate::controller::Button;
use crate::overlay::Canvas;
use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Key {
    pub name: &'static str,
    pub label: &'static str,
    #[cfg_attr(unix, allow(dead_code))]
    code: u8,
    block: usize,
    x: f32,
    row: u8,
    w: f32,
}

const fn key(name: &'static str, code: u8, x: f32, row: u8) -> Key {
    Key { name, label: name, code, block: 0, x, row, w: 1.0 }
}

const fn wide(name: &'static str, label: &'static str, code: u8, block: usize, x: f32, row: u8, w: f32) -> Key {
    Key { name, label, code, block, x, row, w }
}

pub const KEYS: [Key; 59] = [
    key("Q", 0x51, 1.5, 1),
    key("W", 0x57, 2.5, 1),
    key("E", 0x45, 3.5, 1),
    key("R", 0x52, 4.5, 1),
    key("T", 0x54, 5.5, 1),
    key("Y", 0x59, 6.5, 1),
    key("U", 0x55, 7.5, 1),
    key("I", 0x49, 8.5, 1),
    key("O", 0x4F, 9.5, 1),
    key("P", 0x50, 10.5, 1),
    key("A", 0x41, 1.75, 2),
    key("S", 0x53, 2.75, 2),
    key("D", 0x44, 3.75, 2),
    key("F", 0x46, 4.75, 2),
    key("G", 0x47, 5.75, 2),
    key("H", 0x48, 6.75, 2),
    key("J", 0x4A, 7.75, 2),
    key("K", 0x4B, 8.75, 2),
    key("L", 0x4C, 9.75, 2),
    key("Z", 0x5A, 2.25, 3),
    key("X", 0x58, 3.25, 3),
    key("C", 0x43, 4.25, 3),
    key("V", 0x56, 5.25, 3),
    key("B", 0x42, 6.25, 3),
    key("N", 0x4E, 7.25, 3),
    key("M", 0x4D, 8.25, 3),
    key("1", 0x31, 1.0, 0),
    key("2", 0x32, 2.0, 0),
    key("3", 0x33, 3.0, 0),
    key("4", 0x34, 4.0, 0),
    key("5", 0x35, 5.0, 0),
    key("6", 0x36, 6.0, 0),
    key("7", 0x37, 7.0, 0),
    key("8", 0x38, 8.0, 0),
    key("9", 0x39, 9.0, 0),
    key("0", 0x30, 10.0, 0),
    wide("Backtick", "`", 0xC0, 0, 0.0, 0, 1.0),
    wide("Tab", "Tab", 0x09, 0, 0.0, 1, 1.5),
    wide("Caps", "Caps", 0x14, 0, 0.0, 2, 1.75),
    wide("Shift", "Shift", 0x10, 0, 0.0, 3, 2.25),
    wide("Ctrl", "Ctrl", 0x11, 0, 0.0, 4, 1.5),
    wide("Alt", "Alt", 0x12, 0, 1.5, 4, 1.25),
    wide("Space", "Space", 0x20, 0, 2.75, 4, 3.5),
    wide("Enter", "Enter", 0x0D, 0, 11.75, 2, 1.75),
    wide("Escape", "Esc", 0x1B, 0, -1.25, 0, 1.25),
    wide("Slash", "/", 0xBF, 0, 11.25, 3, 1.0),
    wide("Up", "↑", 0x26, 1, 1.0, 3, 1.0),
    wide("Left", "←", 0x25, 1, 0.0, 4, 1.0),
    wide("Down", "↓", 0x28, 1, 1.0, 4, 1.0),
    wide("Right", "→", 0x27, 1, 2.0, 4, 1.0),
    wide("Left click", "L", 0x01, 2, 0.0, 3, 1.0),
    wide("Middle click", "M", 0x04, 2, 1.0, 3, 0.8),
    wide("Right click", "R", 0x02, 2, 1.8, 3, 1.0),
    wide("Mouse 4", "M4", 0x05, 2, 0.0, 4, 1.4),
    wide("Mouse 5", "M5", 0x06, 2, 1.4, 4, 1.4),
    wide("Minus", "-", 0xBD, 0, 11.0, 0, 1.0),
    wide("Equals", "=", 0xBB, 0, 12.0, 0, 1.0),
    wide("Comma", ",", 0xBC, 0, 9.25, 3, 1.0),
    wide("Period", ".", 0xBE, 0, 10.25, 3, 1.0),
];

pub fn mask(names: &[String]) -> u64 {
    KEYS.iter().enumerate().filter(|(_, k)| names.iter().any(|n| n == k.name)).fold(0, |m, (i, _)| m | 1 << i)
}

fn bit(name: &str) -> u64 {
    KEYS.iter().position(|k| k.name == name).map_or(0, |i| 1 << i)
}

#[derive(Default)]
struct Guard {
    typing: Option<Instant>,
    before: u64,
}

impl Guard {
    fn shown(&mut self, down: u64, rules: &Rules, now: Instant) -> u64 {
        let pressed = down & !self.before;
        self.before = down;
        match self.typing {
            None if pressed & rules.chat != 0 => self.typing = Some(now),
            Some(_) if pressed & rules.ends != 0 => self.typing = None,
            Some(_) if down != 0 => self.typing = Some(now),
            Some(last) if now.duration_since(last) >= rules.resume => self.typing = None,
            _ => {}
        }
        if self.typing.is_some() { 0 } else { down & rules.keys }
    }
}

#[derive(Clone, Copy, Default)]
struct Rules {
    keys: u64,
    chat: u64,
    ends: u64,
    resume: Duration,
    pad: bool,
}

impl Rules {
    fn of(s: &PressSettings) -> Rules {
        let chat = if s.keyboard { mask(&s.chat_keys) } else { 0 };
        Rules {
            keys: if s.keyboard && cfg!(windows) { mask(&s.keys) } else { 0 },
            chat,
            ends: if chat == 0 { 0 } else { bit("Enter") | bit("Escape") },
            resume: Duration::from_secs(u64::from(s.resume_secs.clamp(3, 120))),
            pad: s.controller,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Moment {
    at: f64,
    keys: u64,
    pad: u32,
}

#[derive(Default)]
struct Shared {
    rules: Mutex<Rules>,
    on: AtomicBool,
    keep: Mutex<(f64, Option<f64>)>,
    moments: Mutex<VecDeque<Moment>>,
}

#[derive(Clone)]
pub struct Presses {
    shared: Arc<Shared>,
    thread: std::thread::Thread,
}

#[cfg(windows)]
fn keys_down(wanted: u64) -> u64 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    KEYS.iter()
        .enumerate()
        .filter(|(i, k)| wanted >> i & 1 == 1 && unsafe { GetAsyncKeyState(i32::from(k.code)) } < 0)
        .fold(0, |m, (i, _)| m | 1 << i)
}

#[cfg(unix)]
fn keys_down(_: u64) -> u64 {
    0
}

impl Presses {
    pub fn start(game: Arc<AtomicU32>, pad: impl Fn() -> u32 + Send + 'static) -> Presses {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let handle = std::thread::Builder::new().name("presses".into()).spawn(move || watch(&s, &game, pad)).expect("spawn press watcher");
        Presses { shared, thread: handle.thread().clone() }
    }

    pub fn sync(&self, settings: &PressSettings, recording: bool, secs: u32, hold: Option<f64>) {
        let on = settings.enabled && recording;
        if on {
            if let Ok(mut r) = self.shared.rules.lock() {
                *r = Rules::of(settings);
            }
            if let Ok(mut k) = self.shared.keep.lock() {
                *k = (f64::from(secs), hold);
            }
        }
        if self.shared.on.swap(on, Ordering::Relaxed) != on {
            self.thread.unpark();
        }
    }

    pub fn between(&self, from: f64, to: f64, shown: u64) -> Option<PressLog> {
        PressLog::cut(self.shared.moments.lock().ok()?.iter(), from, to, shown)
    }
}

fn note(s: &Shared, last: &mut Moment, now: Moment) {
    if (now.keys, now.pad) != (last.keys, last.pad) {
        *last = now;
        if let Ok(mut m) = s.moments.lock() {
            m.push_back(now);
        }
    }
}

fn watch(s: &Shared, game: &AtomicU32, pad_held: impl Fn() -> u32) {
    let mut guard = Guard::default();
    let mut last = Moment { at: 0.0, keys: 0, pad: 0 };
    let mut tidied = Instant::now();
    loop {
        if !s.on.load(Ordering::Relaxed) {
            guard = Guard::default();
            note(s, &mut last, Moment { at: crate::webcam::now(), keys: 0, pad: 0 });
            std::thread::park();
            continue;
        }
        let rules = s.rules.lock().map_or_default(|r| *r);
        let playing = crate::game::in_front(game.load(Ordering::Relaxed));
        let now = crate::webcam::now();
        let down = if playing { keys_down(rules.keys | rules.chat | rules.ends) } else { 0 };
        let keys = guard.shown(down, &rules, Instant::now());
        let pad = if playing && rules.pad { pad_held() } else { 0 };
        note(s, &mut last, Moment { at: now, keys, pad });
        if tidied.elapsed() > Duration::from_secs(10) {
            tidied = Instant::now();
            let (secs, hold) = s.keep.lock().map_or_default(|k| *k);
            let cutoff = hold.map_or(now - secs - 30.0, |h| (h - 10.0).min(now - secs - 30.0));
            if let Ok(mut m) = s.moments.lock() {
                while m.len() > 1 && m[1].at < cutoff {
                    m.pop_front();
                }
            }
        }
        std::thread::park_timeout(Duration::from_millis(if playing { 8 } else { 250 }));
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PressLog {
    pub shown: u64,
    pub moments: Vec<(u32, u64, u32)>,
}

pub fn sidecar(clip: &Path) -> PathBuf {
    clip.with_extension("buttons")
}

impl PressLog {
    fn cut<'a>(moments: impl Iterator<Item = &'a Moment>, from: f64, to: f64, shown: u64) -> Option<PressLog> {
        let mut out: Vec<(u32, u64, u32)> = Vec::new();
        for m in moments.take_while(|m| m.at < to) {
            let at = ((m.at - from).max(0.0) * 1000.0) as u32;
            if out.last().is_some_and(|l| l.0 == at) {
                out.pop();
            }
            out.push((at, m.keys, m.pad));
        }
        out.iter().any(|m| m.1 != 0 || m.2 != 0).then_some(PressLog { shown, moments: out })
    }

    pub fn read(clip: &Path) -> Option<PressLog> {
        let file = sidecar(clip);
        if std::fs::metadata(&file).ok()?.len() > 64 << 20 {
            return None;
        }
        serde_json::from_slice::<PressLog>(&std::fs::read(file).ok()?).ok().filter(|l| !l.moments.is_empty())
    }

    pub fn write(&self, clip: &Path) -> std::io::Result<()> {
        std::fs::write(sidecar(clip), serde_json::to_vec(self)?)
    }

    pub fn at(&self, t: f64) -> (u64, u32) {
        let ms = (t.max(0.0) * 1000.0) as u32;
        let i = self.moments.partition_point(|m| m.0 <= ms);
        i.checked_sub(1).map_or((0, 0), |i| (self.moments[i].1, self.moments[i].2))
    }

    pub fn board(&self) -> Board {
        let (keys, pad) = self.moments.iter().fold((0, 0), |(k, p), m| (k | m.1, p | m.2));
        Board::new(if keys == 0 { 0 } else { self.shown | keys }, pad != 0)
    }
}

const PAD_W: f32 = 6.6;
const PAD_H: f32 = 3.8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    keys: Vec<(usize, Rect)>,
    pad: Option<Pos2>,
    size: Vec2,
}

impl Board {
    pub fn new(shown: u64, pad: bool) -> Board {
        let on = |i: usize| shown >> i & 1 == 1;
        let mut rows: Vec<u8> = KEYS.iter().enumerate().filter(|(i, _)| on(*i)).map(|(_, k)| k.row).collect();
        rows.sort_unstable();
        rows.dedup();
        let tall = (rows.len() as f32).max(if pad { PAD_H } else { 0.0 });
        let drop = tall - rows.len() as f32;
        let mut keys = Vec::new();
        let mut right = 0.0;
        for block in 0..3 {
            let mine: Vec<(usize, &Key)> = KEYS.iter().enumerate().filter(|(i, k)| on(*i) && k.block == block).collect();
            let Some(left) = mine.iter().map(|(_, k)| k.x).min_by(f32::total_cmp) else { continue };
            let start = if right > 0.0 { right + 0.4 } else { 0.0 };
            for (i, k) in mine {
                let row = rows.iter().position(|r| *r == k.row).unwrap_or(0) as f32;
                let r = Rect::from_min_size(Pos2::new(start + k.x - left, drop + row), Vec2::new(k.w, 1.0));
                right = f32::max(right, r.right());
                keys.push((i, r));
            }
        }
        let pad = pad.then(|| Pos2::new(if right > 0.0 { right + 0.6 } else { 0.0 }, tall - PAD_H));
        let wide = pad.map_or(right, |p| p.x + PAD_W);
        Board { keys, pad, size: Vec2::new(wide.max(1.0), tall.max(1.0)) }
    }

    pub fn key_at(&self, r: Rect, p: Pos2) -> Option<&'static str> {
        let spot = ((p - r.min) * self.size.x / r.width()).to_pos2();
        self.keys.iter().find(|(_, cell)| cell.contains(spot)).map(|(i, _)| KEYS[*i].name)
    }

    pub fn aspect(&self) -> f32 {
        self.size.x / self.size.y
    }

    pub fn place(&self, look: &PressLook, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let height = h * look.size.clamp(0.05, 0.6);
        let (wide, high) = if height * self.aspect() > w { (w, w / self.aspect()) } else { (height * self.aspect(), height) };
        ((w - wide) * look.x.clamp(0.0, 1.0), (h - high) * look.y.clamp(0.0, 1.0), wide, high)
    }

    pub fn paint(&self, p: &egui::Painter, r: Rect, look: &PressLook, held: (u64, u32)) {
        let u = r.width() / self.size.x;
        let at = |q: Rect| Rect::from_min_max(r.min + q.min.to_vec2() * u, r.min + q.max.to_vec2() * u).shrink(u * 0.05);
        let fade = |c: [u8; 3], a: f32| Color32::from_rgb(c[0], c[1], c[2]).gamma_multiply(a * look.opacity.clamp(0.1, 1.0));
        let colors = |on: bool| {
            if on { (fade(look.pressed, 1.0), fade(look.pressed_text, 1.0)) } else { (fade(look.key, 0.72), fade(look.text, 0.9)) }
        };
        let round = CornerRadius::same((u * 0.16).clamp(1.0, 40.0) as u8);
        let edge = Stroke::new((u * 0.03).max(1.0), fade(look.text, 0.25));
        let text = |c: Pos2, s: &str, size: f32, col: Color32| {
            p.text(c, Align2::CENTER_CENTER, s, crate::theme::font_bold(size.max(1.0)), col);
        };
        for (i, cell) in &self.keys {
            let (fill, ink) = colors(held.0 >> i & 1 == 1);
            let q = at(*cell);
            p.rect(q, round, fill, edge, egui::StrokeKind::Inside);
            let label = KEYS[*i].label;
            text(q.center(), label, u * if label.chars().count() > 2 { 0.27 } else { 0.42 }, ink);
        }
        let Some(origin) = self.pad else { return };
        let on = |b: Button| held.1 & crate::controller::mask(&[b]) != 0;
        let spot = |x: f32, y: f32| r.min + (origin.to_vec2() + Vec2::new(x, y)) * u;
        let bar = |x: f32, y: f32, w: f32, h: f32, b: Button, label: &str| {
            let (fill, ink) = colors(on(b));
            let q = Rect::from_min_size(spot(x, y), Vec2::new(w, h) * u);
            p.rect(q, round, fill, edge, egui::StrokeKind::Inside);
            text(q.center(), label, u * 0.3, ink);
        };
        let names = if look.playstation { ["L2", "R2", "L1", "R1", "L3", "R3"] } else { ["LT", "RT", "LB", "RB", "LS", "RS"] };
        bar(0.0, 0.0, 1.6, 0.6, Button::LT, names[0]);
        bar(5.0, 0.0, 1.6, 0.6, Button::RT, names[1]);
        bar(0.0, 0.7, 1.6, 0.5, Button::LB, names[2]);
        bar(5.0, 0.7, 1.6, 0.5, Button::RB, names[3]);
        bar(2.4, 1.3, 0.8, 0.4, Button::Back, "");
        bar(3.4, 1.3, 0.8, 0.4, Button::Start, "");
        for (x, y, b) in [(0.65, 1.45, Button::Up), (0.65, 2.85, Button::Down), (-0.05, 2.15, Button::Left), (1.35, 2.15, Button::Right)] {
            bar(x, y, 0.7, 0.7, b, "");
        }
        for (x, b, name) in [(2.55, Button::LS, names[4]), (4.05, Button::RS, names[5])] {
            let (fill, ink) = colors(on(b));
            p.circle(spot(x, 3.1), u * 0.55, fill, edge);
            text(spot(x, 3.1), name, u * 0.3, ink);
        }
        for (x, y, b, name) in
            [(5.6, 3.3, Button::A, "A"), (6.2, 2.5, Button::B, "B"), (5.0, 2.5, Button::X, "X"), (5.6, 1.75, Button::Y, "Y")]
        {
            let (fill, ink) = colors(on(b));
            let (c, s) = (spot(x, y), u * 0.17);
            p.circle(c, u * 0.38, fill, edge);
            let line = Stroke::new((u * 0.06).max(1.0), ink);
            match b {
                _ if !look.playstation => text(c, name, u * 0.38, ink),
                Button::A => {
                    p.line_segment([c - Vec2::splat(s), c + Vec2::splat(s)], line);
                    p.line_segment([c + Vec2::new(s, -s), c + Vec2::new(-s, s)], line);
                }
                Button::B => {
                    p.circle_stroke(c, s * 1.1, line);
                }
                Button::X if cfg!(windows) => {
                    p.rect_stroke(Rect::from_center_size(c, Vec2::splat(s * 2.0)), 0, line, egui::StrokeKind::Middle);
                }
                Button::Y if cfg!(unix) => {
                    p.rect_stroke(Rect::from_center_size(c, Vec2::splat(s * 2.0)), 0, line, egui::StrokeKind::Middle);
                }
                _ => {
                    let tip = [c + Vec2::new(0.0, -s * 1.15), c + Vec2::new(s * 1.1, s * 0.85), c + Vec2::new(-s * 1.1, s * 0.85)];
                    p.add(egui::Shape::closed_line(tip.to_vec(), line));
                }
            }
        }
    }
}

const REEL_BYTES: usize = 128 << 20;

pub struct Reel<'a> {
    log: &'a PressLog,
    look: &'a PressLook,
    board: Board,
    canvas: Canvas,
    done: HashMap<(u64, u32), Vec<u8>>,
    most: usize,
}

impl<'a> Reel<'a> {
    pub fn new(log: &'a PressLog, look: &'a PressLook, w: u32, h: u32) -> Reel<'a> {
        let most = (REEL_BYTES / (w as usize * h as usize * 4).max(1)).clamp(8, 400);
        Reel { log, look, board: log.board(), canvas: Canvas::new(Vec2::new(w as f32, h as f32), 1.0), done: HashMap::new(), most }
    }

    pub fn frame(&mut self, t: f64) -> &[u8] {
        let held = self.log.at(t);
        if self.done.len() >= self.most && !self.done.contains_key(&held) {
            self.done.clear();
        }
        let (canvas, board, look) = (&mut self.canvas, &self.board, self.look);
        self.done.entry(held).or_insert_with(|| {
            let drawn = canvas.draw(|p, area| board.paint(p, area, look, held));
            let solid = |v: u8, a: u8| if a == 0 { 0 } else { (u32::from(v) * 255 / u32::from(a)).min(255) as u8 };
            drawn.into_iter().flat_map(|[r, g, b, a]| [solid(r, a), solid(g, a), solid(b, a), a]).collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn typing_in_chat_is_never_shown() {
        let rules = Rules {
            keys: mask(&names(&["W", "A", "S", "D", "Enter"])),
            chat: mask(&names(&["T", "Enter"])),
            ends: bit("Enter") | bit("Escape"),
            resume: Duration::from_secs(10),
            pad: false,
        };
        let start = Instant::now();
        let mut g = Guard::default();
        let mut step = |keys: &[&str], secs: f64| g.shown(mask(&names(keys)), &rules, start + Duration::from_secs_f64(secs));
        assert_eq!(step(&["W"], 0.0), bit("W"));
        assert_eq!(step(&["W", "T"], 1.0), 0, "opening chat hides even keys still held");
        for (i, k) in ["W", "A", "S", "S", "W"].iter().enumerate() {
            assert_eq!(step(&[k], 2.0 + i as f64), 0, "a password typed in chat stays private");
        }
        assert_eq!(step(&[], 7.0), 0);
        assert_eq!(step(&["D"], 15.9), 0, "still typing after a pause");
        assert_eq!(step(&[], 16.0), 0);
        step(&["Enter"], 17.0);
        assert_eq!(step(&["D"], 17.5), bit("D"), "sent, so playing again");
        step(&[], 18.0);
        assert_eq!(step(&["Enter"], 19.0), 0);
        assert_eq!(step(&["A"], 19.2), 0);
        assert_eq!(step(&[], 19.4), 0);
        assert_eq!(step(&[], 30.0), 0);
        assert_eq!(step(&["A"], 30.1), bit("A"), "comes back after a while without typing");
    }

    #[test]
    fn only_picked_keys_are_read() {
        let mut s = PressSettings { keys: names(&["W", "Nonsense"]), chat_keys: names(&["T"]), ..Default::default() };
        let r = Rules::of(&s);
        if cfg!(windows) {
            assert_eq!(r.keys, bit("W"));
        }
        assert_eq!(r.chat, bit("T"));
        s.keyboard = false;
        let r = Rules::of(&s);
        assert_eq!((r.keys, r.chat, r.ends), (0, 0, 0), "nothing on the keyboard is read");
        assert!(!PressSettings::default().enabled, "off until it's turned on");
    }

    #[test]
    fn a_clip_gets_its_own_moments() {
        let m = |at: f64, keys: u64| Moment { at, keys, pad: 0 };
        let all = [m(90.0, 1), m(99.0, 3), m(101.5, 0), m(104.0, 2), m(120.0, 1)];
        let log = PressLog::cut(all.iter(), 100.0, 110.0, 7).unwrap();
        assert_eq!(log.moments, [(0, 3, 0), (1500, 0, 0), (4000, 2, 0)], "keys held as it starts count");
        assert_eq!(log.at(0.7).0, 3);
        assert_eq!(log.at(2.0).0, 0);
        assert_eq!(log.at(9.0).0, 2);
        assert!(PressLog::cut([m(10.0, 0)].iter(), 0.0, 20.0, 7).is_none(), "nothing pressed, nothing saved");
        let dir = std::env::temp_dir().join(format!("mimiclip-presses-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("a.mp4");
        log.write(&clip).unwrap();
        assert_eq!(PressLog::read(&clip).unwrap(), log);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_key_held_while_recording_stops_isnt_stuck_in_the_next_clip() {
        let (s, m) = (Shared::default(), |at: f64, keys: u64| Moment { at, keys, pad: 0 });
        let mut last = m(0.0, 0);
        for now in [m(1.0, 0), m(5.0, 1), m(5.1, 1), m(9.0, 0), m(60.0, 2)] {
            note(&s, &mut last, now);
        }
        let all = s.moments.lock().unwrap();
        assert_eq!(all.len(), 3, "only changes are kept");
        let log = PressLog::cut(all.iter(), 50.0, 70.0, 7).unwrap();
        assert_eq!(log.moments, [(0, 0, 0), (10_000, 2, 0)]);
    }

    #[test]
    fn the_board_fits_what_was_used() {
        let every: Vec<u64> = (0..KEYS.len()).map(|i| 1 << i).collect();
        let all = Board::new(every.iter().sum(), true);
        assert_eq!(all.keys.len(), KEYS.len());
        for (n, (i, a)) in all.keys.iter().enumerate() {
            for (j, b) in &all.keys[n + 1..] {
                let both = a.shrink(0.01).intersect(b.shrink(0.01));
                assert!(!both.is_positive(), "{} is over {}", KEYS[*i].name, KEYS[*j].name);
            }
            assert!(a.right() <= all.size.x + 0.01 && a.bottom() <= all.size.y + 0.01 && a.top() >= -0.01);
        }
        let log = PressLog { shown: mask(&names(&["W", "A"])), moments: vec![(0, 0, 1)] };
        assert!(log.board().keys.is_empty(), "a controller player gets no keyboard");
        let look = PressLook { x: 1.0, y: 1.0, size: 0.6, ..Default::default() };
        let (x, y, w, h) = all.place(&look, 1080.0, 1920.0);
        assert!(x >= 0.0 && y >= 0.0 && x + w <= 1080.5 && y + h <= 1920.5);
    }

    #[test]
    fn pressed_keys_light_up_in_the_export_picture() {
        let log = PressLog { shown: mask(&names(&["W", "A", "S", "D"])), moments: vec![(0, 0, 0), (1000, bit("W"), 0)] };
        let look = PressLook { opacity: 1.0, pressed: [255, 0, 0], key: [0, 0, 255], ..Default::default() };
        let board = log.board();
        let (w, h) = ((160.0 * board.aspect()) as u32, 160);
        let mut reel = Reel::new(&log, &look, w, h);
        let u = w as f32 / board.size.x;
        let cell = board.keys.iter().find(|(i, _)| KEYS[*i].name == "W").unwrap().1;
        let at = |f: &[u8]| {
            let p = (cell.min + Vec2::new(0.2, 0.2)).to_vec2() * u;
            let i = (p.y as usize * w as usize + p.x as usize) * 4;
            [f[i], f[i + 1], f[i + 2], f[i + 3]]
        };
        let up = at(reel.frame(0.5));
        let down = at(reel.frame(1.5));
        assert!(up[2] > 200 && up[0] < 60 && up[3] > 150, "{up:?}");
        assert!(down[0] > 200 && down[2] < 60 && down[3] > 240, "{down:?}");
        assert_eq!(reel.frame(0.5)[3], 0, "around the keys it's see-through");
    }
}
