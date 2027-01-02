//! The app's API client: what the windows share — the environment picked for
//! each collection, the settings, the store an environment's secrets are kept
//! in. Nothing is read before a window shows the page; nothing of Overterm's is
//! written into a collection, nor anywhere else on disk for it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, EntityId, Task};
use overterm_api::bru::BruFile;
use overterm_api::collection::Collection;
use overterm_api::response::StreamEvent;
use overterm_api::secrets::EnvironmentSecrets;
use overterm_api::websocket::WebSocketPlan;
use overterm_api_script::client::{Client, Telling};
use overterm_api_script::execution::{RunResult, run_request};
use overterm_api_script::history::{self, Entry};
use overterm_api_script::websocket;
use overterm_net::Net;
use overterm_platform::Platform;
use overterm_platform::secrets::SecretStore;

use crate::send::{self, Around, Left};

/// What the app's API client is made from.
#[derive(Clone)]
pub struct Ground {
    pub platform: Platform,
    /// What runs protoc for a gRPC request's .proto files.
    pub processes: overterm_platform::process::Processes,
}

/// What Settings ▸ API Client says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wishes {
    /// `api.enabled`.
    pub is_on: bool,
    /// `api.discoverServers`: a tab's ports asked for an OpenAPI document.
    pub discover_servers: bool,
    /// `api.timeout`, in seconds.
    pub timeout: f64,
    /// `api.followRedirects`.
    pub follow_redirects: bool,
    /// `api.verifyTLS`.
    pub verify_tls: bool,
}

impl Default for Wishes {
    fn default() -> Self {
        Self {
            is_on: true,
            discover_servers: true,
            timeout: 30.0,
            follow_redirects: true,
            verify_tls: true,
        }
    }
}

pub struct Apis {
    /// For a request's file: its watchers, its home.
    pub platform: Platform,
    pub secrets: Arc<EnvironmentSecrets>,
    pub wishes: Wishes,
    /// The environment picked for a collection, by its root: for the session,
    /// never in the collection's files.
    picked: HashMap<PathBuf, Option<String>>,
    /// The pages on screen.
    shown: HashSet<EntityId>,
    /// Made at the first send.
    net: Option<Net>,
    /// A collection's client, by its root: its cookies stay together.
    clients: HashMap<PathBuf, Arc<Client>>,
    /// What a collection's runs left for the runs after them.
    pub(crate) left: HashMap<PathBuf, Left>,
    /// A request's last result and its responses, newest first, by its file:
    /// for the session.
    pub results: HashMap<PathBuf, RunResult>,
    pub history: HashMap<PathBuf, Vec<Entry>>,
    /// The sends going on, by file: which one, its work, and what hears its
    /// event stream.
    sending: HashMap<PathBuf, (u64, Task<()>, Task<()>)>,
    /// The events of an event stream going on, as they came, by file: the
    /// response half shows them before the stream ends (Swift's
    /// `liveEvents`); gone when its result comes.
    streaming: HashMap<PathBuf, Vec<StreamEvent>>,
    sends: u64,
    /// Why the network couldn't be had.
    pub cannot: Option<String>,
    /// The environments marked production, in Overterm's own folder.
    pub marks: std::cell::RefCell<crate::marks::Marks>,
    /// WebSocket requests' sockets and transcripts, by file: while the
    /// request is open.
    pub sockets: HashMap<PathBuf, crate::socket::Session>,
    _sockets: HashMap<PathBuf, Task<()>>,
    /// gRPC: the servers' methods read, each request's call.
    pub(crate) rpc: crate::rpc::Rpc,
    /// What runs protoc; none in a test that doesn't give one.
    pub(crate) runner: Option<overterm_platform::process::Runner>,
    /// GraphQL servers' schemas, by the URL they were read from.
    pub schemas: HashMap<String, crate::graphql::Known>,
    _schemas: HashMap<String, Task<()>>,
    /// The collections' mock servers running, by root.
    pub(crate) mocks: HashMap<PathBuf, crate::mock::Mock>,
    pub(crate) _mocks: HashMap<PathBuf, Task<()>>,
    /// The MCP servers, and the one inspected.
    pub mcp: crate::mcp::Inspector,
    /// What starts a stdio MCP server; none in a test that doesn't give one.
    pub(crate) processes: Option<overterm_platform::process::Processes>,
    /// The system's store of secrets: added MCP servers' values.
    pub(crate) store: Arc<dyn SecretStore>,
    /// New requests not saved yet: each draft's file, and the folder it
    /// lands in.
    pub(crate) drafts: HashMap<PathBuf, PathBuf>,
    /// What a checkout offers to import, and which checkout.
    pub(crate) discovered: Option<(PathBuf, Vec<overterm_api::discovery::Source>)>,
    pub(crate) _discovering: Option<Task<()>>,
    /// Who says the ports a checkout's tabs listen on.
    pub(crate) ports: Option<crate::discovery::Ports>,
    /// The title of an agent's run going on (`api_run`).
    pub(crate) agent_run: Option<String>,
    /// Requests' baselines, for the session (`api_compare`).
    pub(crate) baselines: HashMap<PathBuf, overterm_api_script::history::Baseline>,
}

