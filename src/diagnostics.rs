use crate::hold::Hold;
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, SyncSender},
    },
    time::Duration,
};

pub const LIMIT: usize = 4096;
const FILE_LIMIT: usize = 1024 * 1024;
pub const BUILD: &str = match option_env!("MIMICLIP_BUILD") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Detail,
    Warn,
    Error,
}
impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Detail => "TRACE",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}
#[derive(Clone)]
pub struct Entry {
    pub level: Level,
    pub line: Arc<str>,
}
#[derive(Default)]
struct History {
    lines: VecDeque<Entry>,
    sequence: u64,
}
impl History {
    fn push(&mut self, entry: Entry) {
        if self.lines.len() == LIMIT {
            self.lines.pop_front();
        }
        self.lines.push_back(entry);
        self.sequence += 1;
    }
}
enum Job {
    Line(Arc<str>),
    Flush(mpsc::Sender<()>),
}
static HISTORY: Mutex<History> = Mutex::new(History { lines: VecDeque::new(), sequence: 0 });
static DISK: OnceLock<SyncSender<Job>> = OnceLock::new();
static MISSED: AtomicU64 = AtomicU64::new(0);
static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn folder() -> PathBuf {
    crate::config::cache_dir().join("logs")
}
fn rotate(dir: &Path) -> io::Result<File> {
    fs::create_dir_all(dir)?;
    let path = dir.join("current.log");
    if path.metadata().is_ok_and(|m| m.len() > 0) {
        fs::rename(&path, dir.join("previous.log"))?;
    }
    File::create(path)
}

pub fn init() {
    let dir = folder();
    let (tx, rx) = mpsc::sync_channel(256);
    if DISK.set(tx).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("diagnostics".into()).spawn(move || {
        let mut file = rotate(&dir);
        let mut size = 0;
        for job in rx {
            match job {
                Job::Line(line) => {
                    if size + line.len() + 1 > FILE_LIMIT {
                        drop(file);
                        file = rotate(&dir);
                        size = 0;
                    }
                    if let Ok(f) = &mut file
                        && writeln!(f, "{line}").is_ok()
                    {
                        size += line.len() + 1;
                    } else {
                        MISSED.fetch_add(1, Ordering::Relaxed);
                    }
                }
                Job::Flush(done) => {
                    let _ = done.send(());
                }
            }
        }
    });
    ENABLED.store(true, Ordering::Relaxed);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        if std::thread::current().name() == Some(crate::themes::store::TRYING) {
            return;
        }
        if let Some(loc) = panic.location() {
            let file = Path::new(loc.file()).file_name().unwrap_or_default().to_string_lossy();
            error("Crash", format!("Panic at {file} line {}", loc.line()));
        } else {
            error("Crash", "Panic at unknown location");
        }
        flush();
        hook(panic);
    }));
    info("App", format!("MimiClip {BUILD} | {} {}", std::env::consts::OS, std::env::consts::ARCH));
}

pub fn flush() {
    let (tx, rx) = mpsc::channel();
    if let Some(disk) = DISK.get()
        && disk.try_send(Job::Flush(tx)).is_ok()
    {
        let _ = rx.recv_timeout(Duration::from_millis(500));
    }
}

pub fn missed() -> u64 {
    MISSED.load(Ordering::Relaxed)
}
pub fn snapshot(since: u64) -> Option<(u64, Vec<Entry>)> {
    let h = HISTORY.hold();
    (h.sequence != since).then(|| (h.sequence, h.lines.iter().cloned().collect()))
}
fn clean(s: &str) -> String {
    if s.contains(['\\', '/', '@']) || s.to_ascii_lowercase().contains("token=") {
        return "[private detail omitted]".into();
    }
    s.chars().take(360).map(|c| if c.is_control() { ' ' } else { c }).collect()
}
fn record(level: Level, category: &'static str, message: &str) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let line: Arc<str> =
        format!("{}  {:5}  {:9}  {}", jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S%.3f"), level.name(), category, clean(message))
            .into();
    let mut h = HISTORY.hold();
    h.push(Entry { level, line: line.clone() });
    if let Some(disk) = DISK.get()
        && disk.try_send(Job::Line(line)).is_err()
    {
        MISSED.fetch_add(1, Ordering::Relaxed);
    }
}
pub fn info(area: &'static str, msg: impl AsRef<str>) {
    record(Level::Info, area, msg.as_ref());
}
pub fn detail(area: &'static str, msg: impl AsRef<str>) {
    record(Level::Detail, area, msg.as_ref());
}
pub fn warn(area: &'static str, msg: impl AsRef<str>) {
    record(Level::Warn, area, msg.as_ref());
}
pub fn error(area: &'static str, msg: impl AsRef<str>) {
    record(Level::Error, area, msg.as_ref());
}

pub fn failure(s: &str) -> &'static str {
    let lower = s.to_ascii_lowercase();
    for (needle, reason) in [
        ("nvcuda", "NVIDIA CUDA runtime unavailable"),
        ("nvencodeapi", "NVENC driver unavailable"),
        ("required nvenc api", "NVENC driver API mismatch"),
        ("no capable devices", "No compatible device"),
        ("no device", "Device unavailable"),
        ("permission denied", "Permission denied"),
        ("access is denied", "Access denied"),
        ("no space", "Insufficient disk space"),
        ("disk full", "Insufficient disk space"),
        ("device lost", "Device lost"),
        ("display unavailable", "Display unavailable"),
        ("invalid argument", "Invalid argument"),
        ("out of memory", "Out of memory"),
        ("not supported", "Unsupported option or hardware"),
        ("error while opening encoder", "Encoder initialization failed"),
        ("filter", "Filter graph error"),
        ("nothing was written", "Encoder produced no output"),
        ("timed out", "Timed out"),
        ("empty", "Replay buffer empty"),
        ("cancel", "Cancelled"),
        ("could not start ffmpeg", "FFmpeg launch failed"),
    ] {
        if lower.contains(needle) {
            return reason;
        }
    }
    "Unclassified error"
}

