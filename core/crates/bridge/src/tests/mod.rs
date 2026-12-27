//! The bridge as an agent has it: over a real connection, with a window and
//! features of the tests' own.

mod answers;
mod asking;
mod protocol;
mod registry;
mod server;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::server::Limits;
use crate::{
    Act, Answer, Bridge, Feature, Host, Options, PaneOptions, Plan, Question, Reply, Request, Tool,
    ToolError, Who, lock,
};

#[track_caller]
fn eventually(what: &str, is_so: impl Fn() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < Duration::from_secs(20), "in vain: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The app's side.
#[derive(Default)]
struct Window {
    tabs: Mutex<HashMap<String, Who>>,
    always: Mutex<Vec<String>>,
    takes_hooks: AtomicBool,
    hooks: Mutex<Vec<(String, String)>>,
    told: Mutex<HashMap<String, String>>,
}

impl Host for Window {
    fn who(&self, pane: &str) -> Option<Who> {
        lock(&self.tabs).get(pane).cloned()
    }

    fn always_allowed(&self) -> Vec<String> {
        lock(&self.always).clone()
    }

    fn allow_always(&self, tool: &str) {
        lock(&self.always).push(tool.to_owned());
    }

    fn questions_changed(&self) {}

    fn told(&self, pane: &str) -> Option<String> {
        lock(&self.told).get(pane).cloned()
    }

    fn takes_hooks(&self) -> bool {
        self.takes_hooks.load(Ordering::SeqCst)
    }

    fn hook(&self, pane: &str, event: &[u8]) {
        let event = String::from_utf8_lossy(event).into_owned();
        lock(&self.hooks).push((pane.to_owned(), event));
    }
}

/// What the tests' tools did, and what they are set to.
#[derive(Default)]
struct Echo {
    is_off: AtomicBool,
    writes: AtomicBool,
    done: Mutex<Vec<String>>,
    /// Held calls go on once this is set.
    go: AtomicBool,
}

impl Echo {
    fn did(&self, what: impl Into<String>) {
        lock(&self.done).push(what.into());
    }

    fn done(&self) -> Vec<String> {
        lock(&self.done).clone()
    }
}

fn schema(properties: &[&str], required: &[&str]) -> Value {
    let properties: serde_json::Map<_, _> =
        properties.iter().map(|name| ((*name).to_owned(), json!({"type": "string"}))).collect();
    json!({"type": "object", "properties": properties, "required": required})
}

fn features(echo: &Arc<Echo>) -> Vec<Feature> {
    let say =
        Tool::reads("echo_say", "Says it.", schema(&["text", "contains"], &["text"]), |call| {
            match call.needs_text("text")? {
                "refuse" => Err(ToolError::refused("The user declined.")),
                "break" => panic!("a bug"),
                "picture" => Ok(Answer::image("A".repeat(16 << 20), "image/png")),
                text => {
                    Ok(Answer::text(text.to_owned() + call.text("contains").unwrap_or_default()))
                }
            }
        });
    let does = echo.clone();
    let hold = Tool::reads("echo_hold", "Takes its time.", schema(&[], &[]), move |call| {
        does.did("began");
        while !does.go.load(Ordering::SeqCst) {
            if call.cancel().is_cancelled() {
                does.did("was given up");
                return Err(ToolError::refused("nobody reads this"));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        does.did("ended");
        Ok(Answer::text("done"))
    });
    let does = echo.clone();
    let write =
        Tool::changes("echo_write", "Writes it.", schema(&["text"], &["text"]), move |call| {
            let (text, does) = (call.needs_text("text")?.to_owned(), does.clone());
            if text.starts_with("select") {
                return Ok(Plan::only_reads(|_| Ok(Answer::text("read"))));
            }
            let question = Question::new("Write it?", format!("write {text}"), "Write");
            let refused = does.clone();
            let plan = Plan::ask(question, move |_, _yes| {
                does.did(format!("wrote {text}"));
                Ok(Answer::text("written"))
            });
            Ok(plan.otherwise(move |no| refused.did(format!("{:?}", no.why))))
        });
    let is_on = echo.clone();
    let write = write.when(move || is_on.writes.load(Ordering::SeqCst), "Writing is off.");
    let is_on = echo.clone();
    let on = move || !is_on.is_off.load(Ordering::SeqCst);
    let does = echo.clone();
    let click =
        Tool::acts_outside("browser_click", "Clicks.", schema(&["ref"], &["ref"]), move |call| {
            let (what, does) = (call.needs_text("ref")?.to_owned(), does.clone());
            let act = Act {
                doing: "click on the page".into(),
                what: format!("click {what}"),
                place: None,
            };
            Ok(Plan::act(act, move |_, _| {
                does.did(format!("clicked {what}"));
                Ok(Answer::text("clicked"))
            }))
        });
    let echo = Feature::new("Echo", on, "Echo is off.").instructions("Echo's tools say things.");
    vec![
        echo.tool(say).tool(hold).tool(write),
        Feature::new("Browser", || true, "No browser.").in_containers().tool(click),
    ]
}

/// A bridge, its window, and two panes with an agent.
struct Desk {
    bridge: Bridge,
    window: Arc<Window>,
    echo: Arc<Echo>,
    one: Agent,
    two: Agent,
    folder: tempfile::TempDir,
}

impl Desk {
    fn new() -> Self {
        Self::with(Bridge::WAITS, Limits::default())
    }

    fn with(waits: Duration, limits: Limits) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (window, echo) = (Arc::new(Window::default()), Arc::new(Echo::default()));
        window.takes_hooks.store(true, Ordering::SeqCst);
        for (pane, agent) in [("one", Some("Claude")), ("two", None)] {
            let who = Who {
                tab: format!("tab {pane}"),
                checkout: Some("acme".into()),
                agent: agent.map(str::to_owned),
            };
            lock(&window.tabs).insert(pane.into(), who);
        }
        let options = Options { folder: folder.path().join("mcp"), version: "1.2.3".into() };
        let bridge = Bridge::with(options, features(&echo), window.clone(), waits, limits).unwrap();
        let [one, two] = ["one", "two"].map(|pane| Agent::new(&bridge, pane));
        Self { bridge, window, echo, one, two, folder }
    }

    /// The question that waits, once there is one.
    #[track_caller]
    fn question(&self) -> Request {
        eventually("a question", || !self.bridge.questions().is_empty());
        self.bridge.questions().remove(0)
    }

    #[track_caller]
    fn answers(&self, reply: Reply) {
        self.bridge.answer(self.question().id, &reply).unwrap();
    }
}

/// What came back, whole.
#[derive(Debug)]
struct Back {
    status: u16,
    head: String,
    body: String,
}

impl Back {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (other, value) = line.split_once(": ")?;
            other.eq_ignore_ascii_case(name).then_some(value)
        })
    }

    #[track_caller]
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("no JSON: {self:?}"))
    }
}

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    stream
}

