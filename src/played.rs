use crate::game::{steam_folders, steam_name, steam_roots};
use std::cmp::Reverse;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub name: String,
    pub hours: u32,
    pub icon: Option<PathBuf>,
}

fn minutes(vdf: &str) -> Vec<(&str, u32)> {
    let mut inside: Vec<&str> = Vec::new();
    let mut last = "";
    let mut out = Vec::new();
    for l in vdf.lines().map(str::trim) {
        let mut words = l.split('"').skip(1).step_by(2);
        match (l, words.next(), words.next()) {
            ("{", ..) => inside.push(last),
            ("}", ..) => _ = inside.pop(),
            (_, Some(key), None) => last = key,
            (_, Some(key), Some(value)) if key.eq_ignore_ascii_case("playtime") => {
                if let [.., apps, id] = inside[..]
                    && apps.eq_ignore_ascii_case("apps")
                    && let Ok(m) = value.parse()
                {
                    out.push((id, m));
                }
            }
            _ => {}
        }
    }
    out
}

fn last_used(steam: &[PathBuf]) -> Option<PathBuf> {
    let people = steam.iter().filter_map(|s| fs::read_dir(s.join("userdata")).ok()).flatten().flatten();
    let files = people.map(|p| p.path().join("config/localconfig.vdf"));
    files.filter_map(|f| Some((fs::metadata(&f).ok()?.modified().ok()?, f))).max().map(|f| f.1)
}

fn from_steam(steam: &[PathBuf], libraries: &[PathBuf]) -> Vec<Played> {
    let Some(text) = last_used(steam).and_then(|f| fs::read(f).ok()) else { return Vec::new() };
    let text = String::from_utf8_lossy(&text);
    let played = minutes(&text).into_iter().filter(|(_, m)| *m >= 60);
    let mut out: Vec<Played> = played
        .filter_map(|(id, m)| {
            let icon = steam.iter().find_map(|s| crate::gameicon::steam_file(s, id));
            Some(Played { name: steam_name(id, libraries)?, hours: m / 60, icon })
        })
        .collect();
    out.sort_by_key(|g| Reverse(g.hours));
    out
}

pub fn own_icon(game: &str) -> Option<PathBuf> {
    Some(crate::gameicon::path_for(game)).filter(|p| p.is_file())
}

pub fn on_this_computer(clipped: Vec<String>) -> Vec<Played> {
    let mut out = from_steam(&steam_folders(), &steam_roots());
    for name in clipped {
        if !out.iter().any(|g| g.name.eq_ignore_ascii_case(&name)) {
            out.push(Played { name, hours: 0, icon: None });
        }
    }
    for g in &mut out {
        g.icon = own_icon(&g.name).or(g.icon.take());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn put(root: &Path, name: &str, text: &str) {
        let to = root.join(name);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(to, text).unwrap();
    }

    #[test]
    fn steam_says_how_long_each_game_was_played() {
        let dir = std::env::temp_dir().join(format!("mimiclip-played-{}", std::process::id()));
        let game = |id: &str, m: &str| {
            format!(
                "\"{id}\"\n{{\n\"LastPlayed\"\t\t\"1700000000\"\n\"Playtime\"\t\t\"{m}\"\n\"cloud\"\n{{\n\"Playtime\"\t\t\"99999\"\n}}\n}}\n"
            )
        };
        let apps = [game("10", "45000"), game("20", "90"), game("30", "59"), game("40", "600"), game("50", "many")].concat();
        let vdf = format!(
            "\"UserLocalConfigStore\"\n{{\n\"Playtime\"\t\t\"7\"\n\"Software\"\n{{\n\"apps\"\n{{\n{apps}}}\n}}\n\"friends\"\n{{\n\"60\"\n{{\n\"Playtime\"\t\t\"9000\"\n}}\n}}\n}}\n"
        );
        put(&dir, "userdata/1/config/localconfig.vdf", &vdf);
        for (id, name) in [("10", "Celeste"), ("20", "Tetris"), ("30", "Barely Played"), ("60", "Not A Game")] {
            put(&dir, &format!("steamapps/appmanifest_{id}.acf"), &format!("\"AppState\"\n{{\n\"name\"\t\t\"{name}\"\n}}\n"));
        }
        put(&dir, &format!("appcache/librarycache/10/{}.jpg", "a1".repeat(20)), "");
        put(&dir, "appcache/librarycache/10/header.jpg", "");
        put(&dir, "appcache/librarycache/20_icon.jpg", "");
        let steam = std::slice::from_ref(&dir);
        let found = from_steam(steam, steam);
        let seen: Vec<_> = found.iter().map(|g| (g.name.as_str(), g.hours)).collect();
        assert_eq!(seen, [("Celeste", 750), ("Tetris", 1)]);
        assert!(found[0].icon.as_ref().is_some_and(|i| i.ends_with(format!("{}.jpg", "a1".repeat(20)))));
        assert!(found[1].icon.as_ref().is_some_and(|i| i.ends_with("20_icon.jpg")));
        assert!(from_steam(&[dir.join("nowhere")], &[]).is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
