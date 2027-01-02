//! The MCP inspector's state (Swift's `MCPInspector`): the servers the
//! checkout and this machine's agents configure — read, never written — and
//! the ones added here; each one's connection, what it says it is, its
//! tools, resources and prompts, what came back, every message both ways,
//! and the requests it makes of the client. The client is the core's
//! (`overterm_api_script::mcp`); every call to it runs on a thread of its
//! own, its news coming back here.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{Context, Task};
use overterm_api::mcp_config::{self, AddedServers, ServerConfig, Source, Transport};
use overterm_api::mcp_oauth::{Challenge, Store};
use overterm_api_script::mcp::{Answers, Client, Direction, Event, Root, Setup};
use overterm_api_script::mcp_forms::{ElicitationForm, REJECTED_CODE, SamplingRequest};
use overterm_api_script::mcp_inspect::{Prompt, Resource, Tool};
use overterm_api_script::mcp_sign_in::{self, Browser, Fetcher, Session, SignIn};
use overterm_platform::Folder;
use serde_json::{Value, json};

use crate::hub::Apis;

/// The log keeps this many lines, a server.
pub const LOG_LIMIT: usize = 1000;
/// A server's requests and notifications kept at most.
pub const TIMELINE_LIMIT: usize = 500;
/// How long a request of the server's waits for the person.
pub const INCOMING_TIMEOUT: Duration = Duration::from_secs(300);
/// How long a sign-in waits for the browser's redirect.
pub const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
/// The levels `logging/setLevel` takes, as the spec lists them.
pub const LOG_LEVELS: [&str; 8] =
    ["debug", "info", "notice", "warning", "error", "critical", "alert", "emergency"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Connecting,
    Connected,
    Failed(String),
    /// It answered 401: it wants a sign-in.
    SignIn(String),
}

impl State {
    /// As the dot's label says it.
    pub fn word(&self) -> &'static str {
        match self {
            State::Idle => "Not connected",
            State::Connecting => "Connecting",
            State::Connected => "Connected",
            State::Failed(_) => "Failed",
            State::SignIn(_) => "Sign-in wanted",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Tools,
    Resources,
    Prompts,
    Server,
    Log,
}

/// What a request of the server's came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Waiting,
    Answered(Value),
    Ended(String),
}

/// A request the server made of the client.
#[derive(Clone, Debug, PartialEq)]
pub struct Incoming {
    pub id: Value,
    pub method: String,
    pub params: Value,
    pub status: Status,
}

/// What a call came back with.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub value: Value,
    pub duration: Duration,
    pub is_error: bool,
}

/// What is shown of the server picked.
#[derive(Default)]
pub struct Shown {
    pub server_info: Value,
    pub instructions: Option<String>,
    pub tools: Vec<Tool>,
    pub resources: Vec<Resource>,
    pub prompts: Vec<Prompt>,
    pub picked_tool: Option<String>,
    pub picked_resource: Option<String>,
    pub picked_prompt: Option<String>,
    pub problems: Vec<String>,
    pub outcome: Option<Outcome>,
    pub running: bool,
    pub error: Option<String>,
    /// It says it takes `logging/setLevel`.
    pub logs_offered: bool,
    /// The level last set, this connection.
    pub log_level: Option<String>,
}

pub struct Inspector {
    pub servers: Vec<ServerConfig>,
    pub states: HashMap<String, State>,
    pub selected: Option<String>,
    pub tab: Tab,
    pub shown: Shown,
    pub logs: HashMap<String, Vec<(Direction, String)>>,
    pub requests: HashMap<String, Vec<Incoming>>,
    pub notices: HashMap<String, Vec<(String, Value)>>,
    /// The request of the server's shown with its form, by its place.
    pub picked_request: Option<usize>,
    /// What Accept found wrong with the elicitation's form.
    pub elicitation_problems: Vec<String>,
    /// The folders each server is offered: the person's list, empty to start
    /// with, memory only.
    pub roots: HashMap<String, Vec<Root>>,
    /// "Signed in …" for a server holding OAuth tokens.
    pub auth_summary: HashMap<String, String>,
    /// A sign-in going on, for which server.
    pub signing_in: Option<String>,
    /// The 401 a server answered, kept for its sign-in.
    challenges: HashMap<String, Challenge>,
    clients: HashMap<String, Arc<Client>>,
    /// Which connection of a server is the one going on.
    generations: HashMap<String, u64>,
    hearing: HashMap<String, Task<()>>,
    working: Option<Task<()>>,
    checkout: Option<PathBuf>,
}

