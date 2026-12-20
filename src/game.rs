//! Guess which game is running so clips get tagged like GG does.
//!
//! Looks at the user's processes for, in order: a Steam game (`SteamAppId`
//! plus a `steamapps/common/<Game>` path), any Windows `.exe` run through
//! Wine / Proton (Lutris, Heroic, Bottles …), or a few native launchers.
//! Falls back to "Desktop".

#[cfg(unix)]
use std::collections::HashMap;
#[cfg(unix)]
use std::fs;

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
    "reaper.exe",
    "pv-bwrap",
    "srt-bwrap",
    "steam-runtime-launcher-service",
    "proton",
    "pressure-vessel-wrap",
];

#[cfg(windows)]
pub fn detect() -> String {
    let Some(path) = crate::desktop::foreground() else { return "Desktop".into() };
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else { return "Desktop".into() };
    if IGNORE_EXE.contains(&name.to_lowercase().as_str()) || name.eq_ignore_ascii_case("mimiclip.exe") {
        return "Desktop".into();
    }
    for dir in path.ancestors().skip(1) {
        if dir.parent().and_then(|p| p.file_name()).is_some_and(|s| s.eq_ignore_ascii_case("common"))
            && let Some(title) = dir.file_name()
        {
            return title.to_string_lossy().into_owned();
        }
    }
    prettify(&path.file_stem().unwrap_or_default().to_string_lossy())
}

#[cfg(unix)]
pub fn detect() -> String {
    // Candidates are ranked by resident memory: the game is almost always
    // the biggest process, launchers and updaters are small.
    let mut steam_votes: HashMap<String, u64> = HashMap::new();
    let mut wine_exe: Option<(u64, String)> = None;
    let uid = unsafe { libc::getuid() };

    let Ok(rd) = fs::read_dir("/proc") else { return "Desktop".into() };
    for entry in rd.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().filter(|s| s.bytes().all(|b| b.is_ascii_digit())) else { continue };
        let base = format!("/proc/{pid}");
        // Only our own processes.
        let owned = fs::read_to_string(format!("{base}/status"))
            .ok()
            .and_then(|s| s.lines().find(|l| l.starts_with("Uid:")).map(std::string::ToString::to_string))
            .and_then(|l| l.split_whitespace().nth(1).and_then(|u| u.parse::<u32>().ok()))
            .is_some_and(|u| u == uid);
        if !owned {
            continue;
        }
        let Ok(cmd) = fs::read(format!("{base}/cmdline")) else { continue };
        let args: Vec<String> = cmd.split(|b| *b == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
        if args.is_empty() {
            continue;
        }
        let joined = args.join(" ");
        let rss = fs::read_to_string(format!("{base}/statm"))
            .ok()
            .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()))
            .unwrap_or(0)
            * 4096;

        if let Some(idx) = joined.find("steamapps/common/") {
            let rest = &joined[idx + "steamapps/common/".len()..];
            let game = rest.split('/').next().unwrap_or("").trim();
            if !game.is_empty() && !game.starts_with("Proton") && !game.starts_with("SteamLinuxRuntime") && !game.starts_with("Steamworks")
            {
                let e = steam_votes.entry(game.to_string()).or_default();
                *e = (*e).max(rss);
            }
            continue;
        }

        // Wine / Proton exe outside Steam.
        for a in &args {
            let lower = a.to_lowercase().replace('\\', "/");
            if lower.ends_with(".exe") {
                let file = a.rsplit(['/', '\\']).next().unwrap_or(a);
                let fl = file.to_lowercase();
                let junk = IGNORE_EXE.contains(&fl.as_str())
                    || lower.contains("c:/windows/")
                    || ["update", "launcher", "helper", "crash", "install", "setup", "service", "redist", "webview", "overlay"]
                        .iter()
                        .any(|w| fl.contains(w));
                // Real games are big; tiny Wine processes are background tools.
                if !junk && rss > 150 * 1024 * 1024 && wine_exe.as_ref().is_none_or(|(r, _)| rss > *r) {
                    wine_exe = Some((rss, file[..file.len() - 4].to_string()));
                }
                break;
            }
        }
    }

    if let Some((g, _)) = steam_votes.into_iter().max_by_key(|(_, v)| *v) {
        return g;
    }
    if let Some((_, e)) = wine_exe {
        return prettify(&e);
    }
    "Desktop".into()
}

fn prettify(s: &str) -> String {
    let s = s.trim_end_matches("-Win64-Shipping").trim_end_matches("_x64").trim_end_matches("64").replace(['_', '-'], " ");
    s.trim().to_string()
}

/// Make a string safe to use as a file/folder name.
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

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn filenames_are_safe() {
        assert_eq!(super::sanitize("con.mp4"), "_con.mp4");
        assert_eq!(super::sanitize(".."), "Clip");
        assert_eq!(super::sanitize("Level:1?*."), "Level 1");
    }
}
