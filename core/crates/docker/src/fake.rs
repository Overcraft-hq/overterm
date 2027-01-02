//! A Docker engine of the tests' own, on a socket of its own: what Overterm's
//! tests reach instead of a person's Docker. It speaks enough of the Engine
//! API for the client — ping, the lists, inspect, a container's verbs, logs
//! framed and plain, stats and events as streams, errors in the engine's
//! words — and records every request. Plain HTTP/1.1 on threads, no runtime:
//! on a unix socket where the system has them, else TCP on the loopback.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// One request as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub method: String,
    /// With its version and query, as sent.
    pub path: String,
    pub body: Vec<u8>,
}

/// A container the fake engine has.
#[derive(Clone, Debug)]
pub struct FakeContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub tty: bool,
    pub labels: BTreeMap<String, String>,
    /// Its log, a line each: `(stderr, text)`; a timestamp is put first.
    pub log: Vec<(bool, String)>,
    /// Its ports: the one inside, and where it is published on every
    /// address, if it is.
    pub ports: Vec<(u16, Option<u16>)>,
    /// `NAME=value`, as inspect's `Config.Env` lists them.
    pub env: Vec<String>,
    /// When it was made, in seconds.
    pub created: i64,
    /// Its image's ID, as the list says it.
    pub image_id: String,
    /// The volumes it mounts, by name, as the list's `Mounts` says them.
    pub mounts: Vec<String>,
    /// What a one-shot stats read says it uses: percent of one CPU, and
    /// bytes of memory. Its counters go on by as much at every read.
    pub usage: (f64, i64),
    pub stats: StatsAnswer,
    /// Its CPU counter and the system's, as far as they have gone.
    cpu_counters: (i64, i64),
    /// Its files by absolute path: a folder's contents `None`. `/` is there.
    pub files: BTreeMap<String, Option<Vec<u8>>>,
    /// What changed since it started, as `/changes` says: path and kind.
    pub changes: Vec<(String, i64)>,
    /// Its image has a shell: an exec of `sh` runs. Without, 127.
    pub has_shell: bool,
    /// Inspect's `HostConfig`: what `/update` changed lands here.
    pub host_config: Value,
    /// What it was asked to be made of, where it was made here.
    pub made_of: Value,
}

/// How a container's stats are answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatsAnswer {
    #[default]
    Read,
    /// An error, at once.
    Failing,
    /// Nothing, for as long as it stays so (at most 30 seconds): a shim
    /// that stopped answering.
    Never,
}

/// An image the fake engine has.
#[derive(Clone, Debug)]
pub struct FakeImage {
    pub id: String,
    pub tags: Vec<String>,
    /// Go's name, as inspect says it: amd64, arm64.
    pub architecture: String,
    /// `RepoDigests`: `nginx@sha256:…`, what its tag named when pulled.
    pub digests: Vec<String>,
}

impl FakeImage {
    pub fn new(id: &str, tag: &str, architecture: &str) -> FakeImage {
        FakeImage {
            id: id.to_owned(),
            tags: vec![tag.to_owned()],
            architecture: architecture.to_owned(),
            digests: Vec::new(),
        }
    }

    /// As pulled: its repository recorded `digest`.
    pub fn pulled(mut self, digest: &str) -> FakeImage {
        let repository = self.tags[0].rsplit_once(':').map_or(self.tags[0].as_str(), |it| it.0);
        self.digests.push(format!("{repository}@{digest}"));
        self
    }

    fn summary(&self) -> Value {
        json!({"Id": self.id, "RepoTags": self.tags, "RepoDigests": self.digests, "Created": 1, "Size": 1000})
    }
}

impl FakeContainer {
    pub fn new(id: &str, name: &str, image: &str) -> FakeContainer {
        FakeContainer {
            id: id.to_owned(),
            name: name.to_owned(),
            image: image.to_owned(),
            state: "running".to_owned(),
            tty: false,
            labels: BTreeMap::new(),
            log: Vec::new(),
            ports: Vec::new(),
            env: Vec::new(),
            created: 1_700_000_000,
            image_id: "sha256:0000".to_owned(),
            mounts: Vec::new(),
            usage: (10.0, 64 << 20),
            stats: StatsAnswer::Read,
            cpu_counters: (0, 0),
            files: BTreeMap::from([("/".to_owned(), None)]),
            changes: Vec::new(),
            has_shell: true,
            host_config: json!({}),
            made_of: Value::Null,
        }
    }

    /// A file it has, its folders made.
    pub fn file(mut self, path: &str, contents: &str) -> FakeContainer {
        self.put(path, Some(contents.as_bytes().to_vec()));
        self
    }

    fn put(&mut self, path: &str, contents: Option<Vec<u8>>) {
        let mut folder = String::new();
        let parts: Vec<&str> = path.split('/').filter(|it| !it.is_empty()).collect();
        for part in &parts[..parts.len().saturating_sub(1)] {
            folder = format!("{folder}/{part}");
            self.files.entry(folder.clone()).or_insert(None);
        }
        self.files.insert(format!("/{}", parts.join("/")), contents);
    }

    /// `files::SCRIPT`'s output for `folder`, or why not.
    fn listing(&self, folder: &str) -> Result<String, String> {
        let folder = format!("/{}", folder.trim_matches('/'));
        if !matches!(self.files.get(&folder), Some(None)) {
            return Err(format!("No such folder: {folder}\n"));
        }
        let prefix = if folder == "/" { "/".to_owned() } else { format!("{folder}/") };
        let mut out = String::new();
        for (path, contents) in &self.files {
            let Some(name) = path.strip_prefix(&prefix) else { continue };
            if name.is_empty() || name.contains('/') {
                continue;
            }
            match contents {
                Some(data) => out += &format!("f\t{}\t{name}\n", data.len()),
                None => out += &format!("d\t-\t{name}\n"),
            }
        }
        Ok(out)
    }

