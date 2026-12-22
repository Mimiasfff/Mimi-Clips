//! "Playing MimiClip" on Discord, saying what it clips, with buttons to the website and GitHub.
//!
//! MimiClip talks only to the Discord app on this computer, over its local pipe (Windows) or
//! socket (Linux, including the Flatpak and Snap builds of Discord). Discord then shows the
//! status to your friends. Without Discord running, nothing happens; MimiClip tries again
//! every so often in case Discord starts later. Turn it off in Settings › General.
use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// MimiClip's application in the Discord Developer Portal. Its name is what Discord shows
/// after "Playing".
const APP_ID: &str = "1584425057650741361";
const ART: &str = "https://raw.githubusercontent.com/Mimiasfff/Mimi-Clips/main/assets/brand/mimi-kitty.png";
const WEBSITE: &str = "https://mimiasfff.xyz";
const GITHUB: &str = "https://github.com/Mimiasfff/Mimi-Clips";

/// How often to look for Discord again when it isn't running.
const RETRY: Duration = Duration::from_secs(20);
/// How often to re-send the status, which also notices a restarted Discord.
const REFRESH: Duration = Duration::from_secs(90);

/// What MimiClip is doing, as the status line says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activity {
    Browsing,
    /// Recording what's named: the game MimiClip detects, or the desktop.
    Recording(String),
    Editing,
}

impl Activity {
    fn line(&self) -> String {
        match self {
            Activity::Browsing => "Browsing clips".into(),
            // Discord shows at most 128 characters.
            Activity::Recording(what) => format!("Clipping {what}").chars().take(128).collect(),
            Activity::Editing => "Editing a clip".into(),
        }
    }
}

/// Keeps the Discord status in step with what the app asks for. All Discord traffic runs on
/// its own thread, so a slow or missing Discord never holds up the window.
pub struct Presence {
    tx: Sender<Option<Activity>>,
    sent: Option<Option<Activity>>,
}

impl Presence {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("discord-status".into()).spawn(move || run(&rx));
        Presence { tx, sent: None }
    }

    /// Show `activity`, or clear the status with None. Cheap to call every frame.
    pub fn set(&mut self, activity: Option<Activity>) {
        if self.sent.as_ref() != Some(&activity) {
            self.sent = Some(activity.clone());
            let _ = self.tx.send(activity);
        }
    }
}

fn run(rx: &Receiver<Option<Activity>>) {
    let started = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs());
    let mut wanted = None;
    let mut discord: Option<Box<dyn Stream>> = None;
    let mut shown: Option<(Activity, Instant)> = None;
    let mut next_try = Instant::now();
    loop {
        match rx.recv_timeout(RETRY) {
            Ok(activity) => wanted = rx.try_iter().last().unwrap_or(activity),
            Err(RecvTimeoutError::Timeout) => {}
            // The app has quit. Closing the connection makes Discord drop the status.
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some(activity) = &wanted else {
            if let Some(mut stream) = discord.take() {
                let _ = command(&mut stream, json!({ "pid": std::process::id() }));
            }
            shown = None;
            continue;
        };
        if discord.is_none() && Instant::now() >= next_try {
            discord = open();
            next_try = Instant::now() + RETRY;
            shown = None;
        }
        let Some(stream) = &mut discord else { continue };
        if shown.as_ref().is_none_or(|(on, at)| on != activity || at.elapsed() >= REFRESH) {
            let args = json!({ "pid": std::process::id(), "activity": status(activity, started) });
            match command(stream, args) {
                Ok(()) => shown = Some((activity.clone(), Instant::now())),
                Err(e) => {
                    log(&format!("status not shown: {e}"));
                    discord = None;
                    shown = None;
                }
            }
        }
    }
}

fn status(activity: &Activity, started: u64) -> Value {
    json!({
        "type": 0,
        "details": activity.line(),
        "state": "Free game clipper for Linux and Windows",
        "timestamps": { "start": started },
        "assets": { "large_image": ART, "large_text": "MimiClip" },
        "buttons": [
            { "label": "Get MimiClip", "url": WEBSITE },
            { "label": "View on GitHub", "url": GITHUB },
        ],
    })
}

