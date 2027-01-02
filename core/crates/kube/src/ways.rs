//! The ways to all clusters: which are open, who asks by them, and what became of
//! it.
//!
//! There is one [`Ways`] in the app. Whoever wants something of a cluster asks by
//! it and by nothing else, so there is one proxy to a cluster however many ask, and
//! what one of them hears of a failed sign-in holds for all. The cluster's Prometheus has
//! a second one, for nothing else goes through that, and nothing of it through the first.
//!
//! Nothing here has a thread for its waiting, or a clock: the futures are for the
//! app to run, and the time is its [`Clock`]'s. A request is given up by dropping
//! its future.

mod access;
pub(crate) mod changes;
mod forward;
mod inside;
mod resizing;
mod rules;
mod tab;
mod within;
mod written;

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::FutureExt;
use futures::channel::oneshot;
use futures::future::{self, BoxFuture, Shared};
use overterm_kube_gitops::minute::Minutes;
use overterm_kube_prometheus::answer::LONGEST;
use overterm_kube_prometheus::service::Service;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::problem::{Answer as Whole, Problem, SignIn, Why};
use overterm_kube_rows::slots::For;
use overterm_kube_rows::wire::{Heard, Now, Occasion};
use overterm_net::{Address, Net};
use overterm_platform::process::{
    Cancel, Command, Environment, Keep, Processes, Run, find_program,
};
use overterm_platform::{Folder, Platform};

use crate::forward::{Failed, Forwards, Line, last_line};
use crate::kubectl::locate;
use crate::tab::Tool;
use crate::tab::chart::{Renders, is_given};
use crate::told::Lets;
use crate::within::{Ended, Exec, Hears};
use crate::{Context, Contexts, Kubectl, Only, Proxy, told};
pub use access::Tells;
pub use changes::Changing;
use changes::Reviews;
use rules::{Leave, Rules, To, Told};
pub use written::{Fate, Trial};

/// The time, and waiting for it.
pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> Now;
    /// Is over once it is `then`, as [`Now::since`] counts; at once, if it was.
    fn sleep_until(&self, then: Duration) -> BoxFuture<'static, ()>;
}

/// Opens a way to the cluster a context names, or to that `prometheus` in it and nothing
/// else.
pub trait Opens: Send + Sync + 'static {
    /// Blocks until it is open, on a thread of its own.
    fn open(
        &self,
        context: &Context,
        prometheus: Option<&Service>,
        cancel: &Cancel,
    ) -> Result<Box<dyn Way>, Problem>;

    /// The same for that one request and nothing else.
    fn open_only(
        &self,
        context: &Context,
        only: &Only,
        cancel: &Cancel,
    ) -> Result<Box<dyn Way>, Problem>;

    /// Starts a forward. Blocks until it listens.
    fn forward(
        &self,
        _context: &Context,
        _line: &Line,
        _cancel: &Cancel,
    ) -> Result<Box<dyn Forwards>, Failed> {
        Err(Failed::for_good("Nobody forwards here."))
    }

    /// Runs one to its end. `hears` is given what it prints, and says when that is enough.
    fn exec(
        &self,
        _context: &Context,
        _exec: Exec,
        _hears: Hears<'static>,
        _cancel: &Cancel,
    ) -> Result<Ended, String> {
        Err("Nobody runs anything in a container here.".into())
    }

    /// How that program is called in a terminal: by its name, or by its whole path where that
    /// has none of it. None: it isn't there. Blocks.
    fn finds(&self, _tool: Tool) -> Option<String> {
        None
    }

    /// What `helm template` prints, run where it reaches no cluster. Blocks.
    fn renders(&self, _it: Renders) -> Result<Vec<u8>, String> {
        Err("Nobody renders anything here.".into())
    }
}

