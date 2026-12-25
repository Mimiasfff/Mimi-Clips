use super::*;
use crate::desktop::Monitor;
use crate::hold::Hold;
use std::io::Write;
use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

const SIZE: (i32, i32) = (480, 270);
const LENGTH: f64 = 15.5;

static WINDOW: Mutex<Option<usize>> = Mutex::new(None);

fn window() -> Option<usize> {
    *WINDOW.hold()
}

pub fn screen() -> Option<Monitor> {
    let (width, height) = (SIZE.0 as u32, SIZE.1 as u32);
    window().map(|handle| Monitor { name: "Stage".into(), handle, x: 0, y: 0, width, height, refresh: 60 })
}

pub fn target(m: &Monitor) -> (String, String) {
    match window() {
        Some(w) => (format!("hwnd={w}"), format!("hwnd={w}")),
        None => (format!("hmonitor={}", m.handle), "desktop".into()),
    }
}

fn lit(at: f64) -> bool {
    at.rem_euclid(2.0) < 0.3
}

pub fn capture(
    mut pipe: impl Write,
    tracks: &[AudioTrack],
    began: Instant,
    log: impl Fn(String),
    notice: impl Fn(String, String),
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if window().is_none() {
        return crate::audio::capture(pipe, tracks, began, log, notice);
    }
    let start = crate::webcam::now() - began.elapsed().as_secs_f64();
    thread::sleep(Duration::from_millis(300));
    for block in 0u32.. {
        let at = Duration::from_millis(10) * block;
        let mut bytes = vec![];
        for i in 0..480 {
            let v: f32 = if lit(start + at.as_secs_f64() + f64::from(i) / 48000.0) { 0.5 } else { 0.0 };
            (0..tracks.len() * 2).for_each(|_| bytes.extend(v.to_le_bytes()));
        }
        if pipe.write_all(&bytes).is_err() {
            break;
        }
        thread::sleep((began + at).saturating_duration_since(Instant::now()));
    }
    Ok(())
}

fn play(place: i32, stop: &AtomicBool) {
    let flash = ((crate::webcam::now() + 4.0) / 2.0).ceil() * 2.0;
    let still = flash + 0.7..flash + 4.7;
    let style = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    let class = crate::desktop::wide("STATIC");
    let empty = std::ptr::null_mut();
    unsafe {
        let window = CreateWindowExW(
            style,
            class.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            2600 + place % 3 * 500,
            60 + place / 3 * 290,
            SIZE.0,
            SIZE.1,
            empty,
            empty,
            empty,
            empty,
        );
        ShowWindow(window, SW_SHOWNOACTIVATE);
        *WINDOW.hold() = Some(window as usize);
        let brush = |on| GetStockObject(if on { WHITE_BRUSH } else { BLACK_BRUSH });
        let mut step = 0;
        while !stop.load(Ordering::Relaxed) {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, empty, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            let now = crate::webcam::now();
            if !still.contains(&now) {
                let on = lit(now);
                step = (step + 3) % 460;
                let dc = GetDC(window);
                FillRect(dc, &RECT { left: 0, top: 8, right: SIZE.0, bottom: SIZE.1 }, brush(on));
                FillRect(dc, &RECT { left: 0, top: 0, right: SIZE.0, bottom: 8 }, brush(false));
                FillRect(dc, &RECT { left: step, top: 0, right: step + 12, bottom: 8 }, brush(true));
                ReleaseDC(window, dc);
            }
            thread::sleep(Duration::from_millis(8));
        }
        DestroyWindow(window);
    }
}

struct Made {
    pictures: Vec<f64>,
    keys: Vec<f64>,
    flashes: Vec<f64>,
    beeps: Vec<f64>,
}

