use super::{Game, Match, News, Tell, number, text};
use serde_json::Value;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MOST: usize = 1 << 20;

pub struct Rocket {
    stop: Arc<AtomicBool>,
    thread: std::thread::Thread,
}

impl Rocket {
    pub fn start(port: u16, name: String, tell: impl Tell) -> std::io::Result<Rocket> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let handle = std::thread::Builder::new().name("rocket-events".into()).spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                if let Ok(stream) = TcpStream::connect_timeout(&at, super::KNOCK)
                    && stream.local_addr().is_ok_and(|me| me != at)
                {
                    listen(stream, &name, &stopped, &tell);
                    tell(News { game: Game::RocketLeague, keys: vec![], at: Instant::now(), on: None });
                }
                std::thread::park_timeout(super::WAIT);
            }
        })?;
        Ok(Rocket { stop, thread: handle.thread().clone() })
    }
}

impl Drop for Rocket {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.unpark();
    }
}

fn listen(mut stream: TcpStream, name: &str, stop: &AtomicBool, tell: &impl Tell) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut car = Car::new(name);
    let mut got: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    let mut told = None;
    tell(News { game: Game::RocketLeague, keys: vec![], at: Instant::now(), on: None });
    while !stop.load(Ordering::Relaxed) {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => got.extend_from_slice(&chunk[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(_) => return,
        }
        let mut messages = serde_json::Deserializer::from_slice(&got).into_iter::<Value>();
        let mut keys = Vec::new();
        let mut broken = false;
        for m in messages.by_ref() {
            match m {
                Ok(m) => keys.extend(car.next(&m)),
                Err(e) => {
                    broken = !e.is_eof();
                    break;
                }
            }
        }
        let used = messages.byte_offset();
        got.drain(..used);
        if broken || got.len() > MOST {
            got.clear();
        }
        let on = car.on();
        if !keys.is_empty() || on != told {
            told.clone_from(&on);
            tell(News { game: Game::RocketLeague, keys, at: Instant::now(), on });
        }
    }
}

pub(super) struct Car {
    fixed: bool,
    me: String,
    team: Option<i64>,
    replay: bool,
    watching_goal: bool,
    won: bool,
    which: u32,
    id: String,
}

impl Car {
    pub(super) fn new(name: &str) -> Car {
        let me = name.trim().to_string();
        Car { fixed: !me.is_empty(), me, team: None, replay: false, watching_goal: false, won: false, which: 0, id: String::new() }
    }

    pub(super) fn on(&self) -> Option<Match> {
        let id = Some(self.id.clone()).filter(|id| !id.is_empty());
        (self.team.is_some() && !self.replay).then_some(Match { which: self.which, id })
    }

    fn is_me(&self, player: &Value) -> bool {
        !self.me.is_empty() && text(&player["Name"]).to_lowercase() == self.me.to_lowercase()
    }

    fn new_match(&mut self) {
        if !self.fixed {
            self.me.clear();
        }
        (self.team, self.watching_goal, self.won) = (None, false, false);
        self.which = self.which.wrapping_add(1);
        self.id.clear();
    }

    pub(super) fn next(&mut self, message: &Value) -> Vec<&'static str> {
        let inner = message["Data"].as_str().and_then(|s| serde_json::from_str::<Value>(s).ok());
        let d = inner.as_ref().unwrap_or(&message["Data"]);
        let mut out = Vec::new();
        let id = text(&d["MatchGuid"]).to_lowercase();
        if !id.is_empty() && id != self.id {
            if !self.id.is_empty() {
                self.new_match();
            }
            self.id = id;
        }
        match text(&message["Event"]) {
            "MatchCreated" | "MatchDestroyed" => {
                self.new_match();
                self.replay = false;
            }
            "ReplayCreated" => self.replay = true,
            "GoalReplayStart" => self.watching_goal = true,
            "GoalReplayEnd" | "CountdownBegin" | "RoundStarted" => self.watching_goal = false,
            "UpdateState" => self.look(d),
            _ if self.replay => {}
            "GoalScored" => {
                let scorer = &d["Scorer"];
                if self.is_me(scorer) {
                    self.team = scorer["TeamNum"].as_i64().or(self.team);
                    out.push("goal");
                }
                if self.is_me(&d["Assister"]) {
                    out.push("assist");
                }
                if self.team.is_some() && scorer["TeamNum"].as_i64() == self.team {
                    out.push("team");
                }
            }
            "StatfeedEvent" if self.is_me(&d["MainTarget"]) => {
                let what: String = text(&d["EventName"]).chars().filter(char::is_ascii_alphanumeric).collect();
                out.extend(match what.to_ascii_lowercase().as_str() {
                    "demolish" | "demolition" => Some("demo"),
                    "save" => Some("save"),
                    "epicsave" => Some("epic"),
                    "hattrick" => Some("hat"),
                    "overtimegoal" => Some("overtime"),
                    _ => None,
                });
            }
            "MatchEnded" if !self.won && self.team.is_some() && Some(number(&d["WinnerTeamNum"])) == self.team => {
                self.won = true;
                out.push("match");
            }
            _ => {}
        }
        out
    }

    fn look(&mut self, d: &Value) {
        let (game, players) = (&d["Game"], d["Players"].as_array());
        if game["bReplay"] == true || self.watching_goal || self.replay {
            return;
        }
        if self.me.is_empty() && game["bHasTarget"] == true {
            let team = &game["Target"]["TeamNum"];
            let spectating = players.into_iter().flatten().any(|p| p["TeamNum"] != *team && p.get("bHasCar").is_some());
            if !spectating {
                self.me = text(&game["Target"]["Name"]).into();
            }
        }
        if let Some(p) = players.into_iter().flatten().find(|p| self.is_me(p)) {
            self.team = p["TeamNum"].as_i64();
        }
    }
}