/// One that is open. It ends when it is dropped, or before.
pub trait Way: Send + Sync + 'static {
    fn address(&self) -> Address;
    /// Told the path of each request before it is sent, in the order they are begun: a
    /// server hears of them in any order, and of one that is given up late or never.
    fn asks(&self, _path: &str) {}
    fn is_running(&self) -> bool;
    /// How much it has printed by now, and the last of what it printed after so much: why a
    /// sign-in failed.
    fn printed(&self) -> u64;
    fn printed_since(&self, length: u64) -> String;
    /// Ends it, though somebody waits for an answer by it. Returns at once.
    fn close(&self);
}

/// Opens each with the `kubectl` that is installed.
pub struct Kubectls {
    pub platform: Platform,
    pub processes: Processes,
    /// What programs are started with: the login shell's.
    pub environment: Environment,
    /// Where a person says it is (`kubernetes.kubectlPath`).
    pub set: Option<String>,
    /// The same of `helm` (`kubernetes.helmPath`).
    pub helm: Option<String>,
}

impl Opens for Kubectls {
    fn open(
        &self,
        context: &Context,
        prometheus: Option<&Service>,
        cancel: &Cancel,
    ) -> Result<Box<dyn Way>, Problem> {
        self.opens(context, prometheus.map_or(Lets::Cluster, Lets::Prometheus), cancel)
    }

    fn open_only(
        &self,
        context: &Context,
        only: &Only,
        cancel: &Cancel,
    ) -> Result<Box<dyn Way>, Problem> {
        self.opens(context, Lets::Only(only), cancel)
    }

    fn forward(
        &self,
        context: &Context,
        line: &Line,
        cancel: &Cancel,
    ) -> Result<Box<dyn Forwards>, Failed> {
        self.forwards(context, line, cancel)
    }

    fn exec(
        &self,
        context: &Context,
        exec: Exec,
        hears: Hears<'static>,
        cancel: &Cancel,
    ) -> Result<Ended, String> {
        self.execs(context, exec, hears, cancel)
    }

    fn finds(&self, tool: Tool) -> Option<String> {
        let (home, name) = (self.platform.folders().path(Folder::Home), tool.name());
        let set = self.helm.as_deref().filter(|_| tool == Tool::Helm);
        let found = locate(name, home, &self.environment, set)?;
        // What a terminal would find by the name is called by it.
        match find_program(name, &self.environment) {
            Some(own) if own == found => Some(name.to_owned()),
            _ => Some(found.to_str()?.to_owned()),
        }
    }

    fn renders(&self, it: Renders) -> Result<Vec<u8>, String> {
        let home = self.platform.folders().path(Folder::Home);
        let helm = locate("helm", home, &self.environment, self.helm.as_deref());
        let helm = helm.ok_or_else(|| Tool::Helm.is_missing())?;
        let mut environment = self.environment.clone();
        environment.retain(|name, _| is_given(name));
        // Not even a template's `lookup` has whom to ask.
        environment.set("KUBECONFIG", if cfg!(windows) { "NUL" } else { "/dev/null" });
        let command = Command::new(helm, environment).args(it.words).purpose("helm template");
        let run = Run::new(command)
            .input(it.input)
            .timeout(Some(it.within))
            .keep_stdout(Keep::First(it.most + 1))
            .keep_stderr(Keep::Last(16 << 10));
        let finished = self.processes.run(run, &Cancel::new());
        let finished = finished.map_err(|why| format!("helm couldn't start: {why}."))?;
        if finished.stopped.is_some() {
            return Err(format!("helm template wasn't done in {} s.", it.within.as_secs()));
        }
        if !finished.succeeded() {
            let said = last_line(&String::from_utf8_lossy(&finished.stderr));
            let said = said.unwrap_or_else(|| "it said nothing of why".into());
            return Err(format!("helm template failed: {said}"));
        }
        if finished.stdout.len() > it.most {
            let most = it.most >> 20;
            return Err(format!("The chart renders to more than {most} MB: too much to compare."));
        }
        Ok(finished.stdout)
    }
}