fn look_at(clip: &std::path::Path) -> Made {
    let run = |tool: &str, args: &[&str]| {
        let done = crate::process::command(tool).args(["-v", "error"]).args(args).output().unwrap();
        assert!(done.status.success(), "{tool}: {}", String::from_utf8_lossy(&done.stderr));
        done.stdout
    };
    let file = clip.to_str().unwrap();
    let listed = run("ffprobe", &["-select_streams", "v", "-show_entries", "packet=pts_time,flags", "-of", "csv=p=0", file]);
    let mut packets: Vec<(f64, bool)> = String::from_utf8_lossy(&listed)
        .lines()
        .filter_map(|l| l.split_once(','))
        .filter_map(|(t, flags)| Some((t.parse().ok()?, flags.starts_with('K'))))
        .collect();
    packets.sort_by(|a, b| a.0.total_cmp(&b.0));
    let grey =
        run("ffmpeg", &["-i", file, "-fps_mode", "passthrough", "-vf", "crop=60:40:20:60,scale=1:1,format=gray", "-f", "rawvideo", "-"]);
    assert_eq!(grey.len(), packets.len());
    let sound =
        run("ffmpeg", &["-i", file, "-map", "0:a:0", "-af", "aresample=async=1:first_pts=0", "-ac", "1", "-ar", "8000", "-f", "u8", "-"]);
    let starts = |on: &dyn Fn(usize) -> bool, n: usize| (1..n).filter(|i| on(*i) && !on(i - 1)).collect::<Vec<_>>();
    let loud = |i: usize| sound[i].abs_diff(128) > 30;
    Made {
        flashes: starts(&|i| grey[i] > 128, grey.len()).into_iter().map(|i| packets[i].0).collect(),
        beeps: (800..sound.len()).filter(|i| loud(*i) && !(i - 800..*i).any(loud)).map(|i| i as f64 / 8000.0).collect(),
        keys: packets.iter().filter(|p| p.1).map(|p| p.0).collect(),
        pictures: packets.into_iter().map(|p| p.0).collect(),
    }
}

