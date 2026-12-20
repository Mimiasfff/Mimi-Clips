//! Drag files out of MimiClip into other apps (Discord, browsers, file
//! managers…), like dragging a moment out of SteelSeries GG.
//!
//! winit has no drag-*source* support, so on Wayland we talk to the
//! compositor ourselves: we share winit's `wl_display`, bind our own seat and
//! pointer (the compositor sends pointer events to every `wl_pointer` a client
//! owns, so we learn the serial of the button press that started the drag),
//! and call `wl_data_device.start_drag` on MimiClip's window surface with a
//! `text/uri-list` data source.
//!
//! The same connection also does xdg-activation, so `mimiclip show` (or
//! launching MimiClip again) can un-minimize and focus the window, which
//! Wayland doesn't let a client do on its own.
//!
//! Everything runs on the UI thread: winit reads the socket, which also queues
//! our events, and [`DragOut::pump`] dispatches them every frame. While a drag
//! is live the app repaints continuously so a drop is answered at once.

use std::io::Write;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer::WlBuffer,
    wl_compositor::WlCompositor,
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::WlDataOffer,
    wl_data_source::{self, WlDataSource},
    wl_pointer::{self, WlPointer},
    wl_registry::WlRegistry,
    wl_seat::{self, WlSeat},
    wl_shm::{Format, WlShm},
    wl_shm_pool::WlShmPool,
    wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child};
use wayland_protocols::xdg::activation::v1::client::{
    xdg_activation_token_v1::{self, XdgActivationTokenV1},
    xdg_activation_v1::XdgActivationV1,
};

pub const MIME_URI_LIST: &str = "text/uri-list";
const MIME_TEXT: [&str; 3] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

/// `file://` URI with everything outside the RFC 3986 unreserved set (plus
/// `/`) percent-encoded, so names like "Desktop 2026-12-20.mp4" survive.
pub fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// The `text/uri-list` body for a set of files (RFC 2483: CRLF-terminated).
pub fn uri_list(files: &[PathBuf]) -> String {
    files.iter().map(|f| format!("{}\r\n", file_uri(f))).collect()
}

/// Turn a thumbnail into a small drag icon: rounded corners and a thin
/// trans-flag frame, premultiplied ARGB8888 for wl_shm.
pub fn drag_icon(thumb: &Path) -> Option<image::RgbaImage> {
    let img = image::open(thumb).ok()?;
    let w = 192u32;
    let h = (w as f32 * img.height() as f32 / img.width().max(1) as f32).round().clamp(48.0, 192.0) as u32;
    let mut img = image::imageops::resize(&img.to_rgba8(), w, h, image::imageops::FilterType::Triangle);
    let r = 12.0f32;
    let blue = [0x5B, 0xCE, 0xFA];
    let pink = [0xF5, 0xA9, 0xB8];
    for (x, y, px) in img.enumerate_pixels_mut() {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let cx = fx.clamp(r, w as f32 - r);
        let cy = fy.clamp(r, h as f32 - r);
        let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
        let inside = (r - d + 0.5).clamp(0.0, 1.0);
        // distance to the rounded edge (r - d is exact in corners and on the
        // straight sides), for the 2 px frame
        let edge = r - d;
        if edge < 2.5 {
            let c = if (fx / w as f32 + fy / h as f32) < 1.0 { blue } else { pink };
            px.0 = [c[0], c[1], c[2], 255];
        }
        let a = inside * 0.92;
        px.0[3] = (px.0[3] as f32 * a) as u8;
    }
    Some(img)
}

/// Payload served to the drop target.
struct Payload {
    uris: Vec<u8>,
    text: Vec<u8>,
    /// Clipboard copies (not drags) also offer GNOME's file list and,
    /// for a single picture, the picture itself.
    selection: bool,
    gnome: Vec<u8>,
    image: Option<(&'static str, Vec<u8>)>,
}

const MIME_GNOME_FILES: &str = "x-special/gnome-copied-files";

struct Icon {
    surface: WlSurface,
    buffer: WlBuffer,
    pool: WlShmPool,
}

struct State {
    our_surface: ObjectId,
    pointer: Option<WlPointer>,
    over_us: bool,
    press_serial: Option<u32>,
    /// The latest button press or release on our window, for the clipboard.
    input_serial: Option<u32>,
    live: bool,
    dropped: bool,
    icon: Option<Icon>,
    debug: bool,
    /// A token we asked the compositor for, ready to activate with.
    own_token: Option<String>,
}

impl State {
    fn end_drag(&mut self) {
        self.live = false;
        if let Some(i) = self.icon.take() {
            i.surface.destroy();
            i.buffer.destroy();
            i.pool.destroy();
        }
    }
}

struct Wl {
    conn: Connection,
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    state: State,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    compositor: Option<WlCompositor>,
    shm: Option<WlShm>,
    surface: WlSurface,
    activation: Option<XdgActivationV1>,
    /// Kept alive so the pointer serials stay valid.
    _seat: WlSeat,
}

/// What happened to the last drag, for the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragEnd {
    Dropped,
    Cancelled,
}

