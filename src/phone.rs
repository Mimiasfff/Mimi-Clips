//! Send to phone: a link on this computer's network, shown as a QR code, that
//! a phone opens to watch and save one clip. The link has a random part that
//! can't be guessed, serves nothing else, and stops working when the window
//! closes or the time runs out. Nothing leaves the local network.
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the phone sees.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub title: String,
    /// The file to send, once it's ready.
    pub file: Option<PathBuf>,
    /// Making a phone-friendly copy, this far along.
    pub preparing: Option<f32>,
    pub failed: Option<String>,
    /// Pages opened and bytes sent, to show that the phone connected.
    pub visits: u32,
    pub sent: u64,
}

pub struct Share {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    pub port: u16,
    pub token: String,
    pub expires: Instant,
}

impl Share {
    /// Listens on `ip`: every network, or just this computer for tests,
    /// which needs no firewall rule.
    pub fn start(ip: Ipv4Addr, title: &str, port: u16, minutes: u32) -> std::io::Result<Share> {
        let listener = TcpListener::bind((ip, port))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let token = token()?;
        let state = Arc::new(Mutex::new(State { title: title.to_string(), ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let expires = Instant::now() + Duration::from_secs(u64::from(minutes.max(1)) * 60);
        let (s, st, t) = (state.clone(), stop.clone(), token.clone());
        std::thread::Builder::new().name("phone-share".into()).spawn(move || serve(listener, &t, &s, &st, expires))?;
        crate::diagnostics::info("Phone", format!("Sharing a clip on port {port} for {minutes} min"));
        Ok(Share { state, stop, port, token, expires })
    }

    pub fn url(&self, ip: Ipv4Addr) -> String {
        format!("http://{ip}:{}/{}/", self.port, self.token)
    }

    pub fn update(&self, f: impl FnOnce(&mut State)) {
        if let Ok(mut s) = self.state.lock() {
            f(&mut s);
        }
    }

    pub fn state(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || Instant::now() >= self.expires
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        crate::diagnostics::info("Phone", "Stopped sharing");
    }
}

/// 128 random bits from the system, as hex.
fn token() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
        let status =
            unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), bytes.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if status != 0 {
            return Err(std::io::Error::other("no random numbers"));
        }
    }
    #[cfg(unix)]
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// This computer's addresses on its networks, home networks first. Asking
/// the system which address it would use to reach a few places sends nothing.
pub fn lan_addresses() -> Vec<Ipv4Addr> {
    let mut out: Vec<Ipv4Addr> = vec![];
    for target in ["8.8.8.8:80", "192.168.0.1:80", "192.168.1.1:80", "10.0.0.1:80", "172.16.0.1:80"] {
        let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { continue };
        if socket.connect(target).is_err() {
            continue;
        }
        if let Ok(SocketAddr::V4(a)) = socket.local_addr() {
            let ip = *a.ip();
            if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() && !out.contains(&ip) {
                out.push(ip);
            }
        }
    }
    out.sort_by_key(|ip| !ip.is_private());
    out
}

fn serve(listener: TcpListener, token: &str, state: &Arc<Mutex<State>>, stop: &AtomicBool, expires: Instant) {
    let active = Arc::new(AtomicUsize::new(0));
    while !stop.load(Ordering::Relaxed) && Instant::now() < expires {
        match listener.accept() {
            Ok((stream, _)) => {
                // A few at a time: a phone opens two or three while playing.
                if active.load(Ordering::Relaxed) >= 8 {
                    continue;
                }
                active.fetch_add(1, Ordering::Relaxed);
                let (active, state, token) = (active.clone(), state.clone(), token.to_string());
                let spawned = std::thread::Builder::new().name("phone-client".into()).spawn(move || {
                    let _ = handle(stream, &token, &state);
                    active.fetch_sub(1, Ordering::Relaxed);
                });
                if spawned.is_err() {
                    break;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

struct Request {
    head: bool,
    path: String,
    query: String,
    range: Option<String>,
}

fn read_request(stream: &TcpStream) -> Option<Result<Request, u16>> {
    let mut reader = BufReader::new(stream.take(8192));
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next()?, parts.next()?);
    let mut range = None;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).ok()? == 0 {
            return None;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':')
            && k.eq_ignore_ascii_case("range")
        {
            range = Some(v.trim().to_string());
        }
    }
    let head = match method {
        "GET" => false,
        "HEAD" => true,
        _ => return Some(Err(405)),
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    Some(Ok(Request { head, path: path.to_string(), query: query.to_string(), range }))
}

/// Compares without stopping at the first difference.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn handle(mut stream: TcpStream, token: &str, state: &Mutex<State>) -> std::io::Result<()> {
    // On Windows a connection starts out like the listener: non-blocking.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let req = match read_request(&stream) {
        Some(Ok(r)) => r,
        Some(Err(code)) => return simple(&mut stream, code, false),
        None => return Ok(()),
    };
    let rest = req.path.strip_prefix('/').and_then(|p| p.get(..token.len()).filter(|t| same(t, token)).map(|_| &p[token.len()..]));
    match rest {
        Some("") => {
            let location = format!("/{token}/");
            write!(stream, "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        }
        Some("/") => {
            let s = state.lock().map(|s| s.clone()).unwrap_or_default();
            if let Ok(mut st) = state.lock() {
                st.visits += 1;
            }
            let body = page(&s);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n{SAFE}Connection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes())?;
            if !req.head {
                stream.write_all(body.as_bytes())?;
            }
            Ok(())
        }
        Some(file) if file.starts_with("/clip.") => {
            let Some(path) = state.lock().ok().and_then(|s| s.file.clone()) else { return simple(&mut stream, 404, req.head) };
            send_file(&mut stream, &path, &req, state)
        }
        _ => simple(&mut stream, 404, req.head),
    }
}

const SAFE: &str = "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; media-src 'self'; img-src 'self'; style-src 'unsafe-inline'\r\n";

fn simple(stream: &mut TcpStream, code: u16, head: bool) -> std::io::Result<()> {
    let (reason, body) = match code {
        404 => ("Not Found", "This link has ended. Send the clip from MimiClip again."),
        405 => ("Method Not Allowed", "Not allowed."),
        _ => ("Range Not Satisfiable", ""),
    };
    write!(
        stream,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n{SAFE}Connection: close\r\n\r\n",
        body.len()
    )?;
    if !head {
        stream.write_all(body.as_bytes())?;
    }
    Ok(())
}

/// A byte range of a file `size` long: `bytes=0-99`, `bytes=100-` or
/// `bytes=-100`. None when it's outside the file.
fn parse_range(header: &str, size: u64) -> Option<(u64, u64)> {
    let spec = header.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        (size.checked_sub(n.min(size))?, size.checked_sub(1)?)
    } else {
        let start: u64 = a.parse().ok()?;
        let end = if b.is_empty() { size.checked_sub(1)? } else { b.parse::<u64>().ok()?.min(size.checked_sub(1)?) };
        (start, end)
    };
    (start <= end && end < size).then_some((start, end))
}

fn content_type(path: &std::path::Path) -> &'static str {
    match path.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => "video/mp4",
    }
}