impl Default for Inspector {
    fn default() -> Self {
        Inspector {
            servers: Vec::new(),
            states: HashMap::new(),
            selected: None,
            tab: Tab::Tools,
            shown: Shown::default(),
            logs: HashMap::new(),
            requests: HashMap::new(),
            notices: HashMap::new(),
            picked_request: None,
            elicitation_problems: Vec::new(),
            roots: HashMap::new(),
            auth_summary: HashMap::new(),
            signing_in: None,
            challenges: HashMap::new(),
            clients: HashMap::new(),
            generations: HashMap::new(),
            hearing: HashMap::new(),
            working: None,
            checkout: None,
        }
    }
}

impl Inspector {
    pub fn server(&self, id: &str) -> Option<&ServerConfig> {
        self.servers.iter().find(|it| it.id() == id)
    }

    pub fn picked(&self) -> Option<&ServerConfig> {
        self.server(self.selected.as_deref()?)
    }

    pub fn state(&self, id: &str) -> State {
        self.states.get(id).cloned().unwrap_or(State::Idle)
    }

    /// How many of the picked server's requests wait for the person.
    pub fn waiting(&self) -> usize {
        let Some(id) = &self.selected else { return 0 };
        let requests = self.requests.get(id).map(Vec::as_slice).unwrap_or_default();
        requests.iter().filter(|it| it.status == Status::Waiting && it.method != "ping").count()
    }

    /// The picked server's requests of the client.
    pub fn server_requests(&self) -> &[Incoming] {
        let Some(id) = &self.selected else { return &[] };
        self.requests.get(id).map(Vec::as_slice).unwrap_or_default()
    }

    /// The request shown with its form.
    pub fn request(&self) -> Option<&Incoming> {
        self.server_requests().get(self.picked_request?)
    }

    /// The roots the picked server is offered.
    pub fn picked_roots(&self) -> &[Root] {
        let Some(id) = &self.selected else { return &[] };
        self.roots.get(id).map(Vec::as_slice).unwrap_or_default()
    }

    /// The checkout, offered as a root with one press — never added by itself.
    pub fn checkout(&self) -> Option<&Path> {
        self.checkout.as_deref()
    }
}

/// What a request of the server's is answered with.
enum Settle {
    Answer(Value),
    Refuse(&'static str),
}

/// A root as typed: a URL with a scheme as it is (a `file:` one as its
/// folder), else a path — `~` the home.
pub fn typed_root(text: &str, home: &Path) -> Option<Root> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(path) = text.strip_prefix("file://") {
        let path = overterm_api::import::percent_decode(path).unwrap_or_else(|| path.to_owned());
        return Some(Root::folder(Path::new(&path)));
    }
    if text.contains("://") {
        return Some(Root { uri: text.to_owned(), name: None });
    }
    let path = match text.strip_prefix('~') {
        Some(rest) => home.join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(text),
    };
    Some(Root::folder(&path))
}

/// The address an HTTP server is signed in at.
fn address_of(server: &ServerConfig) -> Option<String> {
    match &server.transport {
        Transport::Http { url, .. } | Transport::Sse { url, .. } => Some(url.clone()),
        Transport::Stdio { .. } => None,
    }
}

/// The app's browser for a sign-in: the address handed to the interface's
/// thread, which opens it in the person's browser.
struct Opens(futures::channel::mpsc::UnboundedSender<String>);

impl Browser for Opens {
    fn open(&self, url: &str) -> Result<(), overterm_api::mcp_oauth::Failure> {
        self.0
            .unbounded_send(url.to_owned())
            .map_err(|_| overterm_api::mcp_oauth::Failure { message: "The window is gone.".into() })
    }

    fn close(&self) {}
}

/// What a connection's threads tell the page.
enum News {
    Traffic(Direction, String),
    Event(Event),
    ListChanged,
    Connected(Result<Arc<Client>, overterm_api_script::mcp::Failure>),
}

