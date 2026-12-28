//! Docker for the app (`DockerModel`): whether the engine answers, its
//! containers, and the compose projects and Testcontainers' runs among them,
//! kept current by the engine's events. One for the app, without an
//! interface: its state read by [`DockerModel::snapshot`] and the getters,
//! each change said on the channels [`DockerModel::subscribe`] hands out.
//!
//! While nothing shows Docker, only the event stream (idle until something
//! changes) and a list per burst of changes run. A list on screen
//! ([`DockerModel::show`]) adds a slow poll, for what events don't carry ("Up
//! 2 minutes" ageing). Someone who only looks ([`DockerModel::look`], the
//! Database panel's Found Here) watches without the poll, never wakes Docker
//! Desktop and never opens a remote engine's ssh. An engine that goes away is
//! retried at growing intervals, its runtime asked whether it is starting or
//! stopped while someone is looking.
//!
//! No async runtime: the watch, a burst's list and the poll each run on a
//! thread of their own, blocking on the engine's calls, and end when the
//! model stops (or the last handle to it is dropped).

use std::future::Future;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use std::collections::{BTreeMap, BTreeSet};

use futures::executor::block_on;
use overterm_net::{Cancel, Net};

use crate::compose::{self, ComposeProject};
use crate::database::address::{Docker, EngineConnection};
use crate::endpoint::{Address, Endpoint};
use crate::engine::{ContainerAction, DockerError, Engine};
use crate::helpers::Helpers;
use crate::models::{
    ContainerSummary, DiskUsage, EngineInfo, Event, ImageSummary, NetworkSummary, VolumeSummary,
};
use crate::platform::Platform;
use crate::runtime::{Runtime, Status};
use crate::ssh::Forwards;
use crate::stats::PublishedPort;
use crate::testcontainers::{self, Session};

mod platforms;
mod resources;

pub use resources::Resource;

/// Where to look, asked at each (re)connection: None while Docker is off in
/// Settings, or a run must not reach the person's.
pub type Resolve = Arc<dyn Fn() -> Option<Endpoint> + Send + Sync>;
/// A runtime's own word on whether it is up (`DockerCLI.status`), asked
/// while its socket is silent. Given only where its CLI can be asked.
pub type StatusOf = Arc<dyn Fn(Runtime, &Endpoint) -> Status + Send + Sync>;
/// Why an engine takes no write (`docker.engines`' `writable: false`), None
/// when it does.
pub type WriteRefusal = Arc<dyn Fn(&Endpoint) -> Option<String> + Send + Sync>;

/// How the model reaches engines and how patient it is.
#[derive(Clone)]
pub struct Options {
    pub net: Net,
    pub endpoint: Resolve,
    /// A remote engine's socket forwarded by the system's ssh; without it,
    /// an `ssh://` engine isn't reached.
    pub forwards: Option<Arc<Forwards>>,
    /// `docker desktop status`, `colima status`…: None where no CLI is
    /// there to ask — the runtime's status then unknown, and Docker
    /// Desktop pinged rather than asked quietly.
    pub runtime_status: Option<StatusOf>,
    pub write_refusal: WriteRefusal,
    /// The waits between attempts while the engine is away, the last one
    /// repeated.
    pub retries: Vec<Duration>,
    /// The slow poll while a list shows.
    pub poll: Duration,
    /// How long a ping, and `/info`, are waited for.
    pub patience: Duration,
    /// How long after a burst's first event its list is read.
    pub burst: Duration,
    /// Overterm's own helpers: what a run before this one left is removed
    /// once each engine's first list is read. None, nothing is.
    pub helpers: Option<Helpers>,
}

impl Options {
    /// Swift's defaults: retried after 1, 2, 5, 10, then every 30 seconds;
    /// polled every 15 while shown; 10 seconds for an answer.
    pub fn new(net: Net, endpoint: Resolve) -> Options {
        Options {
            net,
            endpoint,
            forwards: None,
            runtime_status: None,
            write_refusal: Arc::new(|_| None),
            retries: [1, 2, 5, 10, 30].map(Duration::from_secs).to_vec(),
            poll: Duration::from_secs(15),
            patience: Duration::from_secs(10),
            burst: Duration::from_millis(120),
            helpers: None,
        }
    }
}

/// What changed: read the model again for it. Each event comes too, as it
/// came — what the attention marks and an Events tab read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Connection,
    /// The engine it is on, where its ports are published, its runtime.
    Endpoint,
    /// `/info`, or the runtime's own status.
    Runtime,
    /// The containers, and so the projects, the loose and the test runs.
    Containers,
    /// Images, volumes (and the disk's use) or networks.
    Resource(Resource),
    /// What images and containers are built for, or the epoch.
    Platforms,
    Event(Box<Event>),
}