/// The name the phone saves it under: plain letters for old phones, the
/// full name for the rest.
fn disposition(title: &str, ext: &str) -> String {
    let plain: String = title.chars().map(|c| if c.is_ascii_alphanumeric() || " -_().".contains(c) { c } else { '_' }).collect();
    let full: String = format!("{title}.{ext}")
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    format!("attachment; filename=\"{}.{ext}\"; filename*=UTF-8''{full}", plain.trim())
}

fn send_file(stream: &mut TcpStream, path: &std::path::Path, req: &Request, state: &Mutex<State>) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let (status, start, end) = match req.range.as_deref() {
        Some(r) => match parse_range(r, size) {
            Some((a, b)) => ("206 Partial Content", a, b),
            None => {
                return write!(
                    stream,
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
        },
        None => ("200 OK", 0, size.saturating_sub(1)),
    };
    let len = if size == 0 { 0 } else { end - start + 1 };
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {len}\r\nAccept-Ranges: bytes\r\n{SAFE}Connection: close\r\n",
        content_type(path)
    );
    if status.starts_with("206") {
        head += &format!("Content-Range: bytes {start}-{end}/{size}\r\n");
    }
    if req.query.split('&').any(|q| q == "download") {
        let title = state.lock().map(|s| s.title.clone()).unwrap_or_default();
        let ext = path.extension().map_or_else(|| "mp4".into(), |e| e.to_string_lossy().into_owned());
        head += &format!("Content-Disposition: {}\r\n", disposition(&title, &ext));
    }
    head += "\r\n";
    stream.write_all(head.as_bytes())?;
    if req.head || len == 0 {
        return Ok(());
    }
    file.seek(SeekFrom::Start(start))?;
    let mut left = len;
    let mut buf = vec![0u8; 256 * 1024];
    while left > 0 {
        let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let n = file.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        stream.write_all(&buf[..n])?;
        left -= n as u64;
        if let Ok(mut s) = state.lock() {
            s.sent += n as u64;
        }
    }
    Ok(())
}

fn escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&#39;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

