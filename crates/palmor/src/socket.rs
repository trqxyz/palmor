//! `WebSocket` connections (RFC 6455). Each has a thread that reads and one that writes.

use palmor_js::{Part, SocketCall};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;
use url::Url;

const MAX_MESSAGE: u64 = 256 << 20;
const CONNECT_TIME: Duration = Duration::from_secs(20);
/// How long the other side may take to answer a goodbye
const CLOSE_TIME: Duration = Duration::from_secs(3);
/// The connection ended without a goodbye
const ABNORMAL: u16 = 1006;

const CONTINUATION: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

struct Frame(u8, Vec<u8>);

/// The page's side of a connection. Dropping it ends the connection.
pub(crate) struct Socket {
    /// The only strong reference: without it the writer stops
    frames: Arc<Sender<Frame>>,
    waiting: Arc<AtomicUsize>,
}

impl Socket {
    /// Connect in the background. `tell` receives what happens, from another thread.
    pub fn open(url: Url, protocols: Vec<String>, tell: impl Fn(Part) + Send + 'static) -> Self {
        let (frames, queue) = channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let frames = Arc::new(frames);
        let answers = Arc::downgrade(&frames);
        let socket = Self {
            frames,
            waiting: waiting.clone(),
        };
        // Not a worker of the pool: it stays as long as the connection
        let started = std::thread::Builder::new()
            .name("palmor-socket".into())
            .spawn(move || {
                let (code, reason) = match run(&url, &protocols, answers, queue, waiting, &tell) {
                    Ok(end) => end,
                    Err(error) => {
                        tell(Part::Failed(error.to_string()));
                        (ABNORMAL, String::new())
                    }
                };
                tell(Part::Closed { code, reason });
            });
        if let Err(error) = started {
            eprintln!("palmor: cannot start a thread for a socket: {error}");
        }
        socket
    }

    /// Bytes that are not sent yet
    pub fn call(&self, call: SocketCall) -> usize {
        let frame = match call {
            SocketCall::Text(text) => Frame(TEXT, text.into_bytes()),
            SocketCall::Bytes(bytes) => Frame(BINARY, bytes),
            SocketCall::Close(code, reason) => Frame(CLOSE, close_body(code, &reason)),
            SocketCall::Waiting => return self.waiting.load(Ordering::Relaxed),
        };
        self.waiting.fetch_add(frame.1.len(), Ordering::Relaxed);
        // Fails when the connection is gone, which the page is told anyway
        let _ = self.frames.send(frame);
        self.waiting.load(Ordering::Relaxed)
    }
}

fn close_body(code: Option<u16>, reason: &str) -> Vec<u8> {
    let mut body = Vec::new();
    if let Some(code) = code {
        body.extend(code.to_be_bytes());
        body.extend(reason.as_bytes());
    }
    body
}

fn run(
    url: &Url,
    protocols: &[String],
    answers: Weak<Sender<Frame>>,
    queue: Receiver<Frame>,
    waiting: Arc<AtomicUsize>,
    tell: &impl Fn(Part),
) -> io::Result<(u16, String)> {
    let line = Arc::new(Line::connect(url)?);
    let mut input = Input::new(line.clone());
    let protocol = shake_hands(url, protocols, &line, &mut input)?;
    line.tcp.set_read_timeout(None)?;
    tell(Part::Open(protocol));

    let output = line.clone();
    std::thread::Builder::new()
        .name("palmor-socket-out".into())
        .spawn(move || write_frames(&output, &queue, &waiting))?;
    let end = read_messages(&mut input, &answers, tell);
    let _ = line.tcp.shutdown(Shutdown::Both);
    match end {
        Ok(end) => Ok(end),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => Err(e),
        Err(_) => Ok((ABNORMAL, String::new())),
    }
}

