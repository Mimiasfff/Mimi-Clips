use crate::controller::Button;
use crate::encoders::Codec;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backend {
    Gsr,
    Ffmpeg,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShotFormat {
    Png,
    Jpg,
}

impl ShotFormat {
    pub fn ext(self) -> &'static str {
        match self {
            ShotFormat::Png => "png",
            ShotFormat::Jpg => "jpg",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomGame {
    pub name: String,
    pub path: PathBuf,
}

impl CustomGame {
    pub fn file_name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaxRes {
    Native,
    P1440,
    P1080,
    P720,
}

impl MaxRes {
    pub const ALL: [MaxRes; 4] = [MaxRes::Native, MaxRes::P1440, MaxRes::P1080, MaxRes::P720];
    pub fn label(self) -> &'static str {
        match self {
            MaxRes::Native => "Native",
            MaxRes::P1440 => "1440p",
            MaxRes::P1080 => "1080p",
            MaxRes::P720 => "720p",
        }
    }
    #[cfg(unix)]
    pub fn gsr(self) -> Option<&'static str> {
        match self {
            MaxRes::Native => None,
            MaxRes::P1440 => Some("2560x1440"),
            MaxRes::P1080 => Some("1920x1080"),
            MaxRes::P720 => Some("1280x720"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GsrEncoder {
    Gpu,
    Vulkan,
    Cpu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Medium,
    High,
    VeryHigh,
    Ultra,
}

impl Quality {
    pub const ALL: [Quality; 4] = [Quality::Medium, Quality::High, Quality::VeryHigh, Quality::Ultra];
    pub fn label(self) -> &'static str {
        match self {
            Quality::Medium => "Medium",
            Quality::High => "High",
            Quality::VeryHigh => "Very high",
            Quality::Ultra => "Ultra",
        }
    }
    #[cfg(unix)]
    pub fn gsr(self) -> &'static str {
        match self {
            Quality::Medium => "medium",
            Quality::High => "high",
            Quality::VeryHigh => "very_high",
            Quality::Ultra => "ultra",
        }
    }
    pub fn bpp(self) -> f64 {
        match self {
            Quality::Medium => 0.05,
            Quality::High => 0.08,
            Quality::VeryHigh => 0.12,
            Quality::Ultra => 0.18,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Game,
    Chat,
    Mic,
    Music,
}

impl TrackKind {
    pub fn label(self) -> &'static str {
        match self {
            TrackKind::Game => "Game",
            TrackKind::Chat => "Chat",
            TrackKind::Mic => "Mic",
            TrackKind::Music => "Music",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioTrack {
    pub kind: TrackKind,
    pub enabled: bool,
    pub apps: Vec<String>,
    /// The device this track records. Empty means apps: the ones listed for
    /// Chat and Music, every other app for Game. Mic uses `default_input` for
    /// the default microphone.
    pub device: String,
    /// The device's name when it was picked, shown while it's unplugged.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device_name: String,
}

impl AudioTrack {
    /// Game, Chat and Music record apps unless a device is picked for them.
    pub fn records_apps(&self) -> bool {
        self.kind != TrackKind::Mic && self.device.is_empty()
    }

    pub fn defaults() -> Vec<AudioTrack> {
        let v = |xs: &[&str]| xs.iter().map(std::string::ToString::to_string).collect::<Vec<_>>();
        vec![
            AudioTrack { kind: TrackKind::Game, enabled: true, apps: vec![], device: String::new(), device_name: String::new() },
            AudioTrack {
                kind: TrackKind::Chat,
                enabled: true,
                apps: v(&[
                    "discord",
                    "vesktop",
                    "webcord",
                    "legcord",
                    "fluxer",
                    "teamspeak",
                    "ts3client",
                    "mumble",
                    "element",
                    "slack",
                    "zoom",
                ]),
                device: String::new(),
                device_name: String::new(),
            },
            AudioTrack { kind: TrackKind::Mic, enabled: true, apps: vec![], device: "default_input".into(), device_name: String::new() },
            AudioTrack {
                kind: TrackKind::Music,
                enabled: true,
                apps: v(&[
                    "spotify",
                    "tidal-hifi",
                    "cider",
                    "youtube music",
                    "feishin",
                    "strawberry",
                    "elisa",
                    "rhythmbox",
                    "audacious",
                    "amberol",
                    "spot",
                ]),
                device: String::new(),
                device_name: String::new(),
            },
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub clips_dir: PathBuf,
    pub backend: Backend,
    pub autostart_buffer: bool,
    pub record_when: RecordWhen,
    /// Games only: seconds to keep recording after the game closes.
    pub game_stop_delay: u32,
    /// Games only: say when recording starts and stops.
    pub game_record_notify: bool,
    pub controller: ControllerSettings,
    pub import: ImportSettings,
    pub phone: PhoneSettings,
    pub post: PostSettings,
    pub mic_cleanup: MicCleanup,
    pub webcam: WebcamSettings,
    pub replay_seconds: u32,
    pub short_save_seconds: u32,
    pub fps: u32,
    pub quality: Quality,
    pub codec: Codec,
    pub gsr_capture: String,
    pub gsr_encoder: GsrEncoder,
    #[cfg(windows)]
    pub monitor: String,
    #[cfg(windows)]
    pub compatibility_capture: bool,
    /// AMD recording preset, independent of the target bitrate and exports.
    #[cfg(windows)]
    pub amf_balanced: bool,
    #[cfg(windows)]
    pub nvenc_balanced: bool,
    #[cfg(windows)]
    pub qsv_balanced: bool,
    pub show_cursor: bool,
    pub replay_in_ram: bool,
    pub resource_saver: bool,
    pub max_res: MaxRes,
    pub custom_games: Vec<CustomGame>,
    pub folders: Vec<String>,
    pub screenshot_format: ShotFormat,
    pub screenshot_monitor: String,
    pub screenshot_clipboard: bool,
    pub ffmpeg_encoder: String,
    pub audio_tracks: Vec<AudioTrack>,
    pub merge_audio: bool,
    pub notifications: bool,
    pub ingame_popup: bool,
    pub close_to_background: bool,
    pub organize_by_game: bool,
    pub export_encoder: String,

    pub welcome_seen: bool,
    pub start_minimized: bool,
    pub save_sound: bool,
    pub save_sound_file: Option<PathBuf>,
    pub save_sound_volume: f32,
    pub confirm_trash: bool,
    pub open_editor_after_save: bool,

    pub theme: String,
    pub decorations: bool,
    pub deco_density: f32,
    pub animations: bool,
    pub flag_ribbon: bool,
    pub accent_override: Option<[u8; 3]>,
    pub accent2_override: Option<[u8; 3]>,
    pub hero_image: Option<PathBuf>,
    pub bg_image: Option<PathBuf>,
    pub bg_opacity: f32,
    pub ui_scale: f32,
    pub card_size: CardSize,

    pub export_preset: usize,
    pub export_codec: Codec,
    pub export_audio_kbps: u32,
    pub discord_mb: f64,
    pub export_name_template: String,
    pub reveal_after_export: bool,

    pub cleanup_enabled: bool,
    pub cleanup_max_gb: f32,
    pub cleanup_max_days: u32,

    pub discord_status: bool,
    pub overlay_presets: Vec<crate::image_overlay::OverlayPreset>,

    pub update_check: bool,
    pub update_channel: UpdateChannel,
    pub last_update_check: Option<i64>,
    pub skipped_version: Option<String>,

    pub debug_log: bool,
}

/// Controller shortcuts. Off until the user turns them on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControllerSettings {
    pub enabled: bool,
    pub save: Vec<Button>,
    pub save_short: Vec<Button>,
    pub mark: Vec<Button>,
    pub screenshot: Vec<Button>,
    pub toggle: Vec<Button>,
    /// How long the buttons have to be held, in milliseconds.
    pub hold_ms: u32,
    /// Rumble when a clip, mark or screenshot is taken (Windows).
    pub rumble: bool,
}

impl Default for ControllerSettings {
    fn default() -> Self {
        ControllerSettings {
            enabled: false,
            save: vec![Button::Back, Button::RB],
            save_short: vec![],
            mark: vec![],
            screenshot: vec![],
            toggle: vec![],
            hold_ms: 300,
            rumble: true,
        }
    }
}

/// Which corner the webcam goes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];
    pub fn label(self) -> &'static str {
        match self {
            Corner::TopLeft => "Top left",
            Corner::TopRight => "Top right",
            Corner::BottomLeft => "Bottom left",
            Corner::BottomRight => "Bottom right",
        }
    }
}

/// The webcam in one clip: where it goes and whether it shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebcamLayer {
    pub show: bool,
    pub corner: Corner,
    /// Width, as a share of the video's.
    pub size: f32,
    /// The camera's width over its height.
    pub aspect: f32,
}

impl Default for WebcamLayer {
    fn default() -> Self {
        WebcamLayer { show: true, corner: Corner::BottomRight, size: 0.25, aspect: 16.0 / 9.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebcamSettings {
    /// Record the camera while the replay buffer runs.
    pub enabled: bool,
    /// The camera: its name on Windows, its /dev/video path on Linux.
    pub device: String,
    /// Recorded this many pixels tall.
    pub height: u32,
    /// Where new clips put it.
    pub layer: WebcamLayer,
    /// Moves the camera later (or earlier, below zero) to match the game.
    pub offset_ms: i32,
}

impl Default for WebcamSettings {
    fn default() -> Self {
        WebcamSettings { enabled: false, device: String::new(), height: 480, layer: WebcamLayer::default(), offset_ms: 0 }
    }
}

/// How hard Mic noise removal works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NoiseLevel {
    Light,
    #[default]
    Medium,
    Strong,
}

impl NoiseLevel {
    pub const ALL: [NoiseLevel; 3] = [NoiseLevel::Light, NoiseLevel::Medium, NoiseLevel::Strong];
    pub fn label(self) -> &'static str {
        match self {
            NoiseLevel::Light => "Light: hum, rumble and hiss",
            NoiseLevel::Medium => "Medium: also quiets the room between words",
            NoiseLevel::Strong => "Strong: the most, but can soften very quiet speech",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MicCleanup {
    /// Take background noise out of the mic track in exports and shares.
    pub enabled: bool,
    pub level: NoiseLevel,
}

/// A Discord channel to post clips in, through a webhook made in Discord.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscordChannel {
    /// What MimiClip calls it.
    pub name: String,
    /// The webhook link. Anyone with it can post in the channel.
    pub url: String,
    /// The most Discord takes there per file, in MiB.
    pub limit_mb: u32,
    /// What the post says, with {game}, {title}, {date} and {duration} filled in.
    pub message: String,
    /// Post under this name instead of the webhook's own.
    pub username: String,
    /// Post every new clip here.
    pub auto_post: bool,
    /// Where it posts, for links to a post.
    pub guild_id: String,
    pub channel_id: String,
}

impl Default for DiscordChannel {
    fn default() -> Self {
        DiscordChannel {
            name: String::new(),
            url: String::new(),
            limit_mb: 20,
            message: "{title}".into(),
            username: String::new(),
            auto_post: false,
            guild_id: String::new(),
            channel_id: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostSettings {
    /// Offer Post to Discord on clips.
    pub enabled: bool,
    pub channels: Vec<DiscordChannel>,
    /// The webhook last posted to, by its id.
    pub last: String,
    /// Send H.264, which plays everywhere, when a clip is in something else.
    pub compatible: bool,
}

impl Default for PostSettings {
    fn default() -> Self {
        PostSettings { enabled: true, channels: Vec::new(), last: String::new(), compatible: true }
    }
}

/// What Send to phone sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PhoneSend {
    /// The clip itself when a phone plays it well, or else a copy that it does.
    #[default]
    Auto,
    Original,
    /// H.264, all audio mixed into one track, 1080p at most.
    Friendly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhoneSettings {
    /// Offer Send to phone on clips.
    pub enabled: bool,
    pub send: PhoneSend,
    /// The link stops working after this many minutes.
    pub minutes: u32,
    /// 0 picks any free port.
    pub port: u16,
}

impl Default for PhoneSettings {
    fn default() -> Self {
        PhoneSettings { enabled: true, send: PhoneSend::Auto, minutes: 15, port: 0 }
    }
}

/// Copy imported clips, or move them out of the other app's folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ImportMode {
    #[default]
    Copy,
    Move,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportSettings {
    /// Point out clips from other apps in the library.
    pub suggest: bool,
    pub mode: ImportMode,
    /// Put imported clips in a folder named after the app they came from.
    pub tag_folder: bool,
    /// Auto-cleanup leaves imported clips alone.
    pub keep_from_cleanup: bool,
}

impl Default for ImportSettings {
    fn default() -> Self {
        ImportSettings { suggest: true, mode: ImportMode::Copy, tag_folder: true, keep_from_cleanup: true }
    }
}

/// When the replay buffer records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RecordWhen {
    /// The whole desktop, whenever the replay buffer is on.
    #[default]
    Always,
    /// Only while a game runs: the buffer starts when MimiClip detects a game
    /// and stops a while after the game closes.
    GamesOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CardSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl CardSize {
    pub fn min_width(self) -> f32 {
        match self {
            CardSize::Small => 200.0,
            CardSize::Medium => 250.0,
            CardSize::Large => 330.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

impl Default for Config {
    fn default() -> Self {
        let videos = dirs::video_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Videos"));
        #[cfg(windows)]
        let videos = crate::desktop::profile().unwrap_or(videos);
        Config {
            clips_dir: videos.join("MimiClip"),
            backend: if cfg!(windows) { Backend::Ffmpeg } else { Backend::Gsr },
            autostart_buffer: true,
            record_when: RecordWhen::Always,
            game_stop_delay: 120,
            game_record_notify: true,
            controller: ControllerSettings::default(),
            import: ImportSettings::default(),
            phone: PhoneSettings::default(),
            post: PostSettings::default(),
            mic_cleanup: MicCleanup::default(),
            webcam: WebcamSettings::default(),
            replay_seconds: 60,
            short_save_seconds: 15,
            fps: 60,
            quality: Quality::VeryHigh,
            codec: Codec::H264,
            gsr_capture: if is_wayland() { "portal".into() } else { "screen".into() },
            gsr_encoder: GsrEncoder::Gpu,
            #[cfg(windows)]
            monitor: String::new(),
            #[cfg(windows)]
            compatibility_capture: false,
            #[cfg(windows)]
            amf_balanced: true,
            #[cfg(windows)]
            nvenc_balanced: true,
            #[cfg(windows)]
            qsv_balanced: true,
            show_cursor: true,
            replay_in_ram: true,
            ffmpeg_encoder: "auto".into(),
            audio_tracks: AudioTrack::defaults(),
            merge_audio: false,
            notifications: true,
            ingame_popup: true,
            close_to_background: true,
            organize_by_game: true,
            export_encoder: "auto".into(),
            welcome_seen: false,
            resource_saver: true,
            custom_games: Vec::new(),
            screenshot_format: ShotFormat::Png,
            screenshot_monitor: "auto".into(),
            screenshot_clipboard: true,
            folders: vec!["Highlights".into(), "Funny".into(), "Clutch".into()],
            max_res: MaxRes::Native,
            start_minimized: true,
            save_sound: false,
            save_sound_file: None,
            save_sound_volume: 0.8,
            confirm_trash: true,
            open_editor_after_save: false,
            theme: "trans".into(),
            decorations: true,
            deco_density: 1.0,
            animations: true,
            flag_ribbon: true,
            accent_override: None,
            accent2_override: None,
            hero_image: None,
            bg_image: None,
            bg_opacity: 0.18,
            ui_scale: 1.0,
            card_size: CardSize::Medium,
            export_preset: 1,
            export_codec: Codec::H264,
            export_audio_kbps: 160,
            discord_mb: 10.0,
            export_name_template: "{title} (edit)".into(),
            reveal_after_export: false,
            cleanup_enabled: false,
            cleanup_max_gb: 50.0,
            cleanup_max_days: 0,
            discord_status: true,
            overlay_presets: Vec::new(),
            update_check: false,
            update_channel: UpdateChannel::Stable,
            last_update_check: None,
            skipped_version: None,
            debug_log: false,
        }
    }
}

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s == "wayland")
}

pub fn config_dir() -> PathBuf {
    #[cfg(windows)]
    if let Some(p) = crate::desktop::profile() {
        return p.join("config");
    }
    dirs::config_dir().unwrap_or_default().join("mimiclip")
}
pub fn data_dir() -> PathBuf {
    #[cfg(windows)]
    if let Some(p) = crate::desktop::profile() {
        return p.join("data");
    }
    dirs::data_dir().unwrap_or_default().join("mimiclip")
}
pub fn cache_dir() -> PathBuf {
    #[cfg(windows)]
    if let Some(p) = crate::desktop::profile() {
        return p.join("cache");
    }
    dirs::cache_dir().unwrap_or_default().join("mimiclip")
}
/// Where the control socket lives: `$XDG_RUNTIME_DIR`, or a private folder
/// (mode 700) in the cache dir, never the shared /tmp.
#[cfg(unix)]
pub fn runtime_dir() -> PathBuf {
    dirs::runtime_dir().unwrap_or_else(|| {
        use std::os::unix::fs::PermissionsExt;
        let d = cache_dir().join("run");
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
        d
    })
}

impl Config {
    pub fn load() -> (Config, Option<String>) {
        let p = config_dir().join("config.toml");
        let Ok(text) = std::fs::read_to_string(&p) else { return (Config::default(), None) };
        let (cfg, bad) = Config::parse_lenient(&text);
        #[cfg(windows)]
        let cfg = Config { backend: Backend::Ffmpeg, ..cfg };
        if bad.is_empty() {
            return (cfg, None);
        }
        let backup = p.with_extension("toml.broken");
        let _ = std::fs::copy(&p, &backup);
        let what = if bad == ["*"] {
            "Your settings file couldn't be read".to_string()
        } else {
            format!("Some settings couldn't be read ({})", bad.join(", "))
        };
        (cfg, Some(format!("{what}, so they were reset. The old file is saved as {}.", backup.display())))
    }

    fn parse_lenient(text: &str) -> (Config, Vec<String>) {
        if let Ok(c) = toml::from_str(text) {
            return (c, vec![]);
        }
        let Ok(user) = text.parse::<toml::Table>() else { return (Config::default(), vec!["*".into()]) };
        let Ok(toml::Value::Table(mut good)) = toml::Value::try_from(Config::default()) else {
            return (Config::default(), vec!["*".into()]);
        };
        let mut bad = vec![];
        for (k, v) in user {
            let mut trial = good.clone();
            trial.insert(k.clone(), v);
            if toml::Value::Table(trial.clone()).try_into::<Config>().is_ok() {
                good = trial;
            } else {
                bad.push(k);
            }
        }
        (toml::Value::Table(good).try_into().unwrap_or_default(), bad)
    }
    pub fn save(&self) {
        let dir = config_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(s) = toml::to_string_pretty(self) {
            let tmp = dir.join("config.toml.tmp");
            if let Err(err) = std::fs::write(&tmp, s).and_then(|_| std::fs::rename(tmp, dir.join("config.toml"))) {
                crate::diagnostics::error("Settings", format!("Save failed ({:?})", err.kind()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_setting_only_resets_itself() {
        let (c, bad) = Config::parse_lenient("fps = 144\nreplay_seconds = \"lots\"\ntheme = \"sakura\"\n");
        assert_eq!(bad, vec!["replay_seconds"]);
        assert_eq!((c.fps, c.theme.as_str(), c.replay_seconds), (144, "sakura", Config::default().replay_seconds));
        let (c, bad) = Config::parse_lenient("this is not toml [");
        assert_eq!((bad, c), (vec!["*".to_string()], Config::default()));
        assert!(Config::parse_lenient("fps = 30\nsomething_old = 1\n").1.is_empty());
    }
}
