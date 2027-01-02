//! What the inspector asks of the person, against a stand-in MCP server on
//! 127.0.0.1 that asks back over Streamable HTTP's event streams: a tool's
//! flat arguments as a form, an elicitation's form checked and answered, a
//! sampling request answered by hand, the roots offered only once added, the
//! logging level; and a server that wants OAuth, signed in through an
//! authorization server of the test's own — an isolated run's browser
//! fetches its page —, the token only in the store, signed out.

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use gpui::TestAppContext;
use overterm_api::mcp_oauth::{self, Store};
use serde_json::{Value, json};

use super::Stage;
use crate::mcp::{State, Status, Tab};

struct Taken {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

fn take(stream: &mut TcpStream) -> Option<Taken> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    let end = loop {
        if let Some(end) = buffer.windows(4).position(|it| it == b"\r\n\r\n") {
            break end;
        }
        let count = stream.read(&mut chunk).ok()?;
        if count == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..count]);
    };
    let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, path) = (first.next()?.to_owned(), first.next()?.to_owned());
    let headers: HashMap<String, String> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_owned()))
        .collect();
    let length: usize = headers.get("content-length").and_then(|it| it.parse().ok()).unwrap_or(0);
    let mut body = buffer[end + 4..].to_vec();
    while body.len() < length {
        let count = stream.read(&mut chunk).ok()?;
        if count == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..count]);
    }
    Some(Taken { method, path, headers, body: String::from_utf8_lossy(&body).into_owned() })
}

fn respond(stream: &mut TcpStream, status: u16, headers: &[(&str, &str)], body: &str) {
    let mut head = format!("HTTP/1.1 {status} X\r\n");
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()));
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

fn json_reply(stream: &mut TcpStream, status: u16, value: &Value) {
    respond(stream, status, &[("Content-Type", "application/json")], &value.to_string());
}

fn form(body: &str) -> HashMap<String, String> {
    body.split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| {
            let decode =
                |text: &str| overterm_api::import::percent_decode(&text.replace('+', " ")).unwrap();
            (decode(k), decode(v))
        })
        .collect()
}

#[derive(Default)]
struct Kept {
    /// The client's answers to the server's requests, by id.
    answers: HashMap<String, Value>,
    /// Every message the client sent.
    seen: Vec<Value>,
    authorizations: Vec<String>,
    clients: HashMap<String, String>,
    codes: HashMap<String, (String, String)>,
    tokens: Vec<String>,
    registered: bool,
    pkce: Option<String>,
    resource: Option<String>,
}

struct Shared {
    kept: Mutex<Kept>,
    changed: Condvar,
    port: Mutex<u16>,
    protected: bool,
}

impl Shared {
    fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port.lock().unwrap())
    }

    fn answer_to(&self, id: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut kept = self.kept.lock().unwrap();
        loop {
            if let Some(answer) = kept.answers.get(id) {
                return answer.clone();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Value::Null;
            }
            kept = self.changed.wait_timeout(kept, left).unwrap().0;
        }
    }
}

/// A tool call answered after a request of the server's own: both on one
/// event stream, the second once the client has answered the first.
fn asking(stream: &mut TcpStream, shared: &Shared, call: &Value, asked: Value) {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(format!("data: {asked}\n\n").as_bytes());
    let _ = stream.flush();
    let answer = shared.answer_to(asked["id"].as_str().unwrap_or_default());
    let text = answer.to_string();
    let result = json!({"jsonrpc": "2.0", "id": call["id"], "result": {"content": [{"type": "text", "text": text}]}});
    let _ = stream.write_all(format!("data: {result}\n\n").as_bytes());
}