    /// A one-shot read: no `precpu_stats`, its counters on by a second of
    /// one CPU's system time.
    fn one_shot(&mut self) -> Value {
        const SECOND: i64 = 1_000_000_000;
        let (cpu, system) = self.cpu_counters;
        self.cpu_counters = (cpu + (self.usage.0 / 100.0 * SECOND as f64) as i64, system + SECOND);
        let (cpu, system) = self.cpu_counters;
        json!({
            "read": "2026-01-01T00:00:00Z",
            "cpu_stats": {"cpu_usage": {"total_usage": cpu}, "system_cpu_usage": system, "online_cpus": 1},
            "memory_stats": {"usage": self.usage.1, "limit": 8_i64 << 30},
            "pids_stats": {"current": 3}
        })
    }

    /// One of a compose project's services, made in `folder`.
    pub fn service(mut self, project: &str, service: &str, folder: &str) -> FakeContainer {
        for (name, value) in [
            ("com.docker.compose.project", project),
            ("com.docker.compose.service", service),
            ("com.docker.compose.project.working_dir", folder),
        ] {
            self.labels.insert(name.to_owned(), value.to_owned());
        }
        self
    }

    fn summary(&self) -> Value {
        json!({
            "Id": self.id, "Names": [format!("/{}", self.name)], "Image": self.image, "ImageID": self.image_id,
            "Created": self.created, "State": self.state,
            "Status": if self.state == "running" { "Up 2 minutes" } else { "Exited (0) 1 minute ago" },
            "Labels": self.labels,
            "Mounts": self.mounts.iter().map(|name| json!({"Type": "volume", "Name": name, "Destination": "/volume", "RW": true})).collect::<Vec<_>>(),
            "Ports": self.ports.iter().map(|(inside, published)| match published {
                Some(port) => json!({"IP": "0.0.0.0", "PrivatePort": inside, "PublicPort": port, "Type": "tcp"}),
                None => json!({"PrivatePort": inside, "Type": "tcp"}),
            }).collect::<Vec<_>>(),
        })
    }

    fn detail(&self) -> Value {
        json!({
            "Id": self.id, "Name": format!("/{}", self.name), "Image": "sha256:0000",
            "State": {"Status": self.state, "Running": self.state == "running"},
            "Config": {"Image": self.image, "Tty": self.tty, "Labels": self.labels, "Env": self.env},
            "HostConfig": self.host_config,
        })
    }
}

#[derive(Default)]
struct State {
    containers: Vec<FakeContainer>,
    images: Vec<FakeImage>,
    requests: Vec<Recorded>,
    api_version: String,
    /// `/events` held open, its lines sent as they are emitted (`hold_events`).
    holding: bool,
    feeds: Vec<Sender<Vec<u8>>>,
    /// A container's followed logs held open once its lines are sent, as an
    /// engine's are (`hold_logs`): the streams, by container.
    holding_logs: bool,
    log_feeds: Vec<(String, bool, Sender<Vec<u8>>)>,
    /// The volumes `GET /volumes/{name}` finds.
    volumes: Vec<String>,
    /// Compose's volumes `/system/df` says besides its three: name, project, size.
    compose_volumes: Vec<(String, String, i64)>,
    /// What `/info` says it runs on.
    operating_system: String,
    /// Networks made by `POST /networks/create`, as they were asked for.
    networks: Vec<Value>,
    /// The next container made or started of a name that ends so is refused.
    failing: Option<String>,
    /// Containers made by `POST /containers/create` so far.
    created: usize,
    /// Whose next removal answers 409, as when another is on its way; the
    /// container goes a moment later.
    conflicting: Vec<String>,
    /// Containers on their way out, gone at their moment.
    removing: Vec<(String, Instant)>,
    /// How long a removal takes before it answers.
    removal_delay: Option<Duration>,
    /// Execs made: the container, the command, and what it exited with once run.
    execs: Vec<(String, Vec<String>, Option<i64>)>,
    /// Docker Desktop's model runner, under `/exp/vDD4.40`: its `/models`,
    /// `/engines/ps` and `/engines/df`. None: it is off (503).
    runner: Option<(Value, Value, Value)>,
}

/// Where the fake listens.
pub enum Listening {
    Unix(PathBuf),
    Tcp(u16),
}

