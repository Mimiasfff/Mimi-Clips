use super::cut::Crop;
use super::learn::{Pictures, Place, fits_with, still};
use super::*;
use crate::mix::Film;
use std::sync::atomic::AtomicBool;

pub const FACE: Area = Area { x: 280.0 / 640.0, y: 240.0 / 360.0, w: 80.0 / 640.0, h: 80.0 / 360.0 };

pub fn game_with_faces(seed: u32, secs: u32, shown: &[(f64, f64)]) -> String {
    let now: Vec<String> = shown.iter().map(|(from, to)| format!("between(t,{from},{to})")).collect();
    let when = if now.is_empty() { "0".into() } else { now.join("+") };
    let boxes = [
        "290:250:60:60:black@0.7:fill",
        "290:250:60:60:orange:4",
        "302:264:14:14:white:fill",
        "324:264:14:14:white:fill",
        "306:290:28:6:white:fill",
    ];
    let face: String = boxes.iter().map(|b| format!(",drawbox={b}:enable='{when}'")).collect();
    let turns = 0.13 + f64::from(seed % 5) * 0.07;
    format!("testsrc2=s=640x360:r=30:d={secs},rotate=a=t*{turns}+{seed}:c=olive,hue=H=t*0.6+{seed}{face}")
}

fn film(dir: &Path, seed: u32, secs: u32, shown: &[(f64, f64)]) -> Film {
    let path = dir.join(format!("game-{seed}.mp4"));
    let full_every = if seed == 2 { "300" } else { "30" };
    let mut cmd = crate::process::command("ffmpeg");
    cmd.args(["-v", "error", "-y", "-f", "lavfi", "-i", &game_with_faces(seed, secs, shown), "-c:v", "libx264", "-preset", "ultrafast"]);
    cmd.args(["-g", full_every, "-sc_threshold", "0", "-pix_fmt", "yuv420p"]).arg(&path);
    assert!(cmd.status().unwrap().success());
    let probe = crate::media::probe(&path).unwrap();
    Film { path, probe }
}

fn read(films: Vec<Film>, at: f64, area: Area) -> Result<Pictures, String> {
    Pictures::read(films, at, area, &AtomicBool::new(false), &|_, _| {})
}

pub fn taught(dir: &Path) -> Sign {
    let films = vec![film(dir, 1, 12, &[(2.5, 5.2)]), film(dir, 2, 14, &[(3.6, 6.3), (9.7, 12.2)])];
    let p = read(films, 4.0, FACE).unwrap();
    p.sign(&p.learn(None), "Face".into(), "Some game".into(), Act::Clip)
}

fn times(p: &Pictures, places: &[Place], film: usize) -> Vec<f64> {
    let found = places.iter().filter(|p| p.sure > 0.0).flat_map(|p| p.shots.clone()).map(|i| &p.shots[i]);
    let mut all: Vec<f64> = found.filter(|s| s.film == film).map(|s| s.at.round()).collect();
    all.sort_by(f64::total_cmp);
    all
}

#[test]
fn a_crop_holds_the_whole_box_and_stays_inside() {
    for size in [(1920, 1080), (2560, 1440), (1366, 768), (640, 360)] {
        for a in [FACE, Area { x: 0.0, y: 0.0, w: 0.05, h: 0.05 }, Area { x: 0.9, y: 0.93, w: 0.1, h: 0.07 }, Area::FULL] {
            let grid = grid_of(a, size);
            let c = Crop::around(&[(a, grid)], size);
            assert!([c.x, c.y, c.w, c.h].iter().all(|v| v.is_multiple_of(2)), "{c:?}");
            assert!(c.x + c.w <= size.0 as usize && c.y + c.h <= size.1 as usize && c.w >= 16 && c.h >= 16, "{c:?} in {size:?}");
            assert!(c.x as f32 <= a.x * size.0 as f32 && (c.x + c.w) as f32 + 1.0 >= (a.x + a.w) * size.0 as f32, "{c:?}");
            let grey: Vec<u8> = (0..c.w * c.h).flat_map(|i| [(i % c.w * 255 / c.w) as u8; 3]).collect();
            let small = c.cut(&grey, size, a, grid);
            assert_eq!(small.len(), grid.bytes());
            let line: Vec<u8> = small[..grid.size().0 * 3].iter().step_by(3).copied().collect();
            assert!(line.is_sorted(), "from left to right: {line:?}");
        }
    }
    assert_eq!(grid_of(FACE, (640, 360)), Grid { cols: 12, rows: 12 }, "a square box");
    let wide = grid_of(Area { x: 0.4, y: 0.1, w: 0.2, h: 0.05 }, (1920, 1080));
    assert!(wide.cols > 3 * wide.rows, "{wide:?}");
}