/// What a run starts from.
#[derive(Clone)]
pub struct Snapshot {
    pub collection: Collection,
    pub environment: Option<String>,
    pub values: std::collections::BTreeMap<String, String>,
    pub process: std::collections::BTreeMap<String, String>,
    pub wishes: Wishes,
    pub left: Left,
    /// The collection's hosts whose certificates aren't checked.
    pub relaxed: std::collections::BTreeSet<String>,
}

impl Snapshot {
    /// A request's setup in the run, from its file on disk and what the run
    /// has left so far.
    pub fn setup(&self, file: &BruFile, path: &Path) -> overterm_api_script::execution::Setup {
        let around = Around {
            collection: Some(&self.collection),
            environment: self.environment.clone(),
            environment_values: self.values.clone(),
            left: Some(&self.left),
            process: self.process.clone(),
            wishes: self.wishes,
            relaxed: self.relaxed.clone(),
            boundary: boundary(),
        };
        send::setup(file, path, around)
    }
}

/// A send asked for: the request as the editor holds it.
pub struct Ask {
    pub path: PathBuf,
    pub file: BruFile,
    pub collection: Option<Collection>,
}

impl Apis {
    pub fn new(ground: Ground, cx: &mut App) -> Entity<Self> {
        let secrets = ground.platform.secrets();
        let apis = Self::over(ground.platform, secrets, cx);
        let runner = overterm_platform::process::Runner::new(&ground.processes, 1);
        apis.update(cx, |it, _| {
            it.runner = Some(runner);
            it.processes = Some(ground.processes.clone());
        });
        apis
    }

    /// Over a store of secrets made elsewhere: a test's, in memory.
    pub fn over(platform: Platform, secrets: Arc<dyn SecretStore>, cx: &mut App) -> Entity<Self> {
        let app_id = platform.app().id;
        let store = secrets.clone();
        let secrets = Arc::new(EnvironmentSecrets::open(secrets, app_id));
        let folder = platform.folders().path(overterm_platform::Folder::Support);
        let marks = crate::marks::Marks::new(folder.join("api-environments.json"));
        cx.new(|_| Self {
            platform,
            secrets,
            wishes: Wishes::default(),
            picked: HashMap::new(),
            shown: HashSet::new(),
            net: None,
            clients: HashMap::new(),
            left: HashMap::new(),
            results: HashMap::new(),
            history: HashMap::new(),
            sending: HashMap::new(),
            streaming: HashMap::new(),
            sockets: HashMap::new(),
            rpc: crate::rpc::Rpc::default(),
            runner: None,
            _sockets: HashMap::new(),
            sends: 0,
            cannot: None,
            marks: std::cell::RefCell::new(marks),
            schemas: HashMap::new(),
            _schemas: HashMap::new(),
            mocks: HashMap::new(),
            _mocks: HashMap::new(),
            mcp: crate::mcp::Inspector::default(),
            processes: None,
            store,
            drafts: HashMap::new(),
            discovered: None,
            _discovering: None,
            ports: None,
            agent_run: None,
            baselines: HashMap::new(),
        })
    }

