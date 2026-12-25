use super::*;
use crate::encoders::Api;
use crate::hold::Hold;
use crate::library::{ClipMeta, TEST_TRASH};
use std::process::Command;
use std::time::Duration;

struct Bench(PathBuf);

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Bench {
    fn new(name: &str) -> Bench {
        let dir = std::env::temp_dir().join(format!("mimiclip-shrink-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Bench(dir)
    }

    fn clip(&self, name: &str, picture: &str, how: &[&str]) -> Clip {
        let path = self.0.join(name);
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", picture]);
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=880:sample_rate=48000",
        ]);
        cmd.args(["-map", "0:v", "-map", "1:a", "-map", "2:a", "-metadata:s:a:0", "title=Game", "-metadata:s:a:1", "title=Mic"]);
        cmd.args(["-metadata", "title=Ace", "-c:a", "aac", "-t", "3"]).args(how).arg(&path);
        assert!(cmd.status().unwrap().success());
        let day = SystemTime::now() - Duration::from_secs(40 * 86400);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(day).unwrap();
        self.read(&path)
    }

    fn noisy(&self, name: &str) -> Clip {
        let how = ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-b:v", "40M", "-metadata"];
        self.clip(
            name,
            "testsrc2=s=1280x720:r=60,noise=alls=50:allf=t",
            &[&how[..], &["description=Recorded with MimiClip at 60 fps"]].concat(),
        )
    }

    fn read(&self, path: &Path) -> Clip {
        let (size, modified) = look(path).unwrap();
        let meta = ClipMeta { probe: media::probe(path), ..Default::default() };
        Clip { path: path.into(), size, modified, is_export: false, is_shot: false, dims: None, meta }
    }

    fn files(&self) -> Vec<String> {
        let mut all: Vec<_> = std::fs::read_dir(&self.0).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).collect();
        all.sort();
        all
    }
}

fn software(name: &str, codec: Codec) -> Encoder {
    Encoder::candidate(name, codec, Api::Software, None)
}

fn order(clip: &Clip, mbps: u32) -> Order {
    let list = [software("libx264", Codec::H264)];
    Order::new(clip, goal(clip, mbps, Some(&list)).expect("something to gain"), &list, "auto").unwrap()
}

