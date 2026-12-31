//! An MCP server over Streamable HTTP, on the loopback (Swift's
//! `E2EMCPServer`): `echo` (`said <text>`), a resource and a prompt; `ask`,
//! which elicits a name before it answers, and `sample`, which asks for a
//! model's reply — each a request of the server's on the call's event stream,
//! answered once the client has answered it. Protected, it wants OAuth: the
//! authorization server is its own (metadata, registration, a code for any
//! sign-in, a token for the code), and nothing else answers without that
//! token. It keeps no session: every message answered alone.

use std::io::{self, Write as _};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::{Asked, id_of, read_with, respond, string_at};
use crate::place::{self, Connection};
use crate::serve::{Log, Server};

/// The token its authorization server gives.
pub const TOKEN: &str = "fake-mcp-token";

/// How long a call waits for the client's answer to the server's question.
const ANSWER_WAIT: Duration = Duration::from_secs(60);

pub struct FakeMcp {
    server: Server,
    inner: Arc<Inner>,
}

struct Inner {
    asked: Log<Asked>,
    /// The authorization requests' queries, as they came.
    sign_ins: Log<String>,
    /// The client's answers to the server's own requests: id as written, and
    /// the message.
    answers: Mutex<Vec<(String, String)>>,
    changed: Condvar,
    protected: bool,
    port: Mutex<u16>,
    count: AtomicU64,
}

impl FakeMcp {
    pub fn start() -> io::Result<FakeMcp> {
        FakeMcp::serving(false)
    }

    /// One that answers 401 without the token its own authorization server
    /// gives.
    pub fn protected() -> io::Result<FakeMcp> {
        FakeMcp::serving(true)
    }

    fn serving(protected: bool) -> io::Result<FakeMcp> {
        let inner = Arc::new(Inner {
            asked: Log::new(),
            sign_ins: Log::new(),
            answers: Mutex::default(),
            changed: Condvar::new(),
            protected,
            port: Mutex::new(0),
            count: AtomicU64::new(0),
        });
        let serving = inner.clone();
        let server = Server::start(place::on_loopback()?, move |connection| {
            serve(&serving, connection);
        });
        *inner.port.lock().unwrap_or_else(PoisonError::into_inner) =
            server.place().port().unwrap_or_default();
        Ok(FakeMcp { server, inner })
    }

    /// Where the app reaches it: `http://127.0.0.1:<port>/mcp`.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.server.place().port().unwrap_or_default())
    }

    /// The messages it was sent, in order: MCP's, and the sign-in's.
    pub fn asked(&self) -> Vec<Asked> {
        self.inner.asked.all()
    }

    /// The queries its authorization page was opened with.
    pub fn sign_ins(&self) -> Vec<String> {
        self.inner.sign_ins.all()
    }

    /// The client's answers to its own requests: id as written, and the
    /// message.
    pub fn answers(&self) -> Vec<(String, String)> {
        self.inner.answers.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Inner {
    fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn answer_to(&self, id: &str) -> Option<String> {
        let deadline = Instant::now() + ANSWER_WAIT;
        let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some((_, message)) = answers.iter().find(|(it, _)| it == id) {
                return Some(message.clone());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            answers = self.changed.wait_timeout(answers, left).ok()?.0;
        }
    }
}

/// Text as a JSON string's contents.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            it if (it as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", it as u32)),
            it => out.push(it),
        }
    }
    out
}

/// A query's or a form's value, `+` and percent-escapes read.
fn value_in(text: &str, name: &str) -> Option<String> {
    let pair = text.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then_some(value)
    })?;
    let bytes = pair.replace('+', " ").into_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes.get(at + 1..at + 3).and_then(|it| std::str::from_utf8(it).ok());
        match (bytes[at], hex.and_then(|it| u8::from_str_radix(it, 16).ok())) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn json(out: &mut Connection, status: &str, body: &str) {
    respond(out, status, "application/json", body);
}

