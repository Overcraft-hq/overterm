//! The MCP client against servers of the test's own, nothing leaving the
//! machine: a stdio one (a shell script answering a line a request, the
//! Swift tests' own), a Streamable HTTP one and a 2024 SSE one on
//! 127.0.0.1, and an authorization server beside the HTTP one that
//! approves at once — no page, no person.
//!
//! The stdio tests are Unix's alone (a shell script); elsewhere their
//! helpers go unused.
#![cfg_attr(not(unix), allow(dead_code, unused_imports))]

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use overterm_api::mcp_config::{ServerConfig, Source, Transport};
use overterm_api::mcp_oauth::{self, Store};
#[cfg(unix)]
use overterm_api_script::mcp::{Answers, Event, Root};
use overterm_api_script::mcp::{Client, Direction, Setup};
use overterm_api_script::mcp_sign_in::{Browser, Session, SignIn};
use overterm_net::{Address, Cancel, Net, Request};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Environment, Processes};
use overterm_platform::secrets::MemorySecrets;
use serde_json::{Value, json};

/// The stdio server, as the Swift tests have it (`E2EMCPServer.script`).
#[cfg(unix)]
const SCRIPT: &str = r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  method=$(printf '%s' "$line" | sed -n 's/.*"method":"\([^"]*\)".*/\1/p')
  [ -z "$id" ] && continue
  case "$method" in
    initialize) r='{"protocolVersion":"2025-06-18","capabilities":{"tools":{},"resources":{},"prompts":{},"logging":{}},"serverInfo":{"name":"fake-stdio","version":"1.0"},"instructions":"A test server."}';;
    tools/list) r='{"tools":[{"name":"echo","description":"Says it back","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}}]}';;
    tools/call)
      text=$(printf '%s' "$line" | sed -n 's/.*"text":"\([^"]*\)".*/\1/p')
      if [ "$text" = "changed" ]; then echo '{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}'; fi
      if [ "$text" = "roots" ]; then
        echo '{"jsonrpc":"2.0","id":900,"method":"roots/list"}'
        IFS= read -r answer
        text="roots $(printf '%s' "$answer" | sed -n 's/.*"uri":"\([^"]*\)".*/\1/p')"
      fi
      if [ "$text" = "elicit" ]; then
        echo '{"jsonrpc":"2.0","id":901,"method":"elicitation/create","params":{"message":"Who is asking?","requestedSchema":{"type":"object","properties":{"name":{"type":"string"}}}}}'
        IFS= read -r answer
        action=$(printf '%s' "$answer" | sed -n 's/.*"action":"\([a-z]*\)".*/\1/p')
        name=$(printf '%s' "$answer" | sed -n 's/.*"name":"\([^"]*\)".*/\1/p')
        text="elicit $action $name"
      fi
      if [ "$text" = "sample" ]; then
        echo '{"jsonrpc":"2.0","id":902,"method":"sampling/createMessage","params":{"messages":[{"role":"user","content":{"type":"text","text":"Say hello"}}],"maxTokens":50}}'
        IFS= read -r answer
        case "$answer" in
          *'"error"'*) text="sample refused $(printf '%s' "$answer" | sed -n 's/.*"code":\(-*[0-9]*\).*/\1/p')";;
          *) text="sample $(printf '%s' "$answer" | sed -n 's/.*"text":"\([^"]*\)".*/\1/p')";;
        esac
      fi
      if [ "$text" = "elicit-url" ]; then
        echo '{"jsonrpc":"2.0","id":904,"method":"elicitation/create","params":{"mode":"url","elicitationId":"e1","url":"https://example.invalid/key","message":"Set a key"}}'
        IFS= read -r answer
        text="elicit-url $(printf '%s' "$answer" | sed -n 's/.*"code":\(-*[0-9]*\).*/\1/p')"
      fi
      if [ "$text" = "elicit-cancel" ]; then
        echo '{"jsonrpc":"2.0","id":903,"method":"elicitation/create","params":{"message":"Never mind","requestedSchema":{"type":"object","properties":{}}}}'
        echo '{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":903,"reason":"no longer needed"}}'
        text="cancelled"
      fi
      if [ "$text" = "log" ]; then
        token=$(printf '%s' "$line" | sed -n 's/.*"progressToken":\([0-9]*\).*/\1/p')
        echo 'a line of its own on stdout'
        echo '{"jsonrpc":"2.0","method":"notifications/message","params":{"level":"warning","logger":"fake","data":"disk nearly full"}}'
        echo "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{\"progressToken\":$token,\"progress\":1,\"total\":2}}"
      fi
      if [ "$text" = "ask" ]; then
        echo '{"jsonrpc":"2.0","id":905,"method":"ping"}'
        IFS= read -r answer
        echo '{"jsonrpc":"2.0","id":906,"method":"sampling/createMessage","params":{"messages":[],"tools":[{"name":"x"}]}}'
        IFS= read -r answer2
        echo '{"jsonrpc":"2.0","id":907,"method":"sampling/createMessage","params":{"messages":[]}}'
        IFS= read -r answer3
        case "$answer" in *'"result":{}'*) pinged=pinged;; *) pinged=no;; esac
        code2=$(printf '%s' "$answer2" | sed -n 's/.*"code":\(-*[0-9]*\).*/\1/p')
        code3=$(printf '%s' "$answer3" | sed -n 's/.*"code":\(-*[0-9]*\).*/\1/p')
        said3=$(printf '%s' "$answer3" | sed -n 's/.*"message":"\([^"]*\)".*/\1/p')
        text="ask $pinged $code2 $code3 $said3"
      fi
      r="{\"content\":[{\"type\":\"text\",\"text\":\"echo: $text\"}]}";;
    resources/read) r='{"contents":[{"uri":"file:///readme","text":"hello from a resource"}]}';;
    prompts/get) r='{"messages":[{"role":"user","content":{"type":"text","text":"Hello there"}}]}';;
    ping) r='{}';;
    slow) continue;;
    quit) echo "bye" >&2; exit 3;;
    *) echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"error\":{\"code\":-32601,\"message\":\"no such method: $method\"}}"; continue;;
  esac
  echo "{\"jsonrpc\":\"2.0\",\"id\":$id,\"result\":$r}"
  echo "handled $method" >&2
