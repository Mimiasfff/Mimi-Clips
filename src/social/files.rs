use crate::account::{Client, Json, Trouble, WHO};
use crate::net::{Ask, STOPPED};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

const PIECE: u64 = 4 << 20;
const TRIES: u32 = 6;
const AT_ONCE: usize = 6;
const TYPES: [&str; 5] = ["png", "jpg", "webp", "gif", "mp4"];

pub fn folder() -> PathBuf {
    crate::config::cache_dir().join("community")
}

pub fn name_of(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("/f/")?;
    let (name, query) = rest.split_once('?')?;
    let (id, kind) = name.split_once('.')?;
    let hex = |s: &str| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit());
    let (until, sign) = query.strip_prefix("u=")?.split_once("&s=")?;
    (hex(id) && TYPES.contains(&kind) && hex(sign) && until.len() < 16 && until.bytes().all(|b| b.is_ascii_digit())).then_some(name)
}

fn part(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    path.with_file_name(name)
}

pub fn forget(names: impl Iterator<Item = String>) {
    let stays = |p: &PathBuf| std::fs::remove_file(p).is_err() && p.is_file();
    let mut left: Vec<PathBuf> = names.map(|n| folder().join(n)).filter(stays).collect();
    if left.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(250));
            left.retain(stays);
            if left.is_empty() {
                break;
            }
        }
    });
}

fn load(address: &str, to: &Path, most: u64, secs: u64, stop: Option<&AtomicBool>, tick: impl FnMut(u64)) -> Result<(), String> {
    match Ask::get(address, secs).follow(3).quiet_for(30).save(WHO, &part(to), most, stop, tick)? {
        (200, _) => Ok(()),
        (code, _) => Err(format!("The server answered {code}")),
    }
}

impl Client {
    fn file_address(&self, url: &str) -> Option<String> {
        name_of(url)?;
        Some(format!("{}/f/{}", self.server, url.split_once("/f/")?.1))
    }

    fn load_all(wanted: &[(String, PathBuf)], most: u64) -> Vec<bool> {
        let next = AtomicUsize::new(0);
        let work = || {
            let mut good = vec![];
            loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                let Some((address, to)) = wanted.get(n) else { return good };
                if load(address, to, most, 120, None, |_| {}).is_ok() {
                    good.push(n);
                }
            }
        };
        let good: Vec<usize> = std::thread::scope(|s| {
            let going: Vec<_> = (0..wanted.len().min(AT_ONCE)).map(|_| s.spawn(work)).collect();
            going.into_iter().flat_map(|g| g.join().unwrap_or_default()).collect()
        });
        (0..wanted.len()).map(|n| good.contains(&n)).collect()
    }

    pub fn fetch(&self, wanted: &[(String, PathBuf)], most: u64) -> Vec<bool> {
        let known: Vec<_> = wanted.iter().map(|(url, to)| self.file_address(url).map(|a| (a, to.clone()))).collect();
        let asked: Vec<(String, PathBuf)> = known.iter().flatten().cloned().collect();
        if asked.is_empty() {
            return vec![false; wanted.len()];
        }
        let mut got = Client::load_all(&asked, most).into_iter().zip(&asked).map(|(ok, (_, to))| settle(ok, to));
        known.iter().map(|k| k.is_some() && got.next().unwrap_or(false)).collect()
    }

    pub fn download(&self, url: &str, to: &Path, most: u64, cancel: &AtomicBool, done: &AtomicU64) -> Result<(), String> {
        let address = self.file_address(url).ok_or("That file's address looks wrong.")?;
        let part = part(to);
        let _ = std::fs::remove_file(&part);
        let got = load(&address, to, most, 1800, Some(cancel), |n| done.store(n, Ordering::Relaxed));
        let why = got.as_ref().err().cloned();
        if settle(got.is_ok(), to) {
            return Ok(());
        }
        Err(why.filter(|w| w == STOPPED).unwrap_or_else(|| "It couldn't be loaded. Check your internet and try again.".into()))
    }

    fn put(&self, id: &str, at: u64, piece: Vec<u8>, cancel: &AtomicBool) -> Result<Json, Trouble> {
        let size = piece.len() as u64;
        let ask = self.at("PUT", &format!("/v1/upload/{id}?at={at}"), 900);
        self.hear(ask.body("application/octet-stream", Cursor::new(piece), size), Some(cancel))
    }

    pub fn upload(&self, what: &str, path: &Path, cancel: &AtomicBool, done: &AtomicU64) -> Result<String, Trouble> {
        let gone = |e: std::io::Error| Trouble::from(format!("The file couldn't be read: {e}"));
        let mut file = std::fs::File::open(path).map_err(gone)?;
        let size = file.metadata().map_err(gone)?.len();
        let up = self.act("/v1/upload", serde_json::json!({ "use": what, "size": size }))?;
        let id = up["id"]
            .as_str()
            .filter(|i| crate::account::valid_key(i))
            .ok_or_else(|| Trouble::from("The upload didn't start.".to_string()))?;
        let room = up["piece"].as_u64().unwrap_or(PIECE).clamp(1, PIECE);
        let (mut at, mut tries) = (0, 0);
        loop {
            file.seek(SeekFrom::Start(at)).map_err(gone)?;
            let mut piece = Vec::new();
            (&mut file).take(room).read_to_end(&mut piece).map_err(gone)?;
            let answer = self.put(id, at, piece, cancel).or_else(|e| {
                if cancel.load(Ordering::Relaxed) || tries >= TRIES || !matches!(e.code.as_str(), "offline" | "server" | "busy" | "slow") {
                    return Err(e);
                }
                pause(Duration::from_secs(2 << tries.min(4)), cancel);
                self.put(id, at, vec![], cancel).or(Ok(serde_json::json!({ "have": at })))
            })?;
            let have = answer["have"].as_u64().unwrap_or(0);
            done.store(have, Ordering::Relaxed);
            if let Some(file) = answer["file"].as_str() {
                return Ok(file.to_string());
            }
            tries = if have > at { 0 } else { tries + 1 };
            if have >= size || tries > TRIES {
                return Err("The upload didn't finish. Try again.".to_string().into());
            }
            at = have;
        }
    }

    pub fn save(&self, path: &str, to: &Path) -> Result<(), Trouble> {
        let part = part(to);
        let asked = self.at("GET", path, 900).save(WHO, &part, u64::MAX, None, |_| {});
        let saved = asked.map_err(Trouble::from).and_then(|(code, said)| {
            if code == 200 {
                return std::fs::rename(&part, to).map_err(|e| format!("The file couldn't be written: {e}").into());
            }
            Err(crate::account::refusal(code, &serde_json::from_str(&said).unwrap_or_default()))
        });
        if saved.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        saved
    }
}

