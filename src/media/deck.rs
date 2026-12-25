use super::{FrameWorker, Picture, Player, RgbaFrame};
use crate::hold::Hold;
use eframe::egui;
use std::time::{Duration, Instant};

const REST: Duration = Duration::from_millis(120);
const CALM: Duration = Duration::from_millis(300);
pub const SAME: f64 = 0.02;

pub trait Shows {
    fn film(&self) -> &Player;

    fn begins(&self) -> f64 {
        self.film().start_pos
    }
}

impl Shows for Player {
    fn film(&self) -> &Player {
        self
    }
}

struct Place<K, P> {
    at: f64,
    cue: Option<K>,
    since: Instant,
    calm: bool,
    asked: bool,
    shown: bool,
    ready: Option<P>,
}

pub struct Deck<K, P = Player> {
    ctx: egui::Context,
    stills: FrameWorker,
    place: Option<Place<K, P>>,
    moved: Option<Instant>,
    played: bool,
}

impl<K: PartialEq, P: Shows> Deck<K, P> {
    pub fn new(ctx: &egui::Context) -> Deck<K, P> {
        Deck { ctx: ctx.clone(), stills: FrameWorker::new(ctx.clone()), place: None, moved: None, played: false }
    }

    pub fn play(&mut self, cue: &K, start: impl FnOnce(&K, &egui::Context) -> P) -> P {
        self.played = true;
        let ready = self.place.take().filter(|p| p.cue.as_ref() == Some(cue)).and_then(|p| p.ready);
        ready.unwrap_or_else(|| start(cue, &self.ctx))
    }

    pub fn leave(&mut self) {
        self.place = None;
    }

