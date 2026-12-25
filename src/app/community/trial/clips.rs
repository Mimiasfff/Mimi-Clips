use super::*;

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn shouts_are_noticed_in_every_game() {
    use crate::config::{Act, TrackKind};
    use crate::loud::made_up_voice as voice;
    let mut s = Screen::open();
    s.click("Settings");
    s.tab("Automatic clips");
    s.click_a(Role::Switch, "Turn on automatic clips");
    s.click_a(Role::Switch, "Notice when someone shouts or laughs out loud");
    s.sees("When it gets loud");
    assert!(s.app.cfg.moments.loud.on && s.app.cfg.moments.loud.act == Act::Clip);
    s.app.cfg.moments.after = 1;
    s.app.rec.pretend(true);
    s.run(2);
    let ears = s.app.rec.ears.clone();
    let says = |secs, db| ears.listen(&voice(secs, db), &[TrackKind::Mic]);
    says(2.0, -34.0);
    s.sees("Getting to know how loud people normally talk");
    says(30.0, -34.0);
    s.sees("Past the white line counts as loud");
    s.run(3);
    assert!(s.app.marks.is_empty(), "talking is only talking");

    says(1.0, -16.0);
    s.run(3);
    assert!(s.app.marks.is_empty() && !s.app.moments.is_waiting(), "no game is open");
    s.app.games.pretend(Some("Some Game"));
    says(20.0, -34.0);
    says(1.0, -16.0);
    s.until("a clip that waits", |s| s.app.moments.is_waiting());
    assert_eq!(s.app.marks.len(), 1);
    says(1.0, -16.0);
    s.run(3);
    assert_eq!(s.app.marks.len(), 1, "one shout is one moment");
    s.until("the clip to be saved", |s| !s.app.moments.is_waiting());
    says(5.0, -34.0);
    says(1.0, -16.0);
    s.run(3);
    assert!(s.app.marks.len() == 1 && !s.app.moments.is_waiting(), "it rests for a while");

    s.reach("Mark it");
    s.app.cfg.moments.loud.gap = 0;
    says(20.0, -34.0);
    says(1.0, -16.0);
    s.until("a marker", |s| s.app.marks.len() == 2);
    assert!(!s.app.moments.is_waiting(), "only a marker");
    s.click_a(Role::Switch, "My microphone");
    s.run(3);
    says(20.0, -34.0);
    says(1.0, -10.0);
    s.run(3);
    assert_eq!(s.app.marks.len(), 2, "it doesn't listen to the microphone any more");
    s.app.rec.pretend(false);
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn captions_are_written_changed_and_posted() {
    use crate::captions::{Captions, sidecar};
    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let session = open.join("cap", &"ef".repeat(32)).unwrap();
    session.store().unwrap();
    let cap = session.client();
    let mine = || cap.get::<Page>("/v1/feed?from=me").unwrap().posts;
    let (shelf, _) = crate::net::tests::pretend(|_, to| crate::net::tests::reply(to, "200 OK", "not a model"));
    crate::speech::pretend_shelf(&shelf);
    let model = crate::speech::Model::Quick;

    let mut s = Screen::open();
    s.until("the clip", |s| s.app.lib.clips.iter().any(|c| c.meta.probe.is_some()));
    let clip = |s: &Screen| s.app.lib.clips[0].clone();
    let talking = clip(&s);
    let ctx = s.ctx.clone();
    let texts =
        |s: &Screen| -> Vec<(String, bool)> { s.app.editor.as_ref().unwrap().lines().iter().map(|l| (l.text.clone(), l.friend)).collect() };
    let owned = |list: &[(&str, bool)]| list.iter().map(|(t, f)| (t.to_string(), *f)).collect::<Vec<_>>();
    s.floor = 700.0;

    s.app.open_editor(&talking, &ctx);
    s.reach("Write captions");
    s.sees("MimiClip needs a speech model once: 56.9 MB from huggingface.co");
    assert!(!model.is_here(), "nothing is fetched without asking");
    s.reach("Not now");
    s.gone("Not now");
    s.reach("Write captions");
    s.reach("Download (56.9 MB)");
    s.sees("What arrived wasn't the right file, so it was thrown away. Try again.");
    assert!(!model.is_here());
    crate::speech::stand_in(&model.path());
    s.until("captions", |s| !s.app.editor.as_ref().unwrap().lines().is_empty());
    let (hello, crazy) = ("Hello there, how are you?", "That was crazy!");
    let both = [(hello, false), (hello, true), (crazy, false), (crazy, true)];
    let mut heard = texts(&s);
    heard.sort();
    let mut expected = owned(&both);
    expected.sort();
    assert_eq!(heard, expected, "both voices, each on its own track");
    s.sees("Show them on the video");
    s.until("the file next to the clip", |_| sidecar(&talking.path).is_file());
    s.until("the clip to know", |s| clip(s).meta.captions);

    let first = |s: &Screen| s.nearest(|l, _, role| l == "Caption" && role == Role::TextInput);
    s.until("the list", |s| first(s).is_some());
    s.scroll_to(first);
    let top = |s: &Screen| s.seen.iter().filter(|x| x.0 == "Caption").map(|x| x.1).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    let r = top(&s);
    s.press(r.left_center() + Vec2::new(12.0, 0.0), egui::PointerButton::Primary);
    s.sees("A friend says this");
    s.write("Hi everyone!");
    assert_eq!(texts(&s)[0].0, "Hi everyone!");
    s.key(egui::Key::Escape, egui::Modifiers::NONE);
    s.until("the new words on the PC", |_| Captions::read(&talking.path).is_some_and(|c| c.lines[0].text == "Hi everyone!"));
    s.key(egui::Key::Z, egui::Modifiers { ctrl: true, command: true, ..Default::default() });
    assert_eq!(texts(&s)[0].0, hello, "undo brings the words back");
    s.key(egui::Key::Y, egui::Modifiers { ctrl: true, command: true, ..Default::default() });
    assert_eq!(texts(&s)[0].0, "Hi everyone!");
    s.click("‹  Clips");
    assert!(s.app.editor.is_none());
    s.app.open_editor(&talking, &ctx);
    s.run(3);
    assert_eq!(texts(&s)[0].0, "Hi everyone!", "they're still there");
    s.click("‹  Clips");

    let with = clip(&s);
    s.app.share_clip(&with);
    s.sees("This clip has captions, so a copy with them on it goes instead.");
    s.click("Post");
    s.until_told("the post", || mine().len() == 1);
    let sent = mine().remove(0).file.unwrap();
    assert!(sent.size != with.size && (sent.secs - 6.0).abs() < 0.3, "a copy with captions went up");

    s.app.open_editor(&with, &ctx);
    s.reach("Remove all");
    s.until("no captions", |s| s.app.editor.as_ref().unwrap().lines().is_empty());
    s.until("no file either", |_| !sidecar(&with.path).exists());
    assert!(!clip(&s).meta.captions);
    s.reach("Type them myself");
    s.until("one empty caption", |s| s.app.editor.as_ref().unwrap().lines().len() == 1);
    s.run(6);
    for letter in "By hand".chars() {
        s.pass(vec![egui::Event::Text(letter.into())]);
    }
    assert_eq!(texts(&s), owned(&[("By hand", false)]));
    s.app.shutdown();
    assert_eq!(Captions::read(&with.path).unwrap().lines[0].text, "By hand", "closing the app while typing keeps the words");
}

pub(super) fn film(dir: &Path, name: &str, picture: &str, sound: &[f32]) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let (raw, out) = (dir.join(format!("{name}.f32")), dir.join(format!("{name}.mp4")));
    std::fs::write(&raw, sound.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
    let mut cmd = crate::process::command("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", picture, "-f", "f32le", "-ar", "8000", "-ac", "1", "-i"]);
    cmd.arg(&raw).args(["-t", &(sound.len() as f64 / 8000.0).to_string()]);
    cmd.args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-ar", "48000", "-c:a", "aac"]);
    assert!(cmd.arg(&out).status().unwrap().success(), "{name}");
    std::fs::remove_file(raw).unwrap();
    out
}