pub struct DragOut {
    wl: Option<Wl>,
    why_not: String,
    release_pointer: bool,
    was_live: bool,
    ended: Option<DragEnd>,
}

impl DragOut {
    pub fn unsupported(why: &str) -> Self {
        Self { wl: None, why_not: why.into(), release_pointer: false, was_live: false, ended: None }
    }

    pub fn new(frame: &eframe::Frame) -> Self {
        let (Ok(dh), Ok(wh)) = (frame.display_handle(), frame.window_handle()) else {
            return Self::unsupported("no window handle");
        };
        let (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) = (dh.as_raw(), wh.as_raw()) else {
            return Self::unsupported("Needs a Wayland session for now – use Export, then Show in folder");
        };
        // Safety: the display and surface belong to eframe's window, which
        // lives for as long as the App (and so this DragOut) does.
        match unsafe { Self::connect(d.display.as_ptr(), w.surface.as_ptr()) } {
            Ok(wl) => Self { wl: Some(wl), why_not: String::new(), release_pointer: false, was_live: false, ended: None },
            Err(e) => {
                if crate::recorder::debug() {
                    eprintln!("[dnd] unavailable: {e}");
                }
                Self::unsupported(&format!("Drag-out unavailable: {e}"))
            }
        }
    }

    unsafe fn connect(display: *mut std::ffi::c_void, surface: *mut std::ffi::c_void) -> Result<Wl, String> {
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let sid = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.map_err(|e| e.to_string())?;
        let surface = WlSurface::from_id(&conn, sid.clone()).map_err(|e| e.to_string())?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let seat: WlSeat = globals.bind(&qh, 1..=7, ()).map_err(|_| "no wl_seat".to_string())?;
        let manager: WlDataDeviceManager =
            globals.bind(&qh, 1..=3, ()).map_err(|_| "compositor has no wl_data_device_manager".to_string())?;
        let compositor: Option<WlCompositor> = globals.bind(&qh, 1..=4, ()).ok();
        let shm: Option<WlShm> = globals.bind(&qh, 1..=1, ()).ok();
        let activation: Option<XdgActivationV1> = globals.bind(&qh, 1..=1, ()).ok();
        let device = manager.get_data_device(&seat, &qh, ());
        let mut state = State {
            our_surface: sid,
            pointer: None,
            over_us: false,
            press_serial: None,
            input_serial: None,
            live: false,
            dropped: false,
            icon: None,
            debug: crate::recorder::debug(),
            own_token: None,
        };
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        if state.debug {
            eprintln!("[dnd] ready (data device v{}, pointer: {})", manager.version(), state.pointer.is_some());
        }
        Ok(Wl { conn, queue, qh, state, manager, device, compositor, shm, surface, activation, _seat: seat })
    }

    pub fn supported(&self) -> bool {
        self.wl.is_some()
    }

    pub fn why_not(&self) -> &str {
        &self.why_not
    }

    /// Dispatch queued Wayland events. Call once per frame, before the UI.
    pub fn pump(&mut self, ctx: &eframe::egui::Context) {
        let Some(wl) = &mut self.wl else { return };
        if let Err(e) = wl.queue.dispatch_pending(&mut wl.state) {
            eprintln!("[dnd] dispatch failed, disabling drag-out: {e}");
            self.wl = None;
            self.why_not = "Drag-out stopped working; restart MimiClip.".into();
            return;
        }
        if let (Some(token), Some(act)) = (wl.state.own_token.take(), &wl.activation) {
            act.activate(token, &wl.surface);
        }
        let _ = wl.conn.flush();
        if wl.state.live {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        } else if self.was_live {
            self.ended = Some(if wl.state.dropped { DragEnd::Dropped } else { DragEnd::Cancelled });
        }
        self.was_live = wl.state.live;
    }

    /// Un-minimize and focus the window (Wayland). With the launcher's token
    /// the compositor raises it at once; without one we ask for our own,
    /// which KWin may turn into a "wants attention" highlight instead.
    /// Returns false when not on Wayland, so the caller can fall back.
    pub fn activate(&mut self, token: Option<String>) -> bool {
        let Some(wl) = &mut self.wl else { return false };
        let Some(act) = &wl.activation else { return false };
        match token {
            Some(t) => act.activate(t, &wl.surface),
            None => {
                let tok = act.get_activation_token(&wl.qh, ());
                tok.set_app_id(crate::hotkeys::APP_ID.into());
                tok.set_surface(&wl.surface);
                tok.commit();
            }
        }
        if wl.state.debug {
            eprintln!("[dnd] activate requested");
        }
        let _ = wl.conn.flush();
        true
    }