    pub fn set(&mut self, wishes: Wishes, cx: &mut Context<Self>) {
        if self.wishes != wishes {
            self.wishes = wishes;
            cx.notify();
        }
    }

    pub(crate) fn show(&mut self, page: EntityId, is_shown: bool) {
        if is_shown {
            self.shown.insert(page);
        } else {
            self.shown.remove(&page);
        }
    }

    pub fn is_shown(&self) -> bool {
        !self.shown.is_empty()
    }

    /// The environment Send uses for `collection`: the one picked, while the
    /// collection still has it (Swift's `pickedEnvironment`).
    pub fn environment(&self, collection: &Collection) -> Option<String> {
        let name = self.picked.get(&collection.root)?.as_ref()?;
        collection.environments.iter().any(|it| it.name == *name).then(|| name.clone())
    }

    /// The environment Send uses for `collection`, where it is production.
    pub fn production(&self, collection: &Collection) -> Option<String> {
        let name = self.environment(collection)?;
        self.marks.borrow_mut().is_marked(&name, &collection.name).then_some(name)
    }

    pub fn is_marked(&self, environment: &str, collection: &Collection) -> bool {
        self.marks.borrow_mut().is_marked(environment, &collection.name)
    }

    /// As it is after a start that finds `text` in the marks' file.
    #[cfg(test)]
    pub fn start_with_marks(&self, text: &str) {
        let file = self.marks.borrow().file.clone();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        *self.marks.borrow_mut() = crate::marks::Marks::new(file);
    }

    /// Else every environment counts as production.
    pub fn are_marks_read(&self) -> bool {
        self.marks.borrow_mut().is_read()
    }

    /// How a production environment is named where a send to it is asked.
    pub fn scope(&self, environment: &str, collection: &str) -> String {
        crate::marks::scope(environment, collection, self.are_marks_read())
    }

    /// Marks an environment production, or takes the mark off: in Overterm's
    /// folder, never in the collection's files. What the person should hear of it.
    pub fn mark(
        &mut self,
        on: bool,
        environment: &str,
        collection: &Collection,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        cx.notify();
        match self.marks.borrow_mut().set(on, environment, &collection.name) {
            Ok(None) => None,
            Ok(Some(aside)) => Some(format!(
                "The marks begin anew. The file that couldn't be read is kept as {}: mark your \
                 other production environments again.",
                aside.display()
            )),
            Err(why) => Some(format!("The mark couldn't be kept: {why}")),
        }
    }

    /// The environment picked for a collection inside `top` — the first by its root where
    /// several are —: what a checkout's working set keeps of the API client.
    pub fn picked_within(&self, top: &Path) -> Option<String> {
        let mut inside: Vec<(&PathBuf, &String)> = self
            .picked
            .iter()
            .filter(|(root, _)| root.starts_with(top))
            .filter_map(|(root, name)| Some((root, name.as_ref()?)))
            .collect();
        inside.sort();
        inside.first().map(|(_, name)| (*name).clone())
    }

    pub fn pick(&mut self, root: &Path, name: Option<String>, cx: &mut Context<Self>) {
        self.picked.insert(root.to_owned(), name);
        cx.notify();
    }

    pub fn is_sending(&self, path: &Path) -> bool {
        self.sending.contains_key(path)
    }

    /// The events of `path`'s stream going on; `None` when none is.
    pub fn live_events(&self, path: &Path) -> Option<&[StreamEvent]> {
        self.streaming.get(path).map(Vec::as_slice)
    }

    /// What a send of `ask` would be given now.
    pub fn setup(&self, ask: &Ask) -> overterm_api_script::execution::Setup {
        let environment = ask.collection.as_ref().and_then(|it| self.environment(it));
        self.setup_in(ask, environment)
    }

