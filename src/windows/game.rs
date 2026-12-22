use super::*;

/// Apps that fill the screen without being games.
const FULLSCREEN_APPS: &[&str] = &[
    "lockapp",
    "screenclippinghost",
    "snippingtool",
    "gamebar",
    "powerpnt",
    "wmplayer",
    "video.ui",
    "microsoft.media.player",
    "photos",
    "mpc-hc",
    "mpc-hc64",
    "mpc-be",
    "mpc-be64",
    "potplayer",
    "potplayer64",
    "potplayermini",
    "potplayermini64",
    "kodi",
    "plex",
    "stremio",
];

/// Game launchers live in games folders, but they aren't games. The big
/// stores are in `IGNORE_EXE`.
const LAUNCHERS: &[&str] = &["riotclientservices", "riotclientux", "origin", "upc", "playnite.desktopapp"];

/// The app in front and its process, if it may be a game.
pub(super) fn foreground(custom: &[CustomGame]) -> Option<(Found, u32)> {
    let front = crate::desktop::front()?;
    let stem = front.path.file_stem()?.to_string_lossy().to_lowercase();
    let found = identify(front.path, custom)?;
    // An app MimiClip doesn't know counts as a game while it fills the screen.
    let sure = found.sure || (front.fills_screen && !FULLSCREEN_APPS.contains(&stem.as_str()) && !is_launcher(&stem));
    Some((Found { sure, ..found }, front.pid))
}

/// The game is still running, in front or not.
pub(super) fn still_running(pid: u32, exe: &std::path::Path) -> bool {
    crate::desktop::running_path(pid).is_some_and(|p| p == exe)
}

fn is_launcher(stem: &str) -> bool {
    stem.contains("launcher") || LAUNCHERS.contains(&stem)
}

fn identify(path: PathBuf, custom: &[CustomGame]) -> Option<Found> {
    let exe = path.file_name()?.to_str()?.to_lowercase();
    let stem = path.file_stem()?.to_str()?.to_lowercase();
    let (name, sure) = if let Some(game) = custom.iter().find(|g| g.file_name() == exe) {
        (game.name.clone(), true)
    } else if IGNORE_EXE.contains(&exe.as_str())
        || NOT_GAMES.contains(&stem.as_str())
        || matches!(
            stem.as_str(),
            "mimiclip" | "searchhost" | "shellexperiencehost" | "applicationframehost" | "startmenuexperiencehost" | "taskmgr"
        )
    {
        return None;
    } else if let Some(dir) =
        path.ancestors().skip(1).find(|p| p.parent().and_then(|a| a.file_name()).is_some_and(|n| n.eq_ignore_ascii_case("common")))
    {
        (dir.file_name()?.to_string_lossy().into_owned(), !is_launcher(&stem))
    } else {
        (prettify(path.file_stem()?.to_str()?), looks_like_game(&path) && !is_launcher(&stem))
    };
    Some(Found { name, icon: Some(IconSrc::Exe(path)), sure })
}

/// An app MimiClip doesn't know: it's a game if it's installed in a games
/// folder (Riot Games, Epic Games, XboxGames, D:\Games…) or ships a game engine.
fn looks_like_game(path: &std::path::Path) -> bool {
    let games_folder = path.ancestors().skip(1).filter_map(|p| p.file_name()).any(|n| {
        let n = n.to_string_lossy().to_lowercase();
        (n.ends_with("games") && n != "my games") || n == "steamlibrary" || n == "steamapps"
    });
    let unreal = path.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase().ends_with("-win64-shipping"));
    let unity = path.parent().is_some_and(|d| d.join("UnityPlayer.dll").exists() || d.join("GameAssembly.dll").exists());
    games_folder || unreal || unity
}

#[test]
fn detects_steam_and_custom_titles() {
    let p = PathBuf::from(r"C:\steamapps\common\My Game\bin\game.exe");
    assert_eq!(identify(p.clone(), &[]).unwrap().name, "My Game");
    let custom = [CustomGame { name: "My title".into(), path: p.clone() }];
    assert_eq!(identify(p, &custom).unwrap().name, "My title");
    assert!(identify("discord.exe".into(), &[]).is_none());
    assert_eq!(sanitize("con.mp4"), "_con.mp4");
    assert_eq!(sanitize("Level:1?*."), "Level 1");
}

#[test]
fn only_games_are_sure() {
    let sure = |p: &str| identify(PathBuf::from(p), &[]).is_some_and(|f| f.sure);
    assert!(sure(r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe"));
    assert!(sure(r"D:\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe"));
    assert!(sure(r"D:\Games\Some Indie Game\game.exe"));
    assert!(sure(r"G:\SteamLibrary\steamapps\common\Arma Reforger\ArmaReforgerSteam.exe"));
    assert!(sure(r"C:\XboxGames\Forza Horizon 5\Content\ForzaHorizon5.exe"));
    assert!(sure(r"C:\Tools\Some Game\Binaries\Win64\Game-Win64-Shipping.exe"));
    // Launchers live next to games but aren't games.
    assert!(!sure(r"C:\Riot Games\Riot Client\RiotClientServices.exe"));
    assert!(!sure(r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"));
    // Named after the app in front, but not a game.
    let terminal = identify(PathBuf::from(r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal\WindowsTerminal.exe"), &[]).unwrap();
    assert_eq!((terminal.name.as_str(), terminal.sure), ("WindowsTerminal", false));
    assert!(!sure(r"C:\Users\me\Documents\My Games\Tool\tool.exe"));
    // Your games always count.
    let custom = [CustomGame { name: "Tool".into(), path: r"C:\Tools\tool.exe".into() }];
    assert!(identify(r"C:\Tools\tool.exe".into(), &custom).unwrap().sure);
}

#[test]
fn a_game_in_the_background_is_still_running() {
    let me = std::env::current_exe().unwrap();
    assert!(still_running(std::process::id(), &me));
    assert!(!still_running(std::process::id(), std::path::Path::new(r"C:\elsewhere.exe")));
}
