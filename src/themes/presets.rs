use super::shelf::{self, Seen, active};
use crate::config::{self, Config};
use crate::setup::{Css, SECTIONS, give, take};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use toml::Table;

const MOST: usize = 200;
const LARGEST: u64 = 8 << 20;
const END: &str = ".look";
const MORE: [&str; 6] = ["own_themes.enabled", "own_themes.on", "own_themes.quick", "own_themes.links", "hero_image", "bg_image"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quick: Option<String>,
    #[serde(default)]
    look: Table,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    themes: Vec<Css>,
    #[serde(skip)]
    pub file: PathBuf,
}

pub fn dir() -> PathBuf {
    config::config_dir().join("presets")
}

fn keys() -> Vec<&'static str> {
    SECTIONS[0].keys.iter().chain(&MORE).copied().collect()
}

pub fn list(dir: &Path) -> Vec<Preset> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let mut all: Vec<Preset> = files.filter(|p| p.to_string_lossy().ends_with(END)).take(MOST).filter_map(|p| read(&p)).collect();
    all.sort_by_key(|p| (p.name.to_lowercase(), p.file.clone()));
    all
}

fn read(file: &Path) -> Option<Preset> {
    if std::fs::metadata(file).ok()?.len() > LARGEST {
        return None;
    }
    let mut p: Preset = toml::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    p.file = file.into();
    if p.name.trim().is_empty() {
        p.name = file.file_stem()?.to_string_lossy().into_owned();
    }
    Some(p)
}

impl Preset {
    pub fn now(name: &str, cfg: &Config, seen: &Seen) -> Preset {
        let themes = active(seen, &cfg.own_themes.on).into_iter().map(|t| Css { name: t.id.clone(), css: t.text.to_string() });
        Preset {
            name: name.trim().chars().take(60).collect(),
            quick: seen.quick.as_ref().filter(|q| !q.text.trim().is_empty()).map(|q| q.text.to_string()),
            look: take(cfg, &keys()).unwrap_or_default(),
            themes: themes.collect(),
            file: PathBuf::new(),
        }
    }

    pub fn same_look(&self, other: &Preset) -> bool {
        (&self.look, &self.quick, &self.themes) == (&other.look, &other.quick, &other.themes)
    }

    pub fn config(&self, cfg: &Config) -> Config {
        give(cfg, &keys(), &self.look)
    }

    pub fn theme(&self, id: &str) -> Option<&str> {
        self.themes.iter().find(|t| t.name == id).map(|t| t.css.as_str())
    }

    pub fn save(&mut self, dir: &Path) -> Result<(), String> {
        let oops = |e: &dyn std::fmt::Display| format!("The preset couldn't be saved: {e}");
        std::fs::create_dir_all(dir).map_err(|e| oops(&e))?;
        if self.file.as_os_str().is_empty() {
            self.file = shelf::free(dir, &self.name, END);
        }
        let text = toml::to_string_pretty(self).map_err(|e| oops(&e))?;
        crate::keep::put(&self.file, text.as_bytes()).map_err(|e| oops(&e))
    }

    pub fn put_back(&self, themes: &Path) -> Vec<String> {
        self.themes.iter().filter_map(|t| shelf::restore(themes, &t.name, &t.css).err()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DressUp, Seasons, ThemeLink};

    fn place(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mimiclip-presets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_preset_brings_the_whole_look_back() {
        let dir = place("back");
        let (themes, presets) = (dir.join("themes"), dir.join("presets"));
        let id = shelf::make(&themes, "Neon", "body { color: red }", &[]).unwrap();
        std::fs::write(dir.join("quick.css"), "a { color: blue }").unwrap();
        let seen = shelf::scan(&themes, &dir.join("quick.css"), &Seen::default());
        let mut then = Config { theme: "sakura".into(), accent_override: Some([1, 2, 3]), fps: 144, bg_opacity: 0.5, ..Default::default() };
        then.own_themes.on = vec![id.clone()];
        then.own_themes.links = vec![ThemeLink { url: "https://a.example/x.css".into(), on: true }];
        then.bg_image = Some("C:/pictures/sky.png".into());
        Preset::now(" Night ", &then, &seen).save(&presets).unwrap();
        let mut again = Preset::now("Night", &Config::default(), &Seen::default());
        again.save(&presets).unwrap();

        let all = list(&presets);
        assert_eq!(
            all.iter().map(|p| (p.name.as_str(), p.file.file_name().unwrap().to_str().unwrap())).collect::<Vec<_>>(),
            [("Night", "Night 2.look"), ("Night", "Night.look")]
        );
        let night = &all[1];
        std::fs::remove_dir_all(themes.join("Neon")).unwrap();
        let mine = Config { fps: 60, hero_image: Some("x.png".into()), accent2_override: Some([9; 3]), ..Default::default() };
        let now = night.config(&mine);
        assert_eq!((now.theme.as_str(), now.accent_override, now.accent2_override, now.fps), ("sakura", Some([1, 2, 3]), None, 60));
        assert_eq!((now.own_themes.on.clone(), now.own_themes.links.len()), (vec![id.clone()], 1));
        assert_eq!((now.bg_image, now.hero_image), (then.bg_image.clone(), None));
        assert!(night.put_back(&themes).is_empty());
        assert_eq!(std::fs::read_to_string(themes.join(&id)).unwrap(), "body { color: red }");
        assert_eq!((night.quick.as_deref(), night.theme(&id)), (Some("a { color: blue }"), Some("body { color: red }")));
        assert!(night.same_look(&Preset::now("Other", &then, &seen)) && !night.same_look(&again));
        let dressed =
            Config { seasons: Seasons { look: DressUp::Everything, south: Some(true), ..Default::default() }, ..Default::default() };
        let winter = Preset::now("Winter", &dressed, &Seen::default());
        assert_eq!(
            winter.config(&Config::default()).seasons,
            Seasons { look: DressUp::Everything, ..Default::default() },
            "not where I live"
        );
        let older = Preset { look: Table::new(), ..winter };
        assert_eq!(older.config(&dressed).seasons.look, DressUp::Off, "or nobody would see what they picked");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn broken_presets_are_left_out() {
        let dir = place("broken");
        for (name, text) in [("a.look", "= nope"), ("b.txt", "name = \"b\""), ("c.look", ""), ("d.look", "[look]\ntheme = 5\nfps = 1\n")] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let all = list(&dir);
        assert_eq!(all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["c", "d"]);
        let cfg = all[1].config(&Config::default());
        assert_eq!((cfg.theme, cfg.fps), (Config::default().theme, Config::default().fps), "only the look, and only what makes sense");
        assert!(list(&dir.join("nowhere")).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
