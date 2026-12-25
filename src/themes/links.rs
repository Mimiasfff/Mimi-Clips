use super::sheet::{self, LARGEST};
use super::shelf::{self, Found};
use crate::{config, net};
use eframe::egui::Context;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, SystemTime};

const OLD: Duration = Duration::from_secs(12 * 60 * 60);
const LONGEST: usize = 500;

type Got = Result<Arc<Found>, String>;

pub fn dir() -> PathBuf {
    config::cache_dir().join("themes")
}

fn file(url: &str) -> PathBuf {
    let hash = Sha256::digest(url.as_bytes());
    dir().join(format!("{}.css", hash[..12].iter().map(|b| format!("{b:02x}")).collect::<String>()))
}

pub fn tidy(typed: &str) -> Result<String, String> {
    let typed = typed.trim();
    let rest = typed.strip_prefix("https://").ok_or(if typed.starts_with("http://") {
        "Only links that start with https:// are safe enough."
    } else {
        "Paste a link that starts with https://"
    })?;
    if typed.len() > LONGEST || typed.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\')) {
        return Err("This link can't be used.".into());
    }
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if host.is_empty() || !host.contains('.') || host.contains('@') {
        return Err("This link can't be used.".into());
    }
    let parts: Vec<&str> = path.split('/').collect();
    Ok(match (host, &parts[..]) {
        ("github.com" | "www.github.com", [user, repo, "blob", rest @ ..]) if rest.len() > 1 => {
            format!("https://raw.githubusercontent.com/{user}/{repo}/{}", rest.join("/"))
        }
        _ => typed.into(),
    })
}

pub fn host(url: &str) -> &str {
    url.strip_prefix("https://").unwrap_or(url).split('/').next().unwrap_or_default()
}

fn check(code: u16, body: &str) -> Result<(), String> {
    let start = body.trim_start_matches('\u{feff}').trim_start();
    match code {
        200 => {}
        404 | 410 => return Err("There's nothing at this link any more.".into()),
        code => return Err(format!("The website answered with error {code}.")),
    }
    if body.len() > LARGEST {
        return Err("This theme is too big.".into());
    }
    if start.starts_with('<') {
        return Err("This link opens a web page. It has to lead to the .css file itself.".into());
    }
    let sheet = sheet::read(body);
    if sheet.rules.is_empty() && sheet.about.name.is_empty() {
        return Err("There's no theme at this link.".into());
    }
    Ok(())
}

fn fetch(url: &str) -> Got {
    let (code, body) = net::Ask::get(url, 40).follow(5).text("the website", None)?;
    check(code, &body)?;
    let to = file(url);
    shelf::write(&to, &body)?;
    let _ = std::fs::File::options().write(true).open(&to).and_then(|f| f.set_modified(SystemTime::now()));
    kept(url).ok_or_else(|| "The theme couldn't be saved.".into())
}

fn kept(url: &str) -> Option<Arc<Found>> {
    shelf::load(url.into(), &file(url), None)
}

#[derive(Default)]
pub struct Links {
    have: HashMap<String, Option<Arc<Found>>>,
    jobs: Vec<(String, Receiver<Got>)>,
    trouble: HashMap<String, String>,
}

impl Links {
    pub fn get(&mut self, url: &str) -> Option<Arc<Found>> {
        self.have.entry(url.into()).or_insert_with(|| kept(url)).clone()
    }

    pub fn known(&self, url: &str) -> Option<&Arc<Found>> {
        self.have.get(url)?.as_ref()
    }

    pub fn trouble(&self, url: &str) -> Option<&str> {
        self.trouble.get(url).map(String::as_str)
    }

    pub fn loading(&self, url: &str) -> bool {
        self.jobs.iter().any(|(u, _)| u == url)
    }

    pub fn load(&mut self, ctx: &Context, url: &str) {
        if self.loading(url) {
            return;
        }
        self.trouble.remove(url);
        let ((tx, rx), ctx, from) = (channel(), ctx.clone(), url.to_string());
        let work = move || {
            let _ = tx.send(fetch(&from));
            ctx.request_repaint();
        };
        if std::thread::Builder::new().name("theme-link".into()).spawn(work).is_ok() {
            self.jobs.push((url.into(), rx));
        }
    }

    pub fn refresh<'a>(&mut self, ctx: &Context, urls: impl Iterator<Item = &'a str>) {
        for url in urls {
            let age = std::fs::metadata(file(url)).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
            if age.is_none_or(|a| a > OLD) {
                self.load(ctx, url);
            }
        }
    }

    pub fn news(&mut self) -> Vec<(String, bool)> {
        let mut news = Vec::new();
        let (have, trouble) = (&mut self.have, &mut self.trouble);
        self.jobs.retain(|(url, rx)| {
            let got = match rx.try_recv() {
                Ok(got) => got,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => Err("Something went wrong. Try again.".into()),
            };
            match got {
                Ok(found) => {
                    let new = have.get(url).and_then(Option::as_ref).is_none_or(|old| old.text != found.text);
                    have.insert(url.clone(), Some(found));
                    news.push((url.clone(), new));
                }
                Err(why) => {
                    trouble.insert(url.clone(), why);
                    news.push((url.clone(), false));
                }
            }
            false
        });
        news
    }

    pub fn forget(&mut self, url: &str) {
        self.have.remove(url);
        self.trouble.remove(url);
        self.jobs.retain(|(u, _)| u != url);
        let _ = std::fs::remove_file(file(url));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_links_are_taken_and_github_pages_become_files() {
        assert_eq!(tidy(" https://a.example/x.css ").unwrap(), "https://a.example/x.css");
        assert_eq!(
            tidy("https://github.com/me/themes/blob/main/dark/neon.css").unwrap(),
            "https://raw.githubusercontent.com/me/themes/main/dark/neon.css"
        );
        assert_eq!(tidy("https://github.com/me/themes").unwrap(), "https://github.com/me/themes");
        for bad in [
            "",
            "neon.css",
            "http://a.example/x.css",
            "file:///c:/x.css",
            "https://",
            "https://x",
            "https://me:pw@a.example/x.css",
            "https://a.example/a b.css",
            "https://a.example/\"\nurl=x",
        ] {
            assert!(tidy(bad).is_err(), "{bad}");
        }
        assert_eq!(host("https://a.example/x/y.css"), "a.example");
        assert_ne!(file("https://a.example/1"), file("https://a.example/2"));
    }

    #[test]
    fn web_pages_and_empty_answers_arent_themes() {
        assert!(check(200, ":root { --accent: red }").is_ok() && check(200, "/** @name A */").is_ok());
        assert!(check(200, "\u{feff} <!DOCTYPE html><style>a{b:c}</style>").unwrap_err().contains("web page"));
        assert!(check(200, "").is_err() && check(200, "hello").is_err());
        assert!(check(404, "").unwrap_err().contains("nothing") && check(500, "a{b:c}").unwrap_err().contains("500"));
        assert!(check(200, &"x".repeat(LARGEST + 1)).unwrap_err().contains("big"));
    }
}
