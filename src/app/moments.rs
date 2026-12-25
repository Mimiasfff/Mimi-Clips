use super::settings::{card, hint};
use super::*;
use crate::config::{Act, MomentSettings};
use crate::moments::files::{self, Outcome, Placed};
use crate::moments::{Game, League, Listener, News, Rocket, act, pick};
use std::sync::mpsc::Sender;

const STILL_THERE: Duration = Duration::from_secs(75);
const LAUNCH_OPTION: &str = "-gamestateintegration";
#[cfg(windows)]
const ABOUT: &str = "MimiClip can save a clip by itself when something happens in your game, like an ace or a goal, when someone shouts, or when something you've shown it is on screen. It only uses what games officially share with apps on this computer and the recording it makes anyway, and never touches the game while it runs. All of it stays on this computer, unless you turn on “Show me clips from my matches”.";
#[cfg(unix)]
const ABOUT: &str = "MimiClip can save a clip by itself when something happens in your game, like an ace or a goal, or when someone shouts. It only uses what these games officially share with apps on this computer, and never touches the game while it runs. What it hears stays on this computer, unless you turn on “Show me clips from my matches”.";
#[cfg(windows)]
const OTHER_GAMES: &str = "Games with a card of their own have an official way to share this. For any other game, show MimiClip what to look out for under “Things on screen”.";
#[cfg(unix)]
const OTHER_GAMES: &str = "Only games with an official way to share this have a card here.";
const RIOT: &str = "MimiClip isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Rank {
    Loud,
    #[cfg(windows)]
    Sign(usize),
    Game(Game, usize),
}

#[derive(Clone, Debug, PartialEq)]
struct Waiting {
    first: Instant,
    last: Instant,
    rank: Rank,
    title: String,
}

impl Waiting {
    fn join(old: Option<Waiting>, new: Waiting) -> Waiting {
        let Some(old) = old else { return new };
        let stays = match (old.rank, new.rank) {
            (Rank::Game(a, was), Rank::Game(b, is)) => a == b && was > is,
            (was, is) => was > is,
        };
        Waiting { first: old.first.min(new.first), last: old.last.max(new.last), ..if stays { old } else { new } }
    }

    fn length(&self, now: Instant, before: u32) -> u32 {
        before + now.saturating_duration_since(self.first).as_secs_f32().ceil() as u32
    }

    fn left(&self, now: Instant, s: &MomentSettings, whole: u32) -> Duration {
        let end = Duration::from_secs(u64::from(s.after)).saturating_sub(now.saturating_duration_since(self.last));
        let room = Duration::from_secs(u64::from(whole.saturating_sub(s.before))).saturating_sub(now.saturating_duration_since(self.first));
        end.min(room)
    }
}

type Reader<K, R> = Option<(K, std::io::Result<R>)>;

#[derive(Default)]
pub(super) struct MomentState {
    files: Option<(Sender<MomentSettings>, Receiver<Outcome>)>,
    asked: Option<MomentSettings>,
    placed: Vec<(Game, Placed)>,
    rocket_port: Option<u16>,
    news: Option<(Sender<News>, Receiver<News>)>,
    valve: Reader<(u16, String, bool), Listener>,
    rocket: Reader<(u16, String), Rocket>,
    league: Reader<(), League>,
    heard: Vec<(Game, Instant)>,
    waiting: Option<Waiting>,
    name: Option<String>,
    port: Option<u16>,
}

impl MomentState {
    pub(super) fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    pub(super) fn wait_for(&mut self, at: Instant, rank: Rank, title: &str) {
        self.waiting = Some(Waiting::join(self.waiting.take(), Waiting { first: at, last: at, rank, title: title.into() }));
    }
}

#[cfg(all(test, windows))]
impl MomentState {
    pub(super) fn waits_for(&self) -> Option<&str> {
        self.waiting.as_ref().map(|w| &w.title[..])
    }
}

fn keep<K: PartialEq, R>(now: &mut Reader<K, R>, want: Option<K>, start: impl FnOnce(&K) -> std::io::Result<R>) {
    if now.as_ref().map(|(k, _)| k) == want.as_ref() {
        return;
    }
    *now = None;
    *now = want.map(|k| {
        let r = start(&k);
        (k, r)
    });
}