impl Kubectls {
    fn opens(
        &self,
        context: &Context,
        lets: Lets,
        cancel: &Cancel,
    ) -> Result<Box<dyn Way>, Problem> {
        let Self { platform, processes, environment, set, .. } = self;
        // Looked for each time: it may have been installed since.
        let kubectl = Kubectl::find(platform, environment, set.as_deref())?;
        let proxy = Proxy::open(platform, processes, &kubectl, context, lets, cancel)?;
        Ok(Box::new(proxy))
    }
}

/// How many ways may be open, and for how long one that nobody uses.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// `kubernetes.maxProxies`.
    pub most: usize,
    /// `kubernetes.proxyIdleMinutes`.
    pub idle: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self { most: 4, idle: Duration::from_secs(600) }
    }
}

/// How it stands with the way to one cluster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stand {
    /// Nobody asks, and nothing is open.
    Closed,
    Opens,
    Open,
    /// It waits until the sign-in of this context is over: one browser at a time.
    Behind(String),
    /// The program that signs in hasn't come back for a while. A browser may wait
    /// for the person, or it can't open one. What they can do is run
    /// [`Problem::SigningIn`]'s command in a terminal; the request goes on.
    NeedsSignIn,
    Failed(Problem),
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unanswered {
    NoWay(Problem),
    /// It would have been longer than this many bytes.
    TooLong {
        most: usize,
    },
}

/// What the server answered: its own refusals too.
#[derive(Clone, PartialEq, Eq)]
pub struct Answer {
    pub code: u16,
    /// Its `Retry-After`, as it is written.
    pub retry_after: Option<String>,
    pub body: Vec<u8>,
}

/// What a request that streams began with.
pub enum Began {
    Stream(Box<Stream>),
    /// The server wouldn't, and said why.
    Refused(Answer),
}

/// An answer that comes for as long as it lasts. The way stays open for it, and it
/// ends when this is dropped.
pub struct Stream {
    stream: overterm_net::Stream,
    asking: Asking,
    way: Arc<dyn Way>,
    _given_up: GivesUp,
}

/// The longest whole answer that is taken. A list comes in pages, and 500 objects
/// with all they have are a few MB.
const MOST: usize = 64 << 20;

/// The longest refusal of a request that streams.
const LONGEST_REFUSAL: usize = 1 << 20;

/// How long a request may go unanswered. Who follows a list gives it up sooner.
const UNANSWERED: Duration = Duration::from_secs(120);

/// The same while a person signs in in a browser, for longer than kubelogin waits
/// for them (three minutes): it says why it gave up.
const UNANSWERED_IN_A_BROWSER: Duration = Duration::from_secs(300);

/// How long a proxy that says that a program failed is waited for to have printed why,
/// and how often it is looked at meanwhile. Both come from it at once, by two ways, and on
/// a busy computer the answer is read first.
const PRINTS: Duration = Duration::from_secs(2);
const A_LOOK: Duration = Duration::from_millis(20);

#[derive(Clone)]
pub struct Ways(Arc<Inner>);

struct Inner {
    net: Net,
    clock: Arc<dyn Clock>,
    opens: Arc<dyn Opens>,
    tells: Box<dyn Fn() + Send + Sync>,
    minutes: Arc<Mutex<Minutes<String>>>,
    /// Whoever has it changes something: one at a time.
    turn: Arc<futures::lock::Mutex<()>>,
    all: Mutex<All>,
}

struct All {
    rules: Rules,
    open: HashMap<To, Arc<dyn Way>>,
    opening: HashMap<To, Opening>,
    last: u64,
    /// Those to be ended once this isn't locked any more.
    closed: Vec<Arc<dyn Way>>,
    /// Whether those who wait have to look again.
    is_new: bool,
    waiting: Vec<oneshot::Sender<()>>,
    /// As it was told last.
    stands: HashMap<String, Stand>,
    reviews: Reviews,
}

/// A way that is being opened, for all who want it.
struct Opening {
    /// Another one's, once this was given up.
    number: u64,
    cancel: Cancel,
    opened: Opened,
}