/// Written only with Settings › Advanced › Detailed logging (or MIMICLIP_DEBUG).
fn log(message: &str) {
    if crate::recorder::debug() {
        eprintln!("[discord] {message}");
    }
}

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// Connects to Discord and introduces MimiClip, or None if Discord isn't running or says no.
fn open() -> Option<Box<dyn Stream>> {
    let mut stream = connect()?;
    write_frame(&mut stream, HANDSHAKE, &json!({ "v": 1, "client_id": APP_ID })).ok()?;
    match read_frame(&mut stream) {
        Ok((FRAME, reply)) if reply["evt"] == "READY" => Some(stream),
        Ok((_, reply)) => {
            log(&format!("Discord refused the status: {reply}"));
            None
        }
        Err(_) => None,
    }
}

/// Sends SET_ACTIVITY and waits for Discord's answer, replying to any pings on the way.
fn command(stream: &mut Box<dyn Stream>, args: Value) -> Result<(), String> {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_nanos()).to_string();
    let request = json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce });
    write_frame(stream, FRAME, &request).map_err(|e| e.to_string())?;
    loop {
        match read_frame(stream).map_err(|e| e.to_string())? {
            (PING, body) => write_frame(stream, PONG, &body).map_err(|e| e.to_string())?,
            (FRAME, reply) if reply["nonce"] == nonce.as_str() => {
                return if reply["evt"] == "ERROR" { Err(reply["data"]["message"].to_string()) } else { Ok(()) };
            }
            (FRAME, _) => {}
            (op, reply) => return Err(format!("Discord closed the connection (op {op}): {reply}")),
        }
    }
}

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const PING: u32 = 3;
const PONG: u32 = 4;

#[cfg(unix)]
fn connect() -> Option<Box<dyn Stream>> {
    socket_paths().into_iter().find_map(|path| {
        let stream = std::os::unix::net::UnixStream::connect(path).ok()?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        Some(Box::new(stream) as Box<dyn Stream>)
    })
}

/// Where Discord may have put its socket: the regular, Flatpak and Snap builds.
#[cfg(unix)]
fn socket_paths() -> Vec<std::path::PathBuf> {
    let mut folders: Vec<std::path::PathBuf> =
        ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().filter_map(std::env::var_os).map(Into::into).collect();
    folders.push("/tmp".into());
    let mut paths = Vec::new();
    for folder in &folders {
        for sub in ["", "app/com.discordapp.Discord", ".flatpak/com.discordapp.Discord/xdg-run", "snap.discord"] {
            for n in 0..10 {
                paths.push(folder.join(sub).join(format!("discord-ipc-{n}")));
            }
        }
    }
    paths
}

#[cfg(windows)]
fn connect() -> Option<Box<dyn Stream>> {
    (0..10).find_map(|n| {
        let pipe = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")).ok()?;
        Some(Box::new(pipe) as Box<dyn Stream>)
    })
}

#[cfg(not(any(unix, windows)))]
fn connect() -> Option<Box<dyn Stream>> {
    None
}

fn write_frame(stream: &mut Box<dyn Stream>, op: u32, body: &Value) -> std::io::Result<()> {
    stream.write_all(&frame(op, body))?;
    stream.flush()
}

