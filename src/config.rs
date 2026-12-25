use crate::controller::Button;
use crate::encoders::Codec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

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
        self.path.file_name().map_or_default(|n| n.to_string_lossy().to_lowercase())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MaxRes {
    Native,
    P1440,
    P1080,
    P900,
    P720,
}

impl MaxRes {
    pub const ALL: [MaxRes; 5] = [MaxRes::Native, MaxRes::P1440, MaxRes::P1080, MaxRes::P900, MaxRes::P720];
    #[cfg(windows)]
    pub const SMALLEST: [MaxRes; 3] = [MaxRes::P1080, MaxRes::P900, MaxRes::P720];
    pub fn label(self) -> &'static str {
        match self {
            MaxRes::Native if cfg!(windows) => "Same as screen",
            MaxRes::Native => "Native",
            MaxRes::P1440 => "1440p",
            MaxRes::P1080 => "1080p",
            MaxRes::P900 => "900p",
            MaxRes::P720 => "720p",
        }
    }
    #[cfg(windows)]
    pub fn short_side(self) -> Option<u32> {
        match self {
            MaxRes::Native => None,
            MaxRes::P1440 => Some(1440),
            MaxRes::P1080 => Some(1080),
            MaxRes::P900 => Some(900),
            MaxRes::P720 => Some(720),
        }
    }
    #[cfg(unix)]
    pub fn gsr(self) -> Option<&'static str> {
        match self {
            MaxRes::Native => None,
            MaxRes::P1440 => Some("2560x1440"),
            MaxRes::P1080 => Some("1920x1080"),
            MaxRes::P900 => Some("1600x900"),
            MaxRes::P720 => Some("1280x720"),
        }
    }
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Effort {
    Light,
    Balanced,
    Quality,
}

#[cfg(windows)]
impl Effort {
    pub const ALL: [Effort; 3] = [Effort::Light, Effort::Balanced, Effort::Quality];
    pub fn label(self) -> &'static str {
        match self {
            Effort::Light => "Light",
            Effort::Balanced => "Balanced",
            Effort::Quality => "Quality",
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
    pub device: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device_name: String,
}

impl AudioTrack {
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
    pub game_stop_delay: u32,
    pub game_record_notify: bool,
    pub controller: ControllerSettings,
    pub hotkeys: Hotkeys,
    pub hdr: HdrSettings,
    pub import: ImportSettings,
    pub phone: PhoneSettings,
    pub post: PostSettings,
    pub mic_cleanup: MicCleanup,
    pub ducking: Ducking,
    pub gif: GifSettings,
    pub editor: EditorDefaults,
    pub batch: BatchSettings,
    pub session: SessionSettings,
    pub game_profiles: Vec<GameProfile>,
    pub webcam: WebcamSettings,
    pub presses: PressSettings,
    pub captions: CaptionSettings,
    pub mix: MixSettings,
    pub after: AfterPlaying,
    pub streamer: StreamerMode,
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
    #[cfg(windows)]
    pub effort: Effort,
    #[cfg(windows)]
    pub auto_size: bool,
    #[cfg(windows)]
    pub gpu_limit: u32,
    #[cfg(windows)]
    pub smallest_size: MaxRes,
    #[cfg(windows)]
    pub full_speed: bool,
    #[cfg(windows)]
    pub size_note: bool,
    #[cfg(windows)]
    pub steady_fps: bool,
    pub show_cursor: bool,
    pub replay_in_ram: bool,
    pub resource_saver: bool,
    pub max_res: MaxRes,
    pub custom_games: Vec<CustomGame>,
    pub not_games: Vec<String>,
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
    pub tray_told: bool,
    pub organize_by_game: bool,
    pub export_encoder: String,

    pub welcome_seen: bool,
    pub start_minimized: bool,
    pub save_sound: bool,
    pub save_sound_file: Option<PathBuf>,
    pub save_sound_volume: f32,
    pub confirm_trash: bool,
    pub this_day: bool,
    pub open_editor_after_save: bool,

    pub theme: String,
    pub own_themes: OwnThemes,
    pub seasons: Seasons,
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
    pub header: HeaderSize,
    pub recording_choices: bool,
    pub log_in_sidebar: bool,
    pub feedback_button: bool,
    pub full_explanations: bool,

    pub export_preset: usize,
    pub export_codec: Codec,
    pub export_audio_kbps: u32,
    pub discord_mb: f64,
    pub export_name_template: String,
    pub reveal_after_export: bool,

    pub cleanup_enabled: bool,
    pub cleanup_max_gb: f32,
    pub cleanup_max_days: u32,
    pub cleanup_sessions: bool,
    pub shrink: ShrinkSettings,

    pub discord_status: bool,
    pub overlay_presets: Vec<crate::image_overlay::OverlayPreset>,

    pub update_check: bool,
    pub point_out_new: bool,
    pub update_channel: UpdateChannel,
    pub beta_key: String,
    pub last_update_check: Option<i64>,
    pub skipped_version: Option<String>,

    pub moments: MomentSettings,
    pub words: WordSettings,
    pub account: AccountSettings,
    pub together: TogetherSettings,

