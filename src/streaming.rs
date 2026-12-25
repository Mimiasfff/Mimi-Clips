use crate::hold::Hold;
use eframe::egui::Context;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(3);
const EXACT: [&str; 6] = ["obs", "obs32", "obs64", "obsstudio", "vmix", "vmix64"];
const STARTS: [(&str, &str); 7] = [
    ("streamlabs", "Streamlabs"),
    ("xsplit", "XSplit"),
    ("twitchstudio", "Twitch Studio"),
    ("tiktoklivestudio", "TikTok LIVE Studio"),
    ("prismlivestudio", "PRISM Live Studio"),
    ("meldstudio", "Meld Studio"),
    ("wirecast", "Wirecast"),
];
const HELPERS: [&str; 8] = ["launcher", "uninstall", "setup", "update", "helper", "service", "crash", "vcam"];

fn streams(program: &str) -> Option<&'static str> {
    let low = program.to_lowercase();
    let plain: String = low.strip_suffix(".exe").unwrap_or(&low).chars().filter(|c| c.is_alphanumeric()).collect();
    if EXACT.contains(&plain.as_str()) {
        return Some(if plain.starts_with('v') { "vMix" } else { "OBS" });
    }
    let known = STARTS.iter().find(|(start, _)| plain.starts_with(start));
    known.filter(|_| !HELPERS.iter().any(|h| plain.contains(h))).map(|(_, name)| *name)
}

#[cfg(windows)]
use crate::desktop::programs;

#[cfg(unix)]
fn programs() -> Vec<String> {
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|e| std::fs::read_to_string(e.path().join("comm")).ok()).map(|name| name.trim().to_string()).collect()
}

fn open_now() -> Option<&'static str> {
    programs().iter().find_map(|p| streams(p))
}

type Found = Arc<Mutex<Option<&'static str>>>;

pub struct Watch {
    found: Found,
    wanted: Arc<AtomicBool>,
    thread: Option<std::thread::Thread>,
}

impl Watch {
    pub fn start(ctx: Context, wanted: bool) -> Self {
        let mut watch = Watch { found: Found::default(), wanted: Arc::new(AtomicBool::new(wanted)), thread: None };
        if cfg!(test) {
            return watch;
        }
        if wanted {
            *watch.found.hold() = open_now();
        }
        let (found, wanted) = (watch.found.clone(), watch.wanted.clone());
        let look = move || {
            loop {
                if !wanted.load(Ordering::Relaxed) {
                    *found.hold() = None;
                    std::thread::park();
                    continue;
                }
                let now = open_now();
                if std::mem::replace(&mut *found.hold(), now) != now {
                    ctx.request_repaint();
                }
                std::thread::park_timeout(EVERY);
            }
        };
        watch.thread = std::thread::Builder::new().name("stream-watch".into()).spawn(look).ok().map(|h| h.thread().clone());
        watch
    }

    pub fn look(&self, wanted: bool) {
        if self.wanted.swap(wanted, Ordering::Relaxed) != wanted
            && let Some(thread) = &self.thread
        {
            thread.unpark();
        }
    }

    pub fn program(&self) -> Option<&'static str> {
        self.found.hold().filter(|_| self.wanted.load(Ordering::Relaxed))
    }

    #[cfg(all(test, windows))]
    pub fn pretend(&self, program: Option<&'static str>) {
        *self.found.hold() = program;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_programs_are_known_by_name() {
        for (program, name) in [
            ("obs64.exe", "OBS"),
            ("obs", "OBS"),
            ("Streamlabs OBS.exe", "Streamlabs"),
            ("Streamlabs Desktop.exe", "Streamlabs"),
            ("XSplit.Core.exe", "XSplit"),
            ("TikTok LIVE Studio.exe", "TikTok LIVE Studio"),
            ("PRISMLiveStudio.exe", "PRISM Live Studio"),
            ("vMix64.exe", "vMix"),
        ] {
            assert_eq!(streams(program), Some(name), "{program}");
        }
        for other in
            ["obsidian.exe", "obs-browser-page.exe", "XSplitVCam.exe", "TikTok LIVE Studio Launcher.exe", "Meld.exe", "vmixer.exe", ""]
        {
            assert_eq!(streams(other), None, "{other}");
        }
    }

    #[test]
    fn the_programs_that_run_are_listed() {
        let own = std::env::current_exe().unwrap();
        let own = own.file_name().unwrap().to_string_lossy().to_lowercase();
        let all = programs();
        assert!(all.iter().any(|p| !p.is_empty() && own.starts_with(&p.to_lowercase())), "{} programs, not {own}", all.len());
    }
}