/// What the model holds, as it is now.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub connection: EngineConnection,
    pub endpoint: Option<Endpoint>,
    /// Where a remote engine's published ports are: its host, by the name
    /// ~/.ssh/config gives it for `ssh://`. None for one on this computer.
    pub published_host: Option<String>,
    pub runtime: Runtime,
    /// Asked of the runtime while the engine is down and Docker is shown.
    pub runtime_status: Status,
    pub info: Option<EngineInfo>,
    /// Every container, stopped ones too, Overterm's own helpers left out,
    /// by name.
    pub containers: Vec<ContainerSummary>,
    pub projects: Vec<ComposeProject>,
    /// The containers in no compose project.
    pub loose: Vec<ContainerSummary>,
    /// Testcontainers' runs, taken out of `projects` and `loose` first: a
    /// test's compose stack is its run's, not a checkout's.
    pub testcontainers: Vec<Session>,
    /// What a section lists besides containers, read only while one shows
    /// it ([`DockerModel::want`]), then kept current by its events.
    pub images: Vec<ImageSummary>,
    /// From `/system/df`, which says each one's size and users.
    pub volumes: Vec<VolumeSummary>,
    pub networks: Vec<NetworkSummary>,
    /// What the images, volumes, containers and build cache take.
    pub disk_usage: Option<DiskUsage>,
    /// Each image's platform, by its ID, as its inspect last said: read
    /// only for what shows or an agent asks about, once an ID till the next
    /// image event.
    pub platforms: BTreeMap<String, Platform>,
    /// Each container's, by its ID, as its image's said when first read
    /// for it: in the containerd image store an ID is the image's index,
    /// and a pull can add the engine's own platform to it. One that says
    /// its own (API 1.48) isn't kept here.
    pub container_platforms: BTreeMap<String, Platform>,
    /// One more at each burst of image events: what shows an image asks
    /// again ([`DockerModel::platform_key`]).
    pub platform_epoch: u64,
}

impl Default for Snapshot {
    fn default() -> Snapshot {
        Snapshot {
            connection: EngineConnection::Off,
            endpoint: None,
            published_host: None,
            runtime: Runtime::Engine,
            runtime_status: Status::Unknown,
            info: None,
            containers: Vec::new(),
            projects: Vec::new(),
            loose: Vec::new(),
            testcontainers: Vec::new(),
            images: Vec::new(),
            volumes: Vec::new(),
            networks: Vec::new(),
            disk_usage: None,
            platforms: BTreeMap::new(),
            container_platforms: BTreeMap::new(),
            platform_epoch: 0,
        }
    }
}

#[derive(Default)]
struct State {
    shown: Snapshot,
    engine: Option<Engine>,
    /// One more at each engine taken: a list asked of one engine is not
    /// another's (Swift's `===`).
    engine_number: u64,
    /// One more at each stop and each watch begun: what a thread of an
    /// earlier watch checks before acting.
    generation: u64,
    /// The generation watching, None while nothing is (Swift's `watching`).
    watching: Option<u64>,
    /// The events stream's, given up at a stop.
    cancel: Option<Cancel>,
    reloading: bool,
    /// An event came while the list was read for the ones before it.
    changed_meanwhile: bool,
    /// Reads of the list so far, and the last one whose answer was taken.
    lists_asked: u64,
    list_taken: u64,
    /// The poll's number while one runs.
    polling: Option<u64>,
    polls: u64,
    viewers: usize,
    lookers: usize,
    /// The engine is watched for the lookers alone.
    looked_only: bool,
    attempt: usize,
    /// A scenario's own engine, in place of the setting's.
    replaced: Option<Endpoint>,
    /// A remote engine's ssh being closed.
    closing: Option<JoinHandle<()>>,
    listeners: Vec<Sender<Change>>,
    /// Said once the lock is let go.
    pending: Vec<Change>,
    /// The sections showing each resource.
    wanted: BTreeMap<Resource, usize>,
    /// Being read now; asked for again while a read was on its way: read
    /// once more after it.
    loading: BTreeSet<Resource>,
    again: BTreeSet<Resource>,
    platform: platforms::Reading,
    /// The engine whose first list was looked through for helpers a run
    /// before this left.
    swept: Option<u64>,
}

impl State {
    fn say(&mut self, change: Change) {
        if !self.pending.contains(&change) {
            self.pending.push(change);
        }
    }

    fn set_connection(&mut self, connection: EngineConnection) {
        if self.shown.connection != connection {
            self.shown.connection = connection;
            self.say(Change::Connection);
        }
    }

    fn set_runtime(&mut self, runtime: Runtime) {
        if self.shown.runtime != runtime {
            self.shown.runtime = runtime;
            self.say(Change::Endpoint);
        }
    }

