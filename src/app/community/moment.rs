use super::along::Along;
use super::groups::{listed, some, ticks};
use super::share::Goes;
use super::watch::fetched;
use super::*;
use crate::export::{Edit, Preset};
use crate::library::Asked;
use crate::media::{self, Speed};
use crate::mix::Film;
use crate::recorder::RecState;
use crate::social::{Attached, History, Message, Moment};

const DAY: i64 = 86_400;
const AROUND: f64 = 5.0;
const ENOUGH: f64 = 0.5;
const NEARLY_ALL: f64 = 0.85;
const CLOSE_BY: f64 = 180.0;
const LONGEST: f64 = 600.0;
const CAN_ASK: i64 = 29 * DAY;
const STILL_NEW: i64 = DAY;
const STILL_WAITS: i64 = 3 * DAY;
const STILL_LOOKS: i64 = 14 * DAY;
const MOST_ASKS: usize = 100;
const MOST_PEOPLE: usize = 20;

struct Asking {
    clip: PathBuf,
    moment: Moment,
    with: Vec<String>,
    asked: Vec<String>,
    picked: Option<Vec<String>>,
}

#[derive(Default)]
pub(super) struct Moments {
    asking: Option<Asking>,
    came: HashMap<i64, Vec<Message>>,
}

pub(in crate::app) struct Sign {
    pub text: String,
    pub tip: &'static str,
    pub here: bool,
}

pub(super) fn moment_of(clip: &Clip) -> Option<Moment> {
    clip.span().map(|(from, to)| Moment { at: to.round() as i64, secs: (to - from).max(1.0) })
}

fn age(m: &Moment) -> i64 {
    jiff::Timestamp::now().as_second() - m.at
}

fn shared((from, to): (f64, f64), m: &Moment) -> f64 {
    let end = m.at as f64;
    (to.min(end) - from.max(end - m.secs)) / m.secs.min(to - from)
}

fn best<'a>(clips: impl Iterator<Item = &'a Clip>, m: &Moment) -> Option<(&'a Clip, bool)> {
    let near = clips.filter(|c| c.is_film()).filter_map(|c| {
        let at = c.span()?;
        let (share, away) = (shared(at, m), (at.1 - m.at as f64).abs());
        (share >= ENOUGH || away <= CLOSE_BY).then_some((c, share, at.1 - at.0, away))
    });
    let rank = |x: &(&Clip, f64, f64, f64)| if x.1 >= ENOUGH { (x.1.min(NEARLY_ALL), -x.2) } else { (0.0, -x.3) };
    let (clip, share, ..) = near.max_by(|a, b| rank(a).partial_cmp(&rank(b)).unwrap_or(std::cmp::Ordering::Equal))?;
    Some((clip, share >= ENOUGH))
}

fn part((from, to): (f64, f64), m: &Moment) -> Option<(f64, f64)> {
    let whole = to - from;
    let start = (m.at as f64 - m.secs - AROUND - from).clamp(0.0, whole);
    let end = (m.at as f64 + AROUND - from).clamp(0.0, whole);
    (end - start >= 1.0 && (start > 1.0 || end < whole - 1.0)).then_some((start, end))
}

fn described(m: &Moment) -> String {
    let secs = if m.secs < 90.0 { format!("{:.0} s", m.secs) } else { media::clock(m.secs) };
    format!("{} · {secs}", social::capital(&social::when(m.at)))
}

fn reaches_back(to: f64, kept: f64) -> Option<u32> {
    (to <= kept).then(|| (to + AROUND).min(kept).ceil() as u32)
}

pub(super) enum Reply {
    Send(PathBuf),
    Pick,
    Save(u32),
    Open(PathBuf),
}

impl App {
    pub(in crate::app) fn can_ask(&self) -> bool {
        self.cfg.together.ask && self.community_on() && self.client().is_some() && self.accounts.about.as_ref().is_some_and(|a| a.asks)
    }