fn serve(inner: &Inner, connection: Connection) {
    let Some((asked, authorization, mut out)) = read_with(connection) else { return };
    inner.asked.push(asked.clone());
    let base = inner.base();
    let (path, query) = asked.path.split_once('?').unwrap_or((&asked.path, ""));
    match (asked.method.as_str(), path) {
        ("GET", "/.well-known/oauth-protected-resource/mcp") => json(
            &mut out,
            "200 OK",
            &format!(r#"{{"resource":"{base}/mcp","authorization_servers":["{base}/auth"]}}"#),
        ),
        ("GET", "/.well-known/oauth-authorization-server/auth") => json(
            &mut out,
            "200 OK",
            &format!(
                r#"{{"issuer":"{base}/auth","authorization_endpoint":"{base}/auth/authorize","token_endpoint":"{base}/auth/token","registration_endpoint":"{base}/auth/register","code_challenge_methods_supported":["S256"]}}"#
            ),
        ),
        ("POST", "/auth/register") => {
            json(&mut out, "201 Created", r#"{"client_id":"fake-client"}"#);
        }
        ("GET", "/auth/authorize") => {
            inner.sign_ins.push(query.to_owned());
            let redirect = value_in(query, "redirect_uri").unwrap_or_default();
            let state = value_in(query, "state").unwrap_or_default();
            let location = format!("{redirect}?code=fake-code&state={state}");
            let head = format!(
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = out.write_all(head.as_bytes());
        }
        ("POST", "/auth/token") => {
            let body = &asked.body;
            let granted = value_in(body, "grant_type").as_deref() == Some("authorization_code")
                && value_in(body, "code").as_deref() == Some("fake-code")
                && value_in(body, "code_verifier").is_some_and(|it| !it.is_empty());
            if granted {
                let token = format!(
                    r#"{{"access_token":"{TOKEN}","token_type":"Bearer","expires_in":3600}}"#
                );
                json(&mut out, "200 OK", &token);
            } else {
                json(&mut out, "400 Bad Request", r#"{"error":"invalid_grant"}"#);
            }
        }
        ("POST", _) => {
            let signed = authorization.as_deref() == Some(&format!("Bearer {TOKEN}"));
            if inner.protected && !signed {
                let challenge = format!(
                    r#"Bearer resource_metadata="{base}/.well-known/oauth-protected-resource/mcp""#
                );
                let head = format!(
                    "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: {challenge}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = out.write_all(head.as_bytes());
                return;
            }
            mcp(inner, &asked, &mut out);
        }
        _ => respond(&mut out, "404 Not Found", "text/plain", ""),
    }
}

fn mcp(inner: &Inner, asked: &Asked, out: &mut Connection) {
    let body = &asked.body;
    let method = string_at(body, "method");
    let Some(id) = id_of(body) else {
        return respond(out, "202 Accepted", "text/plain", "");
    };
    let Some(method) = method else {
        // The client's answer to a request of ours.
        let mut answers = inner.answers.lock().unwrap_or_else(PoisonError::into_inner);
        answers.push((id, body.clone()));
        drop(answers);
        inner.changed.notify_all();
        return respond(out, "202 Accepted", "text/plain", "");
    };
    let result = match method.as_str() {
        "initialize" => r#"{"protocolVersion":"2025-06-18","capabilities":{"tools":{},"resources":{},"prompts":{},"logging":{}},"serverInfo":{"name":"fake-mcp","version":"1.0"}}"#.to_owned(),
        "tools/list" => concat!(
            r#"{"tools":["#,
            r#"{"name":"echo","description":"Says it back","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}},"#,
            r#"{"name":"ask","description":"Asks who you are","inputSchema":{"type":"object","properties":{}}},"#,
            r#"{"name":"sample","description":"Asks for a model's reply","inputSchema":{"type":"object","properties":{}}}"#,
            r#"]}"#
        )
        .to_owned(),
        "tools/call" => match string_at(body, "name").as_deref() {
            Some("ask") => {
                let asking = format!(
                    r#"{{"jsonrpc":"2.0","id":"e{}","method":"elicitation/create","params":{{"message":"Who are you?","requestedSchema":{{"type":"object","required":["name"],"properties":{{"name":{{"type":"string","title":"Name","minLength":2}}}}}}}}}}"#,
                    inner.count.fetch_add(1, Ordering::SeqCst)
                );
                return asking_back(inner, out, &id, &asking);
            }
            Some("sample") => {
                let asking = format!(
                    r#"{{"jsonrpc":"2.0","id":"s{}","method":"sampling/createMessage","params":{{"messages":[{{"role":"user","content":{{"type":"text","text":"Say hello"}}}}],"modelPreferences":{{"hints":[{{"name":"fake-model"}}]}},"maxTokens":20}}}}"#,
                    inner.count.fetch_add(1, Ordering::SeqCst)
                );
                return asking_back(inner, out, &id, &asking);
            }
            _ => {
                let text = string_at(body, "text").unwrap_or_default();
                format!(r#"{{"content":[{{"type":"text","text":"said {}"}}]}}"#, escaped(&text))
            }
        },
        "resources/list" => r#"{"resources":[{"uri":"note://one","name":"One"}]}"#.to_owned(),
        "resources/templates/list" => r#"{"resourceTemplates":[]}"#.to_owned(),
        "resources/read" => r#"{"contents":[{"uri":"note://one","text":"the first note"}]}"#.to_owned(),
        "prompts/list" => r#"{"prompts":[{"name":"greet","arguments":[{"name":"who","required":true}]}]}"#.to_owned(),
        _ => "{}".to_owned(),
    };
    json(out, "200 OK", &format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#));
}

/// A call answered on an event stream: the server's question first, its
/// result once the client has answered — the answer, as text.
fn asking_back(inner: &Inner, out: &mut Connection, id: &str, asking: &str) {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
    let _ = out.write_all(head.as_bytes());
    let _ = out.write_all(format!("data: {asking}\n\n").as_bytes());
    let _ = out.flush();
    let asked = id_of(asking).unwrap_or_default();
    let answer = inner.answer_to(&asked).unwrap_or_else(|| "no answer".to_owned());
    let result = format!(
        r#"{{"jsonrpc":"2.0","id":{id},"result":{{"content":[{{"type":"text","text":"{}"}}]}}}}"#,
        escaped(&answer)
    );
    let _ = out.write_all(format!("data: {result}\n\n").as_bytes());
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;

    fn post(fake: &FakeMcp, body: &str, token: Option<&str>) -> String {
        let address = fake.url().trim_start_matches("http://").replace("/mcp", "");
        let mut stream = std::net::TcpStream::connect(&address).unwrap();
        let authorization = token.map(|it| format!("Authorization: Bearer {it}\r\n"));
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: x\r\n{}Content-Length: {}\r\n\r\n{body}",
            authorization.unwrap_or_default(),
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        answer
    }

    #[test]
    fn a_call_is_answered_and_a_question_waits_for_the_client() {
        let fake = FakeMcp::start().unwrap();
        let call = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"echo","arguments":{"text":"hi"}}}"#;
        let answer = post(&fake, call, None);
        assert!(
            answer.ends_with(
                r#"{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"said hi"}]}}"#
            ),
            "{answer}"
        );
        let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert!(post(&fake, note, None).starts_with("HTTP/1.1 202"), "a notification is 202");

        // `ask`: the elicitation first, the answer once the client sends it.
        let asking = std::thread::spawn({
            let url = fake.url();
            move || {
                let address = url.trim_start_matches("http://").replace("/mcp", "");
                let mut stream = std::net::TcpStream::connect(&address).unwrap();
                let body = r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"ask","arguments":{}}}"#;
                let request = format!(
                    "POST /mcp HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(request.as_bytes()).unwrap();
                let mut answer = String::new();
                let _ = stream.read_to_string(&mut answer);
                answer
            }
        });
        let reply =
            r#"{"jsonrpc":"2.0","id":"e0","result":{"action":"accept","content":{"name":"Ada"}}}"#;
        let begun = Instant::now();
        while fake.asked().iter().filter(|it| it.body.contains("\"ask\"")).count() == 0 {
            assert!(begun.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(post(&fake, reply, None).starts_with("HTTP/1.1 202"));
        let streamed = asking.join().unwrap();
        assert!(streamed.contains(r#""method":"elicitation/create""#), "{streamed}");
        assert!(streamed.contains(r#"\"name\":\"Ada\""#), "{streamed}");
        assert_eq!(fake.answers()[0].0, "\"e0\"");
    }

    #[test]
    fn protected_it_wants_its_own_token() {
        let fake = FakeMcp::protected().unwrap();
        let initialize = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
        let refused = post(&fake, initialize, None);
        assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
        assert!(refused.contains("resource_metadata="), "{refused}");
        let answered = post(&fake, initialize, Some(TOKEN));
        assert!(answered.contains("fake-mcp"), "{answered}");
        assert_eq!(
            value_in("a=1&redirect_uri=http%3A%2F%2F127.0.0.1%3A9%2Fcallback", "redirect_uri")
                .as_deref(),
            Some("http://127.0.0.1:9/callback")
        );
    }
}