/// The lists read whole: shown at once, a list half there read as "none".
struct Lists {
    logs_offered: bool,
    server_info: Value,
    instructions: Option<String>,
    tools: Vec<Tool>,
    resources: Vec<Resource>,
    prompts: Vec<Prompt>,
}

fn read_lists(client: &Client) -> Result<Lists, String> {
    let capabilities = client.capabilities();
    let has = |name: &str| !capabilities[name].is_null();
    let list = |method: &str, key: &str| client.list(method, key).map_err(|it| it.message);
    let tools = if has("tools") { list("tools/list", "tools")? } else { Vec::new() };
    let mut resources = Vec::new();
    if has("resources") {
        resources =
            list("resources/list", "resources")?.iter().map(|it| Resource::of(it, false)).collect();
        let templates = list("resources/templates/list", "resourceTemplates").unwrap_or_default();
        resources.extend(templates.iter().map(|it| Resource::of(it, true)));
    }
    let prompts = if has("prompts") { list("prompts/list", "prompts")? } else { Vec::new() };
    Ok(Lists {
        logs_offered: has("logging"),
        server_info: client.server_info(),
        instructions: client.instructions(),
        tools: tools.iter().map(Tool::of).collect(),
        resources,
        prompts: prompts.iter().map(Prompt::of).collect(),
    })
}

impl Apis {
    fn added_servers(&self) -> AddedServers {
        let file = self.platform.folders().path(Folder::Support).join("API/MCPServers.json");
        AddedServers { file, secrets: self.store.clone() }
    }

    fn oauth(&self) -> Arc<Store> {
        Arc::new(Store { secrets: self.store.clone() })
    }

    /// Reads them again: the checkout's, the agents', the ones added here.
    pub fn reload_mcp(&mut self, checkout: Option<&Path>, cx: &mut Context<Self>) {
        let home = self.platform.folders().path(Folder::Home).to_owned();
        let environment: BTreeMap<String, String> = self.process();
        let mut servers = mcp_config::discover(checkout, &home, &environment);
        servers.extend(self.added_servers().load());
        let inspector = &mut self.mcp;
        inspector.checkout = checkout.map(Path::to_owned);
        if inspector.servers != servers {
            inspector.servers = servers;
            if inspector.picked().is_none() {
                inspector.selected = None;
            }
            cx.notify();
        }
    }

    /// A server added here: its name, a command or a URL.
    pub fn add_mcp(&mut self, server: ServerConfig, cx: &mut Context<Self>) -> Result<(), String> {
        let added = self.added_servers();
        let mut mine: Vec<ServerConfig> =
            added.load().into_iter().filter(|it| it.name != server.name).collect();
        mine.push(server);
        added.save(&mine).map_err(|why| format!("The server couldn't be kept: {why}"))?;
        let checkout = self.mcp.checkout.clone();
        self.reload_mcp(checkout.as_deref(), cx);
        Ok(())
    }

    pub fn remove_mcp(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(server) = self.mcp.server(id).cloned() else { return Ok(()) };
        self.disconnect_mcp(id, cx);
        self.added_servers().remove(&server).map_err(|why| format!("Couldn't remove it: {why}"))?;
        let checkout = self.mcp.checkout.clone();
        self.reload_mcp(checkout.as_deref(), cx);
        Ok(())
    }

    /// Shown, and connected unless it is.
    pub fn open_mcp(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.mcp.selected.as_deref() != Some(id) {
            self.mcp.selected = Some(id.to_owned());
            self.mcp.shown = Shown::default();
            self.mcp.tab = Tab::Tools;
            self.mcp.picked_request = None;
            self.mcp.elicitation_problems.clear();
        }
        if self.mcp.state(id) == State::Connected {
            return self.refresh_mcp(cx);
        }
        self.connect_mcp(id, cx);
    }