type Opened = Shared<BoxFuture<'static, Result<(), Problem>>>;

/// Somebody who may ask, for as long as they do.
struct Asking {
    ways: Ways,
    /// `None` once it is handed back.
    leave: Option<Leave>,
    context: Context,
    /// How much its way had printed before it asked.
    printed: u64,
}

/// Gives a request up when it is dropped: one that was sent goes on by itself
/// otherwise.
struct GivesUp(overterm_net::Cancel);

impl Drop for GivesUp {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl Ways {
    /// `tells` is called whenever a [`Stand`] may be another, on whatever thread.
    pub fn new(
        net: Net,
        clock: Arc<dyn Clock>,
        opens: impl Opens,
        limits: Limits,
        tells: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let all = All {
            rules: Rules::new(limits),
            open: HashMap::new(),
            opening: HashMap::new(),
            last: 0,
            closed: Vec::new(),
            is_new: false,
            waiting: Vec::new(),
            stands: HashMap::new(),
            reviews: Reviews::default(),
        };
        let (opens, tells) = (Arc::new(opens), Box::new(tells));
        let (minutes, turn) = (Arc::default(), Arc::default());
        Self(Arc::new(Inner { net, clock, opens, tells, minutes, turn, all: Mutex::new(all) }))
    }

    /// The contexts are these now. Nobody is asked before they are told. A way that
    /// leads elsewhere than its context does now is closed.
    pub fn tell(&self, contexts: &Contexts) {
        self.with(|all, _| {
            let others = all.rules.tell(contexts);
            all.close_all(&others);
            all.reviews.forget(&others);
        });
    }

    /// Closes what nobody used for too long, and says when a sign-in takes too
    /// long: to be run for as long as the ways are there. It doesn't hold them, and
    /// is over when the last who does lets go, which closes them all.
    pub fn keep(&self) -> impl Future<Output = ()> + Send + 'static {
        let ways = Arc::downgrade(&self.0);
        async move {
            loop {
                let Some(there) = ways.upgrade().map(Self) else { return };
                let now = there.now();
                let (wakes, news) = {
                    let mut all = there.lock();
                    (all.rules.wakes(now), all.news())
                };
                let sleep = match wakes {
                    Some(at) => there.0.clock.sleep_until(at),
                    None => future::pending().boxed(),
                };
                drop(there);
                future::select(sleep, news).await;
                let Some(there) = ways.upgrade().map(Self) else { return };
                there.with(|all, now| {
                    let idle = all.rules.idle(now);
                    all.close(&idle);
                });
            }
        }
    }

    pub fn stand(&self, context: &str) -> Stand {
        let now = self.now();
        self.lock().rules.stand(context, now)
    }

    /// Lets what failed be tried again, of one context or of all. A sign-in that
    /// failed is, only when a person asks for it.
    pub fn retry(&self, context: Option<&str>, on: Occasion) {
        self.with(|all, _| {
            let closes = all.rules.retry(context, on);
            all.close_all(&closes);
        });
    }

    /// The person signs in at a terminal. Nobody asks until they say that they did,
    /// with [`retry`](Self::retry).
    pub fn signs_in_elsewhere(&self, context: &str) {
        self.with(|all, now| {
            all.rules.signs_in_elsewhere(context, now);
            all.close_all(&[context.to_owned()]);
        });
    }