/// The engine, serving until dropped.
pub struct FakeEngine {
    state: Arc<Mutex<State>>,
    stopped: Arc<AtomicBool>,
    listening: Listening,
}

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakeEngine {
    /// On a unix socket at `path` (its folder the test's own).
    #[cfg(unix)]
    pub fn unix(
        path: &std::path::Path,
        containers: Vec<FakeContainer>,
    ) -> std::io::Result<FakeEngine> {
        let listener = std::os::unix::net::UnixListener::bind(path)?;
        let engine = FakeEngine::made(containers, Listening::Unix(path.to_owned()));
        let (state, stopped) = (engine.state.clone(), engine.stopped.clone());
        thread::spawn(move || {
            for connection in listener.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(connection) = connection else { continue };
                let state = state.clone();
                thread::spawn(move || serve(connection, &state));
            }
        });
        Ok(engine)
    }

    /// On TCP, on the loopback, at a port the system picks.
    pub fn tcp(containers: Vec<FakeContainer>) -> std::io::Result<FakeEngine> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let engine = FakeEngine::made(containers, Listening::Tcp(port));
        let (state, stopped) = (engine.state.clone(), engine.stopped.clone());
        thread::spawn(move || {
            for connection in listener.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(connection) = connection else { continue };
                let state = state.clone();
                thread::spawn(move || serve(connection, &state));
            }
        });
        Ok(engine)
    }

    fn made(containers: Vec<FakeContainer>, listening: Listening) -> FakeEngine {
        let state = State {
            containers,
            images: vec![FakeImage::new("sha256:0000", "fake:latest", "arm64")],
            requests: Vec::new(),
            api_version: "1.44".to_owned(),
            holding: false,
            feeds: Vec::new(),
            holding_logs: false,
            log_feeds: Vec::new(),
            volumes: vec!["data".to_owned(), "cache".to_owned()],
            compose_volumes: Vec::new(),
            operating_system: "Fake Engine".to_owned(),
            networks: Vec::new(),
            failing: None,
            created: 0,
            conflicting: Vec::new(),
            removing: Vec::new(),
            removal_delay: None,
            execs: Vec::new(),
            runner: None,
        };
        FakeEngine { state: Arc::new(Mutex::new(state)), stopped: Arc::default(), listening }
    }

    /// Docker Desktop's model runner on, answering these.
    pub fn set_runner(&self, models: Value, running: Value, usage: Value) {
        lock(&self.state).runner = Some((models, running, usage));
    }

    pub fn listening(&self) -> &Listening {
        &self.listening
    }

    /// As `DOCKER_HOST` spells where it is.
    pub fn host(&self) -> String {
        match &self.listening {
            Listening::Unix(path) => format!("unix://{}", path.display()),
            Listening::Tcp(port) => format!("tcp://127.0.0.1:{port}"),
        }
    }

    /// The version `/_ping` says; 1.44 unless set.
    pub fn set_api_version(&self, version: &str) {
        lock(&self.state).api_version = version.to_owned();
    }

    /// What `/info` says it runs on: "Fake Engine" unless set.
    pub fn set_operating_system(&self, name: &str) {
        lock(&self.state).operating_system = name.to_owned();
    }

    /// The next container made or started whose name ends so is refused, once.
    pub fn fail_next(&self, ending: &str) {
        lock(&self.state).failing = Some(ending.to_owned());
    }

    pub fn containers(&self) -> Vec<FakeContainer> {
        lock(&self.state).containers.clone()
    }

    /// The networks made here, as they were asked for.
    pub fn networks(&self) -> Vec<Value> {
        lock(&self.state).networks.clone()
    }

    /// Every request so far.
    pub fn requests(&self) -> Vec<Recorded> {
        lock(&self.state).requests.clone()
    }

    pub fn container(&self, id: &str) -> Option<FakeContainer> {
        lock(&self.state).containers.iter().find(|it| it.id == id).cloned()
    }

    /// One more, listed after the others; `create` said to the event
    /// streams held open.
    pub fn add(&self, container: FakeContainer) {
        let mut state = lock(&self.state);
        let id = container.id.clone();
        state.containers.push(container);
        state.emit("container", "create", &id);
    }

    /// Gone, as `docker rm` leaves it; `destroy` said.
    pub fn remove(&self, id: &str) {
        let mut state = lock(&self.state);
        state.containers.retain(|it| it.id != id);
        state.emit("container", "destroy", id);
    }

    /// running, exited, paused…; what the engine says of the change said.
    pub fn set_state(&self, id: &str, state: &str) {
        let mut locked = lock(&self.state);
        if let Some(container) = locked.containers.iter_mut().find(|it| it.id == id) {
            container.state = state.to_owned();
            let action = match state {
                "running" => "start",
                "paused" => "pause",
                _ => "die",
            };
            locked.emit("container", action, id);
        }
    }

    /// What its one-shot stats say it uses from now on.
    pub fn set_usage(&self, id: &str, cpu_percent: f64, memory: i64) {
        if let Some(container) = lock(&self.state).containers.iter_mut().find(|it| it.id == id) {
            container.usage = (cpu_percent, memory);
        }
    }

    /// How its stats are answered from now on.
    pub fn set_stats_answer(&self, id: &str, answer: StatsAnswer) {
        if let Some(container) = lock(&self.state).containers.iter_mut().find(|it| it.id == id) {
            container.stats = answer;
        }
    }

    /// One more image, `pull` said.
    pub fn add_image(&self, image: FakeImage) {
        let mut state = lock(&self.state);
        let id = image.id.clone();
        state.images.push(image);
        state.emit("image", "pull", &id);
    }

    /// An image gone, `delete` said.
    pub fn remove_image(&self, id: &str) {
        let mut state = lock(&self.state);
        state.images.retain(|it| it.id != id);
        state.emit("image", "delete", id);
    }

    /// `/events` held open from now on, as an engine's is: each line sent
    /// as it is emitted, until [`FakeEngine::end_events`] or the fake is
    /// dropped. Until then it sends two and ends.
    pub fn hold_events(&self) {
        lock(&self.state).holding = true;
    }

    /// An event to every event stream held open.
    pub fn emit(&self, kind: &str, action: &str, id: &str) {
        lock(&self.state).emit(kind, action, id);
    }

    /// The same with attributes of its own besides, as a kill's `signal`.
    pub fn emit_with(&self, kind: &str, action: &str, id: &str, attributes: &[(&str, &str)]) {
        lock(&self.state).emit_with(kind, action, id, attributes);
    }

    /// The event streams held open now.
    pub fn event_streams(&self) -> usize {
        let mut state = lock(&self.state);
        state.feeds.retain(|it| it.send(b"\n".to_vec()).is_ok());
        state.feeds.len()
    }

    /// A followed log (`follow=1`) held open after its lines, as an engine's
    /// is, until the client lets it go; until then it ends after them.
    pub fn hold_logs(&self) {
        lock(&self.state).holding_logs = true;
    }

    /// The followed logs held open now: those the client still reads. A
    /// stream let go is seen on the next look or the one after, once writing
    /// to it failed.
    pub fn log_streams(&self) -> usize {
        let mut state = lock(&self.state);
        // An empty frame asks whether a stream is still read: no line to a
        // reader. A TTY's plain bytes have no such thing.
        state.log_feeds.retain(|(_, tty, it)| *tty || it.send(frame(false, "")).is_ok());
        state.log_feeds.len()
    }

    /// One more volume `GET /volumes/{name}` finds (`data` and `cache` are).
    pub fn add_volume(&self, name: &str) {
        lock(&self.state).volumes.push(name.to_owned());
    }

    /// A volume of compose project `project`, `size` bytes as `/system/df`
    /// says it, which `GET /volumes/{name}` finds too.
    pub fn add_compose_volume(&self, name: &str, project: &str, size: i64) {
        let mut state = lock(&self.state);
        state.volumes.push(name.to_owned());
        state.compose_volumes.push((name.to_owned(), project.to_owned(), size));
    }

    /// A volume gone, as a prune leaves it.
    pub fn remove_volume(&self, name: &str) {
        lock(&self.state).volumes.retain(|it| it != name);
    }

    /// The next removal of `id` answers 409, "already in progress", as when
    /// another is on its way: the container goes 150 ms later.
    pub fn conflict_removal(&self, id: &str) {
        lock(&self.state).conflicting.push(id.to_owned());
    }

    /// Every removal takes `delay` before it answers, as one of a container
    /// that is still being killed.
    pub fn slow_removals(&self, delay: Duration) {
        lock(&self.state).removal_delay = Some(delay);
    }

    /// Every event stream held open ends, as when the engine goes away.
    pub fn end_events(&self) {
        lock(&self.state).feeds.clear();
    }
}

