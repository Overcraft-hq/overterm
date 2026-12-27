//! One WebSocket (Swift's `APIWebSocketConnection`): the handshake with the
//! plan's headers over `overterm-net`, then every message that comes told as
//! it comes, text frames sent, a server's pings answered, pings sent when
//! the request asks for them. Nothing of what goes over it is logged.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use overterm_api::protobuf::base64;
use overterm_api::response::Options;
use overterm_api::websocket::WebSocketPlan;
use overterm_net::{Cancel, Limits, Method, Net, Request, UpgradedWriter};
use sha1::{Digest, Sha1};

use crate::client::target;

/// The largest message taken, as Swift's task takes.
pub const LARGEST_MESSAGE: usize = 16 << 20;
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The handshake answered: the subprotocol the server picked, its
    /// status and headers (`Name: value`).
    Opened { subprotocol: Option<String>, status: u16, headers: Vec<String> },
    /// A text frame; a binary one with its size, and its text if it is UTF-8.
    Received { text: String, bytes: Option<usize> },
    /// Closed by either side: the close code and reason.
    Closed { code: u16, reason: String },
    /// Never opened, or broken: why.
    Failed(String),
}

// MARK: Frames (RFC 6455 §5)

pub const TEXT: u8 = 0x1;
pub const BINARY: u8 = 0x2;
pub const CLOSE: u8 = 0x8;
pub const PING: u8 = 0x9;
pub const PONG: u8 = 0xA;

/// One frame as a client sends it: final, masked with `mask`.
pub fn frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut out = vec![0x80 | opcode];
    match payload.len() {
        n if n < 126 => out.push(0x80 | n as u8),
        n if n <= 0xFFFF => {
            out.push(0x80 | 126);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            out.push(0x80 | 127);
            out.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(&mask);
    out.extend(payload.iter().enumerate().map(|(at, byte)| byte ^ mask[at % 4]));
    out
}

/// What the server sent, a whole message at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong,
    Close(u16, String),
}

/// A frame read: final, opcode, payload, bytes it took.
type Frame = (bool, u8, Vec<u8>, usize);

/// Frames read from bytes as they come, fragments put together.
#[derive(Default)]
pub struct Decoder {
    buffer: Vec<u8>,
    fragments: Vec<u8>,
    fragment_kind: Option<u8>,
}

