use crate::account::{Client, Json, home};
use crate::net::Ask;

pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

pub const CHANGELOG: &[(&str, &[&str])] = &[
    (
        "0.3.0",
        &[
            "Clips open faster in the editor, and the pictures on the timeline are there right away instead of after several seconds",
            "New settings have a small blue light until you've used them. Settings › Updates can switch it off",
            "Undo brings back clips you just deleted",
            "Watch clips, posts and screenshots in full screen (F11)",
            "Speed up the boring parts of a clip to 2× or 4× in the editor",
            "Quick sort goes through your new clips with one key each: keep, favourite, post or trash",
            "Highlight reel, montages with a song, and up to four angles of one moment in one video",
            "Captions from speech, made on your PC and never sent anywhere",
            "Automatic clips for loud moments, for your own words, and for anything you point out on screen",
            "Clips you made on this day in earlier years come up again, like a year ago today",
            "Make old clips smaller in a quiet moment. The originals go to the trash",
            "55 themes, a theme builder, your own theme files, and themes to share in the Community",
            "Seasons: MimiClip dresses up through the year if you like, with themes, colours and decorations",
            "Streamer mode hides names, messages and codes while you stream",
            "Community: likes, comments, links to watch a clip in the browser, and clips you're in",
            "Ask a friend for their angle of a moment. Their MimiClip finds it and sends just that part",
            "Posts go up smaller and wait until your game is over",
            "Posted clips are removed after 14 days without a view, like or comment. You're told before, and can keep them",
            "Recovery codes, authenticator apps and Windows Hello protect your account, and you can switch between two accounts",
            "MimiClip connects by itself now, without curl",
            "The Feedback button in the sidebar sends your ideas and problems straight to the makers",
            "Clips stop playing when you go to another page, and a crash can't lose your settings or favourites",
            "Renaming a clip without changing its name no longer adds a (2)",
        ],
    ),
    (
        "0.2.1",
        &[
            "Creating an account and signing in now work on PCs that showed \"A libcurl function was given a bad argument\"",
            "Posting clips to Discord works on those PCs too, without a Windows update",
        ],
    ),
    (
        "0.2.0 · Mimi Account Network",
        &[
            "Community: a free, optional account with a profile, friends, messages and posts",
            "Click your picture in the top left to view or edit your profile. Hide the shortcut in Settings › Account › Looks",
            "Furry theme with apricot foxes, mint paw prints and deep violet in Settings › Appearance › Cute",
            "Make your profile yours with pictures, colours, frames, effects, fonts and links",
            "Badges for your profile, such as trans, gay, bi, lesbian, furry or femboy. You choose who sees them",
            "Show your top 5 most played games, with your own order, hours and comments",
            "Everyone gets a user ID. Change it to your own letters and numbers, free every 4 months",
            "Group chats with up to 20 people, who are asked before they're added",
            "Paste pictures into a message, drop files on a chat, or send videos from your PC",
            "Post clips, screenshots, setups and game configs, and choose who sees each one",
            "Cut a clip before you post it, post straight from the editor, or save your edit as a new clip",
            "Clip Together is open: join a friend's group, and when one of you clips, you all save the same moment",
            "Closing the window puts MimiClip in the tray, so it keeps recording. Settings › General can change that",
            "Report, block and choose who can message you, find you, or see your profile or local time",
            "Settings › Import can check every copy, then put the old clips in the trash",
            "Names and messages show in many more languages, and with emoji",
            "Settings › Account hides all of it again. MimiClip works fully without an account",
            "Got a beta key? Enter it in Settings › Updates to try private early versions",
            "Tidier pages with more space, clearer buttons and windows that fit small screens",
        ],
    ),
    (
        "0.1.7",
        &[
            "On AMD cards, recording in 1080p now shows about half as much graphics card use in Windows",
            "Settings › Recording on Windows has Encoder speed for AMD cards, a 900p picture, and the smallest size Auto may pick",
            "The themes have clearer names and a fresh look, sorted into Classic, Nature, Gaming, Cute and Pride",
            "24 new themes, such as Ocean, Northern Lights, Volcano, Arcade and Honey Bee",
            "Finds many more games on Windows, from Epic, GOG, EA, Ubisoft, Xbox and the Microsoft Store to every game Windows itself knows",
            "Settings › Games has a Not a game button for anything that was mistaken for one",
            "Updates on Windows wait for files that are in use, and tell you if one didn't work",
            "Exporting a few short sections from a long recording is much faster",
            "Pressing Delete or Undo while dragging in the editor no longer crashes MimiClip",
            "Long recordings and your settings are safer when something goes wrong halfway",
        ],
    ),
    (
        "0.1.6",
        &[
            "Recording on Windows no longer saves a rush of copies after a still screen",
            "On Windows, screens bigger than 1080p are now recorded in 1080p by default. Settings › Recording has Same as screen for every pixel",
            "Choose between games only and your full desktop right on the Clips page",
            "Record full session is on the Clips page too, with a switch for every game",
            "Picture size, a limit for graphics card use, encoder effort and frame timing, all in Settings › Recording on Windows",
            "Copies for automatic Discord posts are made slowly while a game is open, so your game stays smooth",
            "Sound and picture line up better in clips recorded on Windows",
            "The replay buffer shows how many seconds it holds",
            "Animations rest when you're not using the window",
            "With games only, the replay buffer stops again after a session you started without a game",
        ],
    ),
    (
        "0.1.5",
        &[
            "Automatic clips in Counter-Strike 2, Dota 2 and Rocket League, from Settings › Automatic clips",
            "Record a whole session while the replay buffer keeps running",
            "Zoom in, hide names with a blur, and undo or redo any edit",
            "Export GIFs, or several clips at once",
            "Give each game its own replay length, quality and more",
            "Record HDR monitors without washed-out colours, or keep the HDR",
            "Show the keys or controller buttons you pressed on your clips",
            "Lower the game and music when someone talks",
            "Save your setup to a file and share it with friends",
            "Change the keyboard shortcuts in the app on Windows",
            "A tidier layout, a search box in Settings and a new welcome tour",
            "Uses far less memory with a big clip library",
        ],
    ),
    (
        "0.1.4",
        &[
            "Record only while a game is running, or the whole desktop as before, from Settings › Recording",
            "Save clips, mark moments and take screenshots with a controller button combo",
            "Import clips from Medal, SteelSeries Moments, NVIDIA, AMD, OBS Studio and other apps",
            "Send a clip to your phone by scanning a QR code",
            "Post clips to your Discord channels, by hand or automatically",
            "Take background noise out of your mic when you export or share",
            "Add your webcam to clips as a layer you can move, resize or hide",
            "Choose what each audio track records, with a warning when an app can't be recorded on its own",
            "Your Discord status names the game you're clipping",
        ],
    ),
    ("0.1.3", &["Uninstall MimiClip from Settings › Uninstall, removing its settings, caches and logs, and optionally your clips"]),
    (
        "0.1.2",
        &[
            "Add pictures such as a logo to clips in the editor, drag them into place and save them as named presets",
            "A live log terminal with rolling log files and a privacy-filtered log export",
            "The Linux updater removes its download once the new version is installed",
        ],
    ),
    (
        "0.1.1",
        &[
            "Download and install new versions from Settings › Updates on Linux and Windows",
            "Linux recording switches to the CPU if the GPU encoder can't start",
            "Release notes on the Updates page are easier to read",
            "Show “Playing MimiClip” in your Discord status, with links to the website and GitHub",
        ],
    ),
    (
        "0.1.0",
        &[
            "Save full or short replays and mark moments as you play",
            "Trim, split and slow down sections with a four-track audio mixer",
            "Review audio waveforms and frame drops, then export in landscape or 9:16",
            "Make size-limited Discord copies and drag clips into other apps on Windows or Wayland",
            "Capture screenshots, crop and draw on a copy",
            "Low-space warnings and automatic recorder restarts",
        ],
    ),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tag: String,
    pub version: String,
    pub name: String,
    pub url: String,
    pub notes: String,
    pub prerelease: bool,
    pub blocked: Option<String>,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }

    pub fn private(&self) -> bool {
        self.tag.is_empty()
    }
}