fn write_frames(line: &Line, queue: &Receiver<Frame>, waiting: &AtomicUsize) {
    while let Ok(Frame(kind, body)) = queue.recv() {
        let sent = line.write(&frame(kind, &body));
        waiting.fetch_sub(
            body.len().min(waiting.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );
        if sent.is_err() || kind == CLOSE {
            break;
        }
    }
    // Everything after the goodbye is thrown away. The reader stops at the other side's
    // goodbye, or when the line is cut here.
    let until = std::time::Instant::now() + CLOSE_TIME;
    while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
        if let Err(RecvTimeoutError::Disconnected) = queue.recv_timeout(left) {
            break;
        }
    }
    let _ = line.tcp.shutdown(Shutdown::Both);
}

/// A frame as a client sends it: whole, and masked with a random key
fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 14);
    out.push(0x80 | kind);
    match body.len() {
        n if n < 126 => out.push(0x80 | n as u8),
        n if n <= 0xFFFF => {
            out.push(0x80 | 126);
            out.extend((n as u16).to_be_bytes());
        }
        n => {
            out.push(0x80 | 127);
            out.extend((n as u64).to_be_bytes());
        }
    }
    let key: [u8; 4] = random();
    out.extend(key);
    out.extend(body.iter().zip(key.iter().cycle()).map(|(b, k)| b ^ k));
    out
}

fn random<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    getrandom::fill(&mut out).expect("the system has random numbers");
    out
}

fn wrong(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

/// Read until one side says goodbye: the code and the reason
fn read_messages(
    input: &mut Input,
    answers: &Weak<Sender<Frame>>,
    tell: &impl Fn(Part),
) -> io::Result<(u16, String)> {
    let answer = |frame| {
        if let Some(frames) = answers.upgrade() {
            let _ = frames.send(frame);
        }
    };
    // The parts of a message that came so far
    let mut message: Option<(u8, Vec<u8>)> = None;
    loop {
        let [first, second] = input.get::<2>()?;
        let (last, kind) = (first & 0x80 != 0, first & 0x0F);
        if first & 0x70 != 0 || second & 0x80 != 0 {
            return Err(wrong("the server sent a frame that is not allowed"));
        }
        let length = match second {
            126 => u16::from_be_bytes(input.get()?) as u64,
            127 => u64::from_be_bytes(input.get()?),
            n => n as u64,
        };
        if kind >= CLOSE && (!last || length > 125) {
            return Err(wrong("the server sent a control frame that is too long"));
        }
        let before = message.as_ref().map_or(0, |(_, body)| body.len() as u64);
        if length.saturating_add(before) > MAX_MESSAGE {
            return Err(wrong("the message is too large"));
        }
        let mut body = Vec::new();
        input.by_ref().take(length).read_to_end(&mut body)?;
        if body.len() as u64 != length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        match (kind, &mut message) {
            (PING, _) => answer(Frame(PONG, body)),
            (PONG, _) => {}
            (CLOSE, _) => {
                let code = body.first_chunk().map_or(1005, |c| u16::from_be_bytes(*c));
                let reason = String::from_utf8_lossy(body.get(2..).unwrap_or_default());
                let reason = reason.into_owned();
                answer(Frame(CLOSE, body[..body.len().min(2)].to_vec()));
                // The server hangs up first
                let _ = input.line.tcp.set_read_timeout(Some(CLOSE_TIME));
                let _ = input.read(&mut [0; 64]);
                return Ok((code, reason));
            }
            (TEXT | BINARY, None) => message = Some((kind, body)),
            (CONTINUATION, Some((_, whole))) => whole.extend(body),
            _ => return Err(wrong("the server sent frames in a wrong order")),
        }
        if last
            && kind < CLOSE
            && let Some((kind, body)) = message.take()
        {
            tell(match kind {
                TEXT => Part::Text(
                    String::from_utf8(body).map_err(|_| wrong("the text is not valid UTF-8"))?,
                ),
                _ => Part::Bytes(body),
            });
        }
    }
}

/// Turn the HTTP connection into a WebSocket: the protocol that the server chose
fn shake_hands(
    url: &Url,
    protocols: &[String],
    line: &Line,
    input: &mut Input,
) -> io::Result<String> {
    use base64::Engine;
    let base64 = base64::engine::general_purpose::STANDARD;
    let key = base64.encode(random::<16>());
    let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let mut request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n"
    );
    if !protocols.is_empty() {
        request += &format!("Sec-WebSocket-Protocol: {}\r\n", protocols.join(", "));
    }
    line.write((request + "\r\n").as_bytes())?;

    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.extend(input.get::<1>()?);
        if head.len() > 32 << 10 {
            return Err(wrong("the answer of the server is too long"));
        }
    }
    let head = String::from_utf8_lossy(&head);
    let (status, headers) = head.split_once("\r\n").unwrap_or_default();
    if status.split(' ').nth(1) != Some("101") {
        return Err(wrong(&format!("the server answered {status:?}")));
    }
    let header = |name: &str| {
        let mut lines = headers.lines().filter_map(|line| line.split_once(':'));
        let found = lines.find(|(key, _)| key.trim().eq_ignore_ascii_case(name));
        found.map_or("", |(_, value)| value.trim())
    };
    let mut hash = sha1_smol::Sha1::from(key);
    hash.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    if header("Sec-WebSocket-Accept") != base64.encode(hash.digest().bytes()) {
        return Err(wrong("the server does not speak WebSocket"));
    }
    let protocol = header("Sec-WebSocket-Protocol");
    if !protocol.is_empty() && !protocols.iter().any(|p| p == protocol) {
        return Err(wrong("the server chose a protocol that was not offered"));
    }
    Ok(protocol.to_string())
}

