//! A stand-in HTTP server on 127.0.0.1, at a port of its own: what each
//! request asked is kept, and the answer is the test's.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// One request as it came: its line, its headers, its body.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    pub line: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Asked {
    pub fn header(&self, name: &str) -> Option<&str> {
        let found = self.headers.iter().find(|(it, _)| it.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.as_str())
    }
}

pub struct Server {
    pub port: u16,
    pub asked: Arc<Mutex<Vec<Asked>>>,
    /// `/stream`'s second event waits for this.
    pub release: Arc<std::sync::atomic::AtomicBool>,
}

impl Server {
    /// `/missing` is a 404; anything else a 200 with JSON naming the path, and
    /// a header of its own. A request is answered and its connection closed.
    /// `/stream` is an event stream: one event, then a second once released,
    /// then its end.
    pub fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let release = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let kept = asked.clone();
        let released = release.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let kept = kept.clone();
                let released = released.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut request = Asked::default();
                    let _ = reader.read_line(&mut request.line);
                    request.line = request.line.trim_end().to_owned();
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some((name, value)) = line.trim_end().split_once(':') {
                            request.headers.push((name.to_owned(), value.trim().to_owned()));
                        }
                    }
                    let length: usize = request
                        .header("content-length")
                        .and_then(|it| it.parse().ok())
                        .unwrap_or(0);
                    let mut body = vec![0; length];
                    let _ = reader.read_exact(&mut body);
                    request.body = String::from_utf8_lossy(&body).into_owned();
                    let path = request.line.split(' ').nth(1).unwrap_or("/").to_owned();
                    let introspects = request.body.contains("IntrospectionQuery");
                    kept.lock().unwrap().push(request);
                    if path.starts_with("/stream") {
                        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(b"event: hello\ndata: one\n\n");
                        let _ = stream.flush();
                        for _ in 0..1000 {
                            if released.load(std::sync::atomic::Ordering::SeqCst) {
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                        let _ = stream.write_all(b"data: two\n\n");
                        return;
                    }
                    let (status, body) = if introspects {
                        ("200 OK", crate::graphql::tests::ANSWER.to_owned())
                    } else if path.starts_with("/missing") {
                        ("404 Not Found", "{\"error\":\"nothing here\"}".to_owned())
                    } else {
                        ("200 OK", format!("{{\"path\":\"{path}\",\"ok\":true}}"))
                    };
                    let answer = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nX-Stand-In: yes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(answer.as_bytes());
                });
            }
        });
        Server { port, asked, release }
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
}

/// A stand-in WebSocket server on 127.0.0.1: the handshake, `welcome`, then
/// every text message echoed as `echo: <text>`; what it heard told to the
/// test. One connection at a time.
pub fn websocket() -> (u16, std::sync::mpsc::Receiver<String>) {
    use overterm_api_script::websocket::{self, Decoder, Message};
    fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0x80 | opcode, payload.len() as u8];
        out.extend_from_slice(payload);
        out
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (seen, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut key = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("sec-websocket-key")
                {
                    key = value.trim().to_owned();
                }
            }
            let answer = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                websocket::accept(&key)
            );
            let _ = stream.write_all(answer.as_bytes());
            let _ = stream.write_all(&frame(0x1, b"welcome"));
            let mut decoder = Decoder::default();
            let mut buffer = [0; 4096];
            'reading: while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                decoder.feed(&buffer[..count]);
                while let Ok(Some(message)) = decoder.next_message() {
                    match message {
                        Message::Text(text) => {
                            let _ = seen.send(text.clone());
                            let reply = format!("echo: {text}");
                            let _ = stream.write_all(&frame(0x1, reply.as_bytes()));
                        }
                        Message::Close(code, _) => {
                            let _ = seen.send(format!("close {code}"));
                            break 'reading;
                        }
                        _ => {}
                    }
                }
            }
        }
    });
    (port, heard)
}