fn asset(file: &Json, link: &str, from: &str) -> Option<Asset> {
    let url = file[link].as_str().filter(|u| u.starts_with(from))?;
    Some(Asset { name: file["name"].as_str()?.to_string(), url: url.to_string(), size: file["size"].as_u64().unwrap_or(0) })
}

pub fn parse_releases(json: &str) -> Result<Vec<Release>, String> {
    let v: Json = serde_json::from_str(json).map_err(|e| format!("bad response: {e}"))?;
    let arr = v.as_array().ok_or("unexpected response")?;
    Ok(arr
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let parsed = version(tag)?;
            let url = r["html_url"].as_str().unwrap_or_default();
            let download = format!("{REPOSITORY}/releases/download/");
            let files = r["assets"].as_array();
            let assets = files.map_or_default(|a| a.iter().filter_map(|f| asset(f, "browser_download_url", &download)).collect());
            Some(Release {
                tag: tag.to_string(),
                assets,
                version: tag.trim_start_matches(['v', 'V']).to_string(),
                name: r["name"].as_str().unwrap_or(tag).to_string(),
                url: if url.starts_with(&format!("{REPOSITORY}/releases/tag/")) {
                    url.to_owned()
                } else {
                    format!("{REPOSITORY}/releases")
                },
                notes: r["body"].as_str().unwrap_or_default().to_string(),
                prerelease: !parsed.pre.is_empty() || r["prerelease"].as_bool().unwrap_or(false),
                blocked: None,
            })
        })
        .collect())
}

