use super::clips::film;
use super::*;
use crate::config::Act;
use crate::eyes::tests::{FACE, game_with_faces};

fn said(s: &Screen, text: &str) -> bool {
    s.app.toasts.iter().any(|t| t.text.contains(text))
}

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn things_on_screen_are_noticed() {
    let kept = || crate::eyes::load(&crate::config::data_dir());
    let home = crate::desktop::profile().unwrap();
    let make = |game: &str, name: &str, seed: u32, secs: u32, shown: &[(f64, f64)]| {
        film(&home.join("MimiClip").join(game), name, &game_with_faces(seed, secs, shown), &vec![0.0; secs as usize * 8000])
    };
    let first = make("Some Game", "First kill", 1, 12, &[(2.5, 5.2)]);
    make("Some Game", "Double kill", 2, 14, &[(3.6, 6.3), (9.7, 12.2)]);
    make("Some Game", "Nothing much", 3, 10, &[]);
    make("Another Game", "Elsewhere", 4, 8, &[(1.0, 4.0)]);

    let mut s = Screen::open();
    s.until("the clips", |s| s.app.lib.clips.iter().filter(|c| c.meta.probe.is_some()).count() == 4);
    s.app.lib.update_meta(&first, |m| m.marks = vec![9.0]);
    s.app.cfg.moments.enabled = true;
    s.app.cfg.moments.after = 1;
    s.click("Settings");
    s.tab("Automatic clips");
    s.reach("Show it something…");
    s.sees("Pick a clip where it's on screen");
    s.click("First kill");
    s.click("Use this clip");
    s.sees("What should MimiClip look out for?");
    let now = |s: &Screen| s.app.teaching.as_ref().unwrap().now();
    assert!((now(&s).0 - 3.0).abs() < 0.1, "it starts at the marker: {}", now(&s).0);
    s.click("Look for it");
    assert!(s.find("Is this right?").is_none(), "there's no box yet");
    s.click("+1 s");
    s.key(egui::Key::ArrowRight, egui::Modifiers::NONE);
    s.key(egui::Key::ArrowLeft, egui::Modifiers::NONE);
    s.key(egui::Key::ArrowRight, egui::Modifiers::SHIFT);
    s.click("−1 s");
    assert!((now(&s).0 - 4.0).abs() < 0.1, "{}", now(&s).0);

    let picture = s.find("The picture").unwrap();
    let inside = |x: f32, y: f32| picture.min + Vec2::new(x * picture.width(), y * picture.height());
    s.drag(inside(0.1, 0.1), inside(0.1 + FACE.w, 0.1 + FACE.h));
    s.drag(inside(0.12, 0.12), inside(FACE.x + 0.02, FACE.y + 0.02));
    let there = |a: crate::effects::Area| [a.x - FACE.x, a.y - FACE.y, a.w - FACE.w, a.h - FACE.h].iter().all(|off| off.abs() < 0.012);
    assert!(now(&s).1.is_some_and(there), "drawn and moved: {:?}", now(&s).1);
    s.drag(inside(FACE.x + FACE.w, FACE.y + FACE.h), inside(FACE.x + FACE.w + 0.1, FACE.y + FACE.h));
    assert!(now(&s).1.is_some_and(|a| a.w > FACE.w + 0.08 && (a.x - FACE.x).abs() < 0.012), "made wider: {:?}", now(&s).1);
    s.drag(inside(FACE.x + FACE.w + 0.1, FACE.y + FACE.h), inside(FACE.x + FACE.w, FACE.y + FACE.h));
    s.click("Look for it");
    s.within(60, "what it found", |s| s.find("Save").is_some());
    s.sees("Is this right?");
    s.sees("Found 3 times in 2 of 3 clips.");
    s.sees("Double kill");
    assert!(s.find("Look again with your answers").is_none());
    let tile = |s: &Screen| s.nearest(|l, _, role| l.ends_with("· First kill") && role == Role::CheckBox);
    s.press(tile(&s).unwrap().center(), egui::PointerButton::Primary);
    s.press(tile(&s).unwrap().center(), egui::PointerButton::Primary);
    s.click("Look again with your answers");
    s.within(60, "a second look", |s| s.find("Save").is_some());
    s.sees("Found 3 times in 2 of 3 clips.");
    let name = s.nearest(|l, _, role| l == "What is it called?" && role == Role::TextInput).unwrap();
    s.press(name.center(), egui::PointerButton::Primary);
    s.write("Funny face");
    s.click("Save");
    s.until("a message", |s| said(s, "MimiClip looks out for “Funny face” from now on"));
    s.sees("Some Game · not seen since MimiClip started");
    assert_eq!(kept().len(), 1, "it's kept for next time");

    let looks = |s: &mut Screen| {
        s.run(2);
        s.app.eyes.looks_for()
    };
    assert_eq!(looks(&mut s), 0, "nothing is being recorded");
    s.app.rec.pretend(true);
    assert_eq!(looks(&mut s), 0, "no game is open");
    s.app.games.pretend(Some("Another Game"));
    assert_eq!(looks(&mut s), 0, "it belongs to a different game");
    s.app.games.pretend(Some("Some Game"));
    assert_eq!(looks(&mut s), 1);
    let sees = |s: &mut Screen, ago: f64, right: bool| {
        s.app.pretend_to_see(0, crate::webcam::now() - ago, right);
        s.run(3);
    };
    sees(&mut s, 0.2, true);
    assert_eq!((s.app.moments.waits_for(), s.app.marks.len()), (Some("Funny face"), 1), "the clip gets its name");
    let ago = s.app.marks[0].elapsed().as_secs_f64();
    assert!((0.7..1.1).contains(&ago), "marked when it came up: {ago}");
    sees(&mut s, 0.0, true);
    assert_eq!(s.app.marks.len(), 1, "it's still the same one");
    s.sees("Some Game · seen once since MimiClip started");
    s.until("the clip to be saved", |s| !s.app.moments.is_waiting());
    sees(&mut s, 0.0, true);
    assert!(!s.app.moments.is_waiting() && s.app.marks.len() == 1, "something that stays there doesn't save clip after clip");

    s.reach("Mark it");
    assert_eq!(kept()[0].act, Act::Mark);
    std::thread::sleep(Duration::from_secs(3));
    sees(&mut s, 0.0, false);
    assert!(!s.app.moments.is_waiting() && s.app.marks.len() == 2);
    s.sees("seen 2 times since MimiClip started");
    s.reach("Show");
    let wrong = |s: &Screen| {
        let all = s.seen.iter().filter(|(l, r, _)| l.starts_with("Wrong at") && r.is_positive()).map(|x| x.1);
        all.max_by(|a, b| a.left().total_cmp(&b.left()))
    };
    s.scroll_to(wrong);
    let before = kept();
    s.press(wrong(&s).unwrap().center(), egui::PointerButton::Primary);
    s.within(240, "it to learn", |s| said(s, "It won't fall for that one again"));
    let better = kept();
    assert_ne!(better, before);
    s.sees("seen once since MimiClip started");
    s.scroll_to(wrong);
    s.press(wrong(&s).unwrap().center(), egui::PointerButton::Primary);
    s.within(240, "it to say so", |s| said(s, "That looks just like the real one, so nothing changed."));
    assert_eq!(kept(), better, "a wrong click doesn't make it worse");
    s.sees("not seen since MimiClip started");
    s.reach("Nothing");
    assert_eq!(looks(&mut s), 0);
    s.reach("Forget it");
    s.gone("Forget it");
    assert!(kept().is_empty() && s.app.eyes.signs().is_empty());
    s.app.rec.pretend(false);
}