    /// One GET, answered as a whole.
    pub fn get(
        &self,
        context: &Context,
        whose: For,
        ask: Ask,
    ) -> impl Future<Output = Result<Answer, Unanswered>> + Send + 'static {
        self.gets(context, None, whose, ask, MOST)
    }

    /// The same, given up once its answer is longer than `most` bytes.
    pub fn get_at_most(
        &self,
        most: usize,
        context: &Context,
        whose: For,
        ask: Ask,
    ) -> impl Future<Output = Result<Answer, Unanswered>> + Send + 'static {
        self.gets(context, None, whose, ask, most.min(MOST))
    }

    /// The same of a Prometheus in it, by a way of its own. Nothing is asked but a query:
    /// any other path is refused, as `kubectl` would.
    pub fn get_of(
        &self,
        prometheus: &Service,
        context: &Context,
        whose: For,
        ask: Ask,
    ) -> impl Future<Output = Result<Answer, Unanswered>> + Send + 'static {
        self.gets(context, Some(prometheus), whose, ask, LONGEST)
    }

    fn gets(
        &self,
        context: &Context,
        prometheus: Option<&Service>,
        whose: For,
        ask: Ask,
        most: usize,
    ) -> impl Future<Output = Result<Answer, Unanswered>> + Send + 'static {
        let (ways, context) = (self.clone(), context.clone());
        let to = To { prometheus: prometheus.cloned(), ..To::cluster(&context.name) };
        async move {
            let is_allowed = to.prometheus.as_ref().is_none_or(|it| it.allows(&ask.path));
            if !is_allowed {
                return Ok(Answer { code: 403, retry_after: None, body: b"Forbidden".to_vec() });
            }
            let mut asking = ways.enter(context, to, whose).await?;
            let way = asking.way().await?;
            ways.with(|all, now| all.is_new = all.rules.asks(asking.leave(), now));
            let given_up = GivesUp(overterm_net::Cancel::new());
            way.asks(&ask.path);
            let transport = asking.transport(way.as_ref(), most);
            let answer = transport.send(request(ask), &given_up.0).await;
            asking.hears(answer, way.as_ref()).await
        }
    }

    /// One GET whose answer goes on.
    pub fn stream(
        &self,
        context: &Context,
        whose: For,
        ask: Ask,
    ) -> impl Future<Output = Result<Began, Unanswered>> + Send + 'static {
        let (ways, context) = (self.clone(), context.clone());
        async move {
            let to = To::cluster(&context.name);
            let mut asking = ways.enter(context, to, whose).await?;
            let way = asking.way().await?;
            let given_up = GivesUp(overterm_net::Cancel::new());
            way.asks(&ask.path);
            let transport = asking.transport(way.as_ref(), MOST);
            let mut stream = match transport.stream(request(ask), &given_up.0).await {
                Ok(stream) => stream,
                Err(error) => {
                    return asking.hears(Err(error), way.as_ref()).await.map(Began::Refused);
                }
            };
            if (200..300).contains(&stream.status) {
                asking.answered();
                let _given_up = given_up;
                return Ok(Began::Stream(Box::new(Stream { stream, asking, way, _given_up })));
            }
            let mut body = Vec::new();
            while body.len() < LONGEST_REFUSAL
                && let Some(Ok(bytes)) = stream.next().await
            {
                body.extend_from_slice(&bytes);
            }
            let (status, headers) = (stream.status, std::mem::take(&mut stream.headers));
            let refusal = overterm_net::Response { status, headers, body };
            asking.hears(Ok(refusal), way.as_ref()).await.map(Began::Refused)
        }
    }

    /// Waits until `whose` may ask.
    async fn enter(&self, context: Context, to: To, whose: For) -> Result<Asking, Problem> {
        loop {
            let may = |all: &mut All, now| all.rules.may(&context, to.clone(), whose, now);
            let told = self.with(|all, now| match may(all, now) {
                Told::Goes { leave, closes } => {
                    all.close(&closes);
                    Ok(Ok(leave))
                }
                Told::Waits => Err(all.news()),
                Told::Not(problem) => Ok(Err(problem)),
            });
            match told {
                Ok(leave) => {
                    return Ok(Asking {
                        ways: self.clone(),
                        leave: Some(leave?),
                        context,
                        printed: 0,
                    });
                }
                Err(news) => news.await,
            }
        }
    }

    /// The way of `leave`, or what is to be waited for until there is one.
    fn way(
        &self,
        context: &Context,
        leave: &Leave,
    ) -> Result<Result<Arc<dyn Way>, Opened>, Problem> {
        self.with(|all, _| {
            if !all.rules.is_held(leave) {
                return Err(Problem::Closed);
            }
            if let Some(way) = all.open.get(&leave.to) {
                if way.is_running() {
                    all.rules.opened(leave);
                    return Ok(Ok(way.clone()));
                }
                all.closed.extend(all.open.remove(&leave.to));
            }
            if let Some(opening) = all.opening.get(&leave.to) {
                return Ok(Err(opening.opened.clone()));
            }
            all.last += 1;
            let opening = self.open(context.clone(), leave.to.clone(), all.last);
            let opened = opening.opened.clone();
            all.opening.insert(leave.to.clone(), opening);
            Ok(Err(opened))
        })
    }

    /// Opens a way on a thread of its own.
    fn open(&self, context: Context, to: To, number: u64) -> Opening {
        let (says, said) = oneshot::channel();
        let cancel = Cancel::new();
        let (ways, cancelled) = (self.clone(), cancel.clone());
        let opens = move || {
            let opened = ways.0.opens.open(&context, to.prometheus.as_ref(), &cancelled);
            let _ = says.send(ways.opened(&to, number, opened));
        };
        let thread = std::thread::Builder::new().name("overterm-kube".into()).spawn(opens);
        // Without a thread nobody says anything.
        let nothing = if thread.is_ok() { Problem::Closed } else { Problem::NotStarted(None) };
        let opened = said.map(|said| said.unwrap_or(Err(nothing))).boxed().shared();
        Opening { number, cancel, opened }
    }

    fn opened(
        &self,
        to: &To,
        number: u64,
        opened: Result<Box<dyn Way>, Problem>,
    ) -> Result<(), Problem> {
        self.with(|all, now| {
            // Nobody waits for it any more, or they wait for another by now.
            if all.opening.get(to).is_none_or(|opening| opening.number != number) {
                all.closed.extend(opened.ok().map(Arc::from));
                return Err(Problem::Closed);
            }
            all.opening.remove(to);
            match opened {
                Ok(way) => {
                    all.open.insert(to.clone(), way.into());
                    Ok(())
                }
                Err(problem) => {
                    all.rules.fails(to, &problem, now);
                    Err(problem)
                }
            }
        })
    }

    /// How often the objects of each cluster were asked for one by one lately, whoever asked
    /// and in whichever window. By the name of its context.
    pub(crate) fn minutes(&self) -> Arc<Mutex<Minutes<String>>> {
        self.0.minutes.clone()
    }

    /// What its waits go by: a test's own, there.
    pub fn clock(&self) -> Arc<dyn Clock> {
        self.0.clock.clone()
    }

    fn now(&self) -> Duration {
        self.0.clock.now().since
    }

    fn lock(&self) -> MutexGuard<'_, All> {
        self.0.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes something, then tells those who care for it.
    fn with<R>(&self, change: impl FnOnce(&mut All, Duration) -> R) -> R {
        let now = self.now();
        let mut all = self.lock();
        let result = change(&mut all, now);
        let closed = std::mem::take(&mut all.closed);
        let is_new = std::mem::take(&mut all.is_new);
        let waiting = if is_new { std::mem::take(&mut all.waiting) } else { Vec::new() };
        let stands = all.rules.stands(now);
        let is_other = all.stands != stands;
        all.stands = stands;
        drop(all);
        // Not while it is locked: ending a program takes a moment.
        closed.iter().for_each(|way| way.close());
        drop(closed);
        for waits in waiting {
            let _ = waits.send(());
        }
        if is_other {
            (self.0.tells)();
        }
        result
    }
}

