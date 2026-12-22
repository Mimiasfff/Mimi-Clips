use super::{Game, News, Tell, number, text};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const PORT: u16 = 2999;
const END: u8 = 0x1e;
const MOST: u64 = 4 << 20;
const ROUND: u32 = 900;

pub struct League {
    stop: Arc<AtomicBool>,
    thread: std::thread::Thread,
    curl: Arc<Mutex<Option<Child>>>,
}

impl League {
    pub fn start(tell: impl Tell) -> std::io::Result<League> {
        League::at(format!("https://127.0.0.1:{PORT}"), PORT, tell)
    }

    pub(super) fn at(base: String, port: u16, tell: impl Tell) -> std::io::Result<League> {
        let stop = Arc::new(AtomicBool::new(false));
        let curl: Arc<Mutex<Option<Child>>> = Arc::default();
        let (stopped, running) = (stop.clone(), curl.clone());
        let handle = std::thread::Builder::new().name("league-events".into()).spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                if TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), super::KNOCK).is_ok() {
                    follow(&base, &running, &stopped, &tell);
                }
                std::thread::park_timeout(super::WAIT);
            }
        })?;
        Ok(League { stop, thread: handle.thread().clone(), curl })
    }
}

impl Drop for League {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        end(&self.curl);
        self.thread.unpark();
    }
}

fn end(curl: &Mutex<Option<Child>>) {
    if let Some(mut c) = curl.lock().ok().and_then(|mut c| c.take()) {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn curl() -> Command {
    let mut c = crate::process::command("curl");
    c.args(["-q", "-sS", "-k", "-N", "--noproxy", "*", "--proto", "=http,https", "--max-time", "4"]);
    c.stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped());
    c
}

fn get(base: &str, path: &str) -> Option<Value> {
    let out = curl().arg("-f").arg(format!("{base}/liveclientdata/{path}")).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

fn follow(base: &str, running: &Mutex<Option<Child>>, stop: &AtomicBool, tell: &impl Tell) {
    let mut game = Lol::default();
    while !stop.load(Ordering::Relaxed) && ask_for_a_while(base, running, stop, tell, &mut game) {}
    end(running);
}

fn ask_for_a_while(base: &str, running: &Mutex<Option<Child>>, stop: &AtomicBool, tell: &impl Tell, game: &mut Lol) -> bool {
    let mut c = curl();
    c.args(["--rate", "1/s", "-w", "%{http_code}\u{1e}"]).arg(format!("{base}/liveclientdata/eventdata#[1-{ROUND}]"));
    let Ok(mut child) = c.spawn() else { return false };
    let Some(out) = child.stdout.take() else { return false };
    if let Ok(mut r) = running.lock() {
        *r = Some(child);
    }
    let mut out = BufReader::new(out);
    let (mut heard_any, mut misses) = (false, 0);
    while !stop.load(Ordering::Relaxed) {
        let mut part = Vec::new();
        if out.by_ref().take(MOST).read_until(END, &mut part).unwrap_or(0) == 0 || part.pop() != Some(END) {
            break;
        }
        let ok = part.ends_with(b"200");
        part.truncate(part.len().saturating_sub(3));
        let heard = serde_json::from_slice::<Value>(&part).ok().filter(|_| ok);
        let Some(v) = heard else {
            misses += 1;
            if misses > 10 {
                return false;
            }
            continue;
        };
        (heard_any, misses) = (true, 0);
        if !game.knows_me()
            && let (Some(me), Some(players)) = (get(base, "activeplayername"), get(base, "playerlist"))
        {
            game.meet(text(&me), &players);
        }
        let first = game.last.is_none();
        let keys = game.next(&v["Events"]);
        if first || !keys.is_empty() {
            tell(News { game: Game::League, keys, at: Instant::now() });
        }
    }
    end(running);
    heard_any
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