/// The connection, with or without TLS. Can be read and written at the same time.
struct Line {
    tcp: TcpStream,
    tls: Option<Mutex<ClientConnection>>,
    /// Held while bytes go out, so that they keep their order
    out: Mutex<()>,
}

impl Line {
    fn connect(url: &Url) -> io::Result<Self> {
        let mut result = Err(io::Error::other("the server has no address"));
        for address in url.socket_addrs(|| None)? {
            result = TcpStream::connect_timeout(&address, CONNECT_TIME);
            if result.is_ok() {
                break;
            }
        }
        let tcp = result?;
        tcp.set_nodelay(true)?;
        tcp.set_read_timeout(Some(CONNECT_TIME))?;
        let tls = match url.scheme() {
            "wss" => {
                let name = url.host_str().unwrap_or_default();
                let name = name
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .to_string();
                let name = ServerName::try_from(name).map_err(io::Error::other)?;
                let tls = ClientConnection::new(config(), name).map_err(io::Error::other)?;
                Some(Mutex::new(tls))
            }
            _ => None,
        };
        let out = Mutex::new(());
        Ok(Self { tcp, tls, out })
    }

    fn write(&self, data: &[u8]) -> io::Result<()> {
        let _order = self.out.lock().unwrap();
        let Some(tls) = &self.tls else {
            return (&self.tcp).write_all(data);
        };
        for part in data.chunks(16 << 10) {
            // Not held while the network is slow, or nothing could be read meanwhile
            let mut sealed = Vec::new();
            {
                let mut tls = tls.lock().unwrap();
                tls.writer().write_all(part)?;
                while tls.wants_write() {
                    tls.write_tls(&mut sealed)?;
                }
            }
            (&self.tcp).write_all(&sealed)?;
        }
        Ok(())
    }

    fn read(&self, out: &mut [u8]) -> io::Result<usize> {
        let Some(tls) = &self.tls else {
            return (&self.tcp).read(out);
        };
        let mut sealed = [0; 16 << 10];
        loop {
            match tls.lock().unwrap().reader().read(out) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                other => return other,
            }
            let count = (&self.tcp).read(&mut sealed)?;
            if count == 0 {
                return Ok(0);
            }
            let mut rest = &sealed[..count];
            let answers = {
                let mut tls = tls.lock().unwrap();
                while !rest.is_empty() {
                    tls.read_tls(&mut rest)?;
                    tls.process_new_packets().map_err(io::Error::other)?;
                }
                tls.wants_write()
            };
            // Parts of the handshake
            if answers {
                let _order = self.out.lock().unwrap();
                let mut sealed = Vec::new();
                {
                    let mut tls = tls.lock().unwrap();
                    while tls.wants_write() {
                        tls.write_tls(&mut sealed)?;
                    }
                }
                (&self.tcp).write_all(&sealed)?;
            }
        }
    }
}

