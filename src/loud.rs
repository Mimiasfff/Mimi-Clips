use crate::config::{LoudSettings, Loudness, TrackKind};
use crate::hold::Hold;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const FRAMES: usize = 480;
const WINDOW: usize = 20;
const FIRST: u32 = 1000;
const LEARNED: u32 = 500;
const SILENCE: f32 = -90.0;
const FAINTEST: f32 = -65.0;
const QUIETEST_SHOUT: f32 = -42.0;
const RUMBLE: f32 = 0.9806;
const HISS: f32 = 0.48;

impl Loudness {
    fn over(self, kind: TrackKind) -> f32 {
        match (kind, self) {
            (TrackKind::Mic, Loudness::Raised) => 7.0,
            (TrackKind::Mic, Loudness::Shouting) => 10.0,
            (TrackKind::Mic, Loudness::Screaming) => 14.0,
            (_, Loudness::Raised) => 5.0,
            (_, Loudness::Shouting) => 7.5,
            (_, Loudness::Screaming) => 10.0,
        }
    }
}

fn lasts(kind: TrackKind) -> u32 {
    if kind == TrackKind::Mic { 35 } else { 50 }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Meter {
    pub now: f32,
    pub line: Option<f32>,
}

#[derive(Default)]
struct Filter {
    heard: [f32; 2],
    kept: [f32; 2],
    soft: f32,
}

impl Filter {
    fn voice(&mut self, mut x: f32) -> f32 {
        for i in 0..2 {
            let y = RUMBLE * (self.kept[i] + x - self.heard[i]);
            (self.heard[i], self.kept[i]) = (x, y);
            x = y;
        }
        self.soft += HISS * (x - self.soft);
        self.soft
    }
}

#[derive(Default)]
struct Voice {
    filter: Filter,
    window: VecDeque<f32>,
    blocks: u32,
    spoken: u32,
    now: f32,
    floor: f32,
    usual: f32,
    busy: f32,
    over: u32,
}

impl Voice {
    fn level(&mut self, block: impl Iterator<Item = f32>) -> f32 {
        let (mut sum, mut n) = (0.0, 0);
        for x in block {
            sum += self.filter.voice(x).powi(2);
            n += 1;
        }
        self.window.push_back(sum / n.max(1) as f32);
        if self.window.len() > WINDOW {
            self.window.pop_front();
        }
        let mean = self.window.iter().sum::<f32>() / self.window.len() as f32;
        (10.0 * (mean + 1e-9).log10()).max(SILENCE)
    }

    fn line(&self, over: f32) -> Option<f32> {
        (self.spoken >= LEARNED).then(|| (self.usual + over).max(QUIETEST_SHOUT))
    }

    fn hear(&mut self, block: impl Iterator<Item = f32>, over: f32, lasts: u32) -> bool {
        let now = self.level(block);
        self.now = now;
        if self.blocks == 0 {
            self.floor = now;
        }
        let step = if self.blocks < FIRST { 0.5 } else { 0.05 };
        self.blocks = self.blocks.saturating_add(1);
        self.floor += if now > self.floor { step * 0.15 } else { -step * 0.85 };
        if now > (self.floor + 10.0).max(FAINTEST) {
            self.learn(now, over);
        }
        let loud = self.line(over).is_some_and(|line| now >= line);
        self.over = if loud { self.over + 1 } else { self.over.saturating_sub(1) };
        let fires = self.over >= lasts;
        if fires {
            self.over = 0;
        }
        fires
    }

    fn learn(&mut self, now: f32, over: f32) {
        if self.spoken == 0 {
            self.usual = now;
        }
        let loud = self.line(over).is_some_and(|line| now >= line);
        self.busy += (f32::from(u8::from(loud)) - self.busy) / 2000.0;
        let step = match () {
            () if self.spoken < LEARNED => 0.06,
            () if self.busy > 0.5 => 0.03,
            () if loud => 0.001,
            () => 0.004,
        };
        self.usual += if now > self.usual { step } else { -step };
        self.spoken = self.spoken.saturating_add(1);
    }
}

#[derive(Default)]
struct Heard {
    mic: Voice,
    chat: Voice,
    last: Option<Instant>,
}

impl Heard {
    fn voice(&mut self, kind: TrackKind) -> Option<&mut Voice> {
        match kind {
            TrackKind::Mic => Some(&mut self.mic),
            TrackKind::Chat => Some(&mut self.chat),
            _ => None,
        }
    }
}

pub struct Ears {
    on: AtomicBool,
    how: Mutex<LoudSettings>,
    heard: Mutex<Heard>,
    pub words: crate::words::Listener,
    wake: eframe::egui::Context,
}

impl Ears {
    pub fn new(wake: eframe::egui::Context) -> Arc<Ears> {
        let words = crate::words::Listener::new(wake.clone());
        Arc::new(Ears { on: AtomicBool::new(false), how: Mutex::default(), heard: Mutex::default(), words, wake })
    }

    pub fn set(&self, how: &LoudSettings, on: bool) {
        self.on.store(on, Ordering::Relaxed);
        let mut now = self.how.hold();
        if *now != *how {
            now.clone_from(how);
        }
    }

    pub fn heard(&self) -> Option<Instant> {
        self.heard.hold().last.take()
    }

    pub fn meter(&self, kind: TrackKind) -> Option<Meter> {
        let over = self.how.hold().from.over(kind);
        let mut heard = self.heard.hold();
        let voice = heard.voice(kind).filter(|v| v.blocks > 0)?;
        Some(Meter { now: voice.now, line: voice.line(over) })
    }

    pub fn listen(&self, bytes: &[u8], tracks: &[TrackKind]) {
        let (loud, words) = (self.on.load(Ordering::Relaxed), self.words.is_on());
        if !(loud || words) || tracks.is_empty() {
            return;
        }
        let how = self.how.hold().clone();
        let mut heard = self.heard.hold();
        let stride = tracks.len() * 2;
        for block in bytes.chunks_exact(FRAMES * stride * 4) {
            let samples = block.as_chunks::<4>().0;
            let mono = |i: usize| {
                let at = move |frame: &[[u8; 4]], side: usize| f32::from_le_bytes(frame[2 * i + side]);
                samples.chunks_exact(stride).map(move |f| (at(f, 0) + at(f, 1)) / 2.0)
            };
            if let Some(mic) = tracks.iter().position(|k| *k == TrackKind::Mic).filter(|_| words) {
                self.words.hear(mono(mic));
            }
            for (i, kind) in tracks.iter().enumerate().filter(|(_, k)| loud && how.listens_to(**k)) {
                let Some(voice) = heard.voice(*kind) else { continue };
                if voice.hear(mono(i), how.from.over(*kind), lasts(*kind)) {
                    heard.last = Some(Instant::now());
                    self.wake.request_repaint();
                }
            }
        }
    }
}

#[cfg(any(all(test, windows), debug_assertions))]
pub fn made_up_voice(secs: f32, db: f32) -> Vec<u8> {
    let at = |i: usize| {
        let t = i as f32 / 48000.0;
        let speaks = (t / 5.0).fract() < 0.6;
        10f32.powf(if speaks { db } else { -75.0 } / 20.0) * (t * 300.0 * std::f32::consts::TAU).sin()
    };
    (0..(secs * 48000.0) as usize).map(at).flat_map(|v| [v, v]).flat_map(f32::to_le_bytes).collect()
}

#[cfg(any(windows, test))]
pub struct Tap<W> {
    pub to: W,
    pub ears: Arc<Ears>,
    pub tracks: Vec<TrackKind>,
}

#[cfg(any(windows, test))]
impl<W: std::io::Write> std::io::Write for Tap<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.to.write_all(bytes)?;
        self.ears.listen(bytes, &self.tracks);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.to.flush()
    }
}

