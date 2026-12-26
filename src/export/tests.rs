use super::*;
use crate::encoders::Codec;
use std::time::Duration;

fn make_clip(dir: &Path) -> PathBuf {
    let p = dir.join("src.mp4");
    let st = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60:duration=12"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=12"])
        .args(["-f", "lavfi", "-i", "sine=frequency=880:duration=12"])
        .args(["-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "20M", "-g", "120"])
        .args(["-c:a", "aac", "-b:a", "160k"])
        .arg(&p)
        .status()
        .unwrap();
    assert!(st.success());
    p
}

fn run_job(input: JobInput) -> Result<(PathBuf, u64), String> {
    let job = start(input, eframe::egui::Context::default());
    loop {
        if let Some(r) = job.status.hold().done.clone() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn settings(preset: Preset) -> ExportSettings {
    ExportSettings {
        look: Look::default(),
        gif: None,
        keep_hdr: false,
        gentle: false,
        exact: false,
        preset,
        res: Res::Source,
        fps: Fps::Source,
        codec: Codec::H264,
        encoder_key: "auto".into(),
        audio_kbps: 160,
        name: "t".into(),
    }
}

#[test]
#[ignore]
fn export_real_clip() {
    let (Ok(src), Ok(out)) = (std::env::var("MIMICLIP_EXPORT_FILE"), std::env::var("MIMICLIP_EXPORT_OUT")) else { return };
    let (src, out) = (PathBuf::from(src), PathBuf::from(out));
    let probe = crate::media::probe(&src).expect("probe");
    let size = std::fs::metadata(&src).unwrap().len();
    let encs = crate::encoders::detect();
    let segs = vec![(12.0, 18.0, crate::media::Speed::Normal)];
    let vols = vec![1.0; probe.audio_streams];
    let plan = plan(&settings(Preset::High), &probe, size, &segs, &vols, 1.0);
    println!("plan: {}", plan.summary());
    let (_, bytes) = run_job(JobInput {
        src,
        out,
        plan,
        segments: segs,
        volumes: vols,
        encoder: crate::encoders::best_for(&encs, Codec::H264).cloned(),
        fallback: encs.iter().find(|e| e.name == "libx264").cloned(),
    })
    .expect("export");
    println!("exported {bytes} bytes");
}

#[test]
fn smaller_copies_keep_what_they_can() {
    let made = |width, height, mbps: f64, secs: f64| {
        let probe = Probe { width, height, fps: 60.0, duration: secs, bitrate: 24_000_000, audio_streams: 1, ..Default::default() };
        let size = (secs * 3e6) as u64;
        plan(
            &settings(Preset::About { mb: secs * mbps / 8.0, most: 49.0 }),
            &probe,
            size,
            &[(0.0, secs, Speed::Normal)],
            &[1.0],
            Codec::H264.efficiency(),
        )
    };
    let shape = |p: &Plan| (p.width, p.height, p.fps.round());
    let usual = made(1920, 1080, 8.0, 30.0);
    assert_eq!(shape(&usual), (1920, 1080, 60.0));
    assert!((27_000_000..30_000_000).contains(&usual.est_bytes), "{}", usual.est_bytes);
    assert_eq!(usual.limit_bytes, Some(49_000_000), "a little more than planned is fine, it isn't made twice");
    assert_eq!(shape(&made(2560, 1440, 8.0, 30.0)), (1920, 1080, 60.0));
    assert_eq!(shape(&made(1920, 1080, 5.0, 30.0)), (1280, 720, 60.0));
    assert!(made(1920, 1080, 8.0, 90.0).est_bytes <= 49_000_000, "long clips still fit");
}

fn overlay(image: PathBuf, x: f32, y: f32, size: f32, opacity: f32) -> ImageOverlay {
    ImageOverlay { label: "test".into(), image, aspect: 1.0, x, y, size, opacity }
}

#[test]
fn pictures_go_between_scaling_and_the_encoder_steps() {
    let mut s = settings(Preset::Medium);
    s.look.overlays = vec![overlay("a.png".into(), 0.5, 0.5, 0.25, 1.0), overlay("b.png".into(), 0.0, 1.0, 0.1, 0.5)];
    let probe = Probe { width: 1920, height: 1080, fps: 60.0, duration: 10.0, ..Default::default() };
    let p = plan(&s, &probe, 1, &[(0.0, 10.0, crate::media::Speed::Normal)], &[1.0], 1.0);
    assert!(!p.copy, "pictures need a re-encode");
    let whole = [(0.0, 10.0, crate::media::Speed::Normal)];
    let chain = video_chain("[0:v:0]", &p, &whole, "format=nv12,hwupload", &[], None);
    assert_eq!(
        chain,
        "[0:v:0]scale=1920:1080:flags=lanczos,setsar=1,fps=60.000[b0];\
         [1:v]scale=480:480:flags=lanczos,format=rgba,colorchannelmixer=aa=1.000[o0];[b0][o0]overlay=x=720:y=300:eof_action=repeat[b1];\
         [2:v]scale=192:192:flags=lanczos,format=rgba,colorchannelmixer=aa=0.500[o1];[b1][o1]overlay=x=-96:y=984:eof_action=repeat,\
         format=nv12,hwupload"
    );
    let bare = plan(&settings(Preset::Medium), &probe, 1, &[(0.0, 10.0, crate::media::Speed::Normal)], &[1.0], 1.0);
    assert_eq!(video_chain("[vc]", &bare, &whole, "", &[], None), "[vc]scale=1920:1080:flags=lanczos,setsar=1,fps=60.000");
}

#[test]
fn pictures_are_burned_in_where_placed() {
    let dir = std::env::temp_dir().join(format!("mimiclip-overlay-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("black.mp4");
    let st = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=black:size=1280x720:rate=30:duration=3"])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
        .arg(&src)
        .status()
        .unwrap();
    assert!(st.success());
    let red = dir.join("red.png");
    image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 0, 0, 255])).save(&red).unwrap();
    let probe = crate::media::probe(&src).expect("probe");
    let sw = x264();

    let pixel = |video: &Path, x: u32, y: u32, w: u32| -> [u8; 3] {
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-ss", "1", "-i"])
            .arg(video)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap();
        let i = ((y * w + x) * 3) as usize;
        [out.stdout[i], out.stdout[i + 1], out.stdout[i + 2]]
    };
    let is_red = |p: [u8; 3]| p[0] > 200 && p[1] < 60 && p[2] < 60;
    let is_black = |p: [u8; 3]| p.iter().all(|c| *c < 40);

    use crate::media::Speed;
    for (name, crop, segments) in [
        ("plain", None, vec![(0.0, 3.0, Speed::Normal)]),
        ("vertical", Some(0.5), vec![(0.0, 1.5, Speed::Normal), (2.0, 3.0, Speed::Normal)]),
    ] {
        let mut s = settings(Preset::Medium);
        s.look.crop = crop;
        s.look.overlays = vec![overlay(red.clone(), 0.25, 0.5, 0.2, 1.0)];
        let p = plan(&s, &probe, 1, &segments, &[], 1.0);
        let (w, h) = (p.width, p.height);
        let out = dir.join(format!("{name}.mp4"));
        run_job(JobInput { src: src.clone(), out: out.clone(), plan: p, segments, volumes: vec![], encoder: sw.clone(), fallback: None })
            .expect("export with a picture");
        assert!(is_red(pixel(&out, w / 4, h / 2, w)), "{name}: picture at its centre");
        assert!(is_black(pixel(&out, w * 3 / 4, h / 2, w)), "{name}: rest of the frame untouched");
        assert!(is_black(pixel(&out, w / 4, h / 2 + w / 5, w)), "{name}: picture is its set size");
    }

    let mut s = settings(Preset::Medium);
    s.look.overlays = vec![overlay(dir.join("gone.png"), 0.5, 0.5, 0.2, 1.0)];
    let p = plan(&s, &probe, 1, &[(0.0, 3.0, Speed::Normal)], &[], 1.0);
    let err = run_job(JobInput {
        src,
        out: dir.join("x.mp4"),
        plan: p,
        segments: vec![(0.0, 3.0, Speed::Normal)],
        volumes: vec![],
        encoder: sw,
        fallback: None,
    })
    .unwrap_err();
    assert!(err.contains("missing"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn simultaneous_exports_keep_independent_files() {
    let dir = std::env::temp_dir().join(format!("mimiclip-exports-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let output = dir.join("clip.mp4");
    let one = partial_path(&output);
    let two = partial_path(&output);
    assert_ne!(one, two);
    std::fs::write(&one, b"first").unwrap();
    std::fs::write(&two, b"second").unwrap();
    finish_export(&one, &output).unwrap();
    assert!(finish_export(&two, &output).is_err());
    assert_eq!(std::fs::read(output).unwrap(), b"first");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn export_pipeline() {
    let dir = std::env::temp_dir().join(format!("mimiclip-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = make_clip(&dir);
    let probe = crate::media::probe(&src).expect("probe");
    assert_eq!(probe.audio_streams, 2);
    assert!((probe.duration - 12.0).abs() < 0.2, "duration {}", probe.duration);
    assert_eq!((probe.width, probe.height), (1920, 1080));
    let size = std::fs::metadata(&src).unwrap().len();
    let encs = crate::encoders::detect();
    let best = crate::encoders::best_for(&encs, Codec::H264).cloned();
    let sw = encs.iter().find(|e| e.name == "libx264").cloned();
    println!("hardware pick: {:?}", best.as_ref().map(super::super::encoders::Encoder::label));

    let segs = vec![(1.0, 4.0, crate::media::Speed::Normal), (6.0, 10.0, crate::media::Speed::Normal)];
    let vols = vec![1.0, 0.0];
    let plan1 = plan(&settings(Preset::Target(2.0)), &probe, size, &segs, &vols, 1.0);
    println!("target plan: {} est {}", plan1.summary(), plan1.est_bytes);
    let out1 = dir.join("target.mp4");
    let (_, s1) = run_job(JobInput {
        src: src.clone(),
        out: out1.clone(),
        plan: plan1,
        segments: segs,
        volumes: vols,
        encoder: best.clone(),
        fallback: sw.clone(),
    })
    .expect("target export");
    println!("target export: {s1} bytes");
    assert!(s1 <= 2_000_000, "over the 2 MB limit: {s1}");
    let p1 = crate::media::probe(&out1).unwrap();
    assert!((p1.duration - 7.0).abs() < 0.25, "segments joined to {}", p1.duration);
    assert_eq!(p1.audio_streams, 1, "tracks mixed into one");

    use crate::media::Speed;
    let mut vertical = settings(Preset::Original);
    vertical.look.crop = Some(0.75);
    let paces = [
        vec![(1., 1.5, Speed::Quarter)],
        vec![(0., 0.5, Speed::Normal), (1., 1.75, Speed::Half)],
        vec![(1., 9., Speed::Four)],
        vec![(0., 0.5, Speed::Normal), (0.5, 2.5, Speed::Double), (3., 5., Speed::Four)],
    ];
    for (i, segments) in paces.into_iter().enumerate() {
        let volumes = vec![1., 1.];
        let paced = plan(&vertical, &probe, size, &segments, &volumes, 1.);
        assert!(!paced.copy);
        assert_eq!(paced.duration, 2.);
        let out = dir.join(format!("paced-{i}.mp4"));
        run_job(JobInput { src: src.clone(), out: out.clone(), plan: paced, segments, volumes, encoder: sw.clone(), fallback: None })
            .expect("portrait export");
        let result = crate::media::probe(&out).unwrap();
        assert_eq!((result.width, result.height, result.audio_streams), (1080, 1920, 1));
        assert!((result.duration - 2.).abs() < 0.08, "{result:?}");
    }

    let impossible = dir.join("too-small.mp4");
    let segments = vec![(0., 0.5, crate::media::Speed::Normal)];
    let volumes = vec![1., 0.];
    let mut tiny = plan(&settings(Preset::Target(1.)), &probe, size, &segments, &volumes, 1.);
    tiny.limit_bytes = Some(1);
    tiny.width = 320;
    tiny.height = 180;
    let err =
        run_job(JobInput { src: src.clone(), out: impossible.clone(), plan: tiny, segments, volumes, encoder: sw.clone(), fallback: None })
            .unwrap_err();
    assert!(err.contains("size limit"), "{err}");
    assert!(!impossible.exists());

    let plan2 = plan(&settings(Preset::Target(1.0)), &probe, size, &[(0.0, 8.0, crate::media::Speed::Normal)], &[1.0, 1.0], 1.0);
    let out2 = dir.join("x264.mp4");
    let (_, s2) = run_job(JobInput {
        src: src.clone(),
        out: out2,
        plan: plan2,
        segments: vec![(0.0, 8.0, crate::media::Speed::Normal)],
        volumes: vec![1.0, 1.0],
        encoder: sw.clone(),
        fallback: None,
    })
    .expect("x264 export");
    println!("x264 two-pass: {s2} bytes");
    assert!(s2 <= 1_000_000 && s2 > 600_000, "two-pass size {s2}");

    let plan3 = plan(&settings(Preset::Medium), &probe, size, &[(0.0, 12.0, crate::media::Speed::Normal)], &[1.0, 0.5], 1.0);
    let est = plan3.est_bytes;
    let out3 = dir.join("medium.mp4");
    let (_, s3) = run_job(JobInput {
        src: src.clone(),
        out: out3,
        plan: plan3,
        segments: vec![(0.0, 12.0, crate::media::Speed::Normal)],
        volumes: vec![1.0, 0.5],
        encoder: best,
        fallback: sw,
    })
    .expect("medium export");
    println!("medium: estimate {est} actual {s3} ({:.0}%)", s3 as f64 / est as f64 * 100.0);

    let plan4 = plan(&settings(Preset::Original), &probe, size, &[(2.0, 10.0, crate::media::Speed::Normal)], &[1.0, 1.0], 1.0);
    assert!(plan4.copy);
    let out4 = dir.join("copy.mp4");
    let (_, s4) = run_job(JobInput {
        src,
        out: out4.clone(),
        plan: plan4.clone(),
        segments: vec![(2.0, 10.0, crate::media::Speed::Normal)],
        volumes: vec![1.0, 1.0],
        encoder: None,
        fallback: None,
    })
    .expect("copy");
    let p4 = crate::media::probe(&out4).unwrap();
    println!("copy: est {} actual {s4}, dur {}", plan4.est_bytes, p4.duration);
    assert_eq!(p4.audio_streams, 2);
    assert!((p4.duration - 8.0).abs() < 0.6);
    assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !is_partial(&e.path())));

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn gsr_audio_tracks() {
    let cfg = crate::config::Config::default();
    let args = |c: &crate::config::Config| crate::recorder::gsr_audio(c).into_iter().map(|(_, a)| a).collect::<Vec<_>>();
    let kinds = |c: &crate::config::Config| crate::recorder::gsr_audio(c).into_iter().map(|(k, _)| k).collect::<Vec<_>>();
    let a = args(&cfg);
    assert_eq!(a.len(), 4);
    assert!(a[0].starts_with("app-inverse:discord|"));
    assert!(a[1].starts_with("app:discord|"));
    assert_eq!(a[2], "default_input");
    assert!(a[3].contains("app:spotify"));
    let mut d = cfg.clone();
    d.audio_tracks[2].device = "alsa_input.usb-fifine.mono-fallback".into();
    assert_eq!(args(&d)[2], "device:alsa_input.usb-fifine.mono-fallback");
    let mut e = cfg.clone();
    e.audio_tracks[1].apps.clear();
    use crate::config::TrackKind::{Game, Mic, Music};
    assert_eq!(kinds(&e), vec![Game, Mic, Music]);
    assert!(!args(&e)[0].contains("discord"), "Game no longer excludes chat apps");
    let mut p = cfg.clone();
    p.audio_tracks[3].device = "alsa_output.usb-headset.analog-stereo.monitor".into();
    let a = args(&p);
    assert_eq!(a[3], "device:alsa_output.usb-headset.analog-stereo.monitor");
    assert!(a[0].contains("app-inverse:discord"));
    assert!(!a[0].contains("spotify"), "Music records a device, so its apps play into Game");
    p.audio_tracks[0].device = "default_output".into();
    assert_eq!(args(&p)[0], "default_output");
    let mut m = cfg;
    m.merge_audio = true;
    assert_eq!(args(&m).len(), 1);
    assert_eq!(kinds(&m), vec![Game]);
}

#[cfg(unix)]
#[test]
fn ffmpeg_audio_inputs() {
    use crate::recorder::pulse_source;
    let mut tracks = crate::config::AudioTrack::defaults();
    assert_eq!(pulse_source(&tracks[0]).as_deref(), Some("@DEFAULT_MONITOR@"));
    assert_eq!(pulse_source(&tracks[1]), None, "chat apps need gpu-screen-recorder");
    assert_eq!(pulse_source(&tracks[2]).as_deref(), Some("default"));
    tracks[3].device = "alsa_output.usb-headset.analog-stereo.monitor".into();
    assert_eq!(pulse_source(&tracks[3]).as_deref(), Some("alsa_output.usb-headset.analog-stereo.monitor"));
    tracks[1].device = "default_output".into();
    assert_eq!(pulse_source(&tracks[1]).as_deref(), Some("@DEFAULT_MONITOR@"));
    tracks[2].device = "device:alsa_input.usb-fifine.mono-fallback".into();
    assert_eq!(pulse_source(&tracks[2]).as_deref(), Some("alsa_input.usb-fifine.mono-fallback"));
}

#[test]
fn noise_comes_out_of_the_mic_track_only() {
    let d = Denoise::new(NoiseLevel::Medium, vec![1]);
    assert_eq!(Denoise::new(NoiseLevel::Medium, vec![]), None);
    assert_eq!(Denoise::filters(d.as_ref(), 0), "");
    let mic = Denoise::filters(d.as_ref(), 1);
    assert!(mic.starts_with("highpass=f=80,afftdn=") && mic.ends_with(','), "{mic}");
    let probe = Probe {
        duration: 10.0,
        width: 1920,
        height: 1080,
        fps: 60.0,
        vcodec: "h264".into(),
        bitrate: 8_000_000,
        audio_streams: 2,
        audio_titles: vec![],
        hdr: None,
        only_changes: false,
        odd: false,
        rev: 1,
    };
    let segs = [(0.0, 10.0, crate::media::Speed::Normal)];
    assert!(plan(&settings(Preset::Original), &probe, 10_000_000, &segs, &[1.0, 1.0], 1.0).copy);
    let cleaned = ExportSettings { look: Look { denoise: d.clone(), ..Default::default() }, ..settings(Preset::Original) };
    let p = plan(&cleaned, &probe, 10_000_000, &segs, &[1.0, 1.0], 1.0);
    assert!(!p.copy && p.look.denoise == d, "a cleaned clip can't be copied as it is");
}

fn rms_db(path: &Path, a: f64, b: f64) -> f64 {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(path)
        .args(["-af", &format!("atrim=start={a}:end={b},astats=metadata=0:measure_overall=RMS_level:measure_perchannel=none")])
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr);
    text.lines().filter_map(|l| l.split("RMS level dB:").nth(1)).next_back().and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
}

#[test]
fn cleaned_mic_exports_with_less_noise() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        eprintln!("skipped: needs FFmpeg");
        return;
    }
    let dir = std::env::temp_dir().join(format!("mimiclip-denoise-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.mp4");
    let voice = "aevalsrc='0.05*(sin(2*PI*150*t)+0.7*sin(2*PI*300*t)+0.35*sin(2*PI*900*t))*lt(mod(t\\,2)\\,1)':s=48000:d=6";
    let st = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=size=320x240:rate=30:duration=6"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=6"])
        .args(["-f", "lavfi", "-i", voice])
        .args(["-f", "lavfi", "-i", "anoisesrc=duration=6:color=pink:amplitude=0.01:sample_rate=48000:seed=3"])
        .args(["-filter_complex", "[2][3]amix=inputs=2:normalize=0[mic]"])
        .args(["-map", "0:v", "-map", "1:a", "-map", "[mic]", "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-b:a", "192k"])
        .arg(&src)
        .status()
        .unwrap();
    assert!(st.success());
    let probe = crate::media::probe(&src).expect("probe");
    let size = std::fs::metadata(&src).unwrap().len();
    let sw = x264();
    let segs = vec![(0.0, probe.duration, crate::media::Speed::Normal)];
    let vols = vec![0.0, 1.0];
    let export = |denoise: Option<Denoise>, name: &str| {
        let s = ExportSettings { look: Look { denoise, ..Default::default() }, ..settings(Preset::High) };
        let plan = plan(&s, &probe, size, &segs, &vols, 1.0);
        let out = dir.join(name);
        run_job(JobInput {
            src: src.clone(),
            out,
            plan,
            segments: segs.clone(),
            volumes: vols.clone(),
            encoder: sw.clone(),
            fallback: None,
        })
        .expect("export")
        .0
    };
    let plain = export(None, "plain.mp4");
    for level in NoiseLevel::ALL {
        let cleaned = export(Denoise::new(level, vec![1]), &format!("{level:?}.mp4"));
        let (gap_before, gap_after) = (rms_db(&plain, 3.2, 3.8), rms_db(&cleaned, 3.2, 3.8));
        let (voice_before, voice_after) = (rms_db(&plain, 4.2, 4.8), rms_db(&cleaned, 4.2, 4.8));
        println!("{level:?}: noise {gap_before:.1} -> {gap_after:.1} dB, voice {voice_before:.1} -> {voice_after:.1} dB");
        assert!(gap_after < gap_before - 3.0, "{level:?} takes noise out");
        assert!((voice_after - voice_before).abs() < 1.5, "{level:?} keeps the voice");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
fn brightness_at(path: &Path, t: f64, x: u32, y: u32) -> u8 {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{t:.3}"), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", &format!("crop=8:8:{x}:{y},scale=1:1"), "-f", "rawvideo", "-pix_fmt", "gray", "-"])
        .output()
        .unwrap();
    out.stdout[0]
}

#[test]
fn webcam_sits_in_its_corner_and_follows_cuts() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        eprintln!("skipped: needs FFmpeg");
        return;
    }
    let dir = std::env::temp_dir().join(format!("mimiclip-webcam-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, cam) = (dir.join("src.mp4"), dir.join("src.webcam"));
    let make = |args: &[&str], out: &Path| {
        Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(out).status().unwrap().success()
    };
    let game = ["-f", "lavfi", "-i", "color=c=black:size=640x360:rate=30:duration=6", "-f", "lavfi", "-i", "sine=frequency=440:duration=6"];
    assert!(make(&[&game[..], &["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-shortest"]].concat(), &src));
    let lit = "nullsrc=size=320x180:rate=30:duration=6,format=yuv420p,geq=lum='30+30*floor(T)':cb=128:cr=128";
    assert!(make(&["-f", "lavfi", "-i", lit, "-c:v", "libx264", "-preset", "ultrafast", "-f", "mp4"], &cam));
    let probe = crate::media::probe(&src).expect("probe");
    let size = std::fs::metadata(&src).unwrap().len();
    let sw = x264();
    let layer = crate::config::WebcamLayer { show: true, corner: crate::config::Corner::BottomRight, size: 0.25, aspect: 16.0 / 9.0 };
    let export = |segs: Vec<(f64, f64, crate::media::Speed)>, name: &str| {
        let s = ExportSettings {
            look: Look { webcam: Some(CamLayer { file: cam.clone(), layer: layer.clone() }), ..Default::default() },
            ..settings(Preset::High)
        };
        let vols = vec![1.0];
        let plan = plan(&s, &probe, size, &segs, &vols, 1.0);
        assert!(!plan.copy, "a webcam needs an encode");
        let input =
            JobInput { src: src.clone(), out: dir.join(name), plan, segments: segs, volumes: vols, encoder: sw.clone(), fallback: None };
        run_job(input).expect("export").0
    };
    use crate::media::Speed::Normal;
    let whole = export(vec![(0.0, probe.duration, Normal)], "whole.mp4");
    let cam_at = |p: &Path, t: f64| brightness_at(p, t, 540, 296);
    let (game, left, there) = (brightness_at(&whole, 3.5, 40, 40), brightness_at(&whole, 3.5, 40, 296), cam_at(&whole, 3.5));
    assert!(there > game + 50, "the camera shows in its corner: {there} over {game}");
    assert!(left.abs_diff(game) <= 4, "and only there: {left}");
    let (early, late) = (cam_at(&whole, 1.5), cam_at(&whole, 4.5));
    assert!(late > early + 40, "it plays along: {early} then {late}");
    let cut = export(vec![(1.0, 2.0, Normal), (4.0, 5.0, Normal)], "cut.mp4");
    let (first, second) = (cam_at(&cut, 0.5), cam_at(&cut, 1.5));
    assert!(first.abs_diff(early) <= 6 && second.abs_diff(late) <= 6, "it follows the cuts: {first} {second} vs {early} {late}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn x264() -> Option<Encoder> {
    Some(Encoder::candidate("libx264", Codec::H264, crate::encoders::Api::Software, None))
}

struct Bench {
    dir: PathBuf,
    src: PathBuf,
    probe: Probe,
    size: u64,
}

impl Bench {
    fn new(name: &str, args: &[&str]) -> Option<Bench> {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("skipped: needs FFmpeg");
            return None;
        }
        let dir = std::env::temp_dir().join(format!("mimiclip-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.mp4");
        let made = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(args)
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac", "-b:a", "160k"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(made.success());
        let probe = crate::media::probe(&src).expect("probe");
        let size = std::fs::metadata(&src).unwrap().len();
        Some(Bench { dir, src, probe, size })
    }

    fn run(&self, s: &ExportSettings, segments: &Segments, volumes: &[f32], name: &str) -> Result<(PathBuf, u64), String> {
        let plan = plan(s, &self.probe, self.size, segments, volumes, 1.0);
        assert!(!plan.copy, "this needs an encode");
        run_job(JobInput {
            src: self.src.clone(),
            out: self.dir.join(name),
            plan,
            segments: segments.to_vec(),
            volumes: volumes.to_vec(),
            encoder: x264(),
            fallback: None,
        })
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn picture(path: &Path, t: f64, w: u32, h: u32) -> crate::media::RgbaFrame {
    crate::media::frame_at(path, t, w, &crate::media::Probe { width: w, height: h, ..Default::default() }).expect("a frame")
}

fn detail(f: &crate::media::RgbaFrame, x: usize, y: usize, w: usize, h: usize) -> f64 {
    let at = |x: usize, y: usize| f64::from(f.data()[(y * f.w + x) * 4]);
    let steps = (y..y + h).flat_map(|y| (x..x + w - 1).map(move |x| (x, y)));
    steps.map(|(x, y)| (at(x + 1, y) - at(x, y)).abs()).sum::<f64>() / (w * h) as f64
}

#[test]
fn hidden_areas_are_unreadable_only_while_they_should_be() {
    use crate::effects::{Area, Hide, HideStyle};
    let source = "nullsrc=size=640x360:rate=30:duration=4,format=gray,geq=lum='255*mod(floor(X/4)+floor(Y/4),2)',format=yuv420p";
    let Some(bench) = Bench::new("hide", &["-f", "lavfi", "-i", source]) else { return };
    let area = Area { x: 0.25, y: 0.25, w: 0.25, h: 0.25 };
    let segments = [(0.0, 1.5, Speed::Normal), (2.0, 4.0, Speed::Normal)];
    for style in HideStyle::ALL {
        let hide = Hide { area, style, whole: false, start: 1.0, end: 2.5, ..Default::default() };
        let look = Look { effects: Effects { hides: vec![hide], ..Default::default() }, ..Default::default() };
        let (out, _) = bench.run(&ExportSettings { look, ..settings(Preset::High) }, &segments, &[], &format!("{style:?}.mp4")).unwrap();
        let inside = |t| detail(&picture(&out, t, 640, 360), 170, 100, 140, 70);
        let outside = |t| detail(&picture(&out, t, 640, 360), 400, 200, 140, 70);
        let (before, during, after_cut, later) = (inside(0.5), inside(1.2), inside(1.8), inside(2.5));
        println!("{style:?}: {before:.1} {during:.1} {after_cut:.1} {later:.1}, outside {:.1}", outside(1.2));
        assert!(before > 30.0 && later > 30.0, "{style:?} shows before and after");
        assert!(during < 4.0 && after_cut < 4.0, "{style:?} hides, across the cut too");
        assert!(outside(1.2) > 30.0, "{style:?} leaves the rest sharp");
    }
}

#[test]
fn a_clip_of_a_still_screen_keeps_the_rate_it_was_recorded_at() {
    let source = "testsrc2=size=640x360:rate=60:duration=4,select='lt(t,1)+not(mod(n,12))'";
    let note = format!("description={}", crate::media::rate_note(60));
    let Some(bench) = Bench::new("still", &["-f", "lavfi", "-i", source, "-fps_mode", "vfr", "-metadata", &note]) else { return };
    assert!(bench.probe.only_changes && bench.probe.fps == 60.0, "{:?}", bench.probe);
    assert!(crate::media::analyze(&bench.src, &bench.probe).drops.is_empty(), "a still screen isn't a slow PC");
    let whole = [(0.0, bench.probe.duration, Speed::Normal)];
    for (fps, wanted) in [(Fps::Source, 60.0), (Fps::F30, 30.0)] {
        let (out, _) = bench.run(&ExportSettings { fps, ..settings(Preset::High) }, &whole, &[], &format!("{wanted}.mp4")).unwrap();
        let made = crate::media::probe(&out).unwrap();
        assert!(made.fps == wanted && !made.only_changes, "exports have every frame: {made:?}");
        assert!((made.duration - bench.probe.duration).abs() < 0.1, "{made:?}");
    }
}

#[test]
fn a_gentle_copy_is_made_no_faster_than_it_plays() {
    let Some(bench) = Bench::new("gentle", &["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=3"]) else { return };
    let started = Instant::now();
    let slow = ExportSettings { gentle: true, ..settings(Preset::High) };
    let (out, _) = bench.run(&slow, &[(0.0, bench.probe.duration, Speed::Normal)], &[], "slow.mp4").unwrap();
    assert!(started.elapsed().as_secs_f64() > 2.0, "{:?}", started.elapsed());
    let made = crate::media::probe(&out).unwrap();
    assert!((made.duration - 3.0).abs() < 0.1, "{made:?}");
}

#[test]
fn zoom_magnifies_the_chosen_spot_and_lets_go() {
    use crate::effects::Zoom;
    let source = "color=c=black:size=640x360:rate=30:duration=4,drawbox=x=440:y=80:w=80:h=40:color=white:t=fill";
    let Some(bench) = Bench::new("zoom", &["-f", "lavfi", "-i", source]) else { return };
    let zoom = Zoom { start: 1.0, end: 3.0, x: 0.75, y: 100.0 / 360.0, amount: 2.0, ease: 0.2 };
    let look = Look { effects: Effects { zooms: vec![zoom], ..Default::default() }, ..Default::default() };
    let s = ExportSettings { look, ..settings(Preset::High) };
    let white = |p: &Path, t: f64| {
        let f = picture(p, t, 640, 360);
        f.data().as_chunks::<4>().0.iter().filter(|px| px[0] > 128).count() as f64 / 3200.0
    };
    let (whole, _) = bench.run(&s, &[(0.0, 4.0, Speed::Normal)], &[], "whole.mp4").unwrap();
    let sizes = [0.5, 2.0, 3.5].map(|t| white(&whole, t));
    println!("white area {sizes:?}");
    assert!((sizes[0] - 1.0).abs() < 0.1 && (sizes[2] - 1.0).abs() < 0.1, "normal outside the zoom");
    assert!((sizes[1] - 4.0).abs() < 0.3, "twice as wide and tall in it");
    let made = crate::media::probe(&whole).unwrap();
    assert!((made.duration - 4.0).abs() < 0.1 && (made.fps - 30.0).abs() < 0.1, "{made:?}");
    let slow = [(0.5, 1.0, Speed::Normal), (1.0, 2.0, Speed::Half)];
    let (cut, _) = bench.run(&s, &slow, &[], "cut.mp4").unwrap();
    assert!((white(&cut, 0.25) - 1.0).abs() < 0.1 && (white(&cut, 1.8) - 4.0).abs() < 0.3, "it follows cuts and slow motion");
    let (fast, _) = bench.run(&s, &[(0.0, 4.0, Speed::Four)], &[], "fast.mp4").unwrap();
    let sizes = [0.1, 0.5, 0.9].map(|t| white(&fast, t));
    assert!(sizes[0] < 1.1 && (sizes[1] - 4.0).abs() < 0.3 && sizes[2] < 1.1, "and fast forward: {sizes:?}");
    let made = crate::media::probe(&fast).unwrap();
    assert!((made.duration - 1.0).abs() < 0.06 && (made.fps - 30.0).abs() < 0.1, "{made:?}");
}

#[test]
fn sound_and_picture_stay_together_after_fast_forward() {
    let flash = "color=c=black:s=320x180:r=30:d=8,drawbox=c=white:t=fill:enable='between(t,5,5.5)'";
    let beep = "aevalsrc='0.3*sin(2*PI*1000*t)*between(t,5,5.5)':s=48000:d=8";
    let Some(b) = Bench::new("together", &["-f", "lavfi", "-i", flash, "-f", "lavfi", "-i", beep]) else { return };
    let at = |segments: &Segments, from: f64, to: f64| {
        let (file, _) = b.run(&settings(Preset::High), segments, &[1.0], &format!("{}-{from}.mp4", segments.len())).unwrap();
        let (gap, middle) = (0.06, (from + to) / 2.0);
        for (t, bright) in [(from - gap, false), (from + gap, true), (to - gap, true), (to + gap, false)] {
            assert_eq!(brightness_at(&file, t, 100, 100) > 128, bright, "the flash at {t} of {segments:?}");
        }
        let (before, during, after) =
            (rms_db(&file, from - 0.3, from - gap), rms_db(&file, middle - 0.03, middle + 0.03), rms_db(&file, to + gap, to + 0.3));
        assert!(during > -20.0 && before < during - 25.0 && after < during - 25.0, "{before} {during} {after} in {segments:?}");
    };
    at(&[(0.0, 4.0, Speed::Four), (4.0, 8.0, Speed::Normal)], 2.0, 2.5);
    at(&[(0.0, 8.0, Speed::Double)], 2.5, 2.75);
    at(&[(0.0, 2.0, Speed::Double), (2.0, 4.0, Speed::Four), (4.5, 8.0, Speed::Normal)], 2.0, 2.5);
}

#[test]
fn talking_lowers_the_game_and_nothing_else() {
    let voice = "aevalsrc='0.2*sin(2*PI*300*t)*between(t,2,4)':s=48000:d=6";
    let args = [
        "-f",
        "lavfi",
        "-i",
        "color=c=black:size=320x180:rate=30:duration=6",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=1000:duration=6",
        "-f",
        "lavfi",
        "-i",
        voice,
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-map",
        "2:a",
    ];
    let Some(bench) = Bench::new("duck", &args) else { return };
    let whole = [(0.0, 6.0, Speed::Normal)];
    let game = |p: &Path, a: f64, b: f64| {
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-nostats", "-i"])
            .arg(p)
            .args(["-af", &format!("atrim=start={a}:end={b},highpass=f=900,highpass=f=900,astats=metadata=0:measure_overall=RMS_level:measure_perchannel=none")])
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stderr).into_owned();
        text.lines().filter_map(|l| l.split("RMS level dB:").nth(1)).next_back().and_then(|v| v.trim().parse::<f64>().ok()).unwrap()
    };
    for amount_db in [6, 12, 24] {
        let how = Ducking { amount_db, ..Default::default() };
        let duck = Duck::between(&how, vec![1], vec![0]);
        assert!(duck.is_some() && Duck::between(&how, vec![], vec![0]).is_none());
        let s = ExportSettings { look: Look { duck, ..Default::default() }, ..settings(Preset::High) };
        let (out, _) = bench.run(&s, &whole, &[1.0, 1.0], &format!("duck{amount_db}.mp4")).unwrap();
        let (quiet, talking, after) = (game(&out, 0.5, 1.5), game(&out, 2.6, 3.8), game(&out, 5.2, 5.9));
        println!("{amount_db} dB: {quiet:.1} then {talking:.1} then {after:.1}");
        let dip = quiet - talking;
        assert!(dip > f64::from(amount_db) * 0.6 && dip < f64::from(amount_db) + 1.5, "{amount_db} dB asked, {dip:.1} dB given");
        assert!((after - quiet).abs() < 1.5, "the game comes back");
        assert!((crate::media::probe(&out).unwrap().duration - 6.0).abs() < 0.15, "and the clip keeps its length");
        let (muted, _) = bench.run(&s, &whole, &[1.0, 0.0], &format!("muted{amount_db}.mp4")).unwrap();
        assert!((game(&muted, 2.6, 3.8) - quiet).abs() < 1.0, "a muted voice lowers nothing");
    }
}

#[test]
fn gifs_play_at_the_chosen_size_and_fit_the_limit() {
    let source = "testsrc2=size=640x360:rate=60:duration=3";
    let Some(bench) = Bench::new("gif", &["-f", "lavfi", "-i", source]) else { return };
    let segments = [(0.5, 1.5, Speed::Normal), (2.0, 3.0, Speed::Normal)];
    for dither in GifDither::ALL {
        let gif = GifSettings { width: 320, fps: 10, dither, limit_mb: 0, ..Default::default() };
        let s = ExportSettings { gif: Some(gif), ..settings(Preset::High) };
        let (out, size) = bench.run(&s, &segments, &[], &format!("{dither:?}.gif")).unwrap();
        let made = crate::media::probe(&out).unwrap();
        println!("{dither:?}: {size} bytes {made:?}");
        assert_eq!((made.vcodec.as_str(), made.width, made.height), ("gif", 320, 180));
        assert!((made.duration - 2.0).abs() < 0.15 && (made.fps - 10.0).abs() < 0.5);
    }
    let noisy = Bench::new("gif-limit", &["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=3,noise=alls=40:allf=t"]).unwrap();
    let gif = GifSettings { width: 480, fps: 20, limit_mb: 5, ..Default::default() };
    let (out, size) =
        noisy.run(&ExportSettings { gif: Some(gif), ..settings(Preset::High) }, &[(0.0, 3.0, Speed::Normal)], &[], "fit.gif").unwrap();
    let made = crate::media::probe(&out).unwrap();
    println!("fitted: {size} bytes at {}x{}", made.width, made.height);
    assert!(size <= 5_000_000 && made.width < 480);
}

#[test]
fn hdr_clips_come_out_with_normal_brightness() {
    let Some(first) = Bench::new("hdr", &["-f", "lavfi", "-i", "color=c=gray:s=320x180:r=30:d=1"]) else { return };
    let dir = &first.dir;
    let pq = |nits: f64| {
        let y = (nits / 10000.0).powf(0.1593017578125);
        ((0.8359375 + 18.8515625 * y) / (1.0 + 18.6875 * y)).powf(78.84375)
    };
    let bright = |file: &Path| {
        let p = crate::media::probe(file).unwrap();
        let f = crate::media::frame_at(file, 0.4, 160, &p).unwrap();
        let at = |x: usize| f64::from(f.data()[(f.h / 2 * f.w + x) * 4 + 1]);
        [at(20), at(60), at(100), at(140)]
    };
    let levels = [50.0, 100.0, 300.0, 900.0].map(|n| (64.0 + 876.0 * pq(n)).round());
    let bars = format!(
        "nullsrc=s=320x180:r=30:d=1,format=yuv420p10le,geq=lum='if(lt(X,80),{},if(lt(X,160),{},if(lt(X,240),{},{})))':cb=512:cr=512,\
         setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc:range=limited",
        levels[0], levels[1], levels[2], levels[3]
    );
    for (white, name) in [(203, "usual.mp4"), (400, "bright.mp4")] {
        let src = dir.join(name);
        let made = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &bars])
            .args(["-c:v", "libx265", "-preset", "ultrafast", "-crf", "8", "-x265-params", "log-level=error", "-pix_fmt", "yuv420p10le"])
            .args(["-metadata", &format!("comment=MimiClip white {white}")])
            .arg(&src)
            .status()
            .unwrap();
        assert!(made.success());
        let probe = crate::media::probe(&src).unwrap();
        assert_eq!(probe.hdr, Some(white), "the clip says how bright white was");
        let srgb = |v: f64| 255.0 * if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        let shown = bright(&src);
        for (i, nits) in [50.0, 100.0].into_iter().enumerate() {
            let want = srgb(nits / f64::from(white));
            assert!((shown[i] - want).abs() < 4.0, "{nits} nits with white at {white}: {} instead of {want:.0}", shown[i]);
        }
        assert!(shown[1] < shown[2] && shown[2] < shown[3] && shown[3] >= 235.0, "highlights keep their order: {shown:?}");

        let bench = Bench { dir: dir.clone(), size: std::fs::metadata(&src).unwrap().len(), src, probe };
        let segments = [(0.0, 1.0, Speed::Normal)];
        let s = ExportSettings { fps: Fps::F30, ..settings(Preset::High) };
        let (out, _) = bench.run(&s, &segments, &[], &format!("normal-{name}")).unwrap();
        assert_eq!(crate::media::probe(&out).unwrap().hdr, None);
        let exported = bright(&out);
        assert!(exported.iter().zip(shown).all(|(a, b)| (a - b).abs() < 5.0), "export {exported:?}, preview {shown:?}");

        let keep = ExportSettings { keep_hdr: true, codec: Codec::Hevc, ..s };
        assert!(keep.keeps_hdr(&bench.probe));
        let plan = plan(&keep, &bench.probe, bench.size, &segments, &[], 1.0);
        let out = dir.join(format!("hdr-{name}"));
        let x265 = Encoder::candidate("libx265", Codec::Hevc, encoders::Api::Software, None);
        let input = JobInput {
            src: bench.src.clone(),
            out: out.clone(),
            plan,
            segments: segments.to_vec(),
            volumes: vec![],
            encoder: Some(x265),
            fallback: None,
        };
        run_job(input).unwrap();
        assert_eq!(crate::media::probe(&out).unwrap().hdr, Some(white), "HDR and its brightness stay");
        assert!(bright(&out).iter().zip(shown).all(|(a, b)| (a - b).abs() < 5.0));
        std::mem::forget(bench);
    }
    assert!(!ExportSettings { keep_hdr: true, codec: Codec::H264, ..settings(Preset::High) }.keeps_hdr(&first.probe));
}

#[test]
fn buttons_show_when_they_were_pressed() {
    use crate::config::PressLook;
    use crate::presses::{PressLog, mask};
    let Some(b) = Bench::new("buttons", &["-f", "lavfi", "-i", "color=c=black:s=640x360:r=30:d=6"]) else { return };
    let w = mask(&["W".into()]);
    let log = PressLog { shown: w, moments: vec![(0, 0, 0), (1000, w, 0), (2000, 0, 0), (4500, w, 0)] };
    let look = PressLook { x: 0.0, y: 0.0, size: 0.5, opacity: 1.0, pressed: [0, 255, 0], key: [255, 0, 0], ..Default::default() };
    let presses = PressLayer { log: Arc::new(log), look };
    let s = ExportSettings { look: Look { presses: Some(presses), ..Look::default() }, ..settings(Preset::High) };
    let seen = |file: &Path, t: f64| {
        let f = crate::media::frame_at(file, t, 640, &crate::media::probe(file).unwrap()).unwrap();
        let at = |x: usize, y: usize| [0, 1, 2].map(|c| f.data()[(y * f.w + x) * 4 + c]);
        assert!(at(600, 340).iter().all(|c| *c < 40), "only the corner has buttons");
        let c = at(30, 30);
        (c[1] > 150 && c[0] < 100, c[0] > 90 && c[1] < 60)
    };
    let (whole, _) = b.run(&s, &[(0.0, 6.0, Speed::Normal)], &[], "whole.mp4").unwrap();
    for (t, down) in [(0.5, false), (1.5, true), (2.5, false), (5.0, true)] {
        assert_eq!(seen(&whole, t), (down, !down), "at {t}");
    }
    let (cut, _) = b.run(&s, &[(1.2, 1.8, Speed::Normal), (4.0, 6.0, Speed::Half)], &[], "cut.mp4").unwrap();
    for (t, down) in [(0.3, true), (0.9, false), (2.4, true)] {
        assert_eq!(seen(&cut, t), (down, !down), "after cutting, at {t}");
    }
    let (fast, _) = b.run(&s, &[(0.0, 6.0, Speed::Double)], &[], "fast.mp4").unwrap();
    for (t, down) in [(0.3, false), (0.75, true), (1.6, false), (2.6, true)] {
        assert_eq!(seen(&fast, t), (down, !down), "twice as fast, at {t}");
    }
    let gif = GifSettings { width: 320, fps: 10, ..GifSettings::default() };
    let g = ExportSettings { gif: Some(gif), ..s };
    let (gif, _) = b.run(&g, &[(1.0, 2.0, Speed::Normal)], &[], "buttons.gif").unwrap();
    assert!(gif.is_file());
    let left = std::fs::read_dir(crate::config::cache_dir()).unwrap().flatten().filter(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        n.contains("buttons") && n.contains(&std::process::id().to_string()) && n.ends_with(".mkv")
    });
    assert_eq!(left.count(), 0, "the drawn layer is cleaned up");
}

#[test]
fn captions_show_while_they_are_said() {
    use crate::captions::{Captions, Line};
    use crate::config::{Behind, CaptionLook};
    let Some(b) = Bench::new("captions", &["-f", "lavfi", "-i", "color=c=black:s=640x360:r=30:d=6"]) else { return };
    let line = |start, end, text: &str, friend| Line { start, end, text: text.into(), friend };
    let look = CaptionLook { mine: [0, 255, 0], friends: [255, 0, 0], behind: Behind::Nothing, size: 0.12, ..Default::default() };
    let lines = vec![line(1.0, 2.0, "HELLO", false), line(1.5, 3.0, "THERE", true), line(4.5, 5.0, "BYE", false)];
    let captions = Captions { look, lines, show: true };
    let s = ExportSettings { look: Look { captions: Some(captions.clone()), ..Look::default() }, ..settings(Preset::High) };
    let seen = |file: &Path, t: f64| {
        let probe = crate::media::probe(file).unwrap();
        let f = crate::media::frame_at(file, t, probe.width, &probe).unwrap();
        let middle = |of: usize, not: usize| {
            let rows: Vec<usize> =
                f.data().as_chunks::<4>().0.iter().enumerate().filter(|(_, c)| c[of] > 130 && c[not] < 90).map(|(i, _)| i / f.w).collect();
            (rows.len() > 60).then(|| rows.iter().sum::<usize>() as f32 / rows.len() as f32 / f.h as f32)
        };
        (middle(1, 0), middle(0, 1))
    };
    let (whole, _) = b.run(&s, &[(0.0, 6.0, Speed::Normal)], &[], "whole.mp4").unwrap();
    for (t, mine, friend) in [
        (0.5, false, false),
        (0.95, false, false),
        (1.05, true, false),
        (1.7, true, true),
        (2.5, false, true),
        (3.5, false, false),
        (4.7, true, false),
    ] {
        let (m, f) = seen(&whole, t);
        assert_eq!((m.is_some(), f.is_some()), (mine, friend), "at {t}");
    }
    let (mine, friend) = seen(&whole, 1.7);
    assert!(friend.unwrap() + 0.1 < mine.unwrap() && (0.8..0.93).contains(&mine.unwrap()), "one above the other: {friend:?} {mine:?}");
    let (cut, _) = b.run(&s, &[(1.1, 1.4, Speed::Normal), (4.0, 6.0, Speed::Half)], &[], "cut.mp4").unwrap();
    for (t, mine) in [(0.1, true), (0.5, false), (1.2, false), (1.45, true), (2.2, true), (2.4, false)] {
        assert_eq!(seen(&cut, t).0.is_some(), mine, "after cutting, at {t}");
    }
    let mut tall = s.clone();
    tall.look.crop = Some(0.5);
    let (tall, _) = b.run(&tall, &[(0.5, 2.0, Speed::Normal)], &[], "tall.mp4").unwrap();
    assert!((0.66..0.74).contains(&seen(&tall, 0.8).0.unwrap()), "higher up in a vertical video");
    let g = ExportSettings { gif: Some(GifSettings { width: 320, fps: 10, ..GifSettings::default() }), ..s.clone() };
    let (gif, _) = b.run(&g, &[(0.0, 2.0, Speed::Normal)], &[], "captions.gif").unwrap();
    assert!(seen(&gif, 1.35).0.is_some() && seen(&gif, 0.5).0.is_none());
    let left = std::fs::read_dir(crate::config::cache_dir()).unwrap().flatten();
    let ours = format!("captions-{}-", std::process::id());
    assert_eq!(left.filter(|e| e.file_name().to_string_lossy().starts_with(&ours)).count(), 0, "the drawn pictures are cleaned up");

    let hidden = Look { captions: Some(Captions { show: false, ..captions.clone() }), ..Look::default() };
    assert!(hidden.is_plain() && !s.look.is_plain(), "captions that are switched off don't cost a new encode");
}

#[test]
#[ignore]
fn pictures_of_captions_to_look_at() {
    use crate::captions::{Captions, Line};
    use crate::config::{Behind, CaptionLook};
    let Ok(out) = std::env::var("MIMICLIP_PICTURES") else { return };
    let source = "testsrc2=size=1920x1080:rate=30:duration=2,gblur=sigma=12,eq=saturation=0.6:brightness=-0.05";
    let Some(b) = Bench::new("captions-look", &["-f", "lavfi", "-i", source]) else { return };
    let line = |text: &str, friend| Line { start: 0.0, end: 2.0, text: text.into(), friend };
    let lines = vec![
        line("Okay, I'm going in behind the smoke, cover me while I plant the bomb over here", false),
        line("Go go go, he's one shot! 你好 すごい Привет", true),
    ];
    for (name, crop, behind, capitals) in [
        ("wide", None, Behind::Outline, false),
        ("tall", Some(0.5), Behind::Outline, false),
        ("box", None, Behind::Box, false),
        ("capitals", Some(0.5), Behind::Box, true),
    ] {
        let captions = Captions { look: CaptionLook { behind, capitals, ..Default::default() }, lines: lines.clone(), show: true };
        let s = ExportSettings { look: Look { captions: Some(captions), crop, ..Look::default() }, ..settings(Preset::High) };
        let (file, _) = b.run(&s, &[(0.0, 2.0, Speed::Normal)], &[], &format!("{name}.mp4")).unwrap();
        let probe = crate::media::probe(&file).unwrap();
        let f = crate::media::frame_at(&file, 1.0, probe.width, &probe).unwrap();
        image::save_buffer(Path::new(&out).join(format!("{name}.png")), f.data(), f.w as u32, f.h as u32, image::ColorType::Rgba8).unwrap();
    }
}

#[test]
fn cuts_far_apart_show_the_right_moments() {
    use crate::media::Speed;
    let dir = tempfile_dir("far-apart");
    let src = dir.join("steps.mp4");
    let made = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "color=black:size=320x180:rate=30:duration=20,geq=lum='16+T*10':cb=128:cr=128"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=20"])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "10", "-pix_fmt", "yuv420p", "-g", "150", "-c:a", "aac"])
        .arg(&src)
        .status()
        .unwrap();
    assert!(made.success());
    let probe = crate::media::probe(&src).unwrap();
    let segments = vec![(1.0, 2.0, Speed::Normal), (18.0, 19.0, Speed::Normal)];
    let plan = plan(&settings(Preset::High), &probe, 1, &segments, &[1.0], 1.0);
    let out = dir.join("out.mp4");
    let input = JobInput { src, out: out.clone(), plan, segments, volumes: vec![1.0], encoder: x264(), fallback: None };
    run_job(input).unwrap();
    let made = crate::media::probe(&out).unwrap();
    assert!((made.duration - 2.0).abs() < 0.1 && made.audio_streams == 1, "{}", made.duration);
    let level = |t: f64| f64::from(crate::media::frame_at(&out, t, 320, &made).unwrap().data()[0]);
    let expected = |t: f64| t * 10.0 * 255.0 / 219.0;
    for (at, from) in [(0.5, 1.5), (0.9, 1.9), (1.1, 18.1), (1.5, 18.5)] {
        assert!((level(at) - expected(from)).abs() < 6.0, "{at} s shows {} instead of {}", level(at), expected(from));
    }
    let _ = std::fs::remove_dir_all(dir);
}

fn tempfile_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mimiclip-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_lossless_cut_keeps_the_names_of_its_tracks() {
    let tone = ["-f", "lavfi", "-i", "sine=frequency=440:duration=4"];
    let video = ["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=4"];
    let names = ["-map", "0:v", "-map", "1:a", "-map", "2:a", "-metadata:s:a:0", "title=Game", "-metadata:s:a:1", "title=Mic"];
    let Some(bench) = Bench::new("names", &[&video[..], &tone, &tone, &names].concat()) else { return };
    assert!(bench.probe.names_are(&["Game", "Mic"]), "{:?}", bench.probe);
    let (segments, volumes) = (vec![(0.0, 2.0, Speed::Normal)], vec![1.0, 1.0]);
    let plan = plan(&settings(Preset::Original), &bench.probe, bench.size, &segments, &volumes, 1.0);
    assert!(plan.copy);
    let out = bench.dir.join("cut.mp4");
    run_job(JobInput { src: bench.src.clone(), out: out.clone(), plan, segments, volumes, encoder: None, fallback: None }).unwrap();
    let cut = crate::media::probe(&out).unwrap();
    assert!((cut.duration - 2.0).abs() < 0.2, "{}", cut.duration);
    assert!(cut.names_are(&["Game", "Mic"]), "{cut:?}");
}