fn same_setup(a: &MomentSettings, b: &MomentSettings) -> bool {
    (a.port, &a.token) == (b.port, &b.token)
        && Game::ALL.iter().all(|g| (g.rules(a).on, &g.rules(a).folder) == (g.rules(b).on, &g.rules(b).folder))
}

impl App {
    fn connect_games(&mut self) {
        let enabled = self.listens_to_games();
        let s = &mut self.cfg.moments;
        if enabled && s.token.is_empty() {
            match crate::phone::token() {
                Ok(t) => {
                    s.token = t;
                    self.cfg.save();
                }
                Err(_) => return,
            }
        }
        let s = &self.cfg.moments;
        if !self.moments.asked.as_ref().is_some_and(|a| a.enabled == enabled && same_setup(a, s)) {
            let needed = enabled || self.moments.asked.is_some() || !s.files.is_empty() || !s.edited.is_empty();
            let s = MomentSettings { enabled, ..s.clone() };
            self.moments.asked = Some(s.clone());
            if needed {
                let ctx = self.ctx.clone();
                let (tx, _) = self.moments.files.get_or_insert_with(|| {
                    let ((ask, asked), (tell, told)) = (channel::<MomentSettings>(), channel());
                    std::thread::spawn(move || {
                        let mut mine: (Vec<PathBuf>, Vec<PathBuf>) = Default::default();
                        for mut s in asked {
                            for (known, more) in [(&mut s.files, &mine.0), (&mut s.edited, &mine.1)] {
                                let new: Vec<PathBuf> = more.iter().filter(|f| !known.contains(f)).cloned().collect();
                                known.extend(new);
                            }
                            let done = files::sync(&s);
                            mine = (done.files.clone(), done.edited.clone());
                            if tell.send(done).is_err() {
                                break;
                            }
                            ctx.request_repaint();
                        }
                    });
                    (ask, told)
                });
                let _ = tx.send(s);
            }
        }
        let done = self.moments.files.as_ref().and_then(|(_, rx)| rx.try_iter().last());
        if let Some(o) = done {
            self.moments.placed = o.games;
            self.moments.rocket_port = o.rocket_port;
            let s = &mut self.cfg.moments;
            if (&s.files, &s.edited) != (&o.files, &o.edited) {
                (s.files, s.edited) = (o.files, o.edited);
                self.cfg.save();
            }
        }
    }

    pub(super) fn placed_in_games(&self) -> bool {
        !self.cfg.moments.files.is_empty() || !self.cfg.moments.edited.is_empty()
    }

    pub(super) fn disconnect_games(&self) {
        if self.placed_in_games() {
            files::sync(&MomentSettings { enabled: false, ..self.cfg.moments.clone() });
        }
    }

    pub(super) fn poll_moments(&mut self, ctx: &egui::Context) {
        self.connect_games();
        let quiet = self.moments.valve.is_none() && self.moments.rocket.is_none() && self.moments.league.is_none();
        let listens = self.listens_to_games();
        if !listens && quiet {
            return;
        }
        let (s, live) = (&self.cfg.moments, self.rec.is_running() || self.finds_matches());
        let on = |g: Game| listens && Game::ALL.contains(&g) && g.rules(s).on;
        let tx = self.moments.news.get_or_insert_with(channel).0.clone();
        let tell = || {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            move |n: News| {
                if tx.send(n).is_ok() {
                    ctx.request_repaint();
                }
            }
        };
        let valve = (on(Game::Cs2) || on(Game::Dota2)).then(|| (s.port, s.token.clone(), s.warmup));
        let rocket = self.moments.rocket_port.filter(|_| live && on(Game::RocketLeague)).map(|p| (p, s.rocket_league.name.clone()));
        let league = (live && s.enabled && on(Game::League)).then_some(());
        keep(&mut self.moments.valve, valve, |(port, token, warmup)| Listener::start(*port, token.clone(), *warmup, tell()));
        keep(&mut self.moments.rocket, rocket, |(port, name)| Rocket::start(*port, name.clone(), tell()));
        keep(&mut self.moments.league, league, |_| League::start(tell()));
        let news: Vec<News> = self.moments.news.iter().flat_map(|(_, rx)| rx.try_iter()).collect();
        for n in news {
            self.moment(n);
        }
        self.save_moment(ctx);
    }

