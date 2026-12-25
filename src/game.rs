use crate::config::CustomGame;
use crate::gameicon::IconSrc;
use crate::hold::Hold;
#[cfg(unix)]
use std::collections::HashMap;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DESKTOP: &str = "Desktop";

const IGNORE_EXE: &[&str] = &[
    "wineserver",
    "wine",
    "wine64",
    "wine-preloader",
    "wine64-preloader",
    "explorer.exe",
    "services.exe",
    "winedevice.exe",
    "plugplay.exe",
    "svchost.exe",
    "rpcss.exe",
    "steam.exe",
    "conhost.exe",
    "start.exe",
    "steamwebhelper.exe",
    "tabtip.exe",
    "rundll32.exe",
    "winemenubuilder.exe",
    "cmd.exe",
    "crashpad_handler.exe",
    "eosoverlayrenderer-win64-shipping.exe",
    "unitycrashhandler64.exe",
    "easyanticheat.exe",
    "easyanticheat_eos.exe",
    "galaxyclient.exe",
    "epicgameslauncher.exe",
    "eadesktop.exe",
    "ubisoftconnect.exe",
    "battle.net.exe",
    "rockstarservice.exe",
    "launcher.exe",
    "socialclubhelper.exe",
    "msedgewebview2.exe",
    "iexplore.exe",
];

#[cfg(unix)]
const JUNK_WORDS: &[&str] = &["update", "launcher", "helper", "crash", "install", "setup", "service", "redist", "webview", "overlay"];

const NOT_GAMES: &[&str] = &[
    "kwin",
    "xwayland",
    "xorg",
    "plasmashell",
    "gnome-shell",
    "mutter",
    "gamescope",
    "firefox",
    "librewolf",
    "floorp",
    "zen",
    "chrome",
    "chromium",
    "brave",
    "vivaldi",
    "opera",
    "msedge",
    "electron",
    "discord",
    "vesktop",
    "webcord",
    "legcord",
    "steam",
    "spotify",
    "code",
    "codium",
    "obs",
    "gpu-screen-recorder",
    "gsr-",
    "mimiclip",
    "krunner",
    "systemsettings",
    "dolphin",
    "konsole",
    "yakuake",
    "kitty",
    "alacritty",
    "wezterm",
    "foot",
    "ghostty",
    "mpv",
    "vlc",
    "celluloid",
    "haruna",
    "totem",
    "xdg-desktop-portal",
    "ksmserver",
    "kded",
    "baloo",
    "nautilus",
    "thunderbird",
    "telegram",
    "signal",
    "element",
    "slack",
    "zoom",
    "blender",
    "krita",
    "gimp",
    "inkscape",
    "kdenlive",
    "resolve",
    "lact",
    "corectrl",
    "claude",
    "chatgpt",
    "obsidian",
    "notion",
    "teams",
    "whatsapp",
    "zapzap",
    "bitwarden",
    "1password",
    "joplin",
    "cursor",
    "zed",
    "vscode",
    "kate",
    "okular",
    "gwenview",
    "spectacle",
    "lutris",
    "heroic",
    "bottles",
    "prismlauncher",
    "itch",
];

#[cfg(unix)]
#[derive(Clone, Debug, Default)]
struct Proc {
    pid: u32,
    args: Vec<String>,
    exe: String,
    rss: u64,
    gpu_ns: Option<u64>,
}

#[cfg(unix)]
fn own_pids() -> Vec<u32> {
    let uid = unsafe { libc::getuid() };
    let Ok(rd) = fs::read_dir("/proc") else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()))
        .filter(|pid| {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(format!("/proc/{pid}")).is_ok_and(|m| m.uid() == uid)
        })
        .collect()
}

#[cfg(unix)]
fn gpu_ns(pid: u32) -> Option<u64> {
    let dir = format!("/proc/{pid}/fd");
    let mut clients: HashMap<String, u64> = HashMap::new();
    for e in fs::read_dir(&dir).ok()?.flatten() {
        let Ok(target) = fs::read_link(e.path()) else { continue };
        if !target.starts_with("/dev/dri") {
            continue;
        }
        let Ok(info) = fs::read_to_string(format!("/proc/{pid}/fdinfo/{}", e.file_name().to_string_lossy())) else { continue };
        let mut id = None;
        let mut ns = None;
        for l in info.lines() {
            if let Some(v) = l.strip_prefix("drm-client-id:") {
                id = Some(v.trim().to_string());
            } else if let Some(v) = l.strip_prefix("drm-engine-gfx:") {
                ns = v.trim().trim_end_matches("ns").trim().parse::<u64>().ok();
            }
        }
        if let (Some(id), Some(ns)) = (id, ns) {
            clients.insert(id, ns);
        }
    }
    if clients.is_empty() { None } else { Some(clients.values().sum()) }
}

