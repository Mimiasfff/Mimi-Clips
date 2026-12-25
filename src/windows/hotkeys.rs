use crate::config::Hotkeys;
use crate::controller::Action;
use crate::desktop::wide;
pub use crate::desktop::{notify, notify as notify_brief};
use crate::hold::Hold;
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
        mpsc::Sender,
    },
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
    SaveShort,
    Mark,
    Screenshot,
    Session,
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

fn label(cmd: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    crate::config::config_dir().hash(&mut h);
    format!(r"Local\{APP_ID}.{}.{cmd}", h.finish())
}

fn name(cmd: &str) -> Vec<u16> {
    wide(label(cmd))
}

pub fn updating_sign() -> String {
    label("updating")
}

pub fn updating() -> bool {
    held(&updating_sign())
}

fn held(sign: &str) -> bool {
    let sign = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(sign).as_ptr()) };
    !sign.is_null() && unsafe { CloseHandle(sign) } != 0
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
    let events = ["save", "toggle", "show", "quit", "save-short", "mark", "screenshot", "session"].map(|cmd| unsafe {
        let e = CreateEventW(std::ptr::null(), 0, 0, name(cmd).as_ptr());
        assert!(!e.is_null(), "Failed to register {cmd} command");
        OwnedHandle::from_raw_handle(e)
    });
    thread::spawn(move || {
        let handles = events.each_ref().map(|e| e.as_raw_handle());
        loop {
            let command = match unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE) } {
                0 => Command::Save,
                1 => Command::Toggle,
                2 => Command::Show(None),
                3 => Command::Quit,
                4 => Command::SaveShort,
                5 => Command::Mark,
                6 => Command::Screenshot,
                7 => Command::Session,
                _ => break,
            };
            if tx.send(command).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
}

const REBIND: u32 = WM_APP + 1;
static WANTED: Mutex<Vec<(Action, String)>> = Mutex::new(Vec::new());
static THREAD: AtomicU32 = AtomicU32::new(0);

fn wanted(keys: &Hotkeys) -> Vec<(Action, String)> {
    Action::ALL.into_iter().map(|a| (a, keys.get(a).clone())).filter(|(_, k)| !k.is_empty()).collect()
}

pub fn rebind(keys: Option<&Hotkeys>) {
    *WANTED.hold() = keys.map_or_default(wanted);
    unsafe {
        PostThreadMessageW(THREAD.load(Ordering::Acquire), REBIND, 0, 0);
    }
}

unsafe fn bind(count: &mut i32) -> (PortalState, Vec<Action>) {
    for id in 0..*count {
        unsafe { UnregisterHotKey(null_mut(), id) };
    }
    let list = WANTED.hold().clone();
    let (mut result, mut conflicts, mut actions) = (PortalState::default(), vec![], vec![]);
    for (action, keys) in list {
        let bound = crate::shortcut::windows_key(&keys)
            .is_some_and(|(mods, vk)| unsafe { RegisterHotKey(null_mut(), actions.len() as i32, mods | MOD_NOREPEAT, vk) } != 0);
        if bound {
            result.bound.push((action.label().into(), keys));
            actions.push(action);
        } else {
            conflicts.push(keys);
        }
    }
    *count = actions.len() as i32;
    result.ok = conflicts.is_empty();
    result.status = if result.ok {
        "Shortcuts work everywhere, also in games".into()
    } else {
        match conflicts.len() {
            1 => "Another app already uses the one in red. Pick other keys for it.".into(),
            n => format!("Other apps already use the {n} in red. Pick other keys for them."),
        }
    };
    (result, actions)
}

pub fn register_portal(tx: Sender<Command>, ctx: eframe::egui::Context, keys: &Hotkeys) -> Arc<Mutex<PortalState>> {
    *WANTED.hold() = wanted(keys);
    let state = Arc::new(Mutex::new(PortalState::default()));
    let st = state.clone();
    thread::spawn(move || unsafe {
        let mut msg = MSG::default();
        PeekMessageW(&mut msg, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Ordering::Release);
        let mut count = 0;
        let publish = |count: &mut i32| {
            let (result, actions) = bind(count);
            if result.ok {
                crate::diagnostics::info("Hotkeys", format!("Registered {} shortcuts", actions.len()));
            } else {
                crate::diagnostics::warn("Hotkeys", "A shortcut is used by another app");
            }
            *st.hold() = result;
            ctx.request_repaint();
            actions
        };
        let mut actions = publish(&mut count);
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                REBIND => actions = publish(&mut count),
                WM_HOTKEY => {
                    let Some(action) = actions.get(msg.wParam) else { continue };
                    crate::diagnostics::detail("Hotkeys", "Shortcut pressed");
                    if tx.send(action.command()).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                _ => {}
            }
        }
    });
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;

    #[test]
    fn an_update_in_progress_is_noticed() {
        let sign = label("updating.test");
        assert!(!held(&sign));
        let mut helper = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-Command"])
            .arg("$m = New-Object System.Threading.Mutex($false, $env:SIGN); 'ready'; $null = [Console]::In.ReadLine(); $m.Dispose()")
            .env("SIGN", &sign)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = String::new();
        BufReader::new(helper.stdout.take().unwrap()).read_line(&mut said).unwrap();
        let noticed = held(&sign);
        drop(helper.stdin.take());
        helper.wait().unwrap();
        assert!(said.starts_with("ready") && noticed && !held(&sign));
    }
}