    fn set_runtime_status(&mut self, status: Status) {
        if self.shown.runtime_status != status {
            self.shown.runtime_status = status;
            self.say(Change::Runtime);
        }
    }

    fn clear(&mut self) {
        if self.shown.info.take().is_some() {
            self.say(Change::Runtime);
        }
        let shown = &mut self.shown;
        let had = !shown.containers.is_empty()
            || !shown.projects.is_empty()
            || !shown.loose.is_empty()
            || !shown.testcontainers.is_empty();
        shown.containers.clear();
        shown.projects.clear();
        shown.loose.clear();
        shown.testcontainers.clear();
        if had {
            self.say(Change::Containers);
        }
        resources::clear(self);
        platforms::clear(self);
    }

    /// The list as read: helpers out, by name, grouped.
    fn take_list(&mut self, list: Vec<ContainerSummary>) {
        let mut sorted: Vec<ContainerSummary> =
            list.into_iter().filter(|it| !it.is_helper()).collect();
        sorted.sort_by_key(ContainerSummary::name);
        if sorted == self.shown.containers {
            return;
        }
        let (sessions, rest) = testcontainers::sessions(&sorted);
        let (projects, loose) = compose::group(&rest);
        self.shown.containers = sorted;
        self.shown.testcontainers = sessions;
        self.shown.projects = projects;
        self.shown.loose = loose;
        self.say(Change::Containers);
        platforms::pin(self);
    }
}

struct Inner {
    state: Mutex<State>,
    /// Woken at a stop, a hide, a reconnect: what a thread waits on.
    wake: Condvar,
    options: Options,
}

/// The lock, and what was said under it sent once it is let go.
struct Locked<'a> {
    guard: Option<MutexGuard<'a, State>>,
    inner: &'a Inner,
}

impl std::ops::Deref for Locked<'_> {
    type Target = State;
    fn deref(&self) -> &State {
        self.guard.as_ref().expect("held")
    }
}

impl std::ops::DerefMut for Locked<'_> {
    fn deref_mut(&mut self) -> &mut State {
        self.guard.as_mut().expect("held")
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        let Some(mut guard) = self.guard.take() else { return };
        let pending = std::mem::take(&mut guard.pending);
        if pending.is_empty() {
            return;
        }
        guard
            .listeners
            .retain(|listener| pending.iter().all(|it| listener.send(it.clone()).is_ok()));
        drop(guard);
        self.inner.wake.notify_all();
    }
}

