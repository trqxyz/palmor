//! A small D-Bus client: enough to ask the desktop for dialogs, notifications and settings.
//!
//! Blocking, and one connection per conversation, so it belongs on a worker thread. A complete
//! D-Bus library would bring an async runtime and a hundred crates along.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// A larger message is a mistake or an attack: the desktop only sends us paths and settings
const MAX_MESSAGE: usize = 16 << 20;
/// Containers inside of containers. The specification allows 64.
const MAX_DEPTH: usize = 64;

/// A D-Bus value
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Byte(u8),
    Bool(bool),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    F64(f64),
    Str(String),
    Path(String),
    /// The signature of the items, which an empty array needs too
    Array(String, Vec<Arg>),
    Struct(Vec<Arg>),
    Entry(Box<(Arg, Arg)>),
    Variant(Box<Arg>),
}

impl From<&str> for Arg {
    fn from(text: &str) -> Self {
        // A zero would end the string early, and the bus closes the connection
        Arg::Str(text.replace('\0', ""))
    }
}

impl Arg {
    pub fn strings(items: &[&str]) -> Self {
        Arg::Array("s".into(), items.iter().map(|&s| s.into()).collect())
    }

    /// `a{sv}`
    pub fn options(items: Vec<(&str, Arg)>) -> Self {
        let entry = |(name, value): (&str, Arg)| {
            Arg::Entry(Box::new((name.into(), Arg::Variant(Box::new(value)))))
        };
        Arg::Array("{sv}".into(), items.into_iter().map(entry).collect())
    }

    /// Look up a name in `a{sv}`
    pub fn get(&self, name: &str) -> Option<&Arg> {
        let Arg::Array(_, items) = self else {
            return None;
        };
        items.iter().find_map(|item| match item {
            Arg::Entry(entry) if entry.0 == Arg::Str(name.into()) => Some(entry.1.plain()),
            _ => None,
        })
    }

    /// The value inside of any number of variants
    pub fn plain(&self) -> &Arg {
        match self {
            Arg::Variant(inner) => inner.plain(),
            other => other,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Arg::Str(s) | Arg::Path(s) => Some(s),
            _ => None,
        }
    }

    fn signature(&self, out: &mut String) {
        match self {
            Arg::Byte(_) => out.push('y'),
            Arg::Bool(_) => out.push('b'),
            Arg::I32(_) => out.push('i'),
            Arg::U32(_) => out.push('u'),
            Arg::I64(_) => out.push('x'),
            Arg::U64(_) => out.push('t'),
            Arg::F64(_) => out.push('d'),
            Arg::Str(_) => out.push('s'),
            Arg::Path(_) => out.push('o'),
            Arg::Array(item, _) => {
                out.push('a');
                out.push_str(item);
            }
            Arg::Struct(items) => {
                out.push('(');
                items.iter().for_each(|i| i.signature(out));
                out.push(')');
            }
            Arg::Entry(entry) => {
                out.push('{');
                entry.0.signature(out);
                entry.1.signature(out);
                out.push('}');
            }
            Arg::Variant(_) => out.push('v'),
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Arg::Byte(v) => out.push(*v),
            Arg::Bool(v) => Arg::U32(*v as u32).write(out),
            Arg::I32(v) => put(out, &v.to_le_bytes()),
            Arg::U32(v) => put(out, &v.to_le_bytes()),
            Arg::I64(v) => put(out, &v.to_le_bytes()),
            Arg::U64(v) => put(out, &v.to_le_bytes()),
            Arg::F64(v) => put(out, &v.to_le_bytes()),
            Arg::Str(v) | Arg::Path(v) => {
                put(out, &(v.len() as u32).to_le_bytes());
                out.extend_from_slice(v.as_bytes());
                out.push(0);
            }
            Arg::Array(item, items) => {
                put(out, &0u32.to_le_bytes());
                let length = out.len() - 4;
                // The space before the first item does not count
                pad(out, alignment(item.as_bytes()[0]));
                let start = out.len();
                items.iter().for_each(|i| i.write(out));
                let size = (out.len() - start) as u32;
                out[length..length + 4].copy_from_slice(&size.to_le_bytes());
            }
            Arg::Struct(items) => {
                pad(out, 8);
                items.iter().for_each(|i| i.write(out));
            }
            Arg::Entry(entry) => {
                pad(out, 8);
                entry.0.write(out);
                entry.1.write(out);
            }
            Arg::Variant(inner) => {
                write_signature(out, std::slice::from_ref(inner));
                inner.write(out);
            }
        }
    }
}

fn write_signature(out: &mut Vec<u8>, args: &[Arg]) {
    let mut signature = String::new();
    args.iter().for_each(|a| a.signature(&mut signature));
    out.push(signature.len() as u8);
    out.extend_from_slice(signature.as_bytes());
    out.push(0);
}

