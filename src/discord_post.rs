//! Post to Discord: sends a clip to a channel through a webhook that the user
//! made in Discord (Server Settings › Integrations › Webhooks). Only links to
//! Discord are accepted, and the secret part of a link never goes in the logs.
//!
//! curl does the sending. Its options go in through stdin, so the link stays
//! out of the process list and every language's text arrives intact.
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    pub id: String,
    token: String,
}

impl Hook {
    /// Reads the link Discord's Copy Webhook URL button gives, from
    /// discord.com, discordapp.com, canary. or ptb., with or without an API
    /// version. Anything else is refused, so clips only ever go to Discord.
    pub fn parse(link: &str) -> Option<Hook> {
        let rest = link.trim().strip_prefix("https://")?;
        let (host, path) = rest.split_once('/')?;
        let host = host.to_ascii_lowercase();
        let host = host.strip_prefix("canary.").or_else(|| host.strip_prefix("ptb.")).unwrap_or(&host);
        if host != "discord.com" && host != "discordapp.com" {
            return None;
        }
        let path = path.split(['?', '#']).next()?.trim_end_matches('/');
        let mut parts = path.split('/');
        if parts.next()? != "api" {
            return None;
        }
        let mut next = parts.next()?;
        if next.len() > 1 && next.starts_with('v') && next[1..].bytes().all(|b| b.is_ascii_digit()) {
            next = parts.next()?;
        }
        let (id, token) = (parts.next()?, parts.next()?);
        if next != "webhooks" || parts.next().is_some() {
            return None;
        }
        let id_ok = (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
        let token_ok = (20..=100).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        (id_ok && token_ok).then(|| Hook { id: id.to_string(), token: token.to_string() })
    }

    pub fn url(&self) -> String {
        format!("https://discord.com/api/webhooks/{}/{}", self.id, self.token)
    }

    /// Safe to show: the secret part is hidden.
    pub fn masked(&self) -> String {
        format!("discord.com/api/webhooks/{}/••••", self.id)
    }

    fn hide(&self, text: &str) -> String {
        text.replace(&self.token, "••••")
    }
}

/// What a message can say about the clip.
pub struct Vars<'a> {
    pub game: &'a str,
    pub title: &'a str,
    pub date: &'a str,
    pub seconds: f64,
}

pub const PLACEHOLDERS: &str = "{game}, {title}, {date}, {duration}";