fn mcp(stream: &mut TcpStream, shared: &Shared, taken: &Taken) {
    let Ok(message) = serde_json::from_str::<Value>(&taken.body) else {
        return respond(stream, 202, &[], "");
    };
    let mut kept = shared.kept.lock().unwrap();
    kept.seen.push(message.clone());
    if message.get("method").is_none()
        && let Some(id) = message["id"].as_str()
    {
        let answer =
            if message["error"].is_null() { message["result"].clone() } else { message.clone() };
        kept.answers.insert(id.to_owned(), answer);
        drop(kept);
        shared.changed.notify_all();
        return respond(stream, 202, &[], "");
    }
    drop(kept);
    let Some(id) = message.get("id").cloned() else { return respond(stream, 202, &[], "") };
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {"tools": {}, "logging": {}},
            "serverInfo": {"name": "asking", "version": "1.0"}
        }),
        "tools/list" => json!({"tools": [
            {"name": "ask", "inputSchema": {"type": "object", "required": ["name"], "properties": {
                "name": {"type": "string", "description": "Who"},
                "loud": {"type": "boolean"},
                "mode": {"enum": ["soft", "hard"]}}}},
            {"name": "sample", "inputSchema": {"type": "object"}},
            {"name": "roots", "inputSchema": {"type": "object"}},
            {"name": "echo", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}}
        ]}),
        "tools/call" => {
            let asked = match params["name"].as_str().unwrap_or_default() {
                "ask" => {
                    json!({"jsonrpc": "2.0", "id": "e1", "method": "elicitation/create", "params": {
                    "message": "Who are you?",
                    "requestedSchema": {"type": "object", "required": ["name"], "properties": {
                        "name": {"type": "string", "title": "Name", "minLength": 2},
                        "age": {"type": "integer", "minimum": 0},
                        "size": {"type": "string", "enum": ["s", "l"], "default": "s"}}}}})
                }
                "sample" => {
                    json!({"jsonrpc": "2.0", "id": "s1", "method": "sampling/createMessage", "params": {
                    "messages": [{"role": "user", "content": {"type": "text", "text": "Say hi"}}],
                    "modelPreferences": {"hints": [{"name": "fake-model"}]}, "maxTokens": 20}})
                }
                "roots" => {
                    let id = format!("r{}", shared.kept.lock().unwrap().seen.len());
                    json!({"jsonrpc": "2.0", "id": id, "method": "roots/list"})
                }
                _ => {
                    let text = format!(
                        "said {}",
                        params["arguments"]["text"].as_str().unwrap_or_default()
                    );
                    let result = json!({"content": [{"type": "text", "text": text}]});
                    let reply = json!({"jsonrpc": "2.0", "id": id, "result": result});
                    return json_reply(stream, 200, &reply);
                }
            };
            return asking(stream, shared, &message, asked);
        }
        _ => json!({}),
    };
    json_reply(stream, 200, &json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn serve(stream: &mut TcpStream, shared: &Shared) {
    let Some(taken) = take(stream) else { return };
    let base = shared.base();
    let issuer = format!("{base}/auth");
    let (path, query) = taken.path.split_once('?').unwrap_or((&taken.path, ""));
    match (taken.method.as_str(), path) {
        ("GET", "/.well-known/oauth-protected-resource/mcp") => json_reply(
            stream,
            200,
            &json!({"resource": format!("{base}/mcp"), "authorization_servers": [issuer]}),
        ),
        ("GET", "/.well-known/oauth-authorization-server/auth") => json_reply(
            stream,
            200,
            &json!({
                "issuer": issuer, "authorization_endpoint": format!("{base}/auth/authorize"),
                "token_endpoint": format!("{base}/auth/token"),
                "registration_endpoint": format!("{base}/auth/register"),
                "code_challenge_methods_supported": ["S256"]}),
        ),
        ("POST", "/auth/register") => {
            let body: Value = serde_json::from_str(&taken.body).unwrap_or_default();
            let redirect = body["redirect_uris"][0].as_str().unwrap_or_default().to_owned();
            let mut kept = shared.kept.lock().unwrap();
            kept.registered = true;
            kept.clients.insert("client-1".into(), redirect.clone());
            drop(kept);
            json_reply(stream, 201, &json!({"client_id": "client-1", "redirect_uris": [redirect]}));
        }
        ("GET", "/auth/authorize") => {
            let query = form(query);
            let redirect = query.get("redirect_uri").cloned().unwrap_or_default();
            let mut kept = shared.kept.lock().unwrap();
            kept.pkce = query.get("code_challenge_method").cloned();
            kept.resource = query.get("resource").cloned();
            let challenge = query.get("code_challenge").cloned().unwrap_or_default();
            kept.codes.insert("code-1".into(), (redirect.clone(), challenge));
            drop(kept);
            let state = query.get("state").cloned().unwrap_or_default();
            let location = format!("{redirect}?code=code-1&state={state}");
            respond(stream, 302, &[("Location", &location)], "");
        }
        ("POST", "/auth/token") => {
            let form = form(&taken.body);
            let mut kept = shared.kept.lock().unwrap();
            let code = form.get("code").cloned().unwrap_or_default();
            let granted = kept.codes.remove(&code).is_some_and(|(redirect, challenge)| {
                Some(&redirect) == form.get("redirect_uri")
                    && mcp_oauth::challenge_for(&form["code_verifier"]) == challenge
            });
            if !granted {
                drop(kept);
                return json_reply(stream, 400, &json!({"error": "invalid_grant"}));
            }
            kept.tokens.push("at-1".into());
            drop(kept);
            json_reply(
                stream,
                200,
                &json!({"access_token": "at-1", "token_type": "Bearer", "expires_in": 3600}),
            );
        }
        ("POST", "/mcp") => {
            let token = taken.headers.get("authorization").cloned().unwrap_or_default();
            let mut kept = shared.kept.lock().unwrap();
            kept.authorizations.push(token.clone());
            let valid = token
                .strip_prefix("Bearer ")
                .is_some_and(|it| kept.tokens.iter().any(|kept| kept == it));
            drop(kept);
            if shared.protected && !valid {
                let challenge = format!(
                    r#"Bearer resource_metadata="{base}/.well-known/oauth-protected-resource/mcp""#
                );
                return respond(stream, 401, &[("WWW-Authenticate", &challenge)], "unauthorized");
            }
            mcp(stream, shared, &taken);
        }
        _ => respond(stream, 404, &[], ""),
    }
}

fn start(protected: bool) -> Arc<Shared> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let shared = Arc::new(Shared {
        kept: Mutex::default(),
        changed: Condvar::new(),
        port: Mutex::new(listener.local_addr().unwrap().port()),
        protected,
    });
    let serving = shared.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let shared = serving.clone();
            std::thread::spawn(move || serve(&mut stream, &shared));
        }
    });
    shared
}