    fn moment(&mut self, n: News) {
        self.moments.heard.retain(|(g, _)| *g != n.game);
        self.moments.heard.push((n.game, n.at));
        self.hear_match(&n);
        let rules = n.game.rules(&self.cfg.moments);
        if !self.cfg.moments.enabled || !rules.on || !self.rec.is_running() {
            return;
        }
        let Some((act, rank, kind)) = pick(rules, n.game, &n.keys) else { return };
        log::info("Moments", if act == Act::Clip { "A moment to clip" } else { "A moment to mark" });
        self.add_mark(n.at);
        if act == Act::Clip {
            self.moments.wait_for(n.at, Rank::Game(n.game, rank), kind.title);
        }
    }

    fn save_moment(&mut self, ctx: &egui::Context) {
        let Some(w) = &self.moments.waiting else { return };
        let (s, now, whole) = (&self.cfg.moments, Instant::now(), self.replay_secs());
        let saved = s.skip_saved && self.together.last_save.is_some_and(|t| t > w.last);
        if !s.enabled || !self.rec.is_running() || saved {
            self.moments.waiting = None;
            return;
        }
        let left = w.left(now, s, whole);
        if !left.is_zero() || self.rec.save_pending() {
            ctx.request_repaint_after(left.max(Duration::from_millis(200)));
            return;
        }
        let (secs, title, together) = (w.length(now, s.before), w.title.clone(), s.together);
        self.moments.waiting = None;
        if let Some(len) = self.queue_save(Some(secs), Cause::Moment(title))
            && together
        {
            self.tell_friends(len);
        }
    }

    pub(super) fn page_moments(&mut self, ui: &mut egui::Ui) {
        card(ui, "", |ui| {
            theme::switch(ui, &mut self.cfg.moments.enabled, "Turn on automatic clips");
            fresh::spots(ui, if self.cfg.moments.enabled { &[] } else { &["Loud moments", "Things on screen"] }, |ui| {
                hint(ui, ABOUT);
            });
            if self.cfg.moments.enabled && !self.rec.is_running() {
                ui.label(RichText::new("The replay buffer is off, so nothing can be saved. Start it in the sidebar.").color(PINK()));
            }
            if !self.cfg.moments.enabled && self.finds_matches() {
                hint(ui, "The games below are only used to know which matches you were in, for “Show me clips from my matches”.");
            }
        });
        if !self.listens_to_games() {
            return;
        }
        if self.cfg.moments.enabled {
            self.loud_card(ui);
            #[cfg(windows)]
            self.signs_card(ui);
        }
        for game in Game::ALL {
            if self.cfg.moments.enabled || *game != Game::League {
                card(ui, game.name(), |ui| self.game_card(ui, *game));
            }
        }
        if self.cfg.moments.enabled {
            card(ui, "How these clips are saved", |ui| self.moment_options(ui));
        }
        hint(ui, OTHER_GAMES);
    }

    pub(super) fn game_status(&self, game: Game) -> (Color32, String) {
        let recent = self.moments.heard.iter().any(|(g, at)| *g == game && at.elapsed() < STILL_THERE);
        let (failed, why) = match game {
            Game::Cs2 | Game::Dota2 => (
                matches!(self.moments.valve, Some((_, Err(_)))),
                "Another app is using this port. Pick a different one at the bottom of this page.",
            ),
            Game::RocketLeague => (matches!(self.moments.rocket, Some((_, Err(_)))), "Listening couldn't start. Restart MimiClip."),
            Game::League => (matches!(self.moments.league, Some((_, Err(_)))), "Listening couldn't start. Restart MimiClip."),
        };
        if failed {
            return (RED(), why.into());
        }
        match self.moments.placed.iter().find(|(g, _)| *g == game).map(|(_, p)| p) {
            _ if recent => (GREEN(), "Connected".into()),
            None => (FAINT(), "Checking…".into()),
            Some(Placed::Ready) if game == Game::League => (BLUE(), "Ready. It connects when a match starts.".into()),
            Some(Placed::Ready) => (BLUE(), format!("Set up. If {} is open, restart it once.", game.name())),
            Some(Placed::NotFound) => (PINK(), format!("{} wasn't found. Choose the folder it's installed in.", game.name())),
            Some(Placed::Failed(e)) => (RED(), hide::text(e).into_owned()),
        }
    }

