use super::{Game, Match, News, Tell, number, text};
use serde_json::Value;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MOST: usize = 1 << 20;
const PATIENCE: Duration = Duration::from_millis(800);
const QUIET: Duration = Duration::from_secs(10);
const FIRST_ROUNDS: usize = 8;

pub struct Listener {
    stop: Arc<AtomicBool>,
    at: SocketAddr,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Listener {
    pub fn start(port: u16, token: String, warmup: bool, tell: impl Tell) -> std::io::Result<Listener> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let at = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::Builder::new().name("game-events".into()).spawn(move || {
            let (mut cs, mut dota) = (Cs::default(), Dota::default());
            let mut told: Option<(Instant, Option<Match>)> = None;
            for stream in listener.incoming() {
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(stream) = stream else {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                };
                let Some(v) = answer(stream, &token) else { continue };
                let (game, keys, on) = match number(&v["provider"]["appid"]) {
                    730 => (Game::Cs2, cs.next(&v, warmup), cs.on()),
                    570 => (Game::Dota2, dota.next(&v), dota.on()),
                    _ => continue,
                };
                if !keys.is_empty() || told.as_ref().is_none_or(|(at, was)| at.elapsed() > QUIET || *was != on) {
                    told = Some((Instant::now(), on.clone()));
                    tell(News { game, keys, at: Instant::now(), on });
                }
            }
        })?;
        Ok(Listener { stop, at, thread: Some(thread) })
    }

    #[cfg(test)]
    pub fn port(&self) -> u16 {
        self.at.port()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if TcpStream::connect_timeout(&self.at, PATIENCE).is_ok()
            && let Some(t) = self.thread.take()
        {
            let _ = t.join();
        }
    }
}

fn answer(mut stream: TcpStream, token: &str) -> Option<Value> {
    let _ = stream.set_write_timeout(Some(PATIENCE));
    let heard = read_post(&mut stream).and_then(|body| serde_json::from_slice::<Value>(&body).ok());
    let good = heard.filter(|v| !token.is_empty() && crate::phone::same(text(&v["auth"]["token"]), token));
    let status = if good.is_some() { "200 OK" } else { "403 Forbidden" };
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    good
}

fn read_post(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let end = Instant::now() + PATIENCE;
    let mut got = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    let mut wanted = None;
    loop {
        if wanted.is_none()
            && let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n")
        {
            let head = std::str::from_utf8(&got[..at]).ok()?;
            let mut lines = head.split("\r\n");
            if !lines.next()?.starts_with("POST ") {
                return None;
            }
            let mut length = 0;
            for (k, v) in lines.filter_map(|l| l.split_once(':')) {
                if k.eq_ignore_ascii_case("origin") {
                    return None;
                }
                if k.eq_ignore_ascii_case("content-length") {
                    length = v.trim().parse::<usize>().ok().filter(|n| *n <= MOST)?;
                }
            }
            got.drain(..at + 4);
            wanted = Some(length);
        }
        if let Some(n) = wanted
            && got.len() >= n
        {
            got.truncate(n);
            return Some(got);
        }
        if wanted.is_none() && got.len() > 16 * 1024 {
            return None;
        }
        let left = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())?;
        stream.set_read_timeout(Some(left)).ok()?;
        match stream.read(&mut chunk) {
            Ok(n) if n > 0 => got.extend_from_slice(&chunk[..n]),
            _ => return None,
        }
    }
}

struct Mine {
    kills: i64,
    deaths: i64,
    mvps: i64,
    heads: i64,
}

#[derive(Default)]
pub(super) struct Cs {
    map: String,
    phase: String,
    round: String,
    team: String,
    last: Option<Mine>,
    which: u32,
    id: Option<String>,
}

fn first_rounds(map: &Value) -> Option<String> {
    let mut all: Vec<(u32, &str)> =
        map["round_wins"].as_object()?.iter().filter_map(|(n, how)| Some((n.parse().ok()?, how.as_str()?))).collect();
    all.sort_unstable();
    let won: Vec<&str> = all.iter().take(FIRST_ROUNDS).map(|(_, how)| *how).collect();
    (won.len() == FIRST_ROUNDS).then(|| [text(&map["mode"]), text(&map["name"]), &won.join(",")].join("|"))
}

impl Cs {
    pub(super) fn on(&self) -> Option<Match> {
        self.last.as_ref().map(|_| Match { which: self.which, id: self.id.clone() })
    }