#[cfg(unix)]
fn read_proc(pid: u32, with_gpu: bool) -> Option<Proc> {
    let base = format!("/proc/{pid}");
    let cmd = fs::read(format!("{base}/cmdline")).ok()?;
    let args: Vec<String> = cmd.split(|b| *b == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
    if args.is_empty() {
        return None;
    }
    let exe = fs::read_link(format!("{base}/exe"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase().trim_end_matches(" (deleted)").to_string()))
        .unwrap_or_else(|| args[0].rsplit(['/', '\\']).next().unwrap_or("").to_lowercase());
    let rss = fs::read_to_string(format!("{base}/statm"))
        .ok()
        .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()))
        .unwrap_or(0)
        * 4096;
    Some(Proc { pid, args, exe, rss, gpu_ns: if with_gpu { gpu_ns(pid) } else { None } })
}

#[cfg(unix)]
fn snapshot(gpu_for: impl Fn(u32) -> bool) -> Vec<Proc> {
    own_pids().into_iter().filter_map(|p| read_proc(p, gpu_for(p))).collect()
}

#[cfg(unix)]
fn environ(pid: u32) -> Vec<(String, String)> {
    fs::read(format!("/proc/{pid}/environ"))
        .map(|b| {
            b.split(|c| *c == 0)
                .filter_map(|kv| {
                    let s = String::from_utf8_lossy(kv);
                    s.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn steam_folders() -> Vec<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(pretend) = std::env::var_os("MIMICLIP_STEAM") {
        return vec![pretend.into()];
    }
    #[cfg(unix)]
    let found = [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"]
        .iter()
        .map(|p| dirs::home_dir().unwrap_or_default().join(p))
        .collect();
    #[cfg(windows)]
    let found = crate::desktop::steam_folder().into_iter().collect();
    found
}

pub fn steam_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = steam_folders().into_iter().filter(|p| p.join("steamapps").is_dir()).collect();
    for r in roots.clone() {
        if let Ok(vdf) = fs::read_to_string(r.join("steamapps/libraryfolders.vdf")) {
            for l in vdf.lines().map(str::trim).filter(|l| l.starts_with("\"path\"")) {
                if let Some(p) = l.rsplit('"').nth(1) {
                    let p = PathBuf::from(p.replace("\\\\", std::path::MAIN_SEPARATOR_STR));
                    if !roots.contains(&p) {
                        roots.push(p);
                    }
                }
            }
        }
    }
    roots
}

pub fn steam_name(appid: &str, roots: &[PathBuf]) -> Option<String> {
    if appid.is_empty() || appid == "0" || !appid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    roots.iter().find_map(|r| {
        let acf = fs::read_to_string(r.join(format!("steamapps/appmanifest_{appid}.acf"))).ok()?;
        acf_value(&acf, "name")
    })
}

fn acf_value(acf: &str, key: &str) -> Option<String> {
    let line =
        acf.lines().map(str::trim).find(|l| l.strip_prefix('"').and_then(|l| l.strip_prefix(key)).is_some_and(|l| l.starts_with('"')))?;
    let value = line.rsplit('"').nth(1)?.trim();
    (!value.is_empty()).then(|| value.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub icon: Option<IconSrc>,
    pub sure: bool,
}

#[cfg(unix)]
fn found(name: impl Into<String>, icon: Option<IconSrc>) -> Option<Found> {
    Some(Found { name: name.into(), icon, sure: true })
}

#[cfg(unix)]
fn wine_path(p: &Proc, arg: &str) -> Option<PathBuf> {
    let unix = arg.replace('\\', "/");
    let candidates = || -> Vec<PathBuf> {
        let mut v = Vec::new();
        if unix.starts_with('/') {
            v.push(PathBuf::from(&unix));
        }
        if let Some(rest) = unix.strip_prefix("Z:").or_else(|| unix.strip_prefix("z:")) {
            v.push(PathBuf::from(rest));
        }
        if unix.len() > 2 && unix.as_bytes()[1] == b':' {
            let env = environ(p.pid);
            let prefix = env
                .iter()
                .find(|(k, _)| k == "WINEPREFIX")
                .map(|(_, v)| PathBuf::from(v))
                .or_else(|| env.iter().find(|(k, _)| k == "STEAM_COMPAT_DATA_PATH").map(|(_, v)| PathBuf::from(v).join("pfx")));
            if let Some(pre) = prefix {
                let drive = unix[..1].to_lowercase();
                v.push(pre.join(format!("drive_{drive}")).join(unix[3..].trim_start_matches('/')));
            }
        }
        if let Ok(cwd) = fs::read_link(format!("/proc/{}/cwd", p.pid)) {
            v.push(cwd.join(unix.rsplit('/').next().unwrap_or(&unix)));
        }
        v
    };
    candidates().into_iter().find(|c| c.is_file())
}

#[cfg(unix)]
fn custom_match(procs: &[Proc], custom: &[CustomGame]) -> Option<Found> {
    for c in custom {
        let want = c.file_name();
        if want.is_empty() {
            continue;
        }
        let hit = procs
            .iter()
            .any(|p| p.exe == want || p.args.iter().any(|a| a.rsplit(['/', '\\']).next().is_some_and(|f| f.eq_ignore_ascii_case(&want))));
        if hit {
            let icon = if want.ends_with(".exe") { IconSrc::Exe(c.path.clone()) } else { IconSrc::Program(want.clone()) };
            return found(&c.name, Some(icon));
        }
    }
    None
}

#[cfg(unix)]
fn is_tool_folder(game: &str) -> bool {
    game.is_empty() || game.starts_with("Proton") || game.starts_with("SteamLinuxRuntime") || game.starts_with("Steamworks")
}

#[cfg(unix)]
fn wine_exe(p: &Proc) -> Option<String> {
    let a = p.args.iter().find(|a| a.to_lowercase().ends_with(".exe"))?;
    let lower = a.to_lowercase().replace('\\', "/");
    let file = a.rsplit(['/', '\\']).next().unwrap_or(a);
    let fl = file.to_lowercase();
    let junk = IGNORE_EXE.contains(&fl.as_str()) || lower.contains("c:/windows/") || JUNK_WORDS.iter().any(|w| fl.contains(w));
    (!junk).then(|| file[..file.len() - 4].to_string())
}

#[cfg(unix)]
fn not_a_game(exe: &str) -> bool {
    NOT_GAMES.iter().any(|n| exe.starts_with(n)) || exe.ends_with(".exe") || exe.starts_with("wine") || exe.contains("preloader")
}

#[cfg(unix)]
fn native_name(p: &Proc) -> String {
    let joined = p.args.join(" ").to_lowercase();
    if p.exe.starts_with("java") && joined.contains("minecraft") {
        return "Minecraft".into();
    }
    let file = p.args[0].rsplit('/').next().unwrap_or(&p.exe);
    let file = file.strip_suffix(".x86_64").or_else(|| file.strip_suffix(".x86")).or_else(|| file.strip_suffix(".sh")).unwrap_or(file);
    let mut name = prettify(file);
    if let Some(f) = name.get_mut(0..1) {
        f.make_ascii_uppercase();
    }
    name
}

#[cfg(unix)]
fn pick(procs: &[Proc], gpu_share: &HashMap<u32, f32>, steam: &[PathBuf], custom: &[CustomGame]) -> Option<Found> {
    let share = |pid: u32| gpu_share.get(&pid).copied().unwrap_or(0.0);
    if let Some(f) = custom_match(procs, custom) {
        return Some(f);
    }

    let mut steam_votes: HashMap<String, (f32, u64)> = HashMap::new();
    for p in procs {
        let joined = p.args.join(" ");
        if let Some(id) = p.args.iter().find_map(|a| a.strip_prefix("AppId="))
            && let Some(name) = steam_name(id, steam)
        {
            return found(name, Some(IconSrc::Steam(id.to_string())));
        }
        if let Some(idx) = joined.find("steamapps/common/") {
            let game = joined[idx + "steamapps/common/".len()..].split('/').next().unwrap_or("").trim().to_string();
            if !is_tool_folder(&game) {
                let e = steam_votes.entry(game).or_default();
                *e = (e.0.max(share(p.pid)), e.1.max(p.rss));
            }
        }
    }
    if let Some((folder, _)) =
        steam_votes.iter().max_by(|a, b| (a.1.0, a.1.1).partial_cmp(&(b.1.0, b.1.1)).unwrap_or(std::cmp::Ordering::Equal))
    {
        let in_game = |p: &&Proc| p.args.iter().any(|a| a.contains(&format!("steamapps/common/{folder}")));
        let named = procs.iter().filter(in_game).find_map(|p| {
            let (_, id) = environ(p.pid).into_iter().find(|(k, _)| k == "SteamAppId" || k == "SteamGameId")?;
            steam_name(&id, steam).map(|n| (n, id))
        });
        if let Some((name, id)) = named {
            return found(name, Some(IconSrc::Steam(id)));
        }
        let exe = procs.iter().filter(in_game).find_map(|p| {
            let a = p.args.iter().find(|a| a.to_lowercase().ends_with(".exe"))?;
            wine_path(p, a)
        });
        return found(folder.clone(), exe.map(IconSrc::Exe));
    }

    let wine = procs
        .iter()
        .filter_map(|p| wine_exe(p).map(|e| (p, e)))
        .filter(|(p, _)| share(p.pid) > 0.02 || p.rss > 150 * 1024 * 1024)
        .max_by(|a, b| (share(a.0.pid), a.0.rss).partial_cmp(&(share(b.0.pid), b.0.rss)).unwrap_or(std::cmp::Ordering::Equal));
    if let Some((p, exe)) = wine {
        let env = environ(p.pid);
        if let Some((_, id)) = env.iter().find(|(k, _)| k == "SteamAppId")
            && let Some(n) = steam_name(id, steam)
        {
            return found(n, Some(IconSrc::Steam(id.clone())));
        }
        let icon = p.args.iter().find(|a| a.to_lowercase().ends_with(".exe")).and_then(|a| wine_path(p, a)).map(IconSrc::Exe);
        if let Some((_, n)) = env.iter().find(|(k, v)| k == "GAME_NAME" && !v.is_empty()) {
            return found(n.clone(), icon);
        }
        return found(prettify(&exe), icon);
    }

    let native =
        procs.iter().filter(|p| share(p.pid) >= 0.03 && !not_a_game(&p.exe)).max_by(|a, b| share(a.pid).total_cmp(&share(b.pid)))?;
    let icon = Some(IconSrc::Program(native.exe.clone()));
    let env = environ(native.pid);
    if let Some((_, n)) = env.iter().find(|(k, v)| k == "GAME_NAME" && !v.is_empty()) {
        return found(n.clone(), icon);
    }
    found(native_name(native), icon)
}

#[cfg(unix)]
pub fn detect(custom: &[CustomGame]) -> String {
    pick(&snapshot(|_| false), &HashMap::new(), &steam_roots(), custom).map_or_else(|| DESKTOP.into(), |f| f.name)
}

#[cfg(windows)]
#[path = "windows/game.rs"]
mod windows;

fn prettify(s: &str) -> String {
    let s = s.trim_end_matches("-Win64-Shipping").trim_end_matches("_x64").trim_end_matches("64").replace(['_', '-'], " ");
    s.trim().to_string()
}

pub fn sanitize(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c == '/' || c == '\\' || c == ':' || (cfg!(windows) && r#"<>"/\|?*"#.contains(c)) || c.is_control() { ' ' } else { c })
        .collect();
    let t = t.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    #[cfg(windows)]
    {
        let base = t.split('.').next().unwrap_or_default().trim_end().to_uppercase();
        if matches!(base.as_str(), "CON" | "AUX" | "NUL" | "PRN" | "CONIN$" | "CONOUT$")
            || ((base.starts_with("COM") || base.starts_with("LPT")) && base.len() == 4 && base.as_bytes()[3].is_ascii_digit())
        {
            return format!("_{t}");
        }
    }
    if t.is_empty() { "Clip".into() } else { t }
}

const EVERY: Duration = Duration::from_secs(if cfg!(windows) { 1 } else { 5 });
#[cfg(windows)]
const LOOK_AROUND: Duration = Duration::from_secs(5);
const LINGER: Duration = Duration::from_secs(120);
const CALM: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Calm(Option<Instant>);

impl Calm {
    pub fn look(&mut self, wanted: bool, playing: bool) {
        if !wanted || playing {
            self.0 = None;
        } else {
            self.0.get_or_insert_with(Instant::now);
        }
    }

    pub fn lasts(&self) -> bool {
        self.0.is_some_and(|since| since.elapsed() >= CALM)
    }
}

#[derive(Default)]
struct WatchState {
    current: Option<String>,
    sure: bool,
    open: Option<String>,
    last: Option<(String, Instant)>,
    last_game: Option<(String, Instant)>,
    rules: Arc<Rules>,
    icons: u64,
    #[cfg(any(test, debug_assertions))]
    pretend: Option<Option<String>>,
}

#[derive(Default, PartialEq)]
pub struct Rules {
    pub custom: Vec<CustomGame>,
    pub ignored: Vec<String>,
    pub used: HashSet<String>,
}

impl Rules {
    fn ignores(&self, name: &str) -> bool {
        self.ignored.iter().any(|n| n.eq_ignore_ascii_case(name))
    }

    fn is_custom(&self, name: &str) -> bool {
        self.custom.iter().any(|g| g.name == name)
    }
}

pub fn in_front(game: u32) -> bool {
    #[cfg(windows)]
    return game != 0 && crate::desktop::front_pid() == game;
    #[cfg(unix)]
    return game != 0;
}

pub struct Watch {
    pub playing: Arc<AtomicU32>,
    state: Arc<Mutex<WatchState>>,
    active: Arc<AtomicBool>,
    thread: std::thread::Thread,
}

impl Watch {
    pub fn start(ctx: eframe::egui::Context) -> Self {
        let state: Arc<Mutex<WatchState>> = Arc::default();
        let active = Arc::new(AtomicBool::new(false));
        let (s, a) = (state.clone(), active.clone());
        let playing_now = Arc::new(AtomicU32::new(0));
        let game_pid = playing_now.clone();
        let handle = std::thread::Builder::new()
            .name("game-watch".into())
            .spawn(move || {
                #[cfg(unix)]
                let steam = steam_roots();
                let mut tried_icons: HashSet<String> = HashSet::new();
                #[cfg(unix)]
                let mut prev: HashMap<u32, u64> = HashMap::new();
                #[cfg(unix)]
                let mut prev_at = Instant::now();
                #[cfg(unix)]
                let mut cycle: u32 = 0;
                #[cfg(windows)]
                let mut playing: Option<(u32, PathBuf, String)> = None;
                #[cfg(windows)]
                let (mut scout, mut looked) = (windows::Scout::default(), None::<Instant>);
                loop {
                    if !a.load(Ordering::Relaxed) {
                        #[cfg(unix)]
                        prev.clear();
                        #[cfg(windows)]
                        {
                            playing = None;
                            looked = None;
                        }
                        {
                            let mut st = s.hold();
                            (st.current, st.sure, st.open) = (None, false, None);
                        }
                        game_pid.store(0, Ordering::Relaxed);
                        std::thread::park();
                        #[cfg(unix)]
                        {
                            prev_at = Instant::now();
                        }
                        continue;
                    }
                    let rules = s.hold().rules.clone();
                    let now = Instant::now();
                    #[cfg(windows)]
                    let (hit, first) = {
                        let front = scout.front(&rules);
                        let in_front = front.as_ref().is_some_and(|(f, _)| f.sure);
                        if !in_front {
                            playing.take_if(|(pid, exe, _)| !windows::still_running(*pid, exe));
                        }
                        let mut around = None;
                        if !in_front && playing.is_none() && looked.is_none_or(|at| at.elapsed() >= LOOK_AROUND) {
                            looked = Some(now);
                            around = scout.open(&rules);
                        }
                        if let Some((Found { name, icon: Some(IconSrc::Exe(exe)), sure: true }, pid)) = around.as_ref().or(front.as_ref()) {
                            playing = Some((*pid, exe.clone(), name.clone()));
                        }
                        (front.map(|(f, _)| f), false)
                    };
                    #[cfg(unix)]
                    let (hit, first) = {
                        let full = prev.is_empty() || cycle.is_multiple_of(6);
                        cycle = cycle.wrapping_add(1);
                        let procs = snapshot(|pid| full || prev.contains_key(&pid));
                        let span = now.duration_since(prev_at).as_nanos().max(1) as f32;
                        let mut share = HashMap::new();
                        let mut next = HashMap::new();
                        for p in &procs {
                            if let Some(ns) = p.gpu_ns {
                                if let Some(old) = prev.get(&p.pid) {
                                    share.insert(p.pid, ns.saturating_sub(*old) as f32 / span);
                                }
                                next.insert(p.pid, ns);
                            }
                        }
                        let first = prev.is_empty();
                        (prev, prev_at) = (next, now);
                        let hit = if first { custom_match(&procs, &rules.custom) } else { pick(&procs, &share, &steam, &rules.custom) };
                        let hit = hit.filter(|f| rules.is_custom(&f.name) || !rules.ignores(&f.name));
                        (hit, first)
                    };
                    let mut new_icon = false;
                    if let Some(Found { name, icon: Some(src), .. }) = &hit
                        && tried_icons.insert(name.clone())
                    {
                        new_icon = crate::gameicon::ensure(name, src);
                    }
                    let sure = hit.as_ref().is_some_and(|f| f.sure);
                    let game = hit.map(|f| f.name);
                    #[cfg(windows)]
                    let open = playing.as_ref().map(|(_, _, name)| name.clone());
                    #[cfg(unix)]
                    let open = game.clone().filter(|_| sure);
                    #[cfg(windows)]
                    game_pid.store(playing.as_ref().map_or(0, |(pid, ..)| *pid), Ordering::Relaxed);
                    #[cfg(unix)]
                    game_pid.store(u32::from(sure), Ordering::Relaxed);
                    {
                        let mut st = s.hold();
                        if st.current != game || st.sure != sure || st.open != open || new_icon {
                            ctx.request_repaint();
                        }
                        if new_icon {
                            st.icons += 1;
                        }
                        if let Some(g) = &game {
                            st.last = Some((g.clone(), now));
                        }
                        if let Some(g) = &open {
                            st.last_game = Some((g.clone(), now));
                        }
                        st.open = open;
                        st.current = game;
                        st.sure = sure;
                    }
                    std::thread::park_timeout(if first { Duration::from_secs(1) } else { EVERY });
                }
            })
            .expect("spawn game watcher");
        Watch { playing: playing_now, state, active, thread: handle.thread().clone() }
    }

    pub fn set_active(&self, on: bool) {
        if self.active.swap(on, Ordering::Relaxed) != on {
            self.thread.unpark();
        }
    }

    pub fn set_rules(&self, rules: Rules) {
        let mut st = self.state.hold();
        if *st.rules != rules {
            st.rules = Arc::new(rules);
            self.thread.unpark();
        }
    }

    pub fn icon_generation(&self) -> u64 {
        self.state.hold().icons
    }

    pub fn current(&self) -> Option<String> {
        self.state.hold().current.clone()
    }

    pub fn clipping(&self) -> String {
        self.seen_within(LINGER).unwrap_or_else(|| DESKTOP.into())
    }

    fn seen_within(&self, within: Duration) -> Option<String> {
        let st = self.state.hold();
        let lingering = st.last.as_ref().filter(|(_, at)| at.elapsed() < within).map(|(g, _)| g);
        st.open.as_ref().or(st.current.as_ref()).or(lingering).cloned()
    }

    pub fn game_now(&self) -> Option<String> {
        #[cfg(any(test, debug_assertions))]
        if let Some(game) = &self.state.hold().pretend {
            return game.clone();
        }
        self.state.hold().open.clone()
    }

    #[cfg(any(all(test, windows), debug_assertions))]
    pub fn pretend(&self, game: Option<&str>) {
        self.state.hold().pretend = Some(game.map(Into::into));
    }

    pub fn game_within(&self, within: Duration) -> Option<String> {
        let st = self.state.hold();
        st.open.as_ref().or_else(|| st.last_game.as_ref().filter(|(_, at)| at.elapsed() < within).map(|(g, _)| g)).cloned()
    }

    pub fn game_last_seen(&self) -> Option<Duration> {
        let st = self.state.hold();
        if st.open.is_some() {
            return Some(Duration::ZERO);
        }
        st.last_game.as_ref().map(|(_, at)| at.elapsed())
    }

    pub fn for_clip(&self) -> String {
        if let Some(game) = self.seen_within(LINGER) {
            return game;
        }
        #[cfg(windows)]
        {
            DESKTOP.into()
        }
        #[cfg(unix)]
        {
            let rules = self.state.hold().rules.clone();
            detect(&rules.custom)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn proc(pid: u32, args: &[&str], rss_mb: u64) -> Proc {
        let exe = args[0].rsplit('/').next().unwrap().to_lowercase();
        Proc { pid, args: args.iter().map(|s| s.to_string()).collect(), exe, rss: rss_mb << 20, gpu_ns: None }
    }

    #[test]
    fn steam_names_come_from_the_manifest() {
        let dir = std::env::temp_dir().join(format!("mimiclip-steam-{}", std::process::id()));
        fs::create_dir_all(dir.join("steamapps")).unwrap();
        fs::write(
            dir.join("steamapps/appmanifest_730.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"730\"\n\t\"name\"\t\t\"Counter-Strike 2\"\n}\n",
        )
        .unwrap();
        let procs = [proc(10, &["/home/u/.local/share/Steam/ubuntu12_32/reaper", "SteamLaunch", "AppId=730", "--", "cs2"], 5)];
        assert_eq!(pick(&procs, &HashMap::new(), std::slice::from_ref(&dir), &[]).map(|f| f.name).as_deref(), Some("Counter-Strike 2"));
        let procs = [proc(11, &["/games/steamapps/common/Hades II/Hades2.exe"], 900)];
        assert_eq!(pick(&procs, &HashMap::new(), &[], &[]).map(|f| f.name).as_deref(), Some("Hades II"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn wine_games_beat_launchers_and_tools() {
        let procs = [
            proc(1, &["C:\\Program Files\\Epic\\EpicGamesLauncher.exe"], 600),
            proc(2, &["Z:\\games\\Elden Ring\\eldenring.exe"], 4000),
            proc(3, &["C:\\windows\\system32\\services.exe"], 20),
        ];
        assert_eq!(pick(&procs, &HashMap::new(), &[], &[]).map(|f| f.name).as_deref(), Some("eldenring"));
    }

    #[test]
    fn native_games_are_found_by_gpu_time_and_desktop_apps_ignored() {
        let procs = [
            proc(1, &["/usr/bin/kwin_wayland"], 300),
            proc(2, &["/usr/lib/firefox/firefox"], 900),
            proc(3, &["/home/u/Games/Celeste/Celeste.bin.x86_64"], 400),
            proc(4, &["/usr/lib/jvm/java-21/bin/java", "-cp", "minecraft.jar", "net.minecraft.client.main.Main"], 2000),
        ];
        let mut share = HashMap::from([(1, 0.30), (2, 0.20), (3, 0.25)]);
        assert_eq!(pick(&procs, &share, &[], &[]).map(|f| f.name).as_deref(), Some("Celeste.bin"));
        share.insert(4, 0.6);
        assert_eq!(pick(&procs, &share, &[], &[]).map(|f| f.name).as_deref(), Some("Minecraft"));
        assert_eq!(pick(&procs[..2], &HashMap::from([(1, 0.3), (2, 0.2)]), &[], &[]), None);
    }

    #[test]
    fn your_own_games_win() {
        let custom = [CustomGame { name: "My Indie Game".into(), path: PathBuf::from("/opt/indie/IndieGame.x86_64") }];
        let procs = [proc(1, &["/home/u/Games/Celeste/Celeste.bin.x86_64"], 400), proc(2, &["/opt/indie/IndieGame.x86_64"], 50)];
        let share = HashMap::from([(1, 0.5)]);
        let f = pick(&procs, &share, &[], &custom).unwrap();
        assert_eq!(f.name, "My Indie Game");
        assert_eq!(f.icon, Some(IconSrc::Program("indiegame.x86_64".into())));
        let custom = [CustomGame { name: "Old Game".into(), path: PathBuf::from("/games/OLDGAME.EXE") }];
        let procs = [proc(3, &["Z:\\games\\oldgame.exe"], 10)];
        assert_eq!(pick(&procs, &HashMap::new(), &[], &custom).map(|f| f.name).as_deref(), Some("Old Game"));
    }

    #[test]
    fn this_pc_can_be_scanned() {
        let me = std::process::id();
        assert!(snapshot(|_| true).iter().any(|p| p.pid == me));
    }
}