fn frame(op: u32, body: &Value) -> Vec<u8> {
    let payload = body.to_string().into_bytes();
    let mut out = Vec::with_capacity(payload.len() + 8);
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&u32::try_from(payload.len()).unwrap_or(u32::MAX).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

fn read_frame(stream: &mut Box<dyn Stream>) -> std::io::Result<(u32, Value)> {
    let mut head = [0u8; 8];
    stream.read_exact(&mut head)?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if length > 1 << 20 {
        return Err(std::io::Error::other("Discord sent an oversized message"));
    }
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body)?;
    Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shows the status on the Discord app running on this computer for a few seconds, then
    /// clears it. Run by hand: cargo test --bin mimiclip live_discord -- --ignored --nocapture
    #[test]
    #[ignore = "needs the Discord app running"]
    fn live_discord() {
        let mut stream = open().expect("Discord isn't running, or it refused MimiClip's application ID");
        let started = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let nonce = "live-test";
        let args = json!({ "pid": std::process::id(), "activity": status(&Activity::Recording("VALORANT".into()), started) });
        write_frame(&mut stream, FRAME, &json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce })).unwrap();
        let (_, reply) = read_frame(&mut stream).unwrap();
        println!("Discord answered: {reply}");
        assert_ne!(reply["evt"], "ERROR", "Discord rejected the status");
        std::thread::sleep(Duration::from_secs(8));
        command(&mut stream, json!({ "pid": std::process::id() })).expect("clearing the status");
    }

    /// The app's own path: the background thread shows each activity, then clears it when
    /// the setting is turned off. Errors are printed with MIMICLIP_DEBUG=1.
    #[test]
    #[ignore = "needs the Discord app running"]
    fn live_discord_through_presence() {
        let mut presence = Presence::new();
        let clipping = |what: &str| Activity::Recording(what.into());
        for activity in [Activity::Browsing, clipping("VALORANT"), clipping("Desktop"), Activity::Editing] {
            presence.set(Some(activity));
            std::thread::sleep(Duration::from_secs(4));
        }
        presence.set(None);
        std::thread::sleep(Duration::from_secs(2));
    }

    #[test]
    fn frames_are_op_then_length_then_json() {
        let bytes = frame(1, &json!({ "a": 1 }));
        assert_eq!(&bytes[..8], &[1, 0, 0, 0, 7, 0, 0, 0]);
        assert_eq!(&bytes[8..], br#"{"a":1}"#);
    }

    #[test]
    fn status_has_both_links_within_discord_limits() {
        let long = Activity::Recording("A game with a very long name ".repeat(10));
        assert_eq!(long.line().chars().count(), 128, "cut to fit");
        assert_eq!(Activity::Recording("VALORANT".into()).line(), "Clipping VALORANT");
        for activity in [Activity::Browsing, Activity::Recording("Desktop".into()), long, Activity::Editing] {
            let status = status(&activity, 100);
            assert_eq!(status["details"], activity.line());
            assert_eq!(status["timestamps"]["start"], 100);
            let buttons = status["buttons"].as_array().unwrap();
            assert_eq!(buttons.len(), 2);
            for button in buttons {
                assert!(button["label"].as_str().unwrap().chars().count() <= 32);
                assert!(button["url"].as_str().unwrap().starts_with("https://"));
            }
            for field in ["details", "state"] {
                assert!((2..=128).contains(&status[field].as_str().unwrap().chars().count()));
            }
        }
    }

    /// Plays Discord's side of the conversation on a real Unix socket, the way Linux Discord
    /// does, and checks MimiClip's handshake, status, ping reply and clearing.
    #[cfg(unix)]
    #[test]
    fn talks_to_a_discord_socket() {
        use std::os::unix::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("mimiclip-presence-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let listener = UnixListener::bind(dir.join("discord-ipc-0")).unwrap();
        // SAFETY: tests in this module don't read the environment from other threads.
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", &dir) };

        let discord = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            let mut stream: Box<dyn Stream> = Box::new(socket);
            let (op, hello) = read_frame(&mut stream).unwrap();
            assert_eq!((op, hello["client_id"].as_str()), (HANDSHAKE, Some(APP_ID)));
            write_frame(&mut stream, FRAME, &json!({ "cmd": "DISPATCH", "evt": "READY" })).unwrap();
            let mut seen = Vec::new();
            for _ in 0..2 {
                let (_, request) = read_frame(&mut stream).unwrap();
                if seen.is_empty() {
                    write_frame(&mut stream, PING, &json!({ "n": 1 })).unwrap();
                    assert_eq!(read_frame(&mut stream).unwrap().0, PONG);
                }
                let reply = json!({ "cmd": "SET_ACTIVITY", "nonce": request["nonce"], "data": {} });
                write_frame(&mut stream, FRAME, &reply).unwrap();
                seen.push(request);
            }
            seen
        });

        let mut presence = Presence::new();
        presence.set(Some(Activity::Recording("Desktop".into())));
        std::thread::sleep(Duration::from_millis(300));
        presence.set(None);
        let seen = discord.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(seen[0]["cmd"], "SET_ACTIVITY");
        assert_eq!(seen[0]["args"]["activity"]["details"], "Clipping Desktop");
        assert_eq!(seen[0]["args"]["activity"]["buttons"][1]["url"], GITHUB);
        assert!(seen[1]["args"].get("activity").is_none(), "turning it off clears the status");
    }
}
