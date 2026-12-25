use super::{Game, News, Tell, number, text};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use ureq::Agent;

const PORT: u16 = 2999;
const MOST: u64 = 4 << 20;
const EVERY: Duration = Duration::from_secs(1);
const MOST_MISSES: u32 = 10;

pub struct League {
    stop: Arc<AtomicBool>,
    thread: std::thread::Thread,
}

impl League {
    pub fn start(tell: impl Tell) -> std::io::Result<League> {
        League::at(format!("https://127.0.0.1:{PORT}"), PORT, tell)
    }

    pub(super) fn at(base: String, port: u16, tell: impl Tell) -> std::io::Result<League> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let handle = std::thread::Builder::new().name("league-events".into()).spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                if TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), super::KNOCK).is_ok() {
                    follow(&base, &stopped, &tell);
                }
                std::thread::park_timeout(super::WAIT);
            }
        })?;
        Ok(League { stop, thread: handle.thread().clone() })
    }
}

impl Drop for League {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.unpark();
    }
}

fn get(agent: &Agent, base: &str, path: &str) -> Option<Value> {
    let answer = agent.get(format!("{base}/liveclientdata/{path}")).call().ok().filter(|a| a.status() == 200)?;
    serde_json::from_reader(answer.into_body().into_reader().take(MOST)).ok()
}

fn follow(base: &str, stop: &AtomicBool, tell: &impl Tell) {
    let (agent, mut game, mut misses) = (crate::net::for_games(4), Lol::default(), 0);
    while !stop.load(Ordering::Relaxed) && misses <= MOST_MISSES {
        let asked = Instant::now();
        misses += 1;
        if let Some(v) = get(&agent, base, "eventdata") {
            misses = 0;
            if !game.knows_me()
                && let (Some(me), Some(players)) = (get(&agent, base, "activeplayername"), get(&agent, base, "playerlist"))
            {
                game.meet(text(&me), &players);
            }
            let first = game.last.is_none();
            let keys = game.next(&v["Events"]);
            if first || !keys.is_empty() {
                tell(News { game: Game::League, keys, at: Instant::now(), on: None });
            }
        }
        std::thread::park_timeout(EVERY.saturating_sub(asked.elapsed()));
    }
}

fn plain(name: &str) -> String {
    name.split('#').next().unwrap_or(name).trim().to_lowercase()
}

#[derive(Default)]
pub(super) struct Lol {
    me: String,
    teams: HashMap<String, String>,
    last: Option<i64>,
}

impl Lol {
    fn knows_me(&self) -> bool {
        self.teams.contains_key(&self.me)
    }

    pub(super) fn meet(&mut self, me: &str, players: &Value) {
        self.me = plain(me);
        for p in players.as_array().into_iter().flatten() {
            for name in ["riotIdGameName", "riotId", "summonerName"].map(|k| plain(text(&p[k]))).into_iter().filter(|n| !n.is_empty()) {
                self.teams.insert(name, text(&p["team"]).into());
            }
        }
    }

    pub(super) fn next(&mut self, events: &Value) -> Vec<&'static str> {
        let Some(events) = events.as_array() else { return vec![] };
        let newest = events.iter().map(|e| number(&e["EventID"])).max().unwrap_or(-1);
        let Some(seen) = self.last else {
            self.last = Some(newest);
            return vec![];
        };
        let seen = if newest < seen { -1 } else { seen };
        self.last = Some(newest);
        events.iter().filter(|e| number(&e["EventID"]) > seen).flat_map(|e| self.read(e)).collect()
    }

    fn read(&self, e: &Value) -> Vec<&'static str> {
        let mine = |v: &Value| !self.me.is_empty() && plain(text(v)) == self.me;
        let my_team = self.teams.get(&self.me);
        let ours = my_team.is_some() && self.teams.get(&plain(text(&e["KillerName"]))) == my_team;
        let mut out = Vec::new();
        let big = match text(&e["EventName"]) {
            "ChampionKill" => {
                if mine(&e["KillerName"]) {
                    out.push("kill");
                }
                if mine(&e["VictimName"]) {
                    out.push("death");
                }
                if e["Assisters"].as_array().into_iter().flatten().any(mine) {
                    out.push("assist");
                }
                None
            }
            "Multikill" if mine(&e["KillerName"]) => {
                out.extend(match number(&e["KillStreak"]) {
                    2 => Some("double"),
                    3 => Some("triple"),
                    4 => Some("quadra"),
                    5.. => Some("penta"),
                    _ => None,
                });
                None
            }
            "FirstBlood" if mine(&e["Recipient"]) => Some("first"),
            "Ace" if my_team.is_some_and(|t| e["AcingTeam"] == **t) => Some("ace"),
            "GameEnd" if e["Result"] == "Win" => Some("match"),
            "BaronKill" if ours => Some("baron"),
            "HeraldKill" if ours => Some("herald"),
            "DragonKill" if ours => Some(if e["DragonType"] == "Elder" { "elder" } else { "dragon" }),
            _ => None,
        };
        out.extend(big);
        let stolen = text(&e["Stolen"]).eq_ignore_ascii_case("true") || e["Stolen"] == true;
        if stolen && mine(&e["KillerName"]) {
            out.push("steal");
        }
        out
    }
}