static GREW: AtomicBool = AtomicBool::new(true);

pub fn grew() -> bool {
    GREW.swap(false, Ordering::Relaxed)
}

fn settle(ok: bool, to: &Path) -> bool {
    let part = part(to);
    let ok = ok && std::fs::rename(&part, to).is_ok();
    if ok {
        GREW.store(true, Ordering::Relaxed);
    } else {
        let _ = std::fs::remove_file(part);
    }
    ok
}

fn pause(time: Duration, cancel: &AtomicBool) {
    let until = std::time::Instant::now() + time;
    while std::time::Instant::now() < until && !cancel.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn trim(dir: &Path, most: u64, used: &[PathBuf]) -> u64 {
    let Ok(files) = std::fs::read_dir(dir) else { return 0 };
    let mut all: Vec<_> = files
        .flatten()
        .filter_map(|f| f.metadata().ok().filter(std::fs::Metadata::is_file).map(|m| (m.modified().ok(), m.len(), f.path())))
        .collect();
    all.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut kept = 0;
    for (_, size, path) in all {
        if kept + size > most && !used.contains(&path) && std::fs::remove_file(&path).is_ok() {
            continue;
        }
        kept += size;
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::tests::{pretend, reply};

    #[test]
    fn only_real_file_links_are_followed() {
        let (id, sign) = ("ab".repeat(16), "0f".repeat(16));
        let good = format!("https://other.example/f/{id}.png?u=1800000000&s={sign}");
        assert_eq!(name_of(&good), Some(format!("{id}.png").as_str()));
        let c = Client::new("https://mine.example");
        assert_eq!(
            c.file_address(&good).unwrap(),
            format!("https://mine.example/f/{id}.png?u=1800000000&s={sign}"),
            "it always goes to your server"
        );
        for bad in [
            format!("https://x.y/f/{id}.exe?u=1&s={sign}"),
            format!("https://x.y/f/../{id}.png?u=1&s={sign}"),
            format!("https://x.y/f/{id}.png?u=1&s={sign}\"\noutput = \"x"),
            format!("https://x.y/f/{id}.png"),
            "https://x.y/v1/me?u=1&s=2".into(),
        ] {
            assert!(c.file_address(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn pictures_load_together_without_the_sign_in() {
        let link = |i: u32| format!("/f/{i:032x}.png?u=1800000000&s={}", "0f".repeat(16));
        let gone = link(3);
        let (at, asked) = pretend(move |head, s| {
            let path = head.split(' ').nth(1).unwrap();
            std::thread::sleep(Duration::from_millis(30));
            reply(s, if path == gone { "404 Not Found" } else { "200 OK" }, path);
        });
        let client = Client::signed_in(&at);
        let dir = std::env::temp_dir().join(format!("mimiclip-together-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut wanted: Vec<_> = (0..20).map(|i| (format!("https://other.example{}", link(i)), dir.join(format!("{i}.png")))).collect();
        wanted[7].0 = format!("{}/v1/me", client.server);
        let there: Vec<bool> = (0..20).map(|i| i != 3 && i != 7).collect();
        assert_eq!(client.fetch(&wanted, 1000), there);
        for ((url, to), there) in wanted.iter().zip(there) {
            assert_eq!(std::fs::read_to_string(to).is_ok_and(|text| url.ends_with(&text)), there);
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 18, "no halves are left behind");
        let asked: Vec<_> = asked.try_iter().collect();
        assert!(asked.len() == 19 && !asked.iter().any(|(_, head)| head.contains("secret") || head.contains("/v1/me")));
        let lines: std::collections::HashSet<u16> = asked.iter().map(|a| a.0).collect();
        assert!((2..=AT_ONCE).contains(&lines.len()), "{} connections", lines.len());
        assert_eq!(client.fetch(&wanted[..1], 10), [false], "too big");

        let (stop, done, to) = (AtomicBool::new(false), AtomicU64::new(0), dir.join("clip.png"));
        client.download(&wanted[0].0, &to, 1000, &stop, &done).unwrap();
        assert_eq!(done.load(Ordering::Relaxed), std::fs::metadata(&to).unwrap().len());
        assert!(client.download(&wanted[3].0, &to, 1000, &stop, &done).unwrap_err().starts_with("It couldn't be loaded."));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_saved_file_is_whole_or_says_why() {
        let (at, asked) = pretend(|head, s| match head.contains("/export ") {
            true => reply(s, "200 OK", "everything"),
            false => reply(s, "403 Forbidden", r#"{"error":"password","message":"Sign in again first."}"#),
        });
        let client = Client::signed_in(&at);
        let to = std::env::temp_dir().join(format!("mimiclip-export-{}", std::process::id()));
        assert_eq!(client.save("/v1/no", &to).unwrap_err().message, "Sign in again first.");
        assert!(!to.exists() && !part(&to).exists());
        client.save("/v1/export", &to).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "everything");
        assert!(asked.try_iter().all(|(_, head)| head.contains("Bearer secret")));
        std::fs::remove_file(to).unwrap();
    }

    #[test]
    fn an_upload_that_gets_nowhere_ends() {
        use std::io::Write;
        let there = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = Client::new(&format!("http://{}", there.local_addr().unwrap()));
        let path = std::env::temp_dir().join(format!("mimiclip-stuck-{}", std::process::id()));
        std::fs::write(&path, "hello").unwrap();
        let asked = std::sync::Arc::new(AtomicU64::new(0));
        let count = asked.clone();
        std::thread::spawn(move || {
            for mut caller in there.incoming().flatten() {
                let (mut got, mut some) = (vec![], [0; 1024]);
                while !got.ends_with(b"hello") && !got.ends_with(b"}") {
                    match caller.read(&mut some) {
                        Ok(n) if n > 0 => got.extend_from_slice(&some[..n]),
                        _ => break,
                    }
                }
                let begins = got.starts_with(b"POST");
                count.fetch_add(u64::from(!begins), Ordering::Relaxed);
                let answer = if begins { format!("{{\"id\":\"{}\"}}", "ab".repeat(16)) } else { "{\"have\":0}".into() };
                let _ = write!(caller, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
            }
        });
        let why = client.upload("post", &path, &AtomicBool::new(false), &AtomicU64::new(0)).unwrap_err();
        assert!(why.message.contains("didn't finish"), "{}", why.message);
        assert_eq!(asked.load(Ordering::Relaxed), u64::from(TRIES) + 1);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn the_oldest_pictures_make_room() {
        let dir = std::env::temp_dir().join(format!("mimiclip-trim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = std::time::SystemTime::now();
        for (i, age) in [("new", 1), ("old", 500), ("mid", 50)] {
            let f = std::fs::File::create(dir.join(i)).unwrap();
            f.set_len(1000).unwrap();
            f.set_modified(now - Duration::from_secs(age)).unwrap();
        }
        assert_eq!(trim(&dir, 5000, &[]), 3000);
        assert_eq!(trim(&dir, 2500, &[]), 2000);
        assert!(dir.join("new").exists() && dir.join("mid").exists() && !dir.join("old").exists());
        assert_eq!(trim(&dir, 0, &[dir.join("mid")]), 1000, "a clip that's being used stays");
        assert_eq!(trim(&dir, 0, &[]), 0);
        std::fs::remove_dir(dir).unwrap();
    }
}
