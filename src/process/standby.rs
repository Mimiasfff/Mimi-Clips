use crate::hold::Hold;
use std::process::Stdio;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

const SLOW: Duration = Duration::from_millis(150);
const STAYS: Duration = Duration::from_secs(120);
const SOON: Duration = Duration::from_secs(30);
const LATE: Duration = Duration::from_secs(600);

struct Spare {
    program: &'static str,
    waits: bool,
    wanted: Option<Instant>,
    quick: Option<(Instant, Duration)>,
}

static SPARES: Mutex<[Spare; 2]> = Mutex::new([Spare::new("ffmpeg"), Spare::new("ffprobe")]);

impl Spare {
    const fn new(program: &'static str) -> Spare {
        Spare { program, waits: false, wanted: None, quick: None }
    }

    fn wakes(&mut self, now: Instant) -> bool {
        self.wanted = Some(now);
        let wakes = !self.waits && self.quick.is_none_or(|(at, rest)| now - at > rest);
        self.waits |= wakes;
        wakes
    }

    fn left(&self, now: Instant) -> Option<Duration> {
        STAYS.checked_sub(now - self.wanted?).filter(|left| !left.is_zero())
    }

    fn leaves(&mut self, now: Instant, slow: bool) {
        let rest = self.quick.map_or(SOON, |(_, rest)| (rest * 2).min(LATE));
        (self.waits, self.quick) = (false, (!slow).then_some((now, rest)));
    }
}

pub fn wanted(program: &str) {
    let mut all = SPARES.hold();
    if let Some(i) = all.iter().position(|s| s.program == program)
        && all[i].wakes(Instant::now())
    {
        thread::spawn(move || wait(i));
    }
}

fn wait(i: usize) {
    let program = SPARES.hold()[i].program;
    let mut cmd = super::plain(program);
    cmd.args(["-v", "quiet", "-f", "s16le", "-i", "pipe:0"]);
    if program == "ffmpeg" {
        cmd.args(["-f", "null", "-"]);
    }
    let began = Instant::now();
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let slow = began.elapsed() > SLOW;
    let left = || SPARES.hold()[i].left(Instant::now());
    if let (Ok(child), true) = (child.as_mut(), slow) {
        while let Some(rest) = left()
            && matches!(child.try_wait(), Ok(None))
        {
            thread::sleep(rest);
        }
    }
    drop(child);
    SPARES.hold()[i].leaves(Instant::now(), slow);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spare_only_waits_where_starting_is_slow() {
        let (mut spare, t0) = (Spare::new("ffmpeg"), Instant::now());
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        assert!(spare.wakes(at(0)) && !spare.wakes(at(1)), "one is enough");
        assert_eq!(spare.left(at(31)), Some(Duration::from_secs(90)), "it stays while it's needed");
        assert_eq!(spare.left(at(121)), None);
        spare.leaves(at(121), true);
        assert!(spare.wakes(at(122)), "and comes back at once");

        spare.leaves(at(122), false);
        assert!(!spare.wakes(at(130)) && spare.wakes(at(153)), "a quick PC is asked again later");
        spare.leaves(at(153), false);
        assert!(!spare.wakes(at(200)) && spare.wakes(at(214)), "less and less often");
        for _ in 0..9 {
            spare.leaves(at(300), false);
        }
        assert!(!spare.wakes(at(900)) && spare.wakes(at(901)));
    }

    #[test]
    fn starting_is_quick_once_a_spare_waits() {
        wanted("ffmpeg");
        thread::sleep(Duration::from_millis(1500));
        let start = |_| {
            let began = Instant::now();
            assert!(super::super::command("ffmpeg").arg("-version").stdout(Stdio::null()).status().unwrap().success());
            began.elapsed()
        };
        let best = (0..8).map(start).min().unwrap();
        println!("{best:?} with a spare: {}", SPARES.hold()[0].waits);
        assert!(best < Duration::from_millis(500), "{best:?}");
    }
}
