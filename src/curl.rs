use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const MOST: u64 = 4 << 20;

pub fn quote(s: &str) -> String {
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

pub fn command(https_only: bool, max_secs: u32) -> Command {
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

pub fn run(mut cmd: Command, config: &str, cancel: &AtomicBool, who: &str) -> Result<(u16, String), String> {
    let mut child = cmd.spawn().map_err(|_| "curl isn't installed".to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.as_bytes());
    }
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        pipe.map(|p| {
            std::thread::spawn(move || {
                let mut s = String::new();
                let _ = p.take(MOST).read_to_string(&mut s);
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
        _ if err.trim().is_empty() => Err(format!("Couldn't reach {who}")),
        _ => Err(format!("Couldn't reach {who} ({})", err.trim().trim_start_matches("curl: "))),
    }
}