done
"#;

#[derive(Clone, Default)]
struct Traffic(Arc<Mutex<Vec<(Direction, String)>>>);

impl Traffic {
    fn callback(&self) -> overterm_api_script::mcp::OnTraffic {
        let lines = self.0.clone();
        Arc::new(move |direction, text| lines.lock().unwrap().push((direction, text.to_owned())))
    }

    fn all(&self) -> Vec<(Direction, String)> {
        self.0.lock().unwrap().clone()
    }

    fn has(&self, direction: Direction, part: &str) -> bool {
        self.all().iter().any(|(it, text)| *it == direction && text.contains(part))
    }
}

#[cfg(unix)]
#[derive(Clone, Default)]
struct Events(Arc<Mutex<Vec<Event>>>);

#[cfg(unix)]
impl Events {
    fn callback(&self) -> overterm_api_script::mcp::OnEvent {
        let list = self.0.clone();
        Arc::new(move |event| list.lock().unwrap().push(event.clone()))
    }

    fn all(&self) -> Vec<Event> {
        self.0.lock().unwrap().clone()
    }
}

fn wait_for(what: &str, condition: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < until, "{what}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn text_of(result: &Value) -> String {
    result["content"][0]["text"].as_str().unwrap_or_default().to_owned()
}

fn config(transport: Transport) -> ServerConfig {
    ServerConfig { name: "fake".into(), source: Source::Overterm, transport, directory: None }
}

#[cfg(unix)]
struct Stdio {
    _folder: tempfile::TempDir,
    processes: Processes,
    config: ServerConfig,
}

#[cfg(unix)]
fn stdio() -> Stdio {
    let folder = tempfile::tempdir().unwrap();
    let script = folder.path().join("fake-mcp.sh");
    std::fs::write(&script, SCRIPT).unwrap();
    let config = config(Transport::Stdio {
        command: "sh".into(),
        args: vec![script.to_string_lossy().into_owned()],
        env: BTreeMap::new(),
    });
    Stdio { _folder: folder, processes: Processes::new(Guard::Nobody).unwrap(), config }
}

#[cfg(unix)]
impl Stdio {
    fn setup(&self, net: &Net, traffic: &Traffic) -> Setup {
        let mut setup = Setup::new(self.config.clone(), net.clone(), traffic.callback());
        setup.processes = Some(self.processes.clone());
        setup.environment = Environment::empty().with("PATH", "/bin:/usr/bin");
        setup
    }
}