    pub(in crate::app) fn can_ask_about(&self, clip: &Clip) -> bool {
        let good = clip.is_film() && clip.duration() <= LONGEST;
        good && self.can_ask() && moment_of(clip).is_some_and(|m| age(&m) < CAN_ASK)
    }

    pub(in crate::app) fn answers_for(&self, clip: &Clip) -> Vec<Message> {
        let came = &self.community.moments.came;
        clip.meta.asked.iter().filter_map(|a| came.get(&a.n)).flatten().cloned().collect()
    }

    pub(in crate::app) fn angle_sign(&self, clip: &Clip) -> Option<Sign> {
        let (with, asked) = (&clip.meta.with, &clip.meta.asked);
        if (with.is_empty() && asked.is_empty()) || !self.cfg.together.show_who || !self.can_ask_about(clip) {
            return None;
        }
        let old = moment_of(clip).map_or(i64::MAX, |m| age(&m));
        let came = |a: &Asked| self.community.moments.came.get(&a.n).map_or(0, Vec::len);
        let here: usize = asked.iter().filter(|a| !a.done).map(came).sum();
        let waits = asked.iter().any(|a| !a.done && came(a) == 0);
        if here > 0 {
            let text = if here == 1 { "1 angle is here".into() } else { format!("{here} angles are here") };
            return Some(Sign { text, tip: "Opens all angles with them in it", here: true });
        }
        if waits && old < STILL_WAITS {
            let tip = "Nothing came yet. Click to ask somebody else too.";
            return Some(Sign { text: "Asked for angles".into(), tip, here: false });
        }
        let new = asked.is_empty() && old < STILL_NEW;
        new.then(|| Sign { text: format!("With {}", some(with.len(), "friend", "friends")), tip: "Ask for their angle", here: false })
    }

    pub(in crate::app) fn sign_clicked(&mut self, clip: &Clip) {
        if clip.meta.asked.iter().any(|a| !a.done && self.community.moments.came.contains_key(&a.n)) {
            self.open_angles(std::slice::from_ref(&clip.path));
        } else {
            self.open_asking(clip);
        }
    }

    pub(super) fn load_answers(&mut self) {
        if !self.can_ask() || !self.community.stale("answers", 900) {
            return;
        }
        let recent = self.lib.clips.iter().filter(|c| moment_of(c).is_some_and(|m| age(&m) < STILL_LOOKS));
        let mut asks: Vec<i64> = recent.flat_map(|c| c.meta.asked.iter().map(|a| a.n)).collect();
        if asks.is_empty() {
            self.community.fresh.insert("answers", Instant::now());
            return;
        }
        asks.sort_unstable_by(|a, b| b.cmp(a));
        asks.truncate(MOST_ASKS);
        let of = asks.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let path = social::address("/v1/chat/angles", &[("of", &of)]);
        self.ask(
            "answers",
            "",
            move |c| c.get::<History>(&path),
            |app, page| {
                app.community.moments.came.clear();
                page.messages.into_iter().for_each(|m| app.keep_answer(m));
            },
        );
    }

    fn keep_answer(&mut self, m: Message) {
        let Some(n) = m.answers.filter(|_| m.file.as_ref().is_some_and(Attached::is_video)) else { return };
        let all = self.community.moments.came.entry(n).or_default();
        all.retain(|x| x.n != m.n);
        all.push(m);
    }

    fn asked_with(&self, n: i64) -> Option<&Clip> {
        self.lib.clips.iter().find(|c| c.meta.asked.iter().any(|a| a.n == n))
    }

    pub(super) fn answer_came(&mut self, m: &Message) -> bool {
        let mine = self.accounts.me.as_ref().is_some_and(|me| me.key == m.from);
        let Some(clip) = m.answers.filter(|_| !mine).and_then(|n| self.asked_with(n)).map(|c| c.path.clone()) else { return false };
        self.keep_answer(m.clone());
        if self.mix.is_open_for(&clip) {
            self.get_angle(clip, m.clone());
        }
        true
    }