impl Decoder {
    pub fn feed(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// The next whole message, `Ok(None)` until more comes; an error for a
    /// frame no server may send.
    pub fn next_message(&mut self) -> Result<Option<Message>, String> {
        loop {
            let Some((fin, opcode, payload, used)) = self.frame()? else { return Ok(None) };
            self.buffer.drain(..used);
            match opcode {
                PING => return Ok(Some(Message::Ping(payload))),
                PONG => return Ok(Some(Message::Pong)),
                CLOSE => {
                    let code = if payload.len() >= 2 {
                        u16::from_be_bytes([payload[0], payload[1]])
                    } else {
                        1005
                    };
                    let reason =
                        String::from_utf8_lossy(payload.get(2..).unwrap_or_default()).into_owned();
                    return Ok(Some(Message::Close(code, reason)));
                }
                TEXT | BINARY | 0x0 => {
                    let kind = if opcode == 0 {
                        self.fragment_kind
                            .ok_or("A continuation frame came with nothing to continue.")?
                    } else {
                        if self.fragment_kind.is_some() {
                            return Err("A new message began before the last one ended.".into());
                        }
                        opcode
                    };
                    self.fragments.extend_from_slice(&payload);
                    if self.fragments.len() > LARGEST_MESSAGE {
                        return Err(format!(
                            "A message larger than {} MB came.",
                            LARGEST_MESSAGE >> 20
                        ));
                    }
                    if !fin {
                        self.fragment_kind = Some(kind);
                        continue;
                    }
                    self.fragment_kind = None;
                    let whole = std::mem::take(&mut self.fragments);
                    return Ok(Some(if kind == TEXT {
                        Message::Text(String::from_utf8_lossy(&whole).into_owned())
                    } else {
                        Message::Binary(whole)
                    }));
                }
                other => return Err(format!("A frame of an unknown kind ({other}) came.")),
            }
        }
    }

    /// The first frame in the buffer, whole: final, opcode, payload, bytes used.
    fn frame(&self) -> Result<Option<Frame>, String> {
        let bytes = &self.buffer;
        if bytes.len() < 2 {
            return Ok(None);
        }
        let fin = bytes[0] & 0x80 != 0;
        let opcode = bytes[0] & 0x0F;
        let masked = bytes[1] & 0x80 != 0;
        let (length, mut at) = match bytes[1] & 0x7F {
            126 => {
                let Some(raw) = bytes.get(2..4) else { return Ok(None) };
                (u16::from_be_bytes([raw[0], raw[1]]) as usize, 4)
            }
            127 => {
                let Some(raw) = bytes.get(2..10) else { return Ok(None) };
                let mut array = [0; 8];
                array.copy_from_slice(raw);
                let length = u64::from_be_bytes(array);
                if length > LARGEST_MESSAGE as u64 {
                    return Err(format!(
                        "A message larger than {} MB came.",
                        LARGEST_MESSAGE >> 20
                    ));
                }
                (length as usize, 10)
            }
            short => (short as usize, 2),
        };
        let mask = if masked {
            let Some(raw) = bytes.get(at..at + 4) else { return Ok(None) };
            at += 4;
            Some([raw[0], raw[1], raw[2], raw[3]])
        } else {
            None
        };
        let Some(payload) = bytes.get(at..at + length) else { return Ok(None) };
        let payload = match mask {
            Some(mask) => payload.iter().enumerate().map(|(i, byte)| byte ^ mask[i % 4]).collect(),
            None => payload.to_vec(),
        };
        Ok(Some((fin, opcode, payload, at + length)))
    }
}

/// `Sec-WebSocket-Accept` for a key (RFC 6455 §4.2.2).
pub fn accept(key: &str) -> String {
    let mut hash = Sha1::new();
    hash.update(key.as_bytes());
    hash.update(GUID.as_bytes());
    base64(&hash.finalize())
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    // A mask or a key: only fresh, never secret; zeroes if the system says no.
    let _ = getrandom::fill(&mut bytes);
    bytes
}

// MARK: The connection

/// An open WebSocket: send text, close; what comes is told to the callback.
pub struct Socket {
    /// The network's threads, kept while the socket is open: they carry it.
    _net: Net,
    writer: Mutex<UpgradedWriter>,
    cancel: Cancel,
    ended: Arc<AtomicBool>,
    tell: Arc<dyn Fn(Event) + Send + Sync>,
}

impl Socket {
    /// Sends one text frame.
    pub fn send(&self, text: &str) -> Result<(), String> {
        if self.ended.load(Ordering::SeqCst) {
            return Err("Not connected.".into());
        }
        let mut writer = self.writer.lock().map_err(|_| "Not connected.".to_owned())?;
        writer.write_blocking(frame(TEXT, text.as_bytes(), random())).map_err(|it| it.to_string())
    }

