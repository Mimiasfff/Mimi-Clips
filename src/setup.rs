use crate::config::{Config, table_of};
use serde::{Deserialize, Serialize};
use std::path::Path;
use toml::{Table, Value};

pub const EXTENSION: &str = "mimiclip";
const VERSION: u32 = 1;
const LARGEST: u64 = 1 << 20;
const LARGEST_THEME: usize = crate::themes::sheet::LARGEST;

pub struct Section {
    pub name: &'static str,
    pub about: &'static str,
    pub keys: &'static [&'static str],
}

pub const SECTIONS: [Section; 7] = [
    Section {
        name: "Look",
        about: "Theme, colours, decorations and layout",
        keys: &[
            "theme",
            "seasons.look",
            "seasons.days",
            "decorations",
            "deco_density",
            "animations",
            "flag_ribbon",
            "accent_override",
            "accent2_override",
            "bg_opacity",
            "ui_scale",
            "card_size",
            "header",
            "recording_choices",
            "log_in_sidebar",
            "feedback_button",
            "full_explanations",
        ],
    },
    Section {
        name: "Shortcuts",
        about: "Hotkeys, controller buttons and what your words do",
        keys: &["hotkeys", "controller", "words.act", "words.sure", "words.in_games"],
    },
    Section {
        name: "Recording",
        about: "Length, frame rate, quality, HDR and full sessions",
        keys: &[
            "replay_seconds",
            "short_save_seconds",
            "fps",
            "quality",
            "codec",
            "show_cursor",
            "replay_in_ram",
            "resource_saver",
            "max_res",
            #[cfg(windows)]
            "auto_size",
            #[cfg(windows)]
            "gpu_limit",
            #[cfg(windows)]
            "smallest_size",
            #[cfg(windows)]
            "full_speed",
            #[cfg(windows)]
            "effort",
            #[cfg(windows)]
            "steady_fps",
            "record_when",
            "game_stop_delay",
            "game_record_notify",
            "hdr",
            "session",
        ],
    },
    Section { name: "Per-game settings", about: "What each game does differently", keys: &["game_profiles"] },
    Section {
        name: "Editing and exports",
        about: "Export defaults, GIFs, music lowering, mic clean-up, captions and the editor",
        keys: &[
            "editor",
            "captions.look",
            "captions.short",
            "mix.angle_look",
            "mix.montage_look",
            "gif",
            "batch.gif",
            "batch.preset",
            "batch.custom_mb",
            "batch.codec",
            "batch.res",
            "batch.fps",
            "export_preset",
            "export_codec",
            "export_audio_kbps",
            "export_name_template",
            "discord_mb",
            "ducking",
            "mic_cleanup",
        ],
    },
    Section {
        name: "Overlays",
        about: "Where your webcam and buttons go, and which keys show",
        keys: &["webcam.layer", "presses.look", "presses.keys", "presses.keyboard", "presses.controller"],
    },
    Section {
        name: "Automatic clips",
        about: "Which events get a clip or a marker, and how long the clips are",
        keys: &[
            "moments.before",
            "moments.after",
            "moments.skip_saved",
            "moments.name_clips",
            "moments.sound",
            "moments.warmup",
            "moments.loud.act",
            "moments.loud.from",
            "moments.loud.gap",
            "moments.loud.in_games",
            "moments.cs2.acts",
            "moments.dota2.acts",
            "moments.rocket_league.acts",
            "moments.league.acts",
        ],
    },
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Css {
    #[serde(default)]
    pub name: String,
    pub css: String,
}

#[derive(Serialize, Deserialize)]
struct File {
    mimiclip_setup: u32,
    #[serde(default)]
    name: String,
    settings: Table,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    themes: Option<Vec<Css>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub what: String,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug)]
pub struct Setup {
    pub name: String,
    pub themes: Option<Vec<Css>>,
    parts: Vec<(usize, Table)>,
}

fn look_up<'a>(t: &'a Table, path: &str) -> Option<&'a Value> {
    match path.split_once('.') {
        Some((a, b)) => look_up(t.get(a)?.as_table()?, b),
        None => t.get(path),
    }
}

fn put(t: &mut Table, path: &str, v: Value) {
    match path.split_once('.') {
        Some((a, b)) => {
            if let Value::Table(inner) = t.entry(a).or_insert_with(|| Value::Table(Table::new())) {
                put(inner, b, v);
            }
        }
        None => {
            t.insert(path.into(), v);
        }
    }
}

