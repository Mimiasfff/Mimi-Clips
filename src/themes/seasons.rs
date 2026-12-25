use super::{THEMES, Theme, find};
use crate::config::Seasons;
use jiff::civil::Date;
use std::sync::LazyLock;

type Day = (i8, i8);

const DAYS: [(&str, Day, Day); 3] = [("halloween", (10, 24), (11, 1)), ("christmas", (12, 12), (12, 27)), ("new-year", (12, 30), (1, 2))];
const YEAR: [&str; 4] = ["winter", "spring", "summer", "autumn"];
const SOUTH: &[&str] = &[
    "Africa/Blantyre",
    "Africa/Gaborone",
    "Africa/Harare",
    "Africa/Johannesburg",
    "Africa/Lusaka",
    "Africa/Maputo",
    "Africa/Maseru",
    "Africa/Mbabane",
    "Africa/Windhoek",
    "America/Araguaina",
    "America/Argentina/",
    "America/Asuncion",
    "America/Bahia",
    "America/Buenos_Aires",
    "America/Campo_Grande",
    "America/Cuiaba",
    "America/La_Paz",
    "America/Lima",
    "America/Montevideo",
    "America/Porto_Velho",
    "America/Punta_Arenas",
    "America/Recife",
    "America/Santiago",
    "America/Sao_Paulo",
    "Antarctica/",
    "Atlantic/Stanley",
    "Australia/",
    "Indian/Antananarivo",
    "Indian/Mauritius",
    "Indian/Reunion",
    "Pacific/Auckland",
    "Pacific/Chatham",
    "Pacific/Fiji",
    "Pacific/Noumea",
    "Pacific/Tongatapu",
];

fn is_south(zone: &str) -> bool {
    SOUTH.iter().any(|s| zone == *s || (s.ends_with('/') && zone.starts_with(s)))
}

pub fn south(cfg: &Seasons) -> bool {
    static HERE: LazyLock<bool> = LazyLock::new(|| jiff::tz::TimeZone::system().iana_name().is_some_and(is_south));
    cfg.south.unwrap_or(*HERE)
}

fn on(day: Date, days: bool, south: bool) -> &'static str {
    let at = (day.month(), day.day());
    let within = |from: Day, to: Day| if from <= to { (from..=to).contains(&at) } else { at >= from || at <= to };
    let special = DAYS.iter().find(|(_, from, to)| days && within(*from, *to)).map(|(id, ..)| *id);
    special.unwrap_or_else(|| YEAR[(day.month() as usize % 12 / 3 + if south { 2 } else { 0 }) % YEAR.len()])
}

fn next(day: Date, days: bool, south: bool) -> Option<(Date, &'static str)> {
    let now = on(day, days, south);
    let ahead = std::iter::successors(day.tomorrow().ok(), |d| d.tomorrow().ok()).take(366);
    ahead.map(|d| (d, on(d, days, south))).find(|(_, id)| *id != now)
}

fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

fn theme(id: &str) -> &'static Theme {
    &THEMES[find(id)]
}

pub fn now(cfg: &Seasons) -> &'static Theme {
    theme(on(today(), cfg.days, south(cfg)))
}

pub fn says(cfg: &Seasons) -> String {
    let (day, south) = (today(), south(cfg));
    let now = theme(on(day, cfg.days, south)).name;
    match next(day, cfg.days, south) {
        Some((when, id)) => format!("Right now: {now}. Next: {}, from {}.", theme(id).name, when.strftime("%b %-d")),
        None => format!("Right now: {now}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(month: i8, day: i8) -> Date {
        Date::new(2026, month, day).unwrap()
    }

    #[test]
    fn every_day_has_its_look() {
        for (month, day, north, south) in [
            (1, 1, "new-year", "new-year"),
            (1, 2, "new-year", "new-year"),
            (1, 3, "winter", "summer"),
            (2, 28, "winter", "summer"),
            (3, 1, "spring", "autumn"),
            (5, 31, "spring", "autumn"),
            (6, 1, "summer", "winter"),
            (8, 31, "summer", "winter"),
            (9, 1, "autumn", "spring"),
            (10, 23, "autumn", "spring"),
            (10, 24, "halloween", "halloween"),
            (11, 1, "halloween", "halloween"),
            (11, 2, "autumn", "spring"),
            (12, 1, "winter", "summer"),
            (12, 12, "christmas", "christmas"),
            (12, 27, "christmas", "christmas"),
            (12, 28, "winter", "summer"),
            (12, 30, "new-year", "new-year"),
        ] {
            assert_eq!((on(at(month, day), true, false), on(at(month, day), true, true)), (north, south), "{month}/{day}");
        }
        assert_eq!((on(at(12, 25), false, false), on(at(10, 31), false, true)), ("winter", "spring"), "only the seasons");
        let mut day = at(1, 1);
        while day.year() == 2026 {
            for (days, south) in [(true, false), (true, true), (false, false), (false, true)] {
                let id = on(day, days, south);
                assert_eq!((theme(id).id, theme(id).group), (id, "Seasons"));
            }
            day = day.tomorrow().unwrap();
        }
    }

    #[test]
    fn the_next_look_is_known() {
        assert_eq!(next(at(12, 25), true, false), Some((at(12, 28), "winter")));
        assert_eq!(next(at(12, 28), true, false), Some((at(12, 30), "new-year")));
        assert_eq!(next(at(12, 31), true, true), Some((Date::new(2027, 1, 3).unwrap(), "summer")));
        assert_eq!(next(at(12, 25), false, false), Some((Date::new(2027, 3, 1).unwrap(), "spring")));
    }

    #[test]
    fn the_time_zone_tells_when_winter_is() {
        for zone in ["Australia/Sydney", "America/Argentina/Buenos_Aires", "America/Sao_Paulo", "Pacific/Auckland", "Africa/Johannesburg"] {
            assert!(is_south(zone), "{zone}");
        }
        for zone in ["Europe/London", "America/New_York", "Asia/Tokyo", "Africa/Cairo", "America/Bogota", "Pacific/Honolulu", "Australia"] {
            assert!(!is_south(zone), "{zone}");
        }
        let cfg = Seasons { south: Some(true), ..Default::default() };
        assert!(south(&cfg));
    }
}