impl Inner {
    fn lock(&self) -> Locked<'_> {
        Locked {
            guard: Some(self.state.lock().unwrap_or_else(PoisonError::into_inner)),
            inner: self,
        }
    }

    /// Waits `duration`, or until `still` says no; whether it still holds.
    fn wait(&self, duration: Duration, still: impl Fn(&State) -> bool) -> bool {
        let deadline = Instant::now() + duration;
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if !still(&guard) {
                return false;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            guard = self
                .wake
                .wait_timeout(guard, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn target(&self) -> Option<Endpoint> {
        let replaced = self.lock().replaced.clone();
        replaced.or_else(|| (self.options.endpoint)())
    }

    fn update_write_refusal(&self, state: &State) {
        if let (Some(engine), Some(endpoint)) = (&state.engine, &state.shown.endpoint) {
            engine.set_write_refusal((self.options.write_refusal)(endpoint));
        }
    }

    fn engine_for(&self, endpoint: &Endpoint) -> Engine {
        match &self.options.forwards {
            Some(forwards) => Engine::reaching(&self.options.net, endpoint.clone(), forwards),
            None => Engine::new(&self.options.net, endpoint.clone()),
        }
    }

    /// Whether to ask Docker Desktop before pinging it: only its own socket,
    /// and only when its CLI is there to ask.
    fn quietly(&self, endpoint: &Endpoint) -> bool {
        Runtime::of(endpoint, None) == Runtime::DockerDesktop
            && self.options.runtime_status.is_some()
    }

    fn status(&self, runtime: Runtime, endpoint: &Endpoint) -> Status {
        self.options.runtime_status.as_ref().map_or(Status::Unknown, |it| it(runtime, endpoint))
    }
}

/// A remote engine's ssh, closed when it is no longer the engine — after
/// any close before it.
fn close_forward(inner: &Inner, state: &mut State) {
    let (Some(Address::Ssh(target)), Some(forwards)) =
        (state.shown.endpoint.as_ref().map(|it| &it.address), &inner.options.forwards)
    else {
        return;
    };
    let (target, forwards, before) = (target.clone(), forwards.clone(), state.closing.take());
    state.closing = Some(thread::spawn(move || {
        if let Some(before) = before {
            let _ = before.join();
        }
        forwards.close(&target);
    }));
}

fn begin(inner: &Arc<Inner>) {
    let mut state = inner.lock();
    if state.watching.is_some() {
        return;
    }
    state.generation += 1;
    let generation = state.generation;
    state.watching = Some(generation);
    let inner = inner.clone();
    thread::spawn(move || watch(&inner, generation));
}

fn stop(inner: &Inner) {
    let mut state = inner.lock();
    state.generation += 1;
    state.watching = None;
    if let Some(cancel) = state.cancel.take() {
        cancel.cancel();
    }
    state.reloading = false;
    state.changed_meanwhile = false;
    state.engine = None;
    close_forward(inner, &mut state);
    state.set_connection(EngineConnection::Off);
    state.clear();
    drop(state);
    inner.wake.notify_all();
}

fn reconnect(inner: &Arc<Inner>) {
    stop(inner);
    inner.lock().attempt = 0;
    begin(inner);
}

/// What `work` answers within `patience`, unless the watch stops first.
enum Within<T> {
    Done(T),
    TimedOut,
    Stopped,
}

fn within<T: Send + 'static>(
    inner: &Inner,
    generation: u64,
    patience: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Within<T> {
    let (sender, receiver) = channel();
    thread::spawn(move || {
        let _ = sender.send(work());
    });
    let deadline = Instant::now() + patience;
    loop {
        if inner.lock().generation != generation {
            return Within::Stopped;
        }
        let now = Instant::now();
        if now >= deadline {
            return Within::TimedOut;
        }
        match receiver.recv_timeout((deadline - now).min(Duration::from_millis(50))) {
            Ok(answer) => return Within::Done(answer),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Within::TimedOut,
        }
    }
}

/// "10 seconds", "1 second", "0.3 seconds".
fn seconds(duration: Duration) -> String {
    let whole = duration.as_secs();
    if u128::from(whole) * 1000 == duration.as_millis() {
        if whole == 1 { "1 second".to_owned() } else { format!("{whole} seconds") }
    } else {
        format!("{} seconds", duration.as_secs_f64())
    }
}

/// How a connection ended.
enum Ended {
    Stopped,
    Down(String),
}

fn watch(inner: &Arc<Inner>, generation: u64) {
    // A reconnect's stop closed the forward: done before this one opens its
    // own, or it would close the new one.
    let closing = inner.lock().closing.take();
    if let Some(closing) = closing {
        let _ = closing.join();
    }
    let current = |state: &State| state.generation == generation;
    loop {
        if !current(&inner.lock()) {
            return;
        }
        let Some(endpoint) = inner.target() else {
            let mut state = inner.lock();
            if !current(&state) {
                return;
            }
            close_forward(inner, &mut state);
            if state.shown.endpoint.take().is_some() {
                state.say(Change::Endpoint);
            }
            state.set_connection(EngineConnection::Off);
            state.clear();
            return;
        };
        let new = {
            let mut state = inner.lock();
            if !current(&state) {
                return;
            }
            let new = state.shown.endpoint.as_ref() != Some(&endpoint);
            if new {
                close_forward(inner, &mut state);
                state.shown.endpoint = Some(endpoint.clone());
                state.shown.published_host = endpoint.remote_host().map(str::to_owned);
                state.say(Change::Endpoint);
            }
            new
        };
        if new
            && let (Address::Ssh(target), Some(forwards)) =
                (&endpoint.address, &inner.options.forwards)
            && let Some(name) = forwards.host_name(target)
        {
            let mut state = inner.lock();
            if !current(&state) {
                return;
            }
            state.shown.published_host = Some(name);
            state.say(Change::Endpoint);
        }
        // Watched in the background only: Docker Desktop's Resource Saver
        // has paused its VM, or it is stopped, and a ping would wake it —
        // its own CLI is asked instead.
        if inner.lock().viewers == 0 && inner.quietly(&endpoint) {
            let status = inner.status(Runtime::DockerDesktop, &endpoint);
            let mut state = inner.lock();
            // Someone looking meanwhile reconnected: the new watch has the
            // engine, and this answer is not this one's to act on.
            if !current(&state) {
                return;
            }
            state.set_runtime_status(status);
            if matches!(status, Status::Paused | Status::Stopped) {
                state.set_connection(EngineConnection::Down(
                    if status == Status::Paused {
                        "Docker Desktop is resting (Resource Saver)."
                    } else {
                        "Docker Desktop isn't running."
                    }
                    .to_owned(),
                ));
                state.clear();
                drop(state);
                let wait = inner.options.retries.last().copied().unwrap_or(Duration::from_secs(30));
                inner.wait(wait, current);
                continue;
            }
        }
        {
            let mut state = inner.lock();
            if !current(&state) {
                return;
            }
            if !matches!(state.shown.connection, EngineConnection::Running(_)) {
                state.set_connection(EngineConnection::Connecting);
            }
        }
        let engine = inner.engine_for(&endpoint);
        let ended = follow(inner, generation, &endpoint, engine);
        let Ended::Down(why) = ended else { return };
        let viewers = {
            let mut state = inner.lock();
            if !current(&state) {
                return;
            }
            state.set_connection(EngineConnection::Down(why));
            state.engine = None;
            state.cancel = None;
            state.clear();
            state.viewers
        };
        if viewers > 0 {
            let runtime = inner.lock().shown.runtime;
            let status = inner.status(runtime, &endpoint);
            let mut state = inner.lock();
            if !current(&state) {
                return;
            }
            state.set_runtime_status(status);
        }
        let wait = {
            let mut state = inner.lock();
            let retries = &inner.options.retries;
            let wait = if retries.is_empty() {
                Duration::from_secs(30)
            } else {
                retries[state.attempt.min(retries.len() - 1)]
            };
            state.attempt += 1;
            wait
        };
        inner.wait(wait, current);
    }
}

/// One connection: pinged, its events followed, the list read, until the
/// engine goes or the watch stops.
fn follow(inner: &Arc<Inner>, generation: u64, endpoint: &Endpoint, engine: Engine) -> Ended {
    let current = |state: &State| state.generation == generation;
    let patience = inner.options.patience;
    let failed = |error: DockerError| -> Ended {
        let mut state = inner.lock();
        if !current(&state) {
            return Ended::Stopped;
        }
        let os = state.shown.info.as_ref().and_then(|it| it.operating_system.clone());
        let runtime = Runtime::of(endpoint, os.as_deref());
        state.set_runtime(runtime);
        drop(state);
        let refusal = match (&endpoint.address, &inner.options.forwards) {
            (Address::Ssh(target), Some(forwards)) => forwards.refusal(target),
            _ => None,
        };
        Ended::Down(reason(&error, endpoint, runtime, refusal.as_deref(), |path| {
            Path::new(path).exists()
        }))
    };
    let pinging = engine.clone();
    // Bounded: a socket that takes the connection while Docker Desktop's VM
    // is wedged or waking never answered, and the watch stayed on
    // "Connecting…" with no retry.
    let version = match within(inner, generation, patience, move || block_on(pinging.ping())) {
        Within::Done(Ok(version)) => version,
        Within::Done(Err(error)) => return failed(error),
        Within::TimedOut => {
            return failed(DockerError::new(
                0,
                format!("Docker didn't answer within {}.", seconds(patience)),
            ));
        }
        Within::Stopped => return Ended::Stopped,
    };
    // Events first, so a change while the list is read is not missed.
    let cancel = Cancel::new();
    {
        let mut state = inner.lock();
        if !current(&state) {
            return Ended::Stopped;
        }
        state.cancel = Some(cancel.clone());
    }
    let mut events = match block_on(engine.events(&cancel)) {
        Ok(events) => events,
        Err(error) => return failed(error),
    };
    {
        let mut state = inner.lock();
        if !current(&state) {
            return Ended::Stopped;
        }
        state.engine = Some(engine.clone());
        state.engine_number += 1;
        inner.update_write_refusal(&state);
    }
    let reading = engine.clone();
    let info = match within(inner, generation, patience, move || block_on(reading.info())) {
        Within::Done(Ok(info)) => Some(info),
        Within::Done(Err(_)) | Within::TimedOut => None,
        Within::Stopped => return Ended::Stopped,
    };
    let runtime = {
        let mut state = inner.lock();
        if !current(&state) {
            return Ended::Stopped;
        }
        let runtime =
            Runtime::of(endpoint, info.as_ref().and_then(|it| it.operating_system.as_deref()));
        if state.shown.info != info {
            state.shown.info = info;
            state.say(Change::Runtime);
        }
        state.set_runtime(runtime);
        state.set_runtime_status(Status::Running);
        inner.update_write_refusal(&state);
        state.set_connection(EngineConnection::Running(version));
        state.attempt = 0;
        runtime
    };
    reload(inner);
    resources::load_wanted(inner);
    loop {
        match events.next_blocking() {
            Some(Ok(event)) => {
                let kind = event.kind.clone();
                {
                    let mut state = inner.lock();
                    if !current(&state) {
                        return Ended::Stopped;
                    }
                    state.say(Change::Event(Box::new(event)));
                }
                match kind.as_str() {
                    "image" => {
                        resources::reload_wanted(inner, Resource::Images);
                        // An image pulled or removed changes what
                        // containers say they run.
                        schedule_reload(inner, generation);
                        platforms::image_changed(inner, generation);
                    }
                    "volume" => resources::reload_wanted(inner, Resource::Volumes),
                    "network" => resources::reload_wanted(inner, Resource::Networks),
                    _ => schedule_reload(inner, generation),
                }
            }
            Some(Err(error)) => return failed(error),
            // Stopped (the stream ends when it is given up), or the engine
            // went away: Docker Desktop quit.
            None => {
                return if current(&inner.lock()) {
                    Ended::Down(format!("{} stopped answering.", runtime.name()))
                } else {
                    Ended::Stopped
                };
            }
        }
    }
}

/// The containers again, now; an answer to an earlier read that comes after
/// a later one's is dropped.
fn reload(inner: &Inner) {
    let (engine, number, asked) = {
        let mut state = inner.lock();
        let Some(engine) = state.engine.clone() else { return };
        state.lists_asked += 1;
        (engine, state.engine_number, state.lists_asked)
    };
    let Ok(list) = block_on(engine.containers(true)) else { return };
    let mut state = inner.lock();
    if state.engine.is_none() || state.engine_number != number || asked <= state.list_taken {
        return;
    }
    state.list_taken = asked;
    // What a run before this left, once an engine connects.
    let sweep = match &inner.options.helpers {
        Some(helpers) if state.swept != Some(number) => {
            state.swept = Some(number);
            let left: Vec<ContainerSummary> =
                list.iter().filter(|it| it.is_helper()).cloned().collect();
            Some((helpers.clone(), left))
        }
        _ => None,
    };
    state.take_list(list);
    drop(state);
    if let Some((helpers, left)) = sweep {
        helpers.sweep(&left, &engine);
    }
}

/// Events come in bursts (`compose up` makes, starts and checks a dozen
/// containers): one list for a burst, read soon after it starts — and once
/// more when another came while it was read.
fn schedule_reload(inner: &Arc<Inner>, generation: u64) {
    {
        let mut state = inner.lock();
        if state.generation != generation {
            return;
        }
        if state.reloading {
            state.changed_meanwhile = true;
            return;
        }
        state.reloading = true;
    }
    let inner = inner.clone();
    thread::spawn(move || {
        let current = |state: &State| state.generation == generation;
        loop {
            if !inner.wait(inner.options.burst, current) {
                return;
            }
            inner.lock().changed_meanwhile = false;
            reload(&inner);
            let mut state = inner.lock();
            if !current(&state) {
                return;
            }
            if !state.changed_meanwhile {
                state.reloading = false;
                return;
            }
        }
    });
}

/// What the bar says when the engine doesn't answer. `refusal` is what a
/// remote host's ssh said of its engine's socket; `exists`, whether a path
/// is on disk.
pub fn reason(
    error: &DockerError,
    endpoint: &Endpoint,
    runtime: Runtime,
    refusal: Option<&str>,
    exists: impl Fn(&str) -> bool,
) -> String {
    if let Address::Unix(path) = &endpoint.address
        && !exists(path)
    {
        return format!("{} isn't running — no socket at {path}.", runtime.name());
    }
    if let Address::Ssh(target) = &endpoint.address {
        if let Some(refusal) = refusal {
            return format!("{}'s engine refused the connection ({refusal}).", target.host);
        }
        if error.message.starts_with("SSH: ") {
            return error.message.clone();
        }
    }
    if error.status > 0 {
        return error.message.clone();
    }
    format!("{} isn't answering at {}.", runtime.name(), endpoint.host())
}

/// The container named or with that ID, else the first whose ID begins so.
pub fn container<'a>(
    containers: &'a [ContainerSummary],
    id_or_name: &str,
) -> Option<&'a ContainerSummary> {
    containers
        .iter()
        .find(|it| it.id == id_or_name || it.name() == id_or_name)
        .or_else(|| containers.iter().find(|it| it.id.starts_with(id_or_name)))
}