fn drop_key(t: &mut Table, path: &str) {
    match path.split_once('.') {
        Some((a, b)) => {
            if let Some(Value::Table(inner)) = t.get_mut(a) {
                drop_key(inner, b);
            }
        }
        None => {
            t.remove(path);
        }
    }
}

pub fn take(cfg: &Config, keys: &[&str]) -> Option<Table> {
    let (all, mut out) = (table_of(cfg)?, Table::new());
    for key in keys {
        if let Some(v) = look_up(&all, key) {
            put(&mut out, key, v.clone());
        }
    }
    Some(out)
}

pub fn give(cfg: &Config, keys: &[&str], from: &Table) -> Config {
    let Some(mut now) = table_of(cfg) else { return cfg.clone() };
    for key in keys {
        let Some(v) = look_up(from, key) else {
            if key.ends_with("_override") || key.ends_with("_image") || *key == "seasons.look" {
                drop_key(&mut now, key);
            }
            continue;
        };
        let mut trial = now.clone();
        put(&mut trial, key, v.clone());
        if trial.clone().try_into::<Config>().is_ok() {
            now = trial;
        }
    }
    let Ok(mut new) = now.try_into::<Config>() else { return cfg.clone() };
    new.unknown = cfg.unknown.clone();
    new.tidy();
    new
}

pub fn export(cfg: &Config, name: &str, chosen: &[bool], themes: Option<Vec<Css>>) -> Result<String, String> {
    let picked = SECTIONS.iter().zip(chosen).filter(|(_, on)| **on);
    let keys: Vec<&str> = picked.flat_map(|(s, _)| s.keys).copied().collect();
    let settings = take(cfg, &keys).ok_or("Your settings couldn't be read.")?;
    let name = name.trim().chars().take(60).collect();
    let themes = themes.filter(|_| chosen.first() == Some(&true));
    toml::to_string_pretty(&File { mimiclip_setup: VERSION, name, settings, themes }).map_err(|e| e.to_string())
}

pub fn open(path: &Path) -> Result<Setup, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("The file couldn't be opened: {e}"))?.len();
    if size > LARGEST {
        return Err("That file is too big to be a MimiClip setup.".into());
    }
    read(&std::fs::read_to_string(path).map_err(|_| "That isn't a MimiClip setup.".to_string())?)
}

pub fn read(text: &str) -> Result<Setup, String> {
    let file: File = toml::from_str(text).map_err(|_| "That isn't a MimiClip setup.".to_string())?;
    if file.mimiclip_setup > VERSION {
        return Err("This setup comes from a newer MimiClip. Update MimiClip to open it.".into());
    }
    let mut parts = Vec::new();
    for (i, s) in SECTIONS.iter().enumerate() {
        let mut part = Table::new();
        for key in s.keys {
            if let Some(v) = look_up(&file.settings, key) {
                put(&mut part, key, v.clone());
            }
        }
        if !part.is_empty() {
            parts.push((i, part));
        }
    }
    if parts.is_empty() {
        return Err("There are no settings in that file.".into());
    }
    let name = file.name.chars().filter(|c| !c.is_control()).take(60).collect();
    let themes = file.themes.map(|t| t.into_iter().filter(|t| t.css.len() <= LARGEST_THEME).take(10).collect());
    Ok(Setup { name, themes, parts })
}

impl Setup {
    pub fn has(&self, section: usize) -> bool {
        self.parts.iter().any(|(i, _)| *i == section)
    }

    pub fn apply(&self, cfg: &Config, chosen: &[bool]) -> Config {
        let picked = self.parts.iter().filter(|(i, _)| chosen.get(*i) == Some(&true));
        picked.fold(cfg.clone(), |cfg, (i, part)| give(&cfg, SECTIONS[*i].keys, part))
    }

    pub fn changes(&self, cfg: &Config, section: usize) -> Vec<Change> {
        let only: Vec<bool> = (0..SECTIONS.len()).map(|i| i == section).collect();
        let (Some(a), Some(b)) = (table_of(cfg), table_of(&self.apply(cfg, &only))) else { return vec![] };
        let mut out = Vec::new();
        compare("", &Value::Table(a), &Value::Table(b), &mut out);
        out
    }
}