#[test]
#[ignore = "opens a small window of its own for 15 seconds and records it, picked with MIMICLIP_STAGE"]
fn what_is_recorded_lines_up() {
    use encoders::Codec;
    let wanted = std::env::var("MIMICLIP_STAGE").unwrap_or_else(|_| "gpu".into());
    let (place, codec, route) = match wanted.as_str() {
        "cpu" => (1, Codec::H264, Route::Cpu),
        "gdi" => (2, Codec::H264, Route::Cpu),
        "hdr" => (3, Codec::H264, Route::Hdr(203)),
        "steady" => (4, Codec::H264, Route::Gpu),
        "hevc" => (0, Codec::Hevc, Route::Gpu),
        "av1" => (1, Codec::Av1, Route::Gpu),
        "software" => (2, Codec::H264, Route::Cpu),
        "away" => (5, Codec::H264, Route::Gpu),
        _ => (0, Codec::H264, Route::Gpu),
    };
    let away = wanted == "away";
    let dir = tempfile::tempdir().unwrap();
    let place_for = std::env::var_os("MIMICLIP_STAGE_KEEP").map_or(dir.path().to_owned(), PathBuf::from);
    let mut cfg = Config { codec, clips_dir: place_for, auto_size: false, ..Config::default() };
    cfg.compatibility_capture = wanted == "gdi";
    cfg.steady_fps = wanted == "steady";
    let encoder = if wanted == "software" {
        Encoder::candidate("libx264", codec, Api::Software, None)
    } else {
        encoders::best_for(&encoders::detect_cached(), codec).expect("an encoder").clone()
    };

    let began = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let ended = stop.clone();
    let player = thread::spawn(move || play(place, &ended));
    thread::sleep(Duration::from_millis(500));
    let mut rec = Recorder::new(Context::default());
    if away {
        rec.longest_wait = Duration::from_secs(3);
    }
    rec.begin(&cfg, VecDeque::from([(encoder, route)]));
    let until = |t: f64| thread::sleep((began + Duration::from_secs_f64(t)).saturating_duration_since(Instant::now()));
    until(3.0);
    assert!(rec.record(1, 0), "{}", rec.log_tail().join("\n"));
    if away {
        let child = |rec: &Recorder| rec.session.as_ref().map(|s| s.child.id());
        let (mut last, mut starts) = (child(&rec), 1);
        while began.elapsed().as_secs_f64() < LENGTH + 3.0 {
            rec.poll();
            if child(&rec) != last {
                println!("fresh start after {:.1} s", began.elapsed().as_secs_f64());
                (last, starts) = (child(&rec), starts + 1);
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(starts, 2, "one fresh start, once there is something to see again");
    }
    until(LENGTH);
    rec.finish_recording();
    rec.save(SaveRequest { game: String::new(), tracks: vec![], seconds: 60, marks: vec![], started: None, cause: Cause::Me });
    let mut made = vec![];
    while made.len() < 2 {
        match rec.rx.recv_timeout(Duration::from_secs(20)) {
            Ok(RecEvent::Saved(path, request)) => made.push(("replay", path, request.started.unwrap())),
            Ok(RecEvent::Recorded(r)) => made.push(("session", r.path, r.started.unwrap())),
            Ok(RecEvent::Notice { title, .. }) => println!("{title}"),
            Ok(RecEvent::Error(e) | RecEvent::SessionError(e)) => panic!("{e}"),
            Ok(RecEvent::Resized) => {}
            Err(_) => panic!("{:?}\n{}", rec.state, rec.log_tail().join("\n")),
        }
    }
    println!("load {:?}, path {:?}", rec.load(), rec.active_path());
    rec.stop_and_wait();
    stop.store(true, Ordering::Relaxed);
    player.join().unwrap();

    for (kind, path, started) in made {
        let info = crate::media::probe(&path).unwrap();
        let mut m = look_at(&path);
        m.flashes.retain(|f| f + 0.3 < info.duration);
        let nearest = |list: &[f64], t: f64| list.iter().map(|b| b - t).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(9.0);
        let ms = |v: f64| (v * 1000.0).round();
        let sound: Vec<_> = m.flashes.iter().map(|f| ms(nearest(&m.beeps, *f))).collect();
        let clock: Vec<_> = m.flashes.iter().map(|f| ms((started + f + 1.0).rem_euclid(2.0) - 1.0)).collect();
        let longest = |v: &[f64]| v.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
        let per_second: Vec<usize> =
            (0..info.duration as usize).map(|s| m.pictures.iter().filter(|t| (s as f64..s as f64 + 1.0).contains(*t)).count()).collect();
        println!(
            "{wanted} {kind}: {:.2} s at {} fps, {} sound tracks, pictures a second {per_second:?}",
            info.duration, info.fps, info.audio_streams
        );
        println!("  sound against picture {sound:?} ms, picture against the clock {clock:?} ms");
        println!("  {} sounds heard, saved as {:?}", m.beeps.len(), path.file_name().unwrap_or_default());
        println!("  longest pause {:.0} ms, keys up to {:.0} ms apart", ms(longest(&m.pictures)), ms(longest(&m.keys)));
        assert!(info.only_changes && info.fps == 60.0, "{info:?}");
        let settled = usize::from(kind == "replay");
        assert!(m.flashes.len() >= if away { 2 * settled } else { 4 }, "{} flashes", m.flashes.len());
        assert!(sound.iter().skip(settled).chain(clock.iter().skip(settled)).all(|d| d.abs() < 85.0));
        if away {
            assert!(longest(&m.pictures) < 1.5, "the wait itself isn't recorded");
            continue;
        }
        let still = per_second.iter().filter(|n| **n == 0).count();
        assert!(if cfg.steady_fps || cfg.compatibility_capture { still == 0 } else { still >= 2 }, "nothing is recorded twice");
        let moving = m.keys.iter().filter(|t| m.pictures.iter().any(|p| (*t - 0.2..**t).contains(p)));
        let gaps: Vec<f64> = moving.map(|t| m.keys.iter().map(|k| k - t).filter(|d| *d > 0.0).fold(9.0, f64::min)).collect();
        assert!(gaps.iter().filter(|g| **g > 1.1).count() <= 2, "a full picture every second: {gaps:?}");
    }
}