    pub fn active(&self) -> bool {
        self.wl.as_ref().is_some_and(|w| w.state.live)
    }

    /// The last drag finished (dropped or cancelled) since the previous call.
    pub fn take_ended(&mut self) -> Option<DragEnd> {
        self.ended.take()
    }

    /// The compositor took the pointer; egui never sees the button release,
    /// so the app injects one. Returns true once per started drag.
    pub fn take_release(&mut self) -> bool {
        std::mem::take(&mut self.release_pointer)
    }

    /// Start dragging `files` out of the window. Must be called while the
    /// mouse button that began the gesture is still held.
    pub fn start(&mut self, files: &[PathBuf], icon: Option<&image::RgbaImage>) -> Result<(), String> {
        let Some(wl) = &mut self.wl else { return Err(self.why_not.clone()) };
        let _ = wl.queue.dispatch_pending(&mut wl.state);
        let Some(serial) = wl.state.press_serial else {
            return Err("Hold the mouse button while dragging.".into());
        };
        if wl.state.live {
            return Err("A drag is already in progress.".into());
        }
        let payload = Payload {
            uris: uri_list(files).into_bytes(),
            text: files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join("\n").into_bytes(),
            selection: false,
            gnome: vec![],
            image: None,
        };
        let source = wl.manager.create_data_source(&wl.qh, payload);
        source.offer(MIME_URI_LIST.into());
        for m in MIME_TEXT {
            source.offer(m.into());
        }
        if source.version() >= 3 {
            source.set_actions(DndAction::Copy);
        }
        let icon = match (icon, &wl.compositor, &wl.shm) {
            (Some(img), Some(c), Some(shm)) => make_icon(img, c, shm, &wl.qh),
            _ => None,
        };
        wl.device.start_drag(Some(&source), &wl.surface, icon.as_ref().map(|i| &i.surface), serial);
        if let Some(i) = &icon {
            i.surface.attach(Some(&i.buffer), 0, 0);
            i.surface.damage(0, 0, i32::MAX, i32::MAX);
            i.surface.commit();
        }
        wl.conn.flush().map_err(|e| e.to_string())?;
        wl.state.icon = icon;
        wl.state.live = true;
        wl.state.dropped = false;
        wl.state.press_serial = None;
        self.release_pointer = true;
        self.was_live = true;
        if wl.state.debug {
            eprintln!("[dnd] start_drag serial={serial} files={files:?}");
        }
        Ok(())
    }
}

impl DragOut {
    /// Put `files` on the clipboard, so Ctrl+V pastes them into Discord, a
    /// browser or a file manager. A single PNG / JPEG is also offered as a
    /// picture. Call right after a click in the window (the compositor only
    /// lets the focused app set the clipboard).
    pub fn copy(&mut self, files: &[PathBuf]) -> Result<(), String> {
        let Some(wl) = &mut self.wl else { return Err(self.why_not.clone()) };
        let _ = wl.queue.dispatch_pending(&mut wl.state);
        let Some(serial) = wl.state.input_serial else {
            return Err("Click in MimiClip first.".into());
        };
        let image = match files {
            [one] => {
                let ext = one.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                let mime = match ext.as_str() {
                    "png" => Some("image/png"),
                    "jpg" | "jpeg" => Some("image/jpeg"),
                    _ => None,
                };
                mime.and_then(|m| std::fs::read(one).ok().map(|b| (m, b)))
            }
            _ => None,
        };
        let uris: Vec<String> = files.iter().map(|f| file_uri(f)).collect();
        let payload = Payload {
            uris: uri_list(files).into_bytes(),
            text: files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join("\n").into_bytes(),
            selection: true,
            gnome: format!("copy\n{}", uris.join("\n")).into_bytes(),
            image,
        };
        let mimes: Vec<&str> = payload.image.iter().map(|(m, _)| *m).collect();
        let source = wl.manager.create_data_source(&wl.qh, payload);
        for m in mimes {
            source.offer(m.into());
        }
        source.offer(MIME_URI_LIST.into());
        source.offer(MIME_GNOME_FILES.into());
        for m in MIME_TEXT {
            source.offer(m.into());
        }
        wl.device.set_selection(Some(&source), serial);
        wl.conn.flush().map_err(|e| e.to_string())?;
        if wl.state.debug {
            eprintln!("[dnd] set_selection serial={serial} files={files:?}");
        }
        Ok(())
    }
}