fn plain(v: &Value) -> String {
    match v {
        Value::Boolean(true) => "on".into(),
        Value::Boolean(false) => "off".into(),
        Value::String(s) if s.is_empty() => "none".into(),
        Value::String(s) => s.chars().take(60).collect(),
        Value::Float(f) => format!("{}", (f * 100.0).round() / 100.0),
        Value::Array(list) if list.is_empty() => "none".into(),
        Value::Array(list) if list.iter().any(Value::is_table) => format!("{} set up", list.len()),
        Value::Array(list) => list.iter().map(plain).collect::<Vec<_>>().join(", ").chars().take(80).collect(),
        Value::Table(_) => "changed".into(),
        other => other.to_string(),
    }
}

fn compare(name: &str, a: &Value, b: &Value, out: &mut Vec<Change>) {
    if a == b {
        return;
    }
    if let (Value::Table(x), Value::Table(y)) = (a, b) {
        let none = Value::String(String::new());
        let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
        keys.sort();
        keys.dedup();
        for k in keys {
            let part = k.replace('_', " ");
            let label = if name.is_empty() { part } else { format!("{name}: {part}") };
            compare(&label, x.get(k).unwrap_or(&none), y.get(k).unwrap_or(&none), out);
        }
        return;
    }
    let mut what = name.to_string();
    if let Some(first) = what.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    out.push(Change { what, from: plain(a), to: plain(b) });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Act, CustomGame, DiscordChannel, GameMoments, GameProfile, MomentSettings, RecordWhen};

    const ALL: [bool; SECTIONS.len()] = [true; SECTIONS.len()];

    fn private_config() -> Config {
        let mut c = Config { fps: 144, theme: "midnight".into(), ..Default::default() };
        c.clips_dir = "C:/Users/SecretName/Videos".into();
        c.hero_image = Some("C:/Users/SecretName/me.png".into());
        c.save_sound_file = Some("C:/Users/SecretName/ding.wav".into());
        c.custom_games = vec![CustomGame { name: "SecretGame".into(), path: "C:/secret.exe".into() }];
        c.post.channels = vec![DiscordChannel { url: "https://discord.com/api/webhooks/1/SecretToken".into(), ..Default::default() }];
        c.batch.post_to = "SecretToken".into();
        c.beta_key = "SecretKey".into();
        c.webcam.device = "SecretCam".into();
        c.webcam.enabled = true;
        c.presses.enabled = true;
        c.record_when = RecordWhen::GamesOnly;
        c.moments =
            MomentSettings { enabled: true, before: 33, token: "SecretToken".into(), folder: "SecretFolder".into(), ..Default::default() };
        c.moments.files = vec!["C:/Users/SecretName/game.cfg".into()];
        c.moments.cs2 = GameMoments { on: true, folder: Some("C:/SecretGame".into()), name: "SecretName".into(), ..Default::default() };
        c.moments.cs2.acts.insert("death".into(), Act::Clip);
        c.game_profiles = vec![GameProfile { game: "VALORANT".into(), enabled: true, replay_seconds: Some(30), ..Default::default() }];
        c
    }

    #[test]
    fn a_shared_setup_has_nothing_private_in_it() {
        let text = export(&private_config(), "Mine", &ALL, Some(vec![])).unwrap();
        for private in ["Secret", "webhook", "discord.com", "Users", "device", "enabled = true\nkeyboard"] {
            assert!(!text.contains(private), "{private} is in the file:\n{text}");
        }
        assert!(text.contains("VALORANT") && text.contains("midnight") && text.contains("144"));
    }

    #[test]
    fn opening_one_changes_only_what_was_picked() {
        let setup = read(&export(&private_config(), "Mine", &ALL, Some(vec![])).unwrap()).unwrap();
        assert_eq!(setup.name, "Mine");
        let mine = Config { fps: 60, clips_dir: "D:/Clips".into(), ..Default::default() };
        let look = setup.apply(&mine, &[true, false, false, false, false, false]);
        assert_eq!((look.theme.as_str(), look.fps), ("midnight", 60));
        let all = setup.apply(&mine, &ALL);
        assert_eq!((all.fps, all.game_profiles.len(), all.clips_dir), (144, 1, mine.clips_dir.clone()));
        assert!(!all.webcam.enabled && !all.presses.enabled, "a friend's file can't turn on a camera or key saving");
        assert_eq!((all.moments.before, all.moments.cs2.acts.get("death")), (33, Some(&Act::Clip)));
        assert!(!all.moments.enabled && !all.moments.cs2.on && all.moments.files.is_empty(), "or touch your games");
        let changes = setup.changes(&mine, 2);
        assert!(changes.contains(&Change { what: "Fps".into(), from: "60".into(), to: "144".into() }), "{changes:?}");
        assert!(setup.changes(&all_from(&setup, &mine), 2).is_empty());
    }

    fn all_from(s: &Setup, c: &Config) -> Config {
        s.apply(c, &ALL)
    }

    #[test]
    fn own_themes_go_along_with_the_look_only() {
        let css = vec![Css { name: "Neon".into(), css: "body { color: red }\n\"\"\"\\ 'x' é".into() }];
        let text = export(&private_config(), "Mine", &ALL, Some(css.clone())).unwrap();
        assert_eq!(read(&text).unwrap().themes, Some(css.clone()));
        let no_look: Vec<bool> = (0..SECTIONS.len()).map(|i| i != 0).collect();
        assert_eq!(read(&export(&private_config(), "Mine", &no_look, Some(css)).unwrap()).unwrap().themes, None);
        let mut c = private_config();
        c.own_themes.on = vec!["Secret/theme.css".into()];
        c.own_themes.links = vec![crate::config::ThemeLink { url: "https://secret.example/x.css".into(), on: true }];
        c.own_themes.author = "SecretName".into();
        assert!(!export(&c, "Mine", &ALL, Some(vec![])).unwrap().to_lowercase().contains("secret"));
    }

    #[test]
    fn bad_and_sneaky_files_do_no_harm() {
        assert!(read("hello").is_err() && read("").is_err());
        assert!(read("mimiclip_setup = 1\n[settings]\n").is_err());
        assert!(read("mimiclip_setup = 99\n[settings]\nfps = 60\n").unwrap_err().contains("newer"));
        let text = "mimiclip_setup = 1\nname = \"x\"\n[settings]\nfps = 4000000000\nui_scale = 900.0\nreplay_seconds = 4000000000\n\
                    codec = \"Nope\"\nclips_dir = \"C:/evil\"\ncleanup_enabled = true\ncleanup_max_gb = 0.1\n\
                    [settings.post]\nenabled = true\n[settings.webcam]\nenabled = true\ndevice = \"cam\"\n\
                    [settings.presses]\nenabled = true\nchat_keys = []\nkeys = [\"W\"]\n[settings.batch]\npost = true\n\
                    [settings.moments]\nenabled = true\nauto_post = true\ntogether = true\nport = 80\nbefore = 99999\n\
                    files = [\"C:/evil\"]\n[settings.moments.cs2]\non = true\nfolder = \"C:/evil\"\nacts = { ace = \"Off\" }\n";
        let mine = Config::default();
        let got = read(text).unwrap().apply(&mine, &ALL);
        assert!(got.fps <= 240 && got.ui_scale <= 2.0 && got.replay_seconds <= 600);
        assert_eq!(got.codec, mine.codec);
        assert_eq!((got.clips_dir, got.cleanup_enabled, got.post.enabled), (mine.clips_dir, false, mine.post.enabled));
        assert!(!got.webcam.enabled && got.webcam.device.is_empty() && !got.presses.enabled && !got.batch.post);
        assert_eq!(got.presses.chat_keys, mine.presses.chat_keys, "it can't switch off the chat protection");
        assert_eq!(got.presses.keys, ["W"]);
        let m = &got.moments;
        assert_eq!((m.enabled, m.auto_post, m.together, m.port, m.before), (false, false, false, mine.moments.port, 600));
        assert!(m.files.is_empty() && !m.cs2.on && m.cs2.folder.is_none() && m.cs2.acts["ace"] == Act::Off);
    }

    #[test]
    fn every_shared_setting_exists() {
        let all = table_of(&Config { accent_override: Some([1; 3]), accent2_override: Some([1; 3]), ..Default::default() }).unwrap();
        for s in &SECTIONS {
            for k in s.keys {
                assert!(look_up(&all, k).is_some(), "{k}");
            }
        }
    }
}
