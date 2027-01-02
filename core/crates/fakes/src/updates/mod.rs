//! Updates (#181): GitHub's list of releases as the update check asks for it,
//! on the loopback — never GitHub. It answers every path with the list it was
//! given, and keeps the paths it was asked.

use std::io::{self, BufRead as _, BufReader, Write as _};
use std::sync::Arc;

use crate::place::{self, Connection};
use crate::serve::{Log, Server};

/// The releases, served.
pub struct FakeReleases {
    server: Server,
    asked: Arc<Log<String>>,
}

impl FakeReleases {
    /// Serving `list`, GitHub's JSON of releases.
    pub fn start(list: String) -> io::Result<FakeReleases> {
        let asked = Arc::new(Log::new());
        let log = asked.clone();
        let server =
            Server::start(place::on_loopback()?, move |connection| answer(connection, &list, &log));
        Ok(FakeReleases { server, asked })
    }

    /// Its port on 127.0.0.1: what the app is handed (`OVERTERM_UPDATE_PORT`).
    pub fn port(&self) -> u16 {
        self.server.place().port().unwrap_or_default()
    }

    /// The paths asked, in order.
    pub fn asked(&self) -> Vec<String> {
        self.asked.all()
    }
}

fn answer(connection: Connection, list: &str, log: &Log<String>) {
    let Ok(mut out) = connection.try_clone() else { return };
    let mut reader = BufReader::new(connection);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    log.push(line.split(' ').nth(1).unwrap_or_default().to_owned());
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).map_or(true, |read| read == 0) || header.trim().is_empty()
        {
            break;
        }
    }
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        list.len()
    );
    let _ = out.write_all(head.as_bytes());
    let _ = out.write_all(list.as_bytes());
}