#[cfg(unix)]
#[test]
fn a_stdio_server_is_asked_what_the_inspector_asks() {
    let (net, traffic, server) = (Net::new().unwrap(), Traffic::default(), stdio());
    let client = Client::connect(server.setup(&net, &traffic)).expect("connected");
    assert_eq!(client.server_info()["name"], "fake-stdio");
    assert_eq!(client.instructions().as_deref(), Some("A test server."));
    assert_eq!(client.negotiated_version(), "2025-06-18");
    let tools = client.list("tools/list", "tools").unwrap();
    assert_eq!(tools[0]["name"], "echo");
    assert_eq!(
        text_of(&client.call_tool("echo", json!({"text": "hello"})).unwrap()),
        "echo: hello"
    );
    let read = client.read_resource("file:///readme").unwrap();
    assert_eq!(read["contents"][0]["text"], "hello from a resource");
    let prompt =
        client.get_prompt("greet", &BTreeMap::from([("who".into(), "Ada".into())])).unwrap();
    assert_eq!(prompt["messages"][0]["content"]["text"], "Hello there");
    client.ping().unwrap();
    let refused = client.request("nope/nope", None).unwrap_err();
    assert_eq!(refused.message, "no such method: nope/nope (-32601)");
    wait_for("its stderr, logged", || traffic.has(Direction::Stderr, "handled tools/call"));
    assert!(traffic.has(Direction::Sent, "notifications/initialized"));
    let initialize = traffic
        .all()
        .into_iter()
        .find(|(it, text)| *it == Direction::Sent && text.contains("\"initialize\""))
        .map(|(_, text)| serde_json::from_str::<Value>(&text).unwrap())
        .unwrap();
    assert_eq!(
        initialize,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "Overterm", "version": "dev"}}})
    );
    client.close();
    assert_eq!(client.ping().unwrap_err().message, "Disconnected.");
}

#[cfg(unix)]
#[test]
fn roots_are_answered_and_a_list_changed_is_told() {
    let (net, traffic, server) = (Net::new().unwrap(), Traffic::default(), stdio());
    let changed = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut setup = server.setup(&net, &traffic);
    setup.answers = Answers { roots: true, ..Answers::default() };
    setup.roots = vec![Root::folder(std::path::Path::new("/work/my repo"))];
    let told = changed.clone();
    setup.on_list_changed = Some(Arc::new(move |kind| told.lock().unwrap().push(kind.to_owned())));
    let client = Client::connect(setup).unwrap();
    let rooted = text_of(&client.call_tool("echo", json!({"text": "roots"})).unwrap());
    assert_eq!(rooted, "echo: roots file:///work/my%20repo/");
    client.call_tool("echo", json!({"text": "changed"})).unwrap();
    wait_for("the list said changed", || !changed.lock().unwrap().is_empty());
    assert_eq!(*changed.lock().unwrap(), ["tools"]);
    client.set_roots(Vec::new());
    wait_for("told the roots changed", || {
        traffic.has(Direction::Sent, "notifications/roots/list_changed")
    });
    drop(client);
    // Roots not offered: the question is refused, nothing named.
    let bare = Client::connect(server.setup(&net, &Traffic::default())).unwrap();
    let unanswered = text_of(&bare.call_tool("echo", json!({"text": "roots"})).unwrap());
    assert_eq!(unanswered, "echo: roots ");
}