impl All {
    fn close(&mut self, ways: &[To]) {
        for to in ways {
            self.closed.extend(self.open.remove(to));
            if let Some(opening) = self.opening.remove(to) {
                opening.cancel.cancel();
            }
            self.is_new = true;
        }
    }

    /// All ways of these contexts.
    fn close_all(&mut self, contexts: &[String]) {
        let ways = self.open.keys().chain(self.opening.keys());
        let ways: Vec<_> = ways.filter(|to| contexts.contains(&to.context)).cloned().collect();
        self.close(&ways);
        // Who waits for one that never opened is to look again too.
        self.is_new |= !contexts.is_empty();
    }

    /// Is over once something is new.
    fn news(&mut self) -> impl Future<Output = ()> + Send + Unpin + use<> {
        let (tells, told) = oneshot::channel();
        self.waiting.push(tells);
        told.map(|_| ())
    }
}

impl Asking {
    fn leave(&self) -> &Leave {
        self.leave.as_ref().expect("handed back only when it is dropped")
    }

    /// Its way, to be asked now.
    async fn way(&mut self) -> Result<Arc<dyn Way>, Problem> {
        loop {
            match self.ways.way(&self.context, self.leave())? {
                Ok(way) => {
                    self.printed = way.printed();
                    return Ok(way);
                }
                Err(opened) => opened.await?,
            }
        }
    }