/// Ends the model's threads once its last handle goes.
struct Owner {
    inner: Arc<Inner>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        {
            let mut state = self.inner.lock();
            state.polling = None;
            state.viewers = 0;
            state.lookers = 0;
        }
        stop(&self.inner);
    }
}

/// Docker for the app. Cheap to clone; every clone is the same model, and
/// it stops once the last is dropped.
#[derive(Clone)]
pub struct DockerModel {
    owner: Arc<Owner>,
}

impl DockerModel {
    pub fn new(options: Options) -> DockerModel {
        let inner = Arc::new(Inner { state: Mutex::default(), wake: Condvar::new(), options });
        DockerModel { owner: Arc::new(Owner { inner }) }
    }

    fn inner(&self) -> &Arc<Inner> {
        &self.owner.inner
    }

    /// Every change from now on, until the receiver is dropped.
    pub fn subscribe(&self) -> Receiver<Change> {
        let (sender, receiver) = channel();
        self.inner().lock().listeners.push(sender);
        receiver
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner().lock().shown.clone()
    }

    pub fn connection(&self) -> EngineConnection {
        self.inner().lock().shown.connection.clone()
    }

    pub fn endpoint(&self) -> Option<Endpoint> {
        self.inner().lock().shown.endpoint.clone()
    }

