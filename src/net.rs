use crate::hold::Hold;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::ServerName;
use rustls::{CertificateError, ClientConfig, ClientConnection, StreamOwned};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tungstenite::client::{IntoClientRequest, client_with_config};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{HandshakeError, Message};
use ureq::config::{Config, ConfigBuilder};
use ureq::http::{Request, Response, Uri};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::typestate::AgentScope;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::{Agent, Body, Error, Proxy, SendBody};

pub const STOPPED: &str = "Stopped";
pub const BROKE_OFF: &str = "the connection broke off";
const NAME: &str = concat!("MimiClip/", env!("CARGO_PKG_VERSION"));
const CONNECT: Duration = Duration::from_secs(20);
const MOST_TEXT: u64 = 4 << 20;
const LONGEST_LINE: usize = 1 << 17;
const SILENCE: Duration = Duration::from_secs(100);
const GLANCE: Duration = Duration::from_millis(500);

pub type Answer = Result<(u16, String), String>;

#[derive(Clone, Copy, PartialEq)]
struct Rules {
    secs: u64,
    quiet: u64,
    hops: u32,
    here: bool,
}

pub struct Ask {
    url: String,
    method: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Option<(Box<dyn Read + Send>, u64)>,
    rules: Rules,
}

fn on_this_pc(url: &str) -> bool {
    let whole = url.strip_prefix("http://").and_then(|r| r.split(['/', '\\', '?', '#']).next()).unwrap_or_default();
    !whole.contains('@') && matches!(whole.split(':').next(), Some("127.0.0.1" | "localhost"))
}

impl Ask {
    pub fn new(method: &'static str, url: &str, secs: u64) -> Ask {
        let plain = |b: u8| if b.is_ascii_graphic() { char::from(b).to_string() } else { format!("%{b:02X}") };
        let rules = Rules { secs, quiet: 60, hops: 0, here: on_this_pc(url) };
        Ask { url: url.bytes().map(plain).collect(), method, headers: vec![("User-Agent", NAME.into())], body: None, rules }
    }

