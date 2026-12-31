//! `WebSocket`, `EventSource` and bodies that arrive in parts, against a small server.

use base64::Engine;
use blitz_test_harness::Harness;
use palmor::{App, PalmorDocument, Permissions, Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// Answers every connection in a thread of its own. What happened on them comes out of the
/// receiver.
fn server() -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (log, seen) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let log = log.clone();
            std::thread::spawn(move || answer(stream.unwrap(), log));
        }
    });
    (port, seen)
}

fn answer(mut out: TcpStream, log: Sender<String>) {
    let mut input = BufReader::new(out.try_clone().unwrap());
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if input.read_line(&mut head).unwrap() == 0 {
            return;
        }
    }
    let header = |name: &str| {
        let start = head.to_lowercase().find(&format!("\n{name}: "))? + name.len() + 3;
        Some(head[start..].lines().next()?.to_string())
    };
    let path = head.split(' ').nth(1).unwrap();
    let pause = || std::thread::sleep(Duration::from_millis(30));
    match path {
        "/parts" => {
            write!(out, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
            // The euro sign is cut in two
            for part in [&b"one "[..], b"\xe2\x82", b"\xac two"] {
                write!(out, "{:x}\r\n", part.len()).unwrap();
                out.write_all(part).unwrap();
                out.write_all(b"\r\n").unwrap();
                pause();
            }
            out.write_all(b"0\r\n\r\n").unwrap();
        }
        "/endless" => {
            write!(out, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n").unwrap();
            while out.write_all(&[b'x'; 1000]).is_ok() {
                std::thread::sleep(Duration::from_millis(2));
            }
            log.send("nobody listens".into()).unwrap();
        }
        "/events" => {
            let last = header("last-event-id").unwrap_or_default();
            write!(out, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n: hello\r\nretry: 20\n\ndata: a{last}\nda").unwrap();
            pause();
            write!(out, "ta: b\nid: 7\n\nevent: own\ndata:c\r\n\r\ndata: lost").unwrap();
        }
        "/socket" => {
            let key = header("sec-websocket-key").unwrap() + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
            let hash = sha1_smol::Sha1::from(key).digest().bytes();
            let accept = base64::engine::general_purpose::STANDARD.encode(hash);
            write!(out, "HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\nSec-WebSocket-Protocol: chat\r\n\r\n").unwrap();
            // A message in two parts with a question in between
            out.write_all(b"\x01\x02he\x89\x01?\x80\x03llo").unwrap();
            while let Some((kind, body)) = frame(&mut input) {
                match kind {
                    8 => {
                        let code = u16::from_be_bytes([body[0], body[1]]);
                        let reason = String::from_utf8_lossy(&body[2..]);
                        log.send(format!("closed {code} {reason}")).unwrap();
                        out.write_all(&[0x88, 2, body[0], body[1]]).unwrap();
                        return;
                    }
                    10 => log
                        .send(format!("pong {}", String::from_utf8_lossy(&body)))
                        .unwrap(),
                    1 if body == b"leave" => {
                        out.write_all(b"\x88\x05\x0f\xa1bye").unwrap();
                        frame(&mut input);
                        return;
                    }
                    1 if body == b"drop" => return,
                    _ => {
                        let mut echo = vec![0x80 | kind, 127];
                        echo.extend((body.len() as u64).to_be_bytes());
                        echo.extend(body);
                        out.write_all(&echo).unwrap();
                    }
                }
            }
            log.send("gone".into()).unwrap();
        }
        _ => write!(out, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").unwrap(),
    }
}

/// A frame of a client. Nothing when the connection ended.
fn frame(input: &mut impl Read) -> Option<(u8, Vec<u8>)> {
    let mut head = [0; 2];
    input.read_exact(&mut head).ok()?;
    assert!(
        head[0] & 0x80 != 0 && head[1] & 0x80 != 0,
        "whole and masked"
    );
    let length = match head[1] & 0x7F {
        126 => {
            let mut length = [0; 2];
            input.read_exact(&mut length).ok()?;
            u16::from_be_bytes(length) as usize
        }
        127 => {
            let mut length = [0; 8];
            input.read_exact(&mut length).ok()?;
            u64::from_be_bytes(length) as usize
        }
        length => length as usize,
    };
    let mut key = [0; 4];
    input.read_exact(&mut key).ok()?;
    let mut body = vec![0; length];
    input.read_exact(&mut body).ok()?;
    for (byte, key) in body.iter_mut().zip(key.iter().cycle()) {
        *byte ^= key;
    }
    Some((head[0] & 0x0F, body))
}

struct Page {
    harness: Harness<PalmorDocument>,
    seen: Receiver<String>,
}

impl Page {
    fn new() -> Self {
        let (port, seen) = server();
        let app = App::new("dev.palmor.test")
            .html("<p></p>")
            .permissions(Permissions::none().network(&format!("ws://127.0.0.1:{port}")));
        let harness = Harness::wrap(app.into_document());
        let mut page = Self { harness, seen };
        page.run(&format!("globalThis.log = []; globalThis.server = '127.0.0.1:{port}'; globalThis.own = (e) => (log.push(e.type + (e.data !== undefined ? ' ' + e.data : '') + (e.type === 'close' ? ` ${{e.code}} ${{e.reason}} ${{e.wasClean}}` : '')), 0)"));
        page
    }
    fn run(&mut self, code: &str) {
        self.harness.doc.eval(&format!("{code}; 0")).unwrap();
    }
    /// Wait until the expression has this value
    #[track_caller]
    fn becomes(&mut self, code: &str, expected: Value) {
        let start = Instant::now();
        loop {
            self.harness.tick(0.002);
            let now = self.harness.doc.eval(code);
            if now.as_ref() == Ok(&expected) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "{code}: {now:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    #[track_caller]
    fn server_saw(&self, what: &str) {
        let seen = self.seen.recv_timeout(Duration::from_secs(10));
        assert_eq!(seen.as_deref(), Ok(what));
    }
}

#[test]
fn socket_talks() {
    let mut p = Page::new();
    p.run("globalThis.s = new WebSocket(`ws://${server}/socket`, ['chat', 'other']); s.onopen = own; s.onmessage = own; s.onclose = own; log.push(s.readyState)");
    p.becomes(
        "[log, s.readyState, s.protocol, s.bufferedAmount]",
        json!([[0, "open", "message hello"], 1, "chat", 0]),
    );
    p.server_saw("pong ?");
    // All three ways to write a length
    p.run("log.length = 0; s.onmessage = (e) => log.push(e.data.length); for (const n of [125, 126, 70000]) s.send('ы'.repeat(n))");
    p.becomes("log", json!([125, 126, 70000]));
    p.run("log.length = 0; s.binaryType = 'arraybuffer'; s.onmessage = (e) => log.push([...new Uint8Array(e.data)]); s.send(new Uint8Array([1, 2, 255]).subarray(1)); s.send(new Blob(['a'])); s.send('')");
    p.becomes("log", json!([[2, 255], [97], []]));
    p.run("log.length = 0; s.close(3001, 'пока'); log.push(s.readyState); s.send('late')");
    p.server_saw("closed 3001 пока");
    p.becomes(
        "[log, s.readyState, s.bufferedAmount]",
        json!([[2, "close 3001  true"], 3, 4]),
    );
}

#[test]
fn socket_ends() {
    let mut p = Page::new();
    p.run("globalThis.open = (path, first) => { log.length = 0; const s = new WebSocket(`ws://${server}${path}`, first && 'chat'); for (const k of ['onerror', 'onclose']) s[k] = own; s.onopen = () => first && s.send(first); return s; }");
    p.run("open('/socket', 'leave')");
    p.becomes("log", json!(["close 4001 bye true"]));
    p.run("open('/socket', 'drop')");
    p.becomes("log", json!(["close 1006  false"]));
    p.run("open('/nothing')");
    p.becomes("log", json!(["error", "close 1006  false"]));
    // The server chose a protocol that nobody asked for
    p.run("open('/socket')");
    p.becomes("log", json!(["error", "close 1006  false"]));
    p.run("open('/socket', 'x').close()");
    p.becomes("log", json!(["error", "close 1006  false"]));
    // Another server is not allowed
    p.run("log.length = 0; const other = new WebSocket('wss://example.com/'); other.onerror = own; other.onclose = own");
    p.becomes("log", json!(["error", "close 1006  false"]));
}

#[test]
fn socket_ends_with_the_page() {
    let mut p = Page::new();
    p.run("globalThis.s = new WebSocket(`ws://${server}/socket`, 'chat'); s.onmessage = own");
    p.becomes("log", json!(["message hello"]));
    p.server_saw("pong ?");
    let Page { harness, seen } = p;
    drop(harness);
    assert_eq!(
        seen.recv_timeout(Duration::from_secs(10)).as_deref(),
        Ok("gone")
    );
}

#[test]
fn bodies_arrive_in_parts() {
    let mut p = Page::new();
    p.run("(async () => { const r = await fetch(`http://${server}/parts`); log.push(r.bodyUsed); for await (const part of r.body.pipeThrough(new TextDecoderStream())) log.push(part); log.push(r.bodyUsed); })()");
    p.becomes("log", json!([false, "one ", "€ two", true]));
    p.run("log.length = 0; (async () => { const r = await fetch(`http://${server}/parts`), copy = r.clone(); log.push(await r.text(), await copy.text(), await r.text().catch((e) => e.name)); })()");
    p.becomes("log", json!(["one € two", "one € two", "TypeError"]));
    // Both ways to stop
    p.run("log.length = 0; (async () => { const r = await fetch(`http://${server}/endless`), reader = r.body.getReader(); log.push((await reader.read()).value.length > 0); await reader.cancel(); log.push((await reader.read()).done); })()");
    p.becomes("log", json!([true, true]));
    p.server_saw("nobody listens");
    p.run("log.length = 0; (async () => { const stop = new AbortController(), r = await fetch(`http://${server}/endless`, { signal: stop.signal }); setTimeout(() => stop.abort(), 5); await r.text().catch((e) => log.push(e.name)); })()");
    p.becomes("log", json!(["AbortError"]));
    p.server_saw("nobody listens");
}

#[test]
fn event_source() {
    let mut p = Page::new();
    p.run("globalThis.s = new EventSource(`http://${server}/events`); for (const k of ['open', 'message', 'own', 'error']) s.addEventListener(k, (e) => log.length < 8 && own(e))");
    // Connects again and says what it has seen
    let round = |last: &str| {
        [
            "open".into(),
            format!("message a{last}\nb"),
            "own c".into(),
            "error".into(),
        ]
    };
    p.becomes("log", json!([round(""), round("7")].concat()));
    p.run("s.close(); log.length = 0; const t = new EventSource(`http://${server}/nothing`); t.onerror = () => log.push(t.readyState)");
    p.becomes("[log, s.readyState]", json!([[2], 2]));
}