    /// Whether the way is still this one's, and wasn't closed for another.
    fn is_held(&self) -> bool {
        self.ways.lock().rules.is_held(self.leave())
    }

    fn sign_in(&self) -> SignIn {
        self.context.auth.as_ref().map_or(SignIn::Itself, |auth| auth.sign_in())
    }

    fn is_prometheus(&self) -> bool {
        self.leave().to.prometheus.is_some()
    }

    fn transport(&self, way: &dyn Way, body: usize) -> overterm_net::Transport {
        let is_browser = self.sign_in() == SignIn::Browser;
        let timeout = if is_browser { UNANSWERED_IN_A_BROWSER } else { UNANSWERED };
        let transport = self.ways.0.net.transport(way.address(), told::HOST);
        transport.limits(overterm_net::Limits { body, timeout })
    }

    fn answered(&mut self) {
        let Self { ways, leave, .. } = self;
        let leave = leave.as_mut().expect("handed back only when it is dropped");
        ways.with(|all, now| {
            all.rules.answered(leave, now);
            all.is_new = true;
        });
    }

    fn failed(&mut self, problem: &Problem) {
        let Self { ways, leave, .. } = self;
        let leave = leave.as_mut().expect("handed back only when it is dropped");
        ways.with(|all, now| {
            all.rules.failed(leave, problem, now);
            all.is_new = true;
        });
    }

    /// What the way printed since this was asked, once that is all it has to say of the
    /// answer. What it said before was of others: somebody may be signed in again since.
    async fn printed(&self, way: &dyn Way, body: &[u8]) -> String {
        let clock = self.ways.clock();
        let until = clock.now().since + PRINTS;
        loop {
            let (printed, now) = (way.printed_since(self.printed), clock.now().since);
            if told::has_said(&printed, body) || now >= until || !self.is_held() {
                return printed;
            }
            clock.sleep_until(now + A_LOOK).await;
        }
    }

    /// What came back: the server's answer, or `kubectl`'s own word that it has
    /// none.
    async fn hears(
        &mut self,
        came: Result<overterm_net::Response, overterm_net::Error>,
        way: &dyn Way,
    ) -> Result<Answer, Unanswered> {
        let response = match came {
            Ok(response) => response,
            Err(overterm_net::Error::TooLarge { limit }) => {
                self.answered();
                return Err(Unanswered::TooLong { most: limit });
            }
            Err(error) => return Err(self.has_none(&error)),
        };
        let sign_in = self.sign_in();
        let problem = |printed: &str| {
            let whole = Whole {
                code: response.status,
                content_type: response.header("Content-Type"),
                body: &response.body,
                printed,
            };
            Problem::of_answer(whole, &sign_in)
        };
        let mut found = problem("");
        let is_prometheus = self.is_prometheus();
        match found {
            // It may want a sign-in of its own, and whoever put it there can say anything:
            // whether the cluster refuses this person, the cluster itself says on its own way.
            Some(Problem::Refused { .. }) if is_prometheus => found = None,
            // The same words may be its own. `kubectl` prints them when they are not.
            Some(_) if is_prometheus => {
                let printed = self.printed(way, &response.body).await;
                found = problem(&printed).filter(|_| told::has_said(&printed, &response.body));
            }
            // Only of a program that failed is there more to know than the answer says.
            Some(
                Problem::AwsSignIn { .. } | Problem::SignInFailed(_) | Problem::NoCredentials(_),
            ) => found = problem(&self.printed(way, &response.body).await),
            _ => {}
        }
        if let Some(problem) = found {
            if !self.is_held() {
                // Its sign-in program was ended with it, and `kubectl` tells that.
                return Err(Problem::Closed.into());
            }
            self.failed(&problem);
            return Err(problem.into());
        }
        self.answered();
        Ok(Answer {
            code: response.status,
            retry_after: response.header("Retry-After").map(Into::into),
            body: response.body,
        })
    }

