//! The API client's servers (#176): the Swift scenarios have an echo server,
//! gRPC with reflection, and MCP over stdio and Streamable HTTP
//! (`Sources/OvertermE2E/E2E*Server.swift`). Here: the echo server and MCP
//! over Streamable HTTP, on the loopback — never another address. The API
//! client's own tests start servers of their own (`overterm-api-script`'s
//! `tests/`).

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::sync::Arc;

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

/// An MCP server over Streamable HTTP: one tool, `echo` (`said <text>`), a
/// resource and a prompt. It keeps no session: every message answered alone.
pub struct FakeMcp {
    server: Server,
    asked: Arc<Log<Asked>>,
}

impl FakeMcp {
    pub fn start() -> io::Result<FakeMcp> {
        let asked = Arc::new(Log::new());
        let log = asked.clone();
        let server = Server::start(place::on_loopback()?, move |connection| {
            let Some((asked, mut out)) = read(connection) else { return };
            let reply = mcp_reply(&asked);
            log.push(asked);
            match reply {
                Some(reply) => respond(&mut out, "200 OK", "application/json", &reply),
                None => respond(&mut out, "202 Accepted", "text/plain", ""),
            }
        });
        Ok(FakeMcp { server, asked })
    }

    /// Where the app reaches it: `http://127.0.0.1:<port>/mcp`.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.server.place().port().unwrap_or_default())
    }

    /// The messages it was sent, in order.
    pub fn asked(&self) -> Vec<Asked> {
        self.asked.all()
    }
}

/// A JSON value's string at `key`, read without a JSON library: the fakes
/// keep to the standard library. Good for the plain strings these send.
fn string_at(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{key}\""))?;
    let rest = &text[at + key.len() + 2..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start().strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

/// The id of a JSON-RPC message, as written: a number or a string.
fn id_of(text: &str) -> Option<String> {
    let at = text.find("\"id\"")?;
    let rest = text[at + 4..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    Some(rest[..end].trim().to_owned())
}

fn mcp_reply(asked: &Asked) -> Option<String> {
    if asked.method != "POST" {
        return None;
    }
    let body = &asked.body;
    let id = id_of(body)?;
    let method = string_at(body, "method").unwrap_or_default();
    let result = match method.as_str() {
        "initialize" => r#"{"protocolVersion":"2025-06-18","capabilities":{"tools":{},"resources":{},"prompts":{}},"serverInfo":{"name":"fake-mcp","version":"1.0"}}"#.to_owned(),
        "tools/list" => r#"{"tools":[{"name":"echo","description":"Says it back","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}}]}"#.to_owned(),
        "tools/call" => {
            let text = string_at(body, "text").unwrap_or_default();
            format!(r#"{{"content":[{{"type":"text","text":"said {text}"}}]}}"#)
        }
        "resources/list" => r#"{"resources":[{"uri":"note://one","name":"One"}]}"#.to_owned(),
        "resources/templates/list" => r#"{"resourceTemplates":[]}"#.to_owned(),
        "resources/read" => r#"{"contents":[{"uri":"note://one","text":"the first note"}]}"#.to_owned(),
        "prompts/list" => r#"{"prompts":[{"name":"greet","arguments":[{"name":"who","required":true}]}]}"#.to_owned(),
        _ => "{}".to_owned(),
    };
    Some(format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#))
}

/// The request on `connection`, and where to answer it.
fn read(connection: Connection) -> Option<(Asked, Connection)> {
    let out = connection.try_clone().ok()?;
    let mut reader = BufReader::new(connection);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split(' ');
    let method = words.next().unwrap_or_default().to_owned();
    let path = words.next().unwrap_or_default().to_owned();
    let mut length = 0;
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
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    let body = String::from_utf8_lossy(&body).into_owned();
    Some((Asked { method, path, body }, out))
}

fn respond(out: &mut Connection, status: &str, kind: &str, body: &str) {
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
    fn a_json_rpc_message_is_read_for_its_reply() {
        let asked = Asked {
            method: "POST".into(),
            path: "/mcp".into(),
            body: r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hi"}}}"#.into(),
        };
        assert_eq!(
            mcp_reply(&asked).unwrap(),
            r#"{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"said hi"}]}}"#
        );
        let note = Asked {
            body: r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.into(),
            ..asked
        };
        assert!(mcp_reply(&note).is_none(), "a notification is answered 202");
    }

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
