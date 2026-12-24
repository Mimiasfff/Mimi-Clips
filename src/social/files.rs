use crate::account::{Client, Json, Trouble};
use crate::curl::{self, quote};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

const PIECE: u64 = 4 << 20;
const TRIES: u32 = 6;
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

fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn part(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    path.with_file_name(name)
}

impl Client {
    fn file_address(&self, url: &str) -> Option<String> {
        name_of(url)?;
        Some(format!("{}/f/{}", self.server, url.split_once("/f/")?.1))
    }

    fn downloads(&self, most: u64, most_secs: u32, wanted: &[(String, PathBuf)]) -> String {
        let mut c = format!("globoff\nfail\nlocation\nmax-redirs = 3\nmax-filesize = {most}\nmax-time = {most_secs}\n");
        if wanted.len() > 1 {
            c += "parallel\nparallel-max = 6\nwrite-out = \"%{urlnum} %{exitcode}\\n\"\n";
        }
        for (address, to) in wanted {
            c += &format!("url = {}\noutput = {}\n", quote(address), quote(&slashes(&part(to))));
        }
        c
    }

    fn load(&self, wanted: &[(String, PathBuf)], most: u64, most_secs: u32, cancel: &AtomicBool, tick: impl FnMut()) -> Option<curl::Said> {
        let proto = if self.secure() { "=https" } else { "=http,https" };
        let mut cmd = crate::process::command("curl");
        cmd.args([
            "-q",
            "-s",
            "--proto",
            proto,
            "--proto-redir",
            proto,
            "--connect-timeout",
            "20",
            "--speed-limit",
            "1",
            "--speed-time",
            "30",
        ])
        .args(["-A", concat!("MimiClip/", env!("CARGO_PKG_VERSION")), "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        curl::finish(cmd.spawn().ok()?, &self.downloads(most, most_secs, wanted), cancel, tick)
    }

    fn load_each(&self, wanted: &[(String, PathBuf)], most: u64) -> Vec<bool> {
        let load = |w| self.load(std::slice::from_ref(w), most, 120, &AtomicBool::new(false), || {}).is_some_and(|s| s.code == Some(0));
        let mut good = vec![];
        for some in wanted.chunks(6) {
            std::thread::scope(|s| {
                let going: Vec<_> = some.iter().map(|w| s.spawn(move || load(w))).collect();
                good.extend(going.into_iter().map(|g| g.join().unwrap_or(false)));
            });
        }
        good
    }

    fn load_all(&self, wanted: &[(String, PathBuf)], most: u64) -> Vec<bool> {
        static EACH: AtomicBool = AtomicBool::new(false);
        if wanted.len() > 1 && !EACH.load(Ordering::Relaxed) {
            let said = self.load(wanted, most, 120, &AtomicBool::new(false), || {}).map(|s| s.out).unwrap_or_default();
            let ends: Vec<(usize, u32)> =
                said.lines().filter_map(|l| l.split_once(' ').and_then(|(n, code)| Some((n.parse().ok()?, code.parse().ok()?)))).collect();
            if !ends.is_empty() && ends.iter().all(|e| e.1 != 43) {
                return (0..wanted.len()).map(|n| ends.contains(&(n, 0))).collect();
            }
            EACH.store(true, Ordering::Relaxed);
        }
        self.load_each(wanted, most)
    }

    pub fn fetch(&self, wanted: &[(String, PathBuf)], most: u64) -> Vec<bool> {
        let known: Vec<_> = wanted.iter().map(|(url, to)| self.file_address(url).map(|a| (a, to.clone()))).collect();
        let asked: Vec<(String, PathBuf)> = known.iter().flatten().cloned().collect();
        if asked.is_empty() {
            return vec![false; wanted.len()];
        }
        let mut got = self.load_all(&asked, most).into_iter().zip(&asked).map(|(ok, (_, to))| settle(ok, to));
        known.iter().map(|k| k.is_some() && got.next().unwrap_or(false)).collect()
    }

    pub fn download(&self, url: &str, to: &Path, most: u64, cancel: &AtomicBool, done: &AtomicU64) -> Result<(), String> {
        let address = self.file_address(url).ok_or("That file's address looks wrong.")?;
        let part = part(to);
        let _ = std::fs::remove_file(&part);
        let got = self.load(&[(address, to.to_path_buf())], most, 1800, cancel, || {
            done.store(std::fs::metadata(&part).map_or(0, |m| m.len()), Ordering::Relaxed);
        });
        if settle(got.is_some_and(|s| s.code == Some(0)), to) {
            return Ok(());
        }
        Err(if cancel.load(Ordering::Relaxed) { "Stopped" } else { "It couldn't be loaded. Check your internet and try again." }.into())
    }

    fn put(&self, id: &str, at: u64, piece: Option<&Path>, cancel: &AtomicBool) -> Result<Json, Trouble> {
        let mut c = self.options(&format!("/v1/upload/{id}?at={at}"), false);
        c += "header = \"Content-Type: application/octet-stream\"\nheader = \"Expect:\"\nrequest = \"PUT\"\n";
        c += &match piece {
            Some(p) => format!("upload-file = {}\n", quote(&slashes(p))),
            None => "data = \"\"\n".to_string(),
        };
        self.ask(&c, 900, cancel)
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
        let piece = Piece::new(id).map_err(gone)?;
        let (mut at, mut tries) = (0, 0);
        loop {
            file.seek(SeekFrom::Start(at)).map_err(gone)?;
            let mut out = std::fs::File::create(&piece.0).map_err(gone)?;
            std::io::copy(&mut (&mut file).take(room), &mut out).map_err(gone)?;
            drop(out);
            let answer = self.put(id, at, Some(&piece.0), cancel).or_else(|e| {
                if cancel.load(Ordering::Relaxed) || tries >= TRIES || !matches!(e.code.as_str(), "offline" | "server" | "busy" | "slow") {
                    return Err(e);
                }
                pause(Duration::from_secs(2 << tries.min(4)), cancel);
                self.put(id, at, None, cancel).or(Ok(serde_json::json!({ "have": at })))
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
        let config = self.options(path, false) + &format!("globoff\noutput = {}\n", quote(&slashes(&part)));
        let saved = self.reach(&config, 900, &AtomicBool::new(false)).and_then(|(code, _)| {
            if code == 200 {
                return std::fs::rename(&part, to).map_err(|e| format!("The file couldn't be written: {e}").into());
            }
            let said = std::fs::read(&part).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
            Err(crate::account::refusal(code, &said))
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

struct Piece(PathBuf);

impl Piece {
    fn new(id: &str) -> std::io::Result<Piece> {
        let dir = folder();
        std::fs::create_dir_all(&dir)?;
        Ok(Piece(dir.join(format!("{id}.piece"))))
    }
}

impl Drop for Piece {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn trim(dir: &Path, most: u64) -> u64 {
    let Ok(files) = std::fs::read_dir(dir) else { return 0 };
    let mut all: Vec<_> = files
        .flatten()
        .filter_map(|f| f.metadata().ok().filter(std::fs::Metadata::is_file).map(|m| (m.modified().ok(), m.len(), f.path())))
        .collect();
    all.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut kept = 0;
    for (_, size, path) in all {
        if kept + size > most && std::fs::remove_file(&path).is_ok() {
            continue;
        }
        kept += size;
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_download_list_never_carries_the_sign_in() {
        let one = ("https://mine.example/f/a".to_string(), PathBuf::from("C:\\a \"b\"\\c.png"));
        let c = Client::new("https://mine.example").downloads(5, 6, &[one.clone(), one.clone()]);
        assert!(!Client::new("https://mine.example").downloads(5, 6, &[one]).contains("write-out"));
        assert!(!c.contains("Authorization"));
        assert!(c.ends_with("url = \"https://mine.example/f/a\"\noutput = \"C:/a \\\"b\\\"/c.png.part\"\n"), "{c}");
        assert!(c.contains("max-filesize = 5\n") && c.contains("write-out = \"%{urlnum} %{exitcode}\\n\"\n"));
    }

    #[test]
    fn pictures_load_together_and_one_by_one() {
        use std::io::Write;
        let there = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = Client::new(&format!("http://{}", there.local_addr().unwrap()));
        std::thread::spawn(move || {
            for mut caller in there.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut asked = [0; 1024];
                    let n = caller.read(&mut asked).unwrap_or(0);
                    let asked = String::from_utf8_lossy(&asked[..n]).into_owned();
                    let path = asked.split(' ').nth(1).unwrap_or_default();
                    let status = if path.ends_with("gone") { "404 Not Found" } else { "200 OK" };
                    let _ = write!(caller, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{path}", path.len());
                });
            }
        });
        let dir = std::env::temp_dir().join(format!("mimiclip-together-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wanted: Vec<_> = (0..8)
            .map(|i| if i == 3 { "gone".to_string() } else { format!("p{i}") })
            .map(|n| (format!("{}/f/{n}", client.server), dir.join(n)))
            .collect();
        for got in [Client::load_all, Client::load_each].map(|how| how(&client, &wanted, 1000)) {
            assert_eq!(got, (0..8).map(|i| i != 3).collect::<Vec<_>>());
            for (url, to) in wanted.iter().filter(|w| !w.0.ends_with("gone")) {
                assert!(url.ends_with(&std::fs::read_to_string(part(to)).unwrap()));
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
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
        assert_eq!(trim(&dir, 5000), 3000);
        assert_eq!(trim(&dir, 2500), 2000);
        assert!(dir.join("new").exists() && dir.join("mid").exists() && !dir.join("old").exists());
        assert_eq!(trim(&dir, 0), 0);
        std::fs::remove_dir(dir).unwrap();
    }
}
