use std::{
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
        WindowsAndMessaging::*,
    },
};

const PATIENCE: Duration = Duration::from_millis(1300);
const EVERY: Duration = Duration::from_millis(450);
const MOVING: f64 = 6.0;

struct Shared {
    seen: Mutex<(Instant, f64)>,
    stop: AtomicBool,
}

pub struct Nudge {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

struct Dot(HWND);

impl Dot {
    fn new(x: i32, y: i32) -> Option<Self> {
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT,
                crate::desktop::wide("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                x,
                y,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        (!window.is_null()).then_some(Self(window))
    }

    fn change(&self, strength: u8) {
        unsafe {
            SetLayeredWindowAttributes(self.0, 0, strength, LWA_ALPHA);
            ShowWindow(self.0, SW_SHOWNOACTIVATE);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
    }
}

impl Drop for Dot {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

fn screen_is_taken() -> bool {
    let mut state = 0;
    let known = unsafe { SHQueryUserNotificationState(&mut state) } >= 0;
    known && state == QUNS_RUNNING_D3D_FULL_SCREEN
}

fn is_still(quiet: Duration, rate: f64, nudging: bool) -> bool {
    quiet >= PATIENCE || nudging && rate < MOVING
}

fn watch(shared: &Shared, x: i32, y: i32) {
    let mut dot = None;
    let mut strength = 1;
    while !shared.stop.load(Ordering::Relaxed) {
        let (at, rate) = *shared.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if !is_still(at.elapsed(), rate, dot.is_some()) || screen_is_taken() {
            dot = None;
        } else if let Some(d) = dot.get_or_insert_with(|| Dot::new(x, y)) {
            strength = 3 - strength;
            d.change(strength);
        } else {
            dot = None;
        }
        thread::park_timeout(EVERY);
    }
}

impl Nudge {
    pub fn start(x: i32, y: i32) -> Self {
        let shared = Arc::new(Shared { seen: Mutex::new((Instant::now(), 0.0)), stop: AtomicBool::new(false) });
        let ours = shared.clone();
        Self { shared, worker: Some(thread::spawn(move || watch(&ours, x, y))) }
    }

    pub fn saw(&self, pictures: u32, seconds: f64) {
        let rate = f64::from(pictures) / seconds.max(0.1);
        *self.shared.seen.lock().unwrap_or_else(PoisonError::into_inner) = (Instant::now(), rate);
    }
}

impl Drop for Nudge {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_still_screen_is_nudged() {
        let ms = Duration::from_millis;
        assert!(!is_still(ms(900), 60.0, false), "a game is left alone");
        assert!(is_still(ms(1300), 60.0, false), "nothing new for a while");
        assert!(is_still(ms(100), 3.0, true), "only our own changes");
        assert!(!is_still(ms(100), 24.0, true), "a video started playing");
        assert!(!is_still(ms(100), 3.0, false), "slow pictures of its own are enough");
    }
}
