//! A WebSocket server, as Swift's `FakeWebSocketServer` is: the handshake's
//! headers kept, every text message kept and echoed as it came, and `close`
//! answered by the server closing, code 4000, reason "bye". On the loopback.

use std::io::{self, BufRead as _, BufReader, Write as _};
use std::sync::Arc;

use base64::Engine as _;
use sha1::{Digest as _, Sha1};

use crate::place::{self, Connection};
use crate::serve::{Log, Server};

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// A handshake's headers, their names lowercased, in order.
pub type Headers = Vec<(String, String)>;

pub struct FakeWebSocket {
    server: Server,
    handshakes: Arc<Log<Headers>>,
    messages: Arc<Log<String>>,
    closes: Arc<Log<u16>>,
}

impl FakeWebSocket {
    pub fn start() -> io::Result<FakeWebSocket> {
        let handshakes = Arc::new(Log::new());
        let messages = Arc::new(Log::new());
        let closes = Arc::new(Log::new());
        let (shook, heard, closed) = (handshakes.clone(), messages.clone(), closes.clone());
        let server = Server::start(place::on_loopback()?, move |connection| {
            serve(connection, &shook, &heard, &closed);
        });
        Ok(FakeWebSocket { server, handshakes, messages, closes })
    }

    /// `ws://127.0.0.1:<port>`.
    pub fn url(&self) -> String {
        format!("ws://127.0.0.1:{}", self.server.place().port().unwrap_or_default())
    }

    /// Each handshake's headers, in order.
    pub fn handshakes(&self) -> Vec<Headers> {
        self.handshakes.all()
    }

    /// The text messages it was sent, `close` among them.
    pub fn messages(&self) -> Vec<String> {
        self.messages.all()
    }

    /// The codes of the closes clients sent.
    pub fn closes(&self) -> Vec<u16> {
        self.closes.all()
    }
}

/// The value of a handshake's `Sec-WebSocket-Accept` for `key`.
pub fn accept(key: &str) -> String {
    let mut hash = Sha1::new();
    hash.update(key.as_bytes());
    hash.update(GUID.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(hash.finalize())
}

fn serve(connection: Connection, shook: &Log<Headers>, heard: &Log<String>, closed: &Log<u16>) {
    let Ok(mut out) = connection.try_clone() else { return };
    let mut reader = BufReader::new(connection);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).map_or(true, |read| read == 0) || header.trim().is_empty()
        {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    let key = headers.iter().find(|(name, _)| name == "sec-websocket-key").map(|it| it.1.clone());
    shook.push(headers);
    let Some(key) = key else { return };
    let answer = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        accept(&key)
    );
    if out.write_all(answer.as_bytes()).is_err() {
        return;
    }
    while let Some((opcode, payload)) = read_frame(&mut reader) {
        match opcode {
            0x1 => {
                let text = String::from_utf8_lossy(&payload).into_owned();
                heard.push(text.clone());
                if text == "close" {
                    let mut body = 4000u16.to_be_bytes().to_vec();
                    body.extend_from_slice(b"bye");
                    let _ = out.write_all(&frame(0x8, &body));
                } else {
                    let _ = out.write_all(&frame(0x1, text.as_bytes()));
                }
            }
            0x8 => {
                let code = match payload.as_slice() {
                    [high, low, ..] => u16::from_be_bytes([*high, *low]),
                    _ => 1005,
                };
                closed.push(code);
                let _ = out.write_all(&frame(0x8, &payload[..payload.len().min(2)]));
                return;
            }
            0x9 => {
                let _ = out.write_all(&frame(0xA, &payload));
            }
            _ => {}
        }
    }
}

/// One frame a client sent, unmasked: its opcode and payload. None at its end.
fn read_frame(reader: &mut impl io::Read) -> Option<(u8, Vec<u8>)> {
    let mut head = [0; 2];
    reader.read_exact(&mut head).ok()?;
    let opcode = head[0] & 0x0F;
    let masked = head[1] & 0x80 != 0;
    let length = match head[1] & 0x7F {
        126 => {
            let mut more = [0; 2];
            reader.read_exact(&mut more).ok()?;
            u64::from(u16::from_be_bytes(more))
        }
        127 => {
            let mut more = [0; 8];
            reader.read_exact(&mut more).ok()?;
            u64::from_be_bytes(more)
        }
        short => u64::from(short),
    };
    let mut mask = [0; 4];
    if masked {
        reader.read_exact(&mut mask).ok()?;
    }
    let mut payload = vec![0; usize::try_from(length).ok().filter(|it| *it <= 1 << 20)?];
    reader.read_exact(&mut payload).ok()?;
    if masked {
        for (at, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask[at % 4];
        }
    }
    Some((opcode, payload))
}

/// A server's frame: whole, unmasked.
fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | opcode];
    match payload.len() {
        short @ 0..=125 => out.push(short as u8),
        medium @ 126..=0xFFFF => {
            out.push(126);
            out.extend_from_slice(&(medium as u16).to_be_bytes());
        }
        long => {
            out.push(127);
            out.extend_from_slice(&(long as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(payload);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn masked(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mask = [1, 2, 3, 4];
        let mut out = vec![0x80 | opcode, 0x80 | payload.len() as u8];
        out.extend_from_slice(&mask);
        out.extend(payload.iter().enumerate().map(|(at, byte)| byte ^ mask[at % 4]));
        out
    }

    #[test]
    fn it_echoes_keeps_and_closes() {
        let server = FakeWebSocket::start().unwrap();
        let address = server.url().trim_start_matches("ws://").to_owned();
        let mut stream = std::net::TcpStream::connect(&address).unwrap();
        stream
            .write_all(b"GET /chat HTTP/1.1\r\nHost: x\r\nX-Who: ada\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n")
            .unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        assert!(status.starts_with("HTTP/1.1 101"), "{status}");
        let mut accepted = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line.trim().is_empty() {
                break;
            }
            accepted.push_str(&line);
        }
        // RFC 6455's own example.
        assert!(accepted.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "{accepted}");
        stream.write_all(&masked(0x1, b"{\"hello\": \"ada\"}")).unwrap();
        assert_eq!(read_frame(&mut reader), Some((0x1, b"{\"hello\": \"ada\"}".to_vec())));
        stream.write_all(&masked(0x1, b"close")).unwrap();
        let (opcode, payload) = read_frame(&mut reader).unwrap();
        assert_eq!((opcode, &payload[..2], &payload[2..]), (0x8, &[0x0F, 0xA0][..], &b"bye"[..]));
        stream.write_all(&masked(0x8, &1000u16.to_be_bytes())).unwrap();
        let _ = read_frame(&mut reader);
        assert_eq!(server.handshakes()[0][1], ("x-who".to_owned(), "ada".to_owned()));
        assert_eq!(server.messages(), ["{\"hello\": \"ada\"}", "close"]);
        for _ in 0..100 {
            if !server.closes().is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(server.closes(), [1000]);
    }
}