#[test]
fn something_shown_once_is_found_again() {
    let dir = tempfile::tempdir().unwrap();
    let films =
        vec![film(dir.path(), 1, 12, &[(2.5, 5.2)]), film(dir.path(), 2, 14, &[(3.6, 6.3), (9.7, 12.2)]), film(dir.path(), 3, 10, &[])];
    assert!(fits_with(&films[1], &films[0]));
    let picture = still(&films[0], 4.0, FACE, 120).unwrap();
    assert_eq!((picture.w, picture.h), (120, 120));

    let p = read(films.clone(), 4.0, FACE).unwrap();
    assert_eq!(p.shots.len(), 36, "one a second");
    let first = p.learn(None);
    assert_eq!(times(&p, &first.places, 0), [3.0, 4.0, 5.0]);
    assert_eq!(times(&p, &first.places, 1), [4.0, 5.0, 6.0, 10.0, 11.0, 12.0]);
    assert_eq!(times(&p, &first.places, 2), [0.0; 0]);
    let told: Vec<_> = first.places.iter().map(|place| (place.shots.clone(), place.sure > 0.0)).collect();
    let sure = p.learn(Some((&first, &told)));
    assert_eq!(times(&p, &sure.places, 1), [4.0, 5.0, 6.0, 10.0, 11.0, 12.0]);

    let sign = p.sign(&sure, "Face".into(), "Some game".into(), Act::Clip);
    assert!(image::load_from_memory(&sign.face).is_ok());
    sign.store(dir.path()).unwrap();
    assert_eq!(load(dir.path()), std::slice::from_ref(&sign));

    let mut stricter = sign.clone();
    let lure = sign.yes[0].clone();
    let grid = sign.grid();
    let empty = sign.no[0].clone();
    assert!(sign.judge.sees(&Map::of(grid, &lure)) > 0.0 && sign.judge.sees(&Map::of(grid, &empty)) < 0.0);
    let half: Small = lure.iter().zip(&empty).map(|(a, b)| a.midpoint(*b)).collect();
    assert!(stricter.was_wrong(&[half.clone(), vec![1, 2, 3]]), "it learns from a mistake");
    assert!(stricter.judge.sees(&Map::of(grid, &half)) <= 0.0);
    assert!(stricter.judge.sees(&Map::of(grid, &lure)) > 0.0, "and still knows the real one");
    assert_eq!(stricter.no.len(), sign.no.len() + 1);
    stricter.was_wrong(&vec![half; MOST_NO - 1]);
    assert_eq!(stricter.no.len(), MOST_NO);
    let mut same = sign.clone();
    assert!(!same.was_wrong(std::slice::from_ref(&lure)), "the real picture can't be told apart from itself");
    assert_eq!(same, sign, "so a wrong click changes nothing");

    sign.forget(dir.path());
    assert!(load(dir.path()).is_empty());
}

#[test]
fn things_that_never_change_are_turned_down() {
    let dir = tempfile::tempdir().unwrap();
    let always = film(dir.path(), 4, 9, &[(0.0, 9.0)]);
    assert!(read(vec![always.clone()], 4.0, FACE).err().unwrap().contains("all the time"));
    assert!(read(vec![Film { path: dir.path().join("gone.mp4"), probe: always.probe }], 4.0, FACE).is_err());
}