    /// What a send of `ask` would be given in `environment`, fixed: an
    /// agent's choice is never "the panel's, whatever that is by then".
    pub fn setup_in(
        &self,
        ask: &Ask,
        environment: Option<String>,
    ) -> overterm_api_script::execution::Setup {
        let collection = ask.collection.as_ref();
        let left = collection.and_then(|it| self.left.get(&it.root));
        let values = collection
            .map(|it| send::environment_values(it, environment.as_deref(), &self.secrets, left))
            .unwrap_or_default();
        let process = self.process();
        let around = Around {
            collection,
            environment,
            environment_values: values,
            left,
            process,
            wishes: self.wishes,
            relaxed: self.relaxed(collection),
            boundary: boundary(),
        };
        // A draft is sent from the folder it was started in.
        send::setup(&ask.file, &self.place(&ask.path), around)
    }

    /// Keeps `value` as a secret of `environment` — the store first, read
    /// back, then its name in the environment's `vars:secret` — by `name`
    /// or the first free one after it (Swift's `addSecret`). The name kept.
    pub fn add_secret(
        &self,
        collection: &Collection,
        environment: &str,
        name: &str,
        value: &str,
        shadowing: &std::collections::BTreeMap<String, String>,
    ) -> Result<String, String> {
        let found = collection.environments.iter().find(|it| it.name == environment);
        let Some(found) = found else {
            return Err(format!("The environment “{environment}” isn't there any more."));
        };
        let mut file = std::fs::read_to_string(&found.path)
            .map(|text| BruFile::parse(&text))
            .map_err(|_| format!("The environment “{environment}” isn't there any more."))?;
        let plain = overterm_api::variables::Variables::map(&file.pairs("vars"));
        let mut above = shadowing.clone();
        if let Some(left) = self.left.get(&collection.root) {
            above.extend(left.environment.get(environment).cloned().unwrap_or_default());
            above.extend(left.runtime.clone());
        }
        let root = &collection.root;
        let stored = |name: &str| self.secrets.value(root, environment, name);
        let names = file.secret_names();
        let chosen = crate::form::free_secret_name(name, value, &plain, &names, stored, &above)?;
        // The store first, read back: one that refused leaves the file and
        // the literal where they were, rather than a secret that is nothing.
        self.secrets.set(Some(value), root, environment, &chosen);
        if stored(&chosen).as_deref() != Some(value) {
            return Err(format!(
                "The secret store didn't keep {{{{{chosen}}}}}'s value, so the value stays where it was."
            ));
        }
        if !names.contains(&chosen) {
            let mut names = names;
            names.push(chosen.clone());
            file.set_list(crate::form::SECRETS, names);
            std::fs::write(&found.path, file.text())
                .map_err(|why| format!("The environment couldn't be written: {why}"))?;
        }
        Ok(chosen)
    }

    /// Whether `text` holds a secret: a value an environment of `collection`
    /// keeps in the store, or what looks like a credential (Swift's
    /// `holdsSecret`).
    pub fn holds_secret(&self, collection: Option<&Collection>, text: &str) -> bool {
        if overterm_masking::has_credential(text) {
            return true;
        }
        let Some(collection) = collection else { return false };
        collection.environments.iter().any(|environment| {
            let Some(file) = send::environment_file(collection, &environment.name) else {
                return false;
            };
            file.secret_names().iter().any(|name| {
                self.secrets
                    .value(&collection.root, &environment.name, name)
                    .is_some_and(|value| value.chars().count() >= 4 && text.contains(&value))
            })
        })
    }

    /// Where a GraphQL request's schema is read from, and what is known of it.
    pub fn schema(&self, ask: &Ask) -> Result<(String, Option<crate::graphql::Known>), String> {
        let plan = crate::graphql::introspection(ask, &self.setup(ask))?;
        let known = self.schemas.get(&plan.url).cloned();
        Ok((plan.url, known))
    }