    pub(super) fn next(&mut self, v: &Value, warmup: bool) -> Vec<&'static str> {
        let mut out = Vec::new();
        let map = &v["map"];
        let which = self.which.wrapping_add(1);
        if !map.is_object() {
            *self = Cs { which, ..Default::default() };
            return out;
        }
        let (phase, round) = (text(&map["phase"]), text(&v["round"]["phase"]));
        if self.map != text(&map["name"]) || (self.phase == "gameover" && phase != "gameover") {
            *self = Cs { map: text(&map["name"]).into(), which, ..Default::default() };
        }
        self.id = self.id.take().or_else(|| first_rounds(map));
        let counts = warmup || phase != "warmup";
        let p = &v["player"];
        let (stats, state) = (&p["match_stats"], &p["state"]);
        if p["steamid"].is_string() && p["steamid"] == v["provider"]["steamid"] && stats.is_object() {
            if let Some(team) = p["team"].as_str() {
                self.team = team.into();
            }
            let now = Mine {
                kills: number(&stats["kills"]),
                deaths: number(&stats["deaths"]),
                mvps: number(&stats["mvps"]),
                heads: number(&state["round_killhs"]),
            };
            if let Some(old) = self.last.as_ref().filter(|_| counts) {
                if now.kills > old.kills {
                    out.push("kill");
                    out.extend(in_a_round(text(&map["mode"]), number(&state["round_kills"])));
                    if now.heads > old.heads {
                        out.push("headshot");
                    }
                    out.extend(in_hand(&p["weapons"]));
                }
                if now.deaths > old.deaths {
                    out.push("death");
                }
                if now.mvps > old.mvps {
                    out.push("mvp");
                }
            }
            self.last = Some(now);
        }
        if counts && round == "over" && !["", "over"].contains(&self.round.as_str()) && v["round"]["win_team"] == *self.team {
            out.push("round");
        }
        if phase == "gameover" && !["", "gameover"].contains(&self.phase.as_str()) {
            let (ct, t) = (number(&map["team_ct"]["score"]), number(&map["team_t"]["score"]));
            if (self.team == "CT" && ct > t) || (self.team == "T" && t > ct) {
                out.push("match");
            }
        }
        (self.phase, self.round) = (phase.into(), round.into());
        out
    }
}

fn in_a_round(mode: &str, kills: i64) -> Option<&'static str> {
    match (mode, kills) {
        ("scrimcomp2v2", 2..) => Some("ace"),
        ("competitive" | "casual" | "premier", 2) => Some("double"),
        ("competitive" | "casual" | "premier", 3) => Some("triple"),
        ("competitive" | "casual" | "premier", 4) => Some("quad"),
        ("competitive" | "casual" | "premier", 5..) => Some("ace"),
        _ => None,
    }
}

fn in_hand(weapons: &Value) -> Option<&'static str> {
    let held = weapons.as_object()?.values().find(|w| w["state"] == "active")?;
    match (text(&held["name"]), text(&held["type"])) {
        ("weapon_taser", _) => Some("zeus"),
        (_, "Knife") => Some("knife"),
        _ => None,
    }
}

const CHAIN: i64 = 18;

struct Tally {
    kills: i64,
    deaths: i64,
    assists: i64,
    streak: i64,
}

#[derive(Default)]
pub(super) struct Dota {
    game: String,
    last: Option<Tally>,
    chain: (i64, i64),
    winner: String,
    seen: HashSet<(String, i64)>,
    which: u32,
}

impl Dota {
    pub(super) fn on(&self) -> Option<Match> {
        let id = Some(self.game.clone()).filter(|id| !["", "0"].contains(&id.as_str()));
        self.last.as_ref().map(|_| Match { which: self.which, id })
    }

    pub(super) fn next(&mut self, v: &Value) -> Vec<&'static str> {
        let mut out = Vec::new();
        let (map, p) = (&v["map"], &v["player"]);
        let which = self.which.wrapping_add(1);
        if !map.is_object() || !p["kills"].is_number() {
            *self = Dota { which, ..Default::default() };
            return out;
        }
        if self.game != text(&map["matchid"]) {
            *self = Dota { game: text(&map["matchid"]).into(), which, ..Default::default() };
        }
        let (time, team) = (number(&map["game_time"]), text(&p["team_name"]));
        let now = Tally {
            kills: number(&p["kills"]),
            deaths: number(&p["deaths"]),
            assists: number(&p["assists"]),
            streak: number(&p["kill_streak"]),
        };
        let known = self.last.is_some();
        if let Some(old) = &self.last {
            if now.kills > old.kills {
                let more = now.kills - old.kills;
                let (count, at) = self.chain;
                self.chain = (if count > 0 && time - at <= CHAIN { count + more } else { more }, time);
                out.push("kill");
                out.extend(match self.chain.0 {
                    2 => Some("double"),
                    3 => Some("triple"),
                    4 => Some("ultra"),
                    5.. => Some("rampage"),
                    _ => None,
                });
                if old.streak < 9 && now.streak >= 9 {
                    out.push("godlike");
                }
            }
            if now.deaths > old.deaths {
                out.push("death");
            }
            if now.assists > old.assists {
                out.push("assist");
            }
        }
        self.last = Some(now);
        for e in v["events"].as_array().into_iter().flatten() {
            let what = text(&e["event_type"]);
            if self.seen.insert((what.into(), number(&e["game_time"]))) && known && what == "roshan_killed" && e["killed_by_team"] == *team
            {
                out.push("roshan");
            }
        }
        let winner = text(&map["win_team"]);
        if known && !team.is_empty() && winner == team && self.winner != winner {
            out.push("match");
        }
        self.winner = winner.into();
        out
    }
}