#[cfg(unix)]
pub struct Listener(std::process::Child);

#[cfg(unix)]
impl Listener {
    pub fn start(kind: TrackKind, source: &str, ears: Arc<Ears>) -> std::io::Result<Listener> {
        use std::io::Read;
        use std::process::Stdio;
        let mut child = crate::process::command("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-f", "pulse", "-i", source])
            .args(["-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut sound = child.stdout.take().ok_or_else(|| std::io::Error::other("FFmpeg has no output"))?;
        std::thread::spawn(move || {
            let mut block = [0u8; FRAMES * 8];
            while sound.read_exact(&mut block).is_ok() {
                ears.listen(&block, &[kind]);
            }
        });
        Ok(Listener(child))
    }
}

#[cfg(unix)]
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Noise(u32);

    impl Noise {
        fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
        }
    }

    struct Person {
        voice: Voice,
        noise: Noise,
        at: usize,
    }

    impl Person {
        fn new() -> Person {
            Person { voice: Voice::default(), noise: Noise(7), at: 0 }
        }

        fn sound(&mut self, secs: f32, from: Loudness, kind: TrackKind, loud: impl Fn(f32) -> f32) -> u32 {
            let mut fired = 0;
            for _ in 0..(secs * 100.0) as usize {
                let block: Vec<f32> = (0..FRAMES)
                    .map(|_| {
                        self.at += 1;
                        let t = self.at as f32 / 48000.0;
                        let hum = (t * 180.0 * std::f32::consts::TAU).sin() + 0.6 * (t * 700.0 * std::f32::consts::TAU).sin();
                        10f32.powf(loud(t) / 20.0) * (0.5 * hum + 0.4 * self.noise.next())
                    })
                    .collect();
                fired += u32::from(self.voice.hear(block.into_iter(), from.over(kind), lasts(kind)));
            }
            fired
        }

        fn talks(&mut self, secs: f32, db: f32) -> u32 {
            self.sound(secs, Loudness::Shouting, TrackKind::Mic, move |t| {
                let word = (t * 4.0).fract() < 0.7 && (t / 5.0).fract() < 0.6;
                if word { db + 3.0 * (t * 1.7).sin() } else { -70.0 }
            })
        }

        fn shouts(&mut self, secs: f32, db: f32) -> u32 {
            self.sound(secs, Loudness::Shouting, TrackKind::Mic, move |_| db)
        }
    }

    #[test]
    fn talking_is_never_loud_but_shouting_is() {
        for usual in [-20.0, -32.0, -45.0] {
            let mut p = Person::new();
            assert_eq!(p.talks(120.0, usual), 0, "just talking at {usual} dB");
            assert!(p.shouts(1.0, usual + 14.0) > 0, "a shout after talking at {usual} dB");
            p.shouts(1.0, -70.0);
            assert_eq!(p.talks(20.0, usual), 0, "and back to normal");
        }
    }

    #[test]
    fn laughing_counts_and_short_bangs_do_not() {
        let mut p = Person::new();
        p.talks(60.0, -34.0);
        let clicks = |t: f32| if (t * 7.0).fract() < 0.05 { -12.0 } else { -70.0 };
        assert_eq!(p.sound(10.0, Loudness::Shouting, TrackKind::Mic, clicks), 0, "a keyboard");
        let bang = |t: f32| if (t / 2.0).fract() < 0.05 { -6.0 } else { -70.0 };
        assert_eq!(p.sound(10.0, Loudness::Shouting, TrackKind::Mic, bang), 0, "a mug put down hard");
        let laugh = |t: f32| if (t * 5.0).fract() < 0.55 { -18.0 } else { -45.0 };
        assert!(p.sound(2.0, Loudness::Shouting, TrackKind::Mic, laugh) > 0);
    }

    #[test]
    fn it_has_to_know_a_voice_first() {
        let mut p = Person::new();
        assert_eq!(p.shouts(3.0, -10.0), 0, "nothing to compare with yet");
        let mut p = Person::new();
        assert_eq!(p.sound(60.0, Loudness::Raised, TrackKind::Mic, |_| -80.0), 0);
        assert_eq!(p.voice.spoken, 0, "silence isn't talking");
        assert_eq!(p.voice.line(7.0), None);
    }

    #[test]
    fn a_louder_microphone_is_the_new_normal_after_a_while() {
        let mut p = Person::new();
        p.talks(120.0, -44.0);
        let first = p.talks(60.0, -28.0);
        let later = p.talks(60.0, -28.0);
        assert!(first > 0 && later == 0, "{first} then {later}");
    }

    #[test]
    fn how_loud_it_has_to_be_is_up_to_people() {
        let heard = |from, by: f32| {
            let mut p = Person::new();
            p.talks(60.0, -34.0);
            p.sound(1.5, from, TrackKind::Mic, move |_| -34.0 + by) > 0
        };
        assert_eq!(Loudness::ALL.map(|f| heard(f, 2.0)), [false, false, false]);
        assert_eq!(Loudness::ALL.map(|f| heard(f, 7.0)), [true, false, false]);
        assert_eq!(Loudness::ALL.map(|f| heard(f, 10.5)), [true, true, false]);
        assert_eq!(Loudness::ALL.map(|f| heard(f, 18.0)), [true, true, true]);
    }

    #[test]
    #[ignore = "reads speech from the raw 48 kHz stereo file in MIMICLIP_SPEECH"]
    fn real_speech_is_just_talking_until_it_is_louder() {
        let speech = std::fs::read(std::env::var("MIMICLIP_SPEECH").unwrap()).unwrap();
        let louder = |from: usize, by: f32| -> Vec<u8> {
            let by = 10f32.powf(by / 20.0);
            let samples = &speech[from * FRAMES * 8..].as_chunks::<4>().0;
            samples.iter().flat_map(|s| (f32::from_le_bytes(*s) * by).clamp(-1.0, 1.0).to_le_bytes()).collect()
        };
        let blocks = speech.len() / (FRAMES * 8);
        for (kind, name) in [(TrackKind::Mic, "microphone"), (TrackKind::Chat, "voice chat")] {
            for from in Loudness::ALL {
                let tries = [0, 3, 6, 9, 12, 15, 18].map(|by| {
                    let ears = Ears::new(eframe::egui::Context::default());
                    ears.set(&LoudSettings { from, ..Default::default() }, true);
                    let heard = |sound: Vec<u8>| {
                        sound
                            .as_chunks::<{ FRAMES * 8 }>()
                            .0
                            .iter()
                            .filter(|b| (ears.listen(*b, &[kind]), ears.heard().is_some()).1)
                            .count()
                    };
                    assert_eq!(heard(louder(0, -24.0)), 0, "{name}, {}: just talking", from.label());
                    (by, heard(louder(blocks - 600, by as f32 - 24.0)))
                });
                println!("{name}, {}: 6 s louder by {tries:?}", from.label());
            }
        }
    }

    #[test]
    fn it_only_listens_to_what_was_picked() {
        let ears = Ears::new(eframe::egui::Context::default());
        let mut how = LoudSettings { chat: false, ..Default::default() };
        let tracks = [TrackKind::Game, TrackKind::Chat, TrackKind::Mic];
        let mut sent = Vec::new();
        let block: Vec<u8> = (0..FRAMES * 6).flat_map(|i| (if i % 6 > 3 { 0.1f32 } else { 0.5 }).to_le_bytes()).collect();
        let mut tap = Tap { to: &mut sent, ears: ears.clone(), tracks: tracks.to_vec() };
        tap.write_all(&block).unwrap();
        assert_eq!(ears.meter(TrackKind::Mic), None, "off means off");
        ears.set(&how, true);
        tap.write_all(&block).unwrap();
        assert!(ears.meter(TrackKind::Mic).is_some() && ears.meter(TrackKind::Chat).is_none() && ears.meter(TrackKind::Game).is_none());
        how.chat = true;
        ears.set(&how, true);
        tap.write_all(&block).unwrap();
        assert!(ears.meter(TrackKind::Chat).is_some());
        assert_eq!(sent.len(), 3 * block.len(), "the recording gets every sound, changed by nothing");
    }
}