    /// Reads a GraphQL request's schema by introspection, unless it was read
    /// or is being read (or `again`); a failure is tried again.
    pub fn read_schema(&mut self, ask: &Ask, again: bool, cx: &mut Context<Self>) {
        use crate::graphql::Known;
        let setup = self.setup(ask);
        let Ok(plan) = crate::graphql::introspection(ask, &setup) else { return };
        let key = plan.url.clone();
        if !again && matches!(self.schemas.get(&key), Some(Known::Read(_) | Known::Reading)) {
            return;
        }
        let root = ask.collection.as_ref().map(|it| it.root.clone()).unwrap_or_default();
        let client = match self.client(&root) {
            Ok(client) => client,
            Err(why) => {
                self.schemas.insert(key, Known::Failed(why));
                return cx.notify();
            }
        };
        self.schemas.insert(key.clone(), Known::Reading);
        let options = setup.options.clone();
        let work = cx.background_executor().spawn(async move {
            use overterm_api_script::execution::Sender as _;
            match client.send(&plan, &options) {
                Ok(response) => crate::graphql::read(response.status, &response.body),
                Err(why) => Known::Failed(why),
            }
        });
        let told = key.clone();
        let task = cx.spawn(async move |this, cx| {
            let known = work.await;
            let _ = this.update(cx, |this, cx| {
                this.schemas.insert(told, known);
                cx.notify();
            });
        });
        self._schemas.insert(key, task);
        cx.notify();
    }

    /// What a run of `collection` starts from, read now: the environment and
    /// its values, the program's environment, what runs before left.
    pub fn snapshot(&self, collection: &Collection) -> Snapshot {
        self.snapshot_in(collection, self.environment(collection))
    }

    /// The same in `environment`, fixed.
    pub fn snapshot_in(&self, collection: &Collection, environment: Option<String>) -> Snapshot {
        let left = self.left.get(&collection.root).cloned().unwrap_or_default();
        let values = send::environment_values(
            collection,
            environment.as_deref(),
            &self.secrets,
            Some(&left),
        );
        Snapshot {
            collection: collection.clone(),
            environment,
            values,
            process: self.process(),
            wishes: self.wishes,
            left,
            relaxed: self.relaxed(Some(collection)),
        }
    }

    /// The collection's TLS exceptions: Overterm's folder, never the
    /// collection's files.
    pub fn tls(&self) -> overterm_api::tls_exceptions::TlsExceptions {
        let folder = self.platform.folders().path(overterm_platform::Folder::Support);
        overterm_api::tls_exceptions::TlsExceptions::new(folder.join("API/RelaxedTLS.json"))
    }

    /// The hosts `collection` lets through unchecked.
    pub fn relaxed(&self, collection: Option<&Collection>) -> std::collections::BTreeSet<String> {
        collection.map(|it| self.tls().relaxed(&it.root)).unwrap_or_default()
    }

    pub(crate) fn process(&self) -> std::collections::BTreeMap<String, String> {
        self.platform
            .environment()
            .iter()
            .map(|(name, value)| {
                (name.to_string_lossy().into_owned(), value.to_string_lossy().into_owned())
            })
            .collect()
    }

    /// What a run left, and its requests' results, kept as a send's are.
    pub fn ran(
        &mut self,
        root: &Path,
        left: Left,
        results: Vec<(PathBuf, RunResult)>,
        cx: &mut Context<Self>,
    ) {
        self.left.insert(root.to_owned(), left);
        for (path, result) in results {
            let entry = Entry::new(&result, jiff::Timestamp::now());
            let list = self.history.get(&path).cloned().unwrap_or_default();
            self.history.insert(path.clone(), history::adding(entry, &list));
            self.results.insert(path, result);
        }
        cx.notify();
    }

    pub(crate) fn network(&mut self) -> Result<Net, String> {
        if let Some(net) = &self.net {
            return Ok(net.clone());
        }
        let net = Net::new().map_err(|it| format!("No network: {it}"))?;
        self.net = Some(net.clone());
        Ok(net)
    }

    pub(crate) fn client(&mut self, root: &Path) -> Result<Arc<Client>, String> {
        if let Some(client) = self.clients.get(root) {
            return Ok(client.clone());
        }
        let client = Arc::new(Client::new(self.network()?));
        self.clients.insert(root.to_owned(), client.clone());
        Ok(client)
    }

