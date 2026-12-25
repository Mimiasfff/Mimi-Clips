use super::SettingsPage::{self, *};

pub struct Entry {
    pub page: SettingsPage,
    pub card: &'static str,
    pub name: &'static str,
    words: &'static str,
}

const fn e(page: SettingsPage, card: &'static str, name: &'static str, words: &'static str) -> Entry {
    Entry { page, card, name, words }
}

pub const ENTRIES: &[Entry] = &[
    e(General, "Starting and closing", "Launch when I log in", "startup boot windows autostart background minimized"),
    e(General, "Starting and closing", "Start the replay buffer by itself", "autostart open record automatically"),
    e(General, "Starting and closing", "Close to the tray", "close window exit quit background keep recording system icon"),
    e(General, "When a clip is saved", "Popup over games", "overlay notification message"),
    e(General, "When a clip is saved", "Desktop notification", "alert message popup"),
    e(General, "When a clip is saved", "Save sound", "volume noise play chime"),
    e(General, "When a clip is saved", "Open new clips in the editor", "after saving edit"),
    e(
        General,
        "Streamer mode",
        "Streamer mode",
        "hide names messages codes private privacy obs streamlabs xsplit twitch youtube live stream viewers screen share someone",
    ),
    e(General, "Discord status", "Discord status", "rich presence playing activity rpc"),
    e(General, "Library", "Ask before deleting clips", "confirm trash remove"),
    e(General, "Library", "A year ago today", "memories on this day anniversary earlier years old clips flashback"),
    e(Themes, "", "Theme", "skin style look colour color dark black light anime cute furry fox paws gaming neon nature simple pride"),
    e(Themes, "", "Build a theme", "own make create design custom colours colors script preset"),
    e(Themes, "Seasons", "Seasons", "winter spring summer autumn fall halloween christmas new year snow leaves holiday festive seasonal"),
    e(Themes, "My themes", "My own themes", "custom css file folder vencord betterdiscord make edit editor create import add"),
    e(Themes, "Ready-made themes", "Ready-made themes", "glass paper light terminal sunset candy blueprint oled contrast"),
    e(Themes, "What themes may change", "What themes may change", "fonts pictures corners shadows readable"),
    e(Themes, "Themes from links", "Themes from links", "online github url css download"),
    e(Themes, "QuickCSS", "QuickCSS", "custom css code editor"),
    e(Themes, "Save this look", "Presets", "save look switch custom theme"),
    e(Appearance, "Size & layout", "Interface size", "zoom scale text font bigger smaller"),
    e(Appearance, "Size & layout", "Clip card size", "thumbnails grid bigger smaller"),
    e(Appearance, "Size & layout", "Clips page header", "banner top hide small large"),
    e(Appearance, "Size & layout", "Recording choices on the Clips page", "home games only full desktop session tiles hide"),
    e(Appearance, "Size & layout", "Log terminal in the sidebar", "logs menu"),
    e(Appearance, "Size & layout", "Full explanations", "help text hints more"),
    e(Appearance, "Decorations", "Decorations and animations", "paws hearts petals stars flag ribbon moving"),
    e(Appearance, "Colours", "Accent colours", "color"),
    e(Appearance, "Your pictures", "Header and background pictures", "image banner wallpaper photo"),
    e(Hotkeys, "Global shortcuts", "Keyboard shortcuts", "hotkey key bind save clip mark start stop buffer"),
    e(Hotkeys, "Clip by voice", "Clip by voice", "say speak talk words clip that hands free microphone mic command teach listen"),
    e(Hotkeys, "Controller", "Controller buttons", "gamepad xbox playstation pad rumble"),
    e(Hotkeys, "Short clips and marks", "Short clip length", "seconds mark moment"),
    e(Hotkeys, "Screenshots", "Screenshots", "picture png jpg clipboard folder capture"),
    e(Hotkeys, "Command line", "Command line", "stream deck script mimiclip save"),
    e(Recording, "Video", "Monitor", "screen display capture desktop"),
    e(Recording, "Video", "Video quality", "bitrate size sharp"),
    #[cfg(windows)]
    e(Recording, "Video", "Picture size", "resolution 1080p 1440p 900p 720p 4k native scale smaller gpu"),
    #[cfg(windows)]
    e(Recording, "Video", "Graphics card use", "gpu usage percent limit load lag performance fps drops light"),
    #[cfg(windows)]
    e(Recording, "Video", "How small Auto may go", "smallest picture size 1080p 900p 720p gpu usage"),
    e(Recording, "Video", "Frame rate", "fps 60 120 144 240 smooth"),
    e(Recording, "Video", "Replay length", "seconds minutes buffer how long clip"),
    e(Recording, "Video", "Mouse cursor", "pointer show hide"),
    e(Recording, "More video options", "Encoder and codec", "h264 hevc h265 av1 nvenc amf quick sync gpu cpu preset"),
    e(Recording, "More video options", "HDR", "brightness washed out colours"),
    e(Recording, "More video options", "Keep the buffer in RAM or on disk", "memory ssd"),
    #[cfg(windows)]
    e(Recording, "More video options", "Encoder effort", "preset light balanced quality gpu usage nvenc amf quick sync"),
    #[cfg(windows)]
    e(Recording, "More video options", "Encoder speed", "amd amf power saving full gpu usage percent watt"),
    #[cfg(windows)]
    e(Recording, "More video options", "Frame timing", "steady constant variable frame rate vfr cfr premiere davinci resolve"),
    #[cfg(windows)]
    e(Recording, "More video options", "Compatibility mode", "gdi black screen capture fails"),
    #[cfg(unix)]
    e(Recording, "Recording engine", "Recording engine", "gpu screen recorder ffmpeg wayland x11"),
    e(Recording, "When to record", "Record only in games", "desktop games only automatic start stop"),
    e(Recording, "Full session recording", "Full session recording", "whole match long video split"),
    e(Recording, "Webcam layer", "Webcam", "camera facecam face cam"),
    e(Recording, "Button overlay", "Button overlay", "keys keyboard mouse input presses show"),
    e(Audio, "Audio channels", "Microphone", "mic voice input device"),
    e(Audio, "Audio channels", "Game, chat and music tracks", "sound channels separate device headset spotify discord"),
    e(Audio, "Apps playing audio right now", "Which app goes where", "sound spotify discord chat music"),
    e(Audio, "Mic noise removal", "Mic noise removal", "background fan hum hiss clean"),
    e(Audio, "Lower sound when someone talks", "Lower sound when someone talks", "ducking music voice quieter"),
    e(Games, "Automatic detection", "Game detection", "name tag playing"),
    e(Games, "Settings per game", "Settings per game", "profile own length quality"),
    e(Games, "Your games", "Add a game", "custom missing not detected wrong name exe"),
    e(Moments, "", "Automatic clips", "kill ace goal win counter-strike cs2 dota rocket league auto"),
    e(Moments, "Loud moments", "Loud moments", "shout scream laugh yell noise voice microphone discord auto clip marker"),
    #[cfg(windows)]
    e(
        Moments,
        "Things on screen",
        "Things on screen",
        "any every other game valorant siege rainbow six r6 r6s apex fortnite overwatch kill ace win banner picture show teach recognise look watch",
    ),
    e(Storage, "Clips folder", "Clips folder", "location drive move path save where"),
    e(Storage, "After playing", "After playing", "new clips banner highlight reel notification game closed evening"),
    e(Storage, "After playing", "Quick sort", "review triage go through one by one keep trash favourite post keys automatically open"),
    e(Storage, "Make old clips smaller", "Make old clips smaller", "shrink compress space reduce size archive disk full"),
    e(Storage, "Automatic cleanup", "Automatic cleanup", "delete old space limit disk full trash"),
    e(Import, "Clips from other apps", "Import clips", "medal obs steelseries nvidia outplayed folder move remove delete old trash"),
    e(Export, "Defaults for new edits", "Export quality and file name", "preset codec audio format hdr"),
    e(Export, "GIFs", "GIFs", "size loop width"),
    e(Export, "Editor", "Editor defaults", "zoom blur undo steps tabs"),
    e(Export, "Captions", "Captions", "subtitles speech text words voice transcribe write talk"),
    e(Export, "Captions", "Speech model", "whisper download size better captions delete"),
    e(Export, "How captions look", "How captions look", "subtitles colour color size outline box capital letters"),
    e(
        Export,
        "Videos from several clips",
        "All angles in one video",
        "friends clip together side by side split screen switch pov multicam",
    ),
    e(Export, "Videos from several clips", "Montages", "song music compilation join combine several clips together highlight"),
    e(Export, "Videos from several clips", "Highlight reels", "best moments automatic montage evening session recap length"),
    e(Export, "After exporting", "Show the file after exporting", "folder explorer open"),
    e(Sharing, "Post to Discord", "Post to Discord", "webhook channel upload automatic slowly game smooth wait later lag"),
    e(Sharing, "Discord copies", "Discord size limit", "10 mb nitro shrink compress small"),
    e(Sharing, "Send to phone", "Send to phone", "qr code mobile wifi"),
    e(Sharing, "Your setup", "Share your settings", "setup friends file backup import export"),
    e(Together, "", "Clip Together", "friends same moment group"),
    e(Together, "Ask for their angle", "Ask for their angle", "friends clip same moment view request message who was with me"),
    e(Account, "Account", "Account and sign-in", "username password login register create"),
    e(
        Account,
        "Account",
        "Your profile, user ID and top 5 games",
        "edit name picture banner colours pronouns status links privacy most played local time timezone clock",
    ),
    e(Account, "Community and accounts", "Turn the community on or off", "friends messages posts social hide disable"),
    e(Account, "Notifications", "Messages, group chats and friend requests", "notify popup alert live connected posts invites"),
    e(Account, "Notifications", "Likes, comments and tags", "notify popup alert tagged hearts answers replies"),
    e(Account, "Looks", "My profile in the sidebar", "avatar name picture hide show streamer privacy shortcut"),
    e(Account, "Looks", "Other people's styles, badges and pictures", "profile effects frames move play clips pride flags lfg"),
    e(Account, "Looks", "Pasting and sending messages", "enter send paste drop drag copy pictures files videos"),
    e(Account, "Looks", "Show likes and comments", "hearts hide turn off"),
    e(Account, "Posting", "Posting clips", "size copy smaller smallest quality mb game name upload share"),
    e(Account, "Posting", "Wait with posts until my game is closed", "upload lag slow internet connection later ping"),
    e(Account, "Posting", "Watch links", "share link browser discord embed without account"),
    e(
        Account,
        "Clips from my matches",
        "Clips from my matches",
        "find found me i'm in other players teammates opponents tag that's counter-strike dota rocket",
    ),
    e(Account, "Space on this computer", "Pictures and clips from the community", "cache clear storage downloads"),
    e(Account, "Account", "Switch accounts", "second other alt add saved password remember"),
    e(Account, "Recovery codes", "Recovery codes", "forgot forgotten password reset lost phone back"),
    e(
        Account,
        "Two-step sign-in",
        "Two-step sign-in",
        "2fa authenticator code security authy google windows hello fingerprint face pin email",
    ),
    e(Account, "Email", "Email for a forgotten password", "reset recover mail address"),
    e(Account, "Signed in on", "Computers you're signed in on", "devices sessions sign out everywhere"),
    e(Account, "Your data", "Get a copy of your data", "download export privacy"),
    e(Account, "Delete account", "Delete your account", "remove close"),
    e(Updates, "This version", "Check for updates", "new version download install"),
    e(Updates, "Update settings", "Update settings", "automatic beta channel start key private early access"),
    e(Updates, "Update settings", "Blue light on new settings", "blinking dot point out hide turn off"),
    e(Updates, "What's new", "What's new", "changes changelog version"),
    e(Advanced, "Troubleshooting", "Logs", "log terminal export report problem help"),
    e(Advanced, "Encoders detected on this PC", "Encoders", "gpu cpu nvenc amf vaapi test"),
    e(Advanced, "Folders & caches", "Folders and caches", "clear thumbnails settings folder"),
    e(Advanced, "Reset", "Reset settings", "default restore"),
    e(Uninstall, "Uninstall MimiClip", "Uninstall", "remove delete everything"),
    e(About, "", "About and the welcome tour", "version credits tutorial help"),
    e(About, "Feedback", "Send feedback", "report bug problem broken idea suggest missing contact help button"),
];

