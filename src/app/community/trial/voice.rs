use super::*;
use crate::config::{Sure, TrackKind};
use crate::controller::Action;
use crate::words::made_up;

#[test]
#[ignore = "needs the account server running at MIMICLIP_TEST_SERVER and a test profile"]
fn my_words_work_like_a_key() {
    let kept = || crate::words::load(&crate::config::data_dir()).len();
    let mut s = Screen::open();
    s.click("Settings");
    s.tab("Hotkeys");
    s.click_a(Role::Switch, "Save a clip when I say my words");
    assert!(s.app.cfg.words.on);
    s.sees("The replay buffer is off, so MimiClip isn't listening.");
    s.sees("My words");
    assert!(s.nearest(|l, _, _| l == "Teach them").is_none(), "nobody would hear it");
    s.app.rec.pretend(true);
    s.run(2);
    let ears = s.app.rec.ears.clone();
    let say = |s: &mut Screen, which: u32, speed: f32| {
        let (quiet, words) = (vec![0.0f32; 48000 * 2], made_up(which, speed, -20.0));
        let sound = quiet.iter().chain(&words).chain(&quiet).flat_map(|v| [*v, *v]).flat_map(f32::to_le_bytes);
        ears.listen(&sound.collect::<Vec<u8>>(), &[TrackKind::Mic]);
        s.run(3);
    };

    s.reach("Teach them");
    s.sees("Say “Clip that!”, then wait a moment. 4 more to go.");
    say(&mut s, 1, 1.0);
    s.sees("3 more to go.");
    s.sees("Got it");
    say(&mut s, 7, 1.0);
    s.sees("That sounded different. Say it once more");
    s.sees("3 more to go.");
    assert_eq!((kept(), s.app.marks.len()), (0, 0));
    s.reach("Cancel");
    s.reach("Teach them");
    s.sees("4 more to go.");
    for speed in [1.0, 1.05, 0.95, 1.0] {
        say(&mut s, 1, speed);
    }
    s.sees("When I say “Clip that!”");
    s.sees("Say your words to try it.");
    assert_eq!(kept(), 4, "they're kept for next time");

    let combo = |s: &Screen| s.nearest(|l, _, role| l == "Save a clip" && role == Role::ComboBox);
    s.scroll_to(combo);
    s.press(combo(&s).unwrap().center(), egui::PointerButton::Primary);
    s.click_a(Role::Button, "Mark this moment");
    assert_eq!(s.app.cfg.words.act, Action::Mark);
    say(&mut s, 1, 1.04);
    s.sees("Heard it! Nothing was saved, because no game is open.");
    assert!(s.app.marks.is_empty());
    s.app.games.pretend(Some("Some Game"));
    s.run(2);
    say(&mut s, 7, 1.0);
    say(&mut s, 9, 1.0);
    assert!(s.app.marks.is_empty(), "other words");
    say(&mut s, 1, 0.97);
    s.until("a marker", |s| s.app.marks.len() == 1);
    s.sees("Heard it!");

    s.click("Clips");
    say(&mut s, 1, 1.02);
    s.until("a marker on every page", |s| s.app.marks.len() == 2);
    s.click("Settings");
    s.app.games.pretend(None);
    s.reach("Teach one more way to say it");
    s.sees("the way you would in a game");
    say(&mut s, 9, 1.0);
    s.sees("That sounded different. Say it once more");
    say(&mut s, 1, 1.2);
    s.sees("Say your words to try it.");
    assert_eq!(kept(), 5);
    s.reach("Closely");
    assert_eq!(s.app.cfg.words.sure, Sure::Strict);
    s.reach("Teach them again");
    s.sees("4 more to go.");
    s.click("Clips");
    s.run(2);
    s.click("Settings");
    s.sees("Say your words to try it.");
    assert_eq!(kept(), 5, "leaving the page keeps the old ones");

    s.reach("Forget my words");
    s.sees("My words");
    assert_eq!(kept(), 0);
    say(&mut s, 1, 1.0);
    assert_eq!(s.app.marks.len(), 2, "forgotten");
    let mic = s.app.cfg.audio_tracks.iter_mut().find(|t| t.kind == TrackKind::Mic).unwrap();
    mic.enabled = false;
    s.sees("isn't recorded, so MimiClip can't hear it.");
    s.app.rec.pretend(false);
}
