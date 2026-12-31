//! The API client's servers (#176): the Swift scenarios have an echo server,
//! gRPC with reflection, and MCP over stdio and Streamable HTTP
//! (`Sources/OvertermE2E/E2E*Server.swift`). Here: the echo server and MCP
//! over Streamable HTTP, on the loopback — never another address. The API
//! client's own tests start servers of their own (`overterm-api-script`'s
//! `tests/`).

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::sync::Arc;

mod mcp;

pub use mcp::{FakeMcp, TOKEN as MCP_TOKEN};

use crate::place::{self, Connection};
use crate::serve::{Log, Server};

/// One request a fake was sent: its method, path and body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub method: String,
    pub path: String,
    pub body: String,
}

/// The echo server: `/missing` is a 404, anything else a 200 with JSON naming
/// the method and the path. A request is answered and its connection closed.
pub struct FakeEcho {
    server: Server,
    asked: Arc<Log<Asked>>,
}

impl FakeEcho {
    pub fn start() -> io::Result<FakeEcho> {
        let asked = Arc::new(Log::new());
        let log = asked.clone();
        let server = Server::start(place::on_loopback()?, move |connection| {
            let Some((asked, mut out)) = read(connection) else { return };
            let (status, body) = if asked.path.starts_with("/missing") {
                ("404 Not Found", r#"{"error":"nothing here"}"#.to_owned())
            } else {
                (
                    "200 OK",
                    format!(r#"{{"method":"{}","path":"{}","ok":true}}"#, asked.method, asked.path),
                )
            };
            log.push(asked);
            respond(&mut out, status, "application/json", &body);
        });
        Ok(FakeEcho { server, asked })
    }

    /// `http://127.0.0.1:<port>`.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.server.place().port().unwrap_or_default())
    }

    /// What it was sent, in order.
    pub fn asked(&self) -> Vec<Asked> {
        self.asked.all()
    }
}

/// A JSON value's string at `key`, read without a JSON library: the fakes
/// keep to the standard library. Good for the plain strings these send.
pub(crate) fn string_at(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{key}\""))?;
    let rest = &text[at + key.len() + 2..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start().strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

/// The id of a JSON-RPC message, as written: a number or a string.
pub(crate) fn id_of(text: &str) -> Option<String> {
    let at = text.find("\"id\"")?;
    let rest = text[at + 4..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    Some(rest[..end].trim().to_owned())
}

/// The request on `connection`, and where to answer it.
fn read(connection: Connection) -> Option<(Asked, Connection)> {
    read_with(connection).map(|(asked, _, out)| (asked, out))
}

/// The request on `connection`, its `Authorization` header, and where to
/// answer it.
pub(crate) fn read_with(connection: Connection) -> Option<(Asked, Option<String>, Connection)> {
    let out = connection.try_clone().ok()?;
    let mut reader = BufReader::new(connection);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split(' ');
    let method = words.next().unwrap_or_default().to_owned();
    let path = words.next().unwrap_or_default().to_owned();
    let mut length = 0;
    let mut authorization = None;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).map_or(true, |read| read == 0) || header.trim().is_empty()
        {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("authorization")
        {
            authorization = Some(value.trim().to_owned());
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    let body = String::from_utf8_lossy(&body).into_owned();
    Some((Asked { method, path, body }, authorization, out))
}

pub(crate) fn respond(out: &mut Connection, status: &str, kind: &str, body: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = out.write_all(head.as_bytes());
    let _ = out.write_all(body.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_echo_server_answers_and_keeps_what_it_was_sent() {
        let echo = FakeEcho::start().unwrap();
        let address = echo.url().trim_start_matches("http://").to_owned();
        let mut stream = std::net::TcpStream::connect(&address).unwrap();
        stream.write_all(b"GET /users HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
        assert!(answer.ends_with(r#"{"method":"GET","path":"/users","ok":true}"#), "{answer}");
        assert_eq!(echo.asked()[0].path, "/users");
    }
}
