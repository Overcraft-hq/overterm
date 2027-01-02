//! The clusters, for all windows of the app: the contexts there are, and one way to each
//! that somebody looks at.
//!
//! - **Nothing is read before a page is on screen.** No kubeconfig, and no `kubectl` is
//!   started: with the feature off, never. While one is, its files are looked at every few
//!   seconds, which costs a look at their dates.
//! - **What a cluster needs to be reached is made once** ([`Reach`]), beside the interface:
//!   the login shell may take a second to say its environment. Another `kubectl` or other
//!   limits in the settings make it anew, and whoever used the old one goes over.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use futures::future::{BoxFuture, FutureExt as _};
use gpui::{App, BackgroundExecutor, Context, Entity, EntityId, Task, WeakEntity, prelude::*};
use overterm_database::origin::Pod;
use overterm_kube::forward::{Failed, Forwards, Line};
use overterm_kube::settings::{ContextSettings, of_contexts};
use overterm_kube::tab::Tool;
use overterm_kube::tab::chart::Renders;
use overterm_kube::within::{Ended, Exec, Hears};
use overterm_kube::{
    Client, Clock, Contexts, Kubeconfigs, Kubectls, Limits, Only, Opens, Reading, Unread, Way, Ways,
};
use overterm_kube_detail::health::ignored::Ignored;
use overterm_kube_gitops::binding::{Binding, Bindings};
use overterm_kube_prometheus::service::Service;
use overterm_kube_rows::problem::Problem;
use overterm_kube_rows::saved::Saved;
use overterm_kube_rows::wire::{Now, Occasion};
use overterm_net::Net;
use overterm_platform::Platform;
use overterm_platform::process::{Cancel, Environment, Processes};
use overterm_settings::value::Value;

use crate::detail::logs::Databases;
use crate::docs::Docs;
use crate::follows::Followed;
use crate::lists::{List, THE_FILTERS, THE_IGNORED};
use crate::numbers::Numbers;
use crate::reaching::Coming;
use crate::remembered::{self, Remembered};
use crate::setting::Writes;
use crate::terminal::Pinned;
use crate::typed::Lines;
use crate::watches::Watches;
use crate::{forward_sets, forwards};

/// Between two looks at the files while a page is on screen.
const LOOKS: Duration = Duration::from_secs(3);

/// How long somebody may write into a file before it is waited for no more.
const WRITTEN: Duration = Duration::from_secs(5);

/// What the person set, as much of it as the page needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// `kubernetes.enabled`.
    pub is_on: bool,
    pub kubeconfigs: Vec<String>,
    pub contexts: BTreeMap<String, ContextSettings>,
    pub pinned: Vec<String>,
    pub favourites: Vec<String>,
    pub kubectl: Option<String>,
    /// The same of `helm`.
    pub helm: Option<String>,
    pub most: usize,
    pub idle: Duration,
    /// So many containers' logs are followed at once where they are merged.
    pub streams: usize,
    /// What a debug container is made of, where a context's own settings don't say.
    pub debug_image: String,
    /// So many rollouts are followed at once.
    pub follows: usize,
    /// One that a change here began is followed by itself.
    pub follows_writes: bool,
    /// What bound checkouts deploy is watched while nobody looks.
    pub notifies: bool,
    /// `database.enabled`, `api.enabled` and `docker.enabled`: their pages are there to be led
    /// to.
    pub has_databases: bool,
    pub has_apis: bool,
    pub has_docker: bool,
}