/// Fills in `{game}`, `{title}`, `{date}` and `{duration}`, once each, so a
/// title with braces in it stays as it is. Discord takes 2000 characters.
pub fn fill(template: &str, v: &Vars) -> String {
    let duration = if v.seconds > 0.0 {
        let s = v.seconds.round() as u64;
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        String::new()
    };
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let found = [("{game}", v.game), ("{title}", v.title), ("{date}", v.date), ("{duration}", duration.as_str())]
            .into_iter()
            .find(|(tag, _)| after.starts_with(tag));
        match found {
            Some((tag, value)) => {
                out.push_str(value);
                rest = &after[tag.len()..];
            }
            None => {
                out.push('{');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out.trim().chars().take(2000).collect()
}

/// The message as Discord wants it. Mentions are off, so a clip called
/// "@everyone" doesn't ping a whole server.
pub fn payload(content: &str, username: &str, file_name: Option<&str>) -> String {
    let mut p = serde_json::json!({ "allowed_mentions": { "parse": [] } });
    if !content.trim().is_empty() {
        p["content"] = content.into();
    }
    let username: String = username.trim().chars().take(80).collect();
    if !username.is_empty() {
        p["username"] = username.into();
    }
    if let Some(name) = file_name {
        p["attachments"] = serde_json::json!([{ "id": 0, "filename": name }]);
    }
    p.to_string()
}

/// A plain name for the upload, which Discord shows under the video.
pub fn file_name(title: &str, ext: &str) -> String {
    let mut stem = String::new();
    for c in title.chars() {
        let c = if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' };
        if !(c == '_' && stem.ends_with('_')) {
            stem.push(c);
        }
    }
    let stem = stem.trim_matches(['_', '.']);
    let ext: String = ext.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    format!("{}.{}", if stem.is_empty() { "clip" } else { stem }, if ext.is_empty() { "mp4" } else { &ext })
}

/// curl config syntax: a value in quotes, with `\` escapes.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// What goes into curl's stdin: the link, the message and the file.
fn config(url: &str, payload: Option<&str>, file: Option<(&Path, &str)>) -> String {
    let mut c = format!("url = {}\n", quote(url));
    if let Some(p) = payload {
        c += &format!("form-string = {}\n", quote(&format!("payload_json={p}")));
    }
    if let Some((path, name)) = file {
        // curl's own quoting for the form: only \\ and \" are escapes there.
        let q = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let part = format!("files[0]=@\"{}\";filename=\"{}\"", q(&path.to_string_lossy()), q(name));
        c += &format!("form = {}\n", quote(&part));
    }
    c
}

fn curl(https_only: bool, max_secs: u32) -> Command {
    let proto = if https_only { "=https" } else { "=http,https" };
    let (max, agent) = (max_secs.to_string(), format!("MimiClip/{}", env!("CARGO_PKG_VERSION")));
    let mut c = crate::process::command("curl");
    c.args(["-q", "-sS", "--proto", proto, "--proto-redir", proto, "--connect-timeout", "20", "--speed-limit", "1", "--speed-time", "60"])
        .args(["--max-time", max.as_str(), "-A", agent.as_str(), "-w", "\n%{http_code}", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c
}

/// Runs curl, stopping it if `cancel` is set. The answer's status and body.
fn run(mut cmd: Command, config: &str, cancel: &AtomicBool) -> Result<(u16, String), String> {
    let mut child = cmd.spawn().map_err(|_| "curl isn't installed".to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.as_bytes());
    }
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        pipe.map(|mut p| {
            std::thread::spawn(move || {
                let mut s = String::new();
                let _ = p.read_to_string(&mut s);
                s
            })
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Stopped".into());
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    }
    let out = out.and_then(|h| h.join().ok()).unwrap_or_default();
    let err = err.and_then(|h| h.join().ok()).unwrap_or_default();
    let (body, code) = out.rsplit_once('\n').unwrap_or(("", out.as_str()));
    match code.trim().parse::<u16>() {
        Ok(code) if code > 0 => Ok((code, body.to_string())),
        _ if err.trim().is_empty() => Err("Couldn't reach Discord".into()),
        _ => Err(format!("Couldn't reach Discord ({})", err.trim().trim_start_matches("curl: "))),
    }
}

/// What Discord said, in words.
pub fn explain(code: u16, body: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    // A form error says what was wrong deep inside: the first one will do.
    fn first(v: &serde_json::Value) -> Option<String> {
        if let Some(m) = v.get("_errors").and_then(|e| e.get(0)).and_then(|e| e.get("message")).and_then(|m| m.as_str()) {
            return Some(m.to_string());
        }
        v.as_object()?.values().find_map(first)
    }
    let said = v.get("errors").and_then(first).or_else(|| v["message"].as_str().map(str::to_string)).unwrap_or_default();
    match (code, v["code"].as_u64()) {
        (413, _) | (_, Some(40005)) => "Too big for that channel. Pick a smaller size for it in Settings › Sharing.".into(),
        (404, _) | (_, Some(10015)) => "That webhook was deleted in Discord. Add the channel again in Settings › Sharing.".into(),
        (401, _) | (_, Some(50027)) => "Discord didn't accept that webhook link. Add the channel again in Settings › Sharing.".into(),
        (429, _) => {
            let wait = v["retry_after"].as_f64().unwrap_or(5.0).ceil().max(1.0);
            format!("Discord asked to slow down. Try again in {wait:.0} s.")
        }
        _ if !said.is_empty() => format!("Discord said: {said} ({code})"),
        _ => format!("Discord answered {code}"),
    }
}

#[derive(Clone, Debug, Default)]
pub struct Posted {
    pub message_id: String,
    pub channel_id: String,
}

fn send(url: &str, https_only: bool, payload: &str, file: Option<(&Path, &str)>, cancel: &AtomicBool) -> Result<Posted, String> {
    let (code, body) = run(curl(https_only, 1800), &config(url, Some(payload), file), cancel)?;
    if !(200..300).contains(&code) {
        return Err(explain(code, &body));
    }
    let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    Ok(Posted { message_id: text("id"), channel_id: text("channel_id") })
}

/// Posts a message, with a file if there is one. Blocks until it's sent.
pub fn post(hook: &Hook, payload: &str, file: Option<(&Path, &str)>, cancel: &AtomicBool) -> Result<Posted, String> {
    send(&format!("{}?wait=true", hook.url()), true, payload, file, cancel).map_err(|e| hook.hide(&e))
}

/// The webhook's name in Discord, and where it posts.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub name: String,
    pub guild_id: String,
    pub channel_id: String,
}

/// Asks Discord about a webhook without posting anything.
pub fn check(hook: &Hook) -> Result<Info, String> {
    let never = AtomicBool::new(false);
    let (code, body) = run(curl(true, 20), &config(&hook.url(), None, None), &never).map_err(|e| hook.hide(&e))?;
    if code != 200 {
        return Err(explain(code, &body));
    }
    let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    Ok(Info { name: text("name"), guild_id: text("guild_id"), channel_id: text("channel_id") })
}

/// Where a posted message is, to open it in Discord.
pub fn message_link(guild: &str, channel: &str, message: &str) -> Option<String> {
    let ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (ok(guild) && ok(channel) && ok(message)).then(|| format!("https://discord.com/channels/{guild}/{channel}/{message}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    const TOKEN: &str = "AbCdEf-123_456ghIJKlmnOPQRstuVWxyz0123456789abcdefGHIJKLmnopQRSTuvwx";

    #[test]
    fn only_discord_webhook_links() {
        let good = format!("https://discord.com/api/webhooks/1234567890/{TOKEN}");
        let hook = Hook::parse(&good).unwrap();
        assert_eq!(hook.url(), good);
        assert_eq!(hook.masked(), "discord.com/api/webhooks/1234567890/••••");
        for ok in [
            format!("  https://discordapp.com/api/webhooks/1234567890/{TOKEN}/  "),
            format!("https://canary.discord.com/api/v10/webhooks/1234567890/{TOKEN}?wait=true"),
            format!("https://PTB.discord.com/api/webhooks/1234567890/{TOKEN}"),
        ] {
            assert_eq!(Hook::parse(&ok).as_ref(), Some(&hook), "{ok}");
        }
        for bad in [
            format!("http://discord.com/api/webhooks/1234567890/{TOKEN}"),
            format!("https://discord.com.evil.example/api/webhooks/1234567890/{TOKEN}"),
            format!("https://evil.example/discord.com/api/webhooks/1234567890/{TOKEN}"),
            format!("https://discord.com/api/webhooks/1234567890/{TOKEN}/slack"),
            format!("https://discord.com/api/webhooks/12a4/{TOKEN}"),
            "https://discord.com/api/webhooks/1234567890/short".to_string(),
            format!("https://discord.com/api/webhooks/1234567890/{}", "a\"b".repeat(10)),
            "https://discord.com/channels/1/2".to_string(),
        ] {
            assert_eq!(Hook::parse(&bad), None, "{bad}");
        }
        assert_eq!(hook.hide(&format!("failed for {}", hook.url())), "failed for https://discord.com/api/webhooks/1234567890/••••");
    }

    #[test]
    fn messages_fill_in_and_never_ping() {
        let v = Vars { game: "VALORANT", title: "ace {date}", date: "Dec 21, 22:59", seconds: 75.4 };
        assert_eq!(fill("**{game}** · {title} ({duration}) {nope} {", &v), "**VALORANT** · ace {date} (1:15) {nope} {");
        assert_eq!(fill(&"x".repeat(3000), &v).len(), 2000);
        let p: serde_json::Value = serde_json::from_str(&payload("@everyone look ✨", " ", Some("a.mp4"))).unwrap();
        assert_eq!(p["content"], "@everyone look ✨");
        assert_eq!(p["allowed_mentions"]["parse"], serde_json::json!([]));
        assert_eq!(p["attachments"][0]["filename"], "a.mp4");
        assert!(p.get("username").is_none());
        assert_eq!(file_name("Pokémon ace: 1v5!", "MP4"), "Pok_mon_ace_1v5.mp4");
        assert_eq!(file_name("???", ""), "clip.mp4");
    }

    #[test]
    fn errors_read_naturally() {
        assert!(explain(413, "<html>").starts_with("Too big"));
        assert!(explain(404, r#"{"message": "Unknown Webhook", "code": 10015}"#).contains("deleted"));
        assert_eq!(explain(429, r#"{"retry_after": 2.2}"#), "Discord asked to slow down. Try again in 3 s.");
        let form = r#"{"code": 50035, "errors": {"username": {"_errors": [{"code": "X", "message": "Username cannot contain \"discord\""}]}}, "message": "Invalid Form Body"}"#;
        assert_eq!(explain(400, form), "Discord said: Username cannot contain \"discord\" (400)");
        assert_eq!(explain(500, ""), "Discord answered 500");
        assert_eq!(message_link("1", "2", "3").as_deref(), Some("https://discord.com/channels/1/2/3"));
        assert_eq!(message_link("", "2", "3"), None);
    }

    #[test]
    fn config_keeps_odd_paths_whole() {
        let c = config("https://x", Some("{\"content\":\"a \\\"b\\\"\\n\"}"), Some((Path::new("C:\\a b\\c;d.mp4"), "c.mp4")));
        assert!(c.contains("form-string = \"payload_json={\\\"content\\\":\\\"a \\\\\\\"b\\\\\\\"\\\\n\\\"}\""), "{c}");
        assert!(c.contains("form = \"files[0]=@\\\"C:\\\\\\\\a b\\\\\\\\c;d.mp4\\\";filename=\\\"c.mp4\\\"\""), "{c}");
        assert_eq!(c.lines().count(), 3);
    }

    /// A stand-in for Discord on this computer, which takes one request.
    fn fake_discord(reply: &'static str) -> (u16, std::thread::JoinHandle<(String, Vec<u8>)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let (mut buf, mut tmp) = (Vec::new(), [0u8; 65536]);
            let end = loop {
                let n = s.read(&mut tmp).unwrap();
                buf.extend_from_slice(&tmp[..n]);
                if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break p + 4;
                }
            };
            let head = String::from_utf8_lossy(&buf[..end]).into_owned();
            let lower = head.to_ascii_lowercase();
            if lower.contains("expect: 100-continue") {
                s.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap();
            }
            let len: usize = lower.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
            while buf.len() < end + len {
                let n = s.read(&mut tmp).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let (status, body) = reply.split_once('\n').unwrap();
            write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            (head, buf[end..].to_vec())
        });
        (port, server)
    }

    #[test]
    fn posts_a_clip_with_its_message() {
        let dir = std::env::temp_dir().join(format!("mimiclip-post-é✨-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Pokémon ace; 1v5.mp4");
        std::fs::write(&file, b"pretend this is a video").unwrap();
        let (port, server) = fake_discord("200 OK\n{\"id\": \"11\", \"channel_id\": \"22\"}");
        let never = AtomicBool::new(false);
        let url = format!("http://127.0.0.1:{port}/api/webhooks/1/{TOKEN}?wait=true");
        let p = payload("Ace ✨ @everyone", "", Some("Pok_mon_ace_1v5.mp4"));
        let posted = send(&url, false, &p, Some((&file, "Pok_mon_ace_1v5.mp4")), &never).unwrap();
        assert_eq!((posted.message_id.as_str(), posted.channel_id.as_str()), ("11", "22"));
        let (head, body) = server.join().unwrap();
        let body = String::from_utf8_lossy(&body);
        assert!(head.starts_with(&format!("POST /api/webhooks/1/{TOKEN}?wait=true HTTP/1.1")), "{head}");
        assert!(body.contains("name=\"payload_json\"") && body.contains("Ace ✨ @everyone") && body.contains("\"parse\":[]"), "{body}");
        assert!(body.contains("name=\"files[0]\"; filename=\"Pok_mon_ace_1v5.mp4\"") && body.contains("pretend this is a video"), "{body}");

        let (port, server) = fake_discord("413 Payload Too Large\n{\"message\": \"Request entity too large\", \"code\": 40005}");
        let url = format!("http://127.0.0.1:{port}/api/webhooks/1/{TOKEN}?wait=true");
        let err = send(&url, false, &p, Some((&file, "a.mp4")), &never).unwrap_err();
        assert!(err.starts_with("Too big"), "{err}");
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_links_are_refused() {
        // Real posts only go over https, even if a link were to say otherwise.
        let never = AtomicBool::new(false);
        let err = send(&format!("http://127.0.0.1:9/api/webhooks/1/{TOKEN}"), true, "{}", None, &never).unwrap_err();
        assert!(err.starts_with("Couldn't reach Discord"), "{err}");
    }
}
