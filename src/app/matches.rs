use super::settings::{card, hint, when};
use super::*;
use crate::moments::matches::{self, Matches};
use crate::moments::{Game, News};

const SILENT: Duration = Duration::from_secs(75);
const REMEMBER: Duration = Duration::from_secs(3600);

struct Round {
    game: Game,
    which: u32,
    code: Option<String>,
    heard: Instant,
    over: Option<Instant>,
    clips: Vec<PathBuf>,
}

impl Round {
    fn ended(&self) -> Option<Instant> {
        self.over.or_else(|| Some(self.heard).filter(|t| t.elapsed() > SILENT))
    }

    fn was_on_within(&self, span: Duration) -> bool {
        self.ended().is_none_or(|t| t.elapsed() <= span)
    }
}

#[derive(Default)]
pub(super) struct Played {
    rounds: Vec<Round>,
    mine: Option<Matches>,
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

impl Played {
    fn hear(&mut self, n: &News) -> Option<(&mut Round, Vec<String>)> {
        let on = n.on.as_ref();
        for r in self.rounds.iter_mut().filter(|r| r.game == n.game && r.over.is_none()) {
            if on.is_some_and(|m| m.which == r.which) {
                r.heard = n.at;
            } else {
                r.over = Some(n.at);
            }
        }
        self.rounds.retain(|r| r.was_on_within(REMEMBER));
        let m = on?;
        let known = self.rounds.iter().position(|r| r.game == n.game && r.over.is_none());
        let i = known.unwrap_or_else(|| {
            self.rounds.push(Round { game: n.game, which: m.which, code: None, heard: n.at, over: None, clips: vec![] });
            self.rounds.len() - 1
        });
        let r = &mut self.rounds[i];
        let id = m.id.as_ref().filter(|_| r.code.is_none())?;
        let codes = matches::codes(n.game, id, now());
        r.code = codes.first().cloned();
        Some((r, codes))
    }

    fn during(&mut self, clip: &Path, span: Duration) -> Vec<String> {
        let mut codes = Vec::new();
        for r in self.rounds.iter_mut().filter(|r| r.was_on_within(span)) {
            match &r.code {
                Some(code) if codes.contains(code) => {}
                Some(code) => codes.push(code.clone()),
                None => r.clips.push(clip.to_path_buf()),
            }
        }
        codes
    }
}

impl App {
    pub(super) fn finds_matches(&self) -> bool {
        self.cfg.account.enabled && self.cfg.account.find_me
    }

    pub(super) fn listens_to_games(&self) -> bool {
        self.cfg.moments.enabled || self.finds_matches()
    }

    pub(super) fn hear_match(&mut self, n: &News) {
        let finds = self.finds_matches();
        let Some((round, codes)) = self.played.hear(n) else { return };
        for clip in std::mem::take(&mut round.clips) {
            self.lib.update_meta(&clip, |m| m.matched.extend(codes.first().cloned()));
        }
        if finds {
            let mine = self.played.mine.get_or_insert_with(Matches::load);
            mine.add(codes, now());
            mine.save();
        }
    }

    pub(super) fn note_match(&mut self, clip: &Path, secs: f64) {
        let codes = self.played.during(clip, Duration::from_secs_f64(secs.max(0.0)));
        if !codes.is_empty() {
            self.lib.update_meta(clip, |m| m.matched = codes);
        }
    }

    pub(super) fn match_codes(&mut self) -> Vec<String> {
        if !self.finds_matches() {
            return vec![];
        }
        self.played.mine.get_or_insert_with(Matches::load).codes(now())
    }

    pub(super) fn find_me_switch(&mut self, ui: &mut egui::Ui) {
        if theme::switch(ui, &mut self.cfg.account.find_me, "Show me clips from my matches").changed() {
            if !self.cfg.account.find_me {
                self.played.mine = Some(Matches::forget());
            }
            self.cfg.save();
            self.look_again_for_matches();
        }
        hint(
            ui,
            "MimiClip then remembers which matches you were in, for 30 days and only on this computer. To find clips, it sends codes made from them to the server, which compares them and keeps none.",
        );
    }

    pub(super) fn matches_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Clips from my matches", |ui| {
            self.find_me_switch(ui);
            if self.cfg.account.find_me {
                theme::switch(ui, &mut self.cfg.account.notify_found, "Tell me about new ones");
                self.games_heard(ui);
                ui.add_space(4.0);
            }
            theme::switch(ui, &mut self.cfg.account.post_found, "Let people from a match find the clips I post to everyone");
            hint(ui, "You can untick it for each clip. Nobody's name shows on a clip unless they and you agree.");
        });
    }

    fn games_heard(&mut self, ui: &mut egui::Ui) {
        let games = [Game::Cs2, Game::Dota2, Game::RocketLeague];
        for game in games {
            let on = game.rules(&self.cfg.moments).on;
            ui.horizontal(|ui| {
                let (dot, text) = if on { self.game_status(game) } else { (FAINT(), "Not connected".into()) };
                let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.5, dot);
                ui.label(game.name());
                ui.label(RichText::new(text).color(DIM()));
                if !on && theme::mini_button(ui, "Connect").clicked() {
                    game.rules_mut(&mut self.cfg.moments).on = true;
                }
            });
        }
        when(ui, games.iter().any(|g| g.rules(&self.cfg.moments).on), |ui| {
            if theme::ghost_button(ui, "More about these games").clicked() {
                self.settings_page = SettingsPage::Moments;
            }
        });
        hint(ui, "Only these games say which match you're in. Connect the ones you play, then restart them once.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moments::Match;

    fn news(game: Game, on: Option<(u32, Option<&str>)>) -> News {
        let on = on.map(|(which, id)| Match { which, id: id.map(str::to_string) });
        News { game, keys: vec![], at: Instant::now(), on }
    }

    #[test]
    fn a_clip_gets_the_code_of_its_match_even_if_that_comes_later() {
        let mut p = Played::default();
        let clip = Path::new("a.mp4");
        let half = Duration::from_secs(30);
        assert!(p.during(clip, half).is_empty(), "no match, no code");
        assert!(p.hear(&news(Game::Cs2, Some((1, None)))).is_none());
        assert!(p.during(clip, half).is_empty());
        let (round, codes) = p.hear(&news(Game::Cs2, Some((1, Some("x"))))).unwrap();
        assert_eq!((round.clips.clone(), codes.len()), (vec![clip.to_path_buf()], 3));
        assert!(p.hear(&news(Game::Cs2, Some((1, Some("x"))))).is_none(), "told once");
        assert_eq!(p.during(clip, half), codes[..1]);
        p.hear(&news(Game::Cs2, None));
        assert_eq!(p.during(clip, half), codes[..1], "right after the match, the clip still shows it");
        p.rounds[0].over = Instant::now().checked_sub(Duration::from_secs(40));
        assert!(p.during(clip, half).is_empty(), "later on it doesn't");
        let (_, second) = p.hear(&news(Game::RocketLeague, Some((9, Some("y"))))).unwrap();
        assert!(p.hear(&news(Game::RocketLeague, Some((10, Some("y"))))).is_some(), "the connection was lost for a moment");
        assert_eq!(p.during(clip, Duration::from_secs(60)), [codes[0].clone(), second[0].clone()]);
    }
}
