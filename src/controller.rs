//! Controller shortcuts: hold buttons together, like View + RB, to save a clip
//! or take a screenshot while playing. Windows reads Xbox controllers and
//! controllers that act like one (XInput). Linux reads every gamepad through
//! evdev. Off until the user turns it on.
use crate::config::ControllerSettings;
use crate::hotkeys::Command;
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Button {
    A,
    B,
    X,
    Y,
    LB,
    RB,
    LT,
    RT,
    Back,
    Start,
    LS,
    RS,
    Up,
    Down,
    Left,
    Right,
}

impl Button {
    /// In the order combos are written: View + RB, LB + RB + A.
    pub const ALL: [Button; 16] = [
        Button::Back,
        Button::Start,
        Button::LB,
        Button::RB,
        Button::LT,
        Button::RT,
        Button::A,
        Button::B,
        Button::X,
        Button::Y,
        Button::LS,
        Button::RS,
        Button::Up,
        Button::Down,
        Button::Left,
        Button::Right,
    ];

    fn bit(self) -> u32 {
        1 << self as u32
    }

    pub fn label(self, family: Family) -> &'static str {
        use Button::*;
        match (family, self) {
            (Family::PlayStation, A) => "Cross",
            (Family::PlayStation, B) => "Circle",
            // Linux drivers send the top button of a PlayStation controller
            // where Xbox controllers send X.
            (Family::PlayStation, X) => "Triangle",
            (Family::PlayStation, Y) => "Square",
            (Family::PlayStation, LB) => "L1",
            (Family::PlayStation, RB) => "R1",
            (Family::PlayStation, LT) => "L2",
            (Family::PlayStation, RT) => "R2",
            (Family::PlayStation, Back) => "Create",
            (Family::PlayStation, Start) => "Options",
            (Family::PlayStation, LS) => "L3",
            (Family::PlayStation, RS) => "R3",
            (_, A) => "A",
            (_, B) => "B",
            (_, X) => "X",
            (_, Y) => "Y",
            (_, LB) => "LB",
            (_, RB) => "RB",
            (_, LT) => "LT",
            (_, RT) => "RT",
            (_, Back) => "View",
            (_, Start) => "Menu",
            (_, LS) => "Left stick",
            (_, RS) => "Right stick",
            (_, Up) => "D-pad up",
            (_, Down) => "D-pad down",
            (_, Left) => "D-pad left",
            (_, Right) => "D-pad right",
        }
    }
}

pub fn mask(buttons: &[Button]) -> u32 {
    buttons.iter().fold(0, |m, b| m | b.bit())
}

pub fn buttons(mask: u32) -> Vec<Button> {
    Button::ALL.into_iter().filter(|b| mask & b.bit() != 0).collect()
}

pub fn combo_label(buttons: &[Button], family: Family) -> String {
    buttons.iter().map(|b| b.label(family)).collect::<Vec<_>>().join(" + ")
}

/// Which names to show for the buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Family {
    #[default]
    Xbox,
    // Windows only sees Xbox controllers.
    #[cfg_attr(windows, allow(dead_code))]
    PlayStation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Save,
    SaveShort,
    Mark,
    Screenshot,
    Toggle,
}

impl Action {
    pub const ALL: [Action; 5] = [Action::Save, Action::SaveShort, Action::Mark, Action::Screenshot, Action::Toggle];

    pub fn label(self) -> &'static str {
        match self {
            Action::Save => "Save a clip",
            Action::SaveShort => "Save a short clip",
            Action::Mark => "Mark this moment",
            Action::Screenshot => "Take a screenshot",
            Action::Toggle => "Start / stop the buffer",
        }
    }

    fn command(self) -> Command {
        match self {
            Action::Save => Command::Save,
            Action::SaveShort => Command::SaveShort,
            Action::Mark => Command::Mark,
            Action::Screenshot => Command::Screenshot,
            Action::Toggle => Command::Toggle,
        }
    }
}