#[cfg(unix)]
#[test]
fn the_servers_requests_are_answered_refused_or_waited_on() {
    let (net, traffic, server, events) =
        (Net::new().unwrap(), Traffic::default(), stdio(), Events::default());
    let mut setup = server.setup(&net, &traffic);
    setup.answers = Answers { roots: false, sampling: true, elicitation: true };
    setup.on_event = Some(events.callback());
    setup.incoming_timeout = Duration::from_millis(300);
    let client = Arc::new(Client::connect(setup).unwrap());
    let initialize = traffic.all().into_iter().find(|(_, text)| text.contains("\"initialize\""));
    let sent: Value = serde_json::from_str(&initialize.unwrap().1).unwrap();
    assert_eq!(
        sent["params"]["capabilities"],
        json!({"sampling": {}, "elicitation": {"form": {}}})
    );

    // An elicitation waits for the person, who answers.
    let asking = client.clone();
    let call = thread::spawn(move || {
        text_of(&asking.call_tool("echo", json!({"text": "elicit"})).unwrap())
    });
    wait_for("the elicitation shown", || !client.waiting().is_empty());
    let id = client.waiting()[0].clone();
    assert_eq!(id, json!(901));
    assert!(client.answer(&id, json!({"action": "accept", "content": {"name": "Ada"}})));
    assert!(!client.answer(&id, json!({})), "answered once");
    assert_eq!(call.join().unwrap(), "echo: elicit accept Ada");

    // One nobody answers is cancelled when its time is up.
    let elicited = text_of(&client.call_tool("echo", json!({"text": "elicit"})).unwrap());
    assert_eq!(elicited, "echo: elicit cancel ");
    assert!(
        events
            .all()
            .iter()
            .any(|it| matches!(it, Event::Ended { reason, .. } if reason.starts_with("Timed out")))
    );
    let refused = text_of(&client.call_tool("echo", json!({"text": "sample"})).unwrap());
    assert_eq!(refused, "echo: sample refused -32001");

    // One the server cancels stops waiting.
    assert_eq!(
        text_of(&client.call_tool("echo", json!({"text": "elicit-cancel"})).unwrap()),
        "echo: cancelled"
    );
    wait_for("the cancel told", || {
        events.all().iter().any(|it| {
            matches!(it, Event::Ended { id, reason } if *id == json!(903) && reason == "Cancelled by the server: no longer needed")
        })
    });
    assert!(client.waiting().is_empty());

    // URL mode, and tools in sampling, refused; a ping answered.
    assert_eq!(
        text_of(&client.call_tool("echo", json!({"text": "elicit-url"})).unwrap()),
        "echo: elicit-url -32602"
    );
    let asking = client.clone();
    let call =
        thread::spawn(move || text_of(&asking.call_tool("echo", json!({"text": "ask"})).unwrap()));
    wait_for("the sampling shown", || client.waiting().contains(&json!(907)));
    assert!(client.refuse(&json!(907), -1, "User rejected"));
    assert_eq!(call.join().unwrap(), "echo: ask pinged -32602 -1 User rejected");

    // Log messages and progress told; a line on stdout that isn't JSON logged.
    client.call_tool("echo", json!({"text": "log"})).unwrap();
    wait_for("the log message told", || {
        events.all().iter().any(|it| matches!(it, Event::Notification { method, .. } if method == "notifications/message"))
    });
    assert!(traffic.has(Direction::Stderr, "a line of its own on stdout"));
}

#[cfg(unix)]
#[test]
fn a_request_nobody_answers_times_out_and_the_server_is_told() {
    let (net, traffic, server) = (Net::new().unwrap(), Traffic::default(), stdio());
    let mut setup = server.setup(&net, &traffic);
    setup.timeout = Duration::from_millis(300);
    let client = Client::connect(setup).unwrap();
    let failure = client.request("slow", None).unwrap_err();
    assert_eq!(failure.message, "No answer to slow in 0 s.");
    wait_for("the cancel sent", || {
        // Read, not compared as text: the order of its fields is the build's.
        traffic.all().iter().any(|(it, text)| {
            let sent: Value = serde_json::from_str(text).unwrap_or_default();
            *it == Direction::Sent
                && sent["method"] == "notifications/cancelled"
                && sent["params"]
                    == json!({"requestId": 2, "reason": "Timed out in the inspector."})
        })
    });
    // The server exiting fails what waits.
    let failure = client.request("quit", None).unwrap_err();
    assert_eq!(failure.message, "The server exited (3) — its log says why.");
    assert!(traffic.has(Direction::Note, "The server exited (3)."));
    assert!(traffic.has(Direction::Stderr, "bye"));
}

#[test]
fn a_server_that_cant_start_says_so() {
    let net = Net::new().unwrap();
    let mut setup = Setup::new(
        config(Transport::Stdio {
            command: "no-such-mcp-server".into(),
            args: Vec::new(),
            env: BTreeMap::new(),
        }),
        net,
        Traffic::default().callback(),
    );
    setup.processes = Some(Processes::new(Guard::Nobody).unwrap());
    setup.environment = Environment::empty().with("PATH", "/nonexistent");
    let failure = Client::connect(setup).err().unwrap();
    assert!(
        failure.message.starts_with("Couldn't start no-such-mcp-server"),
        "{}",
        failure.message
    );
}

// MARK: HTTP

/// One request the stand-in took.
#[derive(Clone, Debug)]
struct Taken {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

type Handler = Arc<dyn Fn(&Taken, &mut TcpStream) + Send + Sync>;

/// An HTTP/1.1 server on 127.0.0.1: a request a connection, each to `handler`.
struct Stand {
    port: u16,
    seen: Arc<Mutex<Vec<Taken>>>,
}

impl Stand {
    fn start(handler: Handler) -> Stand {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let (handler, kept) = (handler.clone(), kept.clone());
                thread::spawn(move || {
                    if let Some(taken) = take(&mut stream) {
                        kept.lock().unwrap().push(taken.clone());
                        handler(&taken, &mut stream);
                    }
                });
            }
        });
        Stand { port, seen }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn seen(&self) -> Vec<Taken> {
        self.seen.lock().unwrap().clone()
    }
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
    let mut words = lines.next()?.split(' ');
    let (method, path) = (words.next()?.to_owned(), words.next()?.to_owned());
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

