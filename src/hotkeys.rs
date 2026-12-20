//! Global hotkeys and remote control.
//!
//! * XDG GlobalShortcuts portal (KDE Plasma, GNOME 48+, Hyprland …): the
//!   desktop asks the user once to confirm the binding.
//! * A Unix socket so `mimiclip save` / `mimiclip toggle` can be bound to a
//!   key in any desktop or WM, or called from scripts.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Save,
    /// Save only the last `short_save_seconds`.
    SaveShort,
    /// Bookmark this moment in the replay buffer.
    Mark,
    Toggle,
    /// Raise the window. Carries the launcher's Wayland activation token
    /// (`XDG_ACTIVATION_TOKEN`), which lets us un-minimize and focus it.
    Show(Option<String>),
    Screenshot,
    Quit,
}

impl Command {
    pub fn parse(s: &str) -> Option<Command> {
        let mut words = s.split_whitespace();
        match words.next()? {
            "save" | "save-clip" => Some(Command::Save),
            "save-short" => Some(Command::SaveShort),
            "mark" => Some(Command::Mark),
            "toggle" | "toggle-replay" => Some(Command::Toggle),
            "show" => Some(Command::Show(words.next().map(str::to_string))),
            "screenshot" => Some(Command::Screenshot),
            "quit" => Some(Command::Quit),
            _ => None,
        }
    }
}

/// The `show` request for this process, forwarding our activation token.
pub fn show_request() -> String {
    match std::env::var("XDG_ACTIVATION_TOKEN").or_else(|_| std::env::var("DESKTOP_STARTUP_ID")) {
        Ok(t) if !t.is_empty() && !t.contains(char::is_whitespace) => format!("show {t}"),
        _ => "show".into(),
    }
}

/// Reverse-DNS app id; matches the .desktop file name and the window app id.
pub const APP_ID: &str = "io.github.mimiasfff.MimiClip";

pub fn socket_path() -> PathBuf {
    crate::config::runtime_dir().join("mimiclip.sock")
}

/// Send a command to a running instance. Returns false if none is running.
pub fn send(cmd: &str) -> bool {
    match UnixStream::connect(socket_path()) {
        Ok(mut s) => {
            let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(5)));
            let _ = writeln!(s, "{cmd}");
            let mut reply = String::new();
            let _ = BufReader::new(s).read_line(&mut reply);
            true
        }
        Err(_) => false,
    }
}

pub fn listen(tx: Sender<Command>, ctx: eframe::egui::Context) {
    let path = socket_path();
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else { return };
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // A client that connects and never sends a line mustn't block
            // every command after it.
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
            let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(2)));
            let mut line = String::new();
            let mut r = BufReader::new((&stream).take(4096));
            if r.read_line(&mut line).is_ok() {
                if let Some(c) = Command::parse(&line) {
                    let _ = tx.send(c);
                    ctx.request_repaint();
                    let _ = (&stream).write_all(b"ok\n");
                } else {
                    let _ = (&stream).write_all(b"unknown command\n");
                }
            }
        }
    });
}

#[derive(Clone, Debug, Default)]
pub struct PortalState {
    pub status: String,
    /// Human-readable triggers, e.g. ("Save clip", "Alt+F10").
    pub bound: Vec<(String, String)>,
    pub ok: bool,
}

/// Register shortcuts with the desktop portal on a background thread.
pub fn register_portal(tx: Sender<Command>, ctx: eframe::egui::Context) -> Arc<Mutex<PortalState>> {
    let state = Arc::new(Mutex::new(PortalState { status: "Connecting to desktop…".into(), ..Default::default() }));
    let st = state.clone();
    thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                st.lock().unwrap().status = format!("Hotkeys unavailable: {e}");
                return;
            }
        };
        rt.block_on(async move {
            if let Err(e) = portal_loop(&tx, &st, &ctx).await {
                let mut s = st.lock().unwrap();
                s.ok = false;
                s.status =
                    format!("Global shortcuts portal unavailable ({e}). Bind `mimiclip save` to a key in your desktop settings instead.");
                if crate::recorder::debug() {
                    eprintln!("[hotkeys] {}", s.status);
                }
                ctx.request_repaint();
            }
        });
    });
    state
}

async fn portal_loop(tx: &Sender<Command>, st: &Arc<Mutex<PortalState>>, ctx: &eframe::egui::Context) -> Result<(), ashpd::Error> {
    use ashpd::desktop::CreateSessionOptions;
    use ashpd::desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut};
    use futures_util::StreamExt;

    // Host (non-Flatpak) apps must tell the portal who they are before
    // binding shortcuts; older portals without the Registry just ignore this.
    if let Ok(id) = ashpd::AppID::try_from(APP_ID)
        && let Err(e) = ashpd::register_host_app(id).await
        && crate::recorder::debug()
    {
        eprintln!("[hotkeys] register_host_app: {e}");
    }
    let gs = GlobalShortcuts::new().await?;
    let session = gs.create_session(CreateSessionOptions::default()).await?;
    let shortcuts = [
        NewShortcut::new("save-clip", "Save clip (last N seconds)").preferred_trigger("ALT+F10"),
        NewShortcut::new("save-short", "Save a short clip").preferred_trigger("ALT+F9"),
        NewShortcut::new("mark", "Mark this moment").preferred_trigger("ALT+F8"),
        NewShortcut::new("toggle-replay", "Start / stop the replay buffer").preferred_trigger("ALT+SHIFT+F10"),
        NewShortcut::new("screenshot", "Take a screenshot").preferred_trigger("F7"),
    ];
    let req = gs.bind_shortcuts(&session, &shortcuts, None, BindShortcutsOptions::default()).await?;
    let resp = req.response()?;
    {
        let mut s = st.lock().unwrap();
        s.ok = true;
        s.bound = resp.shortcuts().iter().map(|sc| (sc.description().to_string(), sc.trigger_description().to_string())).collect();
        s.status = "Global shortcuts active".into();
        if crate::recorder::debug() {
            eprintln!("[hotkeys] bound: {:?}", s.bound);
        }
        ctx.request_repaint();
    }
    let mut activated = gs.receive_activated().await?;
    while let Some(ev) = activated.next().await {
        let cmd = match ev.shortcut_id() {
            "save-clip" => Command::Save,
            "save-short" => Command::SaveShort,
            "mark" => Command::Mark,
            "toggle-replay" => Command::Toggle,
            "screenshot" => Command::Screenshot,
            _ => continue,
        };
        if crate::recorder::debug() {
            eprintln!("[hotkeys] activated: {}", ev.shortcut_id());
        }
        let _ = tx.send(cmd);
        ctx.request_repaint();
    }
    drop(session);
    Ok(())
}

/// A short-lived notification that replaces the previous one of its kind
/// (pressing "mark" several times doesn't stack them up).
pub fn notify_brief(title: &str, body: &str, icon: Option<&std::path::Path>) {
    let mut cmd = std::process::Command::new("notify-send");
    cmd.args(["-a", "MimiClip", "-u", "low", "-t", "2000", "-h", "string:x-canonical-private-synchronous:mimiclip-brief"]);
    if let Some(i) = icon {
        cmd.arg("-i").arg(i);
    }
    crate::process::spawn_detached(cmd.arg(title).arg(body));
}

pub fn notify(title: &str, body: &str, icon: Option<&std::path::Path>) {
    let mut cmd = std::process::Command::new("notify-send");
    cmd.args(["-a", "MimiClip", "-u", "low"]);
    if let Some(i) = icon {
        cmd.arg("-i").arg(i);
    }
    crate::process::spawn_detached(cmd.arg(title).arg(body));
}
