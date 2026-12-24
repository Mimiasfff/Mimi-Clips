use super::{State, face};
use crate::{desktop::wide, hotkeys::Command};
use eframe::egui;
use std::{
    cell::{Cell, OnceCell},
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, channel},
    },
    thread,
};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

const CLASS: &str = "MimiClipTray";
const CALLED: u32 = WM_APP + 1;
const CHANGED: u32 = WM_APP + 2;
const AGAIN: usize = 1;
const BY_KEY: u32 = NIN_SELECT | 1;
const ICON_FORMAT: u32 = 0x0003_0000;

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    there: AtomicBool,
}

struct Icon {
    tx: Sender<Command>,
    ctx: egui::Context,
    shared: Arc<Shared>,
    new_taskbar: u32,
    picture: Cell<HICON>,
}

thread_local!(static ICON: OnceCell<Icon> = const { OnceCell::new() });

fn about(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

fn picture(on: bool) -> HICON {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64);
    let mut png = std::io::Cursor::new(Vec::new());
    if face(size as u32, on).write_to(&mut png, image::ImageFormat::Png).is_err() {
        return null_mut();
    }
    let png = png.into_inner();
    unsafe { CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, ICON_FORMAT, size, size, LR_DEFAULTCOLOR) }
}

impl Icon {
    fn state(&self) -> State {
        *self.shared.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn run(&self, command: Command) {
        let _ = self.tx.send(command);
        self.ctx.request_repaint();
    }

    fn tell(&self, window: HWND, how: NOTIFY_ICON_MESSAGE) -> bool {
        let state = self.state();
        let new = picture(state == State::On);
        let mut d = about(window);
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = CALLED;
        d.hIcon = new;
        for (to, from) in d.szTip.iter_mut().take(127).zip(state.tip().encode_utf16()) {
            *to = from;
        }
        let done = unsafe { Shell_NotifyIconW(how, &d) } != 0;
        let old = self.picture.replace(new);
        if !old.is_null() {
            unsafe { DestroyIcon(old) };
        }
        done
    }

    fn add(&self, window: HWND) {
        let there = self.tell(window, NIM_ADD) || self.tell(window, NIM_MODIFY);
        unsafe {
            if there {
                let mut d = about(window);
                d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                Shell_NotifyIconW(NIM_SETVERSION, &d);
                KillTimer(window, AGAIN);
            } else {
                SetTimer(window, AGAIN, 3000, None);
            }
        }
        self.shared.there.store(there, Ordering::Relaxed);
        self.ctx.request_repaint();
    }

    fn menu(&self, window: HWND, at: WPARAM) {
        let (x, y) = (i32::from(at as i16), i32::from((at >> 16) as i16));
        let state = self.state();
        let picked = unsafe {
            let menu = CreatePopupMenu();
            for (i, entry) in state.menu().iter().enumerate() {
                match entry {
                    Some((label, on, _)) => {
                        AppendMenuW(menu, if *on { MF_STRING } else { MF_STRING | MF_GRAYED }, i + 1, wide(label).as_ptr())
                    }
                    None => AppendMenuW(menu, MF_SEPARATOR, 0, null()),
                };
            }
            SetMenuDefaultItem(menu, 1, 0);
            SetForegroundWindow(window);
            let side = if GetSystemMetrics(SM_MENUDROPALIGNMENT) == 0 { TPM_LEFTALIGN } else { TPM_RIGHTALIGN };
            let how = side | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY;
            let picked = TrackPopupMenuEx(menu, how, x, y, window, null());
            PostMessageW(window, WM_NULL, 0, 0);
            DestroyMenu(menu);
            picked
        };
        if let Some(command) = usize::try_from(picked).ok().and_then(|id| state.picked(id)) {
            self.run(command);
        }
    }

    fn hears(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> bool {
        match message {
            CALLED => match l as u32 & 0xffff {
                NIN_SELECT | BY_KEY => self.run(Command::Show(None)),
                WM_CONTEXTMENU => self.menu(window, w),
                _ => {}
            },
            CHANGED => _ = self.tell(window, NIM_MODIFY),
            WM_TIMER => self.add(window),
            WM_DESTROY => unsafe {
                Shell_NotifyIconW(NIM_DELETE, &about(window));
                DestroyIcon(self.picture.replace(null_mut()));
                PostQuitMessage(0);
            },
            m if m == self.new_taskbar => self.add(window),
            _ => return false,
        }
        true
    }
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let done = ICON.try_with(|i| i.get().is_some_and(|i| i.hears(window, message, w, l))).unwrap_or(false);
    if done { 0 } else { unsafe { DefWindowProcW(window, message, w, l) } }
}

fn serve(icon: Icon, up: &Sender<usize>) {
    let class = wide(CLASS);
    let new_taskbar = icon.new_taskbar;
    let _ = ICON.with(|i| i.set(icon));
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(answer), lpszClassName: class.as_ptr(), ..Default::default() });
        let none = null_mut();
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 0, 0, none, none, none, null());
        if window.is_null() {
            return;
        }
        ChangeWindowMessageFilterEx(window, new_taskbar, MSGFLT_ALLOW, null_mut());
        let _ = up.send(window as usize);
        ICON.with(|i| i.get().map(|i| i.add(window)));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}

pub struct Tray {
    window: usize,
    shared: Arc<Shared>,
}

impl Tray {
    pub fn start(tx: Sender<Command>, ctx: egui::Context) -> Tray {
        let shared = Arc::new(Shared::default());
        let new_taskbar = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        let ours = shared.clone();
        let (up, ready) = channel();
        thread::spawn(move || serve(Icon { tx, ctx, shared: ours, new_taskbar, picture: Cell::new(null_mut()) }, &up));
        Tray { window: ready.recv().unwrap_or(0), shared }
    }

    pub fn say(&self, state: State) {
        let mut now = self.shared.state.lock().unwrap_or_else(PoisonError::into_inner);
        if *now != state {
            *now = state;
            unsafe { PostMessageW(self.window as HWND, CHANGED, 0, 0) };
        }
    }

    pub fn there(&self) -> bool {
        self.shared.there.load(Ordering::Relaxed)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let window = self.window as HWND;
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &about(window));
            PostMessageW(window, WM_CLOSE, 0, 0);
        }
    }
}