fn make_icon(img: &image::RgbaImage, compositor: &WlCompositor, shm: &WlShm, qh: &QueueHandle<State>) -> Option<Icon> {
    let (w, h) = img.dimensions();
    let len = (w * h * 4) as usize;
    let fd = unsafe { libc::memfd_create(c"mimiclip-drag-icon".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    let mut file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    let mut bytes = Vec::with_capacity(len);
    for p in img.pixels() {
        let [r, g, b, a] = p.0;
        let pm = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
        bytes.extend_from_slice(&[pm(b), pm(g), pm(r), a]); // ARGB8888, little endian
    }
    file.write_all(&bytes).ok()?;
    let pool = shm.create_pool(file.as_fd(), len as i32, qh, ());
    let buffer = pool.create_buffer(0, w as i32, h as i32, (w * 4) as i32, Format::Argb8888, qh, ());
    let surface = compositor.create_surface(qh, ());
    Some(Icon { surface, buffer, pool })
}

// --- event handling ----------------------------------------------------------

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(state: &mut Self, seat: &WlSeat, event: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = event
            && caps.contains(wl_seat::Capability::Pointer)
            && state.pointer.is_none()
        {
            state.pointer = Some(seat.get_pointer(qh, ()));
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(state: &mut Self, _: &WlPointer, event: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_pointer::Event::Enter { surface, .. } => state.over_us = surface.id() == state.our_surface,
            wl_pointer::Event::Leave { .. } => state.over_us = false,
            wl_pointer::Event::Button { serial, state: WEnum::Value(bs), .. } => {
                state.press_serial = (bs == wl_pointer::ButtonState::Pressed && state.over_us).then_some(serial);
                if state.over_us {
                    state.input_serial = Some(serial);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(_: &mut Self, _: &WlDataDevice, event: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        // We only ever *offer* data; release whatever others offer to us.
        match event {
            wl_data_device::Event::Enter { id: Some(o), .. } | wl_data_device::Event::Selection { id: Some(o) } => o.destroy(),
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(_: &mut Self, _: &WlDataOffer, _: <WlDataOffer as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataSource, Payload> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        payload: &Payload,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let body = match &payload.image {
                    _ if mime_type == MIME_URI_LIST => &payload.uris,
                    _ if mime_type == MIME_GNOME_FILES => &payload.gnome,
                    Some((m, bytes)) if *m == mime_type => bytes,
                    _ => &payload.text,
                };
                let mut f = std::fs::File::from(fd);
                let ok = f.write_all(body).is_ok();
                if state.debug {
                    eprintln!("[dnd] send {mime_type} ({} bytes, ok={ok})", body.len());
                }
            }
            wl_data_source::Event::Target { mime_type } => {
                if state.debug {
                    eprintln!("[dnd] target accepts {mime_type:?}");
                }
            }
            wl_data_source::Event::Action { dnd_action } => {
                if state.debug {
                    eprintln!("[dnd] action {dnd_action:?}");
                }
            }
            wl_data_source::Event::DndDropPerformed => {
                state.dropped = true;
                if state.debug {
                    eprintln!("[dnd] dropped");
                }
            }
            wl_data_source::Event::DndFinished => {
                if state.debug {
                    eprintln!("[dnd] finished");
                }
                source.destroy();
                state.end_drag();
            }
            wl_data_source::Event::Cancelled if payload.selection => {
                // Something else was copied: our clipboard offer is done.
                source.destroy();
            }
            wl_data_source::Event::Cancelled => {
                if state.debug {
                    eprintln!("[dnd] cancelled");
                }
                source.destroy();
                // A v3 source is cancelled when the target refused the drop;
                // a drop that was performed and then "cancelled" by an older
                // target still delivered the data.
                state.end_drag();
            }
            _ => {}
        }
    }
}

impl Dispatch<XdgActivationTokenV1, ()> for State {
    fn event(
        state: &mut Self,
        tok: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token } = event {
            state.own_token = Some(token);
            tok.destroy();
        }
    }
}

macro_rules! ignore_events {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for State {
            fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore_events!(WlDataDeviceManager, WlCompositor, WlShm, WlShmPool, WlBuffer, WlSurface, XdgActivationV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_encoding() {
        let p = PathBuf::from("/home/mimi/Videos/MimiClip/Desktop/Desktop 2026-12-20 04-30-18 #1 ✨.mp4");
        assert_eq!(uri_list(&[p]), "file:///home/mimi/Videos/MimiClip/Desktop/Desktop%202026-12-20%2004-30-18%20%231%20%E2%9C%A8.mp4\r\n");
    }
}