fn pad(out: &mut Vec<u8>, to: usize) {
    out.resize(out.len().next_multiple_of(to), 0);
}

/// A number, aligned to its own size
fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    pad(out, bytes.len());
    out.extend_from_slice(bytes);
}

fn alignment(kind: u8) -> usize {
    match kind {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

/// The first complete type of a signature, and the rest
fn split_type(signature: &str) -> Option<(&str, &str)> {
    let bytes = signature.as_bytes();
    let mut at = 0;
    while *bytes.get(at)? == b'a' {
        at += 1;
    }
    let mut open = 0usize;
    loop {
        match *bytes.get(at)? {
            b'(' | b'{' => open += 1,
            b')' | b'}' => open = open.checked_sub(1)?,
            _ => {}
        }
        at += 1;
        if open == 0 {
            return Some((signature.get(..at)?, signature.get(at..)?));
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    big_endian: bool,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let bytes = self.bytes.get(self.at..self.at.checked_add(count)?)?;
        self.at += count;
        Some(bytes)
    }

    fn align(&mut self, to: usize) {
        self.at = self.at.next_multiple_of(to);
    }

    fn number<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.align(N);
        let mut bytes: [u8; N] = self.take(N)?.try_into().ok()?;
        if self.big_endian {
            bytes.reverse();
        }
        Some(bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.number().map(u32::from_le_bytes)
    }

    fn text(&mut self, length: usize) -> Option<String> {
        let text = std::str::from_utf8(self.take(length)?).ok()?.to_string();
        self.take(1)?;
        Some(text)
    }

    /// Every value of a signature
    fn all(&mut self, mut signature: &str, depth: usize) -> Option<Vec<Arg>> {
        let mut out = Vec::new();
        while !signature.is_empty() {
            let (first, rest) = split_type(signature)?;
            out.push(self.value(first, depth)?);
            signature = rest;
        }
        Some(out)
    }

    fn value(&mut self, signature: &str, depth: usize) -> Option<Arg> {
        if depth > MAX_DEPTH {
            return None;
        }
        Some(match signature.as_bytes()[0] {
            b'y' => Arg::Byte(self.take(1)?[0]),
            b'b' => Arg::Bool(self.u32()? != 0),
            b'n' => Arg::I32(i16::from_le_bytes(self.number()?).into()),
            b'q' => Arg::U32(u16::from_le_bytes(self.number()?).into()),
            b'i' => Arg::I32(i32::from_le_bytes(self.number()?)),
            b'u' | b'h' => Arg::U32(self.u32()?),
            b'x' => Arg::I64(i64::from_le_bytes(self.number()?)),
            b't' => Arg::U64(u64::from_le_bytes(self.number()?)),
            b'd' => Arg::F64(f64::from_le_bytes(self.number()?)),
            b's' => {
                let length = self.u32()? as usize;
                Arg::Str(self.text(length)?)
            }
            b'o' => {
                let length = self.u32()? as usize;
                Arg::Path(self.text(length)?)
            }
            b'g' => {
                let length = self.take(1)?[0] as usize;
                Arg::Str(self.text(length)?)
            }
            b'v' => {
                let length = self.take(1)?[0] as usize;
                let inner = self.text(length)?;
                let (first, "") = split_type(&inner)? else {
                    return None;
                };
                Arg::Variant(Box::new(self.value(first, depth + 1)?))
            }
            b'a' => {
                let item = &signature[1..];
                let length = self.u32()? as usize;
                self.align(alignment(item.as_bytes()[0]));
                let end = self.at.checked_add(length)?;
                if end > self.bytes.len() {
                    return None;
                }
                let mut items = Vec::new();
                while self.at < end {
                    let start = self.at;
                    items.push(self.value(item, depth + 1)?);
                    // An empty struct would keep us here forever
                    if self.at == start {
                        return None;
                    }
                }
                if self.at != end {
                    return None;
                }
                Arg::Array(item.into(), items)
            }
            b'(' => {
                self.align(8);
                let inner = signature.get(1..signature.len() - 1)?;
                Arg::Struct(self.all(inner, depth + 1)?)
            }
            b'{' => {
                self.align(8);
                let inner = signature.get(1..signature.len() - 1)?;
                let mut pair = self.all(inner, depth + 1)?.into_iter();
                Arg::Entry(Box::new((pair.next()?, pair.next()?)))
            }
            _ => return None,
        })
    }
}

const CALL: u8 = 1;
const REPLY: u8 = 2;
const ERROR: u8 = 3;
const SIGNAL: u8 = 4;

#[derive(Debug, Default)]
pub struct Message {
    kind: u8,
    reply_to: u32,
    pub path: String,
    pub member: String,
    error: String,
    pub args: Vec<Arg>,
}

fn encode(serial: u32, to: [&str; 4], args: &[Arg]) -> Vec<u8> {
    let [destination, path, interface, member] = to;
    let mut body = Vec::new();
    args.iter().for_each(|a| a.write(&mut body));

    let mut out = vec![b'l', CALL, 0, 1];
    put(&mut out, &(body.len() as u32).to_le_bytes());
    put(&mut out, &serial.to_le_bytes());
    let field =
        |code: u8, value: Arg| Arg::Struct(vec![Arg::Byte(code), Arg::Variant(Box::new(value))]);
    let fields = vec![
        field(1, Arg::Path(path.into())),
        field(2, interface.into()),
        field(3, member.into()),
        field(6, destination.into()),
    ];
    let length = out.len();
    Arg::Array("(yv)".into(), fields).write(&mut out);
    if !args.is_empty() {
        // The signature of the body has a type of its own, `g`
        pad(&mut out, 8);
        out.extend_from_slice(&[8, 1, b'g', 0]);
        write_signature(&mut out, args);
        let size = (out.len() - length - 4) as u32;
        out[length..length + 4].copy_from_slice(&size.to_le_bytes());
    }
    pad(&mut out, 8);
    out.extend(body);
    out
}

fn decode(bytes: &[u8]) -> Option<Message> {
    let mut reader = Reader {
        bytes,
        at: 0,
        big_endian: bytes[0] == b'B',
    };
    let kind = reader.take(4)?[1];
    reader.take(8)?;
    let mut message = Message {
        kind,
        ..Message::default()
    };
    let mut signature = String::new();
    let Arg::Array(_, fields) = reader.value("a(yv)", 0)? else {
        return None;
    };
    for field in fields {
        let Arg::Struct(field) = field else {
            return None;
        };
        let [Arg::Byte(code), value] = &field[..] else {
            return None;
        };
        match (code, value.plain()) {
            (1, Arg::Path(path)) => message.path = path.clone(),
            (3, Arg::Str(member)) => message.member = member.clone(),
            (4, Arg::Str(error)) => message.error = error.clone(),
            (5, Arg::U32(serial)) => message.reply_to = *serial,
            (8, Arg::Str(text)) => signature = text.clone(),
            _ => {}
        }
    }
    reader.align(8);
    message.args = reader.all(&signature, 0)?;
    Some(message)
}

pub struct Connection {
    stream: UnixStream,
    serial: u32,
    /// Our address on the bus, like `:1.42`
    pub name: String,
    signals: VecDeque<Message>,
}

fn text(error: impl std::fmt::Display) -> String {
    format!("D-Bus: {error}")
}

/// Connect to the first address that works
fn connect() -> Result<UnixStream, String> {
    let addresses = std::env::var("DBUS_SESSION_BUS_ADDRESS")
        .ok()
        .or_else(|| {
            std::env::var("XDG_RUNTIME_DIR")
                .ok()
                .map(|dir| format!("unix:path={dir}/bus"))
        })
        .ok_or("there is no D-Bus session")?;
    let mut problem = text("no usable address");
    for address in addresses.split(';') {
        let Some(options) = address.strip_prefix("unix:") else {
            continue;
        };
        for (key, value) in options.split(',').filter_map(|o| o.split_once('=')) {
            let stream = match key {
                "path" => UnixStream::connect(value),
                #[cfg(target_os = "linux")]
                "abstract" => {
                    use std::os::linux::net::SocketAddrExt as _;
                    std::os::unix::net::SocketAddr::from_abstract_name(value)
                        .and_then(|address| UnixStream::connect_addr(&address))
                }
                _ => continue,
            };
            match stream {
                Ok(stream) => return Ok(stream),
                Err(error) => problem = text(error),
            }
        }
    }
    Err(problem)
}

impl Connection {
    /// `timeout`: how long to wait for each answer. `None` waits for as long as it takes.
    pub fn session(timeout: Option<Duration>) -> Result<Self, String> {
        let mut stream = connect()?;
        stream.set_read_timeout(timeout).map_err(text)?;
        stream.set_write_timeout(timeout).map_err(text)?;
        // The bus knows from the socket who we are, so the name of the user can stay empty
        stream
            .write_all(b"\0AUTH EXTERNAL\r\nDATA\r\n")
            .map_err(text)?;
        for expected in ["DATA", "OK"] {
            let mut line = Vec::new();
            while !line.ends_with(b"\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).map_err(text)?;
                line.push(byte[0]);
                if line.len() > 512 {
                    return Err(text("this is not a message bus"));
                }
            }
            if !line.starts_with(expected.as_bytes()) {
                return Err(text("the bus does not let us in"));
            }
        }
        stream.write_all(b"BEGIN\r\n").map_err(text)?;
        let mut bus = Self {
            stream,
            serial: 0,
            name: String::new(),
            signals: VecDeque::new(),
        };
        let hello = bus.call(BUS, "Hello", &[])?;
        bus.name = hello
            .first()
            .and_then(Arg::as_str)
            .unwrap_or_default()
            .into();
        Ok(bus)
    }

    /// `to`: the destination, the path and the interface
    pub fn call(&mut self, to: [&str; 3], member: &str, args: &[Arg]) -> Result<Vec<Arg>, String> {
        self.serial += 1;
        let serial = self.serial;
        let message = encode(serial, [to[0], to[1], to[2], member], args);
        self.stream.write_all(&message).map_err(text)?;
        loop {
            let message = self.receive()?;
            match message.kind {
                REPLY if message.reply_to == serial => return Ok(message.args),
                ERROR if message.reply_to == serial => {
                    let detail = message.args.first().and_then(Arg::as_str);
                    return Err(text(detail.unwrap_or(&message.error)));
                }
                SIGNAL => self.signals.push_back(message),
                _ => {}
            }
        }
    }

    /// Receive signals that match the rule from now on
    pub fn subscribe(&mut self, rule: &str) -> Result<(), String> {
        self.call(BUS, "AddMatch", &[rule.into()]).map(|_| ())
    }

    pub fn next_signal(&mut self) -> Result<Message, String> {
        loop {
            if let Some(signal) = self.signals.pop_front() {
                return Ok(signal);
            }
            let message = self.receive()?;
            if message.kind == SIGNAL {
                return Ok(message);
            }
        }
    }

    /// Wait for signals for as long as it takes
    pub fn wait_forever(&mut self) -> Result<(), String> {
        self.stream.set_read_timeout(None).map_err(text)
    }

    fn receive(&mut self) -> Result<Message, String> {
        let mut bytes = vec![0; 16];
        self.stream.read_exact(&mut bytes).map_err(text)?;
        let mut reader = Reader {
            bytes: &bytes,
            at: 4,
            big_endian: bytes[0] == b'B',
        };
        let mut number = || reader.u32().unwrap_or(u32::MAX) as usize;
        let (body, _, fields) = (number(), number(), number());
        let total = fields
            .checked_add(16)
            .map(|n| n.next_multiple_of(8))
            .and_then(|n| n.checked_add(body))
            .filter(|&n| n <= MAX_MESSAGE)
            .ok_or_else(|| text("a message is too large"))?;
        bytes.resize(total, 0);
        self.stream.read_exact(&mut bytes[16..]).map_err(text)?;
        decode(&bytes).ok_or_else(|| text("a message is broken"))
    }
}

const BUS: [&str; 3] = [
    "org.freedesktop.DBus",
    "/org/freedesktop/DBus",
    "org.freedesktop.DBus",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_a_round_trip() {
        let args = vec![
            Arg::Byte(7),
            "text".into(),
            Arg::Bool(true),
            Arg::I32(-5),
            Arg::F64(1.5),
            Arg::strings(&["a", "", "long enough to need more space"]),
            Arg::Array("(sa(us))".into(), vec![]),
            Arg::options(vec![
                ("multiple", Arg::Bool(false)),
                (
                    "filters",
                    Arg::Array(
                        "(us)".into(),
                        vec![Arg::Struct(vec![Arg::U32(0), "*.png".into()])],
                    ),
                ),
            ]),
            Arg::U64(u64::MAX),
        ];
        let bytes = encode(
            3,
            ["org.example", "/org/example", "org.example.I", "Do"],
            &args,
        );
        let message = decode(&bytes).unwrap();
        assert_eq!(message.member, "Do");
        assert_eq!(message.path, "/org/example");
        assert_eq!(message.args, args);
        assert_eq!(message.args[7].get("multiple"), Some(&Arg::Bool(false)));
    }

    #[test]
    fn broken_messages_are_refused() {
        let args = [Arg::options(vec![("name", Arg::strings(&["x", "y"]))])];
        let bytes = encode(1, ["a.b", "/a", "a.b", "C"], &args);
        for end in 12..bytes.len() {
            assert!(decode(&bytes[..end]).is_none(), "cut at {end}");
        }
        for at in 0..bytes.len() {
            let mut bytes = bytes.clone();
            bytes[at] ^= 0xff;
            let _ = decode(&bytes); // must not panic
        }
        assert_eq!(split_type("a(sa{sv})u"), Some(("a(sa{sv})", "u")));
        assert_eq!(split_type("(s"), None);
        assert_eq!(split_type(")"), None);
    }
}