pub fn report(lines: &[Entry], total: u64) -> String {
    let mut data = format!(
        "MimiClip {BUILD} | {} {} | {} latest of {total} events | local time\r\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        lines.len()
    );
    for e in lines {
        data.push_str(&e.line);
        data.push_str("\r\n");
    }
    data
}

#[cfg(windows)]
#[path = "windows/specs.rs"]
mod specs;

fn export_report(entries: &[Entry], total: u64, include_specs: bool, collect: impl FnOnce() -> String) -> String {
    let mut data = report(entries, total);
    if include_specs {
        data.push_str("\r\n[System specifications - included by user]\r\n");
        data.push_str(&collect());
    }
    data
}

pub fn this_pc() -> String {
    #[cfg(windows)]
    let system: Vec<String> =
        specs::collect().lines().filter(|l| l.starts_with("Windows") || l.starts_with("GPU")).map(str::to_string).collect();
    #[cfg(not(windows))]
    let system = {
        let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
        let name = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"');
        [format!("{}, {}", clean(name), if crate::config::is_wayland() { "Wayland" } else { "X11" })]
    };
    format!("MimiClip {BUILD}\n{}", system.join("\n"))
}

pub fn save(path: &Path, entries: &[Entry], total: u64, include_specs: bool) -> io::Result<()> {
    #[cfg(windows)]
    let collect = specs::collect;
    #[cfg(not(windows))]
    let collect = String::new;
    fs::write(path, export_report(entries, total, include_specs, collect))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_log_keeps_newest_and_reports_total() {
        let mut h = History::default();
        for i in 0..LIMIT + 8 {
            h.push(Entry { level: Level::Info, line: i.to_string().into() });
        }
        assert_eq!(h.lines.len(), LIMIT);
        assert_eq!(&*h.lines[0].line, "8");
        let data = report(h.lines.make_contiguous(), (LIMIT + 8) as u64);
        assert!(data.contains("4096 latest of 4104"));
        assert!(data.ends_with("4103\r\n"));
    }
    #[test]
    fn hardware_is_only_queried_for_the_selected_export() {
        let normal = export_report(&[], 0, false, || panic!("unexpected hardware read"));
        let opted_in = export_report(&[], 0, true, || "Sample CPU".into());
        assert!(opted_in.contains("Sample CPU"));
        assert!(!normal.contains("specifications"));
        assert_eq!(normal, export_report(&[], 0, false, || panic!("consent leaked")));
    }
    #[test]
    fn specs_are_separate_from_the_log_and_not_kept_for_next_export() {
        let lines = [Entry { level: Level::Info, line: "Recording active".into() }];
        let sample = "Windows build 123\r\nCPU  Example\r\nGPU  Example\r\n";
        let with_specs = export_report(&lines, 1, true, || sample.into());
        let log_only = export_report(&lines, 1, false, || panic!("must not collect"));
        assert_eq!(log_only, report(&lines, 1));
        assert!(with_specs.starts_with(&log_only));
        assert!(with_specs.ends_with(sample));
        assert!(!log_only.contains("Example"));
    }
    #[test]
    fn private_input_is_not_echoed() {
        for s in [r"C:\Users\tester\private clip.mp4", "//server/private", "user@site", "token=secret"] {
            assert!(!clean(s).contains(s));
            assert_eq!(failure(s), "Unclassified error");
        }
        assert_eq!(clean("a\r\nb"), "a  b");
        assert_eq!(failure("cannot load nvcuda.dll"), "NVIDIA CUDA runtime unavailable");
    }
    #[cfg(windows)]
    #[test]
    fn rotation_and_save_preserve_last_session() {
        let dir = tempfile::tempdir().unwrap();
        for n in 1..=3 {
            writeln!(rotate(dir.path()).unwrap(), "{n}").unwrap();
        }
        assert_eq!(fs::read_to_string(dir.path().join("previous.log")).unwrap(), "2\n");
        let path = dir.path().join("tester report.log");
        save(&path, &[Entry { level: Level::Info, line: "GPU ready".into() }], 1, false).unwrap();
        assert!(fs::read_to_string(path).unwrap().ends_with("GPU ready\r\n"));
        assert!(save(dir.path(), &[], 0, false).is_err());
    }
}
