use super::Clip;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

const GRACE: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limits {
    pub bytes: u64,
    pub age: Option<Duration>,
    pub keep_imported: bool,
    pub keep_sessions: bool,
}

impl Limits {
    pub fn spares(&self, c: &Clip) -> bool {
        let m = &c.meta;
        let asked = (self.keep_imported && m.imported.is_some()) || (self.keep_sessions && m.session);
        m.favorite || m.spared || c.is_export || c.is_shot || asked
    }

    fn oldest_first<'a>(&self, clips: &'a [Clip]) -> Vec<&'a Clip> {
        let mut all: Vec<&Clip> = clips.iter().filter(|c| !self.spares(c)).collect();
        all.sort_by_key(|c| c.modified);
        all
    }

    fn is_over(&self, total: u64) -> bool {
        self.bytes > 0 && total > self.bytes
    }

    fn is_old(&self, age: Duration) -> bool {
        self.age.is_some_and(|most| age > most)
    }
}

pub fn days(n: u32) -> Option<Duration> {
    (n > 0).then(|| Duration::from_secs(u64::from(n) * 86400))
}

fn age_of(c: &Clip, now: SystemTime) -> Option<Duration> {
    now.duration_since(c.modified).ok().filter(|age| *age > GRACE)
}

pub fn to_remove(clips: &[Clip], limits: &Limits, soon: impl Fn(&Clip) -> u64, now: SystemTime) -> Vec<PathBuf> {
    let all = limits.oldest_first(clips);
    let mut total: u64 = all.iter().map(|c| soon(c)).sum();
    let mut out = vec![];
    for c in all {
        if age_of(c, now).is_some_and(|age| limits.is_old(age) || limits.is_over(total)) {
            total = total.saturating_sub(soon(c));
            out.push(c.path.clone());
        }
    }
    out
}

pub fn to_shrink<'a>(
    clips: &'a [Clip],
    limits: &Limits,
    cleanup: Option<&Limits>,
    small: impl Fn(&Clip) -> Option<u64>,
    now: SystemTime,
) -> Vec<(&'a Clip, u64)> {
    let mut total: u64 = cleanup.map_or(0, |l| l.oldest_first(clips).iter().map(|c| c.size).sum());
    let mut out = vec![];
    for c in limits.oldest_first(clips) {
        let (Some(age), Some(small)) = (age_of(c, now), small(c)) else { continue };
        let counted = cleanup.filter(|l| !l.spares(c));
        if counted.is_some_and(|l| l.is_old(age)) {
            continue;
        }
        if limits.is_old(age) || counted.is_some_and(|l| l.is_over(total)) {
            if counted.is_some() {
                total = total.saturating_sub(c.size.saturating_sub(small));
            }
            out.push((c, small));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::ClipMeta;

    fn today() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86400)
    }

    fn clip(name: &str, size: u64, days_old: u64) -> Clip {
        Clip {
            path: PathBuf::from(name),
            size,
            modified: today() - Duration::from_secs(days_old * 86400),
            is_export: false,
            is_shot: false,
            dims: None,
            meta: ClipMeta::default(),
        }
    }

    fn with(mut c: Clip, change: impl FnOnce(&mut Clip)) -> Clip {
        change(&mut c);
        c
    }

    fn keeping(bytes: u64, age: Option<Duration>) -> Limits {
        Limits { bytes, age, keep_imported: true, keep_sessions: true }
    }

    fn removed(clips: &[Clip], limits: Limits) -> Vec<String> {
        to_remove(clips, &limits, |c| c.size, today()).iter().map(|p| p.display().to_string()).collect()
    }

    fn some() -> Vec<Clip> {
        vec![
            clip("new", 10, 1),
            with(clip("old-fav", 10, 50), |c| c.meta.favorite = true),
            with(clip("old-export", 10, 60), |c| c.is_export = true),
            clip("oldest", 10, 40),
            clip("middle", 10, 20),
        ]
    }

    #[test]
    fn keeps_favourites_and_exports_and_goes_oldest_first() {
        let mut clips = some();
        assert_eq!(removed(&clips, keeping(15, None)), ["oldest", "middle"]);
        assert!(removed(&clips, keeping(30, None)).is_empty());
        assert_eq!(removed(&clips, keeping(0, days(30))), ["oldest"]);
        assert!(removed(&clips, keeping(0, None)).is_empty());
        clips.push(with(clip("session", 500, 30), |c| c.meta.session = true));
        assert!(removed(&clips, keeping(30, None)).is_empty(), "a long recording doesn't push clips out");
        assert_eq!(removed(&clips, Limits { keep_sessions: false, ..keeping(30, None) }), ["oldest", "session"]);
    }

    #[test]
    fn clips_that_were_brought_back_stay() {
        let clips = [clip("oldest", 10, 40), with(clip("brought-back", 10, 50), |c| c.meta.spared = true)];
        assert_eq!(removed(&clips, keeping(5, days(30))), ["oldest"]);
        assert!(removed(&clips, keeping(15, None)).is_empty(), "it doesn't push others out either");
    }

    #[test]
    fn never_trashes_a_clip_that_was_just_saved() {
        let fresh = with(clip("just-saved", 100, 0), |c| c.modified = today() - Duration::from_secs(5));
        assert!(removed(&[fresh, with(clip("fav", 1000, 9), |c| c.meta.favorite = true)], keeping(50, None)).is_empty());
    }

    #[test]
    fn imported_clips_are_kept_unless_the_user_says_otherwise() {
        let clips = [clip("mine", 10, 60), with(clip("from-medal", 10, 60), |c| c.meta.imported = Some("Medal".into()))];
        assert_eq!(removed(&clips, keeping(0, days(30))), ["mine"]);
        assert_eq!(removed(&clips, Limits { keep_imported: false, ..keeping(0, days(30)) }).len(), 2);
        assert!(removed(&clips, keeping(15, None)).is_empty());
    }

    #[test]
    fn old_clips_get_smaller_before_any_are_removed() {
        let clips = some();
        let small = |c: &Clip| (c.path.as_os_str() != "middle").then_some(3);
        let picked = |limits: &Limits, cleanup: Option<&Limits>| -> Vec<String> {
            to_shrink(&clips, limits, cleanup, small, today()).iter().map(|(c, _)| c.title()).collect()
        };
        let month = keeping(0, days(30));
        assert_eq!(picked(&month, None), ["oldest"]);
        assert_eq!(picked(&keeping(0, days(90)), None), Vec::<String>::new());
        let (tight, tighter) = (keeping(25, None), keeping(17, None));
        assert_eq!(picked(&keeping(0, days(90)), Some(&tight)), ["oldest"], "30 is over 25, and one smaller clip is enough");
        assert_eq!(picked(&keeping(0, days(90)), Some(&tighter)), ["oldest", "new"]);
        let soon = |c: &Clip| small(c).unwrap_or(c.size);
        assert!(to_remove(&clips, &tight, soon, today()).is_empty(), "the smaller copies fit, so nothing goes");
        assert_eq!(to_remove(&clips, &keeping(12, None), soon, today()), [PathBuf::from("oldest"), PathBuf::from("middle")]);
        assert!(picked(&month, Some(&keeping(0, days(35)))).is_empty(), "no work on a clip that is about to go");
    }
}
