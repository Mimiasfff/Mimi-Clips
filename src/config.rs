use crate::encoders::Codec;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backend {
    /// gpu-screen-recorder: Wayland (portal) + X11, zero-copy GPU capture.
    Gsr,
    /// Pure ffmpeg ring buffer (X11 only), any ffmpeg encoder.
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

/// A game you added yourself, recognised by its program file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomGame {
    pub name: String,
    /// The game's executable (a Linux program or a Windows `.exe`).
    pub path: PathBuf,
}

impl CustomGame {
    /// The file name processes are matched against, lowercase.
    pub fn file_name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
    }
}

/// Largest size clips are recorded at (scaled on the GPU before encoding).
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
    /// The `-s` box for gpu-screen-recorder (a limit; aspect is kept).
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
    /// gsr picks: NVENC on NVIDIA, VA-API on AMD / Intel.
    Gpu,
    /// Vulkan Video (`h264_vulkan` …).
    Vulkan,
    /// x264 on the CPU.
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
    pub fn gsr(self) -> &'static str {
        match self {
            Quality::Medium => "medium",
            Quality::High => "high",
            Quality::VeryHigh => "very_high",
            Quality::Ultra => "ultra",
        }
    }
    /// Bits per pixel per frame used by the ffmpeg backend.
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

/// One recorded audio track, like SteelSeries Sonar's channels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioTrack {
    pub kind: TrackKind,
    pub enabled: bool,
    /// Applications (PipeWire `application.name`, case-insensitive) routed to
    /// this track. Unused for Game (everything not claimed elsewhere) and Mic.
    pub apps: Vec<String>,
    /// Device for Mic (`default_input` or a source name).
    pub device: String,
}

impl AudioTrack {
    pub fn defaults() -> Vec<AudioTrack> {
        let v = |xs: &[&str]| xs.iter().map(std::string::ToString::to_string).collect::<Vec<_>>();
        vec![
            AudioTrack { kind: TrackKind::Game, enabled: true, apps: vec![], device: String::new() },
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
            },
            AudioTrack { kind: TrackKind::Mic, enabled: true, apps: vec![], device: "default_input".into() },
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
    pub replay_seconds: u32,
    /// Length of the "save a short clip" hotkey, in seconds.
    pub short_save_seconds: u32,
    pub fps: u32,
    pub quality: Quality,
    pub codec: Codec,
    /// gpu-screen-recorder settings
    pub gsr_capture: String,
    pub gsr_encoder: GsrEncoder,
    pub show_cursor: bool,
    pub replay_in_ram: bool,
    /// Pick the lightest recorder settings for this GPU (see recorder::gsr_tuning).
    pub resource_saver: bool,
    pub max_res: MaxRes,
    /// Games you added (Settings › Games), detected before anything else.
    pub custom_games: Vec<CustomGame>,
    /// Your own folders for sorting clips (a clip can be in several).
    pub folders: Vec<String>,
    // --- Screenshots (F7)
    pub screenshot_format: ShotFormat,
    /// A monitor name (DP-1 …), or "auto": the one being recorded, else the first.
    pub screenshot_monitor: String,
    pub screenshot_clipboard: bool,
    /// ffmpeg backend: encoder key from `encoders::Encoder::key`.
    pub ffmpeg_encoder: String,
    pub audio_tracks: Vec<AudioTrack>,
    /// Record one mixed track instead of separate tracks.
    pub merge_audio: bool,
    pub notifications: bool,
    /// Pop up a small card over games when a clip is saved (Wayland
    /// compositors with layer shell: KDE, Hyprland, Sway …).
    pub ingame_popup: bool,
    pub close_to_background: bool,
    pub organize_by_game: bool,
    /// Last-used export encoder key ("auto" = best hardware).
    pub export_encoder: String,

    // --- General
    /// The welcome tour has been shown (or skipped).
    pub welcome_seen: bool,
    /// When started at login, go straight to the background.
    pub start_minimized: bool,
    pub save_sound: bool,
    /// Your own sound for saved clips (WAV, OGG, FLAC, MP3 …); None = the default.
    pub save_sound_file: Option<PathBuf>,
    /// 0.0 – 1.0.
    pub save_sound_volume: f32,
    pub confirm_trash: bool,
    pub open_editor_after_save: bool,

    // --- Appearance
    pub theme: String,
    pub decorations: bool,
    /// 0.25 – 2.0
    pub deco_density: f32,
    pub animations: bool,
    pub flag_ribbon: bool,
    pub accent_override: Option<[u8; 3]>,
    pub accent2_override: Option<[u8; 3]>,
    /// Your own picture for the library header (instead of the banner).
    pub hero_image: Option<PathBuf>,
    /// Your own picture behind the whole app.
    pub bg_image: Option<PathBuf>,
    /// 0.0 – 1.0
    pub bg_opacity: f32,
    pub ui_scale: f32,
    pub card_size: CardSize,

    // --- Export defaults
    /// Index into the editor's preset list (0 Original, 1 High, …).
    pub export_preset: usize,
    pub export_codec: Codec,
    pub export_audio_kbps: u32,
    /// Upload limit "Make a Discord copy" aims for, in MB.
    pub discord_mb: f64,
    /// `{title}`, `{game}`, `{date}` are filled in.
    pub export_name_template: String,
    pub reveal_after_export: bool,

    // --- Storage
    pub cleanup_enabled: bool,
    /// 0 = no size limit
    pub cleanup_max_gb: f32,
    /// 0 = no age limit
    pub cleanup_max_days: u32,

    // --- Updates
    pub update_check: bool,
    pub update_channel: UpdateChannel,
    /// Unix seconds of the last successful check.
    pub last_update_check: Option<i64>,
    /// Version the user chose to skip.
    pub skipped_version: Option<String>,

    // --- Advanced
    pub debug_log: bool,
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
        Config {
            clips_dir: videos.join("MimiClip"),
            backend: Backend::Gsr,
            autostart_buffer: true,
            replay_seconds: 60,
            short_save_seconds: 15,
            fps: 60,
            quality: Quality::VeryHigh,
            codec: Codec::H264,
            gsr_capture: if is_wayland() { "portal".into() } else { "screen".into() },
            gsr_encoder: GsrEncoder::Gpu,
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
    dirs::config_dir().unwrap_or_default().join("mimiclip")
}
pub fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_default().join("mimiclip")
}
pub fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_default().join("mimiclip")
}
/// Where the control socket lives: `$XDG_RUNTIME_DIR`, or a private folder
/// (mode 700) in the cache dir, never the shared /tmp.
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
    /// Load the settings. A file that doesn't fully read is never thrown
    /// away: every setting that still makes sense is kept, the rest go back
    /// to their defaults, the original is copied to `config.toml.broken`, and
    /// the returned message says what happened.
    pub fn load() -> (Config, Option<String>) {
        let p = config_dir().join("config.toml");
        let Ok(text) = std::fs::read_to_string(&p) else { return (Config::default(), None) };
        let (cfg, bad) = Config::parse_lenient(&text);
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

    /// Parse settings, keeping every valid key. Returns the keys that had to
    /// be dropped (`["*"]` when the file isn't TOML at all).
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
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(tmp, dir.join("config.toml"));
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