impl ControllerSettings {
    pub fn combo(&self, a: Action) -> &Vec<Button> {
        match a {
            Action::Save => &self.save,
            Action::SaveShort => &self.save_short,
            Action::Mark => &self.mark,
            Action::Screenshot => &self.screenshot,
            Action::Toggle => &self.toggle,
        }
    }

    pub fn combo_mut(&mut self, a: Action) -> &mut Vec<Button> {
        match a {
            Action::Save => &mut self.save,
            Action::SaveShort => &mut self.save_short,
            Action::Mark => &mut self.mark,
            Action::Screenshot => &mut self.screenshot,
            Action::Toggle => &mut self.toggle,
        }
    }

    fn masks(&self) -> [u32; 5] {
        Action::ALL.map(|a| mask(self.combo(a)))
    }
}

/// Fires an action once its buttons have been held long enough, and again
/// only after they're let go.
#[derive(Default)]
struct Combos {
    since: [Option<Instant>; 5],
    fired: [bool; 5],
}

impl Combos {
    fn update(&mut self, held: u32, now: Instant, combos: [u32; 5], hold: Duration) -> Vec<Action> {
        let down = combos.map(|m| m != 0 && held & m == m);
        let mut out = vec![];
        for i in 0..5 {
            // A longer combo that's held wins over one inside it, so View + RB
            // doesn't also fire for View + RB + LB.
            let beaten = (0..5).any(|j| down[j] && combos[j] != combos[i] && combos[j] & combos[i] == combos[i]);
            if !down[i] || beaten {
                (self.since[i], self.fired[i]) = (None, false);
                continue;
            }
            let since = *self.since[i].get_or_insert(now);
            if !self.fired[i] && now.duration_since(since) >= hold {
                self.fired[i] = true;
                out.push(Action::ALL[i]);
            }
        }
        out
    }

