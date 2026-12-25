use super::Game;
use crate::config::MomentSettings;
use std::path::{Path, PathBuf};

const FILE: &str = "gamestate_integration_mimiclip.cfg";
const DOTA_DIR: &str = "gamestate_integration";
const SECTION: &str = "[TAGame.MatchStatsExporter_TA]";
const ROCKET_PORT: u16 = 49123;

#[derive(Clone, Debug, PartialEq)]
pub enum Placed {
    Ready,
    NotFound,
    Failed(String),
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub games: Vec<(Game, Placed)>,
    pub files: Vec<PathBuf>,
    pub edited: Vec<PathBuf>,
    pub rocket_port: Option<u16>,
}

pub fn sync(s: &MomentSettings) -> Outcome {
    let mut out = Outcome::default();
    let wanted = |g: Game| g.watched(s);
    for game in [Game::Cs2, Game::Dota2] {
        if !wanted(game) {
            continue;
        }
        let placed = match valve_folder(game, game.rules(s).folder.as_deref(), &crate::game::steam_roots()) {
            None => Placed::NotFound,
            Some(f) => {
                let file = f.join(FILE);
                match place(&file, &valve_config(game, s.port, &s.token)) {
                    Ok(()) => {
                        out.files.push(file);
                        Placed::Ready
                    }
                    Err(e) => Placed::Failed(why(&e)),
                }
            }
        };
        out.games.push((game, placed));
    }
    for old in s.files.iter().filter(|f| !out.files.contains(f)) {
        remove(old);
    }
    if wanted(Game::RocketLeague) {
        out.edited = s.edited.clone();
        let placed = match rocket_files(s.rocket_league.folder.as_deref()) {
            files if files.is_empty() => Placed::NotFound,
            files => {
                let mut placed = Placed::Ready;
                for f in files {
                    match rocket_on(&f) {
                        Ok((port, changed)) => {
                            out.rocket_port = out.rocket_port.or(Some(port));
                            if changed && !out.edited.contains(&f) {
                                out.edited.push(f);
                            }
                        }
                        Err(e) => placed = Placed::Failed(why(&e)),
                    }
                }
                placed
            }
        };
        out.games.push((Game::RocketLeague, placed));
    } else {
        out.edited = s.edited.iter().filter(|f| f.is_file() && rocket_off(f).is_err()).cloned().collect();
    }
    if wanted(Game::League) {
        out.games.push((Game::League, Placed::Ready));
    }
    out
}

fn why(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "MimiClip isn't allowed to change the game's folder.".into(),
        std::io::ErrorKind::InvalidData => "The game's settings file couldn't be read.".into(),
        _ => format!("The game's settings file couldn't be saved ({}).", e.kind()),
    }
}