pub(super) fn middle_of(film: &Path, at: f64) -> [bool; 3] {
    let probe = crate::media::probe(film).unwrap();
    let f = crate::media::frame_at(film, at, probe.width, &probe).unwrap();
    let i = (f.h / 2 * f.w + f.w / 2) * 4;
    [f.data()[i] > 120, f.data()[i + 1] > 90, f.data()[i + 2] > 120]
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn all_angles_go_into_one_video() {
    let home = crate::desktop::profile().unwrap();
    let voices = crate::mix::hear::tests::talking(24.0, 77);
    let part = |from: f64, secs: f64| voices[(from * 8000.0) as usize..((from + secs) * 8000.0) as usize].to_vec();
    let mine = home.join("MimiClip");
    film(&mine, "Round win", "color=red:s=1280x720:r=30", &part(6.0, 12.0));
    film(&mine, "Another day", "color=blue:s=640x360:r=30", &crate::mix::hear::tests::talking(9.0, 5));
    let theirs = film(&home, "theirs", "color=green:s=960x720:r=60", &part(2.5, 14.0));
    crate::media::write_sound_to(Some(home.join("heard.wav")));

    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let session = open.join("mia", &key).unwrap();
    session.store().unwrap();
    let mia = session.client();
    let ana = open.join("ana", &key).unwrap().client();
    befriend(&ana, &mia);
    let to = mia.get::<Me>("/v1/me").unwrap().key;
    let file = ana.upload("clip", &theirs, &AtomicBool::new(false), &AtomicU64::new(0)).unwrap();
    ana.act("/v1/chat/send", json!({ "to": to, "text": "my view", "file": file })).unwrap();

    let mut s = Screen::open();
    s.until("both clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 2);
    let clip = |s: &Screen, name: &str| s.app.lib.clips.iter().find(|c| c.title() == name).unwrap().clone();
    let (win, ctx) = (clip(&s, "Round win"), s.ctx.clone());
    s.app.open_editor(&win, &ctx);
    s.reach("Add angles…");
    s.sees("What friends sent you or posted. The ones closest to your clip come first.");
    s.click("Clip from ana");
    s.until("two angles", |s| s.app.mix.page().lined_up().len() == 2);
    s.sees("Lined up by its sound");
    let all = s.app.mix.page().lined_up();
    assert_eq!((all[0].0.as_str(), all[1].0.as_str()), ("mia", "ana"), "the names are filled in");
    assert!((all[1].1 - 3.5).abs() < 0.05, "ana's clip began 3.5 s earlier: {}", all[1].1);

    s.floor = 700.0;
    s.reach("Later");
    s.sees("Moved by hand");
    s.reach("Earlier");
    assert!((s.app.mix.page().lined_up()[1].1 - all[1].1).abs() < 0.001);
    s.reach("One big");
    s.reach("Make it the big one");
    assert_eq!(s.app.mix.page().shown().0, 1);
    s.reach("In turns");
    let at = |s: &Screen| s.app.mix.page().now();
    let skip = |s: &mut Screen, n: u32| (0..n).for_each(|_| s.key(egui::Key::ArrowRight, egui::Modifiers::NONE));
    s.key(egui::Key::Home, egui::Modifiers::NONE);
    skip(&mut s, 4);
    s.click("2  ana");
    skip(&mut s, 4);
    s.key(egui::Key::Num1, egui::Modifiers::NONE);
    let turns = s.app.mix.page().shown().1;
    assert_eq!(turns.iter().map(|t| (t.0.round(), t.2)).collect::<Vec<_>>(), [(0.0, 0), (4.0, 1), (8.0, 0)]);
    s.key(egui::Key::Space, egui::Modifiers::NONE);
    s.until("it to play", |s| at(s).1 && at(s).0 > 8.4);
    s.key(egui::Key::Space, egui::Modifiers::NONE);
    assert!(!at(&s).1);

    s.within(60, "the encoders", |s| !s.app.encoders.is_empty());
    s.click("Make the video");
    s.within(90, "the video", |s| s.find("Open it").is_some());
    let done = clip(&s, "Round win (all angles)");
    let secs = crate::media::probe(&done.path).unwrap().duration;
    assert!((secs - 12.0).abs() < 0.2, "as long as my clip: {secs}");
    let shown = [2.0, 6.0, 10.0].map(|t| middle_of(&done.path, t));
    assert_eq!(shown, [[true, false, false], [false, true, false], [true, false, false]]);
    s.click("Open it");
    s.until("the new clip in the editor", |s| s.app.editor.as_ref().is_some_and(|e| e.clip.path == done.path));
    s.click("All angles");
    s.click("Close");
    s.gone("All angles");
    assert!(s.app.view == View::Library, "it's made, so it doesn't ask");

    s.until("the library", |s| s.find("Round win").is_some());
    let card = s.find("Round win").unwrap();
    s.press(card.center(), egui::PointerButton::Secondary);
    s.click("Add other angles…");
    s.click("My clips");
    s.click("Another day");
    s.click("Add it");
    s.sees("Couldn't hear the same sounds in both. Move it until it fits.");
    s.click("Close");
    s.sees("Close it without making the video?");
    s.click("Cancel");
    s.sees("All angles");
    s.click("Close");
    s.click("Close it");
    s.gone("All angles");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn clips_become_a_montage() {
    let home = crate::desktop::profile().unwrap();
    crate::media::write_sound_to(Some(home.join("heard.wav")));
    let (quiet, loud) = (vec![0.01; 8000], vec![0.6; 8000]);
    let sound =
        |secs: usize, bang: usize| (0..secs).flat_map(|i| if i == bang { loud.clone() } else { quiet.clone() }).collect::<Vec<f32>>();
    let films = [("One", "red", 8, 6), ("Two", "green", 6, 3), ("Three", "blue", 10, 2)];
    for (n, (name, colour, secs, bang)) in films.into_iter().enumerate() {
        let wave: Vec<f32> = sound(secs, bang).iter().enumerate().map(|(i, v)| v * (i as f32 * 0.4).sin()).collect();
        let path = film(&home.join("MimiClip"), name, &format!("color={colour}:s=1280x720:r=30"), &wave);
        let made = std::time::SystemTime::now() - Duration::from_secs(600 - n as u64 * 60);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(made).unwrap();
    }
    let song = film(&home, "song", "color=black:s=64x64:r=5", &sound(4, 9));
    let names = |s: &mut Screen| s.app.mix.montage().strip().into_iter().map(|p| p.0).collect::<Vec<_>>();
    let long = |s: &mut Screen| s.app.mix.montage().strip().into_iter().map(|p| p.2 - p.1).collect::<Vec<_>>();
    let near = |a: f64, b: f64| (a - b).abs() < 0.25;

    let mut s = Screen::open();
    s.until("the clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 3);
    s.app.selected = s.app.lib.clips.iter().map(|c| c.path.clone()).collect();
    s.click("Montage");
    s.sees("Clip 3: Three");
    assert!(s.app.selected.is_empty() && names(&mut s) == ["One", "Two", "Three"], "in the order they were recorded");
    let (one, two) = (s.find("Clip 1: One").unwrap(), s.find("Clip 2: Two").unwrap());
    s.drag(one.center(), two.right_center() - Vec2::new(12.0, 0.0));
    assert_eq!(names(&mut s), ["Two", "One", "Three"]);
    s.click("Oldest first");
    assert_eq!(names(&mut s), ["One", "Two", "Three"]);

    s.click("5 s");
    s.until("the loud parts", |s| {
        s.app.mix.montage().strip().iter().all(|p| near(p.2 - p.1, 5.0)) && near(s.app.mix.montage().strip()[2].1, 0.0)
    });
    let kept = s.app.mix.montage().strip();
    assert!(kept.iter().zip([6.5, 3.5, 2.5]).all(|(p, bang)| p.1 < bang && bang < p.2), "{kept:?}");
    s.click("Clip 2: Two");
    let bar = s.find("Which part of the clip is used").unwrap();
    let x = |t: f64| Pos2::new(bar.left() + (t / 6.0) as f32 * bar.width(), bar.center().y);
    s.drag(x(kept[1].2), x(kept[1].1 + 3.0));
    assert!(near(long(&mut s)[1], 3.0), "{:?}", long(&mut s));
    s.key(egui::Key::Z, egui::Modifiers::NONE);
    s.click("Clip 3: Three");
    s.key(egui::Key::Delete, egui::Modifiers::NONE);
    assert_eq!(names(&mut s), ["One", "Two"]);
    s.click("+ Add clips");
    s.click("Three");
    s.click("Add it");
    s.until("it to be shortened too", |s| s.app.mix.montage().strip().len() == 3 && near(long(s)[2], 5.0));

    s.floor = 700.0;
    let ctx = s.ctx.clone();
    s.app.mix.montage().sing(&home.join("MimiClip").join("nothing.mp3"), &ctx);
    s.sees("There's no sound in that file.");
    s.app.mix.montage().sing(&song, &ctx);
    s.sees("song · 0:04");
    s.reach("Fade to black");
    s.key(egui::Key::Home, egui::Modifiers::NONE);
    s.key(egui::Key::ArrowRight, egui::Modifiers { shift: true, ..Default::default() });
    s.key(egui::Key::ArrowLeft, egui::Modifiers::NONE);
    let now = |s: &mut Screen| s.app.mix.montage().now();
    assert!(near(now(&mut s).0, 4.0) && !now(&mut s).1);
    s.key(egui::Key::Space, egui::Modifiers::NONE);
    s.until("the second clip to play", |s| now(s).0 > 5.6);
    assert!(now(&mut s).1, "it goes on by itself");
    s.key(egui::Key::Space, egui::Modifiers::NONE);
    assert!(!now(&mut s).1);

    let before = s.app.mix.montage().strip();
    s.run(110);
    drop(s);
    let mut s = Screen::open();
    s.click("Montage");
    s.until("the draft", |s| s.app.mix.montage().strip() == before);
    s.sees("song · 0:04");
    s.within(60, "the encoders", |s| !s.app.encoders.is_empty());
    s.click("Make the montage");
    s.within(120, "the video", |s| s.find("Open it").is_some());
    let done = s.app.lib.clips.iter().find(|c| c.title() == "Montage").unwrap().clone();
    let probe = crate::media::probe(&done.path).unwrap();
    assert!(near(probe.duration, 13.0) && probe.audio_streams == 1, "{} s", probe.duration);
    let shown = [2.0, 6.5, 10.0].map(|t| middle_of(&done.path, t));
    assert_eq!(shown, [[true, false, false], [false, true, false], [false, false, true]]);
    s.click("Close");
    s.until("only the finished clip to be called that", |s| s.nearest(|l, r, _| l == "Montage" && r.left() < 200.0).is_none());
    assert!(s.app.view == View::Library);
    drop(s);
    assert!(!Screen::open().app.mix.has_montage(), "nothing is kept once it's closed");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn old_clips_get_smaller_in_a_quiet_moment() {
    let mine = crate::desktop::profile().unwrap().join("MimiClip").join("Counter-Strike 2");
    let noise: Vec<f32> = (0..32_000).map(|i| (i as f32 * 0.3).sin() * 0.2).collect();
    for (name, days) in [("Old one", 90), ("Older one", 120), ("Oldest one", 150), ("Loved one", 200), ("New one", 2)] {
        let path = film(&mine, name, "testsrc2=s=1280x720:r=60,noise=alls=70:allf=t", &noise);
        let made = std::time::SystemTime::now() - Duration::from_secs(days * 86400);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(made).unwrap();
    }
    let size = |name: &str| std::fs::metadata(mine.join(format!("{name}.mp4"))).unwrap().len();
    let before = ["Old one", "Older one", "Oldest one", "Loved one", "New one"].map(size);
    let trash = mine.join(crate::library::TEST_TRASH);

    let mut s = Screen::open();
    s.until("the clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 5);
    s.within(60, "the encoders", |s| s.app.enc_rx.is_none());
    let loved = mine.join("Loved one.mp4");
    s.app.lib.update_meta(&loved, |m| m.favorite = true);
    let first = mine.join("Oldest one.mp4");
    s.app.lib.update_meta(&first, |m| m.marks = vec![1.5]);
    s.click("Settings");
    s.tab("Clips & storage");
    s.sees("This would make 3 clips smaller and save about");
    s.run(40);
    assert!(s.app.shrink.shown().is_none() && !trash.exists(), "nothing happens until it's switched on");
    s.click_a(Role::Switch, "Make old clips smaller automatically");
    s.gone("New: Make old clips smaller");
    s.sees("3 clips to go");
    s.sees("It starts by itself a few minutes after you leave this page.");
    s.app.games.pretend(Some("Celeste"));
    s.sees("It waits until your game is closed.");
    s.reach("Start now");
    s.run(300);
    assert!(s.app.shrink.shown().is_none(), "not while a game is open");
    s.app.games.pretend(None);
    s.sees("It starts by itself");
    s.reach("Start now");
    s.until("the first one", |s| s.app.shrink.shown().is_some());
    s.sees("1 of 3 · Oldest one");
    s.app.games.pretend(Some("Celeste"));
    s.until("it to stop for the game", |s| s.app.shrink.shown().is_none());
    assert!(!trash.exists() && size("Oldest one") == before[2], "nothing is half done");
    s.app.games.pretend(None);
    s.sees("1 of 3 · Oldest one");
    s.reach("Stop");
    s.sees("Carry on");
    s.run(300);
    assert!(s.app.shrink.shown().is_none() && size("Oldest one") == before[2]);
    s.reach("Carry on");
    s.within(90, "all three", |_| {
        size("Old one") < before[0] / 2 && size("Older one") < before[1] / 2 && size("Oldest one") < before[2] / 2
    });
    s.until("the news", |s| s.app.toasts.iter().any(|t| t.text.starts_with("Made 3 old clips smaller and saved")));
    s.sees("Nothing to make smaller right now.");
    assert_eq!([size("Loved one"), size("New one")], [before[3], before[4]]);
    for (name, was) in ["Old one", "Older one", "Oldest one"].into_iter().zip(before) {
        assert_eq!(std::fs::metadata(trash.join(format!("{name} (original).mp4"))).unwrap().len(), was);
    }
    s.until("the new sizes", |s| s.app.lib.clips.iter().all(|c| c.size == size(&c.title())));
    let clip = s.app.lib.clips.iter().find(|c| c.path == first).unwrap();
    assert_eq!((clip.meta.marks.clone(), clip.game(), clip.meta.shrunk), (vec![1.5], "Counter-Strike 2", Some(8)));
    assert_eq!(s.app.lib.clips.len(), 5);

    s.app.cfg.cleanup_enabled = true;
    s.app.cfg.cleanup_max_gb = ((size("Old one") * 5) as f64 / 1e9) as f32;
    s.app.cfg.import.keep_from_cleanup = true;
    s.sees("1 clip to go");
    s.sees("They only go to the trash if that isn't enough.");
    s.sees("Nothing to clean up right now.");
    s.app.cfg.shrink.enabled = false;
    s.sees("to the trash.");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn friends_are_asked_for_their_angle() {
    let home = crate::desktop::profile().unwrap();
    let voices = crate::mix::hear::tests::talking(64.0, 78);
    let part = |from: f64, secs: f64| voices[(from * 8000.0) as usize..((from + secs) * 8000.0) as usize].to_vec();
    let (mine, now) = (home.join("MimiClip"), jiff::Timestamp::now().as_second());
    let ago = |path: &Path, secs: u64| {
        let when = std::time::SystemTime::now() - Duration::from_secs(secs);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(when).unwrap();
    };
    let ace = film(&mine, "Ace", "color=red:s=640x360:r=30", &part(6.0, 12.0));
    let round = film(&mine, "Whole round", "color=blue:s=640x360:r=30", &part(0.0, 60.0));
    let theirs = film(&home, "theirs", "color=green:s=640x360:r=30", &part(2.5, 14.0));
    ago(&ace, 3600);
    ago(&round, 30);
    crate::media::write_sound_to(Some(home.join("heard.wav")));

    let open = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap());
    let key = "ef".repeat(32);
    let session = open.join("mia", &key).unwrap();
    session.store().unwrap();
    let mia = session.client();
    let ana = open.join("ana", &key).unwrap().client();
    befriend(&ana, &mia);
    let [me, her] = [&mia, &ana].map(|c| c.get::<Me>("/v1/me").unwrap().key);
    let chat = || ana.get::<History>(&social::address("/v1/chat", &[("with", &me)])).unwrap().messages;

    let mut s = Screen::open();
    s.until("both clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 2);
    let known = |s: &Screen| s.app.lib.clips.iter().find(|c| c.path == ace).unwrap().meta.asked.clone();
    s.app.lib.update_meta(&ace, |m| m.with = vec![her.clone()]);
    s.click("With 1 friend");
    s.sees("WITH YOU IN CLIP TOGETHER");
    s.until("ana to be picked", |s| s.app.community.circle.is_some());
    s.click("Ask");
    s.until_told("ana to be asked", || chat().iter().any(|m| m.ask.is_some()));
    let asked = chat().remove(0);
    let moment = asked.ask.unwrap();
    assert!((moment.at - (now - 3600)).abs() < 30 && (moment.secs - 12.0).abs() < 0.6, "{moment:?}");
    s.sees("Asked for angles");
    assert_eq!(known(&s), [crate::library::Asked { n: asked.n, who: her.clone(), done: false }]);

    let send = |file: &Path, answers: i64| {
        let file = ana.upload("clip", file, &AtomicBool::new(false), &AtomicU64::new(0)).unwrap();
        ana.act("/v1/chat/send", json!({ "to": me, "text": "", "file": file, "answers": answers })).unwrap();
    };
    send(&theirs, asked.n);
    s.click("1 angle is here");
    s.until("two angles", |s| s.app.mix.page().lined_up().len() == 2);
    s.sees("Lined up by its sound");
    let all = s.app.mix.page().lined_up();
    assert_eq!((all[0].0.as_str(), all[1].0.as_str()), ("mia", "ana"));
    assert!((all[1].1 - 3.5).abs() < 0.05 && known(&s)[0].done, "{all:?}");
    send(&round, asked.n);
    s.until("another one to join by itself", |s| s.app.mix.page().lined_up().len() == 3);
    s.click("Close");
    s.click("Close it");
    s.until("the library", |s| s.find("Ace").is_some());
    assert!(!s.seen.iter().any(|(l, _, _)| l.contains("angle is here") || l.contains("angles are here")), "they were looked at");
    let card = s.find("Ace").unwrap();
    s.press(card.center(), egui::PointerButton::Secondary);
    s.click("Ask for their angle…");
    s.sees("You've already asked ana.");
    s.click("Cancel");
    s.press(card.center(), egui::PointerButton::Secondary);
    s.click("Add other angles…");
    s.until("both to come back", |s| s.app.mix.page().lined_up().len() == 3);
    s.click("Close");
    s.click("Close it");

    s.within(60, "the encoders", |s| !s.app.encoders.is_empty());
    let ask = |at: i64| {
        let body = json!({ "to": me, "text": "old words", "ask": { "at": at, "secs": 10 } });
        ana.act("/v1/chat/send", body).unwrap()["message"]["n"].as_i64().unwrap()
    };
    let n = ask(now - 50);
    s.click("Community");
    s.tab("Messages");
    s.click("Chat with ana");
    s.sees("You have it too. Only the part around that moment is sent.");
    s.sees("Can you send me your clip of this moment?");
    assert!(!s.seen.iter().any(|(l, _, _)| l.contains("old words")), "those are for older versions");
    s.click("Send my clip");
    s.until_told("ana to get it", || chat().iter().any(|m| m.answers == Some(n)));
    let sent = chat().into_iter().find(|m| m.answers == Some(n)).unwrap().file.unwrap();
    assert!((sent.secs - 20.0).abs() < 1.0, "only the part around it: {} s", sent.secs);
    s.sees("You sent yours.");
    ask(now - 86_400);
    s.sees("You don't have a clip of that moment.");
    s.sees("Pick a clip…");

    s.app.cfg.together.ask = false;
    s.click("Clips");
    s.run(6);
    assert!(s.app.angle_sign(&s.app.lib.clips[0].clone()).is_none());
    assert!(!s.app.lib.clips.iter().any(|c| s.app.can_ask_about(c)), "it can be switched off");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn an_evening_becomes_a_highlight_reel() {
    let home = crate::desktop::profile().unwrap();
    let mine = home.join("MimiClip").join("Counter-Strike 2");
    crate::media::write_sound_to(Some(home.join("heard.wav")));
    let sound = |secs: usize, bang: usize| -> Vec<f32> {
        (0..secs * 8000).map(|i| (i as f32 * 0.4).sin() * if i / 8000 == bang { 0.6 } else { 0.01 }).collect()
    };
    let make = |name: &str, colour: &str, secs: usize, bang: usize, minutes_ago: u64| {
        let path = film(&mine, name, &format!("color={colour}:s=640x360:r=30"), &sound(secs, bang));
        let made = std::time::SystemTime::now() - Duration::from_secs(minutes_ago * 60);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(made).unwrap();
        path
    };
    make("Last week", "gray", 12, 2, 6 * 1440);
    let ace = make("Ace", "red", 12, 1, 300);
    make("Plain", "green", 12, 3, 200);
    let night = make("Night", "blue", 300, 9, 70);
    let loved = make("Loved", "yellow", 12, 7, 60);
    let near = |a: f64, b: f64| (a - b).abs() < 0.3;

    let mut s = Screen::open();
    s.until("the clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 5);
    s.app.lib.update_meta(&ace, |m| m.marks = vec![2.0]);
    s.app.lib.update_meta(&night, |m| (m.session, m.marks) = (true, vec![100.0]));
    s.app.lib.update_meta(&loved, |m| m.favorite = true);
    (s.app.cfg.mix.reel_each, s.app.cfg.mix.reel_secs) = (5, 16);
    s.sees("4 new clips from Counter-Strike 2");
    s.click("Highlight reel");
    s.sees("Clip 3: Loved");
    let names = |s: &mut Screen| s.app.mix.montage().strip().into_iter().map(|p| p.0).collect::<Vec<_>>();
    assert_eq!(names(&mut s), ["Ace", "Night · 3:20", "Loved"], "the best ones that fit");
    s.click("+ 1 more moment");
    assert_eq!(names(&mut s), ["Ace", "Plain", "Night · 3:20", "Loved"], "in the order they happened");
    s.until("the loud parts", |s| {
        let all = s.app.mix.montage().strip();
        all.iter().zip([10.0, 3.5, 200.0, 7.5]).all(|(p, at)| near(p.2 - p.1, 5.0) && (p.1..p.2).contains(&at))
    });

    s.click("Clip 3: Night · 3:20");
    let bar = s.find("Which part of the clip is used").unwrap();
    let kept = s.app.mix.montage().strip()[2].clone();
    let x = |t: f64| Pos2::new(bar.center().x + ((t - (kept.1 + kept.2) / 2.0) / 120.0) as f32 * bar.width(), bar.center().y);
    s.drag(x(kept.2), x(kept.2 + 15.0));
    let longer = s.app.mix.montage().strip()[2].clone();
    assert!(near(longer.1, kept.1) && (longer.2 - kept.2 - 15.0).abs() < 1.0, "two minutes around it are shown: {longer:?}");
    s.click("Whole clips");
    let long = s.app.mix.montage().strip().iter().map(|p| p.2 - p.1).collect::<Vec<_>>();
    assert!(near(long[0], 12.0) && near(long[2], 30.0), "not the whole evening: {long:?}");
    s.click("5 s");
    s.click("+ Highlights");
    s.click("The last 7 days");
    assert_eq!(names(&mut s), ["Ace", "Plain", "Night · 3:20", "Loved", "Last week"], "only the one that wasn't in there");
    s.click("Oldest first");
    assert_eq!(names(&mut s)[0], "Last week");
    s.key(egui::Key::Delete, egui::Modifiers::NONE);
    assert_eq!(names(&mut s).len(), 4);

    s.click("‹  Clips");
    s.run(40);
    assert!(s.find("Highlight reel").is_none(), "it has been made from these");
    make("One more", "red", 12, 5, 1);
    s.click("Rescan clips folder");
    s.sees("5 new clips from Counter-Strike 2");
    s.click("Highlight reel");
    s.sees("You have a montage open");
    s.click("Add them to it");
    assert_eq!(names(&mut s).last().unwrap(), "One more");
    s.within(60, "the encoders", |s| !s.app.encoders.is_empty());
    s.click("Make the montage");
    s.within(120, "the video", |s| s.find("Open it").is_some());
    let done = s.app.lib.clips.iter().find(|c| c.title().starts_with("Highlights ")).unwrap().clone();
    let probe = crate::media::probe(&done.path).unwrap();
    assert!((probe.duration - 25.0).abs() < 0.5 && done.meta.game == "Counter-Strike 2", "{} s", probe.duration);
    let shown = [2.0, 7.0, 12.0].map(|t| middle_of(&done.path, t));
    assert_eq!(shown, [[true, false, false], [false, true, false], [false, false, true]]);
    s.click("Close");

    make("And another", "red", 12, 5, 0);
    s.click("Rescan clips folder");
    s.sees("6 new clips from Counter-Strike 2");
    s.app.games.pretend(Some("Counter-Strike 2"));
    s.run(4);
    assert!(s.find("Highlight reel").is_none(), "not while playing");
    s.app.games.pretend(None);
    s.click("Not now");
    s.run(40);
    assert!(s.find("Highlight reel").is_none());
    s.run(80);
    drop(s);
    let mut s = Screen::open();
    s.run(60);
    assert!(s.find("Highlight reel").is_none(), "it stays away until there are new ones");
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn new_clips_are_sorted_one_by_one() {
    use egui::Key;
    let home = crate::desktop::profile().unwrap();
    let mine = home.join("MimiClip").join("Counter-Strike 2");
    crate::media::write_sound_to(Some(home.join("heard.wav")));
    let session = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap()).join("uma", &"ef".repeat(32)).unwrap();
    session.store().unwrap();
    let uma = session.client();
    let make = |name: &str, colour: &str, secs: usize, minutes_ago: u64| {
        let path = film(&mine, name, &format!("color={colour}:s=640x360:r=30"), &vec![0.05; secs * 8000]);
        let made = std::time::SystemTime::now() - Duration::from_secs(minutes_ago * 60);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(made).unwrap();
        path
    };
    let one = make("One", "red", 40, 50);
    let two = make("Two", "green", 30, 40);
    for (name, ago) in [("Three", 30), ("Four", 20), ("Five", 10)] {
        make(name, "blue", 6, ago);
    }
    let press = |s: &mut Screen, key: Key| s.key(key, egui::Modifiers::NONE);

    let mut s = Screen::open();
    s.until("the clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 5);
    s.app.lib.update_meta(&one, |m| m.marks = vec![10.0]);
    s.sees("5 new clips from Counter-Strike 2");
    s.click("Sort them");
    s.sees("Quick sort · 1 of 5");
    let now = |s: &Screen| s.app.sorting.as_ref().unwrap().now();
    s.until("the first clip playing", |s| now(s).1 && (22.0..26.0).contains(&now(s).0));
    press(&mut s, Key::Space);
    assert!(!now(&s).1, "space stops it");
    let at = now(&s).0;
    press(&mut s, Key::L);
    assert!((now(&s).0 - at - 5.0).abs() < 0.2 && !now(&s).1);
    s.field("Name", "Ace on Mirage");
    press(&mut s, Key::F);
    s.enter();
    s.sees("Quick sort · 1 of 5");
    assert_eq!(s.app.lib.clips.iter().find(|c| c.path == one).unwrap().title(), "Ace on Mirage");
    press(&mut s, Key::F);
    s.sees("Quick sort · 2 of 5");
    s.until("the second clip near its end", |s| now(s).1 && now(s).0 >= 10.0);
    press(&mut s, Key::ArrowRight);
    press(&mut s, Key::ArrowLeft);
    s.sees("Quick sort · 2 of 5");
    press(&mut s, Key::X);
    s.sees("Quick sort · 3 of 5");
    assert!(two.exists(), "nothing happens before I'm done");
    s.click("‹  Clips");
    s.sees("3 new clips from Counter-Strike 2");
    assert!(!two.exists() && s.app.lib.clips.len() == 4);
    assert!(s.app.lib.clips.iter().find(|c| c.path == one).unwrap().meta.favorite);

    s.click("Sort them");
    s.sees("Quick sort · 1 of 3");
    press(&mut s, Key::P);
    s.sees("Post something");
    s.run(3);
    assert!(!now(&s).1, "it's quiet while I write");
    press(&mut s, Key::X);
    s.click("Cancel");
    s.gone("Post something");
    s.sees("Quick sort · 1 of 3");
    s.click("Post");
    s.sees("Post something");
    s.field("Description", "from sorting");
    s.click_a(Role::Button, "Post");
    s.gone("Post something");
    s.sees("Quick sort · 2 of 3");
    s.until_told("the post", || uma.get::<Page>("/v1/feed?from=me").unwrap().posts.iter().any(|p| p.text == "from sorting"));
    s.click("Keep");
    s.click("Trash");
    s.sees("All sorted");
    s.sees("1 posted");
    s.sees("1 kept");
    s.sees("1 for the trash");
    s.click("Back");
    s.sees("Quick sort · 3 of 3");
    s.click("Keep");
    s.sees("2 kept");
    s.click("Highlight reel");
    s.sees("Clip 1: Ace on Mirage");
    assert_eq!((s.app.lib.clips.len(), s.app.mix.montage().strip().len()), (4, 4));
    s.click("‹  Clips");
    s.run(80);
    assert!(s.find("Sort them").is_none(), "nothing new is left");

    make("Six", "red", 6, 1);
    s.click("Rescan clips folder");
    s.run(80);
    assert!(s.find("Sort them").is_none(), "one clip alone doesn't need sorting");
    s.app.cfg.after.sort = true;
    s.app.view = View::Settings;
    s.app.games.pretend(Some("Counter-Strike 2"));
    s.run(5);
    make("Seven", "red", 6, 0);
    s.app.lib.rescan();
    s.focused = false;
    s.app.games.pretend(None);
    s.within(40, "it to open by itself", |s| s.app.view == View::Sorting);
    s.sees("Quick sort · 1 of 2");
    s.run(20);
    assert!(!now(&s).1, "it waits for me before it plays");
    s.focused = true;
    s.until("it plays", |s| now(s).1);
    drop(s);

    let mut s = Screen::open();
    s.until("the clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 6);
    s.key(Key::A, egui::Modifiers { ctrl: true, command: true, ..Default::default() });
    s.sees("6 selected");
    s.click("Sort");
    s.sees("Quick sort · 1 of 6");
    s.sees("Ace on Mirage");
    press(&mut s, Key::Escape);

    let broken = mine.join("Broken.mp4");
    std::fs::write(&broken, "no video at all").unwrap();
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(7200);
    std::fs::File::options().write(true).open(&broken).unwrap().set_modified(long_ago).unwrap();
    s.app.lib.rescan();
    s.until("the damaged one", |s| s.app.lib.clips.len() == 7);
    s.key(Key::A, egui::Modifiers { ctrl: true, command: true, ..Default::default() });
    s.sees("7 selected");
    s.click("Sort");
    s.sees("“Broken” isn't ready yet. If this takes long, its file is damaged.");
    s.click("Keep it and go on");
    s.sees("Quick sort · 2 of 7");
    s.sees("Ace on Mirage");
    press(&mut s, Key::ArrowLeft);
    s.sees("Quick sort · 1 of 7");
    press(&mut s, Key::X);
    s.sees("Quick sort · 2 of 7");
    press(&mut s, Key::Escape);
    s.until("it to be gone", |_| !broken.exists());
}