    pub(super) fn answer_gone(&mut self, n: i64) {
        let came = &mut self.community.moments.came;
        came.values_mut().for_each(|all| all.retain(|m| m.n != n));
        came.retain(|_, all| !all.is_empty());
    }

    fn name_of(&mut self, m: &Message) -> String {
        if !m.name.is_empty() {
            return m.name.clone();
        }
        let friend = self.friends().iter().find(|f| f.key == m.from).map(|f| f.shown().to_string());
        friend.or_else(|| self.member_name(&m.from).map(str::to_string)).unwrap_or_default()
    }

    pub(in crate::app) fn get_angle(&mut self, clip: PathBuf, m: Message) {
        let who = self.name_of(&m);
        let (Some(file), Some(ask)) = (m.file, m.answers) else { return };
        self.ask(
            "get-angle",
            &m.n.to_string(),
            move |c| {
                let path = fetched(c, &file.url)?;
                let probe = media::probe(&path).ok_or_else(|| Trouble::from("That clip can't be read.".to_string()))?;
                Ok(Film { path, probe })
            },
            move |app, film| {
                app.angle_came(&clip, film, who);
                app.lib.update_meta(&clip, |x| x.asked.iter_mut().filter(|a| a.n == ask).for_each(|a| a.done = true));
            },
        );
    }

    pub(in crate::app) fn angles_coming(&self) -> usize {
        self.community.busy.keys().filter(|(what, _)| *what == "get-angle").count()
    }

    pub(in crate::app) fn open_asking(&mut self, clip: &Clip) {
        let Some(moment) = moment_of(clip) else { return };
        let asked = clip.meta.asked.iter().map(|a| a.who.clone()).collect();
        self.community.moments.asking = Some(Asking { clip: clip.path.clone(), moment, with: clip.meta.with.clone(), asked, picked: None });
    }

    fn who_to_ask(&mut self, with: &[String]) -> (Vec<Card>, Vec<Card>) {
        let (there, mut others): (Vec<Card>, Vec<Card>) = self.friends().into_iter().partition(|f| with.contains(&f.key));
        others.splice(..0, self.group_cards());
        (there, others)
    }

    fn send_asks(&mut self, a: &Asking, picked: &[Card]) {
        let when = social::when(a.moment.at);
        let text = format!("Can you send me your clip from {when}? The newest MimiClip finds it for you.");
        for card in picked {
            let (clip, key, name) = (a.clip.clone(), card.key.clone(), card.shown().to_string());
            let body = json!({ "to": key, "text": text, "ask": { "at": a.moment.at, "secs": a.moment.secs.round() as i64 } });
            self.ask(
                "ask-angle",
                &card.key,
                move |c| c.act("/v1/chat/send", body),
                move |app, v| {
                    let Ok(m) = serde_json::from_value::<Message>(v["message"].clone()) else { return };
                    app.lib.update_meta(&clip, |x| x.asked.push(Asked { n: m.n, who: key, done: false }));
                    app.message_came(m);
                    app.toast(format!("Asked {} for their angle", hide::them(&name)), GREEN());
                },
            );
        }
    }

