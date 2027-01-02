//! A server on 127.0.0.1 that stands for a cluster's, and keeps what it was asked.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// Answers every request with an empty object, or as it is told to. Its thread ends with
/// the test's process.
pub(crate) struct Server {
    pub address: SocketAddr,
    kept: Arc<Mutex<Kept>>,
}

struct Kept {
    asked: Vec<String>,
    says: String,
}

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let says = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}".into();
        let kept = Arc::new(Mutex::new(Kept { asked: Vec::new(), says }));
        let keeps = kept.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let keeps = keeps.clone();
                std::thread::spawn(move || answer(stream, &keeps));
            }
        });
        Self { address, kept }
    }

    /// Every request there was, as `GET /version`.
    pub fn asked(&self) -> Vec<String> {
        self.kept.lock().unwrap().asked.clone()
    }

    /// Its answer from now on, word for word.
    pub fn says(&self, answer: &str) {
        self.kept.lock().unwrap().says = answer.into();
    }
}

/// As many as come over one connection: the proxy keeps it.
fn answer(stream: TcpStream, kept: &Mutex<Kept>) -> Option<()> {
    let mut reader = BufReader::new(stream);
    loop {
        let mut length = 0;
        let mut first = String::new();
        reader.read_line(&mut first).ok().filter(|read| *read > 0)?;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).ok()?;
            let line = line.trim().to_ascii_lowercase();
            if line.is_empty() {
                break;
            }
            if let Some(said) = line.strip_prefix("content-length:") {
                length = said.trim().parse().ok()?;
            }
        }
        std::io::copy(&mut reader.by_ref().take(length), &mut std::io::sink()).ok()?;
        let says = {
            let mut kept = kept.lock().unwrap();
            kept.asked.push(first.rsplit_once(' ')?.0.to_owned());
            kept.says.clone()
        };
        reader.get_mut().write_all(says.as_bytes()).ok()?;
    }
}
