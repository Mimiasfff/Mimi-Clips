use crate::net::{Ask, Line};
use crate::social::staff::Role;
use crate::social::{News, Waiting};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

pub const SERVER: &str = "https://mimiclip.cc";

pub fn home() -> String {
    #[cfg(debug_assertions)]
    if let Ok(at) = std::env::var("MIMICLIP_BETA_SERVER") {
        return at;
    }
    SERVER.into()
}

pub(crate) const WHO: &str = "the account server";
const ROUNDS: u32 = 600_000;
pub const SHORTEST_PASSWORD: usize = 10;
const DEVICE: &str = if cfg!(windows) { "Windows" } else { "Linux" };

pub fn valid_server(address: &str) -> Option<String> {
    let address = address.trim().trim_end_matches('/');
    let (scheme, rest) = address.split_once("://")?;
    let (host, port) = rest.split_once(':').map_or((rest, None), |(h, p)| (h, Some(p)));
    let host_ok = !host.is_empty() && host.len() <= 253 && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let port_ok = port.is_none_or(|p| p.parse::<u16>().is_ok_and(|p| p > 0));
    let here = host == "127.0.0.1" || host == "localhost";
    (host_ok && port_ok && (scheme == "https" || (scheme == "http" && here))).then(|| address.to_string())
}

pub fn server(custom: &str) -> Option<String> {
    valid_server(if custom.trim().is_empty() { SERVER } else { custom })
}

pub fn valid_name(name: &str) -> bool {
    let ok = |b: u8| b.is_ascii_alphanumeric() || b"_.-".contains(&b);
    (3..=20).contains(&name.len()) && name.bytes().all(ok) && name.as_bytes()[0].is_ascii_alphanumeric()
}

pub fn weak_password(name: &str, password: &str) -> Option<&'static str> {
    const COMMON: [&str; 16] = [
        "password", "passw0rd", "qwerty", "azerty", "asdfgh", "zxcvbn", "123456", "654321", "111111", "000000", "abc123", "iloveyou",
        "letmein", "welcome", "mimiclip", "dragon",
    ];
    let lower = password.to_lowercase();
    if password.chars().count() < SHORTEST_PASSWORD {
        return Some("Use at least 10 characters.");
    }
    if password.len() > 256 {
        return Some("That's too long.");
    }
    if !name.is_empty() && lower.contains(&name.to_lowercase()) {
        return Some("Don't put your username in it.");
    }
    let left = COMMON.iter().fold(lower, |s, c| s.replace(c, ""));
    let mut seen: Vec<char> = left.chars().collect();
    seen.sort_unstable();
    seen.dedup();
    if seen.len() < 5 {
        return Some("That's too easy to guess. Try a few random words.");
    }
    None
}

fn hmac_start(key: &[u8]) -> (Sha256, Sha256) {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    (Sha256::new_with_prefix(block.map(|b| b ^ 0x36)), Sha256::new_with_prefix(block.map(|b| b ^ 0x5c)))
}

fn hmac((inner, outer): &(Sha256, Sha256), parts: &[&[u8]]) -> [u8; 32] {
    let mut i = inner.clone();
    parts.iter().for_each(|p| i.update(p));
    let mut o = outer.clone();
    o.update(i.finalize());
    o.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn pbkdf2(password: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let key = hmac_start(password);
    let mut last = hmac(&key, &[salt, &1u32.to_be_bytes()]);
    let mut out = last;
    for _ in 1..rounds {
        last = hmac(&key, &[&last]);
        out.iter_mut().zip(&last).for_each(|(o, l)| *o ^= l);
    }
    out
}

pub fn password_key(name: &str, password: &str) -> String {
    let salt = format!("mimiclip-account-v1:{}", name.trim().to_lowercase());
    hex(&pbkdf2(password.as_bytes(), salt.as_bytes(), ROUNDS))
}

#[cfg(windows)]
fn pc_id() -> Option<String> {
    windows_registry::LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Cryptography").and_then(|k| k.get_string("MachineGuid")).ok()
}

#[cfg(unix)]
fn pc_id() -> Option<String> {
    ["/etc/machine-id", "/var/lib/dbus/machine-id"].iter().find_map(|p| std::fs::read_to_string(p).ok())
}

fn scrambled(id: &str) -> Option<String> {
    let id = id.trim().to_ascii_lowercase();
    (id.len() >= 16).then(|| hex(&hmac(&hmac_start(b"mimiclip-pc-v1"), &[id.as_bytes()])))
}

pub fn pc_number() -> Option<&'static str> {
    static NUMBER: OnceLock<Option<String>> = OnceLock::new();
    NUMBER.get_or_init(|| pc_id().and_then(|id| scrambled(&id))).as_deref()
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub server: String,
    pub name: String,
    token: String,
}