fn connected(stage: &mut Stage, shared: &Shared) {
    let config = json!({"mcpServers": {"asking": {"type": "http", "url": format!("{}/mcp", shared.base())}}});
    std::fs::write(stage.path(".mcp.json"), config.to_string()).unwrap();
    stage.shown();
    stage.until("listed", |it| it.cx.update(|_, cx| !it.hub.read(cx).mcp.servers.is_empty()));
    stage.press("mcp server 0");
}

fn state(stage: &mut Stage) -> Option<State> {
    stage.cx.update(|_, cx| {
        let hub = stage.hub.read(cx);
        let id = hub.mcp.selected.clone()?;
        Some(hub.mcp.state(&id))
    })
}

fn outcome(stage: &mut Stage) -> Option<String> {
    stage.cx.update(|_, cx| {
        let shown = &stage.hub.read(cx).mcp.shown;
        let value = &shown.outcome.as_ref()?.value;
        value["content"][0]["text"].as_str().map(str::to_owned)
    })
}

fn call(stage: &mut Stage, tool: usize, arguments: &str) {
    let name = stage.cx.update(|_, cx| stage.hub.read(cx).mcp.shown.tools[tool].name.clone());
    let page = stage.page();
    let view = stage.cx.update(|_, cx| page.read(cx).mcp_view.clone().unwrap());
    stage.cx.update(|window, cx| {
        view.update(cx, |it, cx| it.pick_tool(&name, window, cx));
        let editor = view.read(cx).arguments.clone();
        editor.update(cx, |it, cx| it.set_text(arguments, window, cx));
        view.update(cx, |it, cx| it.call_tool(cx));
    });
}

fn waiting(stage: &mut Stage, method: &str) -> bool {
    stage.cx.update(|_, cx| {
        let hub = stage.hub.read(cx);
        hub.mcp.request().is_some_and(|it| it.method == method && it.status == Status::Waiting)
    })
}