fn json_reply(stream: &mut TcpStream, status: u16, headers: &[(&str, &str)], value: &Value) {
    let mut all = vec![("Content-Type", "application/json")];
    all.extend_from_slice(headers);
    respond(stream, status, &all, &value.to_string());
}

const SESSION: &str = "test-session-1";

/// The Streamable HTTP server's answer to one MCP message.
fn mcp_answer(taken: &Taken, stream: &mut TcpStream) {
    if taken.method == "DELETE" {
        return respond(stream, 200, &[], "");
    }
    let Ok(message) = serde_json::from_str::<Value>(&taken.body) else {
        return respond(stream, 400, &[], "bad request");
    };
    let method = message["method"].as_str().unwrap_or_default().to_owned();
    let Some(id) = message.get("id").cloned() else { return respond(stream, 202, &[], "") };
    if method != "initialize"
        && taken.headers.get("mcp-session-id").map(String::as_str) != Some(SESSION)
    {
        return respond(stream, 400, &[], "no session");
    }
    let reply = |result: Value| json!({"jsonrpc": "2.0", "id": id, "result": result});
    match method.as_str() {
        "initialize" => json_reply(
            stream,
            200,
            &[("Mcp-Session-Id", SESSION)],
            &reply(
                json!({"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "fake-http", "version": "2.0"}}),
            ),
        ),
        "tools/list" => json_reply(stream, 200, &[], &reply(json!({"tools": [{"name": "add"}]}))),
        "tools/call" => {
            // As an event stream: a progress notification first, then the reply.
            let arguments = &message["params"]["arguments"];
            let sum =
                arguments["a"].as_f64().unwrap_or(0.0) + arguments["b"].as_f64().unwrap_or(0.0);
            let note =
                r#"{"jsonrpc":"2.0","method":"notifications/progress","params":{"progress":1}}"#;
            let result = reply(
                json!({"content": [{"type": "text", "text": sum.to_string()}], "structuredContent": {"sum": sum}}),
            );
            let body =
                format!("event: message\ndata: {note}\n\nevent: message\ndata: {result}\n\n");
            respond(stream, 200, &[("Content-Type", "text/event-stream")], &body);
        }
        "fail" => respond(stream, 500, &[], "  it broke\n"),
        _ => json_reply(
            stream,
            200,
            &[],
            &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("no such method: {method}")}}),
        ),
    }
}

#[test]
fn streamable_http_keeps_its_session_and_reads_an_event_stream() {
    let net = Net::new().unwrap();
    let stand = Stand::start(Arc::new(|taken: &Taken, stream: &mut TcpStream| {
        if taken.headers.get("authorization").map(String::as_str) != Some("Bearer t0k") {
            return respond(
                stream,
                401,
                &[(
                    "WWW-Authenticate",
                    r#"Bearer resource_metadata="http://127.0.0.1/rm", scope="mcp""#,
                )],
                "unauthorized",
            );
        }
        mcp_answer(taken, stream);
    }));
    let reach = |headers: &[(&str, &str)]| {
        config(Transport::Http {
            url: stand.url("/mcp"),
            headers: headers.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
        })
    };
    let refused =
        Client::connect(Setup::new(reach(&[]), net.clone(), Traffic::default().callback()))
            .err()
            .unwrap();
    assert!(refused.message.contains("(401)"), "{}", refused.message);
    let challenge = refused.challenge.unwrap();
    assert_eq!(challenge.scope.as_deref(), Some("mcp"));
    assert_eq!(challenge.resource_metadata.as_deref(), Some("http://127.0.0.1/rm"));

    let traffic = Traffic::default();
    let client = Client::connect(Setup::new(
        reach(&[("Authorization", "Bearer t0k")]),
        net.clone(),
        traffic.callback(),
    ))
    .unwrap();
    assert_eq!(client.server_info()["name"], "fake-http");
    // Asked with the session id the server gave: it refuses without one.
    assert_eq!(client.list("tools/list", "tools").unwrap()[0]["name"], "add");
    let sum = client.call_tool("add", json!({"a": 2, "b": 3.5})).unwrap();
    assert_eq!(sum["structuredContent"]["sum"], json!(5.5));
    assert!(traffic.has(Direction::Received, "notifications/progress"));
    let failed = client.request("fail", None).unwrap_err();
    assert_eq!(failed.message, "The server answered 500: it broke");
    let posted = stand.seen().into_iter().filter(|it| it.method == "POST").collect::<Vec<_>>();
    let listed = posted.iter().find(|it| it.body.contains("tools/list")).unwrap();
    assert_eq!(listed.headers["mcp-protocol-version"], "2025-06-18");
    assert_eq!(listed.headers["accept"], "application/json, text/event-stream");
    assert_eq!(listed.headers["content-type"], "application/json");
    client.close();
    wait_for("the session ended with a DELETE", || {
        stand.seen().iter().any(|it| {
            it.method == "DELETE"
                && it.headers.get("mcp-session-id").map(String::as_str) == Some(SESSION)
        })
    });
}

