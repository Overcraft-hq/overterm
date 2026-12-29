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