    pub fn get(url: &str, secs: u64) -> Ask {
        Ask::new("GET", url, secs)
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Ask {
        self.headers.retain(|(n, _)| *n != name);
        self.headers.push((name, value.into()));
        self
    }

    pub fn body(mut self, kind: &str, from: impl Read + Send + 'static, size: u64) -> Ask {
        self.body = Some((Box::new(from), size));
        self.header("Content-Type", kind)
    }

    pub fn json(self, text: String) -> Ask {
        let size = text.len() as u64;
        self.body("application/json", io::Cursor::new(text), size)
    }

    pub fn follow(mut self, hops: u32) -> Ask {
        self.rules.hops = hops;
        self
    }

    pub fn quiet_for(mut self, secs: u64) -> Ask {
        self.rules.quiet = secs;
        self
    }

    pub fn text(self, who: &str, stop: Option<&AtomicBool>) -> Answer {
        self.run(who, stop, || {}, |r| Ok((r.status().as_u16(), words(r)?)))
    }

    pub fn save(self, who: &str, to: &Path, most: u64, stop: Option<&AtomicBool>, mut tick: impl FnMut(u64)) -> Answer {
        let (to, done, over) = (to.to_path_buf(), Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let (count, ended) = (done.clone(), over.clone());
        let keep = move |r: Response<Body>| {
            let code = r.status().as_u16();
            if code != 200 {
                return Ok((code, words(r)?));
            }
            if r.body().content_length().is_some_and(|n| n > most) {
                return Err(Miss::Big);
            }
            pour(&mut r.into_body().into_reader(), &to, most, &count, &ended).map(|()| (code, String::new()))
        };
        let got = self.run(who, stop, || tick(done.load(Ordering::Relaxed)), keep);
        over.store(true, Ordering::SeqCst);
        got
    }

    fn go(&mut self, agent: &Agent) -> Result<Response<Body>, Error> {
        let mut request = Request::builder().method(self.method).uri(&self.url);
        for (name, value) in &self.headers {
            request = request.header(*name, value);
        }
        let body = match self.body.take() {
            Some((from, size)) => {
                request = request.header("Content-Length", size);
                SendBody::from_owned_reader(Whole { from, left: size })
            }
            None => SendBody::none(),
        };
        agent.run(request.body(body)?)
    }

    fn run<T: Send + 'static>(
        mut self,
        who: &str,
        stop: Option<&AtomicBool>,
        mut tick: impl FnMut(),
        read: impl FnOnce(Response<Body>) -> Result<T, Miss> + Send + 'static,
    ) -> Result<T, String> {
        let Some(stop) = stop else {
            let agent = kept(self.rules);
            let again = self.method == "GET";
            let got = self.go(&agent).or_else(|e| if again && broke_off(&e) { self.go(&agent) } else { Err(e) });
            return got.map_err(Miss::Net).and_then(read).map_err(|m| m.say(who));
        };
        let agent = agent(self.rules);
        let (own, (tx, rx)) = (agent.clone(), channel());
        std::thread::spawn(move || _ = tx.send(self.go(&own).map_err(Miss::Net).and_then(read)));
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(got) => {
                    tick();
                    return got.map_err(|m| m.say(who));
                }
                Err(RecvTimeoutError::Disconnected) => return Err(format!("Couldn't reach {who}")),
                Err(RecvTimeoutError::Timeout) if stop.load(Ordering::Relaxed) => {
                    agent.shutdown();
                    return Err(STOPPED.into());
                }
                Err(RecvTimeoutError::Timeout) => tick(),
            }
        }
    }

    pub fn listen(self, line: &Arc<Line>, plain: bool, first: Duration, say: impl FnMut(&[u8])) -> Option<u16> {
        if !plain {
            return self.by_socket(line, first, say);
        }
        let agent = with(config(self.rules).timeout_per_read(Some(SILENCE)).timeout_recv_response(Some(first)).build());
        line.hold(Some(agent.clone()));
        let refused = if line.is_over() { None } else { self.header("Accept", "text/event-stream").by_stream(&agent, say) };
        line.hold(None);
        refused
    }

    fn by_stream(mut self, agent: &Agent, mut say: impl FnMut(&[u8])) -> Option<u16> {
        let answer = self.go(agent).ok()?;
        if answer.status() != 200 {
            return Some(answer.status().as_u16());
        }
        let mut lines = BufReader::new(answer.into_body().into_reader());
        let mut line = Vec::new();
        loop {
            line.clear();
            match (&mut lines).take(LONGEST_LINE as u64).read_until(b'\n', &mut line) {
                Ok(n) if n > 0 && line.ends_with(b"\n") => say(&line),
                _ => return None,
            }
        }
    }

    fn by_socket(&self, line: &Arc<Line>, first: Duration, mut say: impl FnMut(&[u8])) -> Option<u16> {
        let address: Uri = self.url.parse().ok()?;
        if !self.rules.here && Proxy::try_from_env().is_some_and(|p| !p.is_no_proxy(&address)) {
            return None;
        }
        let host = address.host()?.trim_matches(['[', ']']).to_string();
        let tcp = dial(&host, address.port_u16().unwrap_or(if self.rules.here { 80 } else { 443 })).ok()?;
        tcp.set_nodelay(true).ok()?;
        tcp.set_read_timeout(Some(GLANCE)).ok()?;
        tcp.set_write_timeout(Some(CONNECT)).ok()?;
        line.patience.store(first.as_secs(), Ordering::Relaxed);
        let wire = Wire { tcp, line: line.clone() };
        let mut request = self.url.replacen("http", "ws", 1).into_client_request().ok()?;
        for (name, value) in &self.headers {
            request.headers_mut().insert(*name, value.parse().ok()?);
        }
        let stream: Box<dyn Both> = if self.rules.here {
            Box::new(wire)
        } else {
            Box::new(StreamOwned::new(ClientConnection::new(safely()?, ServerName::try_from(host).ok()?).ok()?, wire))
        };
        let limits =
            WebSocketConfig::default().read_buffer_size(8192).max_message_size(Some(LONGEST_LINE)).max_frame_size(Some(LONGEST_LINE));
        let mut socket = match client_with_config(request, stream, Some(limits)) {
            Ok((socket, _)) => socket,
            Err(HandshakeError::Failure(tungstenite::Error::Http(answer))) => return Some(answer.status().as_u16()),
            Err(_) => return None,
        };
        loop {
            match socket.read() {
                Ok(Message::Text(text)) => {
                    line.patience.store(SILENCE.as_secs(), Ordering::Relaxed);
                    text.as_bytes().split(|b| *b == b'\n').filter(|l| !l.is_empty()).for_each(&mut say);
                }
                Ok(Message::Close(_)) => return None,
                Ok(_) => {}
                Err(_) => {
                    if line.is_over() {
                        let _ = socket.close(None);
                    }
                    return None;
                }
            }
        }
    }
}

