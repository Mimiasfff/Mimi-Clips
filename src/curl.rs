use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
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

fn read(pipe: Option<impl Read + Send + 'static>, then: impl FnOnce(String) + Send + 'static) {
    std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(p) = pipe {
            let _ = p.take(MOST).read_to_string(&mut text);
        }
        then(text);
    });
}

pub fn finish(mut child: Child, config: &str, cancel: &AtomicBool, mut tick: impl FnMut()) -> Option<(String, String)> {
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.as_bytes());
    }
    let ((said, out), (moaned, err)) = (channel(), channel());
    read(child.stdout.take(), move |text| _ = said.send(text));
    read(child.stderr.take(), move |text| _ = moaned.send(text));
    let out = loop {
        match out.recv_timeout(Duration::from_millis(100)) {
            Ok(text) => break text,
            Err(RecvTimeoutError::Disconnected) => break String::new(),
            Err(RecvTimeoutError::Timeout) if cancel.load(Ordering::Relaxed) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Err(RecvTimeoutError::Timeout) => tick(),
        }
    };
    let _ = child.wait();
    Some((out, err.recv().unwrap_or_default()))
}

pub fn run(mut cmd: Command, config: &str, cancel: &AtomicBool, who: &str) -> Result<(u16, String), String> {
    let child = cmd.spawn().map_err(|_| "curl isn't installed".to_string())?;
    let (out, err) = finish(child, config, cancel, || {}).ok_or("Stopped")?;
    let (body, code) = out.rsplit_once('\n').unwrap_or(("", out.as_str()));
    match code.trim().parse::<u16>() {
        Ok(code) if code > 0 => Ok((code, body.to_string())),
        _ if err.trim().is_empty() => Err(format!("Couldn't reach {who}")),
        _ => Err(format!("Couldn't reach {who} ({})", err.trim().trim_start_matches("curl: "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn answers_come_through_and_waiting_can_be_stopped() {
        let there = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let ask = format!("url = \"http://{}/\"\n", there.local_addr().unwrap());
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let (mut first, _) = there.accept().unwrap();
                let _ = first.read(&mut [0; 1024]);
                first.write_all(b"HTTP/1.1 418 No\r\nContent-Length: 3\r\nConnection: close\r\n\r\nhey").unwrap();
                let _never_answered = there.accept();
                stop.store(true, Ordering::Relaxed);
                std::thread::sleep(Duration::from_secs(1));
            });
            assert_eq!(run(command(false, 20), &ask, &AtomicBool::new(false), "it"), Ok((418, "hey".into())));
            let start = Instant::now();
            assert_eq!(run(command(false, 20), &ask, &stop, "it"), Err("Stopped".into()));
            assert!(start.elapsed() < Duration::from_secs(5));
        });
    }
}