impl State {
    fn fails(&mut self, name: &str) -> bool {
        self.failing.take_if(|ending| name.ends_with(ending.as_str())).is_some()
    }

    /// As an engine says it: a container's labels, name and image among
    /// the actor's attributes.
    fn emit(&mut self, kind: &str, action: &str, id: &str) {
        self.emit_with(kind, action, id, &[]);
    }

    fn emit_with(&mut self, kind: &str, action: &str, id: &str, own: &[(&str, &str)]) {
        let mut attributes = serde_json::Map::new();
        if let Some(container) = self.containers.iter().find(|it| it.id == id) {
            for (name, value) in &container.labels {
                attributes.insert(name.clone(), value.clone().into());
            }
            attributes.insert("name".into(), container.name.clone().into());
            attributes.insert("image".into(), container.image.clone().into());
        }
        for (name, value) in own {
            attributes.insert((*name).into(), (*value).into());
        }
        let actor = json!({"ID": id, "Attributes": attributes});
        let line = json!({"Type": kind, "Action": action, "Actor": actor}).to_string();
        let line = format!("{line}\n").into_bytes();
        self.feeds.retain(|it| it.send(line.clone()).is_ok());
    }
}

impl Drop for FakeEngine {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        let mut state = lock(&self.state);
        state.feeds.clear();
        state.log_feeds.clear();
        drop(state);
        // Wake the listener, which then sees it stopped.
        match &self.listening {
            #[cfg(unix)]
            Listening::Unix(path) => {
                let _ = std::os::unix::net::UnixStream::connect(path);
            }
            #[cfg(not(unix))]
            Listening::Unix(_) => {}
            Listening::Tcp(port) => {
                let _ = TcpStream::connect(("127.0.0.1", *port));
            }
        }
    }
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    /// Sent chunked, a piece at a time, when there are several.
    pieces: Vec<Vec<u8>>,
    /// Lines sent chunked as they come, after the pieces, until it closes.
    feed: Option<Receiver<Vec<u8>>>,
    /// Not answered while this container's stats say never.
    hangs: Option<String>,
}

impl Answer {
    fn json(status: u16, value: &Value) -> Answer {
        Answer {
            status,
            headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
            pieces: vec![value.to_string().into_bytes()],
            feed: None,
            hangs: None,
        }
    }

    fn empty(status: u16) -> Answer {
        Answer { status, headers: Vec::new(), pieces: Vec::new(), feed: None, hangs: None }
    }

    fn error(status: u16, message: &str) -> Answer {
        Answer::json(status, &json!({"message": message}))
    }

    fn stream(pieces: Vec<Vec<u8>>, content: &str) -> Answer {
        Answer {
            status: 200,
            headers: vec![("Content-Type".to_owned(), content.to_owned())],
            pieces,
            feed: None,
            hangs: None,
        }
    }
}