#[test]
fn the_2024_transport_posts_where_its_stream_says_and_reads_replies_there() {
    let net = Net::new().unwrap();
    let (events, queued) = mpsc::channel::<String>();
    let queued = Arc::new(Mutex::new(Some(queued)));
    let events = Arc::new(Mutex::new(events));
    let stand = Stand::start(Arc::new(move |taken: &Taken, stream: &mut TcpStream| {
        match (taken.method.as_str(), taken.path.as_str()) {
            ("GET", "/sse") => {
                let Some(queued) = queued.lock().unwrap().take() else { return };
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\r\n";
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(b"event: endpoint\ndata: /messages?session=7\n\n");
                while let Ok(event) = queued.recv() {
                    if stream
                        .write_all(format!("event: message\ndata: {event}\n\n").as_bytes())
                        .is_err()
                    {
                        return;
                    }
                }
            }
            ("POST", "/messages?session=7") => {
                let message: Value = serde_json::from_str(&taken.body).unwrap();
                respond(stream, 202, &[], "");
                let Some(id) = message.get("id") else { return };
                let result = match message["method"].as_str() {
                    Some("initialize") => {
                        json!({"protocolVersion": "2024-11-05", "capabilities": {}, "serverInfo": {"name": "fake-sse"}})
                    }
                    _ => json!({"tools": [{"name": "old"}]}),
                };
                let _ = events
                    .lock()
                    .unwrap()
                    .send(json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string());
            }
            _ => respond(stream, 404, &[], ""),
        }
    }));
    let reach = config(Transport::Sse { url: stand.url("/sse"), headers: BTreeMap::new() });
    let client = Client::connect(Setup::new(reach, net, Traffic::default().callback())).unwrap();
    assert_eq!(client.server_info()["name"], "fake-sse");
    assert_eq!(client.list("tools/list", "tools").unwrap()[0]["name"], "old");
    let initialized =
        stand.seen().into_iter().any(|it| it.body.contains("notifications/initialized"));
    assert!(initialized);
}

// MARK: Signing in

/// The tests' browser: the authorization URL fetched and its redirect
/// followed to the loopback listener — nothing opens, nothing is typed.
struct Fetcher(Net);

fn get(net: &Net, address: &str) -> (u16, Vec<(String, String)>) {
    let rest = address.strip_prefix("http://").unwrap();
    let (authority, path) = rest.split_at(rest.find('/').unwrap());
    let (host, port) = authority.split_once(':').unwrap();
    let transport =
        net.transport(Address::Tcp { host: host.into(), port: port.parse().unwrap() }, authority);
    let answer = transport.send_blocking(Request::get(path), &Cancel::new()).unwrap();
    (answer.status, answer.headers)
}

impl Browser for Fetcher {
    fn open(&self, url: &str) -> Result<(), mcp_oauth::Failure> {
        let net = self.0.clone();
        let url = url.to_owned();
        thread::spawn(move || {
            let (status, headers) = get(&net, &url);
            assert_eq!(status, 302, "approved");
            let location = headers.iter().find(|(name, _)| name == "location").unwrap().1.clone();
            get(&net, &location);
        });
        Ok(())
    }

    fn close(&self) {}
}

