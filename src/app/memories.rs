use super::*;
use crate::keep;
use jiff::{ZonedDateTime, civil::Date};
use std::time::SystemTime;

const FILE: &str = "memories";
const LOOKS: Duration = Duration::from_secs(5);
const MOST_YEARS: i16 = 20;

#[derive(Clone, Default)]
struct Found {
    clips: HashSet<PathBuf>,
    years: Vec<i16>,
    games: Vec<String>,
}

#[derive(Default)]
pub(super) struct Memories {
    hidden: String,
    found: Option<(Instant, bool, Found)>,
    pub only: bool,
}

impl Memories {
    pub fn load() -> Memories {
        Memories { hidden: keep::load(FILE), ..Default::default() }
    }

    #[cfg(all(test, windows))]
    pub fn look_again(&mut self) {
        self.found = None;
    }

    pub fn has(&self, clip: &Path) -> bool {
        self.found.as_ref().is_some_and(|f| f.2.clips.contains(clip))
    }

    pub fn name(&self) -> &'static str {
        match self.found.as_ref().map(|f| &f.2.years[..]) {
            Some([1]) => "A year ago today",
            _ => "On this day",
        }
    }
}

fn this_day(now: &ZonedDateTime) -> Vec<(i16, f64, f64)> {
    let today = now.date();
    let begins = |day: Date| Some(day.to_zoned_datetime(now.time_zone().clone()).ok()?.timestamp().as_second() as f64);
    let day = |back: i16| {
        let from = Date::new(today.year() - back, today.month(), today.day()).ok()?;
        let mut until = from.tomorrow().ok()?;
        if (until.month(), until.day()) == (2, 29) && !today.in_leap_year() {
            until = until.tomorrow().ok()?;
        }
        Some((back, begins(from)?, begins(until)?))
    };
    (1..=MOST_YEARS).filter_map(day).collect()
}