    /// Sends the request, off this thread; its result and its place in the
    /// history come when it is answered. A send of the same request going on
    /// is let go.
    pub fn send(&mut self, ask: Ask, cx: &mut Context<Self>) {
        let setup = self.setup(&ask);
        let root = ask.collection.as_ref().map(|it| it.root.clone()).unwrap_or_default();
        let client = match self.client(&root) {
            Ok(client) => client,
            Err(why) => {
                self.cannot = Some(why);
                return cx.notify();
            }
        };
        self.sends += 1;
        let token = self.sends;
        let path = ask.path.clone();
        let run = setup.clone();
        let (tell, mut heard) = futures::channel::mpsc::unbounded::<StreamEvent>();
        // A thread of its own: an event stream may go on for as long as the
        // server keeps it open, and a pool's worker mustn't be held that long.
        let (answer, work) = futures::channel::oneshot::channel();
        let sends = move || {
            let telling = Telling {
                client: &client,
                on_event: Box::new(move |event| {
                    let _ = tell.unbounded_send(event.clone());
                }),
            };
            let _ = answer.send(run_request(&run, &telling));
        };
        if let Err(why) = std::thread::Builder::new().name("api send".into()).spawn(sends) {
            self.cannot = Some(format!("Couldn't send: {why}"));
            return cx.notify();
        }
        let listened = path.clone();
        // What came while the last batch was shown is shown together: a fast
        // stream repaints once a turn, not once an event.
        let listen = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(first) = heard.next().await {
                let mut batch = vec![first];
                while let Ok(more) = heard.try_recv() {
                    batch.push(more);
                }
                let shown = this.update(cx, |this, cx| {
                    if this.sending.get(&listened).is_some_and(|(it, ..)| *it == token) {
                        this.streaming.entry(listened.clone()).or_default().extend(batch);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        });
        let task = cx.spawn(async move |this, cx| {
            let result = work.await.unwrap_or_else(|_| RunResult {
                error: Some("The send ended before it was answered.".into()),
                ..RunResult::default()
            });
            let _ = this.update(cx, |this, cx| {
                if this.sending.get(&path).is_some_and(|(it, ..)| *it == token) {
                    this.sending.remove(&path);
                    this.streaming.remove(&path);
                    this.record_sent(&path, &root, &setup, result, cx);
                }
            });
        });
        self.streaming.remove(&ask.path);
        self.sending.insert(ask.path, (token, task, listen));
        cx.notify();
    }

    /// Gives up the request's send: what an event stream had sent comes back as
    /// its result.
    pub fn stop(&mut self, path: &Path, root: Option<&Path>) {
        if let Some(client) = root.and_then(|it| self.clients.get(it)) {
            client.stop();
        }
        let _ = path;
    }

    pub(crate) fn record_sent(
        &mut self,
        path: &Path,
        root: &Path,
        setup: &overterm_api_script::execution::Setup,
        result: RunResult,
        cx: &mut Context<Self>,
    ) {
        let entry = Entry::new(&result, jiff::Timestamp::now());
        let list = self.history.get(path).cloned().unwrap_or_default();
        self.history.insert(path.to_owned(), history::adding(entry, &list));
        if setup.collection_root.is_some() {
            self.left.entry(root.to_owned()).or_default().keep(setup, &result);
        }
        self.results.insert(path.to_owned(), result);
        cx.notify();
    }
}

// MARK: WebSocket requests

impl Apis {
    /// The request as Connect would open it, read now — the secret store too:
    /// the collection's cookies as an HTTP request to its host gets them.
    pub fn websocket_plan(&mut self, ask: &Ask) -> Result<WebSocketPlan, String> {
        let setup = self.setup(ask);
        let mut plan = WebSocketPlan::make(&ask.file, &send::context(&setup))?;
        if plan.header("Cookie").is_none() {
            let root = ask.collection.as_ref().map(|it| it.root.clone()).unwrap_or_default();
            let http = plan.url.replacen("wss:", "https:", 1).replacen("ws:", "http:", 1);
            if let Some(cookie) = self.client(&root).ok().and_then(|it| it.cookie_header(&http)) {
                plan.headers.push(("Cookie".into(), cookie));
            }
        }
        Ok(plan)
    }

    /// Opens the request's socket, off this thread; what it tells comes into
    /// the request's transcript. Production is the caller's to have asked.
    pub fn connect(&mut self, ask: &Ask, cx: &mut Context<Self>) {
        let relaxed = self.relaxed(ask.collection.as_ref());
        let options = send::options(&ask.file, &self.wishes, &relaxed);
        let root = ask.collection.as_ref().map(|it| it.root.clone()).unwrap_or_default();
        let agent = self.client(&root).map(|it| it.user_agent.clone()).unwrap_or_default();
        let plan = self.websocket_plan(ask);
        let net = self.network();
        let session = self.sockets.entry(ask.path.clone()).or_default();
        let (plan, net) = match (plan, net) {
            (Ok(plan), Ok(net)) => (plan, net),
            (Err(why), _) | (_, Err(why)) => {
                session.fail(why);
                return cx.notify();
            }
        };
        let generation = session.connecting(&plan.url);
        let (tell, mut heard) = futures::channel::mpsc::unbounded::<SocketNews>();
        let told = tell.clone();
        let opens = move || {
            let hears = move |event| {
                let _ = told.unbounded_send(SocketNews::Event(event));
            };
            let news = match websocket::connect(&net, &plan, &options, &agent, hears) {
                Ok(socket) => SocketNews::Opened(Arc::new(socket)),
                Err(why) => SocketNews::Event(websocket::Event::Failed(why)),
            };
            let _ = tell.unbounded_send(news);
        };
        if let Err(why) = std::thread::Builder::new().name("api websocket".into()).spawn(opens) {
            session.fail(format!("Couldn't connect: {why}"));
            return cx.notify();
        }
        let path = ask.path.clone();
        let task = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(first) = heard.next().await {
                let mut batch = vec![first];
                while let Ok(more) = heard.try_recv() {
                    batch.push(more);
                }
                let kept = this.update(cx, |this, cx| {
                    let Some(session) = this.sockets.get_mut(&path) else { return false };
                    for news in batch {
                        match news {
                            SocketNews::Opened(socket) => session.opened(generation, socket),
                            SocketNews::Event(event) => session.took(generation, event),
                        }
                    }
                    cx.notify();
                    session.generation == generation
                });
                if !matches!(kept, Ok(true)) {
                    break;
                }
            }
        });
        self._sockets.insert(ask.path.clone(), task);
        cx.notify();
    }

