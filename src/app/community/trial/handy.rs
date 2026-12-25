use super::clips::film;
use super::*;
use crate::library::TEST_TRASH;
use egui::Key;
use std::time::SystemTime;

const CTRL: egui::Modifiers = egui::Modifiers { ctrl: true, command: true, ..egui::Modifiers::NONE };

fn made(dir: &Path, name: &str, look: &str, secs: usize, when: SystemTime) -> PathBuf {
    let path = film(dir, name, look, &vec![0.05; secs * 8000]);
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
    path
}

fn days_ago(days: u64) -> SystemTime {
    SystemTime::now() - Duration::from_secs(days * 86_400 + 7200)
}

#[test]
#[ignore = "needs a test profile"]
fn deleted_clips_come_back() {
    let clips = crate::desktop::profile().unwrap().join("MimiClip");
    let mine = clips.join("Counter-Strike 2");
    let make = |name: &str, days: u64| made(&mine, name, "color=red:s=320x180:r=30", 2, days_ago(days));
    let (one, two, old) = (make("One", 1), make("Two", 2), make("Old", 400));
    let shot = clips.join(crate::library::SHOTS_DIR).join("Win.png");
    std::fs::create_dir_all(shot.parent().unwrap()).unwrap();
    image::RgbaImage::from_pixel(320, 180, image::Rgba([90, 60, 200, 255])).save(&shot).unwrap();
    let beside = crate::captions::sidecar(&one);
    std::fs::write(&beside, "kept next to it").unwrap();

    let mut s = Screen::open();
    s.until("the clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 3);
    s.app.lib.update_meta(&one, |m| {
        (m.title, m.favorite, m.marks, m.folders) = ("Ace on Mirage".into(), true, vec![1.0], vec!["Best".into()]);
    });
    let named = |s: &Screen, path: &Path| s.app.lib.clips.iter().find(|c| c.path == path).cloned();
    let before = named(&s, &one).unwrap();

    s.key(Key::A, CTRL);
    s.sees("3 selected");
    s.key(Key::Delete, egui::Modifiers::NONE);
    s.sees("Move 3 clips to trash?");
    s.click("Move to trash");
    s.gone("Move to trash");
    assert!(!one.exists() && !beside.exists() && !two.exists() && s.app.lib.clips.iter().all(|c| c.is_shot));
    s.click("Undo");
    s.until("all three", |s| s.app.lib.clips.iter().filter(|c| !c.is_shot).count() == 3);
    assert!(s.app.toasts.iter().any(|t| t.text == "3 clips are back"));
    s.gone("Undo");
    let after = named(&s, &one).unwrap();
    assert_eq!((after.title(), after.modified, after.size), ("Ace on Mirage".into(), before.modified, before.size));
    assert!(after.meta.favorite && after.meta.marks == [1.0] && after.meta.folders == ["Best"] && !after.meta.spared);
    assert_eq!(std::fs::read_to_string(&beside).unwrap(), "kept next to it");
    let order: Vec<_> = s.app.lib.clips.iter().filter(|c| !c.is_shot).map(|c| c.path.clone()).collect();
    assert_eq!(order, [one.clone(), two.clone(), old.clone()], "each at its old place");

    s.app.cfg.confirm_trash = false;
    for path in [&one, &two] {
        s.app.ask_trash(vec![path.clone()]);
        s.run(2);
    }
    assert!(!one.exists() && !two.exists());
    s.key(Key::Z, CTRL);
    s.until("the last one first", |s| named(s, &two).is_some());
    assert!(named(&s, &one).is_none());
    s.key(Key::Z, CTRL);
    s.until("then the one before", |s| named(s, &one).is_some());
    assert!(s.app.toasts.iter().any(|t| t.text == "“Ace on Mirage” is back"));
    s.key(Key::Z, CTRL);
    s.run(5);
    assert!(s.app.toasts.iter().all(|t| !t.text.contains("Bringing")), "there's nothing more to undo");

    s.app.ask_trash(vec![shot.clone()]);
    s.click("Community");
    s.click("Undo");
    s.until("the screenshot", |s| named(s, &shot).is_some());
    s.click("Clips");

    s.app.cfg.cleanup_enabled = true;
    (s.app.cfg.cleanup_max_gb, s.app.cfg.cleanup_max_days) = (0.0, 30);
    s.app.run_cleanup();
    assert!(!old.exists() && one.exists() && two.exists());
    s.key(Key::Z, CTRL);
    s.run(5);
    assert!(!old.exists(), "the keys only undo what I deleted myself");
    s.click("Undo");
    s.until("the old one", |s| named(s, &old).is_some_and(|c| c.meta.spared));
    s.app.run_cleanup();
    s.run(5);
    assert!(old.exists(), "cleanup leaves it alone from now on");
    assert!(s.app.toasts.iter().any(|t| t.text == "“Old” is back, and cleanup leaves it alone from now on"));

    s.app.toasts.clear();
    s.app.ask_trash(vec![two.clone()]);
    std::fs::remove_dir_all(two.with_file_name(TEST_TRASH)).unwrap();
    s.click("Undo");
    s.until("the reason", |s| s.app.toasts.iter().any(|t| t.text == "Couldn't bring back 1 clip: it isn't in the trash any more"));
    assert!(named(&s, &two).is_none());
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn clips_and_posts_fill_the_screen() {
    let home = crate::desktop::profile().unwrap();
    let mine = home.join("MimiClip").join("Counter-Strike 2");
    crate::media::write_sound_to(Some(home.join("heard.wav")));
    let session = Client::new(&std::env::var("MIMICLIP_TEST_SERVER").unwrap()).join("uma", &"ef".repeat(32)).unwrap();
    session.store().unwrap();
    let uma = session.client();
    let look = "testsrc2=s=1920x1080:r=30";
    let clips = [("Three", 3), ("Two", 2), ("One", 1)].map(|(name, days)| made(&mine, name, look, 8, days_ago(days)));
    let shots = home.join("MimiClip").join(crate::library::SHOTS_DIR);
    std::fs::create_dir_all(&shots).unwrap();
    for (name, colour) in [("Red", [200, 60, 60, 255]), ("Blue", [60, 60, 200, 255])] {
        image::RgbaImage::from_pixel(640, 360, image::Rgba(colour)).save(shots.join(format!("{name}.png"))).unwrap();
    }
    let none = egui::Modifiers::NONE;
    let up = |what: &str, file: &Path| uma.upload(what, file, &AtomicBool::new(false), &AtomicU64::new(0)).unwrap();
    for (kind, file, title) in [("clip", &clips[2], "My ace"), ("shot", &shots.join("Red.png"), "My screen")] {
        uma.act("/v1/posts", json!({ "kind": kind, "title": title, "who": "friends", "file": up(kind, file) })).unwrap();
    }

    let mut s = Screen::open();
    (s.app.cfg.account.autoplay, s.app.cfg.after.plays) = (false, false);
    s.until("the clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 3);
    let post = |kind: &str| uma.get::<Page>("/v1/feed?from=me").unwrap().posts.into_iter().find(|p| p.kind == kind).unwrap();
    s.click("Community");
    s.app.open_post_now(post("clip"));
    s.until("the clip", |s| s.app.community.open.as_ref().unwrap().ready());
    let playing = |s: &Screen| {
        let p = s.app.community.open.as_ref().unwrap().playing();
        (p.is_on(), p.is_full(), p.at())
    };
    s.key(Key::F11, none);
    assert!(playing(&s).1 && s.app.full);
    s.click("Play or pause (space)");
    s.until("it to play", |s| playing(s).0 && playing(s).2 > 0.3);
    s.key(Key::Space, none);
    assert!(!playing(&s).0);
    let at = playing(&s).2;
    s.key(Key::ArrowRight, none);
    assert!((playing(&s).2 - at - 5.0).abs() < 0.2 || playing(&s).2 > 7.5);
    s.key(Key::ArrowLeft, none);
    s.sees("My ace · uma");
    s.key(Key::Escape, none);
    assert!(!playing(&s).1 && !s.app.full, "escape leaves full screen first");
    s.click("Full screen (F11)");
    assert!(s.app.full);
    s.click("Leave full screen (Esc)");
    assert!(!s.app.full);
    s.key(Key::F, none);
    assert!(s.app.full);
    s.twice(MIDDLE);
    assert_eq!((s.app.full, playing(&s).0), (false, false), "a double click leaves too, and nothing starts or stops");
    s.key(Key::Escape, none);
    assert!(s.app.community.open.is_none());

    s.app.open_post_now(post("shot"));
    s.click("Full screen");
    s.until("the picture", |s| s.app.full);
    s.sees("My screen · uma");
    s.key(Key::Escape, none);
    assert!(!s.app.full && s.app.community.open.is_some());
    s.key(Key::Escape, none);

    s.click("Screenshots");
    s.click("Red");
    s.click("Full screen");
    s.until("the screenshot", |s| s.app.full);
    s.sees("Leave full screen (Esc)");
    s.key(Key::ArrowRight, none);
    s.key(Key::ArrowLeft, none);
    assert!(s.app.full && s.app.viewer.is_some(), "the arrows go on to the next one");
    s.key(Key::Escape, none);
    assert!(!s.app.full && s.app.viewer.is_some());
    s.key(Key::Escape, none);
    assert!(s.app.viewer.is_none());

    s.click("Clips");
    s.app.sort_clips(clips.to_vec(), false);
    s.sees("Quick sort · 1 of 3");
    s.key(Key::F11, none);
    assert!(s.app.full);
    s.sees("1 of 3 · Three");
    s.key(Key::X, none);
    s.sees("2 of 3 · Two");
    assert!(s.app.full, "the next one fills the screen too");
    s.key(Key::P, none);
    s.sees("Post something");
    assert!(!s.app.full, "writing needs the window");
    s.click("Cancel");
    s.gone("Post something");
    s.key(Key::Escape, none);
    s.until("the clips page", |s| s.app.view == View::Library);
    assert!(!clips[0].exists() && clips[1].exists());

    let last = s.app.lib.clips.iter().find(|c| c.path == clips[2]).cloned().unwrap();
    let ctx = s.ctx.clone();
    s.app.open_editor(&last, &ctx);
    s.click("Full screen (F11)");
    assert!(s.app.full);
    s.run(3);
    s.key(Key::Space, none);
    s.until("the editor to play", |s| s.app.editor.as_ref().unwrap().now().0 > 0.5);
    s.key(Key::S, none);
    assert_eq!(s.app.editor.as_ref().unwrap().now().1, 1, "nothing is cut where I can't see it");
    s.key(Key::Escape, none);
    assert!(!s.app.full && s.app.editor.is_some());
    s.key(Key::S, none);
    assert_eq!(s.app.editor.as_ref().unwrap().now().1, 2);

    let plays = |s: &Screen| s.app.editor.as_ref().unwrap().now().2;
    for how in ["the sidebar", "a page that opens by itself", "a link to a setting"] {
        if !plays(&s) {
            s.key(Key::Space, none);
        }
        s.until("the editor to play", |s| plays(s));
        match how {
            "the sidebar" => s.click("Clips"),
            "a link to a setting" => s.app.open_setting(&ctx, SettingsPage::General, ""),
            _ => s.app.open_my_profile(),
        }
        s.run(2);
        assert!(s.app.view != View::Editor && !plays(&s), "{how} leaves no sound behind");
        s.click("Editor");
        assert!(!plays(&s), "it doesn't go on by itself");
    }
    s.click("Community");
    s.app.open_post_now(post("clip"));
    s.until("the clip", |s| s.app.community.open.as_ref().unwrap().ready());
    s.click("Play or pause (space)");
    s.until("the post to play", |s| playing(s).0);
    s.app.view = View::Editor;
    s.run(2);
    assert!(!playing(&s).0 && !plays(&s));
    s.app.community.open = None;

    s.click("Clips");
    let card = s.nearest(|l, _, _| l.starts_with("Two")).unwrap();
    s.press(card.center(), egui::PointerButton::Secondary);
    s.click("Watch in full screen");
    s.until("the clip to play", |s| s.app.full && s.app.editor.as_ref().unwrap().now().0 > 0.5);
    s.key(Key::Escape, none);
    assert!(!s.app.full && s.app.view == View::Library && s.app.editor.is_none(), "back to where I was");
}

#[test]
#[ignore = "needs a test profile"]
fn the_boring_part_goes_by_faster() {
    let home = crate::desktop::profile().unwrap();
    crate::media::write_sound_to(Some(home.join("heard.wav")));
    let look = "color=red:s=640x360:r=30:d=4[a];color=blue:s=640x360:r=30:d=4[b];color=green:s=640x360:r=30:d=4[c];[a][b][c]concat=n=3";
    let clip = made(&home.join("MimiClip").join("Counter-Strike 2"), "Long walk", look, 12, days_ago(1));
    let mut s = Screen::open();
    s.until("the clip", |s| s.app.lib.clips.first().is_some_and(|c| c.meta.probe.is_some()));
    let (found, ctx) = (s.app.lib.clips[0].clone(), s.ctx.clone());
    s.app.open_editor(&found, &ctx);
    s.sees("Clip length");
    let paces = |s: &Screen| s.app.editor.as_ref().unwrap().paces();
    let pick = |s: &mut Screen, old: &str, new: &str| {
        s.click(&format!("Speed {old}"));
        s.click(new);
        s.sees(&format!("Speed {new}"));
    };
    pick(&mut s, "1×", "2×");
    s.sees("6.0s");
    pick(&mut s, "2×", "4×");
    s.sees("3.0s");
    assert_eq!(paces(&s), [4.0]);

    s.key(Key::Home, egui::Modifiers::NONE);
    let began = Instant::now();
    s.key(Key::Space, egui::Modifiers::NONE);
    s.until("it to start", |s| s.app.editor.as_ref().unwrap().now().0 > 0.5);
    let played = Instant::now();
    s.until("the end", |s| s.app.editor.as_ref().unwrap().now().0 > 11.9);
    let took = played.elapsed().as_secs_f64();
    assert!((2.3..3.6).contains(&took), "twelve seconds took {took:.1}, started after {:?}", played - began);

    s.key(Key::Z, CTRL);
    s.until("one step back", |s| paces(s) == [2.0]);
    pick(&mut s, "2×", "1×");
    let cut_at = |s: &mut Screen, secs: usize| {
        s.key(Key::Home, egui::Modifiers::NONE);
        (0..secs).for_each(|_| s.key(Key::ArrowRight, egui::Modifiers::NONE));
        s.key(Key::S, egui::Modifiers::NONE);
    };
    cut_at(&mut s, 4);
    pick(&mut s, "1×", "4×");
    cut_at(&mut s, 8);
    pick(&mut s, "4×", "1×");
    assert_eq!(paces(&s), [1.0, 4.0, 1.0]);
    s.sees("9.0s");
    s.click("Save as a clip");
    s.until("the new clip", |s| s.app.lib.clips.iter().any(|c| c.path != clip && c.meta.probe.is_some()));
    let new = s.app.lib.clips.iter().find(|c| c.path != clip).unwrap();
    assert!((new.duration() - 9.0).abs() < 0.1, "{}", new.duration());
    let colour = |t: f64| super::clips::middle_of(&new.path, t);
    assert_eq!([2.0, 4.5, 7.0].map(colour), [[true, false, false], [false, false, true], [false, true, false]]);
}

#[test]
#[ignore = "needs a test profile"]
fn clips_from_this_day_come_up_again() {
    let clips = crate::desktop::profile().unwrap().join("MimiClip");
    let today = jiff::ZonedDateTime::now().date();
    let years_ago = |back: i16| {
        let day = jiff::civil::Date::new(today.year() - back, today.month(), today.day().min(28)).unwrap();
        SystemTime::try_from(day.at(12, 0, 0, 0).to_zoned_datetime(jiff::tz::TimeZone::system()).unwrap()).unwrap()
    };
    let make = |game: &str, name: &str, when: SystemTime| made(&clips.join(game), name, "color=red:s=320x180:r=30", 2, when);
    let last = make("Rust", "Raid", years_ago(1));
    make("VALORANT", "Ace", years_ago(3));
    make("Rust", "Other day", years_ago(1) - Duration::from_secs(3 * 86_400));
    make("Rust", "New one", days_ago(0));
    let shot = clips.join(crate::library::SHOTS_DIR).join("Base.png");
    std::fs::create_dir_all(shot.parent().unwrap()).unwrap();
    image::RgbaImage::from_pixel(320, 180, image::Rgba([90, 60, 200, 255])).save(&shot).unwrap();
    std::fs::File::options().write(true).open(&shot).unwrap().set_modified(years_ago(1)).unwrap();
    if today.day() > 28 {
        return;
    }

    let mut s = Screen::open();
    s.until("the clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 4);
    let (a, b) = (today.year() - 3, today.year() - 1);
    let says = format!("On this day in {a} and {b}: 2 clips from Rust and VALORANT");
    let cards = |s: &Screen| ["Raid", "Ace", "Other day", "New one"].map(|n| s.find(n).is_some());
    s.sees(&says);
    assert_eq!(cards(&s), [true; 4]);
    s.app.game_filter = Some("VALORANT".into());
    s.click("Show them");
    s.gone(&says);
    assert_eq!(cards(&s), [true, true, false, false], "only the ones from this day, whatever was picked before");
    s.click("On this day  ✕");
    s.sees(&says);
    assert_eq!(cards(&s), [true; 4]);

    s.click("Screenshots");
    s.sees("A year ago today: 1 screenshot");
    s.click("Clips");
    s.click("Show them");
    s.app.trash_clips(std::slice::from_ref(&last));
    s.gone("Raid");
    assert_eq!(cards(&s), [false, true, false, false]);
    s.app.memories.look_again();
    s.click("On this day  ✕");
    s.sees("3 years ago today: 1 clip from VALORANT");

    s.click("Not today");
    s.gone("3 years ago today: 1 clip from VALORANT");
    s.app.memories = crate::app::memories::Memories::load();
    s.run(4);
    assert!(s.find("Not today").is_none(), "it stays away for the day, also after a restart");
    crate::keep::save("memories", &"2020-01-01");
    s.app.memories = crate::app::memories::Memories::load();
    s.sees("3 years ago today: 1 clip from VALORANT");
    s.app.cfg.this_day = false;
    s.gone("3 years ago today: 1 clip from VALORANT");
}

#[test]
#[ignore = "needs a test profile"]
fn the_look_follows_the_season() {
    use crate::config::DressUp;
    use crate::themes::{self, THEMES, seasons};
    let mut s = Screen::open();
    let own = s.app.cfg.theme.clone();
    let of = |id: &str| &THEMES[themes::find(id)];
    let looks_like = |id: &str| themes::now().pal == of(id).pal && themes::now().deco == of(id).deco;
    s.app.cfg.decorations = false;
    s.click("Settings");
    s.click("Themes");
    s.sees("Just the decorations");
    assert!(looks_like(&own) && s.find("Winter starts in").is_none());

    s.click("The whole look");
    let season = seasons::now(&s.app.cfg.seasons);
    s.sees("Winter starts in");
    assert!(looks_like(season.id) && s.app.cfg.theme == own && !s.app.cfg.decorations);
    s.app.cfg.accent_override = Some([1, 200, 3]);
    s.app.apply_theme(&s.ctx.clone());
    assert!(looks_like(season.id), "own accent colours wait until it's off");
    s.click("Just the decorations");
    let skin = themes::now();
    assert_eq!((skin.pal.bg0, skin.pal.accent), (of(&own).pal.bg0, egui::Color32::from_rgb(1, 200, 3)));
    assert!(skin.deco == season.deco && s.app.cfg.decorations, "decorations that are switched off would show nothing");
    s.app.cfg.accent_override = None;

    s.app.cfg.seasons.days = false;
    s.click("June");
    let south = seasons::now(&s.app.cfg.seasons);
    assert!(s.app.cfg.seasons.south == Some(true) && themes::now().deco == south.deco);
    s.click("December");
    assert_ne!(seasons::now(&s.app.cfg.seasons).id, south.id);
    s.click("The whole look");
    s.click("Classic");
    s.click("Midnight Blue");
    assert!(s.app.toasts.iter().any(|t| t.text.starts_with("The seasonal look is off")));
    assert!(looks_like("midnight") && s.app.cfg.seasons.look == DressUp::Off);

    s.click("Mine");
    s.reach("Blueprint");
    let mine = themes::now().pal;
    assert!(mine != of("midnight").pal && s.app.cfg.own_themes.on.len() == 1);
    s.reach("Built-in");
    s.click("The whole look");
    assert!(looks_like(seasons::now(&s.app.cfg.seasons).id));
    s.app.build_a_theme();
    s.run(4);
    s.click("Start building");
    s.run(6);
    let built = s.app.looks.themes().iter().find(|t| t.name() == "My theme").cloned().unwrap();
    assert!(built.text.contains(&themes::colour::write(seasons::now(&s.app.cfg.seasons).pal.accent)), "it starts from what's on screen");
    assert_eq!(s.app.cfg.seasons.look, DressUp::Off);
    s.app.close_theme_editor();
    s.app.wear_theme(&s.ctx.clone(), &built.id, false);
    assert_eq!(themes::now().pal, mine, "the own theme is back");
}
