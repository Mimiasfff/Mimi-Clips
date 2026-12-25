use super::pattern::*;
use super::*;

const PAUSE: usize = 220;

struct Room {
    ear: Ear,
    seed: u32,
}

impl Room {
    fn new() -> Room {
        Room { ear: Ear::new(), seed: 5 }
    }

    fn sounds(&mut self, voice: &[f32]) -> Vec<Sound> {
        let hiss = |seed: &mut u32| {
            *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((*seed >> 8) as f32 / 8_388_608.0 - 1.0) * 0.0004
        };
        let quiet = vec![0.0; PAUSE * BLOCK];
        let all: Vec<f32> = voice.iter().chain(&quiet).map(|v| v + hiss(&mut self.seed)).collect();
        all.as_chunks::<BLOCK>().0.iter().map(|b| self.ear.hear(b)).collect()
    }
}

fn taught(room: &mut Room) -> Vec<Take> {
    let mut lesson = Lesson::new(Vec::new());
    room.sounds(&[]).iter().for_each(|s| assert_eq!(lesson.hear(s), None));
    for (i, speed) in [1.0, 1.06, 0.94, 1.02].into_iter().enumerate() {
        assert_eq!((lesson.good().len(), lesson.done().is_some()), (i, false));
        let told: Vec<Said> = room.sounds(&made_up(1, speed, -20.0)).iter().filter_map(|s| lesson.hear(s)).collect();
        assert_eq!(told, [Said::Good], "take {i}");
    }
    lesson.done().unwrap()
}

#[test]
fn a_tone_is_heard_where_it_belongs() {
    let mut ear = Ear::new();
    let loudest = |ear: &mut Ear, hz: f32| {
        let tone: Vec<f32> = (0..BLOCK * 4).map(|i| 0.1 * (i as f32 / 48000.0 * hz * std::f32::consts::TAU).sin()).collect();
        let last = tone.as_chunks::<BLOCK>().0.iter().fold([0.0; BANDS], |_, b| ear.hear(b));
        (0..BANDS).max_by(|a, b| last[*a].total_cmp(&last[*b])).unwrap()
    };
    let bands = [200.0, 500.0, 1000.0, 2000.0, 4000.0, 7000.0].map(|hz| loudest(&mut ear, hz));
    assert!(bands.is_sorted() && bands[0] < 3 && bands[5] > 21, "{bands:?}");
    assert!((0..4).map(|_| level(&ear.hear(&[0.0; BLOCK]))).is_sorted_by(|a, b| a >= b), "it fades");
    assert!(level(&ear.hear(&[0.0; BLOCK])) < -95.0, "silence is silence");
}

#[test]
fn four_times_are_enough_to_know_the_words() {
    let mut room = Room::new();
    let takes = taught(&mut room);
    assert_eq!(takes.len(), TAKES);
    let mut finder = Finder::new(&takes);
    let mut times = |finder: &mut Finder, which: u32, speed: f32, db: f32| -> usize {
        room.sounds(&made_up(which, speed, db)).iter().filter(|s| finder.hear(s, 2.1)).count()
    };
    for (speed, db) in [(1.0, -20.0), (1.15, -14.0), (0.88, -30.0), (1.08, -36.0)] {
        assert_eq!(times(&mut finder, 1, speed, db), 1, "said {speed} as fast at {db} dB");
    }
    let wrong: usize = (2..42).map(|which| times(&mut finder, which, 1.0, -20.0)).sum();
    assert_eq!(wrong, 0, "other words");
    assert_eq!(times(&mut finder, 1, 1.05, -22.0), 1, "and it still knows them afterwards");
}

#[test]
fn words_that_sound_different_are_asked_for_again() {
    let mut room = Room::new();
    let mut lesson = Lesson::new(Vec::new());
    room.sounds(&[]).iter().for_each(|s| _ = lesson.hear(s));
    let mut say = |lesson: &mut Lesson, voice: &[f32]| room.sounds(voice).iter().filter_map(|s| lesson.hear(s)).collect::<Vec<Said>>();
    assert_eq!(say(&mut lesson, &made_up(1, 1.0, -20.0)), [Said::Good]);
    assert_eq!(say(&mut lesson, &made_up(7, 1.0, -20.0)), [Said::Different]);
    assert_eq!(say(&mut lesson, &made_up(1, 1.05, -20.0)), [Said::Good]);
    let cut = made_up(1, 1.0, -20.0);
    assert_eq!(say(&mut lesson, &cut[..BLOCK * 20]), [Said::Short]);
    let long: Vec<f32> = (1..5).flat_map(|w| made_up(w, 1.0, -20.0)).collect();
    assert_eq!(say(&mut lesson, &long), [Said::Long]);
    assert_eq!((lesson.good().len(), lesson.done().is_some()), (2, false), "only the ones that fit count");
    assert_eq!(say(&mut lesson, &made_up(1, 0.95, -20.0)), [Said::Good]);
    assert_eq!(say(&mut lesson, &made_up(1, 1.0, -26.0)), [Said::Good]);
    let known = lesson.done().unwrap();
    assert_eq!(known.len(), TAKES);

    let mut more = Lesson::new(known);
    assert_eq!(say(&mut more, &[]), []);
    assert_eq!(more.wanted(), 1);
    assert_eq!(say(&mut more, &made_up(9, 1.0, -20.0)), [Said::Different]);
    assert!(more.done().is_none());
    assert_eq!(say(&mut more, &made_up(1, 1.2, -12.0)), [Said::Good]);
    assert_eq!(more.done().unwrap().len(), TAKES + 1);
}

