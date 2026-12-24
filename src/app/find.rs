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

const ENTRIES: &[Entry] = &[
    e(General, "Starting and closing", "Launch when I log in", "startup boot windows autostart background minimized"),
    e(General, "Starting and closing", "Start the replay buffer by itself", "autostart open record automatically"),
    e(General, "Starting and closing", "Close to the tray", "close window exit quit background keep recording system icon"),
    e(General, "When a clip is saved", "Popup over games", "overlay notification message"),
    e(General, "When a clip is saved", "Desktop notification", "alert message popup"),
    e(General, "When a clip is saved", "Save sound", "volume noise play chime"),
    e(General, "When a clip is saved", "Open new clips in the editor", "after saving edit"),
    e(General, "Discord status", "Discord status", "rich presence playing activity rpc"),
    e(General, "Library", "Ask before deleting clips", "confirm trash remove"),
    e(Appearance, "Theme", "Theme", "skin style look colour color dark black anime cute furry fox paws gaming neon nature simple pride"),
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
    e(Storage, "Clips folder", "Clips folder", "location drive move path save where"),
    e(Storage, "Automatic cleanup", "Automatic cleanup", "delete old space limit disk full trash"),
    e(Import, "Clips from other apps", "Import clips", "medal obs steelseries nvidia outplayed folder move remove delete old trash"),
    e(Export, "Defaults for new edits", "Export quality and file name", "preset codec audio format hdr"),
    e(Export, "GIFs", "GIFs", "size loop width"),
    e(Export, "Editor", "Editor defaults", "zoom blur undo steps tabs"),
    e(Export, "After exporting", "Show the file after exporting", "folder explorer open"),
    e(Sharing, "Post to Discord", "Post to Discord", "webhook channel upload automatic slowly game smooth"),
    e(Sharing, "Discord copies", "Discord size limit", "10 mb nitro shrink compress small"),
    e(Sharing, "Send to phone", "Send to phone", "qr code mobile wifi"),
    e(Sharing, "Your setup", "Share your settings", "setup friends file backup import export"),
    e(Together, "", "Clip Together", "friends same moment group"),
    e(Account, "Account", "Account and sign-in", "username password login register create"),
    e(
        Account,
        "Account",
        "Your profile, user ID and top 5 games",
        "edit name picture banner colours pronouns status links privacy most played local time timezone clock",
    ),
    e(Account, "Community and accounts", "Turn the community on or off", "friends messages posts social hide disable"),
    e(Account, "Notifications", "Messages, group chats and friend requests", "notify popup alert live connected posts invites"),
    e(Account, "Looks", "My profile in the sidebar", "avatar name picture hide show streamer privacy shortcut"),
    e(Account, "Looks", "Other people's styles, badges and pictures", "profile effects frames move play clips pride flags lfg"),
    e(Account, "Looks", "Pasting and sending messages", "enter send paste drop drag copy pictures files videos"),
    e(Account, "Posting", "Posting clips", "size copy game name upload share"),
    e(Account, "Space on this computer", "Pictures and clips from the community", "cache clear storage downloads"),
    e(Account, "Two-step sign-in", "Two-step sign-in", "2fa authenticator code security"),
    e(Account, "Email", "Email for a forgotten password", "reset recover mail address"),
    e(Account, "Signed in on", "Computers you're signed in on", "devices sessions sign out everywhere"),
    e(Account, "Your data", "Get a copy of your data", "download export privacy"),
    e(Account, "Delete account", "Delete your account", "remove close"),
    e(Updates, "This version", "Check for updates", "new version download install"),
    e(Updates, "Update settings", "Update settings", "automatic beta channel start key private early access"),
    e(Updates, "What's new", "What's new", "changes changelog version"),
    e(Encoders, "Encoders detected on this PC", "Encoders", "gpu cpu nvenc amf vaapi test"),
    e(Advanced, "Troubleshooting", "Logs", "log terminal export report problem help"),
    e(Advanced, "Folders & caches", "Folders and caches", "clear thumbnails settings folder"),
    e(Advanced, "Reset", "Reset settings", "default restore"),
    e(Uninstall, "Uninstall MimiClip", "Uninstall", "remove delete everything"),
    e(About, "", "About and the welcome tour", "version credits tutorial help"),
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
        ] {
            assert!(names(typed).contains(&wanted), "{typed} finds {:?}", names(typed));
        }
        assert_eq!(names("theme")[0], "Theme", "names come before other words");
        assert!(!names("mic").contains(&"Uninstall"), "MimiClip isn't a microphone");
        assert!(names("  ").is_empty() && names("qwertyuiop").is_empty());
    }

    #[test]
    fn every_result_leads_to_a_card_that_exists() {
        let sources = [
            include_str!("../app.rs"),
            include_str!("account.rs"),
            include_str!("auto_record.rs"),
            include_str!("buttons.rs"),
            include_str!("cam.rs"),
            include_str!("games.rs"),
            include_str!("importing.rs"),
            include_str!("pad.rs"),
            include_str!("profiles.rs"),
            include_str!("screenshot.rs"),
            include_str!("session.rs"),
            include_str!("settings.rs"),
        ];
        for e in ENTRIES.iter().filter(|e| !e.card.is_empty()) {
            let title = format!("(ui, \"{}\"", e.card);
            assert!(sources.iter().any(|s| s.contains(&title)), "{} points to {}", e.name, e.card);
        }
    }
}
