pub mod files;
mod league;
pub mod matches;
mod rocket;
#[cfg(test)]
mod tests;
mod valve;

pub use league::League;
pub use rocket::Rocket;
pub use valve::Listener;

use crate::config::{Act, GameMoments, MomentSettings};
use serde_json::Value;
use std::time::{Duration, Instant};

const KNOCK: Duration = Duration::from_millis(300);
const WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Cause {
    #[default]
    Me,
    Friend(String),
    Moment(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Game {
    Cs2,
    Dota2,
    RocketLeague,
    League,
}

pub struct Kind {
    pub key: &'static str,
    pub label: &'static str,
    pub title: &'static str,
    pub usual: Act,
}

const fn kind(key: &'static str, label: &'static str, title: &'static str, usual: Act) -> Kind {
    Kind { key, label, title, usual }
}

const CS2: &[Kind] = &[
    kind("death", "You die", "Death", Act::Off),
    kind("round", "Your team wins a round", "Round won", Act::Off),
    kind("mvp", "You're the round's MVP", "Round MVP", Act::Off),
    kind("kill", "You get a kill", "Kill", Act::Mark),
    kind("headshot", "You get a headshot kill", "Headshot", Act::Off),
    kind("match", "You win the match", "Match won", Act::Mark),
    kind("double", "2 kills in one round", "2 kills", Act::Mark),
    kind("zeus", "A kill with your Zeus out", "Zeus kill", Act::Clip),
    kind("knife", "A kill with your knife out", "Knife kill", Act::Clip),
    kind("triple", "3 kills in one round", "3 kills", Act::Clip),
    kind("quad", "4 kills in one round", "4 kills", Act::Clip),
    kind("ace", "An ace", "Ace", Act::Clip),
];

const DOTA2: &[Kind] = &[
    kind("death", "You die", "Death", Act::Off),
    kind("assist", "You get an assist", "Assist", Act::Off),
    kind("kill", "You get a kill", "Kill", Act::Mark),
    kind("roshan", "Your team kills Roshan", "Roshan", Act::Mark),
    kind("match", "You win the match", "Match won", Act::Mark),
    kind("double", "Double kill", "Double kill", Act::Mark),
    kind("godlike", "You reach a godlike streak (9 kills)", "Godlike", Act::Clip),
    kind("triple", "Triple kill", "Triple kill", Act::Clip),
    kind("ultra", "Ultra kill", "Ultra kill", Act::Clip),
    kind("rampage", "Rampage", "Rampage", Act::Clip),
];

const ROCKET_LEAGUE: &[Kind] = &[
    kind("demo", "You demolish someone", "Demolition", Act::Off),
    kind("team", "Your team scores", "Team goal", Act::Mark),
    kind("assist", "You get an assist", "Assist", Act::Mark),
    kind("save", "You make a save", "Save", Act::Mark),
    kind("match", "You win the match", "Match won", Act::Mark),
    kind("goal", "You score", "Goal", Act::Clip),
    kind("epic", "You make an epic save", "Epic save", Act::Clip),
    kind("overtime", "You score in overtime", "Overtime goal", Act::Clip),
    kind("hat", "You get a hat trick", "Hat trick", Act::Clip),
];

const LEAGUE: &[Kind] = &[
    kind("death", "You die", "Death", Act::Off),
    kind("assist", "You get an assist", "Assist", Act::Off),
    kind("herald", "Your team takes Rift Herald", "Rift Herald", Act::Off),
    kind("dragon", "Your team takes a dragon", "Dragon", Act::Off),
    kind("kill", "You get a kill", "Kill", Act::Mark),
    kind("first", "You get first blood", "First blood", Act::Mark),
    kind("baron", "Your team takes Baron", "Baron", Act::Mark),
    kind("elder", "Your team takes Elder Dragon", "Elder Dragon", Act::Mark),
    kind("match", "You win the match", "Match won", Act::Mark),
    kind("ace", "Your team aces theirs", "Ace", Act::Mark),
    kind("double", "Double kill", "Double kill", Act::Mark),
    kind("steal", "You steal a dragon, Herald or Baron", "Steal", Act::Clip),
    kind("triple", "Triple kill", "Triple kill", Act::Clip),
    kind("quadra", "Quadra kill", "Quadra kill", Act::Clip),
    kind("penta", "Pentakill", "Pentakill", Act::Clip),
];

impl Game {
    pub const ALL: &[Game] = if cfg!(all(windows, feature = "league")) {
        &[Game::Cs2, Game::Dota2, Game::RocketLeague, Game::League]
    } else {
        &[Game::Cs2, Game::Dota2, Game::RocketLeague]
    };

    pub fn watched(self, s: &MomentSettings) -> bool {
        s.enabled && Self::ALL.contains(&self) && self.rules(s).on
    }

    pub fn name(self) -> &'static str {
        match self {
            Game::Cs2 => "Counter-Strike 2",
            Game::Dota2 => "Dota 2",
            Game::RocketLeague => "Rocket League",
            Game::League => "League of Legends",
        }
    }

    pub fn kinds(self) -> &'static [Kind] {
        match self {
            Game::Cs2 => CS2,
            Game::Dota2 => DOTA2,
            Game::RocketLeague => ROCKET_LEAGUE,
            Game::League => LEAGUE,
        }
    }

    pub fn rules(self, s: &MomentSettings) -> &GameMoments {
        match self {
            Game::Cs2 => &s.cs2,
            Game::Dota2 => &s.dota2,
            Game::RocketLeague => &s.rocket_league,
            Game::League => &s.league,
        }
    }

    pub fn rules_mut(self, s: &mut MomentSettings) -> &mut GameMoments {
        match self {
            Game::Cs2 => &mut s.cs2,
            Game::Dota2 => &mut s.dota2,
            Game::RocketLeague => &mut s.rocket_league,
            Game::League => &mut s.league,
        }
    }
}

pub fn act(rules: &GameMoments, kind: &Kind) -> Act {
    rules.acts.get(kind.key).copied().unwrap_or(kind.usual)
}

pub fn pick(rules: &GameMoments, game: Game, keys: &[&str]) -> Option<(Act, usize, &'static Kind)> {
    let heard = game.kinds().iter().enumerate().filter(|(_, k)| keys.contains(&k.key));
    heard.map(|(rank, k)| (act(rules, k), rank, k)).filter(|(a, ..)| *a != Act::Off).max_by_key(|(a, rank, _)| (*a, *rank))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub which: u32,
    pub id: Option<String>,
}

#[derive(Debug)]
pub struct News {
    pub game: Game,
    pub keys: Vec<&'static str>,
    pub at: Instant,
    pub on: Option<Match>,
}

pub trait Tell: Fn(News) + Send + 'static {}
impl<T: Fn(News) + Send + 'static> Tell for T {}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn number(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).unwrap_or(0)
}