    pub debug_log: bool,
    pub settings_from: String,
    #[serde(skip)]
    pub unknown: toml::Table,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControllerSettings {
    pub enabled: bool,
    pub save: Vec<Button>,
    pub save_short: Vec<Button>,
    pub mark: Vec<Button>,
    pub screenshot: Vec<Button>,
    pub toggle: Vec<Button>,
    pub session: Vec<Button>,
    pub hold_ms: u32,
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
            session: vec![],
            hold_ms: 300,
            rumble: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FirstPage {
    #[default]
    Posts,
    Themes,
    Friends,
    Messages,
    Lfg,
    Me,
    Staff,
}

impl FirstPage {
    pub const ALL: [FirstPage; 7] =
        [FirstPage::Posts, FirstPage::Themes, FirstPage::Friends, FirstPage::Messages, FirstPage::Lfg, FirstPage::Me, FirstPage::Staff];
    pub fn label(self) -> &'static str {
        match self {
            FirstPage::Posts => "Posts",
            FirstPage::Themes => "Themes",
            FirstPage::Friends => "Friends",
            FirstPage::Messages => "Messages",
            FirstPage::Lfg => "LFG",
            FirstPage::Me => "My profile",
            FirstPage::Staff => "Moderation",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeLink {
    pub url: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnThemes {
    pub enabled: bool,
    pub on: Vec<String>,
    pub quick: bool,
    pub links: Vec<ThemeLink>,
    pub fresh_links: bool,
    pub live: bool,
    pub shapes: bool,
    pub fonts: bool,
    pub pictures: bool,
    pub extras: bool,
    pub readable: bool,
    pub author: String,
}

impl Default for OwnThemes {
    fn default() -> Self {
        OwnThemes {
            enabled: true,
            on: Vec::new(),
            quick: true,
            links: Vec::new(),
            fresh_links: true,
            live: true,
            shapes: true,
            fonts: true,
            pictures: true,
            extras: true,
            readable: true,
            author: String::new(),
        }
    }
}

impl OwnThemes {
    pub const MOST: usize = 50;

    fn tidy(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.on.retain(|id| !id.trim().is_empty() && seen.insert(id.clone()));
        self.on.truncate(Self::MOST);
        seen.clear();
        self.links.retain(|l| l.url.starts_with("https://") && seen.insert(l.url.clone()));
        self.links.truncate(Self::MOST);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DressUp {
    #[default]
    Off,
    Decorations,
    Everything,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seasons {
    pub look: DressUp,
    pub days: bool,
    pub south: Option<bool>,
}

impl Default for Seasons {
    fn default() -> Self {
        Seasons { look: DressUp::Off, days: true, south: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountSettings {
    pub enabled: bool,
    pub sidebar_profile: bool,
    pub server: String,
    pub live: bool,
    pub first_page: FirstPage,
    pub notify_messages: bool,
    pub notify_groups: bool,
    pub notify_requests: bool,
    pub notify_posts: bool,
    pub notify_text: bool,
    pub notify_in_game: bool,
    pub pictures: bool,
    pub moving: bool,
    pub styles: bool,
    pub badges: bool,
    pub cache_mb: u32,
    pub post_who: String,
    pub post_mb: u32,
    pub post_mbps: u32,
    pub post_waits: bool,
    pub post_game: bool,
    pub gentle: bool,
    pub enter_sends: bool,
    pub paste: bool,
    pub autoplay: bool,
    pub themes: bool,
    pub lfg: bool,
    pub volume: u32,
    pub moderation: bool,
    pub notify_reports: bool,
    pub notify_feedback: bool,
    pub report_pictures: bool,
    pub likes: bool,
    pub comments: bool,
    pub notify_likes: bool,
    pub notify_comments: bool,
    pub notify_tags: bool,
    pub post_talk: String,
    pub post_watch: bool,
    pub post_found: bool,
    pub find_me: bool,
    pub notify_found: bool,
    pub found_upto: i64,
}

impl AccountSettings {
    pub fn pages(&self, team: bool) -> impl Iterator<Item = FirstPage> + use<> {
        let (themes, lfg, staff) = (self.themes, self.lfg, team && self.moderation);
        FirstPage::ALL.into_iter().filter(move |p| match p {
            FirstPage::Themes => themes,
            FirstPage::Lfg => lfg,
            FirstPage::Staff => staff,
            _ => true,
        })
    }
}

impl Default for AccountSettings {
    fn default() -> Self {
        AccountSettings {
            enabled: true,
            sidebar_profile: true,
            server: String::new(),
            live: true,
            first_page: FirstPage::Posts,
            notify_messages: true,
            notify_groups: true,
            notify_requests: true,
            notify_posts: false,
            notify_text: false,
            notify_in_game: false,
            pictures: true,
            moving: true,
            styles: true,
            badges: true,
            cache_mb: 300,
            post_who: "friends".into(),
            post_mb: 50,
            post_mbps: 8,
            post_waits: true,
            post_game: true,
            gentle: true,
            enter_sends: true,
            paste: true,
            autoplay: true,
            themes: true,
            lfg: true,
            volume: 70,
            moderation: true,
            notify_reports: true,
            notify_feedback: true,
            report_pictures: false,
            likes: true,
            comments: true,
            notify_likes: true,
            notify_comments: true,
            notify_tags: true,
            post_talk: "friends".into(),
            post_watch: false,
            post_found: false,
            find_me: false,
            notify_found: true,
            found_upto: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Act {
    #[default]
    Off,
    Mark,
    Clip,
}

impl Act {
    pub const ALL: [Act; 3] = [Act::Off, Act::Mark, Act::Clip];
    pub fn label(self) -> &'static str {
        match self {
            Act::Off => "Nothing",
            Act::Mark => "Mark it",
            Act::Clip => "Save a clip",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameMoments {
    pub on: bool,
    pub acts: BTreeMap<String, Act>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Loudness {
    Raised,
    #[default]
    Shouting,
    Screaming,
}

impl Loudness {
    pub const ALL: [Loudness; 3] = [Loudness::Raised, Loudness::Shouting, Loudness::Screaming];
    pub fn label(self) -> &'static str {
        match self {
            Loudness::Raised => "Raised voices",
            Loudness::Shouting => "Shouting",
            Loudness::Screaming => "Only screaming",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoudSettings {
    pub on: bool,
    pub act: Act,
    pub mic: bool,
    pub chat: bool,
    pub in_games: bool,
    pub from: Loudness,
    pub gap: u32,
}

impl Default for LoudSettings {
    fn default() -> Self {
        LoudSettings { on: false, act: Act::Clip, mic: true, chat: true, in_games: true, from: Loudness::default(), gap: 60 }
    }
}

impl LoudSettings {
    pub fn listens_to(&self, kind: TrackKind) -> bool {
        match kind {
            TrackKind::Mic => self.mic,
            TrackKind::Chat => self.chat,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sure {
    Easily,
    #[default]
    Normal,
    Strict,
}

impl Sure {
    pub const ALL: [Sure; 3] = [Sure::Easily, Sure::Normal, Sure::Strict];
    pub fn label(self) -> &'static str {
        match self {
            Sure::Easily => "Roughly",
            Sure::Normal => "Normal",
            Sure::Strict => "Closely",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WordSettings {
    pub on: bool,
    pub words: String,
    pub act: crate::controller::Action,
    pub sure: Sure,
    pub in_games: bool,
}

impl Default for WordSettings {
    fn default() -> Self {
        WordSettings { on: false, words: "Clip that!".into(), act: Default::default(), sure: Sure::default(), in_games: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MomentSettings {
    pub enabled: bool,
    pub before: u32,
    pub after: u32,
    pub skip_saved: bool,
    pub name_clips: bool,
    pub folder: String,
    pub sound: bool,
    pub auto_post: bool,
    pub together: bool,
    pub warmup: bool,
    pub port: u16,
    pub token: String,
    pub files: Vec<PathBuf>,
    pub edited: Vec<PathBuf>,
    pub loud: LoudSettings,
    pub signs: bool,
    pub cs2: GameMoments,
    pub dota2: GameMoments,
    pub rocket_league: GameMoments,
    pub league: GameMoments,
}

impl Default for MomentSettings {
    fn default() -> Self {
        MomentSettings {
            enabled: false,
            before: 15,
            after: 5,
            skip_saved: true,
            name_clips: true,
            folder: String::new(),
            sound: true,
            auto_post: false,
            together: false,
            warmup: false,
            port: 47730,
            token: String::new(),
            files: vec![],
            edited: vec![],
            loud: LoudSettings::default(),
            signs: true,
            cs2: GameMoments::default(),
            dota2: GameMoments::default(),
            rocket_league: GameMoments::default(),
            league: GameMoments::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipLength {
    #[default]
    Theirs,
    Mine,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TogetherSettings {
    pub enabled: bool,
    #[serde(rename = "group", skip_serializing_if = "String::is_empty")]
    pub picked_before: String,
    pub paused: Vec<String>,
    pub send: bool,
    pub receive: bool,
    pub only_in_game: bool,
    pub length: ClipLength,
    pub cooldown: u32,
    pub muted: Vec<String>,
    pub folder: String,
    pub auto_post: bool,
    pub notify: bool,
    pub ask: bool,
    pub show_who: bool,
}

impl Default for TogetherSettings {
    fn default() -> Self {
        TogetherSettings {
            enabled: false,
            picked_before: String::new(),
            paused: vec![],
            send: true,
            receive: true,
            only_in_game: false,
            length: ClipLength::Theirs,
            cooldown: 15,
            muted: vec![],
            folder: "Clip Together".into(),
            auto_post: false,
            notify: true,
            ask: true,
            show_who: true,
        }
    }
}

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebcamLayer {
    pub show: bool,
    pub corner: Corner,
    pub size: f32,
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
    pub enabled: bool,
    pub device: String,
    pub height: u32,
    pub layer: WebcamLayer,
    pub offset_ms: i32,
}

impl Default for WebcamSettings {
    fn default() -> Self {
        WebcamSettings { enabled: false, device: String::new(), height: 480, layer: WebcamLayer::default(), offset_ms: 0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PressLook {
    pub show: bool,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub opacity: f32,
    pub key: [u8; 3],
    pub text: [u8; 3],
    pub pressed: [u8; 3],
    pub pressed_text: [u8; 3],
    pub playstation: bool,
}

impl Default for PressLook {
    fn default() -> Self {
        PressLook {
            show: true,
            x: 0.02,
            y: 0.97,
            size: 0.2,
            opacity: 0.9,
            key: [24, 24, 32],
            text: [240, 240, 248],
            pressed: [255, 143, 196],
            pressed_text: [30, 16, 28],
            playstation: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PressSettings {
    pub enabled: bool,
    pub keyboard: bool,
    pub controller: bool,
    pub keys: Vec<String>,
    pub chat_keys: Vec<String>,
    pub resume_secs: u32,
    pub offset_ms: i32,
    pub look: PressLook,
}

impl Default for PressSettings {
    fn default() -> Self {
        let list = |s: &str| s.split(',').map(String::from).collect();
        PressSettings {
            enabled: false,
            keyboard: true,
            controller: true,
            keys: list("Q,W,E,R,A,S,D,F,Shift,Ctrl,Space,Left click,Right click"),
            chat_keys: list("Enter,T,Y,U,Slash"),
            resume_secs: 10,
            offset_ms: 0,
            look: PressLook::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Behind {
    #[default]
    Outline,
    Box,
    Nothing,
}

impl Behind {
    pub const ALL: [Behind; 3] = [Behind::Outline, Behind::Box, Behind::Nothing];

    pub fn label(self) -> &'static str {
        match self {
            Behind::Outline => "Outline",
            Behind::Box => "Box",
            Behind::Nothing => "Nothing",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionLook {
    pub size: f32,
    pub down: f32,
    pub down_tall: f32,
    pub mine: [u8; 3],
    pub friends: [u8; 3],
    pub behind: Behind,
    pub capitals: bool,
}

impl Default for CaptionLook {
    fn default() -> Self {
        CaptionLook {
            size: 0.06,
            down: 0.93,
            down_tall: 0.74,
            mine: [255, 255, 255],
            friends: [143, 208, 255],
            behind: Behind::Outline,
            capitals: false,
        }
    }
}

impl CaptionLook {
    pub fn tidy(&mut self) {
        let fix = |v: &mut f32, low: f32, usual: f32| *v = if v.is_finite() { v.clamp(low, 1.0) } else { usual };
        fix(&mut self.size, 0.02, 0.06);
        fix(&mut self.down, 0.0, 0.93);
        fix(&mut self.down_tall, 0.0, 0.74);
        self.size = self.size.min(0.2);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixSettings {
    pub angles: bool,
    pub montages: bool,
    pub highlights: bool,
    pub reel_each: u32,
    pub reel_secs: u32,
    pub angle_look: crate::mix::angles::AngleLook,
    pub montage_look: crate::mix::montage::MontageLook,
}

impl Default for MixSettings {
    fn default() -> Self {
        MixSettings {
            angles: true,
            montages: true,
            highlights: true,
            reel_each: 10,
            reel_secs: 60,
            angle_look: Default::default(),
            montage_look: Default::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AfterPlaying {
    pub offer: bool,
    pub tell: bool,
    pub sort: bool,
    pub plays: bool,
    pub moment: bool,
    pub volume: u32,
}

impl Default for AfterPlaying {
    fn default() -> Self {
        AfterPlaying { offer: true, tell: true, sort: false, plays: true, moment: true, volume: 70 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hides {
    Never,
    #[default]
    Streaming,
    Always,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamerMode {
    pub when: Hides,
    pub own: bool,
    pub quiet: bool,
}

impl Default for StreamerMode {
    fn default() -> Self {
        StreamerMode { when: Hides::Streaming, own: true, quiet: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShrinkSettings {
    pub enabled: bool,
    pub days: u32,
    pub mbps: u32,
    pub sessions: bool,
}

impl Default for ShrinkSettings {
    fn default() -> Self {
        ShrinkSettings { enabled: false, days: 30, mbps: 8, sessions: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionSettings {
    pub enabled: bool,
    pub model: crate::speech::Model,
    pub language: String,
    pub graphics: bool,
    pub short: bool,
    pub look: CaptionLook,
}

impl Default for CaptionSettings {
    fn default() -> Self {
        CaptionSettings {
            enabled: true,
            model: Default::default(),
            language: crate::speech::ANY.into(),
            graphics: true,
            short: false,
            look: CaptionLook::default(),
        }
    }
}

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
    pub enabled: bool,
    pub level: NoiseLevel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Sensitivity {
    Low,
    #[default]
    Medium,
    High,
}

impl Sensitivity {
    pub const ALL: [Sensitivity; 3] = [Sensitivity::Low, Sensitivity::Medium, Sensitivity::High];
    pub fn label(self) -> &'static str {
        match self {
            Sensitivity::Low => "Low: only loud talking",
            Sensitivity::Medium => "Medium: normal talking",
            Sensitivity::High => "High: quiet talking too",
        }
    }
    pub fn threshold(self) -> f64 {
        match self {
            Sensitivity::Low => 0.02,
            Sensitivity::Medium => 0.008,
            Sensitivity::High => 0.003,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ducking {
    pub enabled: bool,
    pub voices: Vec<TrackKind>,
    pub lowered: Vec<TrackKind>,
    pub amount_db: u32,
    pub sensitivity: Sensitivity,
    pub attack_ms: u32,
    pub release_ms: u32,
}

impl Default for Ducking {
    fn default() -> Self {
        Ducking {
            enabled: false,
            voices: vec![TrackKind::Mic, TrackKind::Chat],
            lowered: vec![TrackKind::Game, TrackKind::Music],
            amount_db: 12,
            sensitivity: Sensitivity::Medium,
            attack_ms: 60,
            release_ms: 700,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GifDither {
    None,
    Pattern,
    #[default]
    Smooth,
}

impl GifDither {
    pub const ALL: [GifDither; 3] = [GifDither::Smooth, GifDither::Pattern, GifDither::None];
    pub fn label(self) -> &'static str {
        match self {
            GifDither::Smooth => "Smooth: best looking",
            GifDither::Pattern => "Pattern: smaller file",
            GifDither::None => "None: smallest file",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GifSettings {
    pub width: u32,
    pub fps: u32,
    pub colors: u32,
    pub dither: GifDither,
    pub repeat: bool,
    pub limit_mb: u32,
}

impl Default for GifSettings {
    fn default() -> Self {
        GifSettings { width: 480, fps: 15, colors: 256, dither: GifDither::Smooth, repeat: true, limit_mb: 10 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BatchSettings {
    pub gif: bool,
    pub preset: usize,
    pub custom_mb: f64,
    pub codec: Codec,
    pub res: crate::export::Res,
    pub fps: crate::export::Fps,
    pub post: bool,
    pub post_to: String,
}

impl Default for BatchSettings {
    fn default() -> Self {
        BatchSettings {
            gif: false,
            preset: 1,
            custom_mb: 25.0,
            codec: Codec::H264,
            res: Default::default(),
            fps: Default::default(),
            post: false,
            post_to: String::new(),
        }
    }
}

pub const SESSION_PREFIX: &str = "Session_";
pub const REPLAYS_DIR: &str = ".replays";
pub const RECOVERED_PREFIX: &str = "Recovered_";

static KEEP_OLD: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionSettings {
    pub include_replay: bool,
    pub split_minutes: u32,
    pub max_minutes: u32,
    pub stop_with_game: bool,
    pub every_game: bool,
    pub min_free_gb: u32,
    pub notify: bool,
}

impl Default for SessionSettings {
    fn default() -> Self {
        SessionSettings {
            include_replay: false,
            split_minutes: 0,
            max_minutes: 0,
            stop_with_game: true,
            every_game: false,
            min_free_gb: 5,
            notify: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HdrMode {
    Off,
    #[default]
    Normal,
    Keep,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HdrSettings {
    pub mode: HdrMode,
    pub brightness: u32,
    pub keep_in_exports: bool,
}

impl Default for HdrSettings {
    fn default() -> Self {
        HdrSettings { mode: HdrMode::Normal, brightness: 100, keep_in_exports: false }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    pub save: String,
    pub save_short: String,
    pub mark: String,
    pub screenshot: String,
    pub toggle: String,
    pub session: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Hotkeys {
            save: "Alt+F10".into(),
            save_short: "Alt+F9".into(),
            mark: "Alt+F8".into(),
            screenshot: "F7".into(),
            toggle: "Alt+Shift+F10".into(),
            session: "Alt+Shift+F9".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameProfile {
    pub game: String,
    pub enabled: bool,
    pub replay_seconds: Option<u32>,
    pub short_save_seconds: Option<u32>,
    pub fps: Option<u32>,
    pub quality: Option<Quality>,
    pub codec: Option<Codec>,
    pub show_cursor: Option<bool>,
    pub max_res: Option<MaxRes>,
    pub record_session: Option<bool>,
}

impl GameProfile {
    pub fn new(game: &str) -> Self {
        GameProfile { game: game.into(), enabled: true, ..Default::default() }
    }

    pub fn apply(&self, cfg: &mut Config) {
        fn set<T: Clone>(to: &mut T, from: &Option<T>) {
            if let Some(v) = from {
                to.clone_from(v);
            }
        }
        if self.codec.is_some_and(|c| c != cfg.codec) {
            cfg.ffmpeg_encoder = "auto".into();
        }
        set(&mut cfg.replay_seconds, &self.replay_seconds);
        set(&mut cfg.short_save_seconds, &self.short_save_seconds);
        set(&mut cfg.fps, &self.fps);
        set(&mut cfg.quality, &self.quality);
        set(&mut cfg.codec, &self.codec);
        set(&mut cfg.show_cursor, &self.show_cursor);
        set(&mut cfg.max_res, &self.max_res);
        #[cfg(windows)]
        {
            cfg.auto_size &= self.max_res.is_none();
        }
        set(&mut cfg.session.every_game, &self.record_session);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorDefaults {
    pub undo_steps: u32,
    pub zoom_amount: f32,
    pub zoom_ease: f32,
    pub zoom_seconds: f32,
    pub hide_style: crate::effects::HideStyle,
    pub hide_strength: f32,
    pub tabs: bool,
}

impl Default for EditorDefaults {
    fn default() -> Self {
        EditorDefaults {
            undo_steps: 100,
            zoom_amount: 2.0,
            zoom_ease: 0.35,
            zoom_seconds: 2.5,
            hide_style: crate::effects::HideStyle::Blur,
            hide_strength: 0.6,
            tabs: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscordChannel {
    pub name: String,
    pub url: String,
    pub limit_mb: u32,
    pub message: String,
    pub username: String,
    pub auto_post: bool,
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
    pub enabled: bool,
    pub channels: Vec<DiscordChannel>,
    pub last: String,
    pub compatible: bool,
    pub gentle: bool,
    pub waits: bool,
}

impl Default for PostSettings {
    fn default() -> Self {
        PostSettings { enabled: true, channels: Vec::new(), last: String::new(), compatible: true, gentle: true, waits: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PhoneSend {
    #[default]
    Auto,
    Original,
    Friendly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhoneSettings {
    pub enabled: bool,
    pub send: PhoneSend,
    pub minutes: u32,
    pub port: u16,
}

impl Default for PhoneSettings {
    fn default() -> Self {
        PhoneSettings { enabled: true, send: PhoneSend::Auto, minutes: 15, port: 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ImportMode {
    #[default]
    Copy,
    Tidy,
    Move,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportSettings {
    pub suggest: bool,
    pub mode: ImportMode,
    pub tag_folder: bool,
    pub keep_from_cleanup: bool,
}

impl Default for ImportSettings {
    fn default() -> Self {
        ImportSettings { suggest: true, mode: ImportMode::Copy, tag_folder: true, keep_from_cleanup: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RecordWhen {
    #[default]
    Always,
    GamesOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CardSize {
    Small,
    #[default]
    Medium,
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HeaderSize {
    Off,
    #[default]
    Small,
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
            hotkeys: Hotkeys::default(),
            hdr: HdrSettings::default(),
            import: ImportSettings::default(),
            phone: PhoneSettings::default(),
            post: PostSettings::default(),
            mic_cleanup: MicCleanup::default(),
            ducking: Ducking::default(),
            gif: GifSettings::default(),
            editor: EditorDefaults::default(),
            batch: BatchSettings::default(),
            session: SessionSettings::default(),
            game_profiles: vec![],
            webcam: WebcamSettings::default(),
            presses: PressSettings::default(),
            captions: CaptionSettings::default(),
            mix: MixSettings::default(),
            after: AfterPlaying::default(),
            streamer: StreamerMode::default(),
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
            effort: Effort::Light,
            #[cfg(windows)]
            auto_size: true,
            #[cfg(windows)]
            gpu_limit: 10,
            #[cfg(windows)]
            smallest_size: MaxRes::P900,
            #[cfg(windows)]
            full_speed: true,
            #[cfg(windows)]
            size_note: false,
            #[cfg(windows)]
            steady_fps: false,
            show_cursor: true,
            replay_in_ram: true,
            ffmpeg_encoder: "auto".into(),
            audio_tracks: AudioTrack::defaults(),
            merge_audio: false,
            notifications: true,
            ingame_popup: true,
            close_to_background: true,
            tray_told: false,
            organize_by_game: true,
            export_encoder: "auto".into(),
            welcome_seen: false,
            resource_saver: true,
            custom_games: Vec::new(),
            not_games: Vec::new(),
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
            this_day: true,
            open_editor_after_save: false,
            theme: "trans".into(),
            own_themes: OwnThemes::default(),
            seasons: Seasons::default(),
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
            header: HeaderSize::Small,
            recording_choices: true,
            log_in_sidebar: false,
            feedback_button: true,
            full_explanations: false,
            export_preset: 1,
            export_codec: Codec::H264,
            export_audio_kbps: 160,
            discord_mb: 10.0,
            export_name_template: "{title} (edit)".into(),
            reveal_after_export: false,
            cleanup_enabled: false,
            cleanup_max_gb: 50.0,
            cleanup_max_days: 0,
            cleanup_sessions: false,
            shrink: ShrinkSettings::default(),
            discord_status: true,
            overlay_presets: Vec::new(),
            update_check: false,
            point_out_new: true,
            update_channel: UpdateChannel::Stable,
            beta_key: String::new(),
            last_update_check: None,
            skipped_version: None,
            account: AccountSettings::default(),
            together: TogetherSettings::default(),
            moments: MomentSettings::default(),
            words: WordSettings::default(),
            debug_log: false,
            settings_from: String::new(),
            unknown: toml::Table::new(),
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

pub fn table_of(cfg: &Config) -> Option<toml::Table> {
    toml::Table::try_from(cfg).ok()
}

fn accept(root: &toml::Table, path: &mut Vec<String>, v: toml::Value, bad: &mut Vec<String>) -> toml::Table {
    let with = |v: toml::Value| {
        let mut trial = root.clone();
        let mut at = &mut trial;
        for k in &path[..path.len() - 1] {
            at = at.entry(k).or_insert_with(|| toml::Value::Table(toml::Table::new())).as_table_mut()?;
        }
        at.insert(path.last()?.clone(), v);
        trial.clone().try_into::<Config>().ok().map(|_| trial)
    };
    if let Some(good) = with(v.clone()) {
        return good;
    }
    match v {
        toml::Value::Table(inner) => {
            let mut now = root.clone();
            for (k, v) in inner {
                path.push(k);
                now = accept(&now, path, v, bad);
                path.pop();
            }
            now
        }
        toml::Value::Array(list) if list.iter().any(toml::Value::is_table) => {
            bad.push(path.join("."));
            let good: Vec<toml::Value> = list.into_iter().filter(|v| with(toml::Value::Array(vec![v.clone()])).is_some()).collect();
            with(toml::Value::Array(good)).unwrap_or_else(|| root.clone())
        }
        _ => {
            bad.push(path.join("."));
            root.clone()
        }
    }
}

const BACKUPS: usize = 5;

fn back_up(file: &Path, version: &str) {
    let (Some(dir), Some(stem), Some(ext)) = (file.parent(), file.file_stem(), file.extension()) else { return };
    let backups = dir.join("backups");
    let safe: String = version.chars().filter(|c| c.is_ascii_alphanumeric() || ".-".contains(*c)).take(24).collect();
    let safe = if safe.is_empty() { "older".into() } else { safe };
    let (stem, ext) = (stem.to_string_lossy(), ext.to_string_lossy());
    let _ = std::fs::create_dir_all(&backups);
    let _ = std::fs::copy(file, backups.join(format!("{stem}-{safe}.{ext}")));
    let mut old: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&backups)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{stem}-")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    old.sort();
    for (_, p) in old.iter().take(old.len().saturating_sub(BACKUPS)) {
        let _ = std::fs::remove_file(p);
    }
}

fn read_patiently(p: &Path) -> std::io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        match std::fs::read(p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

fn set_aside(p: &Path) -> bool {
    if !KEEP_OLD.load(Ordering::Relaxed) {
        return true;
    }
    let safe = match std::fs::rename(p, p.with_extension("toml.broken")) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    KEEP_OLD.store(!safe, Ordering::Relaxed);
    safe
}

impl Config {
    pub fn load() -> (Config, Option<String>) {
        let p = config_dir().join("config.toml");
        let bytes = match read_patiently(&p) {
            Ok(bytes) => bytes,
            Err(e) => {
                let missing = e.kind() == std::io::ErrorKind::NotFound;
                KEEP_OLD.store(!missing, Ordering::Relaxed);
                let warning = (!missing).then(|| format!("Your settings file couldn't be opened ({e}), so MimiClip started with the usual settings. Your old ones are kept as config.toml.broken."));
                return (Config { settings_from: env!("CARGO_PKG_VERSION").into(), ..Config::default() }, warning);
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        let (mut cfg, mut bad) = Config::parse_lenient(&text);
        if matches!(text, std::borrow::Cow::Owned(_)) && bad.is_empty() {
            bad.push("a damaged letter".into());
        }
        #[cfg(windows)]
        {
            cfg.backend = Backend::Ffmpeg;
            cfg.size_note |= text.parse::<toml::Table>().is_ok_and(|t| !t.contains_key("auto_size"));
        }
        cfg.tidy();
        if cfg.settings_from != env!("CARGO_PKG_VERSION") {
            back_up(&p, &cfg.settings_from);
            back_up(&data_dir().join("library.json"), &cfg.settings_from);
            cfg.settings_from = env!("CARGO_PKG_VERSION").into();
            cfg.save();
        }
        if bad.is_empty() {
            return (cfg, None);
        }
        let backup = p.with_extension("toml.broken");
        let _ = std::fs::write(&backup, &bytes);
        let what = if bad == ["*"] {
            "Your settings file couldn't be read".to_string()
        } else {
            format!("Some settings couldn't be read ({})", bad.join(", "))
        };
        (cfg, Some(format!("{what}, so they were reset. The old file is saved as {}.", backup.display())))
    }

    pub fn parse_lenient(text: &str) -> (Config, Vec<String>) {
        let broken = || (Config::default(), vec!["*".to_string()]);
        let Ok(user) = text.parse::<toml::Table>() else { return broken() };
        let known = table_of(&Config { accent_override: Some([0; 3]), accent2_override: Some([0; 3]), ..Config::default() });
        let known = known.unwrap_or_default();
        let optional = ["hero_image", "bg_image", "save_sound_file", "last_update_check", "skipped_version"];
        let unknown: toml::Table = user
            .iter()
            .filter(|(k, _)| !known.contains_key(*k) && !optional.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if let Ok(c) = user.clone().try_into::<Config>() {
            return (Config { unknown, ..c }, vec![]);
        }
        let Some(mut good) = table_of(&Config::default()) else { return broken() };
        let mut bad = vec![];
        for (k, v) in user {
            good = accept(&good, &mut vec![k], v, &mut bad);
        }
        let c: Config = good.try_into().unwrap_or_default();
        (Config { unknown, ..c }, bad)
    }

    pub fn tidy(&mut self) {
        let fix = |v: &mut f32, low: f32, high: f32, usual: f32| *v = if v.is_finite() { v.clamp(low, high) } else { usual };
        self.replay_seconds = self.replay_seconds.clamp(10, 600);
        self.short_save_seconds = self.short_save_seconds.clamp(5, 600);
        self.fps = self.fps.clamp(10, 240);
        self.game_stop_delay = self.game_stop_delay.min(3600);
        self.together.cooldown = self.together.cooldown.min(3600);
        self.moments.before = self.moments.before.clamp(3, 600);
        self.moments.after = self.moments.after.min(60);
        self.moments.loud.gap = self.moments.loud.gap.clamp(10, 600);
        self.moments.port = self.moments.port.max(1024);
        self.export_audio_kbps = self.export_audio_kbps.clamp(32, 320);
        self.controller.hold_ms = self.controller.hold_ms.min(5000);
        self.hdr.brightness = self.hdr.brightness.clamp(25, 400);
        self.session.split_minutes = self.session.split_minutes.min(24 * 60);
        self.session.max_minutes = self.session.max_minutes.min(7 * 24 * 60);
        self.editor.undo_steps = self.editor.undo_steps.clamp(1, 1000);
        #[cfg(windows)]
        {
            self.gpu_limit = self.gpu_limit.clamp(3, 90);
            if !MaxRes::SMALLEST.contains(&self.smallest_size) {
                self.smallest_size = MaxRes::P1080;
            }
            for old in ["amf_balanced", "nvenc_balanced", "qsv_balanced"] {
                if self.unknown.remove(old) == Some(toml::Value::Boolean(false)) {
                    self.effort = Effort::Quality;
                }
            }
        }
        self.own_themes.tidy();
        fix(&mut self.ui_scale, 0.6, 2.0, 1.0);
        fix(&mut self.bg_opacity, 0.0, 1.0, 0.18);
        fix(&mut self.deco_density, 0.0, 5.0, 1.0);
        fix(&mut self.save_sound_volume, 0.0, 2.0, 1.0);
        fix(&mut self.presses.look.size, 0.05, 0.6, 0.2);
        fix(&mut self.webcam.layer.size, 0.05, 1.0, 0.25);
        fix(&mut self.mix.montage_look.song_volume, 0.0, 1.0, 0.6);
        fix(&mut self.mix.montage_look.clips_volume, 0.0, 1.0, 1.0);
        self.captions.look.tidy();
        self.shrink.days = self.shrink.days.clamp(1, 3650);
        self.shrink.mbps = self.shrink.mbps.clamp(2, 50);
        self.after.volume = self.after.volume.min(100);
        self.export_name_template = self.export_name_template.chars().take(200).collect();
        for p in &mut self.game_profiles {
            p.replay_seconds = p.replay_seconds.map(|s| s.clamp(10, 600));
            p.short_save_seconds = p.short_save_seconds.map(|s| s.clamp(5, 600));
            p.fps = p.fps.map(|f| f.clamp(10, 240));
        }
    }

    pub fn save(&self) {
        let file = config_dir().join("config.toml");
        let Some(mut all) = table_of(self) else {
            crate::diagnostics::error("Settings", "Save failed (settings couldn't be written out)");
            return;
        };
        for (k, v) in &self.unknown {
            all.entry(k.clone()).or_insert_with(|| v.clone());
        }
        if !set_aside(&file) {
            crate::diagnostics::error("Settings", "Save skipped (the old file is still in use)");
            return;
        }
        if let Ok(s) = toml::to_string_pretty(&all)
            && let Err(err) = crate::keep::put(&file, s.as_bytes())
        {
            crate::diagnostics::error("Settings", format!("Save failed ({:?})", err.kind()));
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

    #[test]
    fn one_bad_value_inside_a_group_keeps_the_rest() {
        let text = "[webcam]\nenabled = true\nheight = \"tall\"\n[webcam.layer]\nsize = 0.4\ncorner = \"Middle\"\n\
                    [[custom_games]]\nname = \"Good\"\npath = \"C:/good.exe\"\n[[custom_games]]\nname = 5\n";
        let (c, bad) = Config::parse_lenient(text);
        assert_eq!(bad, ["custom_games", "webcam.height", "webcam.layer.corner"]);
        assert!(c.webcam.enabled && c.webcam.layer.size == 0.4);
        assert_eq!(c.custom_games.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Good"]);
    }

    #[test]
    fn settings_from_every_older_version_still_load() {
        let old = "clips_dir = \"D:/Clips\"\nreplay_seconds = 90\nfps = 120\ncodec = \"Hevc\"\ntheme = \"sakura\"\n\
                   notifications = false\ncleanup_enabled = true\ncleanup_max_gb = 80.0\n[[audio_tracks]]\nkind = \"Game\"\nenabled = true\napps = []\ndevice = \"\"\n";
        let (c, bad) = Config::parse_lenient(old);
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!((c.replay_seconds, c.fps, c.codec, c.cleanup_max_gb), (90, 120, Codec::Hevc, 80.0));
        assert_eq!((c.clips_dir, c.notifications), (PathBuf::from("D:/Clips"), false));
        assert!(!c.presses.enabled && !c.webcam.enabled && c.settings_from.is_empty(), "new things start off");
    }

    #[test]
    fn a_newer_versions_settings_are_kept() {
        let (c, bad) = Config::parse_lenient("fps = 60\n[time_travel]\nenabled = true\n");
        assert!(bad.is_empty());
        assert!(c.unknown.contains_key("time_travel") && !c.unknown.contains_key("fps"));
        let known = table_of(&Config::default()).unwrap();
        let full = toml::to_string_pretty(&known).unwrap();
        let (again, bad) = Config::parse_lenient(&full);
        assert!(bad.is_empty() && again.unknown.is_empty());
        assert_eq!(again, Config::default(), "saving and loading changes nothing");
    }

    #[test]
    fn updating_backs_up_the_old_settings() {
        let dir = std::env::temp_dir().join(format!("mimiclip-backup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        for i in 0..8 {
            std::fs::write(&file, format!("fps = {i}")).unwrap();
            back_up(&file, &format!("0.{i}.0/../x"));
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let mut kept: Vec<String> =
            std::fs::read_dir(dir.join("backups")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        kept.sort();
        assert_eq!(kept.len(), BACKUPS);
        assert_eq!(kept.last().unwrap(), "config-0.7.0..x.toml");
        assert_eq!(std::fs::read_to_string(dir.join("backups/config-0.7.0..x.toml")).unwrap(), "fps = 7");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "reads the settings file named in MIMICLIP_CHECK_SETTINGS"]
    fn my_own_settings_load() {
        let text = std::fs::read_to_string(std::env::var("MIMICLIP_CHECK_SETTINGS").unwrap()).unwrap();
        let (c, bad) = Config::parse_lenient(&text);
        assert!(bad.is_empty(), "these don't load: {bad:?}");
        let before: toml::Table = text.parse().unwrap();
        let mut after = table_of(&c).unwrap();
        after.extend(c.unknown.clone());
        for (k, v) in &before {
            let close = |a: Option<f64>, b: Option<f64>| a.zip(b).is_some_and(|(a, b)| (a - b).abs() < 1e-5);
            let now = after.get(k);
            let same = now == Some(v) || close(now.and_then(toml::Value::as_float), v.as_float());
            assert!(same || v.is_table() || v.is_array(), "{k} changed");
        }
        println!("{} settings kept, {} unknown", before.len(), c.unknown.len());
    }
}
