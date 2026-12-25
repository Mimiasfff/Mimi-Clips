#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod account;
mod app;
#[cfg(windows)]
#[path = "windows/audio.rs"]
mod audio;
mod captions;
mod config;
mod controller;
#[cfg(windows)]
#[path = "windows/desktop.rs"]
mod desktop;
mod diagnostics;
mod discord_post;
#[cfg_attr(windows, path = "windows/dnd.rs")]
mod dnd;
mod editor;
mod effects;
mod encoders;
mod export;
#[cfg(windows)]
mod eyes;
mod fonts;
mod full;
mod game;
mod gameicon;
#[cfg(unix)]
mod gpu;
mod hdr;
#[cfg_attr(windows, path = "windows/hello.rs")]
mod hello;
mod hide;
mod hold;
#[cfg_attr(windows, path = "windows/hotkeys.rs")]
mod hotkeys;
mod icons;
mod image_overlay;
mod importer;
mod keep;
mod library;
mod loud;
mod media;
mod mix;
mod moments;
mod net;
mod overlay;
mod phone;
mod played;
mod presence;
mod presses;
mod process;
#[cfg_attr(windows, path = "windows/recorder.rs")]
mod recorder;
mod setup;
mod shortcut;
mod shrink;
mod social;
mod speech;
mod streaming;
mod theme;
mod themes;
mod tray;
mod uninstall;
mod updater;
mod updates;
mod webcam;
mod words;

use eframe::egui;

const HELP: &str = "MimiClip – a lightweight game clipper

USAGE:
    mimiclip            open MimiClip (or focus the running one)
    mimiclip save       save a clip from the running replay buffer
    mimiclip save-short save a short clip (the last 15 s by default)
    mimiclip mark       mark this moment (shows up on the clip's timeline)
    mimiclip screenshot take a screenshot
    mimiclip session    start or stop recording a session
    mimiclip toggle     start / stop the replay buffer
    mimiclip show       bring the window to the front
    mimiclip quit       stop recording and close MimiClip completely
    mimiclip encoders   list the video encoders that work on this PC
    mimiclip --background
                        start in the tray (used for launching at login)
";

fn main() -> eframe::Result {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        Some("-h" | "--help" | "help") => {
            print!("{HELP}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("mimiclip {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("encoders") => {
            let list = encoders::detect();
            if list.is_empty() {
                println!("No working encoders found (is ffmpeg installed?)");
            }
            for e in list {
                println!("{:<40} {}", e.label(), e.key());
            }
            return Ok(());
        }
        Some(cmd @ ("save" | "save-short" | "mark" | "toggle" | "show" | "screenshot" | "session" | "quit")) => {
            let req = if cmd == "show" { hotkeys::show_request() } else { cmd.to_string() };
            if !hotkeys::send(&req) {
                eprintln!("MimiClip isn't running.");
                std::process::exit(1);
            }
            return Ok(());
        }
        Some("--background") => {
            if hotkeys::send("noop") {
                return Ok(());
            }
            app::START_IN_BACKGROUND.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        Some(other) => {
            eprintln!("Unknown command `{other}`.\n\n{HELP}");
            std::process::exit(2);
        }
        None => {}
    }

    if hotkeys::send(&hotkeys::show_request()) {
        return Ok(());
    }

    #[cfg(windows)]
    if hotkeys::updating() {
        return Ok(());
    }
    #[cfg(windows)]
    let Some(_instance) = hotkeys::claim_instance() else {
        return Ok(());
    };
    diagnostics::init();
    let icon = image::load_from_memory(app::KITTY_PNG).ok().map(|i| {
        let i = i.to_rgba8();
        egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut vp = egui::ViewportBuilder::default()
        .with_title("MimiClip")
        .with_app_id(hotkeys::APP_ID)
        .with_inner_size([1320.0, 840.0])
        .with_min_inner_size([980.0, 640.0]);
    #[cfg(debug_assertions)]
    if std::env::var_os("MIMICLIP_SCREENSHOT").is_some() {
        vp = vp.with_active(false);
    }
    #[cfg(debug_assertions)]
    if let Some((w, h)) =
        std::env::var("MIMICLIP_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
    {
        vp = vp.with_inner_size([w, h]);
    }
    if let Some(icon) = icon {
        vp = vp.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport: vp, ..Default::default() };
    let result = eframe::run_native("MimiClip", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))));
    if result.is_err() {
        diagnostics::error("App", "Native window or graphics runtime failed");
        diagnostics::flush();
    }
    result
}