#[gpui::test]
fn a_flat_tools_arguments_are_a_form(cx: &mut TestAppContext) {
    let shared = start(false);
    let mut stage = Stage::new(cx);
    connected(&mut stage, &shared);
    stage.until("listed", |it| it.cx.update(|_, cx| it.hub.read(cx).mcp.shown.tools.len() == 4));
    stage.press("mcp item 0");
    let page = stage.page();
    let view = stage.cx.update(|_, cx| page.read(cx).mcp_view.clone().unwrap());
    let names = stage.cx.update(|_, cx| {
        let form = view.read(cx).form.as_ref().expect("a form");
        form.fields.iter().map(|(it, typed)| (it.name.clone(), typed.is_some())).collect::<Vec<_>>()
    });
    assert_eq!(
        names,
        [("name".to_owned(), true), ("loud".to_owned(), false), ("mode".to_owned(), false)]
    );
    // A field typed is the arguments' JSON.
    stage.cx.update(|_, cx| {
        let field = view.read(cx).form.as_ref().unwrap().fields[0].1.clone().unwrap();
        field.update(cx, |it, cx| it.insert("Ada", cx));
    });
    stage.cx.run_until_parked();
    let text = stage.cx.update(|_, cx| view.read(cx).arguments.read(cx).text().to_string());
    let arguments: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(arguments["name"], "Ada");
    // The JSON is a click away, then back to the form.
    stage.press("mcp arguments json");
    assert!(stage.cx.update(|_, cx| view.read(cx).shows_json));
    stage.press("mcp arguments json");
    assert!(!stage.cx.update(|_, cx| view.read(cx).shows_json));
    // A flat schema with nothing in it keeps the editor.
    stage.press("mcp item 1");
    assert!(stage.cx.update(|_, cx| view.read(cx).form.is_none()));
}