const FILE: &str = "account.bin";
const SHELF: &str = "accounts.bin";

pub fn read_locked<T: DeserializeOwned>(from: &Path) -> Option<T> {
    let bytes = std::fs::read(from).ok()?;
    #[cfg(windows)]
    let bytes = crate::desktop::unprotect(&bytes)?;
    serde_json::from_slice(&bytes).ok()
}

pub fn write_locked(to: &Path, what: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec(what).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let bytes = crate::desktop::protect(&bytes).ok_or("Windows couldn't lock the file")?;
    crate::keep::put(to, &bytes).map_err(|e| e.to_string())
}

impl Saved {
    pub fn load() -> Option<Saved> {
        Saved::load_from(&crate::config::config_dir())
    }

    pub fn store(&self) -> Result<(), String> {
        self.store_in(&crate::config::config_dir())
    }

    pub fn forget() {
        let _ = std::fs::remove_file(crate::config::config_dir().join(FILE));
    }

    fn load_from(dir: &Path) -> Option<Saved> {
        read_locked(&dir.join(FILE))
    }

    fn store_in(&self, dir: &Path) -> Result<(), String> {
        write_locked(&dir.join(FILE), self)
    }

    pub fn client(&self) -> Client {
        Client { server: self.server.clone(), token: self.token.clone() }
    }

    pub fn is(&self, server: &str, name: &str) -> bool {
        self.server == server && self.name.eq_ignore_ascii_case(name)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub server: String,
    pub name: String,
    key: String,
}

impl Kept {
    pub fn new(server: &str, name: &str, key: String) -> Kept {
        Kept { server: server.into(), name: name.into(), key }
    }

    pub fn key(&self) -> String {
        self.key.clone()
    }

    fn is(&self, server: &str, name: &str) -> bool {
        self.server == server && self.name.eq_ignore_ascii_case(name)
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub others: Vec<Saved>,
    pub kept: Vec<Kept>,
}

impl Shelf {
    pub fn load() -> Shelf {
        Shelf::load_from(&crate::config::config_dir())
    }

    pub fn store(&self) -> Result<(), String> {
        self.store_in(&crate::config::config_dir())
    }

    fn load_from(dir: &Path) -> Shelf {
        read_locked(&dir.join(SHELF)).unwrap_or_default()
    }

    fn store_in(&self, dir: &Path) -> Result<(), String> {
        let at = dir.join(SHELF);
        if *self == Shelf::default() {
            return if at.exists() { std::fs::remove_file(at).map_err(|e| e.to_string()) } else { Ok(()) };
        }
        write_locked(&at, self)
    }

    pub fn password_of(&self, server: &str, name: &str) -> Option<&Kept> {
        self.kept.iter().find(|k| k.is(server, name))
    }

    pub fn keep(&mut self, new: Kept) {
        self.kept.retain(|k| !k.is(&new.server, &new.name));
        self.kept.push(new);
    }

    pub fn drop_password(&mut self, server: &str, name: &str) {
        self.kept.retain(|k| !k.is(server, name));
    }