fn page(s: &State) -> String {
    let title = escape(&s.title);
    let (refresh, body) = if let Some(e) = &s.failed {
        ("", format!("<p class=\"note\">Couldn't get the clip ready: {}</p>", escape(e)))
    } else if let Some(file) = &s.file {
        let ext: String = file
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        let size = std::fs::metadata(file).map(|m| crate::media::human_size(m.len())).unwrap_or_default();
        let (shown, tip) = if content_type(file).starts_with("image/") {
            (
                format!("<img src=\"clip.{ext}\" alt=\"{title}\">"),
                "Or press and hold the picture and choose Save to Photos (iPhone) or Download image (Android).",
            )
        } else {
            (
                format!("<video src=\"clip.{ext}\" controls playsinline preload=\"metadata\"></video>"),
                "iPhone: it goes to Files › Downloads. To put it in Photos, play it, tap Share, then Save Video. Android: it goes to Downloads.",
            )
        };
        ("", format!("{shown}<a class=\"btn\" href=\"clip.{ext}?download\">Save to this phone · {size}</a><p class=\"note\">{tip}</p>"))
    } else {
        let pct = s.preparing.map(|p| format!(" {:.0}%", p * 100.0)).unwrap_or_default();
        ("<meta http-equiv=\"refresh\" content=\"2\">", format!("<p class=\"note\">Getting the clip ready for your phone…{pct}</p>"))
    };
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">{refresh}\
         <title>{title} · MimiClip</title><style>\
         body{{margin:0;background:#101018;color:#ececf4;font:16px/1.5 system-ui,-apple-system,Segoe UI,Roboto,sans-serif}}\
         main{{max-width:640px;margin:0 auto;padding:28px 18px}}\
         .brand{{color:#f7a8c4;font-weight:700;letter-spacing:.04em;margin:0}}\
         h1{{font-size:22px;margin:6px 0 18px;overflow-wrap:anywhere}}\
         video,img{{display:block;width:100%;border-radius:14px;background:#000}}\
         .btn{{display:block;margin:18px 0 10px;padding:14px;border-radius:12px;background:#f7a8c4;color:#101018;\
         font-weight:700;text-align:center;text-decoration:none}}\
         .note{{color:#a8a8bc;font-size:14px}}\
         </style></head><body><main><p class=\"brand\">MimiClip</p><h1>{title}</h1>{body}</main></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-1", 100), Some((0, 1)));
        assert_eq!(parse_range("bytes=10-", 100), Some((10, 99)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=50-500", 100), Some((50, 99)));
        assert_eq!(parse_range("bytes=100-", 100), None);
        assert_eq!(parse_range("bytes=5-2", 100), None);
        assert_eq!(parse_range("items=0-1", 100), None);
        assert_eq!(parse_range("bytes=0-", 0), None);
    }

    #[test]
    fn names_and_pages_are_safe() {
        assert_eq!(escape("<b>\"Ace\" & 'clutch'</b>"), "&lt;b&gt;&quot;Ace&quot; &amp; &#39;clutch&#39;&lt;/b&gt;");
        let d = disposition("VALORANT ace ✨", "mp4");
        assert!(d.starts_with("attachment; filename=\"VALORANT ace _.mp4\"; filename*=UTF-8''VALORANT%20ace%20%E2%9C%A8.mp4"), "{d}");
        let p = page(&State { title: "<script>".into(), ..Default::default() });
        assert!(!p.contains("<script>") && p.contains("&lt;script&gt;"));
        let shot = page(&State { title: "Shot".into(), file: Some(PathBuf::from("a.PNG")), ..Default::default() });
        assert!(shot.contains("<img src=\"clip.png\"") && !shot.contains("<video"), "screenshots show as pictures");
        assert!(token().unwrap().len() == 32 && token().unwrap() != token().unwrap());
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
    }

    fn get(port: u16, path: &str, extra: &str) -> (String, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n{extra}\r\n").unwrap();
        let mut all = vec![];
        s.read_to_end(&mut all).unwrap();
        let split = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (String::from_utf8_lossy(&all[..split]).into_owned(), all[split + 4..].to_vec())
    }

    #[test]
    fn serves_one_clip_to_whoever_has_the_link() {
        let dir = std::env::temp_dir().join(format!("mimiclip-phone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("clip.mp4");
        std::fs::write(&clip, b"0123456789").unwrap();
        let share = Share::start(Ipv4Addr::LOCALHOST, "Ace", 0, 1).unwrap();
        let t = share.token.clone();

        let (head, body) = get(share.port, &format!("/{t}/"), "");
        assert!(head.starts_with("HTTP/1.1 200") && String::from_utf8_lossy(&body).contains("Getting the clip ready"));
        share.update(|s| s.file = Some(clip.clone()));
        let (_, body) = get(share.port, &format!("/{t}/"), "");
        assert!(String::from_utf8_lossy(&body).contains("clip.mp4?download"));

        let (head, body) = get(share.port, &format!("/{t}/clip.mp4"), "Range: bytes=2-5\r\n");
        assert!(head.starts_with("HTTP/1.1 206") && head.contains("Content-Range: bytes 2-5/10"), "{head}");
        assert_eq!(body, b"2345");
        let (head, body) = get(share.port, &format!("/{t}/clip.mp4?download"), "");
        assert!(head.contains("Content-Disposition: attachment; filename=\"Ace.mp4\""), "{head}");
        assert_eq!(body, b"0123456789");

        // Nothing without the link, and nothing else with it.
        assert!(get(share.port, "/", "").0.starts_with("HTTP/1.1 404"));
        assert!(get(share.port, &format!("/{}/clip.mp4", "0".repeat(32)), "").0.starts_with("HTTP/1.1 404"));
        assert!(get(share.port, &format!("/{t}/../config.toml"), "").0.starts_with("HTTP/1.1 404"));
        assert!(get(share.port, &format!("/{t}"), "").0.starts_with("HTTP/1.1 302"));
        assert!(share.state().sent >= 14 && share.state().visits == 2);

        let port = share.port;
        drop(share);
        std::thread::sleep(Duration::from_millis(300));
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "the link stops when the window closes");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