    pub fn containers(&self) -> Vec<ContainerSummary> {
        self.inner().lock().shown.containers.clone()
    }

    pub fn projects(&self) -> Vec<ComposeProject> {
        self.inner().lock().shown.projects.clone()
    }

    /// The engine, once connected.
    pub fn engine(&self) -> Option<Engine> {
        self.inner().lock().engine.clone()
    }

    /// The engine it is on, or would connect to; None while Docker is off.
    pub fn target(&self) -> Option<Endpoint> {
        self.inner().target()
    }

    /// Whether it watches an engine (or waits to retry one). A watch that
    /// found Docker off stays, as Swift's does, until a stop or reconnect.
    pub fn is_watching(&self) -> bool {
        self.inner().lock().watching.is_some()
    }

    /// How many pages and panels are looking — for checks.
    pub fn viewer_count(&self) -> usize {
        self.inner().lock().viewers
    }

    /// Starts watching the engine, if it isn't already.
    pub fn start(&self) {
        self.inner().lock().looked_only = false;
        begin(self.inner());
    }

    /// Looks at the containers without showing Docker: no poll, and Docker
    /// Desktop asked quietly, never woken. A remote engine's ssh isn't
    /// opened for it: that one is looked at once something else watches it.
    pub fn look(&self) {
        let target = self.target();
        let mut state = self.inner().lock();
        state.lookers += 1;
        let Some(endpoint) = target else { return };
        if state.watching.is_some() || matches!(endpoint.address, Address::Ssh(_)) {
            return;
        }
        state.looked_only = true;
        drop(state);
        begin(self.inner());
    }