/// Sends `bytes` and reads until the other end closes. `None`: it did so without
/// a word.
fn send(port: u16, bytes: &[u8]) -> Option<Back> {
    let mut stream = connect(port);
    // It may have answered and closed before it was sent all of it.
    let _ = stream.write_all(bytes);
    let mut back = Vec::new();
    let _ = stream.read_to_end(&mut back);
    let back = String::from_utf8(back).unwrap();
    let (head, body) = back.split_once("\r\n\r\n")?;
    let status = head.split(' ').nth(1)?.parse().ok()?;
    Some(Back { status, head: head.to_owned(), body: body.to_owned() })
}

/// An agent's client: its pane's address and key, and its session.
#[derive(Clone)]
struct Agent {
    port: u16,
    pane: String,
    key: String,
    session: Option<String>,
}

impl Agent {
    fn new(bridge: &Bridge, pane: &str) -> Self {
        let environment = bridge.enter(pane, PaneOptions::default()).unwrap();
        let key = environment.get("OVERTERM_MCP_TOKEN").unwrap().to_owned();
        Self { port: bridge.port().unwrap(), pane: pane.into(), key, session: None }
    }

    /// A request's head, with `more` headers of its own.
    fn head(&self, method: &str, more: &str) -> String {
        let session = self.session.iter().map(|id| format!("Mcp-Session-Id: {id}\r\n"));
        format!(
            "{method} /mcp/{} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\n{}{more}",
            self.pane,
            self.port,
            self.key,
            session.collect::<String>(),
        )
    }