    fn game_card(&mut self, ui: &mut egui::Ui, game: Game) {
        theme::switch(ui, &mut game.rules_mut(&mut self.cfg.moments).on, format!("Watch {}", game.name()));
        if !game.rules(&self.cfg.moments).on {
            return;
        }
        let (dot, text) = self.game_status(game);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.5, dot);
            ui.label(RichText::new(text).color(DIM()));
        });
        if game != Game::League {
            let folder = game.rules(&self.cfg.moments).folder.clone();
            ui.horizontal(|ui| {
                if theme::ghost_button(ui, "Choose folder…").clicked()
                    && let Some(dir) = rfd::FileDialog::new().set_title(format!("Where is {} installed?", game.name())).pick_folder()
                {
                    game.rules_mut(&mut self.cfg.moments).folder = Some(dir);
                }
                if folder.is_some() && theme::ghost_button(ui, "Find it for me").clicked() {
                    game.rules_mut(&mut self.cfg.moments).folder = None;
                }
            });
            if let Some(f) = folder {
                ui.add(egui::Label::new(RichText::new(hide::path(&f)).font(font(12.0)).color(FAINT())).truncate());
            }
            hint(
                ui,
                if game == Game::RocketLeague {
                    "Turns on Rocket League's own stats setting. Switching this off puts it back."
                } else {
                    "Adds one small settings file to the game's folder. Switching this off removes it."
                },
            );
        }
        match game {
            Game::Cs2 => {
                theme::switch(ui, &mut self.cfg.moments.warmup, "Count the warm-up too");
            }
            Game::Dota2 => {
                ui.horizontal(|ui| {
                    ui.label("Dota 2 also needs this launch option:");
                    ui.label(RichText::new(LAUNCH_OPTION).font(mono(13.0)));
                    if theme::mini_button(ui, "Copy").clicked() {
                        ui.ctx().copy_text(LAUNCH_OPTION.into());
                        self.toast("Copied", GREEN());
                    }
                });
                hint(ui, "In Steam, right-click Dota 2, choose Properties, and paste it under Launch options.");
            }
            Game::RocketLeague => {
                ui.horizontal(|ui| {
                    ui.label("Your name in Rocket League");
                    let name = self.moments.name.get_or_insert_with(|| self.cfg.moments.rocket_league.name.clone());
                    let r = ui.add(egui::TextEdit::singleline(name).hint_text("found by itself").char_limit(64).desired_width(200.0));
                    if r.lost_focus() {
                        self.cfg.moments.rocket_league.name = name.trim().to_string();
                        self.moments.name = None;
                    }
                });
                hint(ui, "Only needed if MimiClip mixes you up with someone else.");
            }
            Game::League => hint(ui, RIOT),
        }
        if !self.cfg.moments.enabled {
            return;
        }
        ui.add_space(6.0);
        let rules = game.rules_mut(&mut self.cfg.moments);
        egui::Grid::new(("moments", game.name())).num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
            for kind in game.kinds().iter().rev() {
                ui.label(kind.label);
                let mut now = act(rules, kind);
                ui.horizontal(|ui| {
                    for a in Act::ALL {
                        ui.selectable_value(&mut now, a, a.label());
                    }
                });
                if now == kind.usual {
                    rules.acts.remove(kind.key);
                } else {
                    rules.acts.insert(kind.key.into(), now);
                }
                ui.end_row();
            }
        });
        if !rules.acts.is_empty() && theme::ghost_button(ui, "Set these back to normal").clicked() {
            rules.acts.clear();
        }
    }

    fn moment_options(&mut self, ui: &mut egui::Ui) {
        let whole = self.replay_secs();
        let s = &mut self.cfg.moments;
        theme::rows(ui, "moment-options", |ui| {
            ui.label("Start this long before");
            ui.add(egui::Slider::new(&mut s.before, 3..=whole.max(10)).suffix(" s"));
            ui.end_row();
            ui.label("Keep going after");
            ui.add(egui::Slider::new(&mut s.after, 0..=60).suffix(" s"));
            ui.end_row();
            ui.label("Put them in the folder");
            ui.add(egui::TextEdit::singleline(&mut s.folder).hint_text("none").char_limit(40).desired_width(200.0));
            ui.end_row();
            ui.label("Port for Counter-Strike and Dota");
            let port = self.moments.port.get_or_insert(s.port);
            let r = ui.add(egui::DragValue::new(port).range(1024..=65535));
            if r.lost_focus() || r.drag_stopped() {
                s.port = *port;
                self.moments.port = None;
            }
            ui.end_row();
        });
        hint(ui, "If more happens while MimiClip is waiting to save, it all goes into one clip, up to your replay length.");
        theme::switch(ui, &mut s.name_clips, "Name each clip after what happened");
        theme::switch(ui, &mut s.skip_saved, "Skip it if a clip was just saved anyway");
        theme::switch(ui, &mut s.sound, "Play the save sound for these too, if it's on");
        theme::switch(ui, &mut s.auto_post, "Let these clips post to Discord by themselves too, if that's on");
        theme::switch(ui, &mut s.together, "Tell my Clip Together friends, so they save one too");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn moments_close_together_become_one_clip_named_after_the_best() {
        let t = Instant::now();
        let one = |secs, rank, title: &str| Waiting {
            first: at(t, secs),
            last: at(t, secs),
            rank: Rank::Game(Game::Cs2, rank),
            title: title.into(),
        };
        let s = MomentSettings { before: 10, after: 5, ..Default::default() };
        let w = Waiting::join(None, one(0, 9, "3 kills"));
        assert_eq!(w.left(at(t, 2), &s, 60), Duration::from_secs(3));
        let w = Waiting::join(Some(w), one(4, 11, "Ace"));
        let w = Waiting::join(Some(w), one(6, 8, "Knife kill"));
        assert_eq!((&w.title[..], w.first, w.last), ("Ace", t, at(t, 6)));
        assert_eq!(w.left(at(t, 7), &s, 60), Duration::from_secs(4));
        assert_eq!(w.left(at(t, 11), &s, 60), Duration::ZERO);
        assert_eq!(w.length(at(t, 11), s.before), 21);
    }

    #[test]
    fn a_shout_never_takes_the_name_of_what_happened() {
        let t = Instant::now();
        let loud = |secs| Waiting { first: at(t, secs), last: at(t, secs), rank: Rank::Loud, title: "Loud moment".into() };
        let ace = Waiting { rank: Rank::Game(Game::Cs2, 11), title: "Ace".into(), ..loud(2) };
        let w = Waiting::join(Some(Waiting::join(Some(loud(0)), ace.clone())), loud(4));
        assert_eq!((&w.title[..], w.first, w.last), ("Ace", t, at(t, 4)));
        assert_eq!(Waiting::join(Some(loud(0)), loud(3)).title, "Loud moment");
        #[cfg(windows)]
        {
            let sign = |n: usize, secs| Waiting { rank: Rank::Sign(n), title: format!("Sign {n}"), ..loud(secs) };
            let named = |first, then| Waiting::join(Some(first), then).title;
            assert_eq!(named(loud(0), sign(0, 1)), "Sign 0");
            assert_eq!(named(sign(0, 0), loud(1)), "Sign 0");
            assert_eq!(named(sign(0, 0), sign(3, 1)), "Sign 3", "the one taught last");
            assert_eq!(named(sign(3, 0), sign(0, 1)), "Sign 3");
            assert_eq!(named(sign(3, 0), ace.clone()), "Ace");
            assert_eq!(named(ace, sign(3, 3)), "Ace");
        }
    }

    #[test]
    fn a_long_streak_is_saved_before_its_start_is_lost() {
        let t = Instant::now();
        let s = MomentSettings { before: 10, after: 5, ..Default::default() };
        let w = Waiting { first: t, last: at(t, 19), rank: Rank::Game(Game::Cs2, 1), title: "Kill".into() };
        assert_eq!(w.left(at(t, 19), &s, 30), Duration::from_secs(1));
        assert_eq!(w.left(at(t, 20), &s, 30), Duration::ZERO);
        assert_eq!(w.length(at(t, 20), s.before), 30);
        assert_eq!(w.left(at(t, 20), &MomentSettings { before: 600, ..s }, 30), Duration::ZERO);
    }

    #[test]
    fn only_setup_changes_touch_the_games_files() {
        let mut s = MomentSettings { enabled: true, ..Default::default() };
        let before = s.clone();
        s.before = 40;
        s.cs2.acts.insert("ace".into(), Act::Off);
        s.files.push("x".into());
        assert!(same_setup(&s, &before));
        s.cs2.folder = Some("y".into());
        assert!(!same_setup(&s, &before));
        s.cs2.folder = None;
        s.dota2.on = true;
        assert!(!same_setup(&s, &before));
    }
}