fn starts_a_word(text: &str, typed: &str) -> bool {
    text.match_indices(typed).any(|(at, _)| !text[..at].ends_with(char::is_alphanumeric))
}

pub fn search(what: &str) -> Vec<&'static Entry> {
    let words: Vec<String> = what.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return vec![];
    }
    let mut found: Vec<(bool, &Entry)> = ENTRIES
        .iter()
        .filter_map(|e| {
            let name = e.name.to_lowercase();
            let all = format!("{name} {} {} {}", e.card.to_lowercase(), super::settings::page_name(e.page).to_lowercase(), e.words);
            words.iter().all(|w| starts_a_word(&all, w)).then(|| (!words.iter().all(|w| starts_a_word(&name, w)), e))
        })
        .collect();
    found.sort_by_key(|(only_words, _)| *only_words);
    found.into_iter().map(|(_, e)| e).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(what: &str) -> Vec<&'static str> {
        search(what).iter().map(|e| e.name).collect()
    }

    #[test]
    fn everyday_words_find_the_setting() {
        for (typed, wanted) in [
            ("fps", "Frame rate"),
            ("Mic", "Microphone"),
            ("webhook", "Post to Discord"),
            ("face cam", "Webcam"),
            ("ducking", "Lower sound when someone talks"),
            ("bigger text", "Interface size"),
            ("hotkey", "Keyboard shortcuts"),
            ("2FA", "Two-step sign-in"),
            ("medal", "Import clips"),
            ("friend requests", "Messages, group chats and friend requests"),
            ("paste pictures", "Pasting and sending messages"),
            ("pride flags", "Other people's styles, badges and pictures"),
            ("tray", "Close to the tray"),
            ("delete account", "Delete your account"),
            ("forgot", "Email for a forgotten password"),
            ("likes", "Show likes and comments"),
            ("watch link", "Watch links"),
            ("i'm in", "Clips from my matches"),
            ("obs", "Streamer mode"),
            ("clip that", "Clip by voice"),
            #[cfg(windows)]
            ("valorant", "Things on screen"),
            #[cfg(windows)]
            ("r6s", "Things on screen"),
            #[cfg(windows)]
            ("rainbow six", "Things on screen"),
        ] {
            assert!(names(typed).contains(&wanted), "{typed} finds {:?}", names(typed));
        }
        assert_eq!(names("theme")[0], "Theme", "names come before other words");
        assert!(!names("mic").contains(&"Uninstall"), "MimiClip isn't a microphone");
        assert!(names("  ").is_empty() && names("qwertyuiop").is_empty());
    }

    #[test]
    fn every_result_leads_to_a_card_that_exists() {
        fn read(dir: &std::path::Path, all: &mut String) {
            for file in std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()) {
                if file.is_dir() {
                    read(&file, all);
                } else {
                    all.push_str(&std::fs::read_to_string(&file).unwrap());
                }
            }
        }
        let mut sources = String::new();
        read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut sources);
        for e in ENTRIES.iter().filter(|e| !e.card.is_empty()) {
            let title = format!("(ui, \"{}\"", e.card);
            assert!(sources.contains(&title), "{} points to {}", e.name, e.card);
        }
    }
}
