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
        .args(["--max-time", max.as_str(), "-A", agent.as_str(), "--suppress-connect-headers", "-D", "-", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c
}

fn read(pipe: Option<impl Read + Send + 'static>, then: impl FnOnce(String) + Send + 'static) {
    std::thread::spawn(move || then(pipe.map(|p| crate::process::everything(p.take(MOST))).unwrap_or_default()));
}

pub struct Said {
    pub out: String,
    pub err: String,
    pub code: Option<i32>,
}

pub fn finish(mut child: Child, config: &str, cancel: &AtomicBool, mut tick: impl FnMut()) -> Option<Said> {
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
    let code = child.wait().ok().and_then(|s| s.code());
    Some(Said { out, err: err.recv().unwrap_or_default(), code })
}

fn answer(mut rest: &str) -> Option<(u16, &str)> {
    loop {
        let code = rest.strip_prefix("HTTP/")?.split_whitespace().nth(1)?.parse().ok()?;
        loop {
            let (line, after) = rest.split_once('\n')?;
            rest = after;
            if line.trim_end().is_empty() {
                break;
            }
        }
        if code >= 200 {
            return Some((code, rest));
        }
    }
}

pub fn run(mut cmd: Command, config: &str, cancel: &AtomicBool, who: &str) -> Result<(u16, String), String> {
    let child = cmd.spawn().map_err(|_| "curl isn't installed".to_string())?;
    let said = finish(child, config, cancel, || {}).ok_or("Stopped")?;
    match (answer(&said.out), said.err.trim()) {
        (Some((code, body)), _) => Ok((code, body.to_string())),
        (None, "") => Err(format!("Couldn't reach {who}")),
        (None, err) => Err(format!("Couldn't reach {who} ({})", err.trim_start_matches("curl: "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn write_out_breaks_curl_8_8_so_it_is_never_used() {
        assert!(!command(true, 5).get_args().any(|a| a == "-w" || a == "--write-out"));
    }

    #[test]
    fn the_status_and_the_body_come_apart() {
        assert_eq!(
            answer("HTTP/1.1 200 OK\r\nA: b\r\n\r\n{\"a\":1}\r\n\r\nHTTP/1.1 500 x"),
            Some((200, "{\"a\":1}\r\n\r\nHTTP/1.1 500 x"))
        );
        assert_eq!(answer("HTTP/2 404 \r\n\r\n"), Some((404, "")));
        assert_eq!(
            answer("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\nLink: x\r\n\r\nHTTP/1.1 413 No\r\n\r\nbig"),
            Some((413, "big"))
        );
        for cut in ["", "HTTP/1.1 100 Continue\r\n\r\n", "HTTP/1.1 200 OK\r\nA: b\r\n", "hello\r\n\r\n"] {
            assert_eq!(answer(cut), None, "{cut:?}");
        }
    }

    #[test]
    fn answers_come_through_and_waiting_can_be_stopped() {
        let there = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let ask = format!("url = \"http://{}/\"\n", there.local_addr().unwrap());
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let (mut first, _) = there.accept().unwrap();
                let _ = first.read(&mut [0; 1024]);
                first.write_all(b"HTTP/1.1 418 No\r\nX: \xff\r\nContent-Length: 3\r\nConnection: close\r\n\r\nhey").unwrap();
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
