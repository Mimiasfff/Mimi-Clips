use crate::config::Act;
use crate::effects::Area;
use crate::hold::Hold;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use cut::grid_of;
use eframe::egui;
use image::{ImageFormat, RgbImage};
use look::{Grid, Judge, Map};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, ChildStdout};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod cut;
pub mod learn;
mod look;
#[cfg(test)]
pub mod tests;
mod watch;

pub use watch::Eye;

pub const MOST: usize = 24;
const FOLDER: &str = "signs";
const MOST_YES: usize = 48;
const MOST_NO: usize = 160;

type Small = Vec<u8>;

#[derive(Clone, Debug, PartialEq)]
pub struct Sign {
    pub id: String,
    pub name: String,
    pub game: String,
    pub act: Act,
    area: Area,
    size: (u32, u32),
    judge: Arc<Judge>,
    yes: Vec<Small>,
    no: Vec<Small>,
    pub face: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    name: String,
    game: String,
    act: Act,
    area: Area,
    size: (u32, u32),
    judge: Judge,
    yes: String,
    no: String,
    face: String,
}

fn png(picture: &RgbImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn sheet(pictures: &[Small], grid: Grid) -> Option<String> {
    let (w, h) = grid.size();
    if pictures.is_empty() {
        return Some(String::new());
    }
    let all = RgbImage::from_raw(w as u32, (h * pictures.len()) as u32, pictures.concat())?;
    Some(BASE64.encode(png(&all)?))
}

fn pictures(sheet: &str, grid: Grid, most: usize) -> Option<Vec<Small>> {
    let (w, h) = grid.size();
    if sheet.is_empty() {
        return Some(vec![]);
    }
    let all = image::load_from_memory_with_format(&BASE64.decode(sheet).ok()?, ImageFormat::Png).ok()?.into_rgb8();
    let fits = all.width() as usize == w && (all.height() as usize).is_multiple_of(h) && all.height() as usize / h <= most;
    fits.then(|| all.into_raw().chunks_exact(grid.bytes()).map(<[u8]>::to_vec).collect())
}

fn maps(grid: Grid, pictures: &[Small]) -> Vec<Map> {
    pictures.iter().map(|p| Map::of(grid, p)).collect()
}

struct Stream {
    out: ChildStdout,
    told: Receiver<f64>,
    rgb: Vec<u8>,
}

impl Stream {
    fn of(child: &mut Child, crop: cut::Crop) -> Option<Stream> {
        let (out, err) = (child.stdout.take()?, child.stderr.take()?);
        let (tell, told) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(err).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&line);
                let at = line.split_once("pts_time:").and_then(|(_, t)| t.split_whitespace().next()?.parse::<f64>().ok());
                at.map(|at| tell.send(at));
            }
        });
        Some(Stream { out, told, rgb: vec![0; crop.bytes()] })
    }

    fn next(&mut self) -> Option<f64> {
        self.out.read_exact(&mut self.rgb).ok()?;
        self.told.recv_timeout(Duration::from_secs(5)).ok()
    }
}

impl Sign {
    fn grid(&self) -> Grid {
        grid_of(self.area, self.size)
    }

    fn read(id: &str, file: &Path) -> Option<Sign> {
        let k: Kept = crate::account::read_locked(file)?;
        let grid = grid_of(k.area, k.size);
        let (yes, no) = (pictures(&k.yes, grid, MOST_YES)?, pictures(&k.no, grid, MOST_NO)?);
        let sign = Sign {
            id: id.into(),
            name: k.name,
            game: k.game,
            act: k.act,
            area: k.area,
            size: k.size,
            judge: Arc::new(k.judge),
            yes,
            no,
            face: BASE64.decode(k.face).ok()?,
        };
        (sign.judge.fits(grid) && k.area == k.area.fitted()).then_some(sign)
    }

    pub fn store(&self, dir: &Path) -> Result<(), String> {
        let grid = self.grid();
        let kept = Kept {
            name: self.name.clone(),
            game: self.game.clone(),
            act: self.act,
            area: self.area,
            size: self.size,
            judge: (*self.judge).clone(),
            yes: sheet(&self.yes, grid).ok_or("The pictures couldn't be written")?,
            no: sheet(&self.no, grid).ok_or("The pictures couldn't be written")?,
            face: BASE64.encode(&self.face),
        };
        crate::account::write_locked(&dir.join(FOLDER).join(&self.id), &kept)
    }