    /// Looked no more: a watch nothing else asked for since ends.
    pub fn end_look(&self) {
        let mut state = self.inner().lock();
        state.lookers = state.lookers.saturating_sub(1);
        if state.lookers > 0 || !state.looked_only || state.viewers > 0 || !state.wanted.is_empty()
        {
            return;
        }
        state.looked_only = false;
        drop(state);
        self.stop();
    }

    /// Stops it: nothing is read, the lists empty; a remote engine's ssh is
    /// closed.
    pub fn stop(&self) {
        stop(self.inner());
    }

    /// Now rather than at the next retry: after "Start Docker Desktop", a
    /// context switched, the endpoint setting changed.
    pub fn reconnect(&self) {
        reconnect(self.inner());
    }

    /// A scenario's own engine (the fake one), in place of the setting's.
    pub fn use_endpoint(&self, endpoint: Option<Endpoint>) {
        self.inner().lock().replaced = endpoint;
        self.reconnect();
    }

    /// Something shows Docker: the slow poll runs until the last
    /// [`DockerModel::hide`].
    pub fn show(&self) {
        let mut state = self.inner().lock();
        state.viewers += 1;
        // Waiting out a quiet retry in the background: now someone looks.
        let again = state.viewers == 1
            && state.watching.is_some()
            && !matches!(state.shown.connection, EngineConnection::Running(_));
        drop(state);
        if again {
            self.reconnect();
        } else {
            self.start();
        }
        let mut state = self.inner().lock();
        if state.polling.is_some() {
            return;
        }
        state.polls += 1;
        let number = state.polls;
        state.polling = Some(number);
        drop(state);
        let inner = self.inner().clone();
        thread::spawn(move || {
            let polling = |state: &State| state.polling == Some(number);
            while inner.wait(inner.options.poll, polling) {
                reload(&inner);
            }
        });
    }

    pub fn hide(&self) {
        let mut state = self.inner().lock();
        state.viewers = state.viewers.saturating_sub(1);
        if state.viewers == 0 {
            state.polling = None;
            drop(state);
            self.inner().wake.notify_all();
        }
    }

    /// The containers again, now (blocking).
    pub fn reload(&self) {
        reload(self.inner());
    }

    /// The engine refuses writes while its entry says so: the API's own
    /// check, under the page's. Asked again after a settings change.
    pub fn update_write_refusal(&self) {
        let state = self.inner().lock();
        self.inner().update_write_refusal(&state);
    }

    /// A container's published ports, where they are reached from here.
    pub fn ports(&self, container: &ContainerSummary) -> Vec<PublishedPort> {
        let host = self.inner().lock().shown.published_host.clone();
        PublishedPort::of(container.ports.as_deref().unwrap_or_default(), host.as_deref())
    }