fn version(tag: &str) -> Option<semver::Version> {
    semver::Version::parse(tag.trim_start_matches(['v', 'V'])).ok()
}

fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((version(candidate), version(current)), (Some(a), Some(b)) if a.cmp_precedence(&b).is_gt())
}

pub fn newest(releases: &[Release], beta: bool, current: &str) -> Option<Release> {
    releases
        .iter()
        .filter(|r| beta || !r.prerelease)
        .filter(|r| is_newer(&r.version, current))
        .fold(None::<&Release>, |best, r| match best {
            Some(b) if !is_newer(&r.version, &b.version) => Some(b),
            _ => Some(r),
        })
        .cloned()
}

fn parse_private(server: &str, v: &Json) -> Option<Release> {
    let name = v["version"].as_str().filter(|n| version(n).is_some())?;
    let download = format!("{server}/beta/");
    let files = v["files"].as_array();
    Some(Release {
        tag: String::new(),
        version: name.to_string(),
        name: format!("MimiClip {name}"),
        url: String::new(),
        notes: v["notes"].as_str().unwrap_or_default().to_string(),
        prerelease: true,
        blocked: v["blocked"].as_str().filter(|b| !b.is_empty()).map(str::to_string),
        assets: files.map_or_default(|a| a.iter().filter_map(|f| asset(f, "url", &download)).collect()),
    })
}

pub fn private(server: &str, key: &str) -> Result<Option<Release>, String> {
    let v = Client::new(server).act("/v1/beta", serde_json::json!({ "key": key })).map_err(|t| t.message)?;
    Ok(parse_private(server, &v))
}

fn best_of(found: Vec<Result<Vec<Release>, String>>, beta: bool, current: &str) -> Result<Option<Release>, String> {
    let list: Vec<Release> = found.iter().flatten().flatten().cloned().collect();
    match newest(&list, beta, current) {
        Some(r) => Ok(Some(r)),
        None => found.into_iter().find_map(Result::err).map_or(Ok(None), Err),
    }
}

pub fn check(beta: bool, key: &str) -> Result<Option<Release>, String> {
    let mut found = vec![public()];
    if beta && !key.is_empty() {
        found.push(private(&home(), key).map(|r| r.into_iter().collect()));
    }
    best_of(found, beta, &current())
}

fn public() -> Result<Vec<Release>, String> {
    let Some(repo) = REPOSITORY.strip_prefix("https://github.com/") else {
        return Err("Update checks aren't set up yet.".into());
    };
    let url = format!("https://api.github.com/repos/{repo}/releases?per_page=20");
    let ask = Ask::get(&url, 15).follow(5).header("Accept", "application/vnd.github+json").header("User-Agent", "MimiClip-update-check");
    match ask.text("GitHub", None)? {
        (200, list) => parse_releases(&list),
        (403 | 429, _) => Err("GitHub is getting too many requests from your network. Try again in an hour.".into()),
        (code, _) => Err(format!("GitHub answered with error {code}. Try again later.")),
    }
}

pub fn is_beta() -> bool {
    CURRENT.contains('-')
}

