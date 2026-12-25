use super::*;

const PATIENCE: f64 = 40.0;
const STEP: f64 = 9.0;

pub(in crate::app) struct Pace {
    file: PathBuf,
    how: String,
    first: f64,
    said: String,
    opened: Option<f64>,
    seen: (u8, usize),
    ready: Option<f64>,
    pressed: Option<(f64, f64)>,
    moving: Option<f64>,
    from: Option<(f64, f64)>,
    times: Vec<f32>,
    done: bool,
}

fn spent() -> (f64, f64) {
    use windows_sys::Win32::{Foundation::FILETIME, System::Threading::*};
    let mut t = [FILETIME::default(); 4];
    let [start, end, kernel, user] = &mut t;
    unsafe { GetProcessTimes(GetCurrentProcess(), start, end, kernel, user) };
    let secs = |t: &FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) as f64 / 1e7;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    (now + 11_644_473_600.0 - secs(&t[0]), secs(&t[2]) + secs(&t[3]))
}

impl Pace {
    pub fn wanted() -> Option<Pace> {
        Some(Pace {
            file: std::env::var_os("MIMICLIP_PACE")?.into(),
            how: std::env::var("MIMICLIP_PACE_HOW").unwrap_or_default(),
            first: 0.0,
            said: String::new(),
            opened: None,
            seen: (0, 0),
            ready: None,
            pressed: None,
            moving: None,
            from: None,
            times: vec![],
            done: false,
        })
    }

    pub fn push(&mut self, raw: &mut egui::RawInput, t: f64) {
        let modifiers = egui::Modifiers::NONE;
        if self.how == "scroll" && t > 4.0 {
            raw.events.push(egui::Event::PointerMoved(Pos2::new(700.0, 500.0)));
            let down = if ((t / 3.0) as u64).is_multiple_of(2) { -45.0 } else { 45.0 };
            let (unit, delta, phase) = (egui::MouseWheelUnit::Point, Vec2::new(0.0, down), egui::TouchPhase::Move);
            raw.events.push(egui::Event::MouseWheel { unit, delta, phase, source: egui::MouseWheelSource::Unknown, modifiers });
        }
        if self.how.starts_with("play") && self.pressed.is_none() && self.ready.is_some_and(|at| t > at) {
            self.pressed = Some((t, f64::NAN));
            let key = egui::Key::Space;
            raw.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
        }
    }

    fn note(&mut self, what: &str, since: f64) {
        self.said += &format!("{what} {:.0} ms | ", since * 1000.0);
    }

    fn follow(&mut self, t: f64, (picture, strips, at): (u8, usize, f64)) {
        let opened = *self.opened.get_or_insert(t);
        for (n, what) in [(1, "first picture"), (2, "sharp picture")] {
            if picture >= n && self.seen.0 < n {
                self.note(what, t - opened);
            }
        }
        if strips > self.seen.1 && (self.seen.1 == 0 || strips == 14) {
            self.note(&format!("{strips} timeline pictures"), t - opened);
        }
        self.seen = (picture, strips);
        if picture == 2 && strips == 14 || t - opened > PATIENCE {
            self.ready.get_or_insert(t + 1.0);
        }
        if let Some((when, was)) = &mut self.pressed
            && self.moving.is_none()
        {
            if was.is_nan() {
                *was = at;
            } else if at > *was {
                let waited = t - *when;
                self.note("playing", waited);
                self.moving = Some(t);
            }
        }
    }

    pub fn frame(&mut self, ctx: &egui::Context, cpu: Option<f32>, film: Option<(u8, usize, f64)>, editor: bool) {
        let t = ctx.input(|i| i.time);
        if self.done {
            return;
        }
        if self.first == 0.0 {
            self.first = spent().0;
            self.note("first frame", self.first);
        }
        if let Some(film) = film {
            self.follow(t, film);
        }
        let go = match (editor, self.how.starts_with("play")) {
            (true, true) => self.moving.map(|at| at + 1.0),
            (true, false) => self.ready,
            _ => Some(5.0),
        };
        if !self.how.is_empty() || (editor && go.is_none()) {
            ctx.request_repaint();
        }
        if go.is_none_or(|at| t < at) {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }
        let (at, used) = *self.from.get_or_insert_with(|| (t, spent().1));
        self.times.extend(cpu);
        if t - at < STEP {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(STEP));
            return;
        }
        let mut sorted: Vec<f32> = self.times.iter().map(|s| s * 1000.0).collect();
        sorted.sort_by(f32::total_cmp);
        let at_share = |share: f32| sorted[((sorted.len() - 1) as f32 * share) as usize];
        self.said += &format!(
            "{} frames in {:.1} s | a frame {:.2} ms, half {:.2}, 95 % {:.2}, longest {:.1} | processor {:.1} % of a core\n",
            sorted.len(),
            t - at,
            sorted.iter().sum::<f32>() / sorted.len() as f32,
            at_share(0.5),
            at_share(0.95),
            at_share(1.0),
            (spent().1 - used) / (t - at) * 100.0
        );
        let _ = std::fs::write(&self.file, &self.said);
        self.done = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}