    /// When the next held combo will have been held long enough.
    fn due(&self, hold: Duration) -> Option<Instant> {
        self.since.iter().zip(self.fired).filter(|(_, fired)| !fired).filter_map(|(s, _)| s.map(|s| s + hold)).min()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pad {
    pub name: String,
    pub family: Family,
    /// Linux: the system lets MimiClip read it.
    pub readable: bool,
}

struct Shared {
    settings: Mutex<ControllerSettings>,
    /// Buttons held right now, on any controller.
    held: AtomicU32,
    pads: Mutex<Vec<Pad>>,
    /// The settings page is waiting for the buttons of a new combo, so
    /// combos don't fire.
    capturing: AtomicBool,
    /// Every button held since capturing started.
    captured: AtomicU32,
}

pub struct Controller {
    shared: Arc<Shared>,
    thread: std::thread::Thread,
}

impl Controller {
    pub fn start(settings: &ControllerSettings, tx: Sender<Command>, ctx: Context) -> Self {
        let shared = Arc::new(Shared {
            settings: Mutex::new(settings.clone()),
            held: AtomicU32::new(0),
            pads: Mutex::default(),
            capturing: AtomicBool::new(false),
            captured: AtomicU32::new(0),
        });
        let s = shared.clone();
        let handle =
            std::thread::Builder::new().name("controller".into()).spawn(move || run(&s, &tx, &ctx)).expect("spawn controller thread");
        Controller { shared, thread: handle.thread().clone() }
    }

    pub fn set(&self, settings: &ControllerSettings) {
        if let Ok(mut s) = self.shared.settings.lock() {
            *s = settings.clone();
        }
        self.thread.unpark();
    }

    pub fn held(&self) -> u32 {
        self.shared.held.load(Ordering::Relaxed)
    }

    pub fn pads(&self) -> Vec<Pad> {
        self.shared.pads.lock().map(|p| p.clone()).unwrap_or_default()
    }

    /// Starts or stops waiting for the buttons of a new combo.
    pub fn capture(&self, on: bool) {
        self.shared.captured.store(0, Ordering::Relaxed);
        self.shared.capturing.store(on, Ordering::Relaxed);
    }

    /// Every button held since `capture(true)`.
    pub fn captured(&self) -> u32 {
        self.shared.captured.load(Ordering::Relaxed)
    }
}

fn run(s: &Shared, tx: &Sender<Command>, ctx: &Context) {
    let mut pads = backend::Pads::default();
    let mut combos = Combos::default();
    let mut rumble_until: Option<Instant> = None;
    loop {
        let settings = s.settings.lock().map(|g| g.clone()).unwrap_or_default();
        if !settings.enabled {
            if rumble_until.take().is_some() {
                pads.rumble(false);
            }
            pads = backend::Pads::default();
            combos = Combos::default();
            s.held.store(0, Ordering::Relaxed);
            if let Ok(mut p) = s.pads.lock() {
                p.clear();
            }
            std::thread::park();
            continue;
        }
        let now = Instant::now();
        let held = pads.poll(now);
        let seen = pads.list();
        if let Ok(mut p) = s.pads.lock()
            && *p != seen
        {
            for pad in seen.iter().filter(|pad| !p.contains(pad)) {
                crate::diagnostics::info(
                    "Controller",
                    format!("Found {}{}", pad.name, if pad.readable { "" } else { ", but can't read it" }),
                );
            }
            *p = seen;
            ctx.request_repaint();
        }
        if s.held.swap(held, Ordering::Relaxed) != held && s.capturing.load(Ordering::Relaxed) {
            ctx.request_repaint();
        }
        let hold = Duration::from_millis(u64::from(settings.hold_ms));
        if s.capturing.load(Ordering::Relaxed) {
            s.captured.fetch_or(held, Ordering::Relaxed);
            combos = Combos::default();
        } else {
            for a in combos.update(held, now, settings.masks(), hold) {
                crate::diagnostics::info("Controller", format!("{} ({})", a.label(), combo_label(settings.combo(a), Family::Xbox)));
                if tx.send(a.command()).is_err() {
                    return;
                }
                ctx.request_repaint();
                if settings.rumble && a != Action::Toggle {
                    pads.rumble(true);
                    rumble_until = Some(now + Duration::from_millis(140));
                }
            }
        }
        if rumble_until.is_some_and(|t| now >= t) {
            pads.rumble(false);
            rumble_until = None;
        }
        pads.wait(combos.due(hold).into_iter().chain(rumble_until).min());
    }
}

#[cfg(windows)]
mod backend {
    use super::*;
    use windows_sys::Win32::UI::Input::XboxController::*;

    const SLOTS: usize = XUSER_MAX_COUNT as usize;
    const BUTTONS: [(u16, Button); 14] = [
        (XINPUT_GAMEPAD_A, Button::A),
        (XINPUT_GAMEPAD_B, Button::B),
        (XINPUT_GAMEPAD_X, Button::X),
        (XINPUT_GAMEPAD_Y, Button::Y),
        (XINPUT_GAMEPAD_LEFT_SHOULDER, Button::LB),
        (XINPUT_GAMEPAD_RIGHT_SHOULDER, Button::RB),
        (XINPUT_GAMEPAD_BACK, Button::Back),
        (XINPUT_GAMEPAD_START, Button::Start),
        (XINPUT_GAMEPAD_LEFT_THUMB, Button::LS),
        (XINPUT_GAMEPAD_RIGHT_THUMB, Button::RS),
        (XINPUT_GAMEPAD_DPAD_UP, Button::Up),
        (XINPUT_GAMEPAD_DPAD_DOWN, Button::Down),
        (XINPUT_GAMEPAD_DPAD_LEFT, Button::Left),
        (XINPUT_GAMEPAD_DPAD_RIGHT, Button::Right),
    ];

    /// The four XInput slots. Asking an empty slot is slow, so those are
    /// checked every couple of seconds.
    #[derive(Default)]
    pub struct Pads {
        connected: [bool; SLOTS],
        checked: [Option<Instant>; SLOTS],
        held: [u32; SLOTS],
    }

    pub(super) fn held_from(pad: &XINPUT_GAMEPAD) -> u32 {
        let mut held = BUTTONS.iter().filter(|(flag, _)| pad.wButtons & flag != 0).fold(0, |m, (_, b)| m | b.bit());
        if pad.bLeftTrigger > 127 {
            held |= Button::LT.bit();
        }
        if pad.bRightTrigger > 127 {
            held |= Button::RT.bit();
        }
        held
    }

    impl Pads {
        pub fn poll(&mut self, now: Instant) -> u32 {
            for i in 0..SLOTS {
                if !self.connected[i] && self.checked[i].is_some_and(|t| now.duration_since(t) < Duration::from_secs(2)) {
                    continue;
                }
                self.checked[i] = Some(now);
                let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
                self.connected[i] = unsafe { XInputGetState(i as u32, &mut state) } == 0;
                self.held[i] = if self.connected[i] { held_from(&state.Gamepad) } else { 0 };
            }
            self.held.iter().fold(0, |m, h| m | h)
        }

        pub fn list(&self) -> Vec<Pad> {
            (0..SLOTS)
                .filter(|i| self.connected[*i])
                .map(|i| Pad { name: format!("Controller {}", i + 1), family: Family::Xbox, readable: true })
                .collect()
        }

        pub fn rumble(&self, on: bool) {
            let speed = if on { 26000 } else { 0 };
            for i in (0..SLOTS).filter(|i| self.connected[*i]) {
                let v = XINPUT_VIBRATION { wLeftMotorSpeed: speed, wRightMotorSpeed: speed };
                unsafe { XInputSetState(i as u32, &v) };
            }
        }

        pub fn wait(&self, until: Option<Instant>) {
            let idle = if self.connected.contains(&true) { Duration::from_millis(16) } else { Duration::from_millis(500) };
            let left = until.map_or(idle, |t| t.saturating_duration_since(Instant::now()).min(idle));
            std::thread::park_timeout(left.max(Duration::from_millis(1)));
        }
    }
}

#[cfg(unix)]
mod backend {
    use super::*;
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    const EV_SYN: u16 = 0;
    const EV_KEY: u16 = 1;
    const EV_ABS: u16 = 3;
    const SYN_DROPPED: u16 = 3;
    const BTN_SOUTH: usize = 0x130;
    const BTN_TL2: u16 = 0x138;
    const ABS_Z: u16 = 0x02;
    const ABS_RX: usize = 0x03;
    const ABS_RZ: u16 = 0x05;
    const ABS_HAT0X: u16 = 0x10;
    const ABS_HAT0Y: u16 = 0x11;

    fn key(code: u16) -> Option<Button> {
        Some(match code {
            0x130 => Button::A,
            0x131 => Button::B,
            0x133 => Button::X,
            0x134 => Button::Y,
            0x136 => Button::LB,
            0x137 => Button::RB,
            0x138 => Button::LT,
            0x139 => Button::RT,
            0x13a => Button::Back,
            0x13b => Button::Start,
            0x13d => Button::LS,
            0x13e => Button::RS,
            0x220 => Button::Up,
            0x221 => Button::Down,
            0x222 => Button::Left,
            0x223 => Button::Right,
            _ => return None,
        })
    }

    /// A gamepad listed in /proc/bus/input/devices.
    #[derive(Debug, PartialEq)]
    pub(super) struct Found {
        pub name: String,
        pub event: String,
        /// Its triggers are analog axes rather than buttons.
        pub analog_triggers: bool,
    }

    /// Whether a bitmap from /proc/bus/input/devices has `bit` set. The
    /// kernel prints it as hex words, the highest first.
    pub(super) fn has_bit(bitmap: &str, bit: usize) -> bool {
        let words: Vec<&str> = bitmap.split_whitespace().collect();
        let width = usize::BITS as usize;
        let i = bit / width;
        i < words.len() && u64::from_str_radix(words[words.len() - 1 - i], 16).is_ok_and(|w| (w >> (bit % width)) & 1 == 1)
    }

    pub(super) fn gamepads(devices: &str) -> Vec<Found> {
        let mut out = vec![];
        for block in devices.split("\n\n") {
            let (mut name, mut event, mut keys, mut abs) = ("", None, "", "");
            for line in block.lines() {
                if let Some(n) = line.strip_prefix("N: Name=") {
                    name = n.trim().trim_matches('"');
                } else if let Some(h) = line.strip_prefix("H: Handlers=") {
                    event = h.split_whitespace().find(|w| w.starts_with("event"));
                } else if let Some(k) = line.strip_prefix("B: KEY=") {
                    keys = k;
                } else if let Some(a) = line.strip_prefix("B: ABS=") {
                    abs = a;
                }
            }
            if let Some(event) = event
                && has_bit(keys, BTN_SOUTH)
            {
                let digital = has_bit(keys, BTN_TL2 as usize);
                // Without trigger buttons, Z and RZ are the triggers when the
                // right stick has its own axes.
                let analog_triggers = !digital && has_bit(abs, ABS_RX) && has_bit(abs, ABS_Z as usize);
                out.push(Found { name: name.to_string(), event: event.to_string(), analog_triggers });
            }
        }
        out
    }

    fn family(name: &str) -> Family {
        let n = name.to_lowercase();
        if ["sony", "dualsense", "dualshock", "playstation", "ps4", "ps5"].iter().any(|w| n.contains(w)) || n == "wireless controller" {
            Family::PlayStation
        } else {
            Family::Xbox
        }
    }

    /// The middle of an axis: past it, an analog trigger counts as pressed.
    fn trigger_point(file: &File, axis: u16) -> i32 {
        // EVIOCGABS(axis): _IOR('E', 0x40 + axis, struct input_absinfo).
        let request = 0x8018_4540u64 + u64::from(axis);
        let mut info = [0i32; 6];
        let ok = unsafe { libc::ioctl(file.as_raw_fd(), request as _, info.as_mut_ptr()) } >= 0;
        if ok && info[2] > info[1] { info[1] + (info[2] - info[1]) / 2 } else { 127 }
    }

    struct Dev {
        event: String,
        name: String,
        file: Option<File>,
        held: u32,
        /// Where each analog trigger counts as pressed.
        triggers: Option<(i32, i32)>,
    }

    impl Dev {
        fn set(&mut self, b: Button, down: bool) {
            if down {
                self.held |= b.bit();
            } else {
                self.held &= !b.bit();
            }
        }

        fn apply(&mut self, kind: u16, code: u16, value: i32) {
            match kind {
                EV_SYN if code == SYN_DROPPED => self.held = 0,
                EV_KEY => {
                    if let Some(b) = key(code)
                        && !(self.triggers.is_some() && matches!(b, Button::LT | Button::RT))
                    {
                        self.set(b, value != 0);
                    }
                }
                EV_ABS => match code {
                    ABS_HAT0X => {
                        self.set(Button::Left, value < 0);
                        self.set(Button::Right, value > 0);
                    }
                    ABS_HAT0Y => {
                        self.set(Button::Up, value < 0);
                        self.set(Button::Down, value > 0);
                    }
                    ABS_Z => {
                        if let Some((lt, _)) = self.triggers {
                            self.set(Button::LT, value > lt);
                        }
                    }
                    ABS_RZ => {
                        if let Some((_, rt)) = self.triggers {
                            self.set(Button::RT, value > rt);
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        /// Reads what's waiting. False once the controller is gone.
        fn read(&mut self) -> bool {
            const EV: usize = size_of::<libc::input_event>();
            let mut buf = [0u8; EV * 64];
            loop {
                // The file is only borrowed for the read, so the events can update the buttons.
                let Some(file) = &mut self.file else { return true };
                let n = match file.read(&mut buf) {
                    Ok(0) => return false,
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return true,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => return false,
                };
                for c in buf[..n].as_chunks::<EV>().0 {
                    // SAFETY: the chunk holds exactly one input_event, which is plain data.
                    let e: libc::input_event = unsafe { std::ptr::read_unaligned(c.as_ptr().cast()) };
                    self.apply(e.type_, e.code, e.value);
                }
            }
        }
    }

    #[derive(Default)]
    pub struct Pads {
        devs: Vec<Dev>,
        scanned: Option<Instant>,
    }

    impl Pads {
        fn scan(&mut self) {
            let list = gamepads(&std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default());
            self.devs.retain(|d| list.iter().any(|f| f.event == d.event));
            for f in list {
                if self.devs.iter().any(|d| d.event == f.event) {
                    continue;
                }
                let file = std::fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                    .open(format!("/dev/input/{}", f.event))
                    .ok();
                let triggers =
                    file.as_ref().filter(|_| f.analog_triggers).map(|file| (trigger_point(file, ABS_Z), trigger_point(file, ABS_RZ)));
                self.devs.push(Dev { event: f.event, name: f.name, file, held: 0, triggers });
            }
        }

        pub fn poll(&mut self, now: Instant) -> u32 {
            if self.scanned.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(2)) {
                self.scanned = Some(now);
                self.scan();
            }
            self.devs.retain_mut(Dev::read);
            self.devs.iter().fold(0, |m, d| m | d.held)
        }

        pub fn list(&self) -> Vec<Pad> {
            self.devs.iter().map(|d| Pad { name: d.name.clone(), family: family(&d.name), readable: d.file.is_some() }).collect()
        }

        /// Rumble isn't supported on Linux yet.
        pub fn rumble(&self, _on: bool) {}

        pub fn wait(&self, until: Option<Instant>) {
            let idle = Duration::from_secs(1);
            let left = until.map_or(idle, |t| t.saturating_duration_since(Instant::now()).min(idle)).max(Duration::from_millis(1));
            let mut fds: Vec<libc::pollfd> = self
                .devs
                .iter()
                .filter_map(|d| d.file.as_ref())
                .map(|f| libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 })
                .collect();
            if fds.is_empty() {
                std::thread::park_timeout(left);
            } else {
                unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, left.as_millis() as i32) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOLD: Duration = Duration::from_millis(300);

    #[test]
    fn a_combo_fires_once_after_the_hold() {
        let s = ControllerSettings { save: vec![Button::Back, Button::RB], ..Default::default() };
        let mut c = Combos::default();
        let t = Instant::now();
        let both = mask(&[Button::Back, Button::RB]);
        assert!(c.update(Button::Back.bit(), t, s.masks(), HOLD).is_empty());
        assert!(c.update(both, t, s.masks(), HOLD).is_empty());
        assert_eq!(c.due(HOLD), Some(t + HOLD));
        assert_eq!(c.update(both, t + HOLD, s.masks(), HOLD), vec![Action::Save]);
        // Still held: nothing more until the buttons are let go.
        assert!(c.update(both, t + HOLD * 3, s.masks(), HOLD).is_empty());
        assert_eq!(c.due(HOLD), None);
        assert!(c.update(0, t + HOLD * 4, s.masks(), HOLD).is_empty());
        assert!(c.update(both, t + HOLD * 5, s.masks(), HOLD).is_empty());
        assert_eq!(c.update(both, t + HOLD * 6, s.masks(), HOLD), vec![Action::Save]);
    }

    #[test]
    fn letting_go_early_cancels() {
        let s = ControllerSettings { save: vec![Button::Back, Button::RB], ..Default::default() };
        let mut c = Combos::default();
        let t = Instant::now();
        let both = mask(&s.save);
        assert!(c.update(both, t, s.masks(), HOLD).is_empty());
        assert!(c.update(Button::RB.bit(), t + HOLD / 2, s.masks(), HOLD).is_empty());
        assert!(c.update(both, t + HOLD, s.masks(), HOLD).is_empty());
        assert_eq!(c.update(both, t + HOLD * 2, s.masks(), HOLD), vec![Action::Save]);
    }

    #[test]
    fn the_longer_combo_wins() {
        let s = ControllerSettings {
            save: vec![Button::Back, Button::RB],
            save_short: vec![Button::Back, Button::RB, Button::LB],
            ..Default::default()
        };
        let mut c = Combos::default();
        let t = Instant::now();
        assert!(c.update(mask(&s.save_short), t, s.masks(), Duration::ZERO) == vec![Action::SaveShort]);
    }

    #[test]
    fn no_hold_fires_right_away_and_unset_combos_never_fire() {
        let s = ControllerSettings { save: vec![Button::A], ..Default::default() };
        let mut c = Combos::default();
        assert_eq!(c.update(u32::MAX, Instant::now(), s.masks(), Duration::ZERO), vec![Action::Save]);
    }

    #[test]
    fn labels_follow_the_controller() {
        let combo = [Button::Back, Button::RB];
        assert_eq!(combo_label(&combo, Family::Xbox), "View + RB");
        assert_eq!(combo_label(&combo, Family::PlayStation), "Create + R1");
        assert_eq!(buttons(mask(&combo)), combo);
    }

    #[test]
    fn settings_read_back() {
        let s = ControllerSettings { enabled: true, save: vec![Button::Back, Button::RB], ..Default::default() };
        let text = toml::to_string(&s).unwrap();
        assert!(text.contains(r#"save = ["Back", "RB"]"#), "{text}");
        assert_eq!(toml::from_str::<ControllerSettings>(&text).unwrap(), s);
    }

    #[cfg(windows)]
    #[test]
    fn reads_xinput_buttons_and_triggers() {
        use windows_sys::Win32::UI::Input::XboxController::*;
        let pad = XINPUT_GAMEPAD {
            wButtons: XINPUT_GAMEPAD_BACK | XINPUT_GAMEPAD_RIGHT_SHOULDER,
            bLeftTrigger: 20,
            bRightTrigger: 255,
            sThumbLX: 0,
            sThumbLY: 0,
            sThumbRX: 0,
            sThumbRY: 0,
        };
        assert_eq!(backend::held_from(&pad), mask(&[Button::Back, Button::RB, Button::RT]));
    }

    #[cfg(unix)]
    #[test]
    fn finds_gamepads_and_their_triggers() {
        let devices = "I: Bus=0003 Vendor=045e Product=028e Version=0114
N: Name=\"Microsoft X-Box 360 pad\"
H: Handlers=event20 js0
B: EV=20000b
B: KEY=7cdb000000000000 0 0 0 0
B: ABS=3003f

I: Bus=0003 Vendor=054c Product=0ce6 Version=8111
N: Name=\"Sony Interactive Entertainment DualSense Wireless Controller\"
H: Handlers=event21 js1
B: KEY=7fdb000000000000 0 0 0 0
B: ABS=3003f

N: Name=\"AT Translated Set 2 keyboard\"
H: Handlers=sysrq kbd event3 leds
B: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe
";
        let found = backend::gamepads(devices);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].event.as_str(), found[0].analog_triggers), ("event20", true));
        assert_eq!((found[1].event.as_str(), found[1].analog_triggers), ("event21", false));
        assert!(backend::has_bit("7cdb000000000000 0 0 0 0", 0x130));
        assert!(!backend::has_bit("7cdb000000000000 0 0 0 0", 0x138));
    }
}