#[gpui::test]
fn a_servers_requests_are_answered_by_the_person(cx: &mut TestAppContext) {
    let shared = start(false);
    let mut stage = Stage::new(cx);
    connected(&mut stage, &shared);
    stage.until("connected", |it| state(it) == Some(State::Connected));
    stage.until("listed", |it| it.cx.update(|_, cx| it.hub.read(cx).mcp.shown.tools.len() == 4));
    let page = stage.page();
    let view = stage.cx.update(|_, cx| page.read(cx).mcp_view.clone().unwrap());

    // No root is offered unless one is added.
    call(&mut stage, 2, "{}");
    stage.until("roots answered", |it| outcome(it).is_some());
    assert_eq!(outcome(&mut stage).unwrap(), r#"{"roots":[]}"#);
    let checkout = stage.path("");
    let root = overterm_api_script::mcp::Root::folder(&checkout);
    stage.cx.update(|_, cx| stage.hub.update(cx, |it, cx| it.add_mcp_root(root.clone(), cx)));
    let told = |shared: &Shared| {
        shared
            .kept
            .lock()
            .unwrap()
            .seen
            .iter()
            .any(|it| it["method"] == "notifications/roots/list_changed")
    };
    stage.until("told the roots changed", |_| told(&shared));
    call(&mut stage, 2, "{}");
    stage.until("roots answered again", |it| outcome(it).is_some_and(|it| it.contains(&root.uri)));

    // An elicitation waits in From Server, its schema a form, defaults in.
    call(&mut stage, 0, r#"{"name": "x"}"#);
    stage.until("the elicitation waits", |it| waiting(it, "elicitation/create"));
    let tab = stage.cx.update(|_, cx| stage.hub.read(cx).mcp.tab);
    assert_eq!(tab, Tab::Server);
    let (message, size) = stage.cx.update(|_, cx| {
        let elicit = view.read(cx).elicit.as_ref().expect("its form");
        (elicit.form.message.clone(), elicit.values.get("size").cloned())
    });
    assert_eq!((message.as_str(), size), ("Who are you?", Some(json!("s"))));
    // Accept checks the form first, sending nothing.
    stage.press("mcp elicit accept");
    let problems = stage.cx.update(|_, cx| stage.hub.read(cx).mcp.elicitation_problems.clone());
    assert_eq!(problems, ["“Name” is required."]);
    assert!(!shared.kept.lock().unwrap().answers.contains_key("e1"));
    stage.cx.update(|_, cx| {
        let elicit = view.read(cx).elicit.as_ref().unwrap();
        let (name, age) = (elicit.fields["name"].clone(), elicit.fields["age"].clone());
        name.update(cx, |it, cx| it.insert("Ada", cx));
        age.update(cx, |it, cx| it.insert("36", cx));
    });
    stage.press("mcp elicit accept");
    stage.until("the answer reached the server", |it| {
        outcome(it).is_some_and(|it| it.contains("accept"))
    });
    let answer = shared.kept.lock().unwrap().answers["e1"].clone();
    assert_eq!(
        answer,
        json!({"action": "accept", "content": {"name": "Ada", "age": 36, "size": "s"}})
    );
    let answered =
        stage.cx.update(|_, cx| {
            stage.hub.read(cx).mcp.server_requests().iter().any(|it| {
                it.method == "elicitation/create" && matches!(it.status, Status::Answered(_))
            })
        });
    assert!(answered, "the request says it was answered");

    // A sampling request: its model from the server's hint, the reply by hand.
    call(&mut stage, 1, "{}");
    stage.until("the sampling waits", |it| waiting(it, "sampling/createMessage"));
    let model = stage.cx.update(|_, cx| {
        view.read(cx).sampling.as_ref().expect("its form").model.read(cx).text().to_owned()
    });
    assert_eq!(model, "fake-model");
    stage.cx.update(|_, cx| {
        let text = view.read(cx).sampling.as_ref().unwrap().text.clone();
        text.update(cx, |it, cx| it.insert("Hi!", cx));
    });
    stage.press("mcp sampling reply");
    stage.until("the reply reached the server", |it| {
        outcome(it).is_some_and(|it| it.contains("Hi!"))
    });
    let reply = shared.kept.lock().unwrap().answers["s1"].clone();
    assert_eq!(reply["model"], "fake-model");
    assert_eq!(reply["content"]["text"], "Hi!");
    assert_eq!(stage.cx.update(|_, cx| stage.hub.read(cx).mcp.waiting()), 0, "nothing waits");

    // Logging offered: its level can be set.
    assert!(stage.cx.update(|_, cx| stage.hub.read(cx).mcp.shown.logs_offered));
    stage.cx.update(|_, cx| stage.hub.update(cx, |it, cx| it.set_mcp_log_level("debug", cx)));
    stage.until("the level set", |_| {
        shared
            .kept
            .lock()
            .unwrap()
            .seen
            .iter()
            .any(|it| it["method"] == "logging/setLevel" && it["params"]["level"] == "debug")
    });
}

#[gpui::test]
fn a_server_that_wants_oauth_is_signed_in_to(cx: &mut TestAppContext) {
    let shared = start(true);
    let mut stage = Stage::new(cx);
    connected(&mut stage, &shared);
    stage.until("a sign-in wanted", |it| matches!(state(it), Some(State::SignIn(_))));

    stage.press("mcp sign in");
    stage.until("signed in, connected", |it| state(it) == Some(State::Connected));
    let kept = shared.kept.lock().unwrap();
    assert!(kept.registered, "registered itself");
    assert_eq!(kept.pkce.as_deref(), Some("S256"));
    assert_eq!(kept.resource.as_deref(), Some(format!("{}/mcp", shared.base()).as_str()));
    assert!(kept.authorizations.iter().any(|it| it == "Bearer at-1"));
    drop(kept);
    let id = stage.cx.update(|_, cx| stage.hub.read(cx).mcp.selected.clone().unwrap());
    let said = stage.cx.update(|_, cx| stage.hub.read(cx).mcp.auth_summary.get(&id).cloned());
    let said = said.expect("its sign-in said");
    assert!(said.starts_with(&format!("Signed in with OAuth at {}/auth", shared.base())), "{said}");
    // The token is in the store, not in the log nor in Overterm's files.
    let store = Store { secrets: stage.secrets.clone() };
    assert_eq!(store.tokens(&id).map(|it| it.access_token).as_deref(), Some("at-1"));
    let logged = stage.cx.update(|_, cx| stage.hub.read(cx).mcp.logs.get(&id).cloned());
    assert!(!logged.unwrap_or_default().iter().any(|(_, text)| text.contains("at-1")));
    let support = stage.cx.update(|_, cx| {
        stage.hub.read(cx).platform.folders().path(overterm_platform::Folder::Support).to_owned()
    });
    for file in walk(&support) {
        let text = std::fs::read(&file).unwrap_or_default();
        assert!(!String::from_utf8_lossy(&text).contains("at-1"), "{}", file.display());
    }

    // Sign Out forgets it.
    stage.press("mcp sign out");
    assert_eq!(store.tokens(&id), None);
    assert_eq!(state(&mut stage), Some(State::Idle));
}

fn walk(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}
