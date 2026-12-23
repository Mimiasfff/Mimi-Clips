use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum IconSrc {
    Exe(PathBuf),
    #[cfg(unix)]
    Steam(String),
    Program(String),
}

const SIZE: u32 = 64;

pub fn cache_dir() -> PathBuf {
    crate::config::cache_dir().join("game-icons")
}

pub fn path_for(game: &str) -> PathBuf {
    cache_dir().join(format!("{}.png", crate::game::sanitize(game)))
}

pub fn ensure(game: &str, src: &IconSrc) -> bool {
    let out = path_for(game);
    if out.exists() {
        return true;
    }
    let img = match src {
        IconSrc::Exe(p) => icon_part(p).and_then(|b| exe_icon(&b)),
        #[cfg(unix)]
        IconSrc::Steam(id) => steam_icon(id),
        IconSrc::Program(exe) => program_icon(exe),
    };
    let Some(img) = img else { return false };
    let img = img.resize(SIZE, SIZE, image::imageops::FilterType::Lanczos3);
    let _ = fs::create_dir_all(cache_dir());
    let tmp = out.with_extension("part");
    img.save_with_format(&tmp, image::ImageFormat::Png).is_ok() && fs::rename(&tmp, &out).is_ok()
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

const HEADERS: u64 = 8192;
const MOST_ICONS: u64 = 32 << 20;
const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;

struct Resources<'a> {
    b: &'a [u8],
    base: usize,
    rva: u32,
}

impl<'a> Resources<'a> {
    fn parse(b: &'a [u8]) -> Option<Self> {
        if b.get(..2)? != b"MZ" {
            return None;
        }
        let pe = u32_at(b, 0x3c)? as usize;
        if b.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let coff = pe + 4;
        let sections = u16_at(b, coff + 2)? as usize;
        let opt_size = u16_at(b, coff + 16)? as usize;
        let opt = coff + 20;
        let dirs = match u16_at(b, opt)? {
            0x10b => opt + 96,
            0x20b => opt + 112,
            _ => return None,
        };
        let rva = u32_at(b, dirs + 2 * 8)?;
        if rva == 0 {
            return None;
        }
        let table = opt + opt_size;
        let base = (0..sections).find_map(|i| {
            let s = table + i * 40;
            let (vsize, vaddr, raw_size, raw_ptr) = (u32_at(b, s + 8)?, u32_at(b, s + 12)?, u32_at(b, s + 16)?, u32_at(b, s + 20)?);
            (rva >= vaddr && rva < vaddr + vsize.max(raw_size)).then(|| (raw_ptr + (rva - vaddr)) as usize)
        })?;
        Some(Resources { b, base, rva })
    }

    fn entries(&self, off: usize) -> Vec<(Option<u32>, usize, bool)> {
        let d = self.base + off;
        let (Some(named), Some(ids)) = (u16_at(self.b, d + 12), u16_at(self.b, d + 14)) else { return Vec::new() };
        (0..(named as usize + ids as usize).min(4096))
            .filter_map(|i| {
                let e = d + 16 + i * 8;
                let name = u32_at(self.b, e)?;
                let target = u32_at(self.b, e + 4)?;
                let id = (name & 0x8000_0000 == 0).then_some(name);
                Some((id, (target & 0x7fff_ffff) as usize, target & 0x8000_0000 != 0))
            })
            .collect()
    }

    fn data(&self, off: usize) -> Option<&'a [u8]> {
        let e = self.base + off;
        let rva = u32_at(self.b, e)?;
        let size = u32_at(self.b, e + 4)? as usize;
        let start = self.base + rva.checked_sub(self.rva)? as usize;
        self.b.get(start..start + size)
    }

    fn first_leaf(&self, off: usize, depth: u8) -> Option<&'a [u8]> {
        for (_, o, sub) in self.entries(off) {
            let found = if sub { if depth < 3 { self.first_leaf(o, depth + 1) } else { None } } else { self.data(o) };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn find(&self, kind: u32, id: u32) -> Option<&'a [u8]> {
        let (_, t, _) = self.entries(0).into_iter().find(|(i, _, sub)| *i == Some(kind) && *sub)?;
        let (_, n, sub) = self.entries(t).into_iter().find(|(i, _, _)| *i == Some(id))?;
        if sub { self.first_leaf(n, 2) } else { self.data(n) }
    }

    fn first_group(&self) -> Option<&'a [u8]> {
        let (_, t, _) = self.entries(0).into_iter().find(|(i, _, sub)| *i == Some(RT_GROUP_ICON) && *sub)?;
        self.first_leaf(t, 1)
    }
}