    pub fn rest(
        &mut self,
        at: f64,
        cue: Option<K>,
        start: impl FnOnce(&K, &egui::Context) -> P,
        still: Picture,
    ) -> Option<(f64, RgbaFrame)> {
        if self.place.as_ref().is_none_or(|p| p.at != at || p.cue != cue) {
            let now = Instant::now();
            let calm = self.moved.replace(now).is_none_or(|t| now - t >= CALM);
            let asked = std::mem::take(&mut self.played);
            self.place = Some(Place { at, cue, since: now, calm, asked, shown: false, ready: None });
        }
        let place = self.place.as_mut()?;
        let (held, here) = self.ctx.input(|i| (i.pointer.any_down(), i.focused));
        let cue = place.cue.as_ref().filter(|_| here);
        if cue.is_none() {
            place.ready = None;
        }
        if let Some(cue) = cue.filter(|_| place.ready.is_none()) {
            let left = REST.saturating_sub(place.since.elapsed());
            if place.calm || (!held && left.is_zero()) {
                place.ready = Some(start(cue, &self.ctx));
            } else if !held {
                self.ctx.request_repaint_after(left);
            }
        }
        let film = place.ready.as_ref().map(P::film);
        let here = place.ready.as_ref().is_some_and(|p| (p.begins() - at).abs() <= SAME);
        let comes = here && (place.shown || film.is_some_and(|p| !p.is_finished()));
        if !comes && !place.asked && (held || cue.is_none() || film.is_some()) {
            place.asked = true;
            self.stills.ask(at, still);
        }
        let late = self.stills.result.hold().take().filter(|(t, _)| held || (t - at).abs() <= SAME);
        if place.shown || !comes {
            return late;
        }
        let first = film.and_then(Player::first);
        place.shown = first.is_some();
        first.or(late)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{PlayRequest, Probe, Speed, probe, still_at};
    use super::*;
    use std::path::PathBuf;

    struct Table {
        ctx: egui::Context,
        deck: Deck<PlayRequest>,
        film: PathBuf,
        src: Probe,
        starts: usize,
    }

    impl Table {
        fn new(name: &str) -> Table {
            let film = std::env::temp_dir().join(format!("mimiclip-{name}-{}.mp4", std::process::id()));
            let made = std::process::Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=6"])
                .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
                .arg(&film)
                .status();
            assert!(made.unwrap().success());
            let (ctx, src) = (egui::Context::default(), probe(&film).unwrap());
            Table { deck: Deck::new(&ctx), ctx, film, src, starts: 0 }
        }

        fn cue(&self, start: f64) -> PlayRequest {
            let (path, src) = (self.film.clone(), self.src.clone());
            PlayRequest { path, start, end: 6.0, speed: Speed::Normal, width: 320, fps: src.fps, src, volumes: vec![], duck: None }
        }

        fn frame(&mut self, at: f64, cue: f64, (held, focused): (bool, bool)) -> Option<f64> {
            let was = self.ctx.input(|i| i.pointer.any_down());
            let (pos, button, modifiers) = (egui::Pos2::ZERO, egui::PointerButton::Primary, egui::Modifiers::NONE);
            let press = egui::Event::PointerButton { pos, button, pressed: held, modifiers };
            let events = if was == held { vec![] } else { vec![egui::Event::PointerMoved(pos), press] };
            self.ctx.run_ui(egui::RawInput { focused, events, ..Default::default() }, |_| {}).drop_without_applying_deltas();
            let still = still_at(&self.film, at, 320, &self.src);
            let (cue, starts) = (self.cue(cue), &mut self.starts);
            let start = |cue: &PlayRequest, ctx: &egui::Context| {
                *starts += 1;
                Player::start(cue, ctx)
            };
            self.deck.rest(at, Some(cue), start, still).map(|(t, _)| t)
        }

        fn wait(&mut self, at: f64, cue: f64, how: (bool, bool)) -> Option<f64> {
            let began = Instant::now();
            while began.elapsed().as_secs() < 5 {
                if let Some(t) = self.frame(at, cue, how) {
                    return Some(t);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            None
        }
    }

    impl Drop for Table {
        fn drop(&mut self) {
            self.deck.leave();
            std::thread::sleep(Duration::from_millis(200));
            let _ = std::fs::remove_file(&self.film);
        }
    }

    const CALMLY: (bool, bool) = (false, true);
    const DRAGGING: (bool, bool) = (true, true);
    const ELSEWHERE: (bool, bool) = (false, false);

    #[test]
    fn a_paused_clip_has_a_player_ready() {
        let mut t = Table::new("deck-ready");
        assert_eq!(t.wait(1.0, 1.0, CALMLY), Some(1.0), "the ready player brings the picture");
        assert_eq!((t.starts, t.frame(1.0, 1.0, CALMLY)), (1, None), "and only once");
        let cue = t.cue(1.0);
        let p = t.deck.play(&cue, |_, _| panic!("there is one already"));
        assert_eq!(p.first().map(|f| f.0), Some(1.0));
        drop(p);

        std::thread::sleep(CALM);
        t.frame(6.0, 0.0, CALMLY);
        assert_eq!(t.starts, 2, "at the end the beginning is ready");
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(t.frame(6.0, 0.0, CALMLY), None, "the last picture stays");
        let other = t.cue(3.0);
        let mut fresh = false;
        t.deck.play(&other, |cue, ctx| {
            fresh = true;
            Player::start(cue, ctx)
        });
        assert!(fresh, "a player for another place is no use");
    }

    #[test]
    fn dragging_and_other_windows_only_get_pictures() {
        let mut t = Table::new("deck-drag");
        t.frame(0.5, 0.5, DRAGGING);
        assert_eq!(t.starts, 1, "a single click is served at once");
        for i in 1..=20 {
            t.frame(0.5 + f64::from(i) * 0.1, 0.5 + f64::from(i) * 0.1, DRAGGING);
            std::thread::sleep(Duration::from_millis(16));
        }
        assert_eq!(t.wait(2.5, 2.5, DRAGGING).map(|t| (0.5..=2.5).contains(&t)), Some(true));
        assert_eq!(t.starts, 1, "no player while it moves");
        let let_go = Instant::now();
        while t.starts < 2 && let_go.elapsed().as_secs() < 5 {
            t.frame(2.5, 2.5, CALMLY);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(t.starts, 2, "one after it was let go");

        std::thread::sleep(CALM);
        assert_eq!(t.wait(4.0, 4.0, ELSEWHERE), Some(4.0));
        assert_eq!(t.starts, 2, "no player while another window is in front");
        t.frame(4.0, 4.0, CALMLY);
        assert_eq!(t.starts, 3);
    }
}