pub fn current() -> String {
    std::env::var("MIMICLIP_PRETEND_VERSION").ok().filter(|v| version(v).is_some()).unwrap_or_else(|| CURRENT.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::SERVER;

    #[test]
    fn version_order() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v0.1.10", "0.1.9"));
        assert!(is_newer("1.0.0", "1.0.0-beta.2"));
        assert!(!is_newer("1.0.0-beta.2", "1.0.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(is_newer("0.2.0-beta.10", "0.2.0-beta.2"));
        assert!(!is_newer("1.2.0+test", "1.2.0"));
        assert!(!is_newer("nightly", "0.1.0"));
    }

    #[test]
    fn keeps_only_this_projects_downloads() {
        let json = format!(
            r#"[{{"tag_name":"0.2.0","html_url":"","body":"","prerelease":false,"draft":false,"assets":[
                {{"name":"SHA256SUMS.txt","size":211,"browser_download_url":"{REPOSITORY}/releases/download/0.2.0/SHA256SUMS.txt"}},
                {{"name":"evil.exe","size":1,"browser_download_url":"https://example.com/evil.exe"}}
            ]}}]"#
        );
        let r = &parse_releases(&json).unwrap()[0];
        assert_eq!(r.assets.len(), 1);
        assert_eq!(r.asset("SHA256SUMS.txt").unwrap().size, 211);
    }

    #[test]
    fn picks_newest_on_channel() {
        let json = r#"[
            {"tag_name":"v0.3.0-beta.1","name":"Beta","html_url":"u3","body":"","prerelease":true,"draft":false},
            {"tag_name":"v0.2.1","name":"Fixes","html_url":"u21","body":"notes","prerelease":false,"draft":false},
            {"tag_name":"v0.2.0","name":"Big","html_url":"u2","body":"","prerelease":false,"draft":false},
            {"tag_name":"v9.9.9","name":"Draft","html_url":"x","body":"","prerelease":false,"draft":true}
        ]"#;
        let list = parse_releases(json).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].tag, "v0.3.0-beta.1");
        assert_eq!(newest(&list, false, "0.1.0").unwrap().version, "0.2.1");
        assert_eq!(newest(&list, true, "0.1.0").unwrap().version, "0.3.0-beta.1");
        assert_eq!(newest(&list, false, "0.2.1"), None);
    }

    fn private_beta(version: &str) -> Json {
        let file = |name: &str, host: &str| serde_json::json!({ "name": name, "size": 7, "url": format!("{host}/beta/{name}?k=1") });
        serde_json::json!({ "version": version, "notes": "- New", "files": [file("SHA256SUMS.txt", SERVER), file("evil.exe", "https://example.com")] })
    }

    #[test]
    fn private_betas_only_come_from_the_beta_server() {
        let r = parse_private(SERVER, &private_beta("0.3.0-beta.2")).unwrap();
        assert!(r.private() && r.prerelease && r.url.is_empty());
        assert_eq!((r.version.as_str(), r.notes.as_str(), r.assets.len()), ("0.3.0-beta.2", "- New", 1));
        assert_eq!(r.asset("SHA256SUMS.txt").unwrap().size, 7);
        assert_eq!(parse_private("https://mimiclip.cc.example.com", &private_beta("0.3.0-beta.2")).unwrap().assets, vec![]);
        for nothing in ["", "../../x", "newest"] {
            assert_eq!(parse_private(SERVER, &private_beta(nothing)), None);
        }
    }

    #[test]
    fn the_newest_build_wins_wherever_it_comes_from() {
        let public = |tag: &str| parse_releases(&format!(r#"[{{"tag_name":"{tag}"}}]"#)).unwrap();
        let private = |v: &str| vec![parse_private(SERVER, &private_beta(v)).unwrap()];
        let pick = |found, now: &str| best_of(found, true, now).map(|r| r.map(|r| r.version));
        let version = |v: &str| Ok(Some(v.to_string()));
        assert_eq!(pick(vec![Ok(public("0.2.0")), Ok(private("0.3.0-beta.1"))], "0.2.0"), version("0.3.0-beta.1"));
        assert_eq!(pick(vec![Ok(public("0.3.0")), Ok(private("0.3.0-beta.1"))], "0.2.0"), version("0.3.0"));
        assert_eq!(pick(vec![Err("no".into()), Ok(private("0.3.0-beta.1"))], "0.2.0"), version("0.3.0-beta.1"));
        assert_eq!(pick(vec![Ok(public("0.3.0")), Err("bad key".into())], "0.2.0"), version("0.3.0"));
        assert_eq!(pick(vec![Ok(public("0.2.0")), Err("bad key".into())], "0.2.0"), Err("bad key".into()));
        assert_eq!(pick(vec![Ok(public("0.2.0")), Ok(vec![])], "0.2.0"), Ok(None));
    }
}
