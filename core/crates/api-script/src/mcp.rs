//! An MCP client (Swift's `MCPClient`), as the spec has one: JSON-RPC 2.0
//! over a server's transport — a process's stdin and stdout, Streamable
//! HTTP, or the 2024 SSE transport — `initialize` first, then what the
//! inspector asks: tools, resources, prompts, a tool called.
//!
//! Every message either way is handed to [`Setup::on_traffic`] as it goes,
//! and a process's stderr too: the inspector's log.
//!
//! Blocking, on threads: a request waits on the thread that asks it, and
//! each transport has threads of its own that read — a process's stdout and
//! stderr and a writer to its stdin, an event stream, an HTTP answer being
//! read. The process is started through `overterm-platform`, so it leads a
//! group of its own and ends with the app.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use overterm_api::mcp_config::{ServerConfig, Transport as Reach};
use overterm_api::mcp_oauth::Challenge;
use overterm_api::response::Options;
use overterm_net::{Cancel, Limits, Method, Net, Request, Stream};
use overterm_platform::process::{Child, Command, Environment, Exit, Processes, find_program};
use serde_json::{Map, Value, json};

use crate::client::{resolve, target};
use crate::mcp_sign_in::Session;

/// The protocol version asked for; the server answers with the one it
/// speaks (2025-06-18 servers answer with theirs, and are spoken to so).
pub const PROTOCOL_VERSION: &str = "2025-11-25";

/// How long a request waits for its reply.
pub const TIMEOUT: Duration = Duration::from_secs(60);

/// The longest a request of ours waits, however long the server is busy
/// asking the person or saying it progresses.
pub const LONGEST_WAIT: Duration = Duration::from_secs(30 * 60);

/// How long a request of the server's waits for the person before it is
/// answered as timed out.
pub const INCOMING_TIMEOUT: Duration = Duration::from_secs(300);

/// The longest line a process's stdout may write: past it the line is
/// passed over, so a server that never ends one can't fill memory.
pub const LONGEST_LINE: usize = 64 << 20;

/// Why something failed, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    /// A 401's `WWW-Authenticate`, read: the server wants a sign-in.
    pub challenge: Option<Challenge>,
}

impl Failure {
    pub fn new(message: impl Into<String>) -> Failure {
        Failure { message: message.into(), challenge: None }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Sent,
    Received,
    Stderr,
    Note,
}

impl Direction {
    pub fn raw(self) -> &'static str {
        match self {
            Direction::Sent => "sent",
            Direction::Received => "received",
            Direction::Stderr => "stderr",
            Direction::Note => "note",
        }
    }
}

/// What the client answers when the server asks: only these are advertised
/// in `initialize` (API-G14).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answers {
    /// `roots/list`, from the list the person keeps (empty by default).
    pub roots: bool,
    /// `sampling/createMessage`, a reply written by hand — no model is called.
    pub sampling: bool,
    /// `elicitation/create`, form mode: the schema as a form.
    pub elicitation: bool,
}

/// The client capabilities `initialize` declares for `answers`: roots with
/// `listChanged` (the list is edited while connected), sampling without
/// tools or context, elicitation's form mode only.
pub fn capabilities(answers: Answers) -> Value {
    let mut out = Map::new();
    if answers.roots {
        out.insert("roots".into(), json!({"listChanged": true}));
    }
    if answers.sampling {
        out.insert("sampling".into(), json!({}));
    }
    if answers.elicitation {
        out.insert("elicitation".into(), json!({"form": {}}));
    }
    Value::Object(out)
}

/// What `initialize` is asked with.
pub fn initialize_params(answers: Answers, version: &str) -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": capabilities(answers),
        "clientInfo": {"name": "Overterm", "version": version},
    })
}

/// A folder the server may work in (`roots/list`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Root {
    pub uri: String,
    pub name: Option<String>,
}

impl Root {
    /// A folder as Foundation writes its file URL: `.` and `..` taken out,
    /// percent-encoded, a slash at its end, named by its last part (`/`
    /// the root's).
    pub fn folder(path: &Path) -> Root {
        let mut standardized = std::path::PathBuf::new();
        for part in path.components() {
            match part {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    if !standardized.pop() {
                        standardized.push("..");
                    }
                }
                other => standardized.push(other),
            }
        }
        let path = standardized.as_path();
        let text = path.to_string_lossy();
        let text = if cfg!(windows) { windows_url_path(&text) } else { text.into_owned() };
        let mut uri = String::from("file://");
        for byte in text.bytes() {
            let allowed = byte.is_ascii_alphanumeric() || b"!$&'()*+,-./:;=@_~".contains(&byte);
            if allowed {
                uri.push(byte as char);
            } else {
                uri.push_str(&format!("%{byte:02X}"));
            }
        }
        if !uri.ends_with('/') {
            uri.push('/');
        }
        let name = path
            .file_name()
            .map(|it| it.to_string_lossy().into_owned())
            .or_else(|| path.has_root().then(|| "/".to_owned()));
        Root { uri, name }
    }

    pub fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("uri".into(), Value::String(self.uri.clone()));
        if let Some(name) = self.name.as_ref().filter(|it| !it.is_empty()) {
            out.insert("name".into(), Value::String(name.clone()));
        }
        Value::Object(out)
    }
}

/// A Windows path as a file URL's path, the one a server on Windows reads
/// back: `/` between the parts, a drive after a slash (`C:\work` →
/// `/C:/work`, so `file:///C:/work/`), a share as `//server/share`, and the
/// `\\?\` of a verbatim path left out.
fn windows_url_path(text: &str) -> String {
    let slashed = text.replace('\\', "/");
    let slashed = match slashed.strip_prefix("//?/") {
        Some(rest) => {
            rest.strip_prefix("UNC/").map_or_else(|| rest.to_owned(), |it| format!("//{it}"))
        }
        None => slashed,
    };
    if slashed.as_bytes().get(1) == Some(&b':') { format!("/{slashed}") } else { slashed }
}

