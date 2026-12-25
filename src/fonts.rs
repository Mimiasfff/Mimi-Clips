use crate::hold::Hold;
use eframe::egui::{Context, FontData};
use eframe::epaint::text::{FallbackRequest, FontInsert, FontPriority, InsertFontFamily};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const MOST_MISSES: u32 = 24;

#[derive(Default)]
struct Found {
    files: HashMap<char, Option<(PathBuf, u32)>>,
    loaded: HashMap<PathBuf, FontData>,
    misses: u32,
}

#[cfg(windows)]
fn names_for(c: char) -> &'static [&'static str] {
    match c as u32 {
        0x0530..=0x058F | 0x10A0..=0x10FF | 0x1C90..=0x1CBF => &["sylfaen.ttf", "segoeui.ttf"],
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF => &["segoeui.ttf"],
        0x0900..=0x0DFF => &["Nirmala.ttc", "Nirmala.ttf"],
        0x0E00..=0x0EFF | 0x1780..=0x17FF | 0x19E0..=0x19FF => &["LeelawUI.ttf"],
        0x1000..=0x109F => &["mmrtext.ttf"],
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF => &["malgun.ttf"],
        0x1200..=0x139F => &["ebrima.ttf"],
        0x13A0..=0x167F => &["gadugi.ttf"],
        0x3040..=0x30FF | 0x31F0..=0x31FF => &["YuGothM.ttc", "msgothic.ttc", "msyh.ttc"],
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF => {
            &["msyh.ttc", "simsun.ttc", "YuGothM.ttc"]
        }
        0x1F000..=0x1FBFF => &["seguiemj.ttf", "seguisym.ttf"],
        0x2000..=0x2BFF | 0x1D400..=0x1D7FF => &["seguisym.ttf", "segoeui.ttf"],
        _ => &["segoeui.ttf", "seguisym.ttf"],
    }
}

#[cfg(windows)]
fn file_for(c: char) -> Option<(PathBuf, u32)> {
    let dir = PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    names_for(c).iter().map(|n| dir.join(n)).find(|p| p.is_file()).map(|p| (p, 0))
}

#[cfg(unix)]
fn file_for(c: char) -> Option<(PathBuf, u32)> {
    let out = crate::process::command("fc-list")
        .args(["-f", "%{file}\t%{index}\n"])
        .arg(format!(":charset={:x}:scalable=true", c as u32))
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let all: Vec<(&str, u32)> =
        text.lines().filter_map(|l| l.split_once('\t')).map(|(f, i)| (f, i.trim().parse::<u32>().unwrap_or(0) & 0xFFFF)).collect();
    let good = |f: &str| f.contains("Sans") && (f.contains("Regular") || f.contains("Medium"));
    all.iter().find(|(f, _)| good(f)).or(all.first()).map(|(f, i)| (PathBuf::from(f), *i))
}

fn find(found: &mut Found, c: char) -> Option<(PathBuf, FontData)> {
    let known = found.files.get(&c).cloned();
    let (path, index) = match known {
        Some(k) => k?,
        None if found.misses >= MOST_MISSES => return None,
        None => {
            let file = file_for(c);
            found.misses += u32::from(file.is_none());
            found.files.insert(c, file.clone());
            file?
        }
    };
    if !found.loaded.contains_key(&path) {
        let mut data = FontData::from_owned(std::fs::read(&path).ok()?);
        data.index = index;
        found.loaded.insert(path.clone(), data);
    }
    let data = found.loaded.get(&path)?.clone();
    Some((path, data))
}

pub fn install(ctx: &Context) {
    let found = Mutex::new(Found::default());
    ctx.add_font_provider(Arc::new(move |asked: &FallbackRequest<'_>| {
        let c = asked.cluster.chars().next()?;
        let (path, data) = find(&mut found.hold(), c)?;
        let name = format!("system-{}", path.file_name()?.to_string_lossy());
        Some(FontInsert::new(&name, data, vec![InsertFontFamily { family: asked.family.clone(), priority: FontPriority::Lowest }]))
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_from_everywhere_find_a_font() {
        let mut found = Found::default();
        let mut have = 0;
        for c in "あ漢한บअع☃".chars() {
            if let Some((path, _)) = find(&mut found, c) {
                assert!(path.is_file());
                have += 1;
            }
        }
        println!("{have} of 7 kinds of letters have a font here");
        if cfg!(windows) {
            assert!(have >= 5);
        }
        found.misses = MOST_MISSES;
        assert!(find(&mut found, '\u{10fff0}').is_none(), "odd letters can't make it search forever");
        assert!(!found.files.contains_key(&'\u{10fff0}'));
    }
}