fn remove(file: &Path) {
    if file.file_name().is_some_and(|n| n == FILE) && file.is_file() {
        let _ = std::fs::remove_file(file);
        if let Some(dir) = file.parent().filter(|d| d.file_name().is_some_and(|n| n == DOTA_DIR)) {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

fn place(file: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(file).is_ok_and(|now| now == text) {
        return Ok(());
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, text)
}

pub(super) fn valve_folder(game: Game, chosen: Option<&Path>, steam: &[PathBuf]) -> Option<PathBuf> {
    let (id, name, inside) = match game {
        Game::Cs2 => ("730", "Counter-Strike Global Offensive", ["game", "csgo", "cfg"]),
        Game::Dota2 => ("570", "dota 2 beta", ["game", "dota", "cfg"]),
        _ => return None,
    };
    let installed = steam
        .iter()
        .map(|r| r.join("steamapps"))
        .filter(|a| a.join(format!("appmanifest_{id}.acf")).is_file())
        .map(|a| a.join("common").join(name));
    let cfg = chosen
        .map(Path::to_path_buf)
        .into_iter()
        .chain(installed)
        .map(|r| inside.iter().fold(r, |p, part| p.join(part)))
        .find(|p| p.is_dir())?;
    Some(if game == Game::Dota2 { cfg.join(DOTA_DIR) } else { cfg })
}

pub(super) fn valve_config(game: Game, port: u16, token: &str) -> String {
    let blocks: &[&str] = match game {
        Game::Cs2 => &["provider", "map", "map_round_wins", "round", "player_id", "player_state", "player_weapons", "player_match_stats"],
        _ => &["provider", "map", "player", "events"],
    };
    let data: String = blocks.iter().map(|b| format!("  \"{b}\" \"1\"\n")).collect();
    format!(
        "\"MimiClip\"\n{{\n \"uri\" \"http://127.0.0.1:{port}/\"\n \"timeout\" \"2.0\"\n \"buffer\" \"0.1\"\n \"throttle\" \"0.3\"\n \"heartbeat\" \"30.0\"\n \"auth\"\n {{\n  \"token\" \"{token}\"\n }}\n \"data\"\n {{\n{data} }}\n}}\n"
    )
}

fn rocket_files(chosen: Option<&Path>) -> Vec<PathBuf> {
    let config = Path::new("TAGame").join("Config");
    let mut mine = Vec::new();
    if let Some(docs) = dirs::document_dir() {
        mine.push(docs.join("My Games").join("Rocket League").join(&config));
    }
    let mut installs: Vec<PathBuf> = chosen.map(Path::to_path_buf).into_iter().collect();
    for apps in crate::game::steam_roots().iter().map(|r| r.join("steamapps")) {
        mine.push(apps.join("compatdata/252950/pfx/drive_c/users/steamuser/Documents/My Games/Rocket League").join(&config));
        if apps.join("appmanifest_252950.acf").is_file() {
            installs.push(apps.join("common").join("rocketleague"));
        }
    }
    installs.extend(epic_folder());
    mine.extend(installs.iter().map(|i| i.join(&config)));
    let mut found: Vec<PathBuf> = mine.iter().map(|d| d.join("TAStatsAPI.ini")).filter(|f| f.is_file()).collect();
    if found.is_empty() {
        found = installs.iter().map(|i| i.join(&config).join("DefaultStatsAPI.ini")).filter(|f| f.is_file()).collect();
    }
    found.sort();
    found.dedup();
    found
}

#[cfg(windows)]
fn epic_folder() -> Option<PathBuf> {
    let data = std::env::var_os("ProgramData").map(PathBuf::from)?;
    let list = std::fs::read_dir(data.join(r"Epic\EpicGamesLauncher\Data\Manifests")).ok()?;
    list.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "item")).find_map(|f| {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f.path()).ok()?).ok()?;
        (v["AppName"] == "Sugar").then(|| v["InstallLocation"].as_str().map(PathBuf::from)).flatten()
    })
}

#[cfg(unix)]
fn epic_folder() -> Option<PathBuf> {
    let config = dirs::config_dir()?;
    ["heroic/legendaryConfig/legendary/installed.json", "legendary/installed.json"].iter().find_map(|f| {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(config.join(f)).ok()?).ok()?;
        v["Sugar"]["install_path"].as_str().map(PathBuf::from)
    })
}

fn setting<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    text.lines().map(str::trim).find_map(|l| {
        if l.starts_with('[') {
            inside = l.eq_ignore_ascii_case(SECTION);
            return None;
        }
        let (k, v) = l.split_once('=').filter(|_| inside)?;
        k.trim().eq_ignore_ascii_case(key).then(|| v.trim())
    })
}

fn with_setting(text: &str, key: &str, value: &str) -> String {
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let line = format!("{key}={value}");
    match lines.iter().position(|l| l.trim().eq_ignore_ascii_case(SECTION)) {
        None => lines.extend([SECTION.to_string(), line]),
        Some(top) => {
            let bottom = lines[top + 1..].iter().position(|l| l.trim().starts_with('[')).map_or(lines.len(), |n| top + 1 + n);
            let at = (top + 1..bottom).find(|i| lines[*i].split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key)));
            match at {
                Some(i) => lines[i] = line,
                None => lines.insert(top + 1, line),
            }
        }
    }
    lines.join(end) + end
}

pub(super) fn rocket_on(file: &Path) -> std::io::Result<(u16, bool)> {
    let before = std::fs::read_to_string(file)?;
    let mut text = before.clone();
    if setting(&text, "PacketSendRate").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) <= 0.0 {
        text = with_setting(&text, "PacketSendRate", "1");
    }
    let port = match setting(&text, "Port").and_then(|v| v.parse::<u16>().ok()) {
        Some(0) => {
            text = with_setting(&text, "Port", &ROCKET_PORT.to_string());
            ROCKET_PORT
        }
        p => p.unwrap_or(ROCKET_PORT),
    };
    if text != before {
        std::fs::write(file, &text)?;
    }
    Ok((port, text != before))
}

pub(super) fn rocket_off(file: &Path) -> std::io::Result<()> {
    let text = std::fs::read_to_string(file)?;
    std::fs::write(file, with_setting(&text, "PacketSendRate", "0"))
}