    pub fn container(&self, id_or_name: &str) -> Option<ContainerSummary> {
        container(&self.inner().lock().shown.containers, id_or_name).cloned()
    }

    /// What uses an image: containers made from it, stopped ones too.
    pub fn containers_using(&self, image_id: &str) -> Vec<ContainerSummary> {
        let state = self.inner().lock();
        state
            .shown
            .containers
            .iter()
            .filter(|it| it.image_id.as_deref() == Some(image_id))
            .cloned()
            .collect()
    }

    /// What mounts a volume.
    pub fn containers_mounting(&self, volume: &str) -> Vec<ContainerSummary> {
        let state = self.inner().lock();
        state
            .shown
            .containers
            .iter()
            .filter(|it| {
                it.mounts.iter().flatten().any(|mount| mount.name.as_deref() == Some(volume))
            })
            .cloned()
            .collect()
    }

    /// What is on a network, as the list says (a network's own record says
    /// it only for running containers).
    pub fn containers_on(&self, network: &NetworkSummary) -> Vec<ContainerSummary> {
        let state = self.inner().lock();
        let members = network.containers.as_ref();
        state
            .shown
            .containers
            .iter()
            .filter(|it| {
                members.is_some_and(|members| members.contains_key(&it.id))
                    || it.network_names().contains(&network.name)
            })
            .cloned()
            .collect()
    }

    /// The projects a checkout holds — its compose stack. `checkout`: its
    /// real path, links resolved.
    pub fn projects_in(&self, checkout: &str) -> Vec<ComposeProject> {
        let state = self.inner().lock();
        compose::projects_in(&state.shown.projects, checkout).into_iter().cloned().collect()
    }

    fn running_engine(&self) -> Result<Engine, DockerError> {
        self.engine().ok_or_else(|| DockerError::new(0, "Docker isn't running."))
    }

    /// An action, then the list at once rather than at the event.
    pub fn perform(&self, action: ContainerAction, id: &str) -> Result<(), DockerError> {
        block_on(self.running_engine()?.perform(action, id))?;
        self.reload();
        Ok(())
    }

    pub fn remove(&self, id: &str, force: bool, volumes: bool) -> Result<(), DockerError> {
        block_on(self.running_engine()?.remove_container(id, force, volumes))?;
        self.reload();
        Ok(())
    }

    /// Its new name, and the list saying it at once.
    pub fn rename(&self, id: &str, name: &str) -> Result<(), DockerError> {
        block_on(self.running_engine()?.rename_container(id, name))?;
        self.reload();
        Ok(())
    }
}

impl Docker for DockerModel {
    fn target(&self) -> Option<Endpoint> {
        DockerModel::target(self)
    }

    fn is_watching(&self) -> bool {
        DockerModel::is_watching(self)
    }

    fn connection(&self) -> EngineConnection {
        DockerModel::connection(self)
    }

    fn engine(&self) -> Option<Engine> {
        DockerModel::engine(self)
    }

    fn start(&self) {
        DockerModel::start(self);
    }

    fn reconnect(&self) {
        DockerModel::reconnect(self);
    }

    fn look(&self) {
        DockerModel::look(self);
    }

    fn end_look(&self) {
        DockerModel::end_look(self);
    }

    fn pause(&self, duration: Duration) -> impl Future<Output = ()> {
        let (sender, receiver) = futures::channel::oneshot::channel();
        thread::spawn(move || {
            thread::sleep(duration);
            let _ = sender.send(());
        });
        async move {
            let _ = receiver.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(id: &str, name: &str) -> ContainerSummary {
        serde_json::from_value(serde_json::json!({
            "Id": id, "Names": [format!("/{name}")], "Image": "nginx", "Created": 1,
            "State": "running", "Status": "Up",
        }))
        .expect("a row")
    }

    #[test]
    fn a_container_by_its_id_its_name_then_the_start_of_its_id() {
        let containers =
            [summary("abc123", "web"), summary("abd456", "abc"), summary("ffff", "db")];
        let found = |it: &str| container(&containers, it).map(|it| it.id.clone());
        assert_eq!(found("abc123").as_deref(), Some("abc123"));
        assert_eq!(found("db").as_deref(), Some("ffff"));
        assert_eq!(found("abc").as_deref(), Some("abd456"), "a name before the start of an ID");
        assert_eq!(found("abd").as_deref(), Some("abd456"));
        assert_eq!(found("ab").as_deref(), Some("abc123"), "the first whose ID begins so");
        assert_eq!(found("zz"), None);
    }

    #[test]
    fn a_wait_in_words() {
        assert_eq!(seconds(Duration::from_secs(10)), "10 seconds");
        assert_eq!(seconds(Duration::from_secs(1)), "1 second");
        assert_eq!(seconds(Duration::from_millis(300)), "0.3 seconds");
    }
}