    fn post(&self, body: &str) -> Back {
        let more = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        send(self.port, self.head("POST", &more).as_bytes()).expect("an answer")
    }

    fn ask(&self, id: impl Into<Value>, method: &str, params: Value) -> Back {
        let id: Value = id.into();
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.post(&message.to_string())
    }

    fn call(&self, id: impl Into<Value>, tool: &str, arguments: Value) -> Back {
        self.ask(id, "tools/call", json!({"name": tool, "arguments": arguments}))
    }

    /// The text of a call's answer, or of its error.
    #[track_caller]
    fn text(&self, tool: &str, arguments: Value) -> String {
        text(&self.call(1, tool, arguments))
    }

    /// The same on a thread of its own: it waits for somebody.
    fn calls(&self, id: impl Into<Value>, tool: &str, arguments: Value) -> JoinHandle<Back> {
        let (agent, id, tool) = (self.clone(), id.into(), tool.to_owned());
        std::thread::spawn(move || agent.call(id, &tool, arguments))
    }

    fn tells(&self, method: &str, params: Value) -> Back {
        let message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.post(&message.to_string())
    }

    /// Begins a session, which its next requests are in.
    #[track_caller]
    fn begin(&mut self) -> Value {
        self.session = None;
        let back = self.ask(0, "initialize", json!({"protocolVersion": "2025-06-18"}));
        self.session = Some(back.header("mcp-session-id").expect("a session").to_owned());
        back.json()["result"].take()
    }

    fn tools(&self) -> Vec<String> {
        let tools = self.ask(1, "tools/list", json!({})).json();
        let names = tools["result"]["tools"].as_array().unwrap().iter();
        names.map(|tool| tool["name"].as_str().unwrap().to_owned()).collect()
    }

    /// The session's stream, once its first words are there.
    #[track_caller]
    fn stream(&self) -> Events {
        let mut stream = connect(self.port);
        stream.write_all(self.head("GET", "\r\n").as_bytes()).unwrap();
        let mut events = Events(BufReader::new(stream));
        let head = events.next().expect("a head");
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        assert!(head.contains("text/event-stream"), "{head}");
        assert_eq!(events.next().as_deref(), Some(": open"));
        events
    }
}

/// The events of a stream, as chunks carry them.
struct Events(BufReader<TcpStream>);

impl Events {
    /// The next block of lines, up to an empty one. `None`: it has ended.
    fn next(&mut self) -> Option<String> {
        let mut block = Vec::new();
        loop {
            let mut line = String::new();
            if !matches!(self.0.read_line(&mut line), Ok(1..)) {
                return None;
            }
            let line = line.trim_end();
            let is_size = !line.is_empty() && line.bytes().all(|byte| byte.is_ascii_hexdigit());
            match line {
                "" if block.is_empty() => {}
                "" => return Some(block.join("\n")),
                "0" => return None,
                _ if is_size => {}
                line => block.push(line.to_owned()),
            }
        }
    }

    /// Its events from now on, as they come.
    fn heard(mut self) -> mpsc::Receiver<Option<String>> {
        let (tell, told) = mpsc::channel();
        std::thread::spawn(move || {
            loop {
                let next = self.next();
                let is_over = next.is_none();
                if tell.send(next).is_err() || is_over {
                    return;
                }
            }
        });
        told
    }
}

#[track_caller]
fn text(back: &Back) -> String {
    let said = back.json();
    let result = said["result"]["content"][0]["text"].as_str();
    result.or(said["error"]["message"].as_str()).expect("a text").to_owned()
}
