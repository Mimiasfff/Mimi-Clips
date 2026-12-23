use super::*;
use crate::desktop::{self, Window};
use std::path::Path;
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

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
    "plex htpc",
    "stremio",
    "netflix",
    "disneyplus",
    "primevideo",
    "crunchyroll",
    "mstsc",
    "vmware",
    "vmware-vmx",
    "virtualboxvm",
    "parsecd",
    "moonlight",
    "anydesk",
    "teamviewer",
    "acrobat",
    "acrord32",
    "windowsterminal",
    "devenv",
];

const APPS: &[&str] = &[
    "mimiclip",
    "searchhost",
    "shellexperiencehost",
    "applicationframehost",
    "startmenuexperiencehost",
    "textinputhost",
    "systemsettings",
    "taskmgr",
    "obs64",
    "obs32",
    "streamlabs obs",
    "medal",
    "steelseriesgg",
    "nvidia app",
    "radeonsoftware",
];

const LAUNCHERS: &[&str] = &[
    "riotclientservices",
    "riotclientux",
    "riot client",
    "origin",
    "eabackgroundservice",
    "upc",
    "uplay",
    "playnite.desktopapp",
    "playnite.fullscreenapp",
    "robloxstudiobeta",
    "unitycrashhandler32",
];

const STEAM_TOOLS: &[&str] = &[
    "wallpaper_engine",
    "steamvr",
    "steamworks shared",
    "soundpad",
    "blender",
    "krita",
    "gimp",
    "obs studio",
    "aseprite",
    "vtube studio",
    "lossless scaling",
    "borderless gaming",
    "crosshair x",
    "crosshair v2",
    "voicemod",
    "sharex",
    "dsx",
    "fps monitor",
    "displayfusion",
    "rainmeter",
    "godot engine",
    "source filmmaker",
    "sourcefilmmaker",
    "livesplit",
    "ovr_advancedsettings",
    "xsoverlay",
];

const KNOWN: &[(&str, &str)] = &[
    ("robloxplayerbeta", "Roblox"),
    ("minecraft.windows", "Minecraft"),
    ("fortniteclient-win64-shipping", "Fortnite"),
    ("valorant-win64-shipping", "VALORANT"),
    ("rocketleague", "Rocket League"),
    ("overwatch", "Overwatch"),
    ("wow", "World of Warcraft"),
    ("wowclassic", "World of Warcraft Classic"),
    ("hearthstone", "Hearthstone"),
    ("diablo iv", "Diablo IV"),
    ("sc2_x64", "StarCraft II"),
    ("heroesofthestorm_x64", "Heroes of the Storm"),
    ("genshinimpact", "Genshin Impact"),
    ("starrail", "Honkai Star Rail"),
    ("zenlesszonezero", "Zenless Zone Zero"),
    ("osu!", "osu!"),
    ("escapefromtarkov", "Escape from Tarkov"),
    ("gta5", "Grand Theft Auto V"),
    ("gta5_enhanced", "Grand Theft Auto V"),
    ("rdr2", "Red Dead Redemption 2"),
    ("cs2", "Counter-Strike 2"),
    ("dota2", "Dota 2"),
    ("r5apex", "Apex Legends"),
    ("r5apex_dx12", "Apex Legends"),
    ("tslgame", "PUBG"),
    ("rainbowsix", "Rainbow Six Siege"),
    ("destiny2", "Destiny 2"),
    ("aces", "War Thunder"),
    ("marvel-win64-shipping", "Marvel Rivals"),
    ("league of legends", "League of Legends"),
];

const GAME_FILES: &[&str] = &["UnityPlayer.dll", "GameAssembly.dll", "steam_api64.dll", "steam_api.dll", "bink2w64.dll", "data.win"];

const RELOAD: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Lists {
    recognised: HashSet<PathBuf>,
    installed: Vec<(PathBuf, String)>,
}

fn lower(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase())
}

fn children(root: &Key, path: &str) -> Vec<(String, Key)> {
    let Ok(key) = root.open(path) else { return vec![] };
    let Ok(names) = key.keys() else { return vec![] };
    names.filter_map(|n| key.open(&n).ok().map(|k| (n, k))).collect()
}