    pub(super) fn asking_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut a) = self.community.moments.asking.take() else { return };
        let ((there, others), look) = (self.who_to_ask(&a.with), self.look());
        let known = self.community.circle.is_some();
        let left = |c: &&Card| !a.asked.contains(&c.key);
        let usual = || there.iter().filter(left).map(|c| c.key.clone()).collect();
        let mut picked: Vec<String> = a.picked.take().unwrap_or_else(usual);
        let stranger = |k: &&String| known && there.iter().all(|t| t.key != **k);
        let strangers: Vec<String> = a.with.iter().filter(stranger).filter_map(|k| self.member_name(k)).map(str::to_string).collect();
        let all: Vec<&Card> = there.iter().chain(&others).collect();
        let asked: Vec<String> = all.iter().filter(|c| a.asked.contains(&c.key)).map(|c| c.shown().to_string()).collect();
        let (mut send, mut close) = (false, false);
        let shown = theme::dialog(ctx, "ask-angle", 440.0, |ui| {
            ui.label(RichText::new("Ask for their angle").font(font_bold(20.0)).color(WHITE()));
            note(ui, "They get a message with a button that sends you their clip of this moment. It's up to them if they press it.");
            ui.add_space(8.0);
            if self.list_line(ui, "friends", !known) && all.is_empty() {
                note(ui, "Add some friends first. You do that on the Community page.");
            }
            let open = self.streamer.uncover(ui, "ask-angle", "Your friends are");
            if open.is_some() {
                let pics = &mut self.community.pics;
                if !there.is_empty() {
                    theme::section_title(ui, "With you in Clip Together");
                    ui.push_id("there", |ui| ticks(ui, pics, &there, &mut picked, MOST_PEOPLE, &look));
                    ui.add_space(8.0);
                }
                if !others.is_empty() {
                    theme::section_title(ui, if there.is_empty() { "Friends and groups" } else { "Others" });
                    ticks(ui, pics, &others, &mut picked, MOST_PEOPLE, &look);
                }
                if !strangers.is_empty() {
                    let isnt = if strangers.len() == 1 { "isn't" } else { "aren't" };
                    note(ui, &format!("{} {isnt} in your friends yet, so you can't message them.", listed(strangers)));
                }
                if !asked.is_empty() {
                    note(ui, &format!("You've already asked {}.", listed(asked)));
                }
            }
            ui.add_space(12.0);
            theme::button_row(ui, |ui| {
                send = theme::primary_button(ui, "Ask", GREEN(), open.is_some() && !picked.is_empty()).clicked();
                close = theme::ghost_button(ui, "Cancel").clicked();
            });
        });
        if send {
            let cards: Vec<Card> = all.into_iter().filter(|c| picked.contains(&c.key)).cloned().collect();
            self.send_asks(&a, &cards);
        } else if !close && !shown.should_close() {
            a.picked = known.then_some(picked);
            self.community.moments.asking = Some(a);
        }
    }

    fn still_in_the_buffer(&self, m: &Moment) -> Option<u32> {
        let RecState::Running { since } = &self.rec.state else { return None };
        let kept = since.elapsed().as_secs_f64().min(f64::from(self.replay_secs()));
        reaches_back(age(m) as f64 + m.secs, kept)
    }

    pub(super) fn ask_box(&mut self, ui: &mut egui::Ui, m: &Message, moment: Moment, state: Option<bool>) -> Option<Reply> {
        let mut reply = None;
        let sending = self.community.parcels.answers(m.n);
        let mine = best(self.lib.clips.iter(), &moment).map(|(c, sure)| (c.clone(), sure));
        let kept = self.still_in_the_buffer(&moment).filter(|_| mine.as_ref().is_none_or(|m| !m.1));
        egui::Frame::new().fill(BG2()).corner_radius(theme::corner(R_MD)).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width().min(340.0));
            ui.label(RichText::new(described(&moment)).font(font_semi(13.0)).color(WHITE()));
            let Some(answered) = state else { return };
            if answered || sending {
                return note(ui, if answered { "You sent yours." } else { "Yours is on its way." });
            }
            if let Some((clip, sure)) = &mine {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(200.0, 112.0), Sense::hover());
                ui.painter().rect_filled(rect, theme::corner(R_SM), BG3());
                let ctx = ui.ctx().clone();
                if let Some(t) = self.thumb(&ctx, clip, &mut 1) {
                    egui::Image::new(&t).corner_radius(theme::corner(R_SM)).paint_at(ui, rect);
                }
                let cut = clip.span().and_then(|s| part(s, &moment)).is_some();
                note(
                    ui,
                    match (sure, cut) {
                        (true, true) => "You have it too. Only the part around that moment is sent.",
                        (true, false) => "You have it too.",
                        (false, _) => "You don't have a clip of exactly then. This one is the closest.",
                    },
                );
            } else {
                note(ui, "You don't have a clip of that moment.");
            }
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if let Some(secs) = kept
                    && theme::mini_main(ui, "Save it now", GREEN()).on_hover_text("Your replay buffer still has it").clicked()
                {
                    reply = Some(Reply::Save(secs));
                }
                if let Some((clip, sure)) = &mine {
                    let send = if *sure { theme::mini_main(ui, "Send my clip", GREEN()) } else { theme::mini_button(ui, "Send this one") };
                    if send.clicked() {
                        reply = Some(Reply::Send(clip.path.clone()));
                    }
                }
                if theme::mini_button(ui, if mine.is_some() { "Another one…" } else { "Pick a clip…" }).clicked() {
                    reply = Some(Reply::Pick);
                }
            });
        });
        reply
    }

    pub(super) fn answer_box(&mut self, ui: &mut egui::Ui, ask: i64) -> Option<Reply> {
        let clip = self.asked_with(ask)?.path.clone();
        let open = theme::mini_main(ui, "Open all angles", BLUE()).on_hover_text("Puts it next to your clip of the same moment");
        open.clicked().then_some(Reply::Open(clip))
    }

    pub(super) fn reply_to(&mut self, ask: &Message, reply: Reply) {
        match reply {
            Reply::Open(clip) => self.open_angles(&[clip]),
            Reply::Save(secs) => _ = self.queue_save(Some(secs), Cause::Me),
            Reply::Send(clip) => self.send_angle(ask, &clip),
            Reply::Pick => match self.pick_media("Pick your clip of that moment") {
                Some((_, true, _)) => self.toast("That's a picture. Pick a clip.", PINK()),
                Some((file, ..)) => self.send_angle(ask, &file),
                None => {}
            },
        }
    }

    fn send_angle(&mut self, ask: &Message, file: &Path) {
        let Some((to, name)) = self.community.talk.as_ref().map(|t| (t.with.key.clone(), t.with.shown().to_string())) else { return };
        let clip = self.lib.clips.iter().find(|c| c.path == file);
        let edit = clip.zip(ask.ask).and_then(|(clip, moment)| {
            let at = clip.span().filter(|at| shared(*at, &moment) >= ENOUGH)?;
            let (from, end) = part(at, &moment)?;
            let plain = self.copy_settings(clip, Preset::High, Codec::H264);
            Some(Edit { segments: vec![(from, end, Speed::Normal)], ..Edit::whole(clip.meta.probe.as_ref()?, plain) })
        });
        self.send_parcel(Along::plain(file.into(), false), edit, Goes::Chat { to, name, text: String::new(), answers: Some(ask.n) });
    }
}