    /// Sends `text` as one text frame; what went wrong said in the transcript.
    pub fn send_message(&mut self, path: &Path, text: &str, cx: &mut Context<Self>) {
        let Some(session) = self.sockets.get_mut(path) else { return };
        let Some((socket, generation)) = session.sending(text) else { return };
        cx.notify();
        let text = text.to_owned();
        let work = cx.background_executor().spawn(async move { socket.send(&text) });
        let path = path.to_owned();
        cx.spawn(async move |this, cx| {
            if let Err(why) = work.await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(session) = this.sockets.get_mut(&path)
                        && session.generation == generation
                    {
                        session.note(format!("Not sent: {why}"));
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn disconnect(&mut self, path: &Path, cx: &mut Context<Self>) {
        let socket = self.sockets.get_mut(path).and_then(|it| it.disconnect());
        if let Some(socket) = socket {
            cx.background_executor().spawn(async move { socket.close() }).detach();
        }
        cx.notify();
    }

    /// Its request closed: the socket, or the gRPC call, closed and the
    /// transcript let go.
    pub fn close_socket(&mut self, path: &Path) {
        self._sockets.remove(path);
        self.sockets.remove(path);
        self.close_grpc(path);
    }
}

/// What a socket's threads tell the page.
enum SocketNews {
    Opened(Arc<websocket::Socket>),
    Event(websocket::Event),
}

/// A multipart body's boundary: random, as a browser's.
fn boundary() -> String {
    let mut bytes = [0u8; 12];
    let _ = getrandom::fill(&mut bytes);
    let hex: String = bytes.iter().map(|it| format!("{it:02x}")).collect();
    format!("----OvertermBoundary{hex}")
}
