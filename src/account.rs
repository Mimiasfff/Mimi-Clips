use crate::curl::{self, quote};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SERVER: &str = "";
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

fn pbkdf2(password: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let (inner, outer) = hmac_start(password);
    let mac = |parts: &[&[u8]]| -> [u8; 32] {
        let mut i = inner.clone();
        parts.iter().for_each(|p| i.update(p));
        let mut o = outer.clone();
        o.update(i.finalize());
        o.finalize().into()
    };
    let mut last = mac(&[salt, &1u32.to_be_bytes()]);
    let mut out = last;
    for _ in 1..rounds {
        last = mac(&[&last]);
        out.iter_mut().zip(&last).for_each(|(o, l)| *o ^= l);
    }
    out
}

pub fn password_key(name: &str, password: &str) -> String {
    let salt = format!("mimiclip-account-v1:{}", name.trim().to_lowercase());
    pbkdf2(password.as_bytes(), salt.as_bytes(), ROUNDS).iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub server: String,
    pub name: String,
    token: String,
}

const FILE: &str = "account.bin";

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
        let bytes = std::fs::read(dir.join(FILE)).ok()?;
        #[cfg(windows)]
        let bytes = crate::desktop::unprotect(&bytes)?;
        serde_json::from_slice(&bytes).ok()
    }

    fn store_in(&self, dir: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let bytes = crate::desktop::protect(&bytes).ok_or("Windows couldn't lock the sign-in")?;
        let tmp = dir.join(FILE).with_extension("tmp");
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&tmp);
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        open.open(&tmp)
            .and_then(|mut f| f.write_all(&bytes))
            .and_then(|()| std::fs::rename(&tmp, dir.join(FILE)))
            .map_err(|e| e.to_string())
    }

    pub fn client(&self) -> Client {
        Client { server: self.server.clone(), token: self.token.clone() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub code: String,
    pub message: String,
}

impl From<String> for Trouble {
    fn from(message: String) -> Trouble {
        Trouble { code: "offline".into(), message }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Client {
    server: String,
    token: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Device {
    pub id: String,
    pub device: String,
    pub seen: i64,
    pub here: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Me {
    pub name: String,
    pub email: Option<String>,
    pub two_factor: bool,
    pub recovery_left: u32,
    pub can_mail: bool,
    pub sessions: Vec<Device>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Member {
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

type Json = serde_json::Value;

impl Client {
    pub fn new(server: &str) -> Client {
        Client { server: server.into(), token: String::new() }
    }

    fn options(&self, path: &str, live: bool) -> String {
        let address = format!("{}{path}", self.server);
        let address = if live { address.replacen("http", "ws", 1) } else { address };
        let mut c = format!("url = {}\n", quote(&address));
        if !self.token.is_empty() {
            c += &format!("header = {}\n", quote(&format!("Authorization: Bearer {}", self.token)));
        }
        c
    }

    fn call(&self, path: &str, body: Option<Json>) -> Result<Json, Trouble> {
        let mut c = self.options(path, false);
        if let Some(body) = body {
            c += &format!("header = \"Content-Type: application/json\"\ndata-raw = {}\n", quote(&body.to_string()));
        }
        let secure = self.server.starts_with("https://");
        let (code, text) = curl::run(curl::command(secure, 30), &c, &AtomicBool::new(false), "the account server")?;
        let v: Json = serde_json::from_str(&text).unwrap_or_default();
        if code == 200 && v.is_object() {
            return Ok(v);
        }
        let said = |k: &str| v[k].as_str().map(|s| s.chars().filter(|c| !c.is_control()).take(200).collect::<String>());
        Err(Trouble {
            code: said("error").unwrap_or_else(|| "server".into()),
            message: said("message").unwrap_or_else(|| format!("The account server answered {code}. Try again in a bit.")),
        })
    }

    fn enter(&self, path: &str, mut body: Json) -> Result<Saved, Trouble> {
        body["device"] = DEVICE.into();
        let v = self.call(path, Some(body))?;
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let token = text("token");
        if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) || !valid_name(&text("name")) {
            return Err("The account server sent something odd. Try again in a bit.".to_string().into());
        }
        Ok(Saved { server: self.server.clone(), name: text("name"), token })
    }

    pub fn sign_up(&self, name: &str, key: &str) -> Result<Saved, Trouble> {
        self.enter("/v1/signup", serde_json::json!({ "name": name, "key": key }))
    }

    pub fn sign_in(&self, name: &str, key: &str, code: &str) -> Result<Saved, Trouble> {
        self.enter("/v1/signin", serde_json::json!({ "name": name, "key": key, "code": code }))
    }

    pub fn finish_reset(&self, name: &str, mail_code: &str, key: &str, code: &str) -> Result<Saved, Trouble> {
        self.enter("/v1/reset/finish", serde_json::json!({ "name": name, "mail_code": mail_code, "key": key, "code": code }))
    }

    pub fn act(&self, path: &str, body: Json) -> Result<Json, Trouble> {
        self.call(path, Some(body))
    }

    pub fn me(&self) -> Result<Me, Trouble> {
        serde_json::from_value(self.call("/v1/me", None)?).map_err(|e| e.to_string().into())
    }

    pub fn groups(&self) -> Result<Vec<Group>, Trouble> {
        let groups = self.call("/v1/groups", None)?["groups"].take();
        serde_json::from_value(groups).map_err(|e| e.to_string().into())
    }

    pub fn clip(&self, group: &str, secs: u32) -> Result<u32, Trouble> {
        let told = self.call(&format!("/v1/groups/{group}/clip"), Some(serde_json::json!({ "secs": secs })))?;
        Ok(told["told"].as_u64().unwrap_or(0) as u32)
    }
}

pub fn valid_group(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Here(Vec<String>),
    Clip { from: String, secs: Option<u32> },
    Lost,
    Refused(u16),
    Unsupported,
}

fn understand(line: &[u8]) -> Option<Heard> {
    let v: Json = serde_json::from_slice(line).ok()?;
    if let Some(here) = v["here"].as_array() {
        return Some(Heard::Here(here.iter().filter_map(Json::as_str).filter(|n| valid_name(n)).take(64).map(str::to_string).collect()));
    }
    let from = v["clip"]["from"].as_str().filter(|n| valid_name(n))?.to_string();
    Some(Heard::Clip { from, secs: v["clip"]["secs"].as_u64().filter(|s| (1..=3600).contains(s)).map(|s| s as u32) })
}

#[derive(Default)]
struct Line {
    stop: AtomicBool,
    child: Mutex<Option<Child>>,
}

pub struct Live {
    line: Arc<Line>,
    pub rx: Receiver<Heard>,
}

const LONGEST_LINE: u64 = 4096;

fn listen(client: &Client, group: &str, line: &Line, say: &mut impl FnMut(Heard)) -> Option<Heard> {
    let secure = client.server.starts_with("https://");
    let mut cmd = crate::process::command("curl");
    cmd.args(["-q", "-sS", "-N", "--proto", if secure { "=wss" } else { "=ws" }, "--connect-timeout", "20", "--keepalive-time", "30"])
        .args(["-A", concat!("MimiClip/", env!("CARGO_PKG_VERSION")), "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().ok()?;
    #[cfg(windows)]
    let _guard = crate::recorder::guard(&child);
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(client.options(&format!("/v1/groups/{group}/live"), true).as_bytes());
    }
    let (out, err) = (child.stdout.take()?, child.stderr.take()?);
    {
        let mut held = line.child.lock().ok()?;
        if line.stop.load(Ordering::SeqCst) {
            let _ = child.kill();
        }
        *held = Some(child);
    }
    let mut out = BufReader::new(out);
    let mut text = Vec::new();
    loop {
        text.clear();
        match (&mut out).take(LONGEST_LINE).read_until(b'\n', &mut text) {
            Ok(n) if n > 0 && text.ends_with(b"\n") => {
                if let Some(h) = understand(&text) {
                    say(h);
                }
            }
            _ => break,
        }
    }
    let mut child = line.child.lock().ok()?.take()?;
    let _ = child.kill();
    let status = child.wait().ok()?;
    let mut why = String::new();
    let _ = err.take(LONGEST_LINE).read_to_string(&mut why);
    match status.code() {
        Some(1 | 2 | 4) => Some(Heard::Unsupported),
        Some(22) => {
            why.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).rfind(|n| (400..600).contains(n)).map(Heard::Refused)
        }
        _ => None,
    }
}

impl Live {
    pub fn start(client: Client, group: String, wake: impl Fn() + Send + 'static) -> Live {
        let (tx, rx): (Sender<Heard>, _) = channel();
        let line = Arc::new(Line::default());
        let mine = line.clone();
        std::thread::spawn(move || {
            let mut wait = 2;
            while !mine.stop.load(Ordering::SeqCst) {
                let started = Instant::now();
                let mut say = |h: Heard| {
                    let _ = tx.send(h);
                    wake();
                };
                let ended = listen(&client, &group, &mine, &mut say);
                if mine.stop.load(Ordering::SeqCst) {
                    return;
                }
                match ended {
                    Some(h @ (Heard::Unsupported | Heard::Refused(401 | 404))) => return say(h),
                    _ => say(Heard::Lost),
                }
                wait = if started.elapsed() > Duration::from_secs(60) { 2 } else { (wait * 2).min(300) };
                let jitter = u64::from(std::process::id() % 1000) + started.elapsed().as_millis() as u64 % 500;
                let until = Instant::now() + Duration::from_secs(wait) + Duration::from_millis(jitter);
                while Instant::now() < until && !mine.stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        });
        Live { line, rx }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.line.stop.store(true, Ordering::SeqCst);
        if let Ok(mut child) = self.line.child.lock()
            && let Some(c) = child.as_mut()
        {
            let _ = c.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn passwords_are_stretched_the_standard_way() {
        assert_eq!(hex(&pbkdf2(b"password", b"salt", 1)), "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b");
        assert_eq!(hex(&pbkdf2(b"password", b"salt", 4096)), "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a");
        let long = [b'x'; 100];
        assert_eq!(pbkdf2(&long, b"s", 2), pbkdf2(&Sha256::digest(long), b"s", 2));
        let started = Instant::now();
        let key = password_key("Mimi", "correct horse battery");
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
        assert_eq!(understand(br#"{"clip":{"from":"ben","secs":30}}"#), Some(Heard::Clip { from: "ben".into(), secs: Some(30) }));
        assert_eq!(understand(br#"{"clip":{"from":"ben","secs":99999}}"#), Some(Heard::Clip { from: "ben".into(), secs: None }));
        assert_eq!(understand(br#"{"here":["ben","<script>",5]}"#), Some(Heard::Here(vec!["ben".into()])));
        for odd in [&b"{}"[..], b"nope", br#"{"clip":{"from":"a\nb"}}"#, br#"{"clip":7}"#] {
            assert_eq!(understand(odd), None);
        }
    }

    #[test]
    fn a_sign_in_never_shows_up_in_a_command_line() {
        let c = Client { server: "https://x.y".into(), token: "secret".into() };
        assert_eq!(c.options("/v1/me", false), "url = \"https://x.y/v1/me\"\nheader = \"Authorization: Bearer secret\"\n");
        assert!(c.options("/v1/groups/1/live", true).starts_with("url = \"wss://x.y/"));
        let home = Client { server: "http://127.0.0.1:5".into(), token: String::new() };
        assert_eq!(home.options("/a", true), "url = \"ws://127.0.0.1:5/a\"\n");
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
    #[ignore = "needs the account server running at MIMICLIP_TEST_SERVER"]
    fn accounts_and_clip_together_work_against_the_real_server() {
        let at = valid_server(&std::env::var("MIMICLIP_TEST_SERVER").unwrap()).unwrap();
        let open = Client::new(&at);
        let key = "ab".repeat(32);
        let (anna, ben) = (open.sign_up("anna", &key).unwrap(), open.sign_up("ben", &key).unwrap());
        assert_eq!(open.sign_up("Anna", &key).err().unwrap().code, "taken");
        assert_eq!(open.sign_in("anna", &"cd".repeat(32), "").err().unwrap().code, "password");
        assert_eq!(open.me().unwrap_err().code, "session");
        let (a, b) = (anna.client(), ben.client());
        assert_eq!((a.me().unwrap().name.as_str(), a.me().unwrap().sessions[0].device.as_str()), ("anna", DEVICE));

        a.act("/v1/groups", serde_json::json!({ "name": "Squad \"q\" \\ \u{fc}" })).unwrap();
        let g = a.groups().unwrap().remove(0);
        assert_eq!(g.name, "Squad \"q\" \\ \u{fc}");
        b.act("/v1/groups/join", serde_json::json!({ "code": g.code })).unwrap();
        assert_eq!(a.groups().unwrap()[0].members.len(), 2);

        let live = Live::start(b, g.id.clone(), || {});
        assert_eq!(wait_for(&live, |h| matches!(h, Heard::Here(_))), Heard::Here(vec!["ben".into()]));
        let sent = Instant::now();
        assert_eq!(a.clip(&g.id, 45).unwrap(), 1);
        let heard = wait_for(&live, |h| matches!(h, Heard::Clip { .. }));
        println!("a clip arrived after {} ms", sent.elapsed().as_millis());
        assert_eq!(heard, Heard::Clip { from: "anna".into(), secs: Some(45) });
        assert_eq!(a.clip(&g.id, 45).unwrap_err().code, "slow");

        a.act("/v1/groups/remove", serde_json::json!({ "id": g.id, "name": "ben" })).unwrap();
        assert_eq!(wait_for(&live, |h| matches!(h, Heard::Refused(_))), Heard::Refused(404));
        let refused = Live::start(open, g.id.clone(), || {});
        assert_eq!(wait_for(&refused, |_| true), Heard::Refused(401));
        let nowhere = Live::start(Client::new("http://127.0.0.1:9"), g.id, || {});
        assert_eq!(wait_for(&nowhere, |_| true), Heard::Lost);

        let mine = Live::start(a.clone(), a.groups().unwrap()[0].id.clone(), || {});
        wait_for(&mine, |h| matches!(h, Heard::Here(_)));
        let line = mine.line.clone();
        drop(mine);
        std::thread::sleep(Duration::from_millis(800));
        assert!(line.child.lock().unwrap().is_none(), "the helper is gone when it's switched off");
        a.act("/v1/delete", serde_json::json!({ "key": key })).unwrap();
        assert_eq!(a.me().unwrap_err().code, "session");
    }
}