fn config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    let config = CONFIG.get_or_init(|| {
        #[cfg_attr(not(test), expect(unused_mut))]
        let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        #[cfg(test)]
        roots.add(tests::certificate().0.clone()).unwrap();
        // The same as in `ureq`: a second library for this would add a megabyte or more
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let builder = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("ring has the default versions");
        Arc::new(builder.with_root_certificates(roots).with_no_client_auth())
    });
    config.clone()
}

/// Reads through a buffer, so that small frames do not cost a system call each
struct Input {
    line: Arc<Line>,
    buffer: Vec<u8>,
    range: std::ops::Range<usize>,
}

impl Input {
    fn new(line: Arc<Line>) -> Self {
        Self {
            line,
            buffer: vec![0; 16 << 10],
            range: 0..0,
        }
    }

    fn get<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut out = [0; N];
        self.read_exact(&mut out)?;
        Ok(out)
    }
}

impl Read for Input {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.range.is_empty() {
            self.range = 0..self.line.read(&mut self.buffer)?;
        }
        let count = out.len().min(self.range.len());
        let start = self.range.start;
        out[..count].copy_from_slice(&self.buffer[start..start + count]);
        self.range.start += count;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    use rustls::{ServerConfig, ServerConnection, StreamOwned};
    use std::net::TcpListener;

    /// Of a server that only these tests trust
    pub fn certificate() -> &'static (CertificateDer<'static>, Vec<u8>) {
        static MADE: OnceLock<(CertificateDer<'static>, Vec<u8>)> = OnceLock::new();
        MADE.get_or_init(|| {
            let made = rcgen::generate_simple_self_signed(["localhost".to_string()]).unwrap();
            (made.cert.der().clone(), made.signing_key.serialize_der())
        })
    }

    /// Sends back everything it gets, until the other side hangs up
    fn echo_server() -> Url {
        let (certificate, key) = certificate();
        let key = PrivateKeyDer::try_from(key.clone()).unwrap();
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.clone()], key)
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let tls = ServerConnection::new(Arc::new(config)).unwrap();
            let mut stream = StreamOwned::new(tls, listener.accept().unwrap().0);
            let mut buffer = vec![0; 32 << 10];
            while let Ok(count @ 1..) = stream.read(&mut buffer) {
                stream.write_all(&buffer[..count]).unwrap();
            }
        });
        Url::parse(&format!("wss://localhost:{port}/")).unwrap()
    }

    #[test]
    fn tls_reads_and_writes_at_the_same_time() {
        let line = Arc::new(Line::connect(&echo_server()).unwrap());
        // The handshake comes first, as with the request for a WebSocket
        line.write(b"x").unwrap();
        line.read(&mut [0; 1]).unwrap();
        // More than fits into the buffers of the system: the server stops reading when
        // nobody takes what it sends
        let data: Vec<u8> = (0..32usize << 20).map(|i| (i / 7) as u8).collect();
        let writer = {
            let (line, data) = (line.clone(), data.clone());
            std::thread::spawn(move || line.write(&data).unwrap())
        };
        let mut back = vec![0; data.len()];
        Input::new(line).read_exact(&mut back).unwrap();
        writer.join().unwrap();
        assert!(back == data);
    }

    #[test]
    fn tls_checks_the_name() {
        let mut url = echo_server();
        url.set_host(Some("127.0.0.1")).unwrap();
        let line = Line::connect(&url).unwrap();
        line.write(b"x").unwrap();
        let error = line.read(&mut [0; 1]).unwrap_err().to_string();
        assert!(error.contains("certificate"), "{error}");
    }

    /// Needs the network: `cargo test -p palmor --features http -- --ignored`
    #[test]
    #[ignore]
    fn tls_to_a_real_server() {
        let (tell, parts) = channel();
        let url = Url::parse("wss://example.com/").unwrap();
        let _socket = Socket::open(url, vec![], move |part| tell.send(part).unwrap());
        let Ok(Part::Failed(error)) = parts.recv() else {
            panic!("it is not a WebSocket server");
        };
        assert!(error.contains("HTTP/1.1"), "{error}");
    }
}