    pub fn take(&mut self, server: &str, name: &str) -> Option<Saved> {
        let at = self.others.iter().position(|o| o.is(server, name))?;
        Some(self.others.remove(at))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HelloAsk {
    pub challenge: String,
    pub rp: String,
    pub keys: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HelloNew {
    pub challenge: String,
    pub rp: String,
    pub user: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    App,
    Hello,
    Mail,
    #[serde(other)]
    Newer,
}

impl Way {
    pub fn word(self) -> &'static str {
        match self {
            Way::App => "app",
            Way::Hello => "hello",
            Way::Mail => "mail",
            Way::Newer => "",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Step {
    pub ways: Vec<Way>,
    pub mailed: bool,
    pub hello: Option<HelloAsk>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub code: String,
    pub message: String,
    pub step: Option<Box<Step>>,
}

impl Trouble {
    pub fn here(message: impl Into<String>) -> Trouble {
        Trouble { code: "here".into(), message: message.into(), step: None }
    }
}

impl From<String> for Trouble {
    fn from(message: String) -> Trouble {
        Trouble { code: "offline".into(), message, step: None }
    }
}

fn odd() -> Trouble {
    "The account server sent something odd. Try again in a bit.".to_string().into()
}

#[derive(Clone, PartialEq, Eq)]
pub struct Client {
    pub(crate) server: String,
    token: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct About {
    pub signups: String,
    pub youngest: i64,
    pub clip_bytes: u64,
    pub clip_minutes: u32,
    pub picture_bytes: u64,
    pub reasons: std::collections::BTreeMap<String, String>,
    pub themes: bool,
    pub steps: bool,
    pub accounts_a_pc: Option<usize>,
    pub feedback: bool,
    pub talk: bool,
    pub watch: bool,
    pub found: bool,
    pub asks: bool,
    pub quiet_days: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Device {
    pub id: String,
    pub device: String,
    pub seen: i64,
    pub here: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HelloKey {
    pub id: String,
    pub made: i64,
    pub seen: i64,
    pub here: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Me {
    pub key: String,
    pub name: String,
    pub id: String,
    pub adult: bool,
    pub stopped: Option<Stopped>,
    pub email: Option<String>,
    pub two_factor: bool,
    pub ways: Option<Vec<Way>>,
    pub hello_on: Vec<HelloKey>,
    pub recovery_left: u32,
    pub can_mail: bool,
    pub pc: Option<bool>,
    pub sessions: Vec<Device>,
    pub role: Role,
}

impl Me {
    pub fn on_hold(&self) -> Option<&Stopped> {
        self.stopped.as_ref().filter(|s| s.until > jiff::Timestamp::now().as_second())
    }

    pub fn has(&self, way: Way) -> bool {
        self.ways.as_ref().map_or(way == Way::App && self.two_factor, |w| w.contains(&way))
    }

    pub fn no_way_back(&self) -> bool {
        self.recovery_left == 0 && self.email.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Stopped {
    pub until: i64,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Member {
    pub key: String,
    pub id: String,
    pub name: String,
    pub owner: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub code: String,
    pub mine: bool,
    pub members: Vec<Member>,
}

pub type Json = serde_json::Value;

pub struct Entry {
    pub saved: Saved,
    pub recovery: Vec<String>,
}

#[derive(Clone, Default)]
pub struct Second {
    pub code: String,
    pub mail: bool,
    pub make_room: bool,
}

pub fn recovery(v: &Json) -> Vec<String> {
    v["recovery"].as_array().into_iter().flatten().filter_map(Json::as_str).map(str::to_string).collect()
}

fn place_of(server: &str) -> &str {
    let host = server.split_once("://").map_or(server, |(_, rest)| rest).split([':', '/']).next().unwrap_or_default();
    if host == "127.0.0.1" { "localhost" } else { host }
}

impl Client {
    pub fn new(server: &str) -> Client {
        Client { server: server.into(), token: String::new() }
    }

    #[cfg(test)]
    pub fn signed_in(server: &str) -> Client {
        Client { server: server.into(), token: "secret".into() }
    }

    #[cfg(test)]
    pub fn join(&self, name: &str, key: &str) -> Result<Saved, Trouble> {
        self.sign_up(name, key, "1999-04", "", &Second::default()).map(|e| e.saved)
    }

    pub(crate) fn at(&self, method: &'static str, path: &str, secs: u64) -> Ask {
        let ask = Ask::new(method, &format!("{}{path}", self.server), secs);
        if self.token.is_empty() { ask } else { ask.header("Authorization", format!("Bearer {}", self.token)) }
    }

    fn call(&self, path: &str, body: Option<Json>) -> Result<Json, Trouble> {
        self.hear(
            match body {
                Some(body) => self.at("POST", path, 30).json(body.to_string()),
                None => self.at("GET", path, 30),
            },
            None,
        )
    }

    pub(crate) fn hear(&self, ask: Ask, stop: Option<&AtomicBool>) -> Result<Json, Trouble> {
        let (code, text) = ask.text(WHO, stop)?;
        let v: Json = serde_json::from_str(&text).unwrap_or_default();
        if code == 200 && v.is_object() { Ok(v) } else { Err(refusal(code, &v)) }
    }

    fn enter(&self, path: &str, mut body: Json, second: &Second) -> Result<Entry, Trouble> {
        body["device"] = DEVICE.into();
        body["pc"] = pc_number().into();
        if second.make_room {
            body["make_room"] = true.into();
        }
        let v = self.prove(path, body, second)?;
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let token = text("token");
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) || !valid_name(&text("name")) {
            return Err(odd());
        }
        Ok(Entry { saved: Saved { server: self.server.clone(), name: text("name"), token }, recovery: recovery(&v) })
    }

    pub fn sign_up(&self, name: &str, key: &str, born: &str, invite: &str, second: &Second) -> Result<Entry, Trouble> {
        self.enter("/v1/signup", serde_json::json!({ "name": name, "key": key, "born": born, "invite": invite }), second)
    }

    pub fn sign_in(&self, name: &str, key: &str, second: &Second) -> Result<Entry, Trouble> {
        self.enter("/v1/signin", serde_json::json!({ "name": name, "key": key }), second)
    }

    pub fn finish_reset(&self, name: &str, key: &str, (what, code): (&str, &str), second: &Second) -> Result<Entry, Trouble> {
        self.enter("/v1/reset/finish", serde_json::json!({ "name": name, "key": key, what: code }), second)
    }

    pub fn act(&self, path: &str, body: Json) -> Result<Json, Trouble> {
        self.call(path, Some(body))
    }

    pub fn prove(&self, path: &str, mut body: Json, second: &Second) -> Result<Json, Trouble> {
        body["code"] = second.code.as_str().into();
        if second.mail {
            body["mail"] = true.into();
        }
        let asked = match self.act(path, body.clone()) {
            Err(t) if t.code == "code_needed" && !second.mail => t,
            other => return other,
        };
        let hello = asked.step.as_ref().and_then(|s| s.hello.as_ref());
        let Some(ask) = hello.filter(|a| a.rp == place_of(&self.server)) else { return Err(asked) };
        match crate::hello::sign(ask) {
            Ok(signed) => {
                body["hello"] = signed;
                self.act(path, body)
            }
            Err(message) => Err(Trouble { message, ..asked }),
        }
    }

    pub fn add_hello(&self, body: Json, second: &Second) -> Result<Json, Trouble> {
        let ask: HelloNew = serde_json::from_value(self.prove("/v1/2fa/hello", body, second)?).map_err(|_| odd())?;
        if ask.rp != place_of(&self.server) {
            return Err(odd());
        }
        self.act("/v1/2fa/hello/confirm", crate::hello::create(&ask)?)
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, Trouble> {
        serde_json::from_value(self.call(path, None)?).map_err(|_| odd())
    }

    pub fn send<T: DeserializeOwned>(&self, path: &str, body: Json) -> Result<T, Trouble> {
        serde_json::from_value(self.call(path, Some(body))?).map_err(|_| odd())
    }

    pub fn me(&self) -> Result<Me, Trouble> {
        self.get("/v1/me")
    }

    pub fn groups(&self) -> Result<Vec<Group>, Trouble> {
        serde_json::from_value(self.call("/v1/groups", None)?["groups"].take()).map_err(|_| odd())
    }

    pub fn clip(&self, groups: &[String], secs: u32) -> Result<u32, Trouble> {
        let told = self.act("/v1/groups/clip", serde_json::json!({ "secs": secs, "in": groups }))?;
        Ok(told["told"].as_u64().unwrap_or(0) as u32)
    }
}

pub(crate) fn refusal(code: u16, v: &Json) -> Trouble {
    let said = |k: &str| v[k].as_str().map(|s| s.chars().filter(|c| !c.is_control()).take(200).collect::<String>());
    Trouble {
        code: said("error").unwrap_or_else(|| "server".into()),
        message: said("message").unwrap_or_else(|| format!("The account server answered {code}. Try again in a bit.")),
        step: v.get("ways").and_then(|_| Step::deserialize(v).ok()).map(Box::new),
    }
}

pub fn valid_key(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Shift {
    pub joined: Option<String>,
    pub left: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Ready(Waiting),
    News(Box<News>),
    Here { group: String, keys: Vec<String> },
    Group(Shift),
    Clip { from: String, secs: Option<u32> },
    Lost,
    Refused(u16),
}

fn understand(line: &[u8]) -> Option<Heard> {
    let mut v: Json = serde_json::from_slice(line.strip_prefix(b"data: ").unwrap_or(line)).ok()?;
    if let Some(here) = v["here"].as_array() {
        let keys = here.iter().filter_map(Json::as_str).filter(|k| valid_key(k)).take(64).map(str::to_string).collect();
        return Some(Heard::Here { group: v["in"].as_str().filter(|g| valid_key(g))?.to_string(), keys });
    }
    if v["ready"].is_object() {
        return serde_json::from_value(v["ready"].take()).ok().map(Heard::Ready);
    }
    if v["group"].is_object() {
        return serde_json::from_value(v["group"].take()).ok().map(Heard::Group);
    }
    if v["clip"].is_null() {
        return serde_json::from_value(v).ok().map(Box::new).map(Heard::News);
    }
    let from = v["clip"]["from"].as_str().filter(|k| valid_key(k))?.to_string();
    Some(Heard::Clip { from, secs: v["clip"]["secs"].as_u64().filter(|s| (1..=3600).contains(s)).map(|s| s as u32) })
}

pub struct Live {
    line: Arc<Line>,
    pub rx: Receiver<Heard>,
}

const FIRST_WORDS: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 25 });

fn listen(client: &Client, path: &str, plain: bool, line: &Arc<Line>, say: &mut impl FnMut(Heard)) -> Option<u16> {
    client.at("GET", path, 0).listen(line, plain, FIRST_WORDS, |text| {
        if let Some(h) = understand(text) {
            say(h);
        }
    })
}

impl Live {
    pub fn start(client: Client, path: String, wake: impl Fn() + Send + 'static) -> Live {
        let (tx, rx): (Sender<Heard>, _) = channel();
        let line = Arc::new(Line::default());
        let mine = line.clone();
        std::thread::spawn(move || {
            let mut wait = 2;
            while !mine.is_over() {
                let started = Instant::now();
                let heard = Cell::new(false);
                let mut say = |h: Heard| {
                    heard.set(true);
                    let _ = tx.send(h);
                    wake();
                };
                let mut refused = listen(&client, &path, false, &mine, &mut say);
                if !heard.get() && !matches!(refused, Some(401 | 404)) && !mine.is_over() {
                    refused = listen(&client, &path, true, &mine, &mut say);
                }
                if mine.is_over() {
                    return;
                }
                match refused {
                    Some(401) => return say(Heard::Refused(401)),
                    Some(code @ (403 | 404)) => say(Heard::Refused(code)),
                    _ => say(Heard::Lost),
                }
                wait = if started.elapsed() > Duration::from_secs(60) { 2 } else { (wait * 2).min(300) };
                let spread = RandomState::new().build_hasher().finish() % 4000;
                let until = Instant::now() + Duration::from_secs(wait) + Duration::from_millis(spread);
                while Instant::now() < until && !mine.is_over() {
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        });
        Live { line, rx }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.line.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::tests::{pretend, reply};
    use std::io::Write;
    use std::io::{BufRead, BufReader};

    #[test]
    fn passwords_are_stretched_the_standard_way() {
        assert_eq!(hex(&pbkdf2(b"password", b"salt", 1)), "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b");
        assert_eq!(hex(&pbkdf2(b"password", b"salt", 4096)), "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a");
        let long = [b'x'; 100];
        assert_eq!(pbkdf2(&long, b"s", 2), pbkdf2(&Sha256::digest(long), b"s", 2));
        let started = Instant::now();
        let key = password_key("Mimi", "correct horse battery");
        assert_eq!(key, "e319849e6750c318b68008b026147ad2e04dce988e20f55f2ba5d79478f6811b", "mimiclip.cc makes the same one in a browser");
        println!("one password takes {} ms", started.elapsed().as_millis());
        assert_eq!(key, password_key("mimi ", "correct horse battery"));
        assert_ne!(key, password_key("mimi2", "correct horse battery"));
        assert!(key.len() == 64 && started.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn a_sign_in_is_remembered_and_kept_private() {
        let dir = std::env::temp_dir().join(format!("mimiclip-account-{}", std::process::id()));
        let saved = Saved { server: "https://x.y".into(), name: "mimi".into(), token: "secret".into() };
        assert!(Saved::load_from(&dir).is_none());
        for _ in 0..2 {
            saved.store_in(&dir).unwrap();
        }
        assert!(Saved::load_from(&dir).unwrap() == saved);
        let bytes = std::fs::read(dir.join(FILE)).unwrap();
        #[cfg(windows)]
        assert!(!bytes.windows(6).any(|w| w == b"secret"), "locked to this Windows account");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join(FILE)).unwrap().permissions()) & 0o777, 0o600);
        std::fs::write(dir.join(FILE), &bytes[..bytes.len() / 2]).unwrap();
        assert!(Saved::load_from(&dir).is_none(), "a damaged file means signed out");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_second_account_and_a_saved_password_stay_private_too() {
        let dir = std::env::temp_dir().join(format!("mimiclip-shelf-{}", std::process::id()));
        let at = "https://x.y";
        let saved = |name: &str| Saved { server: at.into(), name: name.into(), token: "secret".into() };
        let mut shelf = Shelf { others: vec![saved("Ben")], kept: vec![] };
        shelf.keep(Kept::new(at, "Mimi", "old secret".into()));
        shelf.keep(Kept::new(at, "mimi", "new secret".into()));
        assert_eq!((shelf.kept.len(), shelf.password_of(at, "MIMI").unwrap().key().as_str()), (1, "new secret"));
        assert!(shelf.password_of("https://else.where", "mimi").is_none(), "only for the server it belongs to");
        shelf.store_in(&dir).unwrap();
        assert!(Shelf::load_from(&dir) == shelf);
        let bytes = std::fs::read(dir.join(SHELF)).unwrap();
        #[cfg(windows)]
        assert!(!bytes.windows(6).any(|w| w == b"secret"), "locked to this Windows account");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join(SHELF)).unwrap().permissions()) & 0o777, 0o600);
        std::fs::write(dir.join(SHELF), &bytes[..bytes.len() / 2]).unwrap();
        assert!(Shelf::load_from(&dir) == Shelf::default());
        assert!(shelf.take(at, "ben").is_some() && shelf.take(at, "ben").is_none());
        shelf.drop_password(at, "Mimi");
        shelf.store_in(&dir).unwrap();
        assert!(!dir.join(SHELF).exists(), "nothing to keep, no file");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn this_pc_has_a_number_that_says_nothing_about_it() {
        let number = pc_number().unwrap();
        assert!(number.len() == 64 && number.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(!pc_id().unwrap().contains(&number[..8]));
        let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
        assert_eq!(scrambled(id), scrambled(&format!(" {}\n", id.to_uppercase())));
        assert_ne!(scrambled(id), scrambled("1f8fad5b-d9cb-469f-a165-70867728950e"));
        assert_eq!(scrambled("0000"), None);
    }

    #[test]
    fn the_second_step_says_what_can_be_used() {
        let v = serde_json::json!({
            "error": "code_needed", "message": "Confirm it's you", "mailed": true, "ways": ["app", "hello", "carrier_pigeon"],
            "hello": { "challenge": "abc", "rp": "mimiclip.cc", "keys": ["k"] },
        });
        let step = refusal(403, &v).step.unwrap();
        assert_eq!(step.ways, [Way::App, Way::Hello, Way::Newer]);
        assert!(step.mailed && step.hello.unwrap().keys == ["k"]);
        let old = refusal(403, &serde_json::json!({ "error": "code_needed", "message": "Enter the code" }));
        assert_eq!((old.code.as_str(), old.step), ("code_needed", None));
        assert_eq!(place_of("https://mimiclip.cc"), "mimiclip.cc");
        assert_eq!((place_of("http://127.0.0.1:8799"), place_of("https://a.b:8443")), ("localhost", "a.b"));
        let me: Me = serde_json::from_value(serde_json::json!({ "two_factor": true })).unwrap();
        assert!(me.has(Way::App) && !me.has(Way::Hello) && me.no_way_back());
        let me: Me = serde_json::from_value(serde_json::json!({ "two_factor": true, "ways": ["mail"], "recovery_left": 3 })).unwrap();
        assert!(!me.has(Way::App) && me.has(Way::Mail) && !me.no_way_back());
    }

    #[test]
    fn a_hello_question_for_another_site_is_never_answered() {
        let (at, asked) = pretend(|_, s| {
            reply(
                s,
                "403 Forbidden",
                r#"{"error":"code_needed","message":"Confirm it's you","ways":["hello"],"hello":{"challenge":"abc","rp":"mimiclip.cc","keys":["AAAA"]}}"#,
            );
        });
        let t = Client::new(&at).sign_in("mimi", &"ab".repeat(32), &Second::default()).err().unwrap();
        assert_eq!((t.code.as_str(), t.message.as_str()), ("code_needed", "Confirm it's you"));
        assert_eq!(asked.try_iter().count(), 1, "it stops there");
    }

    #[test]
    fn weak_passwords_are_turned_down() {
        for bad in ["short", "aaaaaaaaaaaa", "password123", "1234567890", "qwerty123456", "xx-Mimi-42-yy", "passwordpassword"] {
            assert!(weak_password("mimi", bad).is_some(), "{bad}");
        }
        for good in ["correct horse battery", "Tq7!vv0pLz", "ночь улица фонарь"] {
            assert_eq!(weak_password("mimi", good), None, "{good}");
        }
    }

    #[test]
    fn only_safe_servers() {
        for good in ["https://accounts.example.com", " https://a.b:8443/ ", "http://127.0.0.1:8799", "http://localhost:1"] {
            assert!(valid_server(good).is_some(), "{good}");
        }
        for bad in [
            "",
            "http://example.com",
            "https://",
            "ftp://x.y",
            "https://a.b/path",
            "https://user@a.b",
            "https://a.b:0",
            "http://127.0.0.1.evil.com",
        ] {
            assert!(valid_server(bad).is_none(), "{bad}");
        }
        assert!(valid_name("Mimi.Fan") && !valid_name("ab") && !valid_name(".abc") && !valid_name("a b c"));
    }

    #[test]
    fn only_sensible_messages_are_believed() {
        let ben = "be".repeat(16);
        let hear = |text: String| understand(text.replace("BEN", &ben).as_bytes());
        assert_eq!(hear(r#"{"clip":{"from":"BEN","secs":30}}"#.into()), Some(Heard::Clip { from: ben.clone(), secs: Some(30) }));
        assert_eq!(hear(r#"{"clip":{"from":"BEN","secs":99999}}"#.into()), Some(Heard::Clip { from: ben.clone(), secs: None }));
        assert_eq!(
            hear(r#"data: {"here":["BEN","<script>",5],"in":"BEN"}"#.into()),
            Some(Heard::Here { group: ben.clone(), keys: vec![ben.clone()] })
        );
        assert!(
            matches!(hear(r#"{"ready":{"messages":2,"asking":1,"notices":[]}}"#.into()), Some(Heard::Ready(w)) if w.messages == 2 && w.asking == 1)
        );
        assert!(matches!(hear(r#"{"message":{"n":4,"from":"BEN","with":"BEN","text":"hi","made":1}}"#.into()), Some(Heard::News(_))));
        for odd in ["{}", "nope", ":", r#"{"clip":{"from":"ben"}}"#, r#"{"clip":7}"#, r#"{"message":7}"#, r#"{"here":["BEN"]}"#] {
            assert_eq!(hear(odd.into()), None, "{odd}");
        }
    }

    #[test]
    fn a_sign_in_only_goes_to_your_own_server() {
        let (other, elsewhere) = pretend(|_, s| reply(s, "200 OK", "{}"));
        let (at, asked) = pretend(move |head, s| match head.split(' ').nth(1).unwrap() {
            "/moved" => _ = write!(s, "HTTP/1.1 307 Moved\r\nLocation: {other}/\r\nContent-Length: 0\r\n\r\n"),
            "/closed" => reply(s, "403 Forbidden", r#"{"error":"closed","message":"Sign-ups are closed."}"#),
            _ => reply(s, "200 OK", r#"{"done":true}"#),
        });
        let mine = Client::signed_in(&at);
        let head = || asked.recv_timeout(Duration::from_secs(5)).unwrap().1.to_ascii_lowercase();
        mine.act("/v1/x", serde_json::json!({ "a": 1 })).unwrap();
        let told = head();
        assert!(told.starts_with("post /v1/x ") && told.contains("authorization: bearer secret\r\n"), "{told}");
        assert!(told.contains("content-type: application/json\r\n") && !told.contains("origin:"), "{told}");
        Client::new(&at).get::<Json>("/v1/about").unwrap();
        assert!(!head().contains("authorization"), "nothing to say when you're signed out");
        assert!(mine.act("/moved", serde_json::json!({})).unwrap_err().message.contains("307"));
        assert!(elsewhere.try_recv().is_err(), "it's never carried along to another server");
        let closed = mine.get::<Json>("/closed").unwrap_err();
        assert_eq!((closed.code.as_str(), closed.message.as_str()), ("closed", "Sign-ups are closed."));
        assert_eq!(Client::signed_in("http://127.0.0.1:9").get::<Json>("/").unwrap_err().code, "offline");
    }

    fn wait_for(live: &Live, want: impl Fn(&Heard) -> bool) -> Heard {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            match live.rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(h) if want(&h) => return h,
                Ok(_) => {}
                Err(e) => panic!("nothing heard: {e}"),
            }
        }
    }

    #[test]
    fn blocked_websockets_are_no_reason_to_miss_anything() {
        let room = "be".repeat(16);
        for swallowed in [false, true] {
            let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}", door.local_addr().unwrap());
            let news = format!("data: {{\"here\":[\"{room}\"],\"in\":\"{room}\"}}\n\n");
            std::thread::spawn(move || {
                let mut open = vec![];
                for socket in door.incoming().take(2) {
                    let mut socket = socket.unwrap();
                    let mut asked = String::new();
                    let mut lines = BufReader::new(socket.try_clone().unwrap());
                    while lines.read_line(&mut asked).is_ok_and(|n| n > 2) {}
                    asked.make_ascii_lowercase();
                    let answer = if asked.contains("upgrade: websocket") {
                        if swallowed { String::new() } else { "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n".into() }
                    } else {
                        assert!(asked.contains("accept: text/event-stream\r\n"), "{asked}");
                        format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n{news}")
                    };
                    socket.write_all(answer.as_bytes()).unwrap();
                    if swallowed || answer.contains("200 OK") {
                        open.push(socket);
                    }
                }
                std::thread::sleep(Duration::from_secs(5));
            });
            let live = Live::start(Client::new(&at), "/v1/groups/live?in=x".into(), || {});
            let first = wait_for(&live, |_| true);
            assert_eq!(first, Heard::Here { group: room.clone(), keys: vec![room.clone()] }, "swallowed: {swallowed}");
        }
    }

    #[test]
    #[ignore = "asks the server that people use, without making an account"]
    fn the_server_that_people_use_answers() {
        let about: About = Client::new(&server("").unwrap()).get("/v1/about").unwrap();
        assert!(["open", "invite", "closed"].contains(&about.signups.as_str()), "{about:?}");
        assert!(about.youngest >= 13 && about.clip_bytes > 0 && !about.reasons.is_empty(), "{about:?}");
        let live = Live::start(Client::new(&server("").unwrap()), "/v1/live".into(), || {});
        assert_eq!(wait_for(&live, |_| true), Heard::Refused(401), "nobody listens in without signing in");
    }

    #[test]
    #[ignore = "needs the account server running at MIMICLIP_TEST_SERVER"]
    fn accounts_and_clip_together_work_against_the_real_server() {
        let at = valid_server(&std::env::var("MIMICLIP_TEST_SERVER").unwrap()).unwrap();
        let open = Client::new(&at);
        let (key, none) = ("ab".repeat(32), Second::default());
        let (anna, ben) = (open.join("anna", &key).unwrap(), open.join("ben", &key).unwrap());
        assert_eq!(open.join("Anna", &key).err().unwrap().code, "taken");
        assert_eq!(open.sign_up("kid", &key, "2020-01", "", &none).err().unwrap().code, "young");
        assert_eq!(open.sign_in("anna", &"cd".repeat(32), &none).err().unwrap().code, "password");
        let zoe = open.sign_up("zoe", &key, "1999-04", "", &none).unwrap();
        if open.get::<About>("/v1/about").unwrap().steps {
            let fresh = "cd".repeat(32);
            assert_eq!(zoe.recovery.len(), 10);
            assert!(open.finish_reset("zoe", &fresh, ("rescue", "AAAA-BBBB-CCCC-DDDD"), &none).is_err_and(|t| t.code == "rescue"));
            let back = open.finish_reset("zoe", &fresh, ("rescue", &zoe.recovery[0]), &none).unwrap().saved.client();
            let me = back.me().unwrap();
            assert_eq!((me.recovery_left, me.pc, me.ways, me.hello_on.len()), (9, Some(true), Some(vec![]), 0));
            assert_eq!(recovery(&back.prove("/v1/2fa/recovery", serde_json::json!({ "key": fresh }), &none).unwrap()).len(), 10);
            assert_eq!(open.sign_in("zoe", &key, &none).err().unwrap().code, "password");
        }
        assert_eq!(open.me().unwrap_err().code, "session");
        let (a, b) = (anna.client(), ben.client());
        assert_eq!((a.me().unwrap().name.as_str(), a.me().unwrap().sessions[0].device.as_str()), ("anna", DEVICE));

        a.act("/v1/groups", serde_json::json!({ "name": "Squad \"q\" \\ \u{fc}" })).unwrap();
        let g = a.groups().unwrap().remove(0);
        assert_eq!(g.name, "Squad \"q\" \\ \u{fc}");
        b.act("/v1/groups/join", serde_json::json!({ "code": g.code })).unwrap();
        assert_eq!(a.groups().unwrap()[0].members.len(), 2);

        let (anna_key, ben_key) = (a.me().unwrap().key, b.me().unwrap().key);
        let path = |id: &str| format!("/v1/groups/live?in={id}");
        let live = Live::start(b, path(&g.id), || {});
        let here = Heard::Here { group: g.id.clone(), keys: vec![ben_key.clone()] };
        assert_eq!(wait_for(&live, |h| matches!(h, Heard::Here { .. })), here);
        let sent = Instant::now();
        let only = [g.id.clone()];
        assert_eq!(a.clip(&only, 45).unwrap(), 1);
        let heard = wait_for(&live, |h| matches!(h, Heard::Clip { .. }));
        println!("a clip arrived after {} ms", sent.elapsed().as_millis());
        assert_eq!(heard, Heard::Clip { from: anna_key, secs: Some(45) });
        assert_eq!(a.clip(&only, 45).unwrap_err().code, "slow");

        a.act("/v1/groups/remove", serde_json::json!({ "id": g.id, "key": ben_key })).unwrap();
        assert_eq!(wait_for(&live, |h| matches!(h, Heard::Refused(_))), Heard::Refused(404));
        let refused = Live::start(open.clone(), path(&g.id), || {});
        assert_eq!(wait_for(&refused, |_| true), Heard::Refused(401));
        let nowhere = Live::start(Client::new("http://127.0.0.1:9"), path(&g.id), || {});
        assert_eq!(wait_for(&nowhere, |_| true), Heard::Lost);

        let mine = Live::start(a.clone(), path(&a.groups().unwrap()[0].id), || {});
        wait_for(&mine, |h| matches!(h, Heard::Here { .. }));
        let line = mine.line.clone();
        drop(mine);
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(Arc::strong_count(&line), 1, "nothing is left when it's switched off");
        a.act("/v1/delete", serde_json::json!({ "key": key })).unwrap();
        assert_eq!(a.me().unwrap_err().code, "session");
    }
}