fn icon_part(path: &Path) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(path).ok()?;
    let whole = file.metadata().ok()?.len();
    let mut head = vec![];
    file.by_ref().take(HEADERS).read_to_end(&mut head).ok()?;
    let from = Resources::parse(&head)?.base as u64;
    let size = whole.checked_sub(from)?.min(MOST_ICONS);
    let mut part = vec![0; usize::try_from(from + size).ok()?];
    let shown = head.len().min(part.len());
    part[..shown].copy_from_slice(&head[..shown]);
    file.seek(SeekFrom::Start(from)).ok()?;
    file.read_exact(&mut part[from as usize..]).ok()?;
    Some(part)
}

pub fn exe_icon(b: &[u8]) -> Option<image::DynamicImage> {
    let res = Resources::parse(b)?;
    let group = res.first_group()?;
    let count = u16_at(group, 4)? as usize;
    let best = (0..count.min(64))
        .filter_map(|i| {
            let e = 6 + i * 14;
            let w = *group.get(e)? as u32;
            let bpp = u16_at(group, e + 6)?;
            let id = u16_at(group, e + 12)?;
            Some(((if w == 0 { 256 } else { w }), bpp, id, group.get(e..e + 12)?))
        })
        .max_by_key(|(w, bpp, _, _)| (*w, *bpp))?;
    let data = res.find(RT_ICON, best.2 as u32)?;
    if data.starts_with(b"\x89PNG") {
        return image::load_from_memory_with_format(data, image::ImageFormat::Png).ok();
    }
    let mut ico = Vec::with_capacity(22 + data.len());
    ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]);
    ico.extend_from_slice(&best.3[..8]);
    ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(data);
    image::load_from_memory_with_format(&ico, image::ImageFormat::Ico).ok()
}

fn load(p: &Path) -> Option<image::DynamicImage> {
    image::open(p).ok()
}

#[cfg(unix)]
fn steam_icon(appid: &str) -> Option<image::DynamicImage> {
    let home = dirs::home_dir()?;
    for size in ["256x256", "128x128", "96x96", "64x64", "48x48", "32x32"] {
        let p = home.join(format!(".local/share/icons/hicolor/{size}/apps/steam_icon_{appid}.png"));
        if let Some(i) = load(&p) {
            return Some(i);
        }
    }
    for root in [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"] {
        let cache = home.join(root).join("appcache/librarycache");
        if let Some(i) = load(&cache.join(format!("{appid}_icon.jpg"))) {
            return Some(i);
        }
        if let Ok(rd) = fs::read_dir(cache.join(appid)) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.len() == 44
                    && n.ends_with(".jpg")
                    && n[..40].bytes().all(|c| c.is_ascii_hexdigit())
                    && let Some(i) = load(&e.path())
                {
                    return Some(i);
                }
            }
        }
    }
    None
}

fn data_dirs() -> Vec<PathBuf> {
    let mut v = vec![dirs::data_dir().unwrap_or_default()];
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    v.push(PathBuf::from("/var/lib/flatpak/exports/share"));
    v.push(dirs::home_dir().unwrap_or_default().join(".local/share/flatpak/exports/share"));
    v
}

fn desktop_icon_name(exe: &str) -> Option<String> {
    for d in data_dirs() {
        let Ok(rd) = fs::read_dir(d.join("applications")) else { continue };
        for e in rd.flatten() {
            let Ok(text) = fs::read_to_string(e.path()) else { continue };
            let runs = text.lines().filter_map(|l| l.strip_prefix("Exec=")).any(|cmd| {
                cmd.split_whitespace().take(6).any(|w| w.trim_matches('"').rsplit('/').next().is_some_and(|f| f.eq_ignore_ascii_case(exe)))
            });
            if runs && let Some(icon) = text.lines().find_map(|l| l.strip_prefix("Icon=")) {
                return Some(icon.trim().to_string());
            }
        }
    }
    None
}

