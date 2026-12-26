use super::angles::{Angle, AngleLook, Angles, Layout, window};
use super::montage::{Join, Montage, MontageLook, Piece, Song};
use super::reel::{Pick, Take, evening, reel};
use super::*;
use crate::config::Corner;
use crate::export::Job;
use crate::hold::Hold;
use crate::media::{frame_at, probe};
use std::path::Path;
use std::time::Duration;

struct Bench(PathBuf);

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Bench {
    fn new(name: &str) -> Bench {
        let dir = std::env::temp_dir().join(format!("mimiclip-mix-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Bench(dir)
    }

    fn film(&self, name: &str, picture: &str, tones: &[u32], secs: f64) -> Film {
        let path = self.0.join(name);
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", picture]);
        for hz in tones {
            cmd.args(["-f", "lavfi", "-i", &format!("sine=frequency={hz}:sample_rate=48000")]);
        }
        cmd.args(["-map", "0:v"]);
        for i in 0..tones.len() {
            cmd.args(["-map", &format!("{}:a", i + 1), &format!("-metadata:s:a:{i}"), &format!("title=Tone {i}")]);
        }
        cmd.args(["-t", &secs.to_string(), "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"]);
        assert!(cmd.arg(&path).status().unwrap().success());
        Film { probe: probe(&path).unwrap(), path }
    }

    fn quality(&self, size: (u32, u32), films: &[&Film]) -> Quality {
        let software: Vec<Encoder> = encoders::detect().into_iter().filter(|e| e.name == "libx264").collect();
        Quality::new(size, films, &software, "auto", Codec::H264, 160)
    }
}

fn wait(job: &Job) -> Film {
    loop {
        if let Some(r) = job.status.hold().done.clone() {
            let (path, _) = r.unwrap();
            return Film { probe: probe(&path).unwrap(), path };
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn colour(f: &Film, t: f64, x: f32, y: f32) -> &'static str {
    let frame = frame_at(&f.path, t, f.probe.width, &f.probe).unwrap();
    let at = ((y * frame.h as f32) as usize * frame.w + (x * frame.w as f32) as usize) * 4;
    match [frame.data()[at], frame.data()[at + 1], frame.data()[at + 2]] {
        [r, g, b] if r > 200 && g > 200 && b > 200 => "white",
        [r, g, b] if r < 40 && g < 40 && b < 40 => "black",
        [r, g, _] if r > 180 && g > 180 => "yellow",
        [r, g, b] if r > 180 && g < 90 && b < 90 => "red",
        [r, g, b] if g > 90 && r < 90 && b < 90 => "green",
        [r, g, b] if b > 180 && r < 90 && g < 90 => "blue",
        _ => "something else",
    }
}

fn tone(f: &Film, track: usize, from: f64, hz: f32) -> bool {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-ss", &from.to_string(), "-t", "0.2", "-i"])
        .arg(&f.path)
        .args(["-map", &format!("0:a:{track}"), "-ac", "1", "-ar", "8000", "-f", "f32le", "-"])
        .output()
        .unwrap();
    let sound: Vec<f32> = out.stdout.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    let (mut re, mut im) = (0.0, 0.0);
    for (i, s) in sound.iter().enumerate() {
        let turn = std::f32::consts::TAU * hz * i as f32 / 8000.0;
        (re, im) = (re + s * turn.cos(), im + s * turn.sin());
    }
    (re * re + im * im).sqrt() / sound.len().max(1) as f32 > 0.01
}

#[test]
fn every_angle_shows_the_same_moment() {
    let b = Bench::new("angles");
    let me = b.film("me.mp4", "color=red:s=1280x720:r=30", &[440, 660], 6.0);
    let friend = b.film("friend.mp4", "color=green:s=640x480:r=60,drawbox=c=yellow:t=fill:enable='gte(t,3)'", &[1000], 5.0);
    let q = b.quality((1280, 720), &[&me, &friend]);
    let angle = |film: &Film, name: &str, ahead, volume| Angle { film: film.clone(), name: name.into(), ahead, volume };
    let mut a = Angles {
        all: vec![angle(&me, "Me", 0.0, 1.0), angle(&friend, "Ana", 1.0, 0.0)],
        look: AngleLook::default(),
        main: 0,
        cuts: vec![],
    };
    let made = |a: &Angles, name: &str| {
        let q = Quality { size: a.size(), ..q.clone() };
        wait(&angles::start(a.clone(), q, b.0.join(name), eframe::egui::Context::default()))
    };

    let side = made(&a, "side.mp4");
    assert_eq!((side.probe.width, side.probe.height, side.probe.audio_streams), (1280, 720, 2));
    assert!(side.probe.names_are(&["Tone 0", "Tone 1"]) && side.probe.fps.round() == 60.0, "{:?}", side.probe);
    assert!((side.secs() - 6.0).abs() < 0.1, "{}", side.secs());
    for (t, friends) in [(1.0, "green"), (1.9, "green"), (2.1, "yellow"), (5.5, "yellow")] {
        assert_eq!((colour(&side, t, 0.25, 0.4), colour(&side, t, 0.75, 0.4)), ("red", friends), "at {t}");
    }
    assert_eq!(colour(&side, 1.0, 0.499, 0.4), "black", "a thin line keeps them apart");
    assert_ne!(colour(&side, 1.0, 0.025, 0.955), "red", "the name is written there");
    assert!(tone(&side, 0, 1.0, 440.0) && tone(&side, 1, 1.0, 660.0) && !tone(&side, 0, 1.0, 1000.0));

    a.look.fills = false;
    a.look.names = false;
    a.all[1].volume = 0.5;
    a.all[1].ahead = -1.0;
    let whole = made(&a, "whole.mp4");
    assert_eq!((colour(&whole, 2.0, 0.25, 0.1), colour(&whole, 2.0, 0.25, 0.4), colour(&whole, 2.0, 0.75, 0.4)), ("black", "red", "green"));
    assert!(whole.probe.audio_streams == 3 && whole.probe.names_are(&["Tone 0", "Tone 1", "Ana"]), "{:?}", whole.probe);
    assert!(!tone(&whole, 2, 0.5, 1000.0) && tone(&whole, 2, 1.5, 1000.0), "it started a second later");

    a.look = AngleLook { layout: Layout::Big, corner: Corner::BottomLeft, ..AngleLook::default() };
    (a.main, a.all[1].ahead) = (1, 1.0);
    let big = made(&a, "big.mp4");
    let small = a.places()[1];
    assert_eq!((small.0, colour(&big, 1.0, small.1.center().x, small.1.top() + 0.03)), (0, "red"));
    assert_eq!((colour(&big, 1.0, 0.7, 0.3), colour(&big, 1.0, small.1.left() - 0.0003, small.1.center().y)), ("green", "white"));

    a.look = AngleLook { layout: Layout::Switch, follow: true, shape: Shape::Tall, ..AngleLook::default() };
    a.all[1].volume = 1.0;
    a.show_from(1.5, 1);
    a.show_from(5.5, 0);
    assert_eq!(a.turns(), [(0.0, 1.5, 0), (1.5, 4.0, 1), (4.0, 6.0, 0)], "Ana's clip ends at 4 s");
    let switched = made(&a, "switched.mp4");
    assert_eq!((switched.probe.width, switched.probe.height, switched.probe.audio_streams), (1080, 1920, 1));
    for (t, seen) in [(1.0, "red"), (1.7, "green"), (2.2, "yellow"), (4.5, "red")] {
        assert_eq!(colour(&switched, t, 0.5, 0.5), seen, "at {t}");
        assert_eq!((tone(&switched, 0, t, 440.0), tone(&switched, 0, t, 1000.0)), (seen == "red", seen != "red"), "at {t}");
    }
    assert!(std::fs::read_dir(crate::config::cache_dir()).into_iter().flatten().flatten().all(|f| {
        let name = f.file_name().to_string_lossy().into_owned();
        !(name.starts_with("name-") && name.contains(&std::process::id().to_string()))
    }));
}

#[test]
fn angles_find_their_place() {
    assert_eq!(window(1.0, 5.0, 2.0, 3.0), angles::Window { skip: 3.0, wait: 0.0, take: 3.0, over: false });
    let late = window(-4.0, 5.0, 1.0, 5.0);
    assert_eq!((late.skip, late.wait, late.take, late.over), (0.0, 3.0, 2.0, false));
    assert!(window(-9.0, 5.0, 0.0, 6.0).over && window(9.0, 5.0, 0.0, 6.0).over);

    let film = Film { path: PathBuf::new(), probe: Probe { duration: 30.0, width: 2560, height: 1440, fps: 60.0, ..Probe::default() } };
    let angle = Angle { film: film.clone(), name: String::new(), ahead: 0.0, volume: 1.0 };
    let mut a = Angles { all: vec![angle; 4], look: AngleLook::default(), main: 2, cuts: vec![] };
    for layout in [Layout::Side, Layout::Big] {
        for shape in [Shape::Wide, Shape::Tall] {
            for n in 2..=4 {
                a.look = AngleLook { layout, shape, ..AngleLook::default() };
                let some = Angles { all: a.all[..n].to_vec(), main: n - 1, ..a.clone() };
                let places = some.places();
                assert_eq!((places.len(), places[0].0), (n, n - 1), "the main one comes first");
                let area: f32 = places.iter().map(|p| p.1.area()).sum();
                let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)).expand(0.001);
                assert!(places.iter().all(|p| whole.contains_rect(p.1)), "{layout:?} {shape:?} {n}: {places:?}");
                assert!(layout == Layout::Big || (area - 1.0).abs() < 0.001, "nothing stays empty");
            }
        }
    }

    a.look.layout = Layout::Switch;
    a.main = 0;
    a.show_from(10.0, 1);
    a.show_from(20.0, 2);
    a.show_from(10.1, 3);
    assert_eq!(a.turns(), [(0.0, 10.0, 0), (10.0, 20.0, 3), (20.0, 30.0, 2)]);
    a.move_cut(1, 25.0);
    assert_eq!(a.turns()[0].1, 19.7, "a cut can't pass the next one");
    a.show_from(19.8, 2);
    assert_eq!(a.turns(), [(0.0, 19.7, 0), (19.7, 30.0, 2)], "the same angle twice is one turn");
    a.main = 2;
    a.drop_angle(1);
    assert_eq!((a.turns(), a.main), (vec![(0.0, 19.7, 0), (19.7, 30.0, 1)], 1));
    a.look.follow = true;
    assert_eq!((a.gains(5.0), a.gains(25.0)), (vec![1.0, 0.0, 0.0], vec![0.0, 1.0, 0.0]));

    (a.all[1].ahead, a.all[2].ahead) = (10.0, -12.0);
    a.take_turns(5.0);
    let by_itself = [(0.0, 5.0, 0), (5.0, 10.0, 1), (10.0, 15.0, 0), (15.0, 20.0, 1), (20.0, 25.0, 2), (25.0, 30.0, 0)];
    assert_eq!(a.turns(), by_itself, "only angles that have a picture there");
    a.put_first(2);
    assert_eq!((a.all[0].ahead, a.all[1].ahead, a.all[2].ahead, a.main), (0.0, 22.0, 12.0, 1));
    assert_eq!(
        a.turns(),
        [(0.0, 3.0, 2), (3.0, 8.0, 1), (8.0, 13.0, 0), (13.0, 18.0, 2), (18.0, 30.0, 0)],
        "the same switches, 12 s earlier"
    );

    let (at, uv) = shown_part(Rect::from_min_max(Pos2::ZERO, Pos2::new(80.0, 90.0)), Vec2::new(160.0, 90.0), true);
    assert_eq!((at.width(), uv.width(), uv.height()), (80.0, 0.5, 1.0));
    let (at, uv) = shown_part(Rect::from_min_max(Pos2::ZERO, Pos2::new(80.0, 90.0)), Vec2::new(160.0, 90.0), false);
    assert_eq!((at.height(), uv.width()), (45.0, 1.0));
}

#[test]
fn a_montage_plays_clips_in_order_with_a_song() {
    let b = Bench::new("montage's");
    let first = b.film("first.mp4", "color=red:s=1280x720:r=30", &[440, 660], 4.0);
    let second = b.film("second.mkv", "color=green:s=640x480:r=60,drawbox=c=yellow:t=fill:enable='gte(t,3)'", &[1000], 5.0);
    let third = b.film("third.mp4", "color=blue:s=608x1080:r=24", &[], 3.0);
    let song = b.0.join("song.wav");
    let tune = ["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=2000:duration=2:sample_rate=44100"];
    assert!(Command::new("ffmpeg").args(tune).arg(&song).status().unwrap().success());
    let secs = montage::sound_secs(&song).unwrap();
    assert!((secs - 2.0).abs() < 0.05 && montage::sound_secs(&third.path).is_none(), "a video without sound isn't a song");
    let piece = |film: &Film, from, to| Piece { film: film.clone(), name: "clip".into(), from, to, volume: 1.0 };
    let mut m = Montage {
        pieces: vec![piece(&first, 1.0, 2.0), piece(&second, 2.5, 4.0), piece(&third, 0.0, 2.0)],
        song: Some(Song { path: song.clone(), secs, from: 0.5 }),
        look: MontageLook::default(),
    };
    assert_eq!((m.secs(), m.size(), m.at(1.25), m.at(4.6)), (4.5, (1280, 720), Some((1, 2.75)), None));
    let q = b.quality(m.size(), &[&first, &second, &third]);
    let made = |m: &Montage, name: &str| {
        let q = Quality { size: m.size(), ..q.clone() };
        wait(&montage::start(m.clone(), q, b.0.join(name), eframe::egui::Context::default()))
    };
    let done = made(&m, "done.mp4");
    assert_eq!((done.probe.width, done.probe.height, done.probe.fps.round(), done.probe.audio_streams), (1280, 720, 60.0, 1));
    assert!((done.secs() - 4.5).abs() < 0.06, "{}", done.secs());
    for (t, seen) in
        [(0.0, "red"), (0.97, "red"), (1.02, "green"), (1.47, "green"), (1.55, "yellow"), (2.47, "yellow"), (2.55, "blue"), (4.4, "blue")]
    {
        assert_eq!(colour(&done, t, 0.5, 0.5), seen, "at {t}");
    }
    assert!(tone(&done, 0, 0.5, 440.0) && tone(&done, 0, 0.5, 660.0) && !tone(&done, 0, 0.5, 1000.0), "both tracks of the first");
    assert!(tone(&done, 0, 1.7, 1000.0) && !tone(&done, 0, 1.7, 440.0));
    assert!(tone(&done, 0, 0.2, 2000.0) && tone(&done, 0, 2.6, 2000.0), "the song starts again when it's over");

    assert_eq!(m.dark(0.99), 0.0, "straight cuts don't get dark");
    m.look = MontageLook { join: Join::Fade, shape: Shape::Tall, fills: false, song_volume: 0.0, clips_volume: 0.0 };
    let dark = [0.05, 0.99, 1.4, 4.49].map(|t| (m.dark(t) * 10.0).round());
    assert_eq!(dark, [0.0, 10.0, 0.0, 10.0], "the preview gets dark where the video does");
    let faded = made(&m, "faded.mp4");
    assert_eq!((faded.probe.width, faded.probe.height), (1080, 1920));
    assert_eq!((colour(&faded, 0.05, 0.5, 0.5), colour(&faded, 0.99, 0.5, 0.5), colour(&faded, 1.4, 0.5, 0.5)), ("red", "black", "green"));
    assert_eq!((colour(&faded, 0.05, 0.5, 0.1), colour(&faded, 4.48, 0.5, 0.5)), ("black", "black"));
    assert!(![440.0, 660.0, 1000.0, 2000.0].iter().any(|hz| tone(&faded, 0, 0.5, *hz) || tone(&faded, 0, 1.7, *hz)));

    m.pieces[1].film.path = b.0.join("gone.mp4");
    let job = montage::start(m.clone(), q.clone(), b.0.join("gone-out.mp4"), eframe::egui::Context::default());
    while job.status.hold().done.is_none() {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(job.status.hold().done.clone().unwrap().unwrap_err().contains("isn't there any more"));
    let left =
        |dir: &Path| std::fs::read_dir(dir).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
    assert!(!left(&b.0).iter().any(|n| n.contains("partial")), "{:?}", left(&b.0));
    let ours = format!("montage-{}-", std::process::id());
    assert!(!left(&crate::config::cache_dir()).iter().any(|n| n.starts_with(&ours)), "the parts are cleaned up");

    let mut p = piece(&first, 0.0, 4.0);
    p.keep_around(3.5, 2.0);
    assert_eq!((p.from, p.to), (2.0, 4.0));
    p.trim(3.9, 1.0);
    assert_eq!((p.from, p.to), (3.5, 4.0), "never shorter than half a second");

    let mut peaks = vec![0.01; 800];
    peaks[500..560].fill(0.7);
    peaks[100..104].fill(1.0);
    let at = montage::loudest(&peaks, 40.0).unwrap();
    assert!((at - 26.5).abs() < 0.6, "a loud stretch counts more than one bang: {at}");
    assert_eq!((montage::loudest(&[0.0; 800], 40.0), montage::loudest(&[], 40.0)), (None, None));
}

fn seen(f: &crate::media::RgbaFrame, at: Pos2) -> &'static str {
    let i = ((at.y * f.h as f32) as usize * f.w + (at.x * f.w as f32) as usize) * 4;
    match [f.data()[i], f.data()[i + 1], f.data()[i + 2]] {
        [r, g, _] if r > 180 && g > 180 => "yellow",
        [r, g, _] if r > 180 && g < 90 => "red",
        [r, g, _] if g > 90 && r < 90 => "green",
        [r, g, b] if r < 40 && g < 40 && b < 40 => "black",
        _ => "something else",
    }
}

#[test]
fn all_angles_play_at_once_in_the_preview() {
    let b = Bench::new("preview");
    let me = b.film("me.mp4", "color=red:s=1280x720:r=30", &[440, 660], 4.0);
    let friend = b.film("friend.mp4", "color=green:s=640x480:r=60,drawbox=c=yellow:t=fill:enable='gte(t,3)'", &[1000], 5.0);
    let angle = |film: &Film, ahead, volume| Angle { film: film.clone(), name: String::new(), ahead, volume };
    let mut a = Angles { all: vec![angle(&me, 0.0, 1.0), angle(&friend, 1.0, 0.0)], look: AngleLook::default(), main: 0, cuts: vec![] };
    let sheet = preview::Sheet::of(&a);
    assert_eq!((sheet.size(), sheet.tile), ((1920, 540), (960, 540)));
    let (mine, theirs) = (sheet.picture(&me, 0), sheet.picture(&friend, 1));
    assert_eq!((mine.right(), theirs.width()), (0.5, 0.375), "a 4:3 picture is narrower");
    let still = sheet.still(&a, 1.0)().unwrap();
    assert_eq!((seen(&still, mine.center()), seen(&still, theirs.center()), seen(&still, Pos2::new(0.51, 0.5))), ("red", "green", "black"));
    assert_eq!(seen(&sheet.still(&a, 3.0)().unwrap(), theirs.center()), "yellow");

    let wav = b.0.join("heard.wav");
    crate::media::write_sound_to(Some(wav.clone()));
    let p = preview::Cue::of(&a, 1.5).start(&Default::default());
    let (mut shown, began) = (vec![], std::time::Instant::now());
    while !p.is_finished() && began.elapsed().as_secs() < 12 {
        if let Some((t, f)) = p.take_frame() {
            assert_eq!((f.w, f.h, seen(&f, mine.center())), (1920, 540, "red"));
            shown.push((t, seen(&f, theirs.center())));
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    assert!(p.is_finished() && shown.len() > 40, "{} pictures", shown.len());
    let turned = shown.iter().find(|s| s.1 == "yellow").unwrap().0;
    assert!((turned - 2.0).abs() < 0.04, "their clip changes at 3 s, 1 s ahead of mine: {turned}");
    assert!(shown.last().unwrap().0 > 3.9);
    drop(p);
    std::thread::sleep(Duration::from_millis(300));
    let heard = Film { path: wav, probe: Probe::default() };
    assert!(tone(&heard, 0, 0.5, 440.0) && tone(&heard, 0, 0.5, 660.0) && !tone(&heard, 0, 0.5, 1000.0));

    a.all = vec![a.all[0].clone(); 3];
    let sheet = preview::Sheet::of(&a);
    assert_eq!((sheet.size(), sheet.picture(&me, 2).min), ((1440, 808), Pos2::new(0.0, 0.5)));
    crate::media::write_sound_to(None);
}

const T: f64 = 1_800_000_000.0;

fn take(name: &str, from: f64, to: f64, marks: &[f64]) -> Take {
    Take { path: name.into(), from: T + from, to: T + to, marks: marks.iter().map(|m| T + m).collect(), ..Default::default() }
}

fn shown(picks: &[Pick]) -> Vec<(String, f64, f64)> {
    let near = |t: f64| (t * 1000.0).round() / 1000.0;
    picks.iter().map(|p| (p.path.to_string_lossy().into_owned(), near(p.from), near(p.to))).collect()
}

fn part(name: &str, from: f64, to: f64) -> (String, f64, f64) {
    (name.into(), from, to)
}

#[test]
fn an_evening_ends_where_the_long_break_was() {
    let h = 3600.0;
    assert_eq!(evening(vec![]), None);
    assert_eq!(evening(vec![(20.0 * h, 20.1 * h), (0.0, h), (17.0 * h, 17.5 * h), (24.0 * h, 24.5 * h)]), Some((17.0 * h, 24.5 * h)));
    assert_eq!(evening(vec![(0.0, 9.0 * h), (12.0 * h, 12.5 * h)]), Some((0.0, 12.5 * h)), "a long recording ended just before");
}

#[test]
fn a_reel_takes_the_best_moments_in_order() {
    let mut loved = take("loved", 5000.0, 5060.0, &[]);
    loved.extra = 3.0;
    let takes = [
        take("late", 9000.0, 9060.0, &[9050.0]),
        take("ace", 1000.0, 1060.0, &[1030.0, 1034.0, 1041.0]),
        loved,
        take("plain", 3000.0, 3060.0, &[]),
    ];
    let all = reel(&takes, 10.0, f64::MAX, |_| false);
    assert_eq!(
        shown(&all.picks),
        [part("ace", 23.5, 44.5), part("plain", 50.0, 60.0), part("loved", 50.0, 60.0), part("late", 43.5, 53.5)]
    );
    assert_eq!(all.picks[0].mark, Some(41.0));
    assert!(all.rest.is_empty());
    let short = reel(&takes, 10.0, 45.0, |_| false);
    assert_eq!(shown(&short.picks), [part("ace", 23.5, 44.5), part("loved", 50.0, 60.0), part("late", 43.5, 53.5)]);
    assert_eq!(shown(&short.rest), [part("plain", 50.0, 60.0)], "it can still be added");
    let more = reel(&takes, 10.0, 45.0, |p| short.picks.contains(p));
    assert_eq!(shown(&more.picks), [part("plain", 50.0, 60.0)], "what's in the montage already doesn't take up room");
    assert_eq!(reel(&takes, 10.0, 1.0, |_| false).picks.len(), 1, "never an empty one");
}

#[test]
fn a_moment_is_only_shown_once() {
    let auto = take("auto", 100.0, 130.0, &[120.0]);
    let mut again = take("by hand", 80.0, 140.0, &[]);
    assert_eq!(shown(&reel(&[auto.clone(), again.clone()], 10.0, f64::MAX, |_| false).picks), [part("auto", 13.5, 23.5)], "both show it");
    again.extra = 3.0;
    assert_eq!(
        shown(&reel(&[auto.clone(), again.clone()], 10.0, f64::MAX, |_| false).picks),
        [part("by hand", 33.5, 43.5)],
        "it knows the marker"
    );
    again.from = T + 122.0;
    assert_eq!(reel(&[auto.clone(), again], 10.0, f64::MAX, |_| false).picks.len(), 2, "another moment right after");

    let mut whole = take("evening", 0.0, 7200.0, &[120.0, 3000.0, 3004.0]);
    whole.session = true;
    let made = reel(&[auto.clone(), whole.clone()], 10.0, f64::MAX, |_| false);
    assert_eq!(shown(&made.picks), [part("auto", 13.5, 23.5), part("evening", 2993.5, 3007.5)]);
    whole.marks.clear();
    assert!(reel(&[whole], 10.0, f64::MAX, |_| false).picks.is_empty(), "a recording without markers has nothing to show");

    let (first, next) = (take("first", 100.0, 124.0, &[120.0]), take("next", 121.0, 150.0, &[128.0]));
    let two = reel(&[first, next], 10.0, f64::MAX, |_| false);
    assert_eq!(shown(&two.picks), [part("first", 13.5, 23.5), part("next", 2.5, 10.5)], "the part they share comes once");
}

#[test]
fn a_moment_at_the_edge_still_gets_its_time() {
    let start = reel(&[take("a", 0.0, 60.0, &[1.0])], 10.0, f64::MAX, |_| false);
    assert_eq!(shown(&start.picks), [part("a", 0.0, 10.0)]);
    let end = reel(&[take("a", 0.0, 60.0, &[60.0])], 10.0, f64::MAX, |_| false);
    assert_eq!(shown(&end.picks), [part("a", 50.0, 60.0)]);
    let tiny = reel(&[take("a", 0.0, 4.0, &[3.0])], 10.0, f64::MAX, |_| false);
    assert_eq!(shown(&tiny.picks), [part("a", 0.0, 4.0)]);
    let many: Vec<f64> = (0..12).map(|i| 10.0 + f64::from(i) * 8.0).collect();
    let long = reel(&[take("a", 0.0, 120.0, &many)], 10.0, f64::MAX, |_| false);
    assert_eq!(shown(&long.picks), [part("a", 76.5, 101.5)], "the end of a long fight counts most");
}