/// What the server did that isn't a reply: a request of its own, the end of
/// one, a notification.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A request: `answered` when the client answered it itself (ping,
    /// roots, a refusal), `None` when it waits for the person.
    Request {
        id: Value,
        method: String,
        params: Value,
        answered: Option<Value>,
    },
    /// A request still waiting ended: cancelled by the server, or timed out here.
    Ended {
        id: Value,
        reason: String,
    },
    Notification {
        method: String,
        params: Value,
    },
}

pub type OnTraffic = Arc<dyn Fn(Direction, &str) + Send + Sync>;
pub type OnListChanged = Arc<dyn Fn(&str) + Send + Sync>;
pub type OnEvent = Arc<dyn Fn(&Event) + Send + Sync>;

/// What a client is made with.
pub struct Setup {
    pub config: ServerConfig,
    /// What a process is started with — the person's login shell's, so its
    /// `PATH` finds `npx`, `uvx` and `docker` —, the server's own `env` over it.
    pub environment: Environment,
    /// Who starts a stdio server's process; `None`, a stdio server can't start.
    pub processes: Option<Processes>,
    pub net: Net,
    pub answers: Answers,
    /// The folders the server is told it may work in when it asks: the
    /// person's list — empty unless they add one.
    pub roots: Vec<Root>,
    /// A server's OAuth tokens, for an HTTP server that signs in.
    pub auth: Option<Arc<Session>>,
    pub timeout: Duration,
    pub longest_wait: Duration,
    pub incoming_timeout: Duration,
    /// Said as `clientInfo.version`.
    pub app_version: String,
    pub on_traffic: OnTraffic,
    /// Told a list's kind — "tools", "resources", "prompts" — when the
    /// server says it changed.
    pub on_list_changed: Option<OnListChanged>,
    pub on_event: Option<OnEvent>,
}

impl Setup {
    pub fn new(config: ServerConfig, net: Net, on_traffic: OnTraffic) -> Setup {
        Setup {
            config,
            environment: Environment::empty(),
            processes: None,
            net,
            answers: Answers::default(),
            roots: Vec::new(),
            auth: None,
            timeout: TIMEOUT,
            longest_wait: LONGEST_WAIT,
            incoming_timeout: INCOMING_TIMEOUT,
            app_version: "dev".into(),
            on_traffic,
            on_list_changed: None,
            on_event: None,
        }
    }
}

/// One line of a process's stdout, framed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Framed {
    /// Starts with `{` or `[` once its leading spaces and carriage returns
    /// are dropped: a message.
    Message(Vec<u8>),
    /// Anything else not empty: a server logging to stdout — shown, not read.
    Log(String),
}

/// A process's stdout as messages, a line each.
#[derive(Debug, Default)]
pub struct Framing {
    pending: Vec<u8>,
    skipping: bool,
}

impl Framing {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Framed> {
        let mut out = Vec::new();
        let mut rest = chunk;
        while let Some(at) = rest.iter().position(|byte| *byte == b'\n') {
            if self.skipping {
                self.skipping = false;
                self.pending.clear();
            } else {
                self.pending.extend_from_slice(&rest[..at]);
                let line = std::mem::take(&mut self.pending);
                out.extend(frame(&line));
            }
            rest = &rest[at + 1..];
        }
        if !self.skipping {
            self.pending.extend_from_slice(rest);
            if self.pending.len() > LONGEST_LINE {
                self.pending.clear();
                self.skipping = true;
            }
        }
        out
    }
}

fn frame(line: &[u8]) -> Option<Framed> {
    let start = line.iter().position(|byte| *byte != b' ' && *byte != b'\r').unwrap_or(line.len());
    let trimmed = &line[start..];
    match trimmed.first() {
        Some(b'{' | b'[') => Some(Framed::Message(trimmed.to_vec())),
        Some(_) => Some(Framed::Log(String::from_utf8_lossy(trimmed).into_owned())),
        None => None,
    }
}

/// An event stream read line by line, as the Swift client reads one: `data:`
/// lines joined without a line between them, each trimmed of spaces and
/// tabs; an empty line ends the event.
#[derive(Debug, Default)]
pub struct EventLines {
    name: String,
    data: String,
}

impl EventLines {
    /// The event a line ends, with its name: `(name, data)`.
    pub fn line(&mut self, line: &str) -> Option<(String, String)> {
        let trim = |text: &str| text.trim_matches([' ', '\t']).to_owned();
        if let Some(rest) = line.strip_prefix("event:") {
            self.name = trim(rest);
        } else if let Some(rest) = line.strip_prefix("data:") {
            self.data.push_str(&trim(rest));
        } else if line.is_empty() {
            let event = (std::mem::take(&mut self.name), std::mem::take(&mut self.data));
            return Some(event);
        }
        None
    }