#[test]
fn the_words_are_kept_and_forgotten() {
    let dir = std::env::temp_dir().join(format!("mimiclip-words-{}", std::process::id()));
    assert!(load(&dir).is_empty());
    let mut room = Room::new();
    let takes = taught(&mut room);
    store(&dir, &takes).unwrap();
    let again = load(&dir);
    assert_eq!(again.iter().map(Vec::len).collect::<Vec<_>>(), takes.iter().map(Vec::len).collect::<Vec<_>>());
    assert!(alike(&again[0], &takes[0]) < 0.05, "{}", alike(&again[0], &takes[0]));
    let size = std::fs::metadata(dir.join(FILE)).unwrap().len();
    assert!(size < 60_000, "{size} bytes");
    let odd = Kept { takes: vec![vec![vec![1; BANDS - 1]]] };
    crate::account::write_locked(&dir.join(FILE), &odd).unwrap();
    assert!(load(&dir).is_empty(), "a file that doesn't fit is ignored");
    forget(&dir);
    assert!(!dir.join(FILE).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_the_microphone_is_listened_to() {
    use crate::config::TrackKind;
    use crate::loud::Ears;
    let ears = Ears::new(eframe::egui::Context::default());
    let tracks = [TrackKind::Game, TrackKind::Chat, TrackKind::Mic];
    let say = |voice: &[f32], on: TrackKind| {
        let quiet = vec![0.0; PAUSE * BLOCK];
        let place = tracks.iter().position(|t| *t == on).unwrap();
        let frame = |v: &f32| (0..6).map(|i| if i / 2 == place { *v } else { 0.0 }).collect::<Vec<f32>>();
        let bytes: Vec<u8> = quiet.iter().chain(voice).chain(&quiet).flat_map(frame).flat_map(f32::to_le_bytes).collect();
        bytes.chunks(BLOCK * 6 * 4).for_each(|b| ears.listen(b, &tracks));
    };
    ears.words.teach(Some(Vec::new()));
    say(&made_up(1, 1.0, -20.0), TrackKind::Mic);
    assert_eq!(ears.words.progress().unwrap().good, 0, "off means off");
    ears.words.set(true, Sure::Normal);
    say(&made_up(1, 1.0, -20.0), TrackKind::Chat);
    assert_eq!(ears.words.progress().unwrap(), Progress { wanted: TAKES, ..Default::default() });
    for speed in [1.0, 1.05, 0.95, 1.0] {
        assert_eq!(ears.words.learned(), None);
        say(&made_up(1, speed, -20.0), TrackKind::Mic);
    }
    ears.words.know(&ears.words.learned().unwrap());
    assert_eq!((ears.words.progress(), ears.words.heard()), (None, None));
    say(&made_up(1, 1.03, -24.0), TrackKind::Chat);
    assert_eq!(ears.words.heard(), None, "a friend said it");
    say(&made_up(1, 1.03, -24.0), TrackKind::Mic);
    assert!(ears.words.heard().is_some());
    ears.words.know(&[]);
    say(&made_up(1, 1.03, -24.0), TrackKind::Mic);
    assert!(ears.words.heard().is_none() && ears.words.like().is_none());
}

#[test]
#[ignore = "reads spoken words and chatter (48 kHz mono, raw f32) from the folder in MIMICLIP_VOICES"]
fn real_voices_are_understood() {
    let dir = std::path::PathBuf::from(std::env::var("MIMICLIP_VOICES").unwrap());
    let read = |start: &str| -> Vec<Vec<f32>> {
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
        files.retain(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(start)));
        files.sort();
        files.iter().map(|p| std::fs::read(p).unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()).collect()
    };
    let mut room = Room::new();
    let mut lesson = Lesson::new(Vec::new());
    room.sounds(&[]).iter().for_each(|s| _ = lesson.hear(s));
    for take in read("take") {
        room.sounds(&take).iter().for_each(|s| _ = lesson.hear(s));
    }
    let mut finder = Finder::new(&lesson.done().unwrap());
    let mut times = |sound: &[f32]| room.sounds(sound).iter().filter(|s| finder.hear(s, 2.1)).count();
    let (chat, live) = (read("chat"), read("live"));
    let (mut wrong, mut found) = (0, 0);
    for (i, talk) in chat.iter().enumerate() {
        wrong += times(talk);
        found += live.iter().skip(i).step_by(chat.len()).filter(|l| times(l) > 0).count();
    }
    println!("{found} of {} understood, {wrong} times wrong", live.len());
    assert!(found * 100 >= live.len() * 90 && wrong <= 2);
}