fn wait(job: &Job) -> Result<(PathBuf, u64), String> {
    loop {
        if let Some(r) = job.status.hold().done.clone() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn made(order: Order) -> Result<(PathBuf, u64), String> {
    wait(&start(order, eframe::egui::Context::default()))
}

#[test]
fn an_old_clip_gets_smaller_and_loses_nothing() {
    let bench = Bench::new("whole");
    for name in ["Ace.mp4", "Ace.mkv"] {
        let clip = bench.noisy(name);
        let was = clip.meta.probe.clone().unwrap();
        assert_eq!((was.only_changes, was.audio_titles.join(" ")), (name == "Ace.mp4", "Game Mic".into()));
        let whole = std::fs::read(&clip.path).unwrap();
        let (path, bytes) = made(order(&clip, 8)).unwrap();
        assert_eq!((path.as_path(), bytes), (clip.path.as_path(), std::fs::metadata(&clip.path).unwrap().len()));
        assert!(bytes < clip.size / 2, "{bytes} of {}", clip.size);
        let now = bench.read(&path);
        assert_eq!(now.modified, clip.modified, "it stays where it was in the list");
        let p = now.meta.probe.unwrap();
        assert_eq!((p.width, p.height, p.fps), (1280, 720, 60.0));
        assert_eq!((p.audio_streams, p.audio_titles, p.only_changes), (2, was.audio_titles, false));
        assert!((p.duration - was.duration).abs() < 0.1, "{} and {}", p.duration, was.duration);
        let original = bench.0.join(TEST_TRASH).join(name.replace("Ace", "Ace (original)"));
        assert!(std::fs::read(original).unwrap() == whole, "the original is in the trash, as it was");
    }
    assert_eq!(bench.files(), [TEST_TRASH, "Ace.mkv", "Ace.mp4"]);
}

#[test]
fn when_something_goes_wrong_the_clip_stays_as_it_was() {
    let bench = Bench::new("wrong");
    let clip = bench.noisy("Ace.mp4");
    let whole = std::fs::read(&clip.path).unwrap();
    let same = |why: &str| {
        assert_eq!(bench.files(), ["Ace.mp4"], "{why}");
        assert!(std::fs::read(&clip.path).unwrap() == whole && look(&clip.path).unwrap() == (clip.size, clip.modified), "{why}");
    };
    let full = made(Order { bin: |_| Err("the trash is full".into()), ..order(&clip, 8) });
    assert!(full.unwrap_err().contains("the trash is full"));
    same("no trash");
    let broken = made(Order { encoder: software("libnothing", Codec::H264), fallback: None, ..order(&clip, 8) });
    assert!(broken.is_err());
    same("no encoder");
    let job = start(order(&clip, 8), eframe::egui::Context::default());
    job.cancel();
    assert!(wait(&job).is_err());
    same("stopped");
    let pointless = Goal { kbps: 60_000, ..order(&clip, 8).goal };
    assert_eq!(made(Order { goal: pointless, ..order(&clip, 8) }), Ok((clip.path.clone(), clip.size)));
    same("nothing gained");
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let open = std::fs::File::options().read(true).share_mode(1).open(&clip.path).unwrap();
        assert!(made(order(&clip, 8)).unwrap_err().contains("being used"));
        drop(open);
        same("open in a player");
    }
}

#[test]
fn a_spare_encoder_takes_over() {
    let bench = Bench::new("spare");
    let clip = bench.noisy("Ace.mp4");
    let spare = Order { encoder: software("libnothing", Codec::H264), fallback: Some(software("libx264", Codec::H264)), ..order(&clip, 8) };
    assert!(made(spare).unwrap().1 < clip.size / 2);
}

#[test]
fn hdr_clips_stay_hdr() {
    let bench = Bench::new("hdr");
    let picture = "testsrc2=s=640x360:r=60,noise=alls=60:allf=t,format=yuv420p10le,\
                   setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc:range=limited";
    let how = ["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "log-level=error:bitrate=30000", "-metadata"];
    let clip = bench.clip("Night.mp4", picture, &[&how[..], &["comment=MimiClip white 320"]].concat());
    assert_eq!(clip.meta.probe.as_ref().unwrap().hdr, Some(320));
    let list = [software("libx264", Codec::H264), software("libx265", Codec::Hevc)];
    assert_eq!(goal(&clip, 8, Some(&list[..1])), None, "without the right encoder it stays as it is");
    let to = goal(&clip, 8, Some(&list)).unwrap();
    let (path, bytes) = made(Order::new(&clip, to, &list, "auto").unwrap()).unwrap();
    assert!(bytes < clip.size / 2);
    let now = bench.read(&path).meta.probe.unwrap();
    assert_eq!((now.hdr, now.vcodec.as_str()), (Some(320), "hevc"));
}

#[test]
fn only_clips_that_gain_something_are_picked() {
    let probe =
        Probe { width: 2560, height: 1440, fps: 60.0, duration: 60.0, vcodec: "h264".into(), audio_streams: 2, ..Default::default() };
    let clip = |name: &str, mb: u64, probe: &Probe| Clip {
        path: name.into(),
        size: mb * 1_000_000,
        modified: SystemTime::now(),
        is_export: false,
        is_shot: false,
        dims: None,
        meta: ClipMeta { probe: Some(probe.clone()), ..Default::default() },
    };
    let list = [software("libx264", Codec::H264), software("libx265", Codec::Hevc)];
    let shape = |c: &Clip, mbps| goal(c, mbps, Some(&list)).map(|g| (g.size, g.fps.round(), g.codec));
    let usual = clip("a.mp4", 300, &probe);
    assert_eq!(shape(&usual, 8), Some(((1920, 1080), 60.0, Codec::H264)));
    assert_eq!(shape(&usual, 5), Some(((1280, 720), 60.0, Codec::H264)));
    let bytes = goal(&usual, 8, None).unwrap().bytes;
    assert!((60_000_000..65_000_000).contains(&bytes), "about 1 MB a second: {bytes}");
    let modern = clip("a.mp4", 300, &Probe { vcodec: "hevc".into(), fps: 144.0, ..probe.clone() });
    assert_eq!(shape(&modern, 8), Some(((2560, 1440), 60.0, Codec::Hevc)));
    assert_eq!(goal(&modern, 8, Some(&list[..1])).unwrap().codec, Codec::H264);
    assert_eq!(goal(&usual, 8, Some(&[])), None);
    assert_eq!(shape(&clip("a.mp4", 80, &probe), 8), None, "it's small already");
    assert_eq!(shape(&clip("a.webm", 300, &probe), 8), None);
    assert_eq!(shape(&clip("a.gif", 300, &probe), 8), None);
    let done = |before| Clip { meta: ClipMeta { shrunk: Some(before), ..usual.meta.clone() }, ..usual.clone() };
    assert_eq!((shape(&done(8), 8), shape(&done(5), 8)), (None, None), "once is enough");
    assert!(shape(&done(8), 5).is_some(), "unless it should be smaller still");
}