    /// What is left at the stream's end.
    pub fn finish(&mut self) -> Option<String> {
        let data = std::mem::take(&mut self.data);
        (!data.is_empty()).then_some(data)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A request of ours: still waiting, or done.
enum Slot {
    Waiting,
    Done(Result<Value, Failure>),
}

struct Incoming {
    id: Value,
    method: String,
    until: Instant,
}

#[derive(Default)]
struct State {
    next_id: i64,
    next_progress: i64,
    pending: HashMap<i64, Slot>,
    /// An HTTP answer being read for a request: cancelled with it.
    reading: HashMap<i64, Cancel>,
    /// Every HTTP request under way: cancelled at close.
    open: HashMap<u64, Cancel>,
    next_open: u64,
    /// The server's requests waiting for the person, by their id's JSON.
    incoming: HashMap<String, Incoming>,
    last_progress: Option<Instant>,
    roots: Vec<Root>,
    server_info: Value,
    capabilities: Value,
    negotiated: String,
    instructions: Option<String>,
    session_id: Option<String>,
    /// The 2024 transport's endpoint, from its stream's first event;
    /// `Err` once the stream ended without one.
    endpoint: Option<Result<String, Failure>>,
    closed: bool,
}

struct Shared {
    config: ServerConfig,
    net: Net,
    answers: Answers,
    auth: Option<Arc<Session>>,
    timeout: Duration,
    longest_wait: Duration,
    incoming_timeout: Duration,
    on_traffic: OnTraffic,
    on_list_changed: Option<OnListChanged>,
    on_event: Option<OnEvent>,
    state: Mutex<State>,
    changed: Condvar,
    /// The process's stdin, a message a line, written by its own thread.
    stdin: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    child: Mutex<Option<Arc<Child>>>,
    /// The event stream's (2024) and every HTTP read's: cancelled at close.
    stream_cancel: Cancel,
}

/// A connected client. Dropped, it closes.
pub struct Client(Arc<Shared>);

impl Client {
    /// Starts or reaches the server, and `initialize`s it.
    pub fn connect(setup: Setup) -> Result<Client, Failure> {
        let Setup {
            config,
            environment,
            processes,
            net,
            answers,
            roots,
            auth,
            timeout,
            longest_wait,
            incoming_timeout,
            app_version,
            on_traffic,
            on_list_changed,
            on_event,
        } = setup;
        let shared = Arc::new(Shared {
            config,
            net,
            answers,
            auth,
            timeout,
            longest_wait,
            incoming_timeout,
            on_traffic,
            on_list_changed,
            on_event,
            state: Mutex::new(State { next_id: 1, next_progress: 1, roots, ..State::default() }),
            changed: Condvar::new(),
            stdin: Mutex::new(None),
            child: Mutex::new(None),
            stream_cancel: Cancel::new(),
        });
        let client = Client(shared.clone());
        match shared.config.transport.clone() {
            Reach::Stdio { command, args, env } => {
                let processes = processes.ok_or_else(|| {
                    Failure::new(format!("Couldn't start {command}: no processes here."))
                })?;
                shared.start(&processes, &command, &args, &env, environment)?;
            }
            Reach::Sse { url, headers } => shared.open_stream(&url, &headers)?,
            Reach::Http { .. } => {}
        }
        shared.minder();
        let result =
            client.request("initialize", Some(initialize_params(answers, &app_version)))?;
        {
            let mut state = lock(&shared.state);
            state.server_info = result.get("serverInfo").cloned().unwrap_or(Value::Null);
            state.capabilities = result.get("capabilities").cloned().unwrap_or(Value::Null);
            state.negotiated = result
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            state.instructions =
                result.get("instructions").and_then(Value::as_str).map(str::to_owned);
        }
        client.notify("notifications/initialized", None)?;
        Ok(client)
    }

    pub fn server_info(&self) -> Value {
        lock(&self.0.state).server_info.clone()
    }

    pub fn capabilities(&self) -> Value {
        lock(&self.0.state).capabilities.clone()
    }

    pub fn negotiated_version(&self) -> String {
        lock(&self.0.state).negotiated.clone()
    }

    pub fn instructions(&self) -> Option<String> {
        lock(&self.0.state).instructions.clone()
    }

    pub fn config(&self) -> &ServerConfig {
        &self.0.config
    }

    /// A request, and its result — or the server's error.
    pub fn request(&self, method: &str, params: Option<Value>) -> Result<Value, Failure> {
        self.0.request(method, params)
    }

    pub fn notify(&self, method: &str, params: Option<Value>) -> Result<(), Failure> {
        self.0.notify(method, params)
    }

    /// The person's answer to a request of the server's. False when it no
    /// longer waits (answered, cancelled, timed out).
    pub fn answer(&self, id: &Value, result: Value) -> bool {
        if lock(&self.0.state).incoming.remove(&id.to_string()).is_none() {
            return false;
        }
        self.0.write(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
        true
    }

    /// …or their refusal: sampling's "user rejected" is -1.
    pub fn refuse(&self, id: &Value, code: i64, message: &str) -> bool {
        if lock(&self.0.state).incoming.remove(&id.to_string()).is_none() {
            return false;
        }
        self.0.reply_error(id, code, message);
        true
    }

    /// The server's requests still waiting for the person.
    pub fn waiting(&self) -> Vec<Value> {
        lock(&self.0.state).incoming.values().map(|it| it.id.clone()).collect()
    }

    /// The roots changed: kept, and the server told when it was offered them.
    pub fn set_roots(&self, roots: Vec<Root>) {
        let tell = {
            let mut state = lock(&self.0.state);
            if state.roots == roots {
                return;
            }
            state.roots = roots;
            self.0.answers.roots && !state.negotiated.is_empty()
        };
        if tell {
            let _ = self.notify("notifications/roots/list_changed", None);
        }
    }

    /// Every page of a list: tools, resources, resource templates, prompts.
    pub fn list(&self, method: &str, key: &str) -> Result<Vec<Value>, Failure> {
        let mut items = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let params = cursor.as_ref().map(|it| json!({"cursor": it}));
            let result = self.request(method, params)?;
            if let Some(found) = result.get(key).and_then(Value::as_array) {
                items.extend(found.iter().cloned());
            }
            cursor = result.get("nextCursor").and_then(Value::as_str).map(str::to_owned);
            if cursor.is_none() || items.len() >= 10_000 {
                return Ok(items);
            }
        }
    }

    /// A tool called with a progress token, so a server that reports
    /// progress can (`notifications/progress`).
    pub fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, Failure> {
        let token = {
            let mut state = lock(&self.0.state);
            let token = state.next_progress;
            state.next_progress += 1;
            token
        };
        self.request(
            "tools/call",
            Some(json!({"name": name, "arguments": arguments, "_meta": {"progressToken": token}})),
        )
    }

    pub fn read_resource(&self, uri: &str) -> Result<Value, Failure> {
        self.request("resources/read", Some(json!({"uri": uri})))
    }

    pub fn get_prompt(
        &self,
        name: &str,
        arguments: &BTreeMap<String, String>,
    ) -> Result<Value, Failure> {
        self.request("prompts/get", Some(json!({"name": name, "arguments": arguments})))
    }

    pub fn ping(&self) -> Result<(), Failure> {
        self.request("ping", None).map(|_| ())
    }

    /// Ends it: the process closed, the stream dropped, what waits failed,
    /// and an HTTP session ended the spec's way — `DELETE` with its id.
    pub fn close(&self) {
        self.0.close();
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl Shared {
    fn traffic(&self, direction: Direction, text: &str) {
        (self.on_traffic)(direction, text);
    }

    fn event(&self, event: &Event) {
        if let Some(on_event) = &self.on_event {
            on_event(event);
        }
    }

    fn request(self: &Arc<Self>, method: &str, params: Option<Value>) -> Result<Value, Failure> {
        let id = {
            let mut state = lock(&self.state);
            if state.closed {
                return Err(Failure::new("Disconnected."));
            }
            let id = state.next_id;
            state.next_id += 1;
            state.pending.insert(id, Slot::Waiting);
            id
        };
        let mut message = json!({"jsonrpc": "2.0", "id": id, "method": method});
        if let Some(params) = params {
            message["params"] = params;
        }
        let data = message.to_string();
        self.traffic(Direction::Sent, &data);
        let started = Instant::now();
        let shared = self.clone();
        let delivered = thread::Builder::new().name("overterm-mcp-send".into()).spawn(move || {
            if let Err(failure) = shared.send(data.as_bytes(), Some(id)) {
                let mut state = lock(&shared.state);
                if let Some(slot @ Slot::Waiting) = state.pending.get_mut(&id) {
                    *slot = Slot::Done(Err(failure));
                }
                drop(state);
                shared.changed.notify_all();
            }
        });
        if delivered.is_err() {
            lock(&self.state).pending.remove(&id);
            return Err(Failure::new("No thread could send it."));
        }
        let reply = self.wait_for(id, method, started)?;
        if let Some(error) = reply.get("error").and_then(Value::as_object) {
            let code = error.get("code").and_then(Value::as_i64).map(|it| format!(" ({it})"));
            let text =
                error.get("message").and_then(Value::as_str).unwrap_or("The server refused it.");
            return Err(Failure::new(format!("{text}{}", code.unwrap_or_default())));
        }
        Ok(reply.get("result").cloned().unwrap_or(Value::Null))
    }

    /// The reply to `id`, or a failure once nobody answered in time —
    /// waiting longer while the server asks the person something or says
    /// it progresses.
    fn wait_for(
        self: &Arc<Self>,
        id: i64,
        method: &str,
        started: Instant,
    ) -> Result<Value, Failure> {
        let mut deadline = started + self.timeout;
        let mut state = lock(&self.state);
        loop {
            if matches!(state.pending.get(&id), Some(Slot::Done(_)) | None) {
                let done = state.pending.remove(&id);
                state.reading.remove(&id);
                return match done {
                    Some(Slot::Done(result)) => result,
                    _ => Err(Failure::new("Disconnected.")),
                };
            }
            let now = Instant::now();
            if now >= deadline {
                let progressed =
                    state.last_progress.is_some_and(|at| now.duration_since(at) < self.timeout);
                let busy = !state.incoming.is_empty() || progressed;
                if busy && now.duration_since(started) < self.longest_wait {
                    deadline = now + self.timeout;
                    continue;
                }
                state.pending.remove(&id);
                if let Some(cancel) = state.reading.remove(&id) {
                    cancel.cancel();
                }
                drop(state);
                // The spec's way to stop waiting: tell the server.
                let shared = self.clone();
                let _ =
                    thread::Builder::new().name("overterm-mcp-cancel".into()).spawn(move || {
                        let _ = shared.notify(
                            "notifications/cancelled",
                            Some(json!({"requestId": id, "reason": "Timed out in the inspector."})),
                        );
                    });
                return Err(Failure::new(format!(
                    "No answer to {method} in {} s.",
                    started.elapsed().as_secs()
                )));
            }
            state = self
                .changed
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn notify(self: &Arc<Self>, method: &str, params: Option<Value>) -> Result<(), Failure> {
        let mut message = json!({"jsonrpc": "2.0", "method": method});
        if let Some(params) = params {
            message["params"] = params;
        }
        let data = message.to_string();
        self.traffic(Direction::Sent, &data);
        self.send(data.as_bytes(), None)
    }

    /// A reply of ours, sent without waiting.
    fn write(self: &Arc<Self>, message: &Value) {
        let data = message.to_string();
        self.traffic(Direction::Sent, &data);
        if let Reach::Stdio { .. } = self.config.transport {
            // In order, on the writer's thread.
            let _ = self.send(data.as_bytes(), None);
            return;
        }
        let shared = self.clone();
        let _ = thread::Builder::new().name("overterm-mcp-reply".into()).spawn(move || {
            let _ = shared.send(data.as_bytes(), None);
        });
    }

    fn reply_error(self: &Arc<Self>, id: &Value, code: i64, message: &str) {
        self.write(
            &json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        );
    }

    /// Writes a message; its reply comes through `received`.
    fn send(self: &Arc<Self>, data: &[u8], id: Option<i64>) -> Result<(), Failure> {
        match &self.config.transport {
            Reach::Stdio { .. } => {
                let stdin = lock(&self.stdin);
                let Some(stdin) = stdin.as_ref() else {
                    return Err(Failure::new("The server isn't running."));
                };
                let mut line = data.to_vec();
                line.push(b'\n');
                stdin.send(line).map_err(|_| Failure::new("The server isn't running."))
            }
            Reach::Http { url, headers } => self.post(data, url, headers, id, false),
            Reach::Sse { headers, .. } => {
                let endpoint = match &lock(&self.state).endpoint {
                    Some(Ok(endpoint)) => endpoint.clone(),
                    _ => return Err(Failure::new("The server's stream named no endpoint.")),
                };
                let mut request = Headers::default();
                request.set("Content-Type", "application/json");
                request.extend(headers);
                self.authorize(&mut request, headers);
                let (transport, path) = self.transport(&endpoint)?;
                let mut sent = Request::new(Method::POST, path).body(data.to_vec());
                sent.headers = request.0;
                let open = self.open();
                let answer = transport.send_blocking(sent, &open.cancel).map_err(net_failure)?;
                if answer.status == 401 {
                    return Err(refused(&answer.headers));
                }
                if answer.status >= 400 {
                    return Err(Failure::new(format!("The server answered {}.", answer.status)));
                }
                Ok(())
            }
        }
    }

    /// A cancel for an HTTP request, cancelled at close.
    fn open(self: &Arc<Self>) -> Open {
        let cancel = Cancel::new();
        let mut state = lock(&self.state);
        if state.closed {
            cancel.cancel();
        }
        let key = state.next_open;
        state.next_open += 1;
        state.open.insert(key, cancel.clone());
        Open { shared: self.clone(), key, cancel }
    }

    fn transport(&self, address: &str) -> Result<(overterm_net::Transport, String), Failure> {
        let place = target(address, &Options::default())
            .map_err(|_| Failure::new("The server's URL isn't valid."))?;
        let transport = self
            .net
            .transport(place.address, place.host_header)
            .limits(Limits { body: 64 << 20, timeout: Duration::from_secs(120) });
        Ok((transport, place.path))
    }

    /// The sign-in's token, when the server has one and its headers name no
    /// `Authorization` of their own (a static header wins).
    fn authorize(&self, request: &mut Headers, headers: &BTreeMap<String, String>) {
        let Some(auth) = &self.auth else { return };
        if headers.keys().any(|it| it.eq_ignore_ascii_case("authorization")) {
            return;
        }
        if let Some(header) = auth.authorization() {
            request.set("Authorization", &header);
        }
    }

    fn post(
        self: &Arc<Self>,
        data: &[u8],
        url: &str,
        headers: &BTreeMap<String, String>,
        id: Option<i64>,
        retried: bool,
    ) -> Result<(), Failure> {
        let (transport, path) = self.transport(url)?;
        let mut request = Headers::default();
        request.set("Content-Type", "application/json");
        request.set("Accept", "application/json, text/event-stream");
        let (negotiated, session) = {
            let state = lock(&self.state);
            (state.negotiated.clone(), state.session_id.clone())
        };
        if !negotiated.is_empty() {
            request.set("MCP-Protocol-Version", &negotiated);
        }
        if let Some(session) = &session {
            request.set("Mcp-Session-Id", session);
        }
        request.extend(headers);
        self.authorize(&mut request, headers);
        let authorized = request.get("Authorization").is_some();
        let mut sent = Request::new(Method::POST, path).body(data.to_vec());
        sent.headers = request.0;
        let open = self.open();
        if let Some(id) = id {
            let mut state = lock(&self.state);
            if !matches!(state.pending.get(&id), Some(Slot::Waiting)) {
                return Ok(());
            }
            state.reading.insert(id, open.cancel.clone());
        }
        let mut stream = transport.stream_blocking(sent, &open.cancel).map_err(net_failure)?;
        if stream.status == 401
            && !retried
            && authorized
            && let Some(auth) = &self.auth
            && auth.refresh_after_refusal()
        {
            // Refused with a token: refreshed once, and sent again.
            drop(stream);
            return self.post(data, url, headers, id, true);
        }
        if stream.status == 401 {
            return Err(refused(&stream.headers));
        }
        if let Some(session) = header(&stream.headers, "mcp-session-id") {
            lock(&self.state).session_id = Some(session.to_owned());
        }
        let Some(id) = id else { return Ok(()) };
        if stream.status == 202 {
            return Ok(());
        }
        if stream.status == 403 {
            let challenge = Challenge::parse(header(&stream.headers, "www-authenticate"));
            let insufficient = challenge
                .as_ref()
                .is_some_and(|it| it.error.as_deref() == Some("insufficient_scope"));
            let scope = if insufficient {
                let wanted = challenge.as_ref().and_then(|it| it.scope.clone());
                format!(" — it wants the scope {}", wanted.unwrap_or_else(|| "?".into()))
            } else {
                String::new()
            };
            return Err(Failure {
                message: format!("The server refused the credentials (403){scope}."),
                challenge: if insufficient { challenge } else { None },
            });
        }
        if stream.status >= 400 {
            let mut text = String::new();
            while let Some(Ok(line)) = stream.next_line_blocking() {
                text.push_str(&line.text);
                text.push('\n');
                if text.chars().count() > 500 {
                    break;
                }
            }
            return Err(Failure::new(format!(
                "The server answered {}: {}",
                stream.status,
                text.trim()
            )));
        }
        let kind = header(&stream.headers, "content-type").unwrap_or_default();
        if kind.contains("text/event-stream") {
            // Events until the reply to this request.
            let mut events = EventLines::default();
            while let Some(line) = stream.next_line_blocking() {
                let line = line.map_err(net_failure)?;
                if let Some((_, data)) = events.line(&line.text)
                    && !data.is_empty()
                {
                    self.received(data.as_bytes());
                    if !matches!(lock(&self.state).pending.get(&id), Some(Slot::Waiting)) {
                        return Ok(());
                    }
                }
            }
            if let Some(data) = events.finish() {
                self.received(data.as_bytes());
            }
        } else {
            let mut body = Vec::new();
            while let Some(chunk) = stream.next_blocking() {
                body.extend_from_slice(&chunk.map_err(net_failure)?);
            }
            self.received(&body);
        }
        Ok(())
    }

    /// One message from the server: a reply to a request of ours, else a
    /// notification or a request of its own.
    fn received(self: &Arc<Self>, data: &[u8]) {
        self.traffic(Direction::Received, &String::from_utf8_lossy(data));
        let Ok(message) = serde_json::from_slice::<Value>(data) else { return };
        self.message(message);
    }

    fn message(self: &Arc<Self>, message: Value) {
        if let Value::Array(batch) = message {
            for item in batch {
                self.traffic(Direction::Received, &item.to_string());
                self.message(item);
            }
            return;
        }
        let id = message.get("id").filter(|it| !it.is_null()).cloned();
        let method = message.get("method").and_then(Value::as_str).map(str::to_owned);
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        match (id, method) {
            (Some(id), None) => {
                // Swift's `.int`: a whole number, however it is written.
                let Some(number) = id
                    .as_i64()
                    .or_else(|| id.as_f64().filter(|it| it.fract() == 0.0).map(|it| it as i64))
                else {
                    return;
                };
                let mut state = lock(&self.state);
                if let Some(slot @ Slot::Waiting) = state.pending.get_mut(&number) {
                    *slot = Slot::Done(Ok(message));
                }
                drop(state);
                self.changed.notify_all();
            }
            (None, Some(method)) => self.notified(&method, params),
            (Some(id), Some(method)) => self.asked(&method, id, params),
            (None, None) => {}
        }
    }

    /// A notification: a list it says changed is read again; a request of
    /// its own it cancelled stops waiting; the rest — log messages,
    /// progress — told to the inspector.
    fn notified(&self, method: &str, params: Value) {
        let (prefix, suffix) = ("notifications/", "/list_changed");
        if method.starts_with(prefix)
            && method.ends_with(suffix)
            && method.chars().count() > prefix.len() + suffix.len()
            && let Some(on_list_changed) = &self.on_list_changed
        {
            on_list_changed(&method[prefix.len()..method.len() - suffix.len()]);
        }
        if method == "notifications/progress" {
            lock(&self.state).last_progress = Some(Instant::now());
        }
        if method == "notifications/cancelled"
            && let Some(id) = params.get("requestId").filter(|it| !it.is_null())
        {
            let removed = lock(&self.state).incoming.remove(&id.to_string());
            if removed.is_some() {
                let reason = match params.get("reason").and_then(Value::as_str) {
                    Some(reason) => format!("Cancelled by the server: {reason}"),
                    None => "Cancelled by the server.".into(),
                };
                self.event(&Event::Ended { id: id.clone(), reason });
                self.changed.notify_all();
            }
        }
        self.event(&Event::Notification { method: method.to_owned(), params });
    }

    /// The server asks something of us: a ping and the roots are answered
    /// here; sampling and elicitation wait for the person — until they
    /// answer, the server cancels, or the incoming timeout passes; the rest
    /// refused.
    fn asked(self: &Arc<Self>, method: &str, id: Value, params: Value) {
        let answers = self.answers;
        let decision = match method {
            "ping" => Asked::Answer(json!({})),
            "roots/list" if answers.roots => {
                let roots: Vec<Value> = lock(&self.state).roots.iter().map(Root::json).collect();
                Asked::Answer(json!({"roots": roots}))
            }
            "sampling/createMessage" if answers.sampling => {
                if params.get("tools").is_some_and(|it| !it.is_null()) {
                    // Tools in sampling are a capability of their own, not offered.
                    Asked::Refuse(
                        -32602,
                        "Overterm's inspector doesn't take tools in sampling (sampling.tools isn't offered).".into(),
                    )
                } else {
                    Asked::Wait
                }
            }
            "elicitation/create" if answers.elicitation => {
                match params.get("mode").and_then(Value::as_str) {
                    Some(mode) if mode != "form" => Asked::Refuse(
                        -32602,
                        format!(
                            "Overterm's inspector answers form elicitation only; “{mode}” isn't offered."
                        ),
                    ),
                    _ => Asked::Wait,
                }
            }
            _ => Asked::Refuse(-32601, format!("Overterm's inspector doesn't answer {method}.")),
        };
        match decision {
            Asked::Refuse(code, message) => {
                self.reply_error(&id, code, &message);
                let answered = json!({"error": {"code": code, "message": message}});
                self.event(&Event::Request {
                    id,
                    method: method.to_owned(),
                    params,
                    answered: Some(answered),
                });
            }
            Asked::Answer(result) => {
                self.write(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
                self.event(&Event::Request {
                    id,
                    method: method.to_owned(),
                    params,
                    answered: Some(result),
                });
            }
            Asked::Wait => {
                lock(&self.state).incoming.insert(
                    id.to_string(),
                    Incoming {
                        id: id.clone(),
                        method: method.to_owned(),
                        until: Instant::now() + self.incoming_timeout,
                    },
                );
                self.changed.notify_all();
                self.event(&Event::Request {
                    id,
                    method: method.to_owned(),
                    params,
                    answered: None,
                });
            }
        }
    }

    /// A thread that answers the server's requests nobody answered in time.
    fn minder(self: &Arc<Self>) {
        let shared = Arc::downgrade(self);
        let _ = thread::Builder::new().name("overterm-mcp-minder".into()).spawn(move || {
            loop {
                let Some(shared) = shared.upgrade() else { return };
                let mut state = lock(&shared.state);
                if state.closed {
                    return;
                }
                let now = Instant::now();
                let due: Vec<String> = state
                    .incoming
                    .iter()
                    .filter(|(_, it)| it.until <= now)
                    .map(|(key, _)| key.clone())
                    .collect();
                let expired: Vec<Incoming> =
                    due.iter().filter_map(|key| state.incoming.remove(key)).collect();
                if expired.is_empty() {
                    let next = state.incoming.values().map(|it| it.until).min();
                    // Woken by a change, or once a second: the client may
                    // have gone in between.
                    let wait = next
                        .map_or(Duration::from_secs(1), |at| at.saturating_duration_since(now))
                        .min(Duration::from_secs(1));
                    let _ = shared.changed.wait_timeout(state, wait);
                    continue;
                }
                drop(state);
                for waiting in expired {
                    shared.timed_out(waiting);
                }
            }
        });
    }

    fn timed_out(self: &Arc<Self>, waiting: Incoming) {
        let seconds = self.incoming_timeout.as_secs();
        // Elicitation's "dismissed without a choice"; anything else an error.
        if waiting.method == "elicitation/create" {
            self.write(
                &json!({"jsonrpc": "2.0", "id": waiting.id, "result": {"action": "cancel"}}),
            );
        } else {
            self.reply_error(&waiting.id, -32001, &format!("Nobody answered in {seconds} s."));
        }
        self.event(&Event::Ended {
            id: waiting.id,
            reason: format!("Timed out: nobody answered in {seconds} s."),
        });
    }

    fn fail(&self, failure: &Failure) {
        let mut state = lock(&self.state);
        for slot in state.pending.values_mut() {
            if matches!(slot, Slot::Waiting) {
                *slot = Slot::Done(Err(failure.clone()));
            }
        }
        drop(state);
        self.changed.notify_all();
    }

    fn close(self: &Arc<Self>) {
        let session = {
            let mut state = lock(&self.state);
            if state.closed {
                return;
            }
            state.closed = true;
            state.incoming.clear();
            state.session_id.take()
        };
        self.stream_cancel.cancel();
        let open: Vec<Cancel> = lock(&self.state).open.drain().map(|(_, it)| it).collect();
        for cancel in open {
            cancel.cancel();
        }
        lock(&self.stdin).take();
        if let Some(child) = lock(&self.child).take() {
            child.close();
        }
        self.fail(&Failure::new("Disconnected."));
        if let (Reach::Http { url, headers }, Some(session)) = (&self.config.transport, session) {
            let Ok((transport, path)) = self.transport(url) else { return };
            let mut request = Headers::default();
            request.extend(headers);
            request.set("Mcp-Session-Id", &session);
            self.authorize(&mut request, headers);
            let mut sent = Request::new(Method::DELETE, path);
            sent.headers = request.0;
            // The transport holds the network: it outlives the request.
            let _ = thread::Builder::new().name("overterm-mcp-delete".into()).spawn(move || {
                let _ = transport.send_blocking(sent, &Cancel::new());
            });
        }
    }

    // MARK: stdio

    fn start(
        self: &Arc<Self>,
        processes: &Processes,
        command: &str,
        args: &[String],
        env: &BTreeMap<String, String>,
        mut environment: Environment,
    ) -> Result<(), Failure> {
        for (key, value) in env {
            environment.set(key, value);
        }
        let failed =
            |why: &dyn std::fmt::Display| Failure::new(format!("Couldn't start {command}: {why}"));
        let program = if command.contains('/') || command.contains('\\') {
            expand_tilde(command, &environment)
        } else {
            find_program(command, &environment)
                .ok_or_else(|| failed(&"it isn't on the PATH it was given."))?
        };
        let mut started = Command::new(program, environment.clone())
            .args(args)
            .stdin(overterm_platform::process::Stream::Piped)
            .stdout(overterm_platform::process::Stream::Piped)
            .stderr(overterm_platform::process::Stream::Piped);
        if let Some(directory) = &self.config.directory {
            started = started.directory(expand_tilde(directory, &environment));
        }
        let mut child = processes.spawn(started).map_err(|error| failed(&error))?;
        let (Some(mut stdin), Some(mut stdout), Some(mut stderr)) =
            (child.take_stdin(), child.take_stdout(), child.take_stderr())
        else {
            child.close();
            return Err(failed(&"it has no pipes."));
        };
        let child = Arc::new(child);
        *lock(&self.child) = Some(child.clone());
        let (lines, queued) = mpsc::channel::<Vec<u8>>();
        *lock(&self.stdin) = Some(lines);
        let spawn = |name: &str, work: Box<dyn FnOnce() + Send>| {
            thread::Builder::new().name(name.into()).spawn(work).map(|_| ())
        };
        let writer = spawn(
            "overterm-mcp-stdin",
            Box::new(move || {
                while let Ok(line) = queued.recv() {
                    if stdin.write_all(&line).and_then(|()| stdin.flush()).is_err() {
                        return;
                    }
                }
            }),
        );
        let (read_end, read_done) = mpsc::channel::<()>();
        let reader = {
            let shared = Arc::downgrade(self);
            spawn(
                "overterm-mcp-stdout",
                Box::new(move || {
                    let mut framing = Framing::default();
                    let mut buffer = vec![0; 64 << 10];
                    while let Ok(count) = stdout.read(&mut buffer) {
                        if count == 0 {
                            break;
                        }
                        let Some(shared) = shared.upgrade() else { return };
                        for framed in framing.push(&buffer[..count]) {
                            match framed {
                                Framed::Message(data) => shared.received(&data),
                                Framed::Log(text) => shared.traffic(Direction::Stderr, &text),
                            }
                        }
                    }
                    drop(read_end);
                }),
            )
        };
        let errors = {
            let traffic = self.on_traffic.clone();
            spawn(
                "overterm-mcp-stderr",
                Box::new(move || {
                    let mut buffer = vec![0; 16 << 10];
                    while let Ok(count) = stderr.read(&mut buffer) {
                        if count == 0 {
                            return;
                        }
                        let text = String::from_utf8_lossy(&buffer[..count]);
                        traffic(Direction::Stderr, text.trim_matches(['\n', '\r']));
                    }
                }),
            )
        };
        let watcher = {
            let shared = Arc::downgrade(self);
            spawn(
                "overterm-mcp-exit",
                Box::new(move || {
                    let exit = child.wait();
                    // What it wrote last is read before its end is told.
                    let _ = read_done.recv_timeout(Duration::from_millis(250));
                    let Some(shared) = shared.upgrade() else { return };
                    shared.ended(exit);
                }),
            )
        };
        if writer.and(reader).and(errors).and(watcher).is_err() {
            return Err(failed(&"no thread could be started."));
        }
        Ok(())
    }

    fn ended(&self, exit: Exit) {
        lock(&self.stdin).take();
        lock(&self.child).take();
        let status = match exit {
            Exit::Code(code) => code.to_string(),
            Exit::Signal(signal) => signal.to_string(),
            Exit::Unknown => "?".into(),
        };
        self.traffic(Direction::Note, &format!("The server exited ({status})."));
        self.fail(&Failure::new(format!("The server exited ({status}) — its log says why.")));
    }

    // MARK: The 2024 SSE transport

    fn open_stream(
        self: &Arc<Self>,
        address: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<(), Failure> {
        let (transport, path) = self.transport(address)?;
        let mut request = Headers::default();
        request.set("Accept", "text/event-stream");
        request.extend(headers);
        self.authorize(&mut request, headers);
        let mut sent = Request::get(path);
        sent.headers = request.0;
        let stream = transport.stream_blocking(sent, &self.stream_cancel).map_err(net_failure)?;
        if stream.status == 401 {
            return Err(refused(&stream.headers));
        }
        if stream.status >= 400 {
            return Err(Failure::new(format!("The server's stream answered {}.", stream.status)));
        }
        let shared = Arc::downgrade(self);
        let base = address.to_owned();
        let read = move |mut stream: Stream| {
            let mut events = EventLines::default();
            while let Some(Ok(line)) = stream.next_line_blocking() {
                let Some((name, data)) = events.line(&line.text) else { continue };
                let Some(shared) = shared.upgrade() else { return };
                if name == "endpoint" {
                    lock(&shared.state).endpoint = Some(Ok(resolve(&base, &data)));
                    shared.changed.notify_all();
                } else if !data.is_empty() {
                    shared.received(data.as_bytes());
                }
            }
            let Some(shared) = shared.upgrade() else { return };
            lock(&shared.state).endpoint.get_or_insert_with(|| {
                Err(Failure::new("The server's stream ended before naming its endpoint."))
            });
            shared.fail(&Failure::new("The server closed its stream."));
        };
        thread::Builder::new()
            .name("overterm-mcp-events".into())
            .spawn(move || read(stream))
            .map_err(|_| Failure::new("No thread could read the server's stream."))?;
        let mut state = lock(&self.state);
        let until = Instant::now() + self.timeout;
        loop {
            match &state.endpoint {
                Some(Ok(_)) => return Ok(()),
                Some(Err(failure)) => return Err(failure.clone()),
                None => {}
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Failure::new("The server's stream named no endpoint in time."));
            }
            state =
                self.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

/// An HTTP request under way; done, it is forgotten.
struct Open {
    shared: Arc<Shared>,
    key: u64,
    cancel: Cancel,
}

impl Drop for Open {
    fn drop(&mut self) {
        lock(&self.shared.state).open.remove(&self.key);
    }
}

enum Asked {
    Answer(Value),
    Refuse(i64, String),
    Wait,
}

/// A request's headers, set as `URLRequest.setValue` sets them: a name
/// given again replaces the one before, whatever its capitals.
#[derive(Default)]
struct Headers(Vec<(String, String)>);

impl Headers {
    fn set(&mut self, name: &str, value: &str) {
        self.0.retain(|(it, _)| !it.eq_ignore_ascii_case(name));
        self.0.push((name.to_owned(), value.to_owned()));
    }

    fn extend(&mut self, headers: &BTreeMap<String, String>) {
        for (name, value) in headers {
            self.set(name, value);
        }
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(it, _)| it.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(it, _)| it.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

/// A 401: the challenge read, for a sign-in.
fn refused(headers: &[(String, String)]) -> Failure {
    Failure {
        message:
            "The server wants you signed in (401) — Sign In, or give it an Authorization header."
                .into(),
        challenge: Some(Challenge::parse(header(headers, "www-authenticate")).unwrap_or_default()),
    }
}

fn net_failure(error: overterm_net::Error) -> Failure {
    match error {
        overterm_net::Error::Cancelled => Failure::new("Disconnected."),
        overterm_net::Error::TimedOut => Failure::new("The server didn't answer in time."),
        other => {
            let text = other.to_string();
            let mut chars = text.chars();
            match chars.next() {
                Some(first) => Failure::new(format!("{}{}.", first.to_uppercase(), chars.as_str())),
                None => Failure::new(text),
            }
        }
    }
}

/// `~/…` in the environment's home.
fn expand_tilde(path: &str, environment: &Environment) -> PathBuf {
    let home = environment.get("HOME").or_else(|| environment.get("USERPROFILE"));
    match (path.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => Path::new(home).join(rest),
        _ if path == "~" => home.map_or_else(|| PathBuf::from(path), PathBuf::from),
        _ => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stdout_is_framed_a_line_a_message_and_the_rest_logged() {
        let mut framing = Framing::default();
        assert_eq!(
            framing.push(b"{\"a\":1}\n  \r[1]\r\nhello\n\n   \n{\"b\""),
            [
                Framed::Message(b"{\"a\":1}".to_vec()),
                Framed::Message(b"[1]\r".to_vec()),
                Framed::Log("hello".into()),
            ]
        );
        assert_eq!(framing.push(b":2}\n"), [Framed::Message(b"{\"b\":2}".to_vec())]);
    }

    #[test]
    fn an_event_stream_joins_its_data_and_ends_at_an_empty_line() {
        let mut events = EventLines::default();
        assert_eq!(events.line("event: endpoint"), None);
        assert_eq!(events.line("data: /messages?s=1 "), None);
        assert_eq!(events.line(""), Some(("endpoint".into(), "/messages?s=1".into())));
        assert_eq!(events.line("data:{\"a\":"), None);
        assert_eq!(events.line("data:\t1}"), None);
        assert_eq!(events.finish(), Some("{\"a\":1}".into()));
    }

    #[test]
    fn a_folder_is_a_file_url_with_its_name() {
        let root = Root::folder(Path::new("/tmp/a b/ç"));
        assert_eq!(root.uri, "file:///tmp/a%20b/%C3%A7/");
        assert_eq!(root.json(), json!({"uri": "file:///tmp/a%20b/%C3%A7/", "name": "ç"}));
        assert_eq!(Root { uri: "x".into(), name: Some(String::new()) }.json(), json!({"uri": "x"}));
    }

    #[test]
    fn a_windows_folder_is_a_file_url_a_server_there_reads() {
        assert_eq!(windows_url_path(r"C:\work\a b"), "/C:/work/a b");
        assert_eq!(windows_url_path(r"\\?\D:\x"), "/D:/x");
        assert_eq!(windows_url_path(r"\\server\share\x"), "//server/share/x");
        assert_eq!(windows_url_path(r"\\?\UNC\server\share"), "//server/share");
        assert_eq!(windows_url_path(r"\tmp\b"), "/tmp/b");
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_on_a_drive_is_a_url_of_three_slashes() {
        let root = Root::folder(Path::new(r"C:\work\a b\..\shop"));
        assert_eq!(root.json(), json!({"uri": "file:///C:/work/shop/", "name": "shop"}));
    }

    #[test]
    fn only_what_is_answered_is_advertised() {
        assert_eq!(capabilities(Answers::default()), json!({}));
        assert_eq!(
            capabilities(Answers { roots: true, sampling: true, elicitation: true }),
            json!({"roots": {"listChanged": true}, "sampling": {}, "elicitation": {"form": {}}})
        );
    }
}