#[cfg(debug_assertions)]
impl App {
    pub(super) fn dev_ask(&mut self, which: &str) -> bool {
        let with: Vec<String> = self.friends().iter().take(2).map(|f| f.key.clone()).collect();
        let films = self.lib.clips.iter().filter(|c| !c.is_shot && c.meta.probe.is_some());
        let films: Vec<PathBuf> = films.map(|c| c.path.clone()).collect();
        if with.is_empty() || films.is_empty() {
            return false;
        }
        for (i, path) in films.iter().enumerate() {
            let asked = (i > 0).then(|| Asked { n: i as i64, who: with[0].clone(), done: false });
            self.lib.update_meta(path, |m| (m.with, m.asked) = (with.clone(), asked.into_iter().collect()));
        }
        self.community.moments.came.insert(2, vec![Message::default()]);
        self.view = View::Library;
        if which == "who" {
            let clip = self.lib.clips.iter().find(|c| c.path == films[films.len() - 1]).cloned();
            clip.into_iter().for_each(|c| self.open_asking(&c));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::ClipMeta;
    use std::time::{Duration, UNIX_EPOCH};

    const NOW: u64 = 1_800_000_000;

    fn clip(name: &str, ended: u64, secs: f64) -> Clip {
        let probe = media::Probe { duration: secs, ..Default::default() };
        Clip {
            path: name.into(),
            size: 1,
            modified: UNIX_EPOCH + Duration::from_secs(ended),
            is_export: false,
            is_shot: false,
            dims: None,
            meta: ClipMeta { probe: Some(probe), ..Default::default() },
        }
    }

    fn name(found: Option<(&Clip, bool)>) -> (&str, bool) {
        found.map_or(("", false), |(c, sure)| (c.path.to_str().unwrap(), sure))
    }

    #[test]
    fn the_clip_of_the_same_moment_is_found() {
        let theirs = clip("theirs", NOW, 30.0);
        let m = moment_of(&theirs).unwrap();
        assert_eq!((m.at, m.secs), (NOW as i64, 30.0));
        let all = [
            clip("before", NOW - 60, 30.0),
            clip("same", NOW + 2, 30.0),
            clip("evening", NOW + 3600, 7200.0),
            clip("later", NOW + 90, 60.0),
        ];
        assert_eq!(name(best(all.iter(), &m)), ("same", true), "the shorter one of two that show it");
        assert_eq!(name(best(all[2..].iter(), &m)), ("evening", true), "a full recording has it too");
        assert_eq!(name(best(all[3..].iter(), &m)), ("later", false), "nothing shows it, so the closest one is offered");
        assert_eq!(name(best([clip("old", NOW - 400, 30.0)].iter(), &m)), ("", false));
        let short = [clip("short", NOW - 4, 10.0)];
        assert_eq!(name(best(short.iter(), &m)), ("short", true), "a short clip inside of it is fine");
        let mut shot = clip("shot", NOW, 30.0);
        shot.is_shot = true;
        assert!(best([shot].iter(), &m).is_none());
    }

    #[test]
    fn a_copy_keeps_the_moment_it_shows() {
        let m = Moment { at: NOW as i64, secs: 30.0 };
        let mut cut = clip("cut", NOW + 86_400, 12.0);
        assert_eq!(name(best([cut.clone()].iter(), &m)), ("", false), "the file is from a day later");
        cut.meta.shows = Some((NOW as f64 - 15.0, NOW as f64 - 3.0));
        assert_eq!(name(best([cut.clone()].iter(), &m)), ("cut", true));
        assert_eq!(moment_of(&cut).map(|m| (m.at, m.secs)), Some((NOW as i64 - 3, 12.0)));
        let mut montage = clip("montage", NOW, 30.0);
        montage.meta.mixed = true;
        assert!(best([montage.clone()].iter(), &m).is_none() && moment_of(&montage).is_none(), "that isn't one moment");
    }

    #[test]
    fn only_the_part_around_the_moment_is_sent() {
        let m = Moment { at: NOW as i64, secs: 30.0 };
        let at = |ended: u64, secs: f64| part(clip("x", ended, secs).span().unwrap(), &m);
        assert_eq!(at(NOW, 30.0), None, "all of it");
        assert_eq!(at(NOW + 3600, 7200.0), Some((3565.0, 3605.0)));
        assert_eq!(at(NOW + 1, 120.0), Some((84.0, 120.0)));
        assert_eq!(at(NOW + 60, 90.0), Some((0.0, 35.0)));
        assert_eq!(at(NOW + 600, 60.0), None);
    }

    #[test]
    fn the_replay_buffer_is_only_offered_while_it_still_has_it() {
        assert_eq!(reaches_back(40.0, 120.0), Some(45));
        assert_eq!(reaches_back(118.0, 120.0), Some(120));
        assert_eq!(reaches_back(121.0, 120.0), None);
    }
}