    pub fn connect_mcp(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(config) = self.mcp.server(id).cloned() else { return };
        self.disconnect_mcp(id, cx);
        let net = match self.network() {
            Ok(net) => net,
            Err(why) => {
                self.mcp.states.insert(id.to_owned(), State::Failed(why));
                return cx.notify();
            }
        };
        let generation = self.mcp.generations.get(id).copied().unwrap_or(0) + 1;
        self.mcp.generations.insert(id.to_owned(), generation);
        self.mcp.states.insert(id.to_owned(), State::Connecting);
        let (tell, mut heard) = futures::channel::mpsc::unbounded::<News>();
        let traffic = tell.clone();
        let mut setup = Setup::new(
            config,
            net,
            Arc::new(move |direction, text: &str| {
                let _ = traffic.unbounded_send(News::Traffic(direction, text.to_owned()));
            }),
        );
        let (events, changes) = (tell.clone(), tell.clone());
        setup.on_event = Some(Arc::new(move |event: &Event| {
            let _ = events.unbounded_send(News::Event(event.clone()));
        }));
        setup.on_list_changed = Some(Arc::new(move |_: &str| {
            let _ = changes.unbounded_send(News::ListChanged);
        }));
        setup.environment = self.platform.environment();
        setup.processes = self.processes.clone();
        setup.answers = Answers { roots: true, sampling: true, elicitation: true };
        setup.incoming_timeout = INCOMING_TIMEOUT;
        setup.roots = self.mcp.roots.get(id).cloned().unwrap_or_default();
        // An HTTP server signs in with OAuth when it asks to (a 401): its
        // tokens from the system's store, refreshed as they expire.
        if address_of(&setup.config).is_some() {
            let notes = tell.clone();
            let note: mcp_sign_in::Note = Arc::new(move |text: &str| {
                let _ = notes.unbounded_send(News::Traffic(Direction::Note, text.to_owned()));
            });
            setup.auth = Some(Arc::new(Session::new(id, self.oauth(), setup.net.clone(), note)));
        }
        let connects = move || {
            let connected = Client::connect(setup).map(Arc::new);
            let _ = tell.unbounded_send(News::Connected(connected));
        };
        if let Err(why) = std::thread::Builder::new().name("api mcp connect".into()).spawn(connects)
        {
            self.mcp
                .states
                .insert(id.to_owned(), State::Failed(format!("Couldn't connect: {why}")));
            return cx.notify();
        }
        let server = id.to_owned();
        let task = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(first) = heard.next().await {
                let mut batch = vec![first];
                while let Ok(more) = heard.try_recv() {
                    batch.push(more);
                }
                let alive = this.update(cx, |this, cx| {
                    for news in batch {
                        this.heard_mcp(&server, generation, news, cx);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        self.mcp.hearing.insert(id.to_owned(), task);
        cx.notify();
    }

    fn heard_mcp(&mut self, id: &str, generation: u64, news: News, cx: &mut Context<Self>) {
        if self.mcp.generations.get(id) != Some(&generation) {
            if let News::Connected(Ok(client)) = news {
                close_later(client, cx);
            }
            return;
        }
        match news {
            News::Traffic(direction, text) => {
                let log = self.mcp.logs.entry(id.to_owned()).or_default();
                log.push((direction, text));
                let over = log.len().saturating_sub(LOG_LIMIT);
                log.drain(..over);
            }
            News::Connected(Ok(client)) => {
                self.mcp.clients.insert(id.to_owned(), client);
                self.mcp.states.insert(id.to_owned(), State::Connected);
                self.mcp.challenges.remove(id);
                self.summarize_auth(id);
                if self.mcp.selected.as_deref() == Some(id) {
                    self.refresh_mcp(cx);
                }
            }
            News::Connected(Err(failure)) => {
                let signs_in = failure.message.contains("401")
                    && self.mcp.server(id).and_then(address_of).is_some();
                let state = if let Some(challenge) = failure.challenge.filter(|_| signs_in) {
                    self.mcp.challenges.insert(id.to_owned(), challenge);
                    State::SignIn(failure.message)
                } else {
                    State::Failed(failure.message)
                };
                self.mcp.states.insert(id.to_owned(), state);
            }
            News::ListChanged => {
                if self.mcp.selected.as_deref() == Some(id)
                    && self.mcp.state(id) == State::Connected
                {
                    self.refresh_mcp(cx);
                }
            }
            News::Event(event) => self.mcp_event(id, event),
        }
    }

    fn mcp_event(&mut self, id: &str, event: Event) {
        let picked = self.mcp.selected.as_deref() == Some(id);
        let requests = self.mcp.requests.entry(id.to_owned()).or_default();
        match event {
            Event::Request { id: request, method, params, answered } => {
                let waits = answered.is_none() && method != "ping";
                let status = answered.map_or(Status::Waiting, Status::Answered);
                requests.push(Incoming { id: request, method, params, status });
                let at = requests.len() - 1;
                // The first one waiting is shown, ready to answer.
                if waits && picked {
                    self.mcp.tab = Tab::Server;
                    let shown = self.mcp.picked_request.and_then(|it| requests.get(it));
                    if shown.is_none_or(|it| it.status != Status::Waiting) {
                        self.mcp.picked_request = Some(at);
                        self.mcp.elicitation_problems.clear();
                    }
                }
            }
            Event::Ended { id: request, reason } => {
                let waiting = requests
                    .iter_mut()
                    .rev()
                    .find(|it| it.id == request && it.status == Status::Waiting);
                if let Some(it) = waiting {
                    it.status = Status::Ended(reason);
                }
            }
            Event::Notification { method, params } => {
                if method == "notifications/message" || method == "notifications/progress" {
                    let notices = self.mcp.notices.entry(id.to_owned()).or_default();
                    notices.push((method, params));
                    let over = notices.len().saturating_sub(TIMELINE_LIMIT);
                    notices.drain(..over);
                }
                return;
            }
        }
        let requests = self.mcp.requests.entry(id.to_owned()).or_default();
        if requests.len() > TIMELINE_LIMIT {
            let mut over = requests.len() - TIMELINE_LIMIT;
            requests.retain(|it| {
                let drop = over > 0 && it.status != Status::Waiting;
                over -= usize::from(drop);
                !drop
            });
            if picked {
                self.mcp.picked_request = None;
            }
        }
    }

    /// The picked server's lists read again, whole.
    pub fn refresh_mcp(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.mcp.selected.clone() else { return };
        let Some(client) = self.mcp.clients.get(&id).cloned() else { return };
        let reads = cx.background_executor().spawn(async move { read_lists(&client) });
        self.mcp.working = Some(cx.spawn(async move |this, cx| {
            let read = reads.await;
            let _ = this.update(cx, |this, cx| {
                if this.mcp.selected.as_deref() != Some(id.as_str()) {
                    return;
                }
                let shown = &mut this.mcp.shown;
                match read {
                    Ok(lists) => {
                        shown.server_info = lists.server_info;
                        shown.instructions = lists.instructions;
                        shown.tools = lists.tools;
                        shown.resources = lists.resources;
                        shown.prompts = lists.prompts;
                        shown.logs_offered = lists.logs_offered;
                        shown.error = None;
                    }
                    Err(why) => shown.error = Some(why),
                }
                cx.notify();
            });
        }));
    }

    /// Something asked of the picked server, off this thread: what came
    /// back shown as its outcome.
    fn perform_mcp(
        &mut self,
        work: impl FnOnce(&Client) -> Result<Value, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.mcp.selected.clone() else { return };
        let Some(client) = self.mcp.clients.get(&id).cloned() else { return };
        self.mcp.shown.running = true;
        self.mcp.shown.error = None;
        let started = Instant::now();
        // A thread of its own: a call may wait minutes for the person, who
        // answers the server's question meanwhile.
        let (finished, works) = futures::channel::oneshot::channel();
        let calls = move || {
            let _ = finished.send(work(&client));
        };
        if let Err(why) = std::thread::Builder::new().name("api mcp call".into()).spawn(calls) {
            self.mcp.shown.running = false;
            self.mcp.shown.error = Some(format!("Couldn't call it: {why}"));
            return cx.notify();
        }
        let task = cx.spawn(async move |this, cx| {
            let done = works.await.unwrap_or_else(|_| Err("The call stopped.".into()));
            let _ = this.update(cx, |this, cx| {
                if this.mcp.selected.as_deref() != Some(id.as_str()) {
                    return;
                }
                let shown = &mut this.mcp.shown;
                shown.running = false;
                match done {
                    Ok(value) => {
                        let is_error = value["isError"].as_bool() == Some(true);
                        shown.outcome =
                            Some(Outcome { value, duration: started.elapsed(), is_error });
                    }
                    Err(why) => {
                        shown.error = Some(why);
                        shown.outcome = None;
                    }
                }
                cx.notify();
            });
        });
        self.mcp.working = Some(task);
        cx.notify();
    }

    /// Calls the picked tool with `arguments` as typed: its required
    /// arguments and their types checked first, said inline.
    pub fn call_mcp_tool(&mut self, arguments: &str, cx: &mut Context<Self>) {
        let Some(name) = self.mcp.shown.picked_tool.clone() else { return };
        let schema = self.mcp.shown.tools.iter().find(|it| it.name == name);
        let schema = schema.map(|it| it.input_schema.clone()).unwrap_or(Value::Null);
        self.mcp.shown.problems = overterm_api_script::mcp_inspect::problems(arguments, &schema);
        if !self.mcp.shown.problems.is_empty() {
            return cx.notify();
        }
        let Ok(arguments) = serde_json::from_str::<Value>(arguments) else { return };
        self.perform_mcp(
            move |client| client.call_tool(&name, arguments).map_err(|it| it.message),
            cx,
        );
    }

    pub fn read_mcp_resource(&mut self, uri: &str, cx: &mut Context<Self>) {
        let uri = uri.trim().to_owned();
        if uri.is_empty() {
            return;
        }
        self.perform_mcp(move |client| client.read_resource(&uri).map_err(|it| it.message), cx);
    }

    pub fn get_mcp_prompt(&mut self, arguments: BTreeMap<String, String>, cx: &mut Context<Self>) {
        let Some(name) = self.mcp.shown.picked_prompt.clone() else { return };
        let arguments: BTreeMap<String, String> =
            arguments.into_iter().filter(|(_, value)| !value.is_empty()).collect();
        self.perform_mcp(
            move |client| client.get_prompt(&name, &arguments).map_err(|it| it.message),
            cx,
        );
    }

    /// A request of the server's declined: sampling refused, elicitation
    /// answered `decline`.
    pub fn decline_mcp(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(request) = self.mcp.server_requests().get(at) else { return };
        let settle = if request.method == "sampling/createMessage" {
            Settle::Refuse("The person declined the sampling request.")
        } else {
            Settle::Answer(ElicitationForm::result("decline", None))
        };
        self.settle_mcp(at, settle, cx);
    }

    /// An elicitation cancelled: answered `cancel`.
    pub fn cancel_mcp_elicitation(&mut self, at: usize, cx: &mut Context<Self>) {
        self.settle_mcp(at, Settle::Answer(ElicitationForm::result("cancel", None)), cx);
    }

    /// An elicitation accepted with the form's values: checked first, what
    /// is wrong said and nothing sent.
    pub fn accept_mcp_elicitation(
        &mut self,
        at: usize,
        values: &BTreeMap<String, Value>,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = self.mcp.server_requests().get(at) else { return };
        let form = ElicitationForm::make(&request.params);
        self.mcp.elicitation_problems = form.problems(values);
        if !self.mcp.elicitation_problems.is_empty() {
            return cx.notify();
        }
        let answer = ElicitationForm::result("accept", Some(form.content(values)));
        self.settle_mcp(at, Settle::Answer(answer), cx);
    }

    /// A sampling request answered by the person's own reply: no model is
    /// called.
    pub fn reply_mcp_sampling(
        &mut self,
        at: usize,
        model: &str,
        role: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let answer = SamplingRequest::result(model, role, text);
        self.settle_mcp(at, Settle::Answer(answer), cx);
    }

    fn settle_mcp(&mut self, at: usize, settle: Settle, cx: &mut Context<Self>) {
        let Some(id) = self.mcp.selected.clone() else { return };
        let Some(client) = self.mcp.clients.get(&id).cloned() else { return };
        let Some(request) = self.mcp.requests.get(&id).and_then(|it| it.get(at)).cloned() else {
            return;
        };
        if request.status != Status::Waiting {
            return;
        }
        self.mcp.elicitation_problems.clear();
        let said = match &settle {
            Settle::Answer(answer) => answer.clone(),
            Settle::Refuse(message) => {
                json!({"error": {"code": REJECTED_CODE, "message": message}})
            }
        };
        let sends = cx.background_executor().spawn(async move {
            match settle {
                Settle::Answer(answer) => client.answer(&request.id, answer),
                Settle::Refuse(message) => client.refuse(&request.id, REJECTED_CODE, message),
            }
        });
        cx.spawn(async move |this, cx| {
            let sent = sends.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(it) = this.mcp.requests.get_mut(&id).and_then(|it| it.get_mut(at)) {
                    it.status = if sent {
                        Status::Answered(said)
                    } else {
                        Status::Ended("It no longer waits for an answer.".into())
                    };
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A root added for the picked server, the server told its list changed.
    pub fn add_mcp_root(&mut self, root: Root, cx: &mut Context<Self>) {
        let mut roots = self.mcp.picked_roots().to_vec();
        if !roots.iter().any(|it| it.uri == root.uri) {
            roots.push(root);
        }
        self.set_mcp_roots(roots, cx);
    }

    /// A root as typed, for the picked server.
    pub fn add_typed_mcp_root(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let home = self.platform.folders().path(Folder::Home).to_owned();
        let Some(root) = typed_root(text, &home) else { return false };
        self.add_mcp_root(root, cx);
        true
    }

    pub fn remove_mcp_root(&mut self, uri: &str, cx: &mut Context<Self>) {
        let roots = self.mcp.picked_roots().iter().filter(|it| it.uri != uri).cloned().collect();
        self.set_mcp_roots(roots, cx);
    }

    fn set_mcp_roots(&mut self, roots: Vec<Root>, cx: &mut Context<Self>) {
        let Some(id) = self.mcp.selected.clone() else { return };
        self.mcp.roots.insert(id.clone(), roots.clone());
        if let Some(client) = self.mcp.clients.get(&id).cloned() {
            cx.background_executor().spawn(async move { client.set_roots(roots) }).detach();
        }
        cx.notify();
    }

    /// `logging/setLevel`, where the server offers logging.
    pub fn set_mcp_log_level(&mut self, level: &str, cx: &mut Context<Self>) {
        let Some(id) = self.mcp.selected.clone() else { return };
        let Some(client) = self.mcp.clients.get(&id).cloned() else { return };
        if !self.mcp.shown.logs_offered {
            return;
        }
        self.mcp.shown.log_level = Some(level.to_owned());
        let params = json!({"level": level});
        cx.background_executor()
            .spawn(async move {
                let _ = client.request("logging/setLevel", Some(params));
            })
            .detach();
        cx.notify();
    }

    pub fn clear_mcp_timeline(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.mcp.selected.clone() else { return };
        if let Some(requests) = self.mcp.requests.get_mut(&id) {
            requests.retain(|it| it.status == Status::Waiting);
        }
        self.mcp.notices.remove(&id);
        self.mcp.picked_request = None;
        cx.notify();
    }

    // MARK: Signing in (MCP authorization)

    fn summarize_auth(&mut self, id: &str) {
        let Some(tokens) = self.oauth().tokens(id) else {
            self.mcp.auth_summary.remove(id);
            return;
        };
        let mut said = format!("Signed in with OAuth at {}", tokens.issuer);
        if let Some(at) = tokens.expires_at {
            let minutes = ((at - mcp_sign_in::now()) / 60.0).round().max(0.0) as i64;
            said.push_str(&format!(" · the token expires in {minutes} min"));
        }
        if tokens.refresh_token.is_some() {
            said.push_str(" · refreshed when it does");
        }
        self.mcp.auth_summary.insert(id.to_owned(), said);
    }

    /// The sign-in: the browser — the person's, or an isolated run's
    /// fetches —, then connected again with the token. `client_id` is one
    /// typed for an issuer that registers no clients.
    pub fn sign_in_mcp(&mut self, id: &str, client_id: Option<String>, cx: &mut Context<Self>) {
        if self.mcp.signing_in.is_some() {
            return;
        }
        let Some(address) = self.mcp.server(id).and_then(address_of) else { return };
        let net = match self.network() {
            Ok(net) => net,
            Err(why) => {
                self.mcp.states.insert(id.to_owned(), State::SignIn(why));
                return cx.notify();
            }
        };
        let (tell, mut heard) = futures::channel::mpsc::unbounded::<String>();
        let browser: Arc<dyn Browser> = if self.platform.is_isolated() {
            Arc::new(Fetcher(net.clone()))
        } else {
            Arc::new(Opens(tell))
        };
        let (notes, mut noted) = futures::channel::mpsc::unbounded::<String>();
        let sign_in = SignIn {
            server: id.to_owned(),
            store: self.oauth(),
            browser,
            net,
            timeout: SIGN_IN_TIMEOUT,
            note: Arc::new(move |text: &str| {
                let _ = notes.unbounded_send(text.to_owned());
            }),
        };
        let challenge = self.mcp.challenges.get(id).cloned();
        let (done, finished) = futures::channel::oneshot::channel();
        let signs_in = move || {
            let signed = sign_in.sign_in(&address, challenge.as_ref(), client_id.as_deref());
            let _ = done.send(signed);
        };
        if let Err(why) = std::thread::Builder::new().name("mcp sign-in".into()).spawn(signs_in) {
            let why = format!("Couldn't sign in: {why}");
            self.mcp.states.insert(id.to_owned(), State::SignIn(why));
            return cx.notify();
        }
        self.mcp.signing_in = Some(id.to_owned());
        let server = id.to_owned();
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(url) = heard.next().await {
                let _ = this.update(cx, |_, cx| cx.open_url(&url));
            }
        })
        .detach();
        let logged = server.clone();
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(note) = noted.next().await {
                let alive = this.update(cx, |this, cx| {
                    let log = this.mcp.logs.entry(logged.clone()).or_default();
                    log.push((Direction::Note, note));
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let signed = finished.await;
            let _ = this.update(cx, |this, cx| {
                this.mcp.signing_in = None;
                match signed {
                    Ok(Ok(_)) => this.connect_mcp(&server, cx),
                    Ok(Err(failure)) => {
                        this.mcp.states.insert(server.clone(), State::SignIn(failure.message));
                    }
                    Err(_) => {
                        let why = "The sign-in stopped.".to_owned();
                        this.mcp.states.insert(server.clone(), State::SignIn(why));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The tokens forgotten (the system store's item removed), and
    /// disconnected.
    pub fn sign_out_mcp(&mut self, id: &str, cx: &mut Context<Self>) {
        self.oauth().set_tokens(None, id);
        self.mcp.auth_summary.remove(id);
        self.disconnect_mcp(id, cx);
    }

    pub fn disconnect_mcp(&mut self, id: &str, cx: &mut Context<Self>) {
        *self.mcp.generations.entry(id.to_owned()).or_default() += 1;
        self.mcp.hearing.remove(id);
        if let Some(client) = self.mcp.clients.remove(id) {
            close_later(client, cx);
        }
        self.mcp.states.insert(id.to_owned(), State::Idle);
        cx.notify();
    }

    pub fn clear_mcp_log(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = &self.mcp.selected {
            self.mcp.logs.remove(id);
            cx.notify();
        }
    }
}

/// Closed off this thread: an HTTP server's session ends with a request.
fn close_later(client: Arc<Client>, cx: &mut Context<Apis>) {
    cx.background_executor().spawn(async move { client.close() }).detach();
}

/// A server added here from what was typed: a URL is reached over HTTP,
/// anything else is a command, its words split at spaces.
pub fn typed_server(name: &str, reach: &str) -> Result<ServerConfig, String> {
    let name = name.trim();
    let reach = reach.trim();
    if name.is_empty() {
        return Err("Name the server.".into());
    }
    if reach.is_empty() {
        return Err("Type its command, or its URL.".into());
    }
    let transport = if reach.starts_with("http://") || reach.starts_with("https://") {
        mcp_config::Transport::Http { url: reach.to_owned(), headers: BTreeMap::new() }
    } else {
        let mut words = reach.split_whitespace().map(str::to_owned);
        let command = words.next().unwrap_or_default();
        mcp_config::Transport::Stdio { command, args: words.collect(), env: BTreeMap::new() }
    };
    Ok(ServerConfig { name: name.to_owned(), source: Source::Overterm, transport, directory: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_server_is_a_url_or_a_command() {
        let http = typed_server(" docs ", "https://x.test/mcp").unwrap();
        assert_eq!(http.id(), "overterm:docs");
        assert_eq!(http.transport.kind(), "http");
        let stdio = typed_server("fs", "npx -y server-fs /tmp").unwrap();
        assert_eq!(stdio.transport.summary(), "npx -y server-fs /tmp");
        assert_eq!(typed_server("", "x").unwrap_err(), "Name the server.");
        assert_eq!(typed_server("a", " ").unwrap_err(), "Type its command, or its URL.");
    }
}
