use super::*;
use crate::media::{analyze, frame_at, probe};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mimiclip-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn film(to: &Path, picture: &str, tones: &[u32], secs: f64) {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("{picture}:duration={secs}")]);
    for tone in tones {
        cmd.args(["-f", "lavfi", "-i", &format!("sine=frequency={tone}:duration={secs}")]);
    }
    cmd.args(["-map", "0:v"]);
    for i in 1..=tones.len() {
        cmd.args(["-map", &format!("{i}:a")]);
    }
    cmd.args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"]).arg(to);
    assert!(cmd.status().unwrap().success());
}

fn request(path: &Path, (start, end): (f64, f64), width: u32, src: &Probe) -> PlayRequest {
    let (path, src) = (path.to_path_buf(), src.clone());
    PlayRequest { path, start, end, speed: Speed::Normal, width, fps: src.fps, src, volumes: vec![], duck: None }
}

fn start(req: &PlayRequest) -> Player {
    Player::start(req, &egui::Context::default())
}

#[test]
fn volume_changes_reach_the_playing_sound() {
    let dir = folder("mix");
    let (src, wav) = (dir.join("m.mp4"), dir.join("out.wav"));
    film(&src, "testsrc2=size=320x180:rate=60", &[440, 880], 4.0);
    write_sound_to(Some(wav.clone()));
    let small = Probe { width: 320, height: 180, fps: 60.0, ..Default::default() };
    let p = start(&PlayRequest { volumes: vec![1.0, 0.0], ..request(&src, (0.0, 3.0), 320, &small) });
    let t0 = Instant::now();
    let (mut frames, mut last, mut longest) = (0, None, 0.0f64);
    while !p.is_finished() && t0.elapsed().as_secs() < 10 {
        if p.take_frame().is_some() {
            frames += 1;
            let now = Instant::now();
            longest = longest.max(last.replace(now).map_or(0.0, |l: Instant| (now - l).as_secs_f64()));
        }
        if p.wall_time_of(0.0).is_some_and(|t| t.elapsed().as_secs_f64() > 1.0) {
            p.set_volumes(&[0.1, 0.0]);
        }
        thread::sleep(Duration::from_millis(5));
    }
    drop(p);
    thread::sleep(Duration::from_millis(300));
    assert!(frames > 90 && longest < 0.7, "video kept playing: {frames} frames, longest wait {longest:.2} s");
    let peak = |from: f64| -> f64 {
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-ss", &from.to_string(), "-t", "0.3", "-i"])
            .arg(&wav)
            .args(["-af", "volumedetect", "-f", "null", "-"])
            .output()
            .unwrap();
        let e = String::from_utf8_lossy(&out.stderr);
        e.split("max_volume: ").nth(1).and_then(|r| r.split(' ').next()).and_then(|v| v.parse().ok()).unwrap()
    };
    let (before, after) = (peak(0.4), peak(2.0));
    println!("peak before {before} dB, after {after} dB");
    assert!(before - after > 15.0, "volume change didn't apply: {before} -> {after}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn player_streams_frames_in_real_time() {
    let dir = folder("player");
    let src = dir.join("p.mp4");
    film(&src, "testsrc2=size=1280x720:rate=60", &[440], 4.0);
    let pr = probe(&src).unwrap();
    write_sound_to(Some(dir.join("a.wav")));
    let p = start(&PlayRequest { volumes: vec![0.0], ..request(&src, (1.0, 2.5), 640, &pr) });
    let t0 = Instant::now();
    let mut first = None;
    let mut frames = 0;
    let mut last = 0.0;
    while !p.is_finished() && t0.elapsed().as_secs() < 6 {
        if let Some((pts, f)) = p.take_frame() {
            first.get_or_insert_with(Instant::now);
            assert_eq!((f.w, f.h), (640, 360));
            assert!(pts >= last);
            last = pts;
            frames += 1;
        }
        thread::sleep(Duration::from_millis(5));
    }
    #[cfg(windows)]
    let first = first.and_then(|_| p.wall_time_of(1.0));
    let first = first.expect("nothing was shown");
    let startup = first.duration_since(t0).as_secs_f64();
    println!("first frame after {startup:.2}s");
    assert!(startup < 3.0, "decoder startup took {startup}s");
    let wall = first.elapsed().as_secs_f64();
    println!("{frames} frames shown, last pts {last:.2}, wall {wall:.2}s");
    assert!(p.is_finished());
    assert!(last > 2.3 && last < 2.55, "pts {last}");
    assert!(wall > 1.4 && wall < 1.75, "should play in real time, took {wall}");
    let still = frame_at(&src, 3.0, 320, &pr).unwrap();
    assert_eq!((still.w, still.h), (320, 180));
    drop(p);

    let slow = start(&PlayRequest { speed: Speed::Quarter, ..request(&src, (1.0, 1.25), 480, &pr) });
    let began = Instant::now();
    let mut last = 0.;
    while !slow.is_finished() && began.elapsed().as_secs() < 4 {
        if let Some((pts, _)) = slow.take_frame() {
            last = pts;
        }
        thread::sleep(Duration::from_millis(4));
    }
    assert!(slow.is_finished() && (1.22..1.25).contains(&last), "last pts {last}");
    let elapsed = slow.wall_time_of(1.25).unwrap() - slow.wall_time_of(1.).unwrap();
    assert!((elapsed.as_secs_f64() - 1.).abs() < 0.001);
    assert!(slow.audio.output().is_none() && slow.mixer.hold().stdin.is_none(), "no tracks, no sound");

    let fast = start(&PlayRequest { speed: Speed::Four, ..request(&src, (0.5, 3.5), 480, &pr) });
    let (began, mut seen) = (Instant::now(), vec![]);
    while !fast.is_finished() && began.elapsed().as_secs() < 4 {
        seen.extend(fast.take_frame().map(|(pts, _)| pts));
        thread::sleep(Duration::from_millis(4));
    }
    let (steps, last) = (seen.len(), seen.last().copied().unwrap_or_default());
    assert!(fast.is_finished() && (3.3..3.5).contains(&last) && steps as f64 <= 0.75 * pr.fps + 2.0, "{steps} pictures up to {last}");
    let elapsed = fast.wall_time_of(3.5).unwrap() - fast.wall_time_of(0.5).unwrap();
    assert!((elapsed.as_secs_f64() - 0.75).abs() < 0.001);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_ready_player_waits_and_then_plays_at_once() {
    let dir = folder("ready");
    let src = dir.join("clip.mp4");
    film(&src, "testsrc2=size=1280x720:rate=60", &[440], 9.0);
    let pr = probe(&src).unwrap();
    write_sound_to(Some(dir.join("a.wav")));
    let p = start(&PlayRequest { volumes: vec![0.0], ..request(&src, (1.0, 8.0), 640, &pr) });
    let began = Instant::now();
    while p.first().is_none() && began.elapsed().as_secs() < 5 {
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(p.first().map(|f| f.0), Some(1.0));
    thread::sleep(Duration::from_secs(4));
    assert!(!p.is_finished() && p.reeled.frames.hold().len() <= HELD, "it only holds a few pictures while it waits");

    let (asked, mut last, mut longest, mut shown) = (Instant::now(), None::<Instant>, Duration::ZERO, vec![]);
    while !p.is_finished() && asked.elapsed().as_secs() < 12 {
        if let Some((at, _)) = p.take_frame() {
            let now = Instant::now();
            longest = longest.max(last.replace(now).map_or(Duration::ZERO, |l| now - l));
            shown.push((at, now - asked));
        }
        thread::sleep(Duration::from_millis(2));
    }
    let (first, end) = (shown[0].1.as_secs_f64(), shown.last().unwrap());
    println!("{} pictures, the first after {first:.3} s, longest wait {longest:?}, the end after {:?}", shown.len(), end.1);
    assert!(shown[0].0 < 1.02 && first < 0.25, "it starts at once");
    assert!(longest < Duration::from_millis(150), "it runs on without a break: {longest:?}");
    assert!(end.0 > 7.95 && (6.9..7.5).contains(&end.1.as_secs_f64()), "it plays at its own speed: {end:?}");
    drop(p);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn redraws_follow_the_clip() {
    let dir = folder("redraws");
    let src = dir.join("clip.mp4");
    film(&src, "testsrc2=size=640x360:rate=30", &[], 3.0);
    let player = start(&request(&src, (0.0, 3.0), 640, &probe(&src).unwrap()));
    let refresh = Duration::from_secs_f64(1.0 / 165.0);
    let (mut shown, mut draws, mut refreshes, mut wake) = (0, 0, 0, Instant::now());
    let mut tick = Instant::now();
    while !player.is_finished() {
        tick += refresh;
        if shown > 0 {
            refreshes += 1;
        }
        let woken = shown == 0 && player.first().is_some();
        if woken || Instant::now() >= wake {
            let picture = player.take_frame().is_some();
            shown += u32::from(picture);
            draws += u32::from(shown > 0);
            wake = Instant::now() + player.next_change();
        }
        thread::sleep(tick.saturating_duration_since(Instant::now()));
    }
    println!("{shown} pictures shown with {draws} redraws in {refreshes} screen refreshes");
    assert!(shown >= 80, "{shown} of 90 pictures shown");
    assert!(draws * 2 < refreshes, "{draws} redraws in {refreshes} refreshes");
    let _ = std::fs::remove_dir_all(dir);
}

fn from_outside() -> Option<(PathBuf, Probe, Vec<f32>)> {
    let src = PathBuf::from(std::env::var("MIMICLIP_PACE_FILE").ok()?);
    let (pr, heard) = (probe(&src)?, std::env::var("MIMICLIP_PACE_AUDIO").is_ok());
    let volumes = (0..pr.audio_streams).map(|i| if heard && i == 0 { 0.0011 } else { 0.0 }).collect();
    Some((src, pr, volumes))
}

#[test]
#[ignore]
fn seamless_cut() {
    let Some((src, pr, volumes)) = from_outside() else { return };
    let play = |a: f64, b: f64| start(&PlayRequest { volumes: volumes.clone(), ..request(&src, (a, b), 1280, &pr) });
    let mut cur = play(10.0, 12.0);
    let mut next: Option<Player> = None;
    let mut joined = false;
    let tick = Duration::from_secs_f64(1.0 / 60.0);
    let mut t = Instant::now();
    let (mut shown, mut empty, mut last) = (0, 0, None::<f64>);
    let mut around_cut = vec![];
    loop {
        t += tick;
        if !joined
            && next.is_none()
            && let Some(at) = cur.wall_time_of(12.0)
            && at.saturating_duration_since(Instant::now()) < Duration::from_millis(CUT_PREROLL_MS)
        {
            let n = play(15.0, 17.0);
            n.schedule(at);
            next = Some(n);
        }
        if cur.is_finished() {
            match next.take() {
                Some(n) => {
                    cur = n;
                    joined = true;
                }
                None => break,
            }
        }
        match cur.take_frame() {
            Some((pts, _)) => {
                if last.is_some_and(|l| (11.8..15.2).contains(&l)) || (14.9..15.2).contains(&pts) {
                    around_cut.push(format!("{pts:.3}"));
                }
                last = Some(pts);
                shown += 1;
            }
            None if last.is_some() => {
                empty += 1;
                if last.is_some_and(|l| l > 11.9 && l < 15.1) {
                    around_cut.push("·".into());
                }
            }
            None => {}
        }
        thread::sleep(t.saturating_duration_since(Instant::now()));
    }
    println!("shown {shown}, ticks with no new frame {empty}; around the cut: {}", around_cut.join(" "));
}

#[test]
#[ignore]
fn preview_pacing() {
    let Some((src, pr, volumes)) = from_outside() else { return };
    println!("fps {:.3}", pr.fps);
    if std::env::var("MIMICLIP_ANALYZE").is_ok() {
        let t = Instant::now();
        let a = analyze(&src, &pr);
        let loud: Vec<String> = a.peaks.iter().map(|p| format!("{:.2}", p.iter().copied().fold(0.0, f32::max))).collect();
        println!("analyze took {:.2}s; drops {:?}; track peaks {loud:?}", t.elapsed().as_secs_f64(), a.drops);
        return;
    }
    let from = std::env::var("MIMICLIP_PACE_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(10.0);
    let p = start(&PlayRequest { volumes, ..request(&src, (from, 18.0), 1280, &pr) });
    let tick = Duration::from_secs_f64(1.0 / 60.0);
    let begun = Instant::now();
    let mut next = Instant::now();
    let (mut shown, mut empty, mut skips, mut last) = (0, 0, 0, None::<f64>);
    while !p.is_finished() {
        next += tick;
        if let Some((pts, _)) = p.take_frame() {
            match last {
                Some(l) => skips += u32::from(pts - l > 1.5 / pr.fps),
                None => println!("first frame shown {:.0} ms after start", begun.elapsed().as_secs_f64() * 1000.0),
            }
            last = Some(pts);
            shown += 1;
        } else if last.is_some() {
            empty += 1;
        }
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    println!("shown {shown}, ticks with no new frame {empty}, skipped frames {skips}");
}