impl Lists {
    fn read() -> Self {
        let recognised = children(CURRENT_USER, r"System\GameConfigStore\Children")
            .into_iter()
            .filter(|(_, k)| k.get_u32("Type").is_ok_and(|t| t == 1))
            .filter_map(|(_, k)| k.get_string("MatchedExeFullPath").ok())
            .map(|p| lower(Path::new(&p)))
            .collect();
        let mut installed = vec![];
        let mut add = |folder: String, name: String| {
            let folder = lower(Path::new(&folder));
            if folder.components().count() > 2 && !name.trim().is_empty() {
                installed.push((folder, name.trim().to_string()));
            }
        };
        for (_, k) in children(LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\GOG.com\Games") {
            if let (Ok(folder), Ok(name)) = (k.get_string("path"), k.get_string("gameName")) {
                add(folder, name);
            }
        }
        for (_, k) in children(LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs") {
            if let Ok(folder) = k.get_string("InstallDir") {
                let name = Path::new(folder.trim_end_matches(['/', '\\'])).file_name().map_or_default(|n| n.to_string_lossy().into_owned());
                add(folder, name);
            }
        }
        for (_, k) in children(LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\EA Games") {
            if let (Ok(folder), Ok(name)) = (k.get_string("Install Dir"), k.get_string("DisplayName")) {
                add(folder, name);
            }
        }
        let data = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_default();
        for file in fs::read_dir(data.join(r"Epic\EpicGamesLauncher\Data\Manifests")).into_iter().flatten().flatten() {
            if let Some((folder, name)) = fs::read_to_string(file.path()).ok().and_then(|text| epic_game(&text)) {
                add(folder, name);
            }
        }
        Self { recognised, installed }
    }

    fn installed(&self, path: &Path) -> Option<&str> {
        self.installed
            .iter()
            .filter(|(folder, _)| path.starts_with(folder))
            .max_by_key(|(folder, _)| folder.as_os_str().len())
            .map(|(_, n)| n.as_str())
    }
}

fn epic_game(text: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let is_game = v["AppCategories"].as_array().is_none_or(|a| a.iter().any(|c| c.as_str() == Some("games")));
    is_game.then_some((v["InstallLocation"].as_str()?.to_string(), v["DisplayName"].as_str()?.to_string()))
}

#[derive(Default)]
pub(super) struct Scout {
    rules: Arc<Rules>,
    lists: Lists,
    read: Option<Instant>,
    seen: std::collections::HashMap<PathBuf, Option<Found>>,
}

impl Scout {
    pub(super) fn front(&mut self, rules: &Arc<Rules>) -> Option<(Found, u32)> {
        let window = desktop::front()?;
        let found = self.look(&window, rules)?;
        let stem = stem(&window.path);
        let sure = found.sure || (window.fills_screen() && !FULLSCREEN_APPS.contains(&stem.as_str()) && !is_launcher(&stem));
        Some((Found { sure, ..found }, window.pid))
    }

    pub(super) fn open(&mut self, rules: &Arc<Rules>) -> Option<(Found, u32)> {
        let mut asked = HashSet::new();
        desktop::windows()
            .into_iter()
            .filter(|(_, pid)| asked.insert(*pid))
            .filter_map(|(handle, pid)| Window::of(handle, pid))
            .find_map(|w| self.look(&w, rules).filter(|f| f.sure).map(|f| (f, w.pid)))
    }

    fn look(&mut self, window: &Window, rules: &Arc<Rules>) -> Option<Found> {
        if !Arc::ptr_eq(&self.rules, rules) {
            self.rules = rules.clone();
            self.seen.clear();
        }
        if is_java(&stem(&window.path)) && !rules.custom.iter().any(|g| lower(&g.path) == lower(&window.path)) {
            let found = Found { name: "Minecraft".into(), icon: Some(IconSrc::Exe(window.path.clone())), sure: true };
            return Some(found).filter(|f| minecraft(&window.title()) && !rules.ignores(&f.name));
        }
        if let Some(known) = self.seen.get(&window.path)
            && (known.as_ref().is_none_or(|f| f.sure) || self.read.is_some_and(|at| at.elapsed() < RELOAD))
        {
            return known.clone();
        }
        if self.read.is_none_or(|at| at.elapsed() >= RELOAD) {
            self.lists = Lists::read();
            self.read = Some(Instant::now());
        }
        let found = identify(&window.path, &rules.custom, &self.lists).and_then(|f| settle(f, &window.path, rules));
        self.seen.insert(window.path.clone(), found.clone());
        found
    }
}