fn look(clips: &[Clip], shots: bool, now: &ZonedDateTime) -> Found {
    let (days, mut found) = (this_day(now), Found::default());
    for c in clips.iter().filter(|c| if shots { c.is_shot } else { c.is_film() }) {
        let made = c.modified.duration_since(SystemTime::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let at = c.span().map_or(made, |s| s.1);
        let Some((back, ..)) = days.iter().find(|(_, from, until)| (*from..*until).contains(&at)) else { continue };
        found.clips.insert(c.path.clone());
        if !found.years.contains(back) {
            found.years.push(*back);
        }
        if !c.meta.game.is_empty() && !found.games.contains(&c.meta.game) {
            found.games.push(c.meta.game.clone());
        }
    }
    found.years.sort_unstable();
    found
}

fn says(found: &Found, shots: bool, this_year: i16) -> String {
    let when = match &found.years[..] {
        [1] => "A year ago today".to_string(),
        [back] => format!("{back} years ago today"),
        years if years.len() > 3 => format!("On this day in {} earlier years", years.len()),
        years => {
            let years: Vec<String> = years.iter().rev().map(|back| (this_year - back).to_string()).collect();
            format!("On this day in {}", importing::and_list(&years))
        }
    };
    let n = found.clips.len();
    let what = if shots { "screenshot" } else { "clip" };
    format!("{when}: {n} {what}{}{}", if n == 1 { "" } else { "s" }, evening::from(&found.games))
}

impl App {
    pub(super) fn look_back(&mut self) {
        let shots = self.view == View::Screenshots;
        if !self.cfg.this_day {
            (self.memories.only, self.memories.found) = (false, None);
            return;
        }
        if self.memories.found.as_ref().is_none_or(|(at, of, _)| *of != shots || at.elapsed() > LOOKS) {
            let found = look(&self.lib.clips, shots, &ZonedDateTime::now());
            self.memories.only &= !found.clips.is_empty();
            self.memories.found = Some((Instant::now(), shots, found));
        }
    }

    pub(super) fn memories_banner(&mut self, ui: &mut egui::Ui) {
        let today = ZonedDateTime::now().date();
        let m = &mut self.memories;
        let Some((_, shots, found)) = m.found.as_ref().filter(|f| !f.2.clips.is_empty()) else { return };
        if m.only || m.hidden == today.to_string() {
            return;
        }
        let (mut hide, mut show) = (false, false);
        theme::banner(ui, &says(found, *shots, today.year()), |ui| {
            hide = theme::ghost_button(ui, "Not today").on_hover_text("Comes back on the next day that has some").clicked();
            show = theme::main_button(ui, "Show them", PINK()).clicked();
        });
        if hide {
            m.hidden = today.to_string();
            keep::save(FILE, &m.hidden);
        } else if show {
            m.only = true;
            (self.tab, self.game_filter, self.folder_filter) = (Tab::All, None, None);
            self.search.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::ClipMeta;

    fn at(time: &str) -> SystemTime {
        SystemTime::try_from(time.parse::<ZonedDateTime>().unwrap()).unwrap()
    }

    fn clip(name: &str, time: &str, game: &str) -> Clip {
        let meta = ClipMeta { game: game.into(), ..Default::default() };
        Clip { path: name.into(), size: 1, modified: at(time), is_export: false, is_shot: false, dims: None, meta }
    }

    #[test]
    fn only_this_day_in_earlier_years_counts() {
        let now: ZonedDateTime = "2026-12-25T14:00[Europe/London]".parse().unwrap();
        let clips = [
            clip("last year", "2025-12-25T23:59:30[Europe/London]", "Rust"),
            clip("early", "2023-12-25T00:00:00[Europe/London]", "VALORANT"),
            clip("today", "2026-12-25T10:00[Europe/London]", "Rust"),
            clip("day before", "2025-12-24T23:59:59[Europe/London]", "Rust"),
            clip("day after", "2025-12-26T00:00:00[Europe/London]", "Rust"),
            clip("no date", "1970-01-01T00:00[UTC]", ""),
        ];
        let found = look(&clips, false, &now);
        assert_eq!(found.clips, HashSet::from(["last year".into(), "early".into()]));
        assert_eq!(says(&found, false, 2026), "On this day in 2023 and 2025: 2 clips from Rust and VALORANT");
        assert!(look(&clips, true, &now).clips.is_empty());
        let one = look(&clips[..1], false, &now);
        assert_eq!(says(&one, false, 2026), "A year ago today: 1 clip from Rust");
        let long_ago = look(&clips[1..2], false, &now);
        assert_eq!(says(&long_ago, false, 2026), "3 years ago today: 1 clip from VALORANT");
    }

    #[test]
    fn the_29th_of_february_comes_up_every_year() {
        let days = |now: &str| {
            let hours = |(back, from, until): (i16, f64, f64)| (back, (until - from) / 3600.0);
            this_day(&now.parse().unwrap()).into_iter().map(hours).take(4).collect::<Vec<_>>()
        };
        assert_eq!(days("2027-02-28T12:00[UTC]"), [(1, 24.0), (2, 24.0), (3, 48.0), (4, 24.0)]);
        assert_eq!(days("2028-02-28T12:00[UTC]"), [(1, 24.0), (2, 24.0), (3, 24.0), (4, 24.0)]);
        assert_eq!(days("2028-02-29T12:00[UTC]"), [(4, 24.0), (8, 24.0), (12, 24.0), (16, 24.0)]);
    }

    #[test]
    fn many_years_are_counted_instead_of_listed() {
        let found = |years: &[i16]| Found { clips: HashSet::from(["a".into(), "b".into()]), years: years.to_vec(), games: vec![] };
        assert_eq!(says(&found(&[1, 2, 5]), true, 2026), "On this day in 2021, 2024 and 2025: 2 screenshots");
        assert_eq!(says(&found(&[1, 2, 5, 6]), true, 2026), "On this day in 4 earlier years: 2 screenshots");
    }
}
