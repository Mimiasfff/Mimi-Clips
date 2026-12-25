use super::Game;
use crate::keep;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const FILE: &str = "matches";
const HOUR: i64 = 3600;
const KEEP: i64 = 30 * 24 * HOUR;
const MOST: usize = 1000;

fn code(game: Game, id: &str) -> String {
    let word = match game {
        Game::Cs2 => "cs2",
        Game::Dota2 => "dota2",
        Game::RocketLeague => "rocket",
        Game::League => "league",
    };
    let hash = Sha256::digest(format!("mimiclip-match-v1:{word}:{id}"));
    hash[..16].iter().map(|b| format!("{b:02x}")).collect()
}

pub fn codes(game: Game, id: &str, at: i64) -> Vec<String> {
    let hour = at.div_euclid(HOUR);
    match game {
        Game::Cs2 => [hour, hour - 1, hour + 1].iter().map(|h| code(game, &format!("{id}|{h}"))).collect(),
        _ => vec![code(game, id)],
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Mine {
    at: i64,
    codes: Vec<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Matches(Vec<Mine>);

impl Matches {
    pub fn load() -> Matches {
        Matches(keep::load(FILE))
    }

    pub fn forget() -> Matches {
        keep::forget(FILE);
        Matches::default()
    }

    pub fn add(&mut self, codes: Vec<String>, now: i64) {
        self.0.retain(|m| m.at > now - KEEP && m.codes != codes);
        self.0.insert(0, Mine { at: now, codes });
    }

    pub fn save(&self) {
        keep::save(FILE, &self.0);
    }

    pub fn codes(&self, now: i64) -> Vec<String> {
        self.0.iter().filter(|m| m.at > now - KEEP).flat_map(|m| m.codes.clone()).take(MOST).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_players_of_one_match_get_the_same_code() {
        assert_eq!(codes(Game::RocketLeague, "a1", 5), codes(Game::RocketLeague, "a1", 999_999));
        assert_ne!(codes(Game::RocketLeague, "77", 5), codes(Game::Dota2, "77", 5));
        let at = 100 * HOUR - 2;
        let (poster, finder) = (codes(Game::Cs2, "de_mirage", at), codes(Game::Cs2, "de_mirage", at + 4));
        assert_ne!(poster[0], finder[0], "the hour changed in between");
        assert!(finder.contains(&poster[0]) && poster.contains(&finder[0]));
        assert!(!codes(Game::Cs2, "de_mirage", at + 3 * HOUR).contains(&poster[0]), "the same rounds hours later are another match");
        assert!(poster.iter().all(|c| c.len() == 32 && c.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))));
    }

    #[test]
    fn matches_are_forgotten_after_thirty_days() {
        let mut m = Matches::default();
        m.add(vec!["a".into()], 10);
        m.add(vec!["b".into(), "c".into()], 20);
        m.add(vec!["a".into()], 30);
        assert_eq!(m.codes(40), ["a", "b", "c"], "newest first, each match once");
        assert_eq!(m.codes(25 + KEEP), ["a"]);
        m.add(vec!["d".into()], 31 + KEEP);
        assert_eq!(m.0.len(), 1);
        (0..1100).for_each(|n| m.add(vec![n.to_string()], 40 + KEEP));
        assert_eq!(m.codes(41 + KEEP).len(), MOST);
    }
}