fn settle(mut found: Found, path: &Path, rules: &Rules) -> Option<Found> {
    if rules.is_custom(&found.name) {
        return Some(found);
    }
    if !rules.used.contains(&found.name) {
        let earlier = steam_folder(path).map(|(_, folder)| folder).or_else(|| Some(prettify(path.file_stem()?.to_str()?)));
        if let Some(earlier) = earlier.filter(|n| rules.used.contains(n)) {
            found.name = earlier;
        }
    }
    (!rules.ignores(&found.name)).then_some(found)
}

pub(super) fn still_running(pid: u32, exe: &Path) -> bool {
    desktop::is_running(pid) && desktop::process_path(pid).is_none_or(|p| p == exe)
}

fn stem(path: &Path) -> String {
    path.file_stem().map_or_default(|s| s.to_string_lossy().to_lowercase())
}

fn is_java(stem: &str) -> bool {
    matches!(stem, "javaw" | "java")
}

fn minecraft(title: &str) -> bool {
    title.starts_with("Minecraft") && !title.to_lowercase().contains("launcher")
}

fn is_launcher(stem: &str) -> bool {
    stem.contains("launcher") || LAUNCHERS.contains(&stem)
}

fn identify(path: &Path, custom: &[CustomGame], lists: &Lists) -> Option<Found> {
    let exe = path.file_name()?.to_str()?.to_lowercase();
    let stem = stem(path);
    let found = |name: String, sure: bool| Some(Found { name, icon: Some(IconSrc::Exe(path.to_path_buf())), sure });
    if let Some(game) = custom.iter().find(|g| g.file_name() == exe) {
        return found(game.name.clone(), true);
    }
    if IGNORE_EXE.contains(&exe.as_str()) || NOT_GAMES.contains(&stem.as_str()) || APPS.contains(&stem.as_str()) {
        return None;
    }
    let game = !is_launcher(&stem);
    let known = KNOWN.iter().find(|(s, _)| *s == stem).map(|(_, name)| name.to_string());
    if let Some((library, folder)) = steam_folder(path) {
        let title = known.or_else(|| steam_title(&library, &folder)).unwrap_or_else(|| folder.clone());
        return found(title, game && !STEAM_TOOLS.contains(&folder.to_lowercase().as_str()));
    }
    let plain = prettify(path.file_stem()?.to_str()?);
    if !game {
        return found(plain, false);
    }
    if let Some(name) = known {
        return found(name, true);
    }
    let small = lower(path);
    if let Some(name) = lists.installed(&small) {
        return found(name.to_string(), true);
    }
    let folder = games_folder(path);
    if let Some(title) = store_title(path) {
        return found(title.or(folder).unwrap_or(plain), true);
    }
    let sure = folder.is_some() || in_a_games_folder(path) || lists.recognised.contains(&small) || made_with_an_engine(path);
    found(folder.unwrap_or(plain), sure)
}

fn steam_folder(path: &Path) -> Option<(PathBuf, String)> {
    let dir = path.ancestors().skip(1).find(|p| p.parent().and_then(Path::file_name).is_some_and(|n| n.eq_ignore_ascii_case("common")))?;
    Some((dir.parent()?.parent()?.to_path_buf(), dir.file_name()?.to_string_lossy().into_owned()))
}

fn steam_title(library: &Path, folder: &str) -> Option<String> {
    fs::read_dir(library)
        .ok()?
        .flatten()
        .filter(|f| f.file_name().to_string_lossy().starts_with("appmanifest_"))
        .filter_map(|f| fs::read_to_string(f.path()).ok())
        .find(|acf| acf_value(acf, "installdir").is_some_and(|d| d.eq_ignore_ascii_case(folder)))
        .and_then(|acf| acf_value(&acf, "name"))
}

fn holds_games(folder: &str) -> bool {
    let n = folder.to_lowercase();
    n.ends_with("games") && n != "my games"
}

fn games_folder(path: &Path) -> Option<String> {
    let dir = path.parent()?;
    let title = dir.ancestors().find(|p| p.parent().and_then(Path::file_name).is_some_and(|n| holds_games(&n.to_string_lossy())))?;
    Some(title.file_name()?.to_string_lossy().into_owned())
}