fn serve<S: Read + Write>(connection: S, state: &Mutex<State>) {
    let mut reader = BufReader::new(connection);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.is_empty() {
        return;
    }
    let mut words = line.split_whitespace();
    let (method, path) =
        (words.next().unwrap_or("").to_owned(), words.next().unwrap_or("").to_owned());
    let mut length = 0;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let delay = {
        let mut locked = lock(state);
        locked.requests.push(Recorded {
            method: method.clone(),
            path: path.clone(),
            body: body.clone(),
        });
        locked.removal_delay.filter(|_| method == "DELETE")
    };
    if let Some(delay) = delay {
        thread::sleep(delay);
    }
    let answer = route(&method, &path, &body, state);
    if let Some(id) = &answer.hangs {
        let deadline = Instant::now() + Duration::from_secs(30);
        let hangs = || {
            let state = lock(state);
            state.containers.iter().any(|it| it.id == *id && it.stats == StatsAnswer::Never)
        };
        while Instant::now() < deadline && hangs() {
            thread::sleep(Duration::from_millis(20));
        }
        // Closed without a word.
        return;
    }
    let mut out = reader.into_inner();
    let reason = match answer.status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        404 => "Not Found",
        409 => "Conflict",
        _ => "Status",
    };
    let mut head = format!("HTTP/1.1 {} {reason}\r\nConnection: close\r\n", answer.status);
    for (name, value) in &answer.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    let chunked = answer.pieces.len() > 1 || answer.feed.is_some();
    if chunked {
        head.push_str("Transfer-Encoding: chunked\r\n\r\n");
    } else {
        let length = answer.pieces.first().map_or(0, Vec::len);
        head.push_str(&format!("Content-Length: {length}\r\n\r\n"));
    }
    if out.write_all(head.as_bytes()).is_err() {
        return;
    }
    for piece in &answer.pieces {
        let written = if chunked {
            out.write_all(format!("{:x}\r\n", piece.len()).as_bytes())
                .and_then(|()| out.write_all(piece))
                .and_then(|()| out.write_all(b"\r\n"))
        } else {
            out.write_all(piece)
        };
        if written.and_then(|()| out.flush()).is_err() {
            return;
        }
        if chunked {
            // As an engine streams: each piece its own read.
            thread::sleep(Duration::from_millis(5));
        }
    }
    if let Some(feed) = answer.feed {
        // An empty line (an empty frame, for a log) only asks whether the
        // stream is still read.
        for piece in feed {
            let written = out
                .write_all(format!("{:x}\r\n", piece.len()).as_bytes())
                .and_then(|()| out.write_all(&piece))
                .and_then(|()| out.write_all(b"\r\n"))
                .and_then(|()| out.flush());
            if written.is_err() {
                return;
            }
        }
    }
    if chunked {
        let _ = out.write_all(b"0\r\n\r\n");
    }
    let _ = out.flush();
}

/// A log line as the engine frames it for a container without a TTY.
pub fn frame(stderr: bool, text: &str) -> Vec<u8> {
    let length = u32::try_from(text.len()).unwrap_or(u32::MAX);
    let mut out = vec![if stderr { 2 } else { 1 }, 0, 0, 0];
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(text.as_bytes());
    out
}