#[derive(Default)]
struct Authority {
    clients: HashMap<String, String>,
    codes: HashMap<String, (String, String, String, String)>,
    access: HashMap<String, Instant>,
    refresh: Vec<String>,
    token_requests: Vec<HashMap<String, String>>,
    life: u64,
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

#[test]
fn a_sign_in_registers_exchanges_and_refreshes() {
    let net = Net::new().unwrap();
    let counter = Arc::new(AtomicU64::new(0));
    let authority = Arc::new(Mutex::new(Authority { life: 3600, ..Authority::default() }));
    let port = Arc::new(Mutex::new(0u16));
    let (kept, at) = (authority.clone(), port.clone());
    let stand = Stand::start(Arc::new(move |taken: &Taken, stream: &mut TcpStream| {
        let base = format!("http://127.0.0.1:{}", at.lock().unwrap());
        let issuer = format!("{base}/auth");
        let (path, query) = taken.path.split_once('?').unwrap_or((&taken.path, ""));
        let unique = || counter.fetch_add(1, Ordering::SeqCst).to_string();
        match (taken.method.as_str(), path) {
            ("GET", "/.well-known/oauth-protected-resource/mcp") => json_reply(
                stream,
                200,
                &[],
                &json!({
                "resource": format!("{base}/mcp"), "authorization_servers": [issuer], "scopes_supported": ["mcp:tools"]}),
            ),
            ("GET", "/.well-known/oauth-authorization-server/auth") => json_reply(
                stream,
                200,
                &[],
                &json!({
                "issuer": issuer, "authorization_endpoint": format!("{base}/auth/authorize"),
                "token_endpoint": format!("{base}/auth/token"), "registration_endpoint": format!("{base}/auth/register"),
                "code_challenge_methods_supported": ["S256"], "authorization_response_iss_parameter_supported": true}),
            ),
            ("POST", "/auth/register") => {
                let body: Value = serde_json::from_str(&taken.body).unwrap();
                assert_eq!(body["token_endpoint_auth_method"], "none");
                let redirect = body["redirect_uris"][0].as_str().unwrap().to_owned();
                let id = format!("client-{}", unique());
                kept.lock().unwrap().clients.insert(id.clone(), redirect.clone());
                json_reply(
                    stream,
                    201,
                    &[],
                    &json!({"client_id": id, "redirect_uris": [redirect]}),
                );
            }
            ("GET", "/auth/authorize") => {
                let query = form(query);
                let client = &query["client_id"];
                let redirect = query["redirect_uri"].clone();
                assert_eq!(kept.lock().unwrap().clients.get(client), Some(&redirect));
                assert_eq!(query["code_challenge_method"], "S256");
                let code = format!("code-{}", unique());
                kept.lock().unwrap().codes.insert(
                    code.clone(),
                    (
                        client.clone(),
                        redirect.clone(),
                        query["code_challenge"].clone(),
                        query["resource"].clone(),
                    ),
                );
                let location = format!(
                    "{redirect}?code={code}&state={}&iss={}",
                    query["state"],
                    issuer.replace(':', "%3A").replace('/', "%2F")
                );
                respond(stream, 302, &[("Location", &location)], "");
            }
            ("POST", "/auth/token") => {
                let form = form(&taken.body);
                let mut authority = kept.lock().unwrap();
                authority.token_requests.push(form.clone());
                let granted = match form["grant_type"].as_str() {
                    "authorization_code" => authority.codes.remove(&form["code"]).is_some_and(
                        |(client, redirect, challenge, resource)| {
                            client == form["client_id"]
                                && redirect == form["redirect_uri"]
                                && resource == form["resource"]
                                && mcp_oauth::challenge_for(&form["code_verifier"]) == challenge
                        },
                    ),
                    "refresh_token" => {
                        let known =
                            authority.refresh.iter().position(|it| *it == form["refresh_token"]);
                        known.map(|at| authority.refresh.remove(at)).is_some()
                    }
                    _ => false,
                };
                if !granted {
                    return json_reply(stream, 400, &[], &json!({"error": "invalid_grant"}));
                }
                let (access, refresh) = (format!("at-{}", unique()), format!("rt-{}", unique()));
                let life = authority.life;
                authority.access.insert(access.clone(), Instant::now() + Duration::from_secs(life));
                authority.refresh.push(refresh.clone());
                json_reply(
                    stream,
                    200,
                    &[],
                    &json!({"access_token": access, "token_type": "Bearer", "expires_in": life, "refresh_token": refresh, "scope": "mcp:tools"}),
                );
            }
            _ => {
                let token = taken
                    .headers
                    .get("authorization")
                    .and_then(|it| it.strip_prefix("Bearer "))
                    .unwrap_or_default();
                let valid = kept
                    .lock()
                    .unwrap()
                    .access
                    .get(token)
                    .is_some_and(|until| *until > Instant::now());
                if !valid {
                    let challenge = format!(
                        r#"Bearer resource_metadata="{base}/.well-known/oauth-protected-resource/mcp", scope="mcp:tools""#
                    );
                    return respond(
                        stream,
                        401,
                        &[("WWW-Authenticate", &challenge)],
                        "unauthorized",
                    );
                }
                mcp_answer(taken, stream);
            }
        }
    }));
    *port.lock().unwrap() = stand.port;
    let server = stand.url("/mcp");
    let store = Arc::new(Store { secrets: Arc::new(MemorySecrets::new()) });
    let notes = Arc::new(Mutex::new(Vec::<String>::new()));
    let told = notes.clone();
    let note: overterm_api_script::mcp_sign_in::Note =
        Arc::new(move |text| told.lock().unwrap().push(text.to_owned()));

    // Refused without a token: the challenge says where to sign in.
    let reach = config(Transport::Http { url: server.clone(), headers: BTreeMap::new() });
    let refused =
        Client::connect(Setup::new(reach.clone(), net.clone(), Traffic::default().callback()))
            .err()
            .unwrap();
    let challenge = refused.challenge.expect("a challenge");

    let sign_in = SignIn {
        server: "fake".into(),
        store: store.clone(),
        browser: Arc::new(Fetcher(net.clone())),
        net: net.clone(),
        timeout: Duration::from_secs(10),
        note: note.clone(),
    };
    let tokens = sign_in.sign_in(&server, Some(&challenge), None).expect("signed in");
    assert!(tokens.access_token.starts_with("at-"));
    assert_eq!(tokens.resource, server);
    assert_eq!(store.tokens("fake"), Some(tokens.clone()));
    let client_kept = store
        .client("fake", &format!("http://127.0.0.1:{}/auth", stand.port))
        .expect("the client kept");
    assert!(client_kept.client_id.starts_with("client-"));
    assert!(
        notes
            .lock()
            .unwrap()
            .iter()
            .any(|it| it
                .starts_with("Signed in — the token expires in 3600 s, a refresh token kept"))
    );
    let exchanged = authority.lock().unwrap().token_requests[0].clone();
    assert_eq!(exchanged["grant_type"], "authorization_code");
    assert_eq!(exchanged["resource"], server);

    // Signed in, the client sends the token.
    let session = Arc::new(Session::new("fake", store.clone(), net.clone(), note.clone()));
    let mut setup = Setup::new(reach.clone(), net.clone(), Traffic::default().callback());
    setup.auth = Some(session.clone());
    let client = Client::connect(setup).unwrap();
    assert_eq!(client.server_info()["name"], "fake-http");
    drop(client);

    // A token about to expire is refreshed before it is sent, rotated.
    let mut stale = store.tokens("fake").unwrap();
    stale.expires_at = Some(overterm_api_script::mcp_sign_in::now() + 10.0);
    store.set_tokens(Some(&stale), "fake");
    let header = session.authorization().unwrap();
    assert_ne!(header, format!("Bearer {}", stale.access_token));
    assert_eq!(
        authority.lock().unwrap().token_requests.last().unwrap()["grant_type"],
        "refresh_token"
    );

    // A token the server no longer takes: refreshed once after the 401.
    authority.lock().unwrap().access.clear();
    let mut setup = Setup::new(reach, net.clone(), Traffic::default().callback());
    setup.auth = Some(session.clone());
    Client::connect(setup).expect("refreshed after the refusal");

    // A refresh refused leaves nothing kept.
    let spent = store.tokens("fake").unwrap();
    authority.lock().unwrap().refresh.clear();
    assert!(session.refresh(&spent).is_err());
    assert_eq!(store.tokens("fake"), None);
}

#[test]
fn the_redirect_takes_one_callback_and_its_query() {
    let net = Net::new().unwrap();
    let redirect = overterm_api_script::mcp_sign_in::LoopbackRedirect::start(None).unwrap();
    let uri = redirect.redirect_uri();
    assert!(uri.starts_with("http://127.0.0.1:") && uri.ends_with("/callback"));
    let (status, _) = get(&net, &format!("http://127.0.0.1:{}/elsewhere", redirect.port()));
    assert_eq!(status, 404);
    let (status, _) = get(&net, &format!("{uri}?code=a%20b&state=s&code=second"));
    assert_eq!(status, 200);
    let query = redirect.wait(Duration::from_secs(5)).unwrap();
    assert_eq!(
        query,
        [("code".to_owned(), "a b".to_owned()), ("state".to_owned(), "s".to_owned())]
    );
    let quiet = overterm_api_script::mcp_sign_in::LoopbackRedirect::start(None).unwrap();
    assert_eq!(
        quiet.wait(Duration::from_millis(50)).unwrap_err().message,
        "Nobody finished the sign-in in 0 s."
    );
    // A port in use: another is taken.
    let elsewhere =
        overterm_api_script::mcp_sign_in::LoopbackRedirect::start(Some(redirect.port())).unwrap();
    assert_ne!(elsewhere.port(), redirect.port());
}
