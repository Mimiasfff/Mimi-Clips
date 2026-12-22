use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Save,
    SaveShort,
    Mark,
    Toggle,
    Show(Option<String>),
    Screenshot,
    Session,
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
            "session" => Some(Command::Session),
            "quit" => Some(Command::Quit),
            _ => None,
        }
    }
}

pub fn show_request() -> String {
    match std::env::var("XDG_ACTIVATION_TOKEN").or_else(|_| std::env::var("DESKTOP_STARTUP_ID")) {
        Ok(t) if !t.is_empty() && !t.contains(char::is_whitespace) => format!("show {t}"),
        _ => "show".into(),
    }
}

pub const APP_ID: &str = "io.github.mimiasfff.MimiClip";

pub fn socket_path() -> PathBuf {
    crate::config::runtime_dir().join("mimiclip.sock")
}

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
    pub bound: Vec<(String, String)>,
    pub ok: bool,
}

pub fn register_portal(tx: Sender<Command>, ctx: eframe::egui::Context, keys: &crate::config::Hotkeys) -> Arc<Mutex<PortalState>> {
    let state = Arc::new(Mutex::new(PortalState { status: "Connecting to desktop…".into(), ..Default::default() }));
    let st = state.clone();
    let keys = keys.clone();
    thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                st.lock().unwrap().status = format!("Hotkeys unavailable: {e}");
                return;
            }
        };
        rt.block_on(async move {
            if let Err(e) = portal_loop(&tx, &st, &ctx, &keys).await {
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

fn trigger(keys: &str) -> String {
    match keys.rsplit_once('+') {
        Some((mods, key)) => format!("{}+{key}", mods.to_uppercase()),
        None => keys.to_string(),
    }
}

async fn portal_loop(
    tx: &Sender<Command>,
    st: &Arc<Mutex<PortalState>>,
    ctx: &eframe::egui::Context,
    keys: &crate::config::Hotkeys,
) -> Result<(), ashpd::Error> {
    use ashpd::desktop::CreateSessionOptions;
    use ashpd::desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut};
    use futures_util::StreamExt;

    if let Ok(id) = ashpd::AppID::try_from(APP_ID)
        && let Err(e) = ashpd::register_host_app(id).await
        && crate::recorder::debug()
    {
        eprintln!("[hotkeys] register_host_app: {e}");
    }
    let gs = GlobalShortcuts::new().await?;
    let session = gs.create_session(CreateSessionOptions::default()).await?;
    let shortcuts = [
        NewShortcut::new("save-clip", "Save clip (last N seconds)").preferred_trigger(trigger(&keys.save).as_str()),
        NewShortcut::new("save-short", "Save a short clip").preferred_trigger(trigger(&keys.save_short).as_str()),
        NewShortcut::new("mark", "Mark this moment").preferred_trigger(trigger(&keys.mark).as_str()),
        NewShortcut::new("toggle-replay", "Start / stop the replay buffer").preferred_trigger(trigger(&keys.toggle).as_str()),
        NewShortcut::new("screenshot", "Take a screenshot").preferred_trigger(trigger(&keys.screenshot).as_str()),
        NewShortcut::new("session", "Start / stop recording a session").preferred_trigger(trigger(&keys.session).as_str()),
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
            "session" => Command::Session,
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

pub fn notify_brief(title: &str, body: &str, icon: Option<&std::path::Path>) {
    let mut cmd = std::process::Command::new("notify-send");
    cmd.args(["-a", "MimiClip", "-u", "low", "-t", "2000", "-h", "string:x-canonical-private-synchronous:mimiclip-brief"]);
    if let Some(i) = icon {
        cmd.arg("-i").arg(i);
    }
    crate::process::spawn_detached(cmd.arg("--").arg(title).arg(body));
}

pub fn notify(title: &str, body: &str, icon: Option<&std::path::Path>) {
    let mut cmd = std::process::Command::new("notify-send");
    cmd.args(["-a", "MimiClip", "-u", "low"]);
    if let Some(i) = icon {
        cmd.arg("-i").arg(i);
    }
    crate::process::spawn_detached(cmd.arg("--").arg(title).arg(body));
}