    /// Closes it, normally: 1000.
    pub fn close(&self) {
        if let Ok(mut writer) = self.writer.lock() {
            let _ = writer.write_blocking(frame(CLOSE, &1000u16.to_be_bytes(), random()));
        }
        if !self.ended.swap(true, Ordering::SeqCst) {
            (self.tell)(Event::Closed { code: 1000, reason: "Disconnected".into() });
        }
        self.cancel.cancel();
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Opens `plan`'s socket; `on_event` hears how it went, from a thread of the
/// socket's own. The handshake has the request's timeout; once open, it stays
/// open however quiet it is.
pub fn connect(
    net: &Net,
    plan: &WebSocketPlan,
    options: &Options,
    user_agent: &str,
    on_event: impl Fn(Event) + Send + Sync + 'static,
) -> Result<Socket, String> {
    let tell: Arc<dyn Fn(Event) + Send + Sync> = Arc::new(on_event);
    let http = plan.url.replacen("wss:", "https:", 1).replacen("ws:", "http:", 1);
    let place = target(&http, options)?;
    let transport = net.transport(place.address, place.host_header).limits(Limits {
        body: LARGEST_MESSAGE,
        timeout: Duration::from_secs_f64(options.timeout.max(0.001)),
    });
    let key = base64(&random::<16>());
    let mut request = Request::new(Method::GET, place.path)
        .header("Upgrade", "websocket")
        .header("Connection", "Upgrade")
        .header("Sec-WebSocket-Key", key.clone())
        .header("Sec-WebSocket-Version", "13");
    let mut protocols: Vec<String> = Vec::new();
    for (name, value) in &plan.headers {
        if name.eq_ignore_ascii_case("Sec-WebSocket-Protocol") {
            protocols.extend(
                value.split(',').map(str::trim).filter(|it| !it.is_empty()).map(str::to_owned),
            );
            continue;
        }
        request = request.header(name.clone(), value.clone());
    }
    if !protocols.is_empty() {
        request = request.header("Sec-WebSocket-Protocol", protocols.join(", "));
    }
    if !plan.headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("user-agent")) {
        request = request.header("User-Agent", user_agent.to_owned());
    }
    let cancel = Cancel::new();
    let upgraded = transport.upgrade_blocking(request, &cancel).map_err(|error| match error {
        overterm_net::Error::NotUpgraded { status } => format!(
            "The server answered the handshake {status} {}.",
            overterm_api::response::status_text(status)
        ),
        overterm_net::Error::TimedOut => {
            format!(
                "No answer to the handshake within {} s — the request's timeout.",
                options.timeout as i64
            )
        }
        other => other.to_string(),
    })?;
    let header = |name: &str| {
        upgraded
            .headers
            .iter()
            .find(|(it, _)| it.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    if header("Sec-WebSocket-Accept").as_deref() != Some(accept(&key).as_str()) {
        return Err("The server's handshake answer doesn't accept this key.".into());
    }
    let opened = Event::Opened {
        subprotocol: header("Sec-WebSocket-Protocol"),
        status: 101,
        headers: upgraded.headers.iter().map(|(name, value)| format!("{name}: {value}")).collect(),
    };
    let (mut reader, writer) = upgraded.split();
    let ended = Arc::new(AtomicBool::new(false));
    tell(opened);
    let socket = Socket {
        _net: net.clone(),
        writer: Mutex::new(writer.clone()),
        cancel: cancel.clone(),
        ended: ended.clone(),
        tell: tell.clone(),
    };

    // Reading: every message told, a ping answered, the end told once.
    {
        let (tell, ended, mut writer) = (tell.clone(), ended.clone(), writer.clone());
        thread::spawn(move || {
            let mut decoder = Decoder::default();
            let finish = |event: Event| {
                if !ended.swap(true, Ordering::SeqCst) {
                    tell(event);
                }
            };
            loop {
                match reader.read_blocking() {
                    None => {
                        finish(Event::Closed { code: 1006, reason: String::new() });
                        return;
                    }
                    Some(Err(error)) => {
                        finish(Event::Failed(error.to_string()));
                        return;
                    }
                    Some(Ok(bytes)) => decoder.feed(&bytes),
                }
                loop {
                    match decoder.next_message() {
                        Ok(None) => break,
                        Ok(Some(Message::Text(text))) => {
                            if !ended.load(Ordering::SeqCst) {
                                tell(Event::Received { text, bytes: None });
                            }
                        }
                        Ok(Some(Message::Binary(data))) => {
                            if !ended.load(Ordering::SeqCst) {
                                let text = String::from_utf8(data.clone()).unwrap_or_default();
                                tell(Event::Received { text, bytes: Some(data.len()) });
                            }
                        }
                        Ok(Some(Message::Ping(payload))) => {
                            let _ = writer.write_blocking(frame(PONG, &payload, random()));
                        }
                        Ok(Some(Message::Pong)) => {}
                        Ok(Some(Message::Close(code, reason))) => {
                            let _ =
                                writer.write_blocking(frame(CLOSE, &code.to_be_bytes(), random()));
                            finish(Event::Closed { code, reason });
                            reader.close();
                            return;
                        }
                        Err(why) => {
                            finish(Event::Failed(why));
                            reader.close();
                            return;
                        }
                    }
                }
            }
        });
    }

    // Pinging, when the request asks for it.
    if let Some(every) = plan.keep_alive.filter(|it| *it > 0.0) {
        let (ended, mut writer) = (ended.clone(), writer);
        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_secs_f64(every));
                if ended.load(Ordering::SeqCst)
                    || writer.write_blocking(frame(PING, b"", random())).is_err()
                {
                    return;
                }
            }
        });
    }
    Ok(socket)
}