fn in_a_games_folder(path: &Path) -> bool {
    path.ancestors().skip(1).filter_map(Path::file_name).any(|n| {
        let n = n.to_string_lossy();
        holds_games(&n) || n.eq_ignore_ascii_case("steamlibrary") || n.eq_ignore_ascii_case("steamapps")
    })
}

fn made_with_an_engine(path: &Path) -> bool {
    stem(path).ends_with("-win64-shipping")
        || path.with_extension("pck").exists()
        || path.parent().is_some_and(|d| GAME_FILES.iter().any(|f| d.join(f).exists()))
}

fn store_title(path: &Path) -> Option<Option<String>> {
    let text = path.ancestors().skip(1).take(4).find_map(|d| fs::read_to_string(d.join("MicrosoftGame.config")).ok())?;
    let title = text.split("DefaultDisplayName=\"").nth(1).and_then(|t| t.split('"').next()).map(|t| t.trim().replace("&amp;", "&"));
    Some(title.filter(|t| !t.is_empty() && !t.starts_with("ms-resource")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(path: &str) -> Option<Found> {
        identify(Path::new(path), &[], &Lists::default())
    }

    fn sure(path: &str) -> bool {
        find(path).is_some_and(|f| f.sure)
    }

    fn name(path: &str) -> String {
        find(path).unwrap().name
    }

    #[test]
    fn detects_steam_and_custom_titles() {
        let p = r"C:\steamapps\common\My Game\bin\game.exe";
        assert_eq!(name(p), "My Game");
        let custom = [CustomGame { name: "My title".into(), path: p.into() }];
        assert_eq!(identify(Path::new(p), &custom, &Lists::default()).unwrap().name, "My title");
        assert!(find("discord.exe").is_none());
        assert_eq!(sanitize("con.mp4"), "_con.mp4");
        assert_eq!(sanitize("Level:1?*."), "Level 1");
    }

    #[test]
    fn only_games_are_sure() {
        assert!(sure(r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe"));
        assert!(sure(r"D:\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe"));
        assert!(sure(r"D:\Games\Some Indie Game\game.exe"));
        assert!(sure(r"G:\SteamLibrary\steamapps\common\Arma Reforger\ArmaReforgerSteam.exe"));
        assert!(sure(r"C:\XboxGames\Forza Horizon 5\Content\ForzaHorizon5.exe"));
        assert!(sure(r"C:\Tools\Some Game\Binaries\Win64\Game-Win64-Shipping.exe"));
        assert!(sure(r"C:\Users\me\AppData\Local\Roblox\Versions\version-1\RobloxPlayerBeta.exe"));
        assert!(sure("cs2.exe"), "protected games only give their file name");
        assert!(!sure(r"C:\Riot Games\Riot Client\RiotClientServices.exe"));
        assert!(!sure(r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"));
        assert!(!sure(r"G:\SteamLibrary\steamapps\common\wallpaper_engine\wallpaper64.exe"));
        assert!(!sure(r"G:\SteamLibrary\steamapps\common\Aseprite\Aseprite.exe"));
        let terminal = find(r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal\WindowsTerminal.exe").unwrap();
        assert_eq!((terminal.name.as_str(), terminal.sure), ("WindowsTerminal", false));
        assert!(!sure(r"C:\Users\me\Documents\My Games\Tool\tool.exe"));
        let custom = [CustomGame { name: "Tool".into(), path: r"C:\Tools\tool.exe".into() }];
        assert!(identify(Path::new(r"C:\Tools\tool.exe"), &custom, &Lists::default()).unwrap().sure);
    }

    #[test]
    fn games_get_their_real_names() {
        assert_eq!(name(r"D:\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe"), "Fortnite");
        assert_eq!(name(r"C:\XboxGames\Forza Horizon 5\Content\ForzaHorizon5.exe"), "Forza Horizon 5");
        assert_eq!(name(r"D:\Games\Some Indie Game\bin\game.exe"), "Some Indie Game");
        assert_eq!(name(r"D:\Games\loose_game.exe"), "loose game");
        assert!(minecraft("Minecraft 1.21.4 - Singleplayer") && minecraft("Minecraft* 1.8.9"));
        assert!(!minecraft("Minecraft Launcher") && !minecraft("IntelliJ IDEA"));
    }

    #[test]
    fn steam_and_store_games_say_what_they_are_called() {
        let dir = tempfile::tempdir().unwrap();
        let steam = dir.path().join("steamapps");
        let game = steam.join(r"common\srcds_folder\bin");
        fs::create_dir_all(&game).unwrap();
        fs::write(
            steam.join("appmanifest_1.acf"),
            "\"AppState\"\n{\n\t\"name\"\t\t\"The Shown Name\"\n\t\"installdir\"\t\t\"SRCDS_folder\"\n}\n",
        )
        .unwrap();
        assert_eq!(name(game.join("run.exe").to_str().unwrap()), "The Shown Name");

        let store = dir.path().join("Store");
        fs::create_dir_all(&store).unwrap();
        let exe = store.join("thing.exe");
        assert!(!sure(exe.to_str().unwrap()));
        fs::write(store.join("MicrosoftGame.config"), "<Game><ShellVisuals DefaultDisplayName=\"Cats &amp; Dogs\"/></Game>").unwrap();
        let found = find(exe.to_str().unwrap()).unwrap();
        assert_eq!((found.name.as_str(), found.sure), ("Cats & Dogs", true));
    }

    #[test]
    fn lists_from_windows_and_launchers_count() {
        let lists = Lists {
            recognised: [lower(Path::new(r"C:\Odd Place\Odd.exe"))].into(),
            installed: vec![(lower(Path::new("E:/Stuff/abc/")), "Nice Game".into())],
        };
        let look = |p: &str| identify(Path::new(p), &[], &lists).map(|f| (f.name, f.sure)).unwrap();
        assert_eq!(look(r"c:\odd place\odd.exe"), ("odd".into(), true));
        assert_eq!(look(r"C:\odd place\other.exe"), ("other".into(), false));
        assert_eq!(look(r"E:\stuff\ABC\bin\x.exe"), ("Nice Game".into(), true));
        assert_eq!(look(r"E:\stuff\abcd\x.exe"), ("x".into(), false));
        let item = r#"{"InstallLocation":"D:\\Epic\\Thing","DisplayName":"Thing","AppCategories":["public","games"]}"#;
        assert_eq!(epic_game(item), Some((r"D:\Epic\Thing".into(), "Thing".into())));
        assert_eq!(epic_game(&item.replace("games", "engines")), None);
        Lists::read();
    }

    #[test]
    fn names_already_in_use_stay_and_ignored_ones_go() {
        let path = Path::new(r"D:\Epic Games\Fortnite\Win64\FortniteClient-Win64-Shipping.exe");
        let with = |ignored: &[&str], used: &[&str]| {
            let rules = Rules {
                custom: vec![],
                ignored: ignored.iter().map(|s| s.to_string()).collect(),
                used: used.iter().map(|s| s.to_string()).collect(),
            };
            settle(find(path.to_str().unwrap()).unwrap(), path, &rules).map(|f| f.name)
        };
        assert_eq!(with(&[], &[]).as_deref(), Some("Fortnite"));
        assert_eq!(with(&[], &["FortniteClient"]).as_deref(), Some("FortniteClient"), "clips stay together");
        assert_eq!(with(&[], &["FortniteClient", "Fortnite"]).as_deref(), Some("Fortnite"));
        assert_eq!(with(&["fortnite"], &[]), None);
    }

    #[test]
    fn a_game_in_the_background_is_still_running() {
        let me = std::env::current_exe().unwrap();
        assert!(still_running(std::process::id(), &me));
        assert!(!still_running(std::process::id(), Path::new(r"C:\elsewhere.exe")));
    }

    #[test]
    #[ignore]
    fn games_windows_recognises_here_are_found() {
        let lists = Lists::read();
        let here: Vec<_> = lists.recognised.iter().filter(|p| p.is_file()).collect();
        let sure = |lists: &Lists| here.iter().filter(|p| identify(p, &[], lists).is_some_and(|f| f.sure)).count();
        println!("{} games here, {} found, {} without the lists", here.len(), sure(&lists), sure(&Lists::default()));
    }

    #[test]
    fn looking_around_is_quick() {
        let mut scout = Scout::default();
        let rules = Arc::default();
        scout.open(&rules);
        let start = Instant::now();
        for _ in 0..20 {
            scout.open(&rules);
        }
        let scan = start.elapsed() / 20;
        let start = Instant::now();
        for _ in 0..200 {
            scout.front(&rules);
        }
        println!("every window: {scan:?}, the one in front: {:?}", start.elapsed() / 200);
        assert!(scan < Duration::from_millis(100));
    }
}