    /// Nothing came back at all.
    fn has_none(&mut self, error: &overterm_net::Error) -> Unanswered {
        if !self.is_held() {
            return Problem::Closed.into();
        }
        // A Prometheus may take as long as it likes, which says nothing of a sign-in.
        let sign_in = if self.is_prometheus() { SignIn::Itself } else { self.sign_in() };
        let problem = match (error, sign_in) {
            (overterm_net::Error::TimedOut, SignIn::Browser) => Problem::SignInTimedOut,
            (overterm_net::Error::TimedOut, SignIn::Aws { .. } | SignIn::Program(_)) => {
                Problem::NoCredentials(Some(Why::TookTooLong))
            }
            (overterm_net::Error::TimedOut, SignIn::Itself) => {
                Problem::Broken(Some(Why::TookTooLong))
            }
            // `kubectl` itself is gone or going: its words would be the last we
            // have of it, and they are of another matter.
            _ => Problem::Broken(None),
        };
        self.failed(&problem);
        problem.into()
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        let Some(leave) = self.leave.take() else { return };
        self.ways.with(|all, now| {
            let to = leave.to.clone();
            all.rules.done(leave, now);
            if !all.rules.is_wanted(&to) {
                all.close(&[to]);
            }
            all.is_new = true;
        });
    }
}

impl Stream {
    /// The next of it; `None` at its end.
    pub async fn next(&mut self) -> Option<Result<Vec<u8>, Problem>> {
        Some(match self.stream.next().await? {
            Ok(bytes) => Ok(bytes.into()),
            Err(_) => {
                // Closed for somebody else, or the cluster's own connection broke.
                let is_there = self.way.is_running() && self.asking.is_held();
                Err(if is_there { Problem::Broken(Some(Why::Broke)) } else { Problem::Closed })
            }
        })
    }
}

fn request(ask: Ask) -> overterm_net::Request {
    overterm_net::Request::get(ask.path).header("Accept", ask.accept)
}

impl Unanswered {
    /// Why, for a person who looks at `context`.
    pub fn said(&self, context: &str) -> String {
        match self {
            Self::NoWay(problem) => problem.said(context),
            Self::TooLong { most } => {
                format!("The answer is longer than {} MB, so it isn't read.", most >> 20)
            }
        }
    }

    /// What to tell who asked, with [`said`](Self::said) as the words. An answer
    /// that is too long would be so again.
    pub fn heard<'a>(&self, words: &'a str) -> Heard<'a> {
        match self {
            Self::NoWay(problem) => problem.heard(words),
            Self::TooLong { .. } => Heard::TooLong(words),
        }
    }
}

impl From<Problem> for Unanswered {
    fn from(problem: Problem) -> Self {
        Self::NoWay(problem)
    }
}

/// Never with the body: it may be a Secret's.
impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let length = self.body.len();
        f.debug_struct("Answer").field("code", &self.code).field("length", &length).finish()
    }
}

#[cfg(test)]
pub(crate) mod tests;