fn program_icon(exe: &str) -> Option<image::DynamicImage> {
    let name = desktop_icon_name(exe).unwrap_or_else(|| exe.to_string());
    if name.starts_with('/') {
        return load(Path::new(&name));
    }
    for d in data_dirs() {
        for size in ["256x256", "128x128", "96x96", "64x64", "48x48"] {
            if let Some(i) = load(&d.join(format!("icons/hicolor/{size}/apps/{name}.png"))) {
                return Some(i);
            }
        }
        if let Some(i) = load(&d.join(format!("pixmaps/{name}.png"))) {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_exe(png: &[u8]) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        let coff = 0x84;
        b[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
        b[coff + 16..coff + 18].copy_from_slice(&224u16.to_le_bytes());
        let opt = coff + 20;
        b[opt..opt + 2].copy_from_slice(&0x10bu16.to_le_bytes());
        let rsrc_rva = 0x1000u32;
        b[opt + 96 + 16..opt + 96 + 20].copy_from_slice(&rsrc_rva.to_le_bytes());
        let sec = opt + 224;
        b[sec..sec + 5].copy_from_slice(b".rsrc");
        let raw = 0x200u32;
        b[sec + 8..sec + 12].copy_from_slice(&0x1000u32.to_le_bytes());
        b[sec + 12..sec + 16].copy_from_slice(&rsrc_rva.to_le_bytes());
        b[sec + 16..sec + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        b[sec + 20..sec + 24].copy_from_slice(&raw.to_le_bytes());

        let mut r = vec![0u8; 0x200];
        let dir = |r: &mut Vec<u8>, at: usize, entries: &[(u32, u32)]| {
            r[at + 14..at + 16].copy_from_slice(&(entries.len() as u16).to_le_bytes());
            for (i, (id, off)) in entries.iter().enumerate() {
                let e = at + 16 + i * 8;
                r[e..e + 4].copy_from_slice(&id.to_le_bytes());
                r[e + 4..e + 8].copy_from_slice(&off.to_le_bytes());
            }
        };
        const SUB: u32 = 0x8000_0000;
        dir(&mut r, 0x00, &[(RT_ICON, SUB | 0x20), (RT_GROUP_ICON, SUB | 0x40)]);
        dir(&mut r, 0x20, &[(1, 0x60)]);
        dir(&mut r, 0x40, &[(101, 0x70)]);
        let leaf = |r: &mut Vec<u8>, at: usize, data_off: u32, size: u32| {
            r[at..at + 4].copy_from_slice(&(rsrc_rva + data_off).to_le_bytes());
            r[at + 4..at + 8].copy_from_slice(&size.to_le_bytes());
        };
        let group: Vec<u8> =
            [&[0u8, 0, 1, 0, 1, 0][..], &[16, 16, 0, 0, 1, 0, 32, 0], &(png.len() as u32).to_le_bytes(), &1u16.to_le_bytes()].concat();
        leaf(&mut r, 0x60, 0x100, png.len() as u32);
        leaf(&mut r, 0x70, 0x80, group.len() as u32);
        r[0x80..0x80 + group.len()].copy_from_slice(&group);
        r.resize(0x100, 0);
        r.extend_from_slice(png);
        b.truncate(raw as usize);
        b.extend_from_slice(&r);
        b
    }

    #[test]
    fn reads_the_icon_out_of_an_exe() {
        let mut png = Vec::new();
        image::DynamicImage::new_rgba8(16, 16).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let img = exe_icon(&fake_exe(&png)).expect("icon");
        assert_eq!((img.width(), img.height()), (16, 16));
        assert!(exe_icon(b"MZ not really").is_none());
        assert!(exe_icon(&[]).is_none());
    }
}