impl Options {
    /// Read from the settings by their keys.
    pub fn of(value: impl Fn(&str) -> Option<Value>) -> Self {
        let list = |key| value(key).and_then(|it| Some(it.as_list()?.to_vec())).unwrap_or_default();
        let number = |key, or: f64| value(key).and_then(|it| it.as_number()).unwrap_or(or);
        let text = |key| value(key).and_then(|it| Some(it.as_str()?.trim().to_owned()));
        let kubectl = value("kubernetes.kubectlPath").and_then(|it| Some(it.as_str()?.to_owned()));
        let debug_image = text("kubernetes.debugImage").filter(|it| !it.is_empty());
        Self {
            is_on: value("kubernetes.enabled").and_then(|it| it.as_bool()) == Some(true),
            kubeconfigs: list("kubernetes.kubeconfigs"),
            contexts: of_contexts(value("kubernetes.contexts").as_ref()),
            pinned: list("kubernetes.pinnedContexts"),
            favourites: list("kubernetes.favoriteKinds"),
            kubectl: kubectl.filter(|path| !path.trim().is_empty()),
            helm: text("kubernetes.helmPath").filter(|path| !path.is_empty()),
            most: number("kubernetes.maxProxies", 4.0).clamp(1.0, 64.0) as usize,
            idle: Duration::from_secs_f64(
                number("kubernetes.proxyIdleMinutes", 10.0).clamp(0.1, 1_440.0) * 60.0,
            ),
            streams: number("kubernetes.logStreams", 10.0).clamp(1.0, 50.0) as usize,
            follows: number("kubernetes.backgroundWatches", 4.0).clamp(1.0, 16.0) as usize,
            follows_writes: value("kubernetes.followAfterWrite").and_then(|it| it.as_bool())
                != Some(false),
            notifies: value("kubernetes.notifyOnFailure").and_then(|it| it.as_bool())
                != Some(false),
            has_databases: value("database.enabled").and_then(|it| it.as_bool()) == Some(true),
            has_apis: value("api.enabled").and_then(|it| it.as_bool()) == Some(true),
            has_docker: value("docker.enabled").and_then(|it| it.as_bool()) == Some(true),
            debug_image: debug_image.unwrap_or_else(|| "busybox:1.36".into()),
        }
    }
}

/// The time as the app's executor has it, which a test's goes on by itself.
struct Executors {
    executor: BackgroundExecutor,
    began: Instant,
}

impl Clock for Executors {
    fn now(&self) -> Now {
        let since = self.executor.now().saturating_duration_since(self.began);
        Now { since, clock: wall() }
    }

    fn sleep_until(&self, then: Duration) -> BoxFuture<'static, ()> {
        self.executor.timer(then.saturating_sub(self.now().since)).boxed()
    }
}

/// Milliseconds since 1970.
pub fn wall() -> i64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

/// Who opens a way: the `kubectl` that is installed, or a test's own.
pub type Opener = Arc<dyn Fn(&Environment, &Options) -> Box<dyn Opens> + Send + Sync>;

struct Boxed(Box<dyn Opens>);

impl Opens for Boxed {
    fn open(
        &self,
        context: &overterm_kube::Context,
        prometheus: Option<&Service>,
        cancel: &Cancel,
    ) -> Result<Box<dyn Way>, Problem> {
        self.0.open(context, prometheus, cancel)
    }

    fn open_only(
        &self,
        context: &overterm_kube::Context,
        only: &Only,
        cancel: &Cancel,
    ) -> Result<Box<dyn Way>, Problem> {
        self.0.open_only(context, only, cancel)
    }

    fn forward(
        &self,
        context: &overterm_kube::Context,
        line: &Line,
        cancel: &Cancel,
    ) -> Result<Box<dyn Forwards>, Failed> {
        self.0.forward(context, line, cancel)
    }

    fn finds(&self, tool: Tool) -> Option<String> {
        self.0.finds(tool)
    }

    fn renders(&self, it: Renders) -> Result<Vec<u8>, String> {
        self.0.renders(it)
    }

    fn exec(
        &self,
        context: &overterm_kube::Context,
        exec: Exec,
        hears: Hears<'static>,
        cancel: &Cancel,
    ) -> Result<Ended, String> {
        self.0.exec(context, exec, hears, cancel)
    }
}

/// What it takes to ask a cluster.
struct Reach {
    environment: Environment,
    files: Option<Kubeconfigs>,
    net: Net,
    ways: Ways,
    _keeps: Task<()>,
}