/// A query's value with its `%XX`s read.
fn decoded(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |it: u8| (it as char).to_digit(16);
        match (
            bytes[at],
            bytes.get(at + 1).copied().and_then(hex),
            bytes.get(at + 2).copied().and_then(hex),
        ) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (b'+', _, _) => {
                out.push(b' ');
                at += 1;
            }
            (byte, _, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Bytes in base64, padded: what a path-stat header is.
fn encoded(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let word = chunk
            .iter()
            .enumerate()
            .fold(0u32, |word, (at, it)| word | (u32::from(*it) << (16 - 8 * at)));
        for at in 0..4 {
            if at <= chunk.len() {
                out.push(LETTERS[(word >> (18 - 6 * at) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A query's value, as sent (the fake's names need no decoding).
fn query_value<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
}

fn route(method: &str, full: &str, body: &[u8], state: &Mutex<State>) -> Answer {
    let (path, query) = full.split_once('?').unwrap_or((full, ""));
    if path == "/_ping" {
        let version = lock(state).api_version.clone();
        return Answer {
            status: 200,
            headers: vec![("API-Version".to_owned(), version)],
            pieces: vec![b"OK".to_vec()],
            feed: None,
            hangs: None,
        };
    }
    // `/v1.44/containers/json` → `containers/json`.
    let rest =
        path.strip_prefix("/v").and_then(|it| it.split_once('/')).map_or(path, |(_, rest)| rest);
    let parts: Vec<&str> = rest.split('/').collect();
    let mut state = lock(state);
    let now = Instant::now();
    let gone: Vec<String> =
        state.removing.iter().filter(|(_, at)| *at <= now).map(|(id, _)| id.clone()).collect();
    state.removing.retain(|(_, at)| *at > now);
    state.containers.retain(|it| !gone.contains(&it.id));
    match (method, parts.as_slice()) {
        ("DELETE", ["", "exp", "vDD4.40", "models", name @ ..]) => {
            let name = name.join("/");
            let Some((Value::Array(models), _, _)) = &mut state.runner else {
                return Answer::json(
                    503,
                    &json!({"message": "Docker Model Runner is not running"}),
                );
            };
            let before = models.len();
            models.retain(|it| {
                let tags = it["tags"].as_array().into_iter().flatten();
                !tags.filter_map(Value::as_str).any(|tag| tag == name)
                    && it["id"].as_str() != Some(name.as_str())
            });
            if models.len() == before {
                Answer::json(404, &json!({"message": format!("model {name} not found")}))
            } else {
                Answer::json(200, &json!({}))
            }
        }
        ("GET", ["", "exp", "vDD4.40", rest @ ..]) => match (&state.runner, rest) {
            (None, _) => {
                Answer::json(503, &json!({"message": "Docker Model Runner is not running"}))
            }
            (Some((models, _, _)), ["models"]) => Answer::json(200, models),
            (Some((_, running, _)), ["engines", "ps"]) => Answer::json(200, running),
            (Some((_, _, usage)), ["engines", "df"]) => Answer::json(200, usage),
            _ => Answer::json(404, &json!({"message": "not found"})),
        },
        ("GET", ["info"]) => Answer::json(
            200,
            &json!({"Name": "fake", "OperatingSystem": state.operating_system, "ServerVersion": "27.0.0", "Architecture": "aarch64", "OSType": "linux"}),
        ),
        ("GET", ["containers", "json"]) => Answer::json(
            200,
            &Value::Array(state.containers.iter().map(FakeContainer::summary).collect()),
        ),
        ("GET", ["images", "json"]) => {
            Answer::json(200, &Value::Array(state.images.iter().map(FakeImage::summary).collect()))
        }
        ("GET", ["images", id, "json"]) => match state.images.iter().find(|it| it.id == *id) {
            Some(image) => Answer::json(
                200,
                &json!({"Id": image.id, "Os": "linux", "Architecture": image.architecture}),
            ),
            None => Answer::error(404, &format!("No such image: {id}")),
        },
        ("GET", ["system", "df"]) => {
            let mut volumes = vec![
                json!({"Name": "data", "Driver": "local", "Mountpoint": "/fake/data", "UsageData": {"Size": 2048, "RefCount": 1}}),
                json!({"Name": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "Driver": "local", "Mountpoint": "/fake/anon", "Labels": {"com.docker.volume.anonymous": ""}}),
                json!({"Name": "cache", "Driver": "local", "Mountpoint": "/fake/cache"}),
            ];
            for (name, project, size) in &state.compose_volumes {
                if state.volumes.contains(name) {
                    volumes.push(json!({"Name": name, "Driver": "local",
                        "Mountpoint": format!("/fake/{name}"),
                        "Labels": {"com.docker.compose.project": project},
                        "UsageData": {"Size": size, "RefCount": 1}}));
                }
            }
            Answer::json(
                200,
                &json!({
                    "LayersSize": 1000 * state.images.len(),
                    "Images": state.images.iter().map(FakeImage::summary).collect::<Vec<_>>(),
                    "Containers": [],
                    "Volumes": volumes,
                    "BuildCache": []
                }),
            )
        }
        ("GET", ["volumes"]) => Answer::json(
            200,
            &json!({"Volumes": [{"Name": "data", "Driver": "local", "Mountpoint": "/fake/data"}]}),
        ),
        ("GET", ["volumes", name]) => {
            if state.volumes.iter().any(|it| it == name) {
                Answer::json(200, &json!({"Name": name, "Driver": "local"}))
            } else {
                Answer::error(404, &format!("get {name}: no such volume"))
            }
        }
        ("POST", ["commit"]) => {
            let Some(id) = query_value(query, "container").map(decoded) else {
                return Answer::error(400, "no container");
            };
            if !state.containers.iter().any(|it| it.id == id || it.name == id) {
                return Answer::error(404, &format!("No such container: {id}"));
            }
            state.created += 1;
            let made = format!("sha256:{:064x}", 0xc0de_0000_usize + state.created);
            let tags = match (query_value(query, "repo"), query_value(query, "tag")) {
                (Some(repo), tag) => {
                    vec![format!("{}:{}", decoded(repo), tag.map_or("latest".into(), decoded))]
                }
                _ => Vec::new(),
            };
            let image = FakeImage {
                id: made.clone(),
                tags,
                architecture: "arm64".into(),
                digests: Vec::new(),
            };
            state.images.push(image);
            Answer::json(201, &json!({"Id": made}))
        }
        ("POST", ["volumes", "create"]) => {
            let name = serde_json::from_slice::<Value>(body)
                .ok()
                .and_then(|it| it["Name"].as_str().map(str::to_owned))
                .unwrap_or_default();
            if state.volumes.contains(&name) {
                return Answer::json(409, &json!({"message": format!("volume {name} exists")}));
            }
            state.volumes.push(name.clone());
            Answer::json(201, &json!({"Name": name, "Driver": "local"}))
        }
        ("POST", ["networks", "create"]) => {
            let name = serde_json::from_slice::<Value>(body)
                .ok()
                .and_then(|it| it["Name"].as_str().map(str::to_owned))
                .unwrap_or_default();
            let id = format!("net-{name}");
            let mut network = serde_json::from_slice::<Value>(body).unwrap_or_default();
            network["Id"] = id.clone().into();
            state.networks.push(network);
            Answer::json(201, &json!({"Id": id, "Warning": ""}))
        }
        ("POST", [kind, "prune"]) => {
            let deleted = match *kind {
                "containers" => {
                    let gone: Vec<String> = state
                        .containers
                        .iter()
                        .filter(|it| it.state != "running" && it.state != "paused")
                        .map(|it| it.id.clone())
                        .collect();
                    state.containers.retain(|it| !gone.contains(&it.id));
                    json!({"ContainersDeleted": gone, "SpaceReclaimed": 0})
                }
                "images" => json!({"ImagesDeleted": [], "SpaceReclaimed": 0}),
                "volumes" => json!({"VolumesDeleted": [], "SpaceReclaimed": 0}),
                "networks" => json!({"NetworksDeleted": []}),
                _ => json!({"SpaceReclaimed": 0}),
            };
            Answer::json(200, &deleted)
        }
        ("POST", ["containers", "create"]) => {
            let Ok(asked) = serde_json::from_slice::<Value>(body) else {
                return Answer::error(400, "the body isn't JSON");
            };
            let wanted = query_value(query, "name").unwrap_or_default().to_owned();
            if !wanted.is_empty() && state.containers.iter().any(|it| it.name == wanted) {
                let why = format!("Conflict. The container name \"/{wanted}\" is already in use");
                return Answer::error(409, &why);
            }
            if state.fails(&wanted) {
                return Answer::error(500, "the engine failed");
            }
            state.created += 1;
            let id = format!("{:064x}", 0xfeed_0000_usize + state.created);
            let name = query_value(query, "name")
                .map_or_else(|| format!("made-{}", state.created), str::to_owned);
            let mut container =
                FakeContainer::new(&id, &name, asked["Image"].as_str().unwrap_or(""));
            container.state = "created".to_owned();
            container.created = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |it| i64::try_from(it.as_secs()).unwrap_or(0));
            if let Some(labels) = asked["Labels"].as_object() {
                for (key, value) in labels {
                    container.labels.insert(key.clone(), value.as_str().unwrap_or("").to_owned());
                }
            }
            container.mounts = asked["HostConfig"]["Binds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|bind| bind.as_str()?.split(':').next().map(str::to_owned))
                .collect();
            container.made_of = asked;
            state.containers.push(container);
            state.emit("container", "create", &id);
            Answer::json(201, &json!({"Id": id, "Warnings": []}))
        }
        ("GET", ["networks"]) => {
            let mut networks = vec![
                json!({"Name": "bridge", "Id": "n1", "Driver": "bridge"}),
                json!({"Name": "shop_default", "Id": "n2", "Driver": "bridge"}),
            ];
            networks.extend(state.networks.iter().cloned());
            Answer::json(200, &Value::Array(networks))
        }
        ("POST", ["networks", _, "connect"]) => Answer::empty(200),
        ("GET", ["events"]) if state.holding => {
            let (sender, receiver) = channel();
            state.feeds.push(sender);
            Answer {
                status: 200,
                headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
                pieces: Vec::new(),
                feed: Some(receiver),
                hangs: None,
            }
        }
        ("GET", ["events"]) => Answer::stream(
            [
                r#"{"Type":"container","Action":"start","Actor":{"ID":"a"}}"#,
                r#"{"Type":"container","Action":"die","Actor":{"ID":"a"}}"#,
            ]
            .iter()
            .map(|it| format!("{it}\n").into_bytes())
            .collect(),
            "application/json",
        ),
        (_, ["containers", "prune"]) => {
            Answer::json(200, &json!({"ContainersDeleted": [], "SpaceReclaimed": 0}))
        }
        ("POST", ["exec", exec, "start"]) => {
            let Some(at) = exec.strip_prefix("exec-").and_then(|it| it.parse::<usize>().ok())
            else {
                return Answer::error(404, "No such exec instance");
            };
            let Some((container, command, _)) = state.execs.get(at).cloned() else {
                return Answer::error(404, "No such exec instance");
            };
            let found = state.containers.iter().find(|it| it.id == container);
            let (out, exit) = match found {
                Some(it) if !it.has_shell => (frame(true, "exec: \"sh\": not found\n"), 127),
                Some(it) if command.len() == 5 && command[3] == "overterm-ls" => {
                    match it.listing(&command[4]) {
                        Ok(listing) => (frame(false, &listing), 0),
                        Err(why) => (frame(true, &why), 2),
                    }
                }
                Some(_) => (Vec::new(), 0),
                None => return Answer::error(404, "No such container"),
            };
            state.execs[at].2 = Some(exit);
            Answer::stream(vec![out, Vec::new()], "application/vnd.docker.multiplexed-stream")
        }
        ("GET", ["exec", exec, "json"]) => {
            let at = exec.strip_prefix("exec-").and_then(|it| it.parse::<usize>().ok());
            match at.and_then(|at| state.execs.get(at)) {
                Some((_, _, exit)) => {
                    Answer::json(200, &json!({"ExitCode": exit, "Running": exit.is_none()}))
                }
                None => Answer::error(404, "No such exec instance"),
            }
        }
        (_, ["containers", id, verb]) | (_, ["containers", id, verb, ..]) => {
            let Some(container) =
                state.containers.iter_mut().find(|it| it.id == *id || it.name == *id)
            else {
                return Answer::error(404, &format!("No such container: {id}"));
            };
            let path = query_value(query, "path").map(decoded).unwrap_or_default();
            match (method, *verb) {
                ("GET", "json") => Answer::json(200, &container.detail()),
                ("POST", "exec") => {
                    let asked: Value = serde_json::from_slice(body).unwrap_or_default();
                    let command: Vec<String> = asked["Cmd"]
                        .as_array()
                        .map(|it| {
                            it.iter().filter_map(|it| it.as_str().map(str::to_owned)).collect()
                        })
                        .unwrap_or_default();
                    if container.state != "running" {
                        let id = container.id.clone();
                        return Answer::error(409, &format!("container {id} is not running"));
                    }
                    let id = container.id.clone();
                    state.execs.push((id, command, None));
                    Answer::json(201, &json!({"Id": format!("exec-{}", state.execs.len() - 1)}))
                }
                ("HEAD", "archive") => match container.files.get(&path) {
                    Some(contents) => {
                        let folder = contents.is_none();
                        let name = path.rsplit('/').next().unwrap_or("").to_owned();
                        let size = contents.as_ref().map_or(4096, Vec::len);
                        let mode: u64 = if folder { (1 << 31) | 0o755 } else { 0o644 };
                        let stat = json!({"name": name, "size": size, "mode": mode,
                            "mtime": "2026-01-01T00:00:00Z", "linkTarget": ""});
                        let mut answer = Answer::empty(200);
                        let header = encoded(stat.to_string().as_bytes());
                        answer.headers.push(("X-Docker-Container-Path-Stat".to_owned(), header));
                        answer
                    }
                    None => Answer::empty(404),
                },
                ("GET", "archive") => match container.files.get(&path) {
                    Some(Some(data)) => {
                        let name = path.rsplit('/').next().unwrap_or("file");
                        let archive = crate::tar::archive(name, data, 0o644, 1_767_225_600, 0, 0);
                        Answer::stream(vec![archive.unwrap_or_default()], "application/x-tar")
                    }
                    Some(None) => Answer::error(400, "the fake hands over files only"),
                    None => Answer::error(404, &format!("Could not find the file {path}")),
                },
                ("PUT", "archive") => {
                    if !matches!(container.files.get(&path), Some(None)) {
                        return Answer::error(404, &format!("Could not find the file {path}"));
                    }
                    for entry in crate::tar::entries(body) {
                        let name = entry.header.name.trim_end_matches('/');
                        let at = format!("{}/{name}", path.trim_end_matches('/'));
                        let contents = match entry.header.kind {
                            crate::tar::Kind::Directory => None,
                            _ => Some(entry.data),
                        };
                        container.put(&at, contents);
                    }
                    Answer::empty(200)
                }
                ("GET", "changes") => {
                    let changes: Vec<Value> = container
                        .changes
                        .iter()
                        .map(|(path, kind)| json!({"Path": path, "Kind": kind}))
                        .collect();
                    if changes.is_empty() {
                        Answer::json(200, &Value::Null)
                    } else {
                        Answer::json(200, &Value::from(changes))
                    }
                }
                ("GET", "logs") => {
                    let pieces = container
                        .log
                        .iter()
                        .enumerate()
                        .map(|(at, (stderr, text))| {
                            let line = format!("2026-01-01T00:00:{at:02}.000000000Z {text}\n");
                            if container.tty { line.into_bytes() } else { frame(*stderr, &line) }
                        })
                        .collect::<Vec<_>>();
                    // Split one line across two pieces, as a socket may.
                    let mut cut: Vec<Vec<u8>> = Vec::new();
                    for piece in pieces {
                        let half = piece.len() / 2;
                        cut.push(piece[..half].to_vec());
                        cut.push(piece[half..].to_vec());
                    }
                    if cut.len() == 1 {
                        cut.push(Vec::new());
                    }
                    let (id, tty) = (container.id.clone(), container.tty);
                    let mut answer =
                        Answer::stream(cut, "application/vnd.docker.multiplexed-stream");
                    if state.holding_logs && query_value(query, "follow") == Some("1") {
                        let (sender, receiver) = channel();
                        state.log_feeds.push((id, tty, sender));
                        answer.feed = Some(receiver);
                    }
                    answer
                }
                ("GET", "stats") if query_value(query, "stream") == Some("false") => {
                    match container.stats {
                        StatsAnswer::Read => Answer::json(200, &container.one_shot()),
                        StatsAnswer::Failing => Answer::error(500, "the shim didn't answer"),
                        StatsAnswer::Never => Answer {
                            hangs: Some(container.id.clone()),
                            ..Answer::json(200, &container.one_shot())
                        },
                    }
                }
                ("GET", "stats") => {
                    let sample = |total: i64, system: i64| {
                        format!(
                            r#"{{"cpu_stats":{{"cpu_usage":{{"total_usage":{total}}},"system_cpu_usage":{system},"online_cpus":2}},"precpu_stats":{{"cpu_usage":{{"total_usage":0}},"system_cpu_usage":0}},"memory_stats":{{"usage":1048576,"limit":2097152}}}}"#
                        )
                    };
                    Answer::stream(
                        vec![
                            format!("{}\n", sample(100, 1000)).into_bytes(),
                            format!("{}\n", sample(300, 2000)).into_bytes(),
                        ],
                        "application/json",
                    )
                }
                ("POST", "start" | "unpause" | "restart") => {
                    container.state = "running".to_owned();
                    Answer::empty(204)
                }
                ("POST", "stop" | "kill") => {
                    container.state = "exited".to_owned();
                    Answer::empty(204)
                }
                ("POST", "update") => {
                    let asked: Value = serde_json::from_slice(body).unwrap_or_default();
                    if let (Some(host), Some(asked)) =
                        (container.host_config.as_object_mut(), asked.as_object())
                    {
                        host.extend(asked.clone());
                    }
                    Answer::json(200, &json!({"Warnings": []}))
                }
                ("POST", "rename") => {
                    let name = query_value(query, "name").map(decoded).unwrap_or_default();
                    let id = container.id.clone();
                    let taken = state.containers.iter().any(|it| it.name == name && it.id != id);
                    if taken {
                        let words = format!(
                            "Conflict. The container name \"/{name}\" is already in use by container \"x\". You have to remove (or rename) that container to be able to reuse that name."
                        );
                        return Answer::error(409, &words);
                    }
                    if let Some(it) = state.containers.iter_mut().find(|it| it.id == id) {
                        it.name = name;
                    }
                    Answer::empty(204)
                }
                ("POST", "pause") => {
                    container.state = "paused".to_owned();
                    Answer::empty(204)
                }
                _ => Answer::error(404, &format!("page not found: {method} {full}")),
            }
        }
        ("DELETE", ["images", id]) => {
            let before = state.images.len();
            state.images.retain(|it| it.id != *id && !it.tags.iter().any(|tag| tag == id));
            if state.images.len() == before {
                return Answer::error(404, &format!("No such image: {id}"));
            }
            state.emit("image", "delete", id);
            Answer::json(200, &json!([{"Deleted": id}]))
        }
        ("DELETE", ["volumes", name]) => {
            state.volumes.retain(|it| it != name);
            state.emit("volume", "destroy", name);
            Answer::empty(204)
        }
        ("DELETE", ["networks", id]) => {
            state.networks.retain(|it| it["Id"] != *id && it["Name"] != *id);
            state.emit("network", "destroy", id);
            Answer::empty(204)
        }
        ("DELETE", ["containers", id]) if state.conflicting.iter().any(|it| it == id) => {
            state.conflicting.retain(|it| it != id);
            state.removing.push(((*id).to_owned(), now + Duration::from_millis(150)));
            Answer::error(409, &format!("removal of container {id} is already in progress"))
        }
        ("DELETE", ["containers", id]) => {
            let before = state.containers.len();
            state.containers.retain(|it| it.id != *id && it.name != *id);
            if state.containers.len() == before {
                Answer::error(404, &format!("No such container: {id}"))
            } else {
                Answer::empty(204)
            }
        }
        _ => Answer::error(404, &format!("page not found: {method} {full}")),
    }
}
