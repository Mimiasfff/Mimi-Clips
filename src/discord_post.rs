use crate::net::{Ask, BROKE_OFF};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::atomic::AtomicBool;

const FREE: u64 = 10 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    pub id: String,
    token: String,
}

impl Hook {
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

    pub fn masked(&self) -> String {
        format!("discord.com/api/webhooks/{}/••••", self.id)
    }

    fn hide(&self, text: &str) -> String {
        text.replace(&self.token, "••••")
    }
}

pub struct Vars<'a> {
    pub game: &'a str,
    pub title: &'a str,
    pub date: &'a str,
    pub seconds: f64,
}

pub const PLACEHOLDERS: &str = "{game}, {title}, {date}, {duration}";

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

type Form = (String, Box<dyn Read + Send>, u64);

fn form(payload: &str, file: Option<(&Path, &str)>) -> std::io::Result<Form> {
    let edge = crate::phone::token()?;
    let kind = format!("multipart/form-data; boundary={edge}");
    let mut head = format!("--{edge}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\n\r\n{payload}\r\n");
    let tail = format!("--{edge}--\r\n");
    let Some((path, name)) = file else {
        head += &tail;
        return Ok((kind, Box::new(Cursor::new(head.clone())), head.len() as u64));
    };
    let name: String = name.chars().filter(|c| !c.is_control() && *c != '"').collect();
    let file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    head += &format!("--{edge}\r\nContent-Disposition: form-data; name=\"files[0]\"; filename=\"{name}\"\r\n");
    head += "Content-Type: application/octet-stream\r\n\r\n";
    let tail = format!("\r\n{tail}");
    let all = (head.len() + tail.len()) as u64 + size;
    Ok((kind, Box::new(Cursor::new(head).chain(file.take(size)).chain(Cursor::new(tail))), all))
}

pub fn explain(code: u16, body: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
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

fn send(url: &str, payload: &str, file: Option<(&Path, &str)>, cancel: &AtomicBool) -> Result<Posted, String> {
    let (kind, body, size) = form(payload, file).map_err(|e| format!("The file couldn't be read: {e}"))?;
    let ask = Ask::new("POST", url, 1800).body(&kind, body, size);
    let ask = if file.is_some() { ask.header("Expect", "100-continue") } else { ask };
    let (code, body) = ask.text("Discord", Some(cancel)).map_err(|e| {
        let refused = size > FREE && e.contains(BROKE_OFF);
        if refused {
            "Discord hung up, so the file is probably too big for that channel. Pick a smaller size for it in Settings › Sharing.".into()
        } else {
            e
        }
    })?;
    if !(200..300).contains(&code) {
        return Err(explain(code, &body));
    }
    let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    Ok(Posted { message_id: text("id"), channel_id: text("channel_id") })
}

pub fn post(hook: &Hook, payload: &str, file: Option<(&Path, &str)>, cancel: &AtomicBool) -> Result<Posted, String> {
    send(&format!("{}?wait=true", hook.url()), payload, file, cancel).map_err(|e| hook.hide(&e))
}

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub name: String,
    pub guild_id: String,
    pub channel_id: String,
}

pub fn check(hook: &Hook) -> Result<Info, String> {
    let (code, body) = Ask::get(&hook.url(), 20).text("Discord", None).map_err(|e| hook.hide(&e))?;
    if code != 200 {
        return Err(explain(code, &body));
    }
    let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    Ok(Info { name: text("name"), guild_id: text("guild_id"), channel_id: text("channel_id") })
}

pub fn message_link(guild: &str, channel: &str, message: &str) -> Option<String> {
    let ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (ok(guild) && ok(channel) && ok(message)).then(|| format!("https://discord.com/channels/{guild}/{channel}/{message}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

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
    fn a_form_keeps_odd_text_and_names_whole() {
        let file = std::env::temp_dir().join(format!("mimiclip form; {}.mp4", std::process::id()));
        std::fs::write(&file, "a\r\nvideo").unwrap();
        let said = "{\"content\":\"a \\\"b\\\"\\n✨\"}";
        let whole = |file: Option<(&Path, &str)>| {
            let (kind, mut body, size) = form(said, file).unwrap();
            let mut text = String::new();
            body.read_to_string(&mut text).unwrap();
            assert_eq!(text.len() as u64, size);
            let edge = kind.strip_prefix("multipart/form-data; boundary=").unwrap().to_string();
            assert!(edge.len() >= 16 && !said.contains(&edge));
            text.replace(&edge, "EDGE")
        };
        let first = format!("--EDGE\r\nContent-Disposition: form-data; name=\"payload_json\"\r\n\r\n{said}\r\n--EDGE");
        assert_eq!(whole(None), format!("{first}--\r\n"));
        assert_eq!(
            whole(Some((&file, "c\"\r\nX: é.mp4"))),
            format!(
                "{first}\r\nContent-Disposition: form-data; name=\"files[0]\"; filename=\"cX: é.mp4\"\r\nContent-Type: application/octet-stream\r\n\r\na\r\nvideo\r\n--EDGE--\r\n"
            )
        );
        std::fs::remove_file(file).unwrap();
    }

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
        let posted = send(&url, &p, Some((&file, "Pok_mon_ace_1v5.mp4")), &never).unwrap();
        assert_eq!((posted.message_id.as_str(), posted.channel_id.as_str()), ("11", "22"));
        let (head, body) = server.join().unwrap();
        let body = String::from_utf8_lossy(&body);
        assert!(head.starts_with(&format!("POST /api/webhooks/1/{TOKEN}?wait=true HTTP/1.1")), "{head}");
        assert!(body.contains("name=\"payload_json\"") && body.contains("Ace ✨ @everyone") && body.contains("\"parse\":[]"), "{body}");
        assert!(body.contains("name=\"files[0]\"; filename=\"Pok_mon_ace_1v5.mp4\"") && body.contains("pretend this is a video"), "{body}");

        let (port, server) = fake_discord("413 Payload Too Large\n{\"message\": \"Request entity too large\", \"code\": 40005}");
        let url = format!("http://127.0.0.1:{port}/api/webhooks/1/{TOKEN}?wait=true");
        let err = send(&url, &p, Some((&file, "a.mp4")), &never).unwrap_err();
        assert!(err.starts_with("Too big"), "{err}");
        server.join().unwrap();

        std::fs::File::create(&file).unwrap().set_len(FREE + 1).unwrap();
        for hangs_up in [false, true] {
            let (at, _) = crate::net::tests::pretend(move |_, s| {
                if !hangs_up {
                    crate::net::tests::reply(s, "413 Payload Too Large", "{}");
                }
                let _ = s.shutdown(std::net::Shutdown::Both);
            });
            let err = send(&at, &p, Some((&file, "a.mp4")), &never).unwrap_err();
            assert!(err.starts_with(if hangs_up { "Discord hung up" } else { "Too big" }) && err.contains("Pick a smaller size"), "{err}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "asks Discord about a webhook that doesn't exist"]
    fn discord_answers() {
        let hook = Hook::parse(&format!("https://discord.com/api/webhooks/1/{TOKEN}")).unwrap();
        let err = check(&hook).unwrap_err();
        assert!(err.contains("webhook") && !err.contains(TOKEN), "{err}");
    }

    #[test]
    fn plain_links_are_refused() {
        let never = AtomicBool::new(false);
        let err = send(&format!("http://192.0.2.1/api/webhooks/1/{TOKEN}"), "{}", None, &never).unwrap_err();
        assert_eq!(err, "Couldn't reach Discord (the link isn't safe)");
    }
}