pub struct Clusters {
    platform: Platform,
    /// Those that a checkout's git is one of.
    pub(crate) processes: Option<Processes>,
    opener: Opener,
    options: Options,
    reach: Option<Reach>,
    /// Goes up with each new [`Reach`]: what was asked by the old one is to be asked anew.
    pub generation: u64,
    pub contexts: Contexts,
    pub unread: Vec<Unread>,
    /// The files were read at least once.
    pub is_read: bool,
    /// Why nothing could be reached: what failed as the app looked.
    pub failed: Option<String>,
    /// Who writes the settings.
    pub writes: Option<Writes>,
    /// The Database page's saved connections, where the app has that page.
    pub databases: Option<Databases>,
    /// The rollouts that are followed.
    pub follows: Vec<Followed>,
    pub remembered: Remembered,
    /// What a person said that each checkout deploys: the same in all windows.
    pub bindings: Bindings,
    /// Why the file of them couldn't be read, or be written.
    pub unkept: Option<String>,
    /// It is laid aside before a new one takes its place.
    is_unreadable: bool,
    /// What each cluster uses, for as long as a page looks at it.
    numbers: Vec<(overterm_kube::Context, u64, WeakEntity<Numbers>)>,
    shown: HashSet<EntityId>,
    /// The contexts marked as production where a person said yes to reading Helm's records.
    pub reads_releases: HashSet<String>,
    pub terminals: Pinned,
    pub(crate) lines: Lines,
    pub(crate) watches: Watches,
    pub(crate) forwarded: forwards::All,
    pub(crate) sets: forward_sets::All,
    /// The databases that somebody waits for.
    pub(crate) coming: Vec<(Pod, Coming)>,
    /// Filters with a name, and the findings that were accepted.
    pub filters: List<Saved>,
    pub ignored: List<Ignored>,
    /// What each cluster says of its own kinds.
    pub(crate) docs: Entity<Docs>,
    reading: Option<Task<()>>,
    writing: Option<Task<()>>,
    tells: mpsc::UnboundedSender<()>,
    _told: Task<()>,
}

impl Clusters {
    pub fn new(
        platform: &Platform,
        processes: &Processes,
        options: Options,
        cx: &mut App,
    ) -> Entity<Self> {
        let (of, processes) = (platform.clone(), processes.clone());
        let theirs = processes.clone();
        let opener: Opener = Arc::new(move |environment, options| {
            Box::new(Kubectls {
                platform: of.clone(),
                processes: processes.clone(),
                environment: environment.clone(),
                set: options.kubectl.clone(),
                helm: options.helm.clone(),
            })
        });
        let clusters = Self::opened_by(platform, opener, options, cx);
        clusters.update(cx, |it, _| it.processes = Some(theirs));
        clusters
    }