struct Whole<R> {
    from: R,
    left: u64,
}

impl<R: Read> Read for Whole<R> {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        let most = room.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let n = self.from.read(&mut room[..most])?;
        if n == 0 && most > 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.left -= n as u64;
        Ok(n)
    }
}

trait Both: Read + Write {}
impl<T: Read + Write> Both for T {}

#[derive(Default)]
pub struct Line {
    over: AtomicBool,
    patience: AtomicU64,
    agent: Mutex<Option<Agent>>,
}

impl Line {
    pub fn is_over(&self) -> bool {
        self.over.load(Ordering::SeqCst)
    }

    pub fn end(&self) {
        self.over.store(true, Ordering::SeqCst);
        self.hold(None);
    }

    fn hold(&self, agent: Option<Agent>) {
        let before = std::mem::replace(&mut *self.agent.hold(), agent);
        if let Some(agent) = before {
            agent.shutdown();
        }
    }
}

struct Wire {
    tcp: TcpStream,
    line: Arc<Line>,
}

impl Read for Wire {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        let begun = Instant::now();
        loop {
            if self.line.is_over() {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            match self.tcp.peek(&mut [0]) {
                Ok(_) => return self.tcp.read(room),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {
                    if begun.elapsed().as_secs() >= self.line.patience.load(Ordering::Relaxed) {
                        return Err(ErrorKind::TimedOut.into());
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl Write for Wire {
    fn write(&mut self, some: &[u8]) -> io::Result<usize> {
        self.tcp.write(some)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

fn dial(host: &str, port: u16) -> io::Result<TcpStream> {
    let mut all: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
    all.sort_by_key(SocketAddr::is_ipv6);
    let each = CONNECT / all.len().max(1) as u32;
    let mut last = io::Error::from(ErrorKind::NotFound);
    for at in all {
        match TcpStream::connect_timeout(&at, each) {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn provider() -> Arc<CryptoProvider> {
    static ONE: LazyLock<Arc<CryptoProvider>> = LazyLock::new(|| Arc::new(rustls::crypto::aws_lc_rs::default_provider()));
    ONE.clone()
}

fn safely() -> Option<Arc<ClientConfig>> {
    static ONE: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(ready) = ONE.get() {
        return Some(ready.clone());
    }
    let checks = Arc::new(rustls_platform_verifier::Verifier::new(provider()).ok()?);
    let builder = ClientConfig::builder_with_provider(provider()).with_safe_default_protocol_versions().ok()?;
    let new = builder.dangerous().with_custom_certificate_verifier(checks).with_no_client_auth();
    Some(ONE.get_or_init(|| Arc::new(new)).clone())
}

#[derive(Debug, Default)]
struct OldAddressesFirst(DefaultResolver);

impl Resolver for OldAddressesFirst {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        let found = self.0.resolve(uri, config, timeout);
        let mut all = found.map_err(|e| if matches!(e, Error::Io(_)) { Error::HostNotFound } else { e })?;
        all.sort_by_key(SocketAddr::is_ipv6);
        Ok(all)
    }
}

fn config(rules: Rules) -> ConfigBuilder<AgentScope> {
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).unversioned_rustls_crypto_provider(provider()).build();
    let quiet = Some(Duration::from_secs(rules.quiet));
    Agent::config_builder()
        .https_only(!rules.here)
        .http_status_as_error(false)
        .max_redirects(rules.hops)
        .max_redirects_will_error(rules.hops > 0)
        .timeout_connect(Some(CONNECT))
        .timeout_per_read(quiet)
        .timeout_per_write(quiet)
        .max_idle_connections_per_host(6)
        .proxy(if rules.here { None } else { Proxy::try_from_env() })
        .tls_config(tls)
}

fn with(config: Config) -> Agent {
    Agent::with_parts(config, DefaultConnector::default(), OldAddressesFirst::default())
}

fn agent(rules: Rules) -> Agent {
    with(config(rules).timeout_global(Some(Duration::from_secs(rules.secs))).build())
}

fn kept(rules: Rules) -> Agent {
    static KEPT: Mutex<Vec<(Rules, Agent)>> = Mutex::new(Vec::new());
    let mut kept = KEPT.hold();
    if let Some((_, there)) = kept.iter().find(|k| k.0 == rules) {
        return there.clone();
    }
    let new = agent(rules);
    kept.push((rules, new.clone()));
    new
}

pub fn for_games(secs: u64) -> Agent {
    let any = TlsConfig::builder().disable_verification(true).unversioned_rustls_crypto_provider(provider()).build();
    let rules = Rules { secs, quiet: secs, hops: 0, here: true };
    with(config(rules).tls_config(any).timeout_global(Some(Duration::from_secs(secs))).build())
}

fn words(answer: Response<Body>) -> Result<String, Miss> {
    let mut all = Vec::new();
    answer.into_body().into_reader().take(MOST_TEXT).read_to_end(&mut all).map_err(|e| Miss::Net(e.into()))?;
    Ok(String::from_utf8_lossy(&all).into_owned())
}

fn pour(from: &mut impl Read, to: &Path, most: u64, done: &AtomicU64, over: &AtomicBool) -> Result<(), Miss> {
    let halted = || if over.load(Ordering::SeqCst) { Err(Miss::Net(Error::ConnectionFailed)) } else { Ok(()) };
    halted()?;
    let mut file = std::fs::File::create(to).map_err(Miss::Disk)?;
    let (mut some, mut all) = (vec![0; 1 << 16], 0);
    loop {
        let n = from.read(&mut some).map_err(|e| Miss::Net(e.into()))?;
        halted()?;
        if n == 0 {
            return Ok(());
        }
        all += n as u64;
        if all > most {
            return Err(Miss::Big);
        }
        file.write_all(&some[..n]).map_err(Miss::Disk)?;
        done.store(all, Ordering::Relaxed);
    }
}

enum Miss {
    Net(Error),
    Disk(io::Error),
    Big,
}

impl Miss {
    fn say(&self, who: &str) -> String {
        match self {
            Miss::Net(e) => format!("Couldn't reach {who} ({})", why(e)),
            Miss::Disk(e) => format!("The file couldn't be written: {e}"),
            Miss::Big => "The file is too big".into(),
        }
    }
}

fn broke_off(e: &Error) -> bool {
    use ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    matches!(e, Error::Io(e) if matches!(e.kind(), BrokenPipe | ConnectionAborted | ConnectionReset | UnexpectedEof))
}

fn why(e: &Error) -> &'static str {
    let unsafe_now = |e: &rustls::Error| match e {
        rustls::Error::InvalidCertificate(CertificateError::Expired | CertificateError::ExpiredContext { .. }) => {
            "its certificate ran out, so check the date on this computer"
        }
        rustls::Error::InvalidCertificate(CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. }) => {
            "its certificate isn't valid yet, so check the date on this computer"
        }
        rustls::Error::InvalidCertificate(_) => "its certificate isn't trusted",
        _ => "there's no safe way to connect",
    };
    match e {
        Error::Io(io) => match (io.get_ref().and_then(|e| e.downcast_ref()), io.kind()) {
            (Some(tls), _) => unsafe_now(tls),
            (_, ErrorKind::ConnectionRefused) => "nothing answers there",
            (_, ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable | ErrorKind::NetworkDown | ErrorKind::AddrNotAvailable) => {
                "this computer seems to be offline"
            }
            (_, ErrorKind::PermissionDenied) => "something on this computer blocks it",
            (_, ErrorKind::TimedOut) => "it took too long",
            _ => BROKE_OFF,
        },
        Error::Rustls(tls) => unsafe_now(tls),
        Error::Timeout(_) => "it took too long",
        Error::HostNotFound => "its address wasn't found",
        Error::RequireHttpsOnly(_) => "the link isn't safe",
        Error::TooManyRedirects | Error::RedirectFailed => "the link leads in circles",
        Error::InvalidProxyUrl | Error::ConnectProxyFailed(_) => "your proxy didn't let it through",
        Error::Http(_) | Error::BadUri(_) => "the link looks wrong",
        _ => "the answer made no sense",
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::net::{Shutdown, TcpListener};
    use std::sync::mpsc::Receiver;

    pub type Asked = Receiver<(u16, String)>;

    pub fn pretend(answer: impl Fn(&str, &mut TcpStream) + Send + Sync + 'static) -> (String, Asked) {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", door.local_addr().unwrap());
        let (tx, rx) = channel();
        let answer = Arc::new(answer);
        std::thread::spawn(move || {
            for mut caller in door.incoming().flatten() {
                let (answer, tx) = (answer.clone(), tx.clone());
                std::thread::spawn(move || {
                    let from = caller.peer_addr().unwrap().port();
                    let mut lines = BufReader::new(caller.try_clone().unwrap());
                    loop {
                        let mut head = String::new();
                        while lines.read_line(&mut head).is_ok_and(|n| n > 2) {}
                        if !head.contains("\r\n\r\n") {
                            return;
                        }
                        let _ = tx.send((from, head.clone()));
                        answer(&head, &mut caller);
                    }
                });
            }
        });
        (at, rx)
    }

    pub fn reply(to: &mut TcpStream, status: &str, text: &str) {
        let _ = write!(to, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{text}", text.len());
    }

    fn hang_up_after(to: &mut TcpStream, text: &str) {
        let _ = to.write_all(text.as_bytes());
        let _ = to.shutdown(Shutdown::Both);
    }

    #[test]
    fn only_this_computer_is_asked_without_a_safe_connection() {
        for here in ["http://127.0.0.1", "http://127.0.0.1:8787/a", "http://localhost:80/x@y", "http://localhost?a"] {
            assert!(on_this_pc(here), "{here}");
        }
        for away in [
            "https://127.0.0.1",
            "http://127.0.0.1.evil.example",
            "http://localhost.evil.example",
            "http://127.0.0.1@evil.example",
            "http://127.0.0.1:80@evil.example/x",
            "http://evil.example/127.0.0.1",
            "http://192.0.2.1",
        ] {
            assert!(!on_this_pc(away), "{away}");
        }
        for unsafe_link in ["http://192.0.2.1/x", "http://127.0.0.1:80@192.0.2.1/x"] {
            assert_eq!(Ask::get(unsafe_link, 5).text("it", None), Err("Couldn't reach it (the link isn't safe)".into()), "{unsafe_link}");
        }
        assert_eq!(Ask::get("https://x.y/\u{e4} b\n", 1).url, "https://x.y/%C3%A4%20b%0A");
    }

    #[test]
    fn a_sign_in_is_never_passed_on() {
        let (other, seen) = pretend(|_, s| reply(s, "200 OK", "there"));
        let (first, _) = pretend(move |_, s| _ = write!(s, "HTTP/1.1 302 Found\r\nLocation: {other}/x\r\nContent-Length: 0\r\n\r\n"));
        let ask = |hops| Ask::get(&first, 10).header("Authorization", "Bearer secret").follow(hops).text("it", None);
        assert_eq!(ask(0).unwrap().0, 302);
        assert!(seen.try_recv().is_err(), "it isn't followed unless asked to");
        assert_eq!(ask(2), Ok((200, "there".into())));
        let (_, head) = seen.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(head.starts_with("GET /x ") && !head.contains("secret"), "{head}");
        let (circle, _) = pretend(|_, s| _ = write!(s, "HTTP/1.1 302 Found\r\nLocation: /\r\nContent-Length: 0\r\n\r\n"));
        assert_eq!(Ask::get(&circle, 10).follow(3).text("it", None), Err("Couldn't reach it (the link leads in circles)".into()));
    }

    #[test]
    fn stopping_is_quick() {
        let (at, _) = pretend(|head, s| {
            if head.contains("/some") {
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n12345");
            }
            std::thread::sleep(Duration::from_secs(20));
        });
        let to = std::env::temp_dir().join(format!("mimiclip-stopped-{}", std::process::id()));
        for path in ["none", "some"] {
            let (stop, begun) = (AtomicBool::new(false), Instant::now());
            let mut most = 0;
            let got = Ask::get(&format!("{at}/{path}"), 60).save("it", &to, 5000, Some(&stop), |n| {
                most = n;
                stop.store(begun.elapsed() > Duration::from_millis(400), Ordering::Relaxed);
            });
            assert_eq!(got, Err(STOPPED.into()));
            assert!(begun.elapsed() < Duration::from_secs(3), "{path}: {:?}", begun.elapsed());
            assert_eq!(most, if path == "some" { 5 } else { 0 });
        }
        let _ = std::fs::remove_file(to);
    }

    #[test]
    fn a_download_is_whole_or_an_error() {
        let (at, _) = pretend(|head, s| match head.split(' ').nth(1).unwrap() {
            "/good" => reply(s, "200 OK", "12345"),
            "/gone" => reply(s, "404 Not Found", "nope"),
            "/big" => reply(s, "200 OK", "12345678901"),
            "/endless" => hang_up_after(s, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n12345678901"),
            _ => hang_up_after(s, "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n123"),
        });
        let to = std::env::temp_dir().join(format!("mimiclip-whole-{}", std::process::id()));
        let get = |path: &str| Ask::get(&format!("{at}/{path}"), 10).save("it", &to, 10, None, |_| {});
        assert_eq!(get("gone"), Ok((404, "nope".into())));
        assert!(!to.exists());
        assert_eq!(get("good"), Ok((200, String::new())));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "12345");
        for big in ["big", "endless"] {
            assert_eq!(get(big), Err("The file is too big".into()), "{big}");
        }
        assert_eq!(get("cut"), Err(format!("Couldn't reach it ({BROKE_OFF})")));
        std::fs::remove_file(to).unwrap();
    }

    #[test]
    fn a_refusal_is_read_before_everything_is_sent() {
        let (at, asked) = pretend(|_, s| hang_up_after(s, "HTTP/1.1 413 Too Large\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbig"));
        let ask = Ask::new("POST", &at, 20).body("application/octet-stream", io::repeat(7), 80 << 20).header("Expect", "100-continue");
        assert_eq!(ask.text("it", None), Ok((413, "big".into())));
        let head = asked.recv().unwrap().1.to_ascii_lowercase();
        assert!(head.contains("content-length: 83886080\r\n") && head.contains("content-type: application/octet-stream\r\n"), "{head}");
        let short = Ask::new("POST", &at, 5).body("x/y", io::Cursor::new([0; 10]), 100);
        assert!(short.text("it", None).is_err(), "a file that got shorter is no reason to wait forever");
    }

    #[test]
    fn a_connection_is_used_again_until_it_ends() {
        let (at, asked) = pretend(|_, s| reply(s, "200 OK", "hi"));
        let ask = || Ask::get(&at, 10).text("it", None);
        assert_eq!((ask(), ask()), (Ok((200, "hi".into())), Ok((200, "hi".into()))));
        assert_eq!(asked.recv().unwrap().0, asked.recv().unwrap().0);
        let (at, asked) = pretend(|_, s| {
            reply(s, "200 OK", "hi");
            let _ = s.shutdown(Shutdown::Both);
        });
        for _ in 0..5 {
            assert_eq!(Ask::get(&at, 10).text("it", None), Ok((200, "hi".into())));
        }
        assert!(asked.try_iter().count() >= 5);
        assert_eq!(Ask::get("http://127.0.0.1:9", 10).text("it", None), Err("Couldn't reach it (nothing answers there)".into()));
    }

    #[test]
    fn a_live_line_answers_heartbeats_and_ends_at_once() {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/live", door.local_addr().unwrap());
        let other_side = std::thread::spawn(move || {
            let mut line = tungstenite::accept(door.accept().unwrap().0).unwrap();
            line.send(Message::Ping("beat".into())).unwrap();
            line.send(Message::Text("data: one\n\ndata: two\n\n".into())).unwrap();
            (line.read().unwrap(), line.read().unwrap())
        });
        let (line, (tx, heard)) = (Arc::new(Line::default()), channel());
        let mine = line.clone();
        let say = move |l: &[u8]| _ = tx.send(String::from_utf8_lossy(l).into_owned());
        let listening = std::thread::spawn(move || Ask::get(&at, 0).listen(&mine, false, Duration::from_secs(5), say));
        for word in ["data: one", "data: two"] {
            assert_eq!(heard.recv_timeout(Duration::from_secs(5)).unwrap(), word);
        }
        std::thread::sleep(Duration::from_millis(200));
        line.end();
        let ended = Instant::now();
        assert_eq!(listening.join().unwrap(), None);
        assert_eq!(other_side.join().unwrap(), (Message::Pong("beat".into()), Message::Close(None)), "it says goodbye");
        assert!(ended.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn hanging_up_never_waits_for_the_other_side() {
        for plain in [false, true] {
            let door = TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}/live", door.local_addr().unwrap());
            let line = Arc::new(Line::default());
            let mine = line.clone();
            let listening = std::thread::spawn(move || Ask::get(&at, 0).listen(&mine, plain, Duration::from_secs(20), |_| {}));
            let mut silent = door.accept().unwrap().0;
            let mut asked = [0; 4096];
            assert!(silent.read(&mut asked).unwrap() > 0);
            line.end();
            let ended = Instant::now();
            while !plain && !listening.is_finished() {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(matches!(silent.read(&mut asked), Ok(0) | Err(_)), "the other side hears about it");
            assert!(ended.elapsed() < Duration::from_secs(1), "{plain}: {:?}", ended.elapsed());
            assert_eq!(Ask::get("http://127.0.0.1:9", 0).listen(&line, plain, Duration::from_secs(20), |_| {}), None);
        }
    }
}