    pub fn forget(&self, dir: &Path) {
        let _ = std::fs::remove_file(dir.join(FOLDER).join(&self.id));
    }

    pub fn was_wrong(&mut self, pictures: &[Small]) -> bool {
        let (grid, known, mut all) = (self.grid(), self.no.len(), self.no.clone());
        all.extend(pictures.iter().filter(|p| p.len() == grid.bytes()).cloned());
        let (yes, no) = (maps(grid, &self.yes), maps(grid, &all));
        let judge = Judge::learn(&yes.iter().collect::<Vec<_>>(), &no.iter().collect::<Vec<_>>());
        let sure: Vec<f32> = no.iter().map(|m| judge.sees(m)).collect();
        if sure[known..].iter().any(|s| *s > 0.0) {
            return false;
        }
        let mut easiest: Vec<usize> = (0..known).collect();
        easiest.sort_by(|a, b| sure[*a].total_cmp(&sure[*b]));
        easiest.truncate(all.len().saturating_sub(MOST_NO));
        let mut at = 0..;
        all.retain(|_| at.next().is_some_and(|i| !easiest.contains(&i)));
        (self.no, self.judge) = (all, Arc::new(judge));
        true
    }

    pub fn small_size(&self) -> [usize; 2] {
        self.grid().size().into()
    }

    pub fn wanted(&self) -> Wanted {
        Wanted { id: self.id.clone(), area: self.area, grid: self.grid(), judge: self.judge.clone() }
    }
}

pub fn load(dir: &Path) -> Vec<Sign> {
    let files = std::fs::read_dir(dir.join(FOLDER)).into_iter().flatten().flatten();
    let named = files.filter_map(|f| Some((f.file_name().into_string().ok()?, f.path()))).filter(|(id, _)| !id.contains('.'));
    let mut all: Vec<Sign> = named.filter_map(|(id, file)| Sign::read(&id, &file)).collect();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    all.truncate(MOST);
    all
}

#[derive(Clone, Debug)]
pub struct Wanted {
    id: String,
    area: Area,
    grid: Grid,
    judge: Arc<Judge>,
}

impl PartialEq for Wanted {
    fn eq(&self, other: &Wanted) -> bool {
        self.id == other.id && Arc::ptr_eq(&self.judge, &other.judge)
    }
}

pub struct Sighting {
    pub id: String,
    pub at: f64,
    pub picture: Small,
}

pub struct Eyes {
    wanted: Mutex<Vec<Wanted>>,
    turn: AtomicU32,
    seen: Mutex<Vec<Sighting>>,
    wake: egui::Context,
}

impl Eyes {
    pub fn new(wake: egui::Context) -> Arc<Eyes> {
        Arc::new(Eyes { wanted: Mutex::default(), turn: AtomicU32::new(0), seen: Mutex::default(), wake })
    }

    pub fn look_for(&self, wanted: Vec<Wanted>) {
        let mut now = self.wanted.hold();
        if *now != wanted {
            *now = wanted;
            self.turn.fetch_add(1, Ordering::Release);
        }
    }

    pub fn seen(&self) -> Vec<Sighting> {
        std::mem::take(&mut self.seen.hold())
    }

    #[cfg(any(test, debug_assertions))]
    pub fn pretend(&self, sign: &Sign, at: f64, right: bool) {
        let picture = if right { &sign.yes } else { &sign.no }.first().cloned().unwrap_or_default();
        self.seen.hold().push(Sighting { id: sign.id.clone(), at, picture });
        self.wake.request_repaint();
    }

    #[cfg(test)]
    pub fn looks_for(&self) -> usize {
        self.wanted.hold().len()
    }

    fn look_at(&self, wanted: &[Wanted], at: f64, cut: impl Fn(&Wanted) -> Small) {
        for w in wanted {
            let picture = cut(w);
            if w.judge.sees(&Map::of(w.grid, &picture)) > 0.0 {
                self.seen.hold().push(Sighting { id: w.id.clone(), at, picture });
                self.wake.request_repaint();
            }
        }
    }
}