    /// With ways that somebody else opens.
    pub fn opened_by(
        platform: &Platform,
        opener: Opener,
        options: Options,
        cx: &mut App,
    ) -> Entity<Self> {
        let platform = platform.clone();
        cx.new(|cx: &mut Context<Self>| {
            let (tells, mut told) = mpsc::unbounded::<()>();
            let _told = cx.spawn(async move |this, cx| {
                while told.next().await.is_some() {
                    while told.try_recv().is_ok() {}
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            });
            Self {
                platform,
                processes: None,
                opener,
                options,
                reach: None,
                generation: 0,
                contexts: Contexts::default(),
                unread: Vec::new(),
                is_read: false,
                failed: None,
                writes: None,
                databases: None,
                follows: Vec::new(),
                remembered: Remembered::default(),
                bindings: Bindings::default(),
                unkept: None,
                is_unreadable: false,
                numbers: Vec::new(),
                shown: HashSet::new(),
                reads_releases: HashSet::new(),
                terminals: Pinned::default(),
                lines: Lines::default(),
                watches: Watches::default(),
                forwarded: forwards::All::default(),
                sets: forward_sets::All::default(),
                coming: Vec::new(),
                filters: List::default(),
                ignored: List::default(),
                docs: cx.new(|_| Docs::default()),
                reading: None,
                writing: None,
                tells,
                _told,
            }
        })
    }

    pub fn options(&self) -> &Options {
        &self.options
    }

    pub fn platform(&self) -> &Platform {
        &self.platform
    }

    /// The ways there are; `None` until the first reading is over.
    pub fn ways(&self) -> Option<&Ways> {
        self.reach.as_ref().map(|reach| &reach.ways)
    }

    /// The settings are these now.
    pub fn set(&mut self, options: Options, cx: &mut Context<Self>) {
        if self.options == options {
            return;
        }
        let before = std::mem::replace(&mut self.options, options);
        let of = |it: &Options| (it.kubectl.clone(), it.most, it.idle);
        if !self.options.is_on {
            // Off is off: no contexts, no ways, and nothing remembered of them.
            (self.reach, self.is_read) = (None, false);
            (self.contexts, self.unread) = Default::default();
            self.stop_forwards();
            self.docs.update(cx, |it, _| it.forget());
            self.follows.clear();
            self.generation += 1;
        } else if of(&before) != of(&self.options) {
            self.renew(cx);
        }
        if let Some(reach) =
            self.reach.as_mut().filter(|_| before.kubeconfigs != self.options.kubeconfigs)
        {
            reach.files = None;
        }
        self.reading = None;
        self.read(cx);
        self.looks_at_lines(cx);
        cx.notify();
    }

    /// New ways in place of the old ones, for whoever is told of the generation.
    fn renew(&mut self, cx: &mut Context<Self>) {
        let Some(old) = self.reach.take() else { return };
        self.generation += 1;
        self.reach = Some(self.reach(old.environment, old.net, cx));
        if let Some(ways) = self.ways() {
            ways.tell(&self.contexts);
        }
    }

    fn reach(&self, environment: Environment, net: Net, cx: &mut Context<Self>) -> Reach {
        let executor = cx.background_executor().clone();
        let clock = Arc::new(Executors { began: executor.now(), executor });
        let limits = Limits { most: self.options.most, idle: self.options.idle };
        let opens = Boxed((self.opener)(&environment, &self.options));
        let tells = self.tells.clone();
        let tell = move || drop(tells.unbounded_send(()));
        let ways = Ways::new(net.clone(), clock, opens, limits, tell);
        let _keeps = cx.background_executor().spawn(ways.keep());
        Reach { environment, files: None, net, ways, _keeps }
    }

    /// A page came on screen, or went from it.
    pub fn show(&mut self, page: EntityId, is_shown: bool, cx: &mut Context<Self>) {
        let changed = if is_shown { self.shown.insert(page) } else { self.shown.remove(&page) };
        if !changed {
            return;
        }
        if self.shown.is_empty() {
            self.reading = None;
            return;
        }
        self.forwards_are_looked_at();
        if self.reading.is_none() {
            self.read(cx);
        }
    }

    /// Whether a page is on screen, in any window.
    pub(crate) fn is_looked_at(&self) -> bool {
        !self.shown.is_empty()
    }

    /// Reads the files now, and every few seconds for as long as a page is on screen.
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.shown.is_empty() || !self.options.is_on {
            self.reading = None;
            return;
        }
        self.reading = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(begun) = this.update(cx, |this, cx| this.look(cx)) else { return };
                let read = begun.await;
                let Ok(again) = this.update(cx, |this, cx| this.take(read, cx)) else { return };
                cx.background_executor().timer(again.unwrap_or(LOOKS).min(LOOKS)).await;
            }
        }));
    }

    /// Reads the files once, for who asks without a page. `None`: the feature is off.
    pub(crate) fn look_once(&mut self, cx: &mut Context<Self>) -> Option<Task<()>> {
        let begun = self.options.is_on.then(|| self.look(cx))?;
        Some(cx.spawn(async move |this, cx| {
            let read = begun.await;
            let _ = this.update(cx, |this, cx| this.take(read, cx));
        }))
    }

    /// Reads them once more, before something is done by what they say. One that is being
    /// written says what it said before: whether all of them were done with that in time.
    pub fn read_now(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        if self.reach.is_none() {
            return Task::ready(true);
        }
        self.read_through(cx)
    }

    /// The same, also where they were never read.
    pub fn read_through(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        // One that is under way may have read them before they were changed.
        self.reading = None;
        cx.spawn(async move |this, cx| {
            let began = Instant::now();
            let is_read = loop {
                let Ok(begun) = this.update(cx, |this, cx| this.look(cx)) else { return false };
                let read = begun.await;
                let Ok(again) = this.update(cx, |this, cx| this.take(read, cx)) else {
                    return false;
                };
                match again {
                    None => break true,
                    Some(_) if began.elapsed() > WRITTEN => break false,
                    Some(again) => cx.background_executor().timer(again).await,
                }
            };
            let _ = this.update(cx, |this, cx| {
                if this.reading.is_none() {
                    this.read(cx);
                }
            });
            is_read
        })
    }

    fn look(&mut self, cx: &mut Context<Self>) -> Task<Read> {
        let (platform, options) = (self.platform.clone(), self.options.clone());
        let known = self.reach.as_mut().map(|it| (it.environment.clone(), it.files.take()));
        let is_first = known.is_none();
        cx.background_executor().spawn(async move {
            let (environment, files) = known.unwrap_or_else(|| (platform.environment(), None));
            let mut files = files
                .unwrap_or_else(|| Kubeconfigs::of(&platform, &environment, &options.kubeconfigs));
            let reading = files.read(&options.contexts, SystemTime::now());
            let remembered = is_first.then(|| Before {
                page: Remembered::read(&platform),
                bindings: remembered::bindings(&platform),
                forwards: remembered::forwards(&platform),
                sets: remembered::forward_sets(&platform),
                filters: remembered::list(&platform, remembered::FILTERS),
                ignored: remembered::list(&platform, remembered::IGNORED),
            });
            let net = is_first.then(|| Net::new().map_err(|error| error.to_string()));
            Read { by: options, environment, files, reading, remembered, net }
        })
    }

    /// When they are to be read again, if one of them was being written.
    fn take(&mut self, read: Read, cx: &mut Context<Self>) -> Option<Duration> {
        let Read { by, environment, files, reading, remembered, net } = read;
        if by != self.options {
            // Which files there are, and which context is production, is said otherwise now.
            return self.options.is_on.then_some(Duration::ZERO);
        }
        match net {
            Some(Ok(net)) if self.reach.is_none() => {
                self.reach = Some(self.reach(environment, net, cx));
                self.generation += 1;
                self.failed = None;
                cx.notify();
            }
            Some(Err(why)) => {
                self.failed = Some(why);
                cx.notify();
            }
            _ => {}
        }
        if let Some(reach) = &mut self.reach {
            reach.files.get_or_insert(files);
        }
        // Left alone while they were read elsewhere.
        if let Some(before) = remembered.filter(|_| !self.is_read) {
            let Before { page, bindings, forwards, sets, filters, ignored } = before;
            self.filters.comes_back(filters, THE_FILTERS);
            self.ignored.comes_back(ignored, THE_IGNORED);
            self.forward_sets_come_back(sets);
            self.remembered = page;
            self.forwards_come_back(forwards);
            self.is_unreadable = bindings.is_err();
            match bindings {
                Ok(bindings) => (self.bindings, self.unkept) = (bindings, None),
                Err(why) => {
                    self.unkept = Some(format!(
                        "The checkouts' bindings couldn't be read: {why}. Their file is laid \
                         aside once you bind one anew."
                    ));
                }
            }
        }
        let Reading { contexts, unread, again } = reading;
        if !self.is_read || (&self.contexts, &self.unread) != (&contexts, &unread) {
            (self.contexts, self.unread, self.is_read) = (contexts, unread, true);
            self.forwards_follow_contexts();
            // Before anybody asks for one of them.
            if let Some(ways) = self.ways() {
                ways.tell(&self.contexts);
            }
            cx.notify();
        }
        again
    }

    /// What `context` uses: the same for all who look at it. `client`: by which it is asked,
    /// if nobody has yet.
    pub fn numbers(
        &mut self,
        context: &overterm_kube::Context,
        client: &Client,
        cx: &mut Context<Self>,
    ) -> Entity<Numbers> {
        self.numbers.retain(|it| it.2.upgrade().is_some());
        let generation = self.generation;
        let is_its = |it: &&(overterm_kube::Context, u64, WeakEntity<Numbers>)| {
            it.1 == generation && it.0.name == context.name && it.0.is_same_way(context)
        };
        if let Some(numbers) = self.numbers.iter().find(is_its).and_then(|it| it.2.upgrade()) {
            return numbers;
        }
        let numbers = Numbers::new(client, cx);
        self.numbers.push((context.clone(), generation, numbers.downgrade()));
        numbers
    }

    /// A person asks for what failed to be tried again.
    pub fn retry(&mut self, context: &str, on: Occasion) {
        if let Some(ways) = self.ways() {
            ways.retry(Some(context), on);
        }
    }

    /// Changes what is remembered; it is written beside the interface when it says that
    /// something is another.
    pub fn remember(
        &mut self,
        change: impl FnOnce(&mut Remembered) -> bool,
        cx: &mut Context<Self>,
    ) {
        if !change(&mut self.remembered) {
            return;
        }
        let (kept, platform) = (self.remembered.clone(), self.platform.clone());
        let before = self.writing.take();
        self.writing = Some(cx.background_executor().spawn(async move {
            // One after the other: the last is what is there in the end.
            if let Some(before) = before {
                before.await;
            }
            if let Err(error) = kept.write(&platform) {
                eprintln!("overterm: the Kubernetes page isn't remembered: {error}");
            }
        }));
    }

    pub fn bind(&mut self, binding: Binding, cx: &mut Context<Self>) {
        if self.bindings.bind(binding) {
            self.keep_bindings(cx);
        }
    }

    /// As if the file said it, whenever that is read.
    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub fn bindings_are(&mut self, binding: Binding, cx: &mut Context<Self>) {
        let mut all = Bindings::default();
        all.bind(binding);
        remembered::keep_bindings(&self.platform, &all, false).unwrap();
        self.bindings = all;
        cx.notify();
    }

    pub fn unbind(&mut self, checkout: &str, cx: &mut Context<Self>) {
        if self.bindings.unbind(checkout) {
            self.keep_bindings(cx);
        }
    }

    fn keep_bindings(&mut self, cx: &mut Context<Self>) {
        let kept = self.bindings.clone();
        let sets_aside = std::mem::take(&mut self.is_unreadable);
        self.unkept = None;
        let failed = move |this: &mut Self, why| {
            this.unkept = Some(format!("The bindings couldn't be kept: {why}"));
            this.is_unreadable = sets_aside;
        };
        self.writes(move |it| remembered::keep_bindings(it, &kept, sets_aside), failed, cx);
        cx.notify();
    }

    /// Writes one of the page's files beside the interface. `failed` is told why not.
    pub(crate) fn writes(
        &mut self,
        write: impl FnOnce(&Platform) -> std::io::Result<()> + Send + 'static,
        failed: impl FnOnce(&mut Self, std::io::Error) + 'static,
        cx: &mut Context<Self>,
    ) {
        let (platform, before) = (self.platform.clone(), self.writing.take());
        let (tells, told) = oneshot::channel();
        self.writing = Some(cx.background_executor().spawn(async move {
            // One after the other: the last is what is there in the end.
            if let Some(before) = before {
                before.await;
            }
            let _ = tells.send(write(&platform));
        }));
        cx.spawn(async move |this, cx| {
            let Ok(Err(why)) = told.await else { return };
            let _ = this.update(cx, |this, cx| {
                failed(this, why);
                cx.notify();
            });
        })
        .detach();
    }
}

/// What the page's own files said, read once.
struct Before {
    page: Remembered,
    bindings: Result<Bindings, String>,
    forwards: Result<Vec<forwards::Kept>, String>,
    sets: Result<forward_sets::Sets, String>,
    filters: Result<Vec<Saved>, String>,
    ignored: Result<Vec<Ignored>, String>,
}

/// What a look at the files came to.
struct Read {
    /// The settings they were read by.
    by: Options,
    environment: Environment,
    files: Kubeconfigs,
    reading: Reading,
    remembered: Option<Before>,
    /// Made once.
    net: Option<Result<Net, String>>,
}
