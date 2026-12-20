//! Session-local events for CLI commands and a dedicated RegisterHotKey message loop.
pub use crate::desktop::notify;
use crate::desktop::wide;
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
    sync::{Arc, Mutex, mpsc::Sender},
    thread,
};
use windows_sys::Win32::{
    Foundation::*,
    System::Threading::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub const APP_ID: &str = "io.github.mimiasfff.MimiClip";

#[derive(Clone)]
pub enum Command {
    Save,
    Toggle,
    Show(Option<String>),
    Quit,
}
#[derive(Clone, Default)]
pub struct PortalState {
    pub status: String,
    pub bound: Vec<(String, String)>,
    pub ok: bool,
}

pub fn show_request() -> String {
    "show".into()
}

fn name(cmd: &str) -> Vec<u16> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    crate::config::config_dir().hash(&mut h);
    wide(format!(r"Local\{APP_ID}.{}.{cmd}", h.finish()))
}

pub fn claim_instance() -> Option<OwnedHandle> {
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name("instance").as_ptr()) };
    assert!(!handle.is_null(), "Could not create instance mutex");
    let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let owned = unsafe { OwnedHandle::from_raw_handle(handle) };
    if exists {
        for _ in 0..100 {
            if send("show") {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(30));
        }
        return None;
    }
    Some(owned)
}

pub fn send(cmd: &str) -> bool {
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, name(if cmd == "noop" { "show" } else { cmd }).as_ptr());
        if h.is_null() {
            return false;
        }
        let ok = cmd == "noop" || SetEvent(h) != 0;
        CloseHandle(h);
        ok
    }
}

pub fn listen(tx: Sender<Command>, ctx: eframe::egui::Context) {
    let events = ["save", "toggle", "show", "quit"].map(|cmd| unsafe {
        let e = CreateEventW(std::ptr::null(), 0, 0, name(cmd).as_ptr());
        assert!(!e.is_null(), "Failed to register {cmd} command");
        OwnedHandle::from_raw_handle(e)
    });
    thread::spawn(move || {
        let handles = events.each_ref().map(|e| e.as_raw_handle());
        loop {
            let command = match unsafe { WaitForMultipleObjects(4, handles.as_ptr(), 0, INFINITE) } {
                0 => Command::Save,
                1 => Command::Toggle,
                2 => Command::Show(None),
                3 => Command::Quit,
                _ => break,
            };
            if tx.send(command).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
}

pub fn register_portal(tx: Sender<Command>, ctx: eframe::egui::Context) -> Arc<Mutex<PortalState>> {
    let state = Arc::new(Mutex::new(PortalState::default()));
    let st = state.clone();
    thread::spawn(move || unsafe {
        let mut result = PortalState::default();
        let mut conflicts = vec![];
        for (id, mods, label, key) in
            [(1, MOD_ALT, "Save clip", "Alt+F10"), (2, MOD_ALT | MOD_SHIFT, "Start / stop replay", "Alt+Shift+F10")]
        {
            if RegisterHotKey(null_mut(), id, mods | MOD_NOREPEAT, VK_F10 as u32) != 0 {
                result.bound.push((label.into(), key.into()));
            } else {
                conflicts.push(key);
            }
        }
        result.ok = conflicts.is_empty();
        result.status = if result.ok {
            "Windows global shortcuts active".into()
        } else {
            format!("Unavailable or already in use: {}", conflicts.join(", "))
        };
        *st.lock().unwrap() = result;
        ctx.request_repaint();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_HOTKEY {
                if tx.send(if msg.wParam == 1 { Command::Save } else { Command::Toggle }).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        }
    });
    state
}
