//! The API client's servers (#176): the Swift scenarios have an echo server,
//! gRPC with reflection, a WebSocket server, and MCP over stdio and
//! Streamable HTTP (`Sources/OvertermE2E/E2E*Server.swift`). Here: the echo
//! server (GraphQL and the previews' bodies among its answers), gRPC over
//! h2c, WebSockets and MCP over Streamable HTTP, on the loopback — never
//! another address. The API client's own tests start servers of their own
//! (`overterm-api-script`'s `tests/`).

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::sync::Arc;

mod grpc;
mod mcp;
mod websocket;

pub use grpc::FakeGrpc;
pub use mcp::{FakeMcp, TOKEN as MCP_TOKEN};
pub use websocket::{FakeWebSocket, Headers as WebSocketHeaders};

use crate::place::{self, Connection};
use crate::serve::{Log, Server};

/// One request a fake was sent: its method, path and body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub method: String,
    pub path: String,
    pub body: String,
}

/// What the echo server keeps of a request: what it asked, and its
/// `Authorization` header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Echoed {
    pub asked: Asked,
    pub authorization: Option<String>,
}

/// The echo server: `/missing` is a 404, anything else a 200 with JSON naming
/// the method and the path. `/graphql` is a GraphQL server — its schema by
/// introspection, and a query's answer naming Ada —, and `/e2e/picture`,
/// `/e2e/document` and `/e2e/blob` answer a PNG, a PDF and bytes of no kind.
/// A request is answered and its connection closed.
pub struct FakeEcho {
    server: Server,
    asked: Arc<Log<Echoed>>,
}

impl FakeEcho {
    pub fn start() -> io::Result<FakeEcho> {
        let asked = Arc::new(Log::new());
        let log = asked.clone();
        let server = Server::start(place::on_loopback()?, move |connection| {
            let Some((asked, authorization, mut out)) = read_with(connection) else { return };
            let (status, kind, body) = answer(&asked);
            log.push(Echoed { asked, authorization });
            respond_bytes(&mut out, status, kind, &body);
        });
        Ok(FakeEcho { server, asked })
    }

    /// `http://127.0.0.1:<port>`.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.server.place().port().unwrap_or_default())
    }

    /// What it was sent, in order.
    pub fn asked(&self) -> Vec<Asked> {
        self.asked.all().into_iter().map(|it| it.asked).collect()
    }

    /// What it was sent, with each request's `Authorization`.
    pub fn echoed(&self) -> Vec<Echoed> {
        self.asked.all()
    }
}

/// What the echo server answers `asked`: its status, type and body.
fn answer(asked: &Asked) -> (&'static str, &'static str, Vec<u8>) {
    let json = "application/json";
    let path = asked.path.split('?').next().unwrap_or_default();
    match path {
        "/graphql" if asked.body.contains("IntrospectionQuery") => {
            ("200 OK", json, GRAPHQL_SCHEMA.as_bytes().to_vec())
        }
        "/graphql" => ("200 OK", json, GRAPHQL_ANSWER.as_bytes().to_vec()),
        "/e2e/picture" => ("200 OK", "image/png", PNG.to_vec()),
        "/e2e/document" => ("200 OK", "application/pdf", PDF.as_bytes().to_vec()),
        "/e2e/blob" => ("200 OK", "application/octet-stream", BLOB.to_vec()),
        _ if path.starts_with("/missing") => {
            ("404 Not Found", json, br#"{"error":"nothing here"}"#.to_vec())
        }
        _ => {
            let body =
                format!(r#"{{"method":"{}","path":"{}","ok":true}}"#, asked.method, asked.path);
            ("200 OK", json, body.into_bytes())
        }
    }
}

/// The GraphQL server's schema, as introspection answers it: a user by id,
/// their name and posts.
pub const GRAPHQL_SCHEMA: &str = r#"{"data":{"__schema":{"queryType":{"name":"Query"},"mutationType":null,"subscriptionType":null,"types":[{"kind":"OBJECT","name":"Query","fields":[{"name":"user","args":[{"name":"id","type":{"kind":"SCALAR","name":"Int","ofType":null}}],"type":{"kind":"OBJECT","name":"User","ofType":null}}],"interfaces":[]},{"kind":"OBJECT","name":"User","fields":[{"name":"name","args":[],"type":{"kind":"SCALAR","name":"String","ofType":null}},{"name":"posts","args":[],"type":{"kind":"LIST","name":null,"ofType":{"kind":"OBJECT","name":"Post","ofType":null}}}],"interfaces":[]},{"kind":"OBJECT","name":"Post","fields":[{"name":"title","args":[],"type":{"kind":"SCALAR","name":"String","ofType":null}}],"interfaces":[]}]}}}"#;

/// A query's answer.
pub const GRAPHQL_ANSWER: &str =
    r#"{"data":{"user":{"name":"Ada","posts":[{"title":"Notes on the Analytical Engine"}]}}}"#;

/// A PNG of one pixel.
pub const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
    0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// A PDF of one empty page.
pub const PDF: &str = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n";

/// Bytes of no kind, not text.
pub const BLOB: &[u8] = &[0x00, 0x9F, 0x92, 0x96, 0x00, 0x01];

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
    respond_bytes(out, status, kind, body.as_bytes());
}

fn respond_bytes(out: &mut Connection, status: &str, kind: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = out.write_all(head.as_bytes());
    let _ = out.write_all(body);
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
