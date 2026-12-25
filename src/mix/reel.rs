use std::path::PathBuf;

pub const PAUSE: f64 = 4.0 * 3600.0;
const SAME: f64 = 0.5;
const BEFORE: f64 = 0.65;
const LONGEST: f64 = 2.5;
const LEAST: f64 = 2.0;
const MOST_COUNTED: usize = 5;

#[derive(Clone, Debug, Default)]
pub struct Take {
    pub path: PathBuf,
    pub from: f64,
    pub to: f64,
    pub marks: Vec<f64>,
    pub extra: f64,
    pub session: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub path: PathBuf,
    pub from: f64,
    pub to: f64,
    pub mark: Option<f64>,
    pub at: f64,
}

impl Pick {
    pub fn secs(&self) -> f64 {
        self.to - self.from
    }

    fn span(&self) -> (f64, f64) {
        (self.at, self.at + self.secs())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reel {
    pub picks: Vec<Pick>,
    pub rest: Vec<Pick>,
}

pub fn evening(mut spans: Vec<(f64, f64)>) -> Option<(f64, f64)> {
    spans.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (mut from, to) = *spans.first()?;
    for s in &spans[1..] {
        if s.1 < from - PAUSE {
            break;
        }
        from = from.min(s.0);
    }
    Some((from, to))
}

fn shared(a: (f64, f64), b: (f64, f64)) -> f64 {
    let least = (a.1 - a.0).min(b.1 - b.0).max(0.1);
    (a.1.min(b.1) - a.0.max(b.0)) / least
}

fn around(t: &Take, first: f64, last: f64, each: f64) -> (f64, f64) {
    let whole = t.to - t.from;
    let to = (last - t.from + each * (1.0 - BEFORE)).min(whole);
    let from = (first - t.from - each * BEFORE).max(to - each * LONGEST).max(0.0);
    let to = to.max((from + each).min(whole));
    (from.min((to - each).max(0.0)), to)
}

pub fn reel(takes: &[Take], each: f64, most: f64, has: impl Fn(&Pick) -> bool) -> Reel {
    let mut marks: Vec<f64> = takes.iter().flat_map(|t| t.marks.iter().copied()).collect();
    marks.sort_by(f64::total_cmp);
    marks.dedup_by(|b, a| *b - *a < SAME);
    let inside = |t: &Take, m: f64| (t.from..=t.to).contains(&m);
    let in_a_clip = |m: f64| takes.iter().any(|t| !t.session && inside(t, m));
    let mut found: Vec<(f64, Pick, (f64, f64))> = vec![];
    for t in takes {
        let own: Vec<f64> = marks.iter().copied().filter(|m| inside(t, *m) && !(t.session && in_a_clip(*m))).collect();
        if own.is_empty() && !t.session {
            let whole = t.to - t.from;
            let from = (whole - each).max(0.0);
            let pick = Pick { path: t.path.clone(), from, to: whole, mark: None, at: t.from + from };
            found.push((t.extra, pick, (t.from, t.to)));
        }
        for run in own.chunk_by(|a, b| b - a <= each) {
            let last = run[run.len() - 1];
            let (from, to) = around(t, run[0], last, each);
            let pick = Pick { path: t.path.clone(), from, to, mark: Some(last - t.from), at: t.from + from };
            let span = pick.span();
            found.push((t.extra + 1.0 + run.len().min(MOST_COUNTED) as f64, pick, span));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.at.total_cmp(&a.1.at)));
    let mut kept: Vec<(Pick, (f64, f64))> = vec![];
    for (_, pick, span) in found {
        if !kept.iter().any(|k| shared(k.1, span) > 0.5) {
            kept.push((pick, span));
        }
    }
    let (mut made, mut secs) = (Reel::default(), 0.0);
    for pick in kept.into_iter().map(|k| k.0).filter(|p| !has(p)) {
        if made.picks.is_empty() || secs + pick.secs() <= most {
            secs += pick.secs();
            made.picks.push(pick);
        } else {
            made.rest.push(pick);
        }
    }
    for list in [&mut made.picks, &mut made.rest] {
        list.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
    for i in 1..made.picks.len() {
        let ends = made.picks[i - 1].span().1;
        let next = &mut made.picks[i];
        let twice = ends - next.at;
        if twice > 0.0 && next.mark.is_some() && next.secs() - twice >= LEAST {
            next.from += twice;
            next.at += twice;
        }
    }
    made
}
