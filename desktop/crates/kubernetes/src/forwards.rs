//! The port forwards, for all windows of the app ([`overterm_kube::forward`]). One outlives
//! the page and the window it was started from, and ends with the app.
//!
//! - **While no page shows, nothing is read.** One that listens goes on, and one that ended
//!   waits for a page before it is looked up again. While one shows, the pod of each is looked
//!   at every few seconds, for `kubectl` says that it went only at the next connection.
//! - **It never goes where nobody sent it**: when its context leads elsewhere by its name, or
//!   is gone, it stops and can't be started again.
//! - **It is listed again after a restart, stopped** ([`Kept`]). Nothing is asked of a cluster
//!   for it until the person starts it, and then all that is asked for a new one.

use std::collections::HashSet;
use std::time::Duration;

use futures::channel::oneshot;
use gpui::{AsyncApp, BackgroundExecutor, Context as Cx, EntityId, Task, WeakEntity};
use overterm_kube::forward::{Backoff, Forwards, Line, Points, Target};
use overterm_kube::{Context, Ways};
use serde_json::{Map, Value};

use crate::clusters::Clusters;
use crate::remembered;

/// Between two looks at whether `kubectl` still runs.
const LOOKS: Duration = Duration::from_secs(1);
/// And at its pod.
const ASKS: u32 = 5;

/// What a person asked for.
#[derive(Clone, Debug)]
pub struct Wanted {
    pub context: Context,
    pub goes: Goes,
}

/// From where to where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goes {
    pub target: Target,
    pub remote: u16,
    pub local: u16,
    pub is_https: bool,
}

impl Goes {
    pub fn url(&self) -> String {
        let scheme = if self.is_https { "https" } else { "http" };
        format!("{scheme}://127.0.0.1:{}", self.local)
    }

    /// `127.0.0.1:8080 → svc/web:80`.
    pub fn said(&self) -> String {
        format!("127.0.0.1:{} → {}:{}", self.local, self.target, self.remote)
    }
}

/// One as its file has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// The context's name, and where that led ([`Context::way`]). Without the second nobody
    /// can tell whether it still leads there.
    pub context: String,
    pub way: Option<String>,
    pub goes: Goes,
    /// What the Swift app says of it besides.
    pub others: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// It was there before the app was started again.
    Kept,
    Checks,
    Finds,
    Starts(String),
    /// It listens, and leads to that pod.
    Goes(String),
    /// It is started again in a while, and why it isn't there.
    Waits(String),
    Stopped(String),
}

impl State {
    pub fn is_stopped(&self) -> bool {
        matches!(self, Self::Kept | Self::Stopped(_))
    }

    pub fn said(&self) -> String {
        match self {
            Self::Kept => "From your last session — Start Again forwards it again".into(),
            Self::Checks => "Checking…".into(),
            Self::Finds => "Finding a ready pod…".into(),
            Self::Starts(pod) => format!("Starting on {pod}…"),
            Self::Goes(pod) => format!("Forwarding to {pod}"),
            Self::Waits(why) => format!("Starting again — {why}"),
            Self::Stopped(why) => format!("Stopped — {why}"),
        }
    }
}

pub struct Forward {
    pub id: u64,
    pub kept: Kept,
    /// `None`: it isn't what it was, and this one can't be started again.
    pub context: Option<Context>,
    /// It wasn't started since the app was.
    came_back: bool,
    pub state: State,
    pub pid: Option<u32>,
    /// The one it led to last.
    pod: Option<String>,
    /// What its `kubectl` was told, while it listens.
    line: Option<Line>,
    /// It waits for a page to show.
    wakes: Option<oneshot::Sender<()>>,
    /// The terminal that was in front as it began.
    pub(crate) from: Option<EntityId>,
    /// Its `kubectl` ends with this.
    runs: Option<Task<()>>,
}

impl Forward {
    /// The pod's own port, while it listens: a Service's is often another.
    pub fn pod_port(&self) -> Option<u16> {
        self.line.as_ref().map(|it| it.to.port)
    }

    pub fn wanted(&self) -> Option<Wanted> {
        Some(Wanted { context: self.context.clone()?, goes: self.kept.goes.clone() })
    }
}

/// All of them, and what a person said yes to on production, for as long as the app runs.
#[derive(Default)]
pub struct All {
    all: Vec<Forward>,
    last: u64,
    agreed: Vec<(Context, Target)>,
    /// Why their file couldn't be read, or be written.
    pub unkept: Option<String>,
    /// It is laid aside before a new one takes its place.
    is_unreadable: bool,
}

impl Clusters {
    pub fn forwards(&self) -> &[Forward] {
        &self.forwarded.all
    }

    pub fn forward(&self, id: u64) -> Option<&Forward> {
        self.forwards().iter().find(|it| it.id == id)
    }

    fn forward_mut(&mut self, id: u64) -> Option<&mut Forward> {
        self.forwarded.all.iter_mut().find(|it| it.id == id)
    }

    /// The near ends that the others have.
    pub fn taken_ports(&self) -> HashSet<u16> {
        let going = self.forwards().iter().filter(|it| !it.state.is_stopped());
        going.map(|it| it.kept.goes.local).collect()
    }

    /// Whether a person said yes to this one on production since the app began.
    pub fn has_agreed(&self, context: &Context, target: &Target) -> bool {
        let is_it = |it: &(Context, Target)| {
            it.0.name == context.name && it.0.is_same_way(context) && it.1 == *target
        };
        self.forwarded.agreed.iter().any(is_it)
    }

    pub fn agrees(&mut self, context: &Context, target: &Target) {
        self.forwarded.agreed.push((context.clone(), target.clone()));
    }

    pub fn start_forward(&mut self, wanted: Wanted, cx: &mut Cx<Self>) -> u64 {
        self.start_forward_of(wanted, Map::new(), cx)
    }

    /// `others`: what is kept of it besides.
    pub(crate) fn start_forward_of(
        &mut self,
        wanted: Wanted,
        others: Map<String, Value>,
        cx: &mut Cx<Self>,
    ) -> u64 {
        let Wanted { context, goes } = wanted;
        let (name, way) = (context.name.clone(), Some(context.way()));
        let kept = Kept { context: name, way, goes, others };
        let id = self.lists_forward(kept, State::Checks);
        if let Some(it) = self.forward_mut(id) {
            (it.context, it.runs) = (Some(context), Some(runs(id, cx)));
        }
        self.keep_forwards(cx);
        cx.notify();
        id
    }

    fn lists_forward(&mut self, kept: Kept, state: State) -> u64 {
        self.forwarded.last += 1;
        let id = self.forwarded.last;
        self.forwarded.all.push(Forward {
            id,
            kept,
            context: None,
            came_back: state == State::Kept,
            state,
            pid: None,
            pod: None,
            line: None,
            wakes: None,
            from: None,
            runs: None,
        });
        id
    }

    /// What their file has, before the contexts are known. Nothing is started.
    pub(crate) fn forwards_come_back(&mut self, read: Result<Vec<Kept>, String>) {
        self.forwarded.is_unreadable = read.is_err();
        match read {
            Ok(all) => {
                self.forwarded.unkept = None;
                for kept in all {
                    self.lists_forward(kept, State::Kept);
                }
            }
            Err(why) => {
                self.forwarded.unkept = Some(format!(
                    "The forwards of your last session couldn't be read: {why}. Their file is \
                     laid aside once you start a new one."
                ));
            }
        }
    }

    /// Why the forwards' file couldn't be read, or be written.
    pub fn unkept_forwards(&self) -> Option<&str> {
        self.forwarded.unkept.as_deref()
    }

    fn keep_forwards(&mut self, cx: &mut Cx<Self>) {
        let all: Vec<Kept> = self.forwards().iter().map(|it| it.kept.clone()).collect();
        let sets_aside = std::mem::take(&mut self.forwarded.is_unreadable);
        self.forwarded.unkept = None;
        let failed = move |this: &mut Self, why| {
            this.forwarded.unkept = Some(format!("The forwards couldn't be kept: {why}"));
            this.forwarded.is_unreadable = sets_aside;
        };
        self.writes(move |it| remembered::keep_forwards(it, &all, sets_aside), failed, cx);
    }

    /// The near end of one that leads there now.
    pub fn goes_to(&self, context: &str, target: &Target, remote: u16) -> Option<u16> {
        let is_it = |it: &&Forward| {
            let goes = &it.kept.goes;
            it.kept.context == context
                && matches!(it.state, State::Goes(_))
                && (&goes.target, goes.remote) == (target, remote)
        };
        self.forwards().iter().find(is_it).map(|it| it.kept.goes.local)
    }

    pub(crate) fn began_from(&mut self, id: u64, terminal: EntityId) {
        if let Some(it) = self.forward_mut(id) {
            it.from = Some(terminal);
        }
    }

    /// One that stopped by itself.
    pub fn start_forward_again(&mut self, id: u64, cx: &mut Cx<Self>) {
        let Some(it) = self.forward_mut(id) else { return };
        if it.state.is_stopped() && it.context.is_some() {
            (it.state, it.came_back) = (State::Checks, false);
            it.runs = Some(runs(id, cx));
            cx.notify();
        }
    }

    /// Ends it, and it is listed no more: nor after a restart.
    pub fn stop_forward(&mut self, id: u64, cx: &mut Cx<Self>) {
        self.forwarded.all.retain(|it| it.id != id);
        self.keep_forwards(cx);
        cx.notify();
    }

    pub(crate) fn stop_those(&mut self, is_it: impl Fn(&Forward) -> bool, cx: &mut Cx<Self>) {
        let before = self.forwarded.all.len();
        self.forwarded.all.retain(|it| !is_it(it));
        if self.forwarded.all.len() != before {
            self.keep_forwards(cx);
            cx.notify();
        }
    }

    /// Those are `checkout`'s from now on.
    pub(crate) fn forwards_are_of(&mut self, ids: &[u64], checkout: &str, cx: &mut Cx<Self>) {
        for it in self.forwarded.all.iter_mut().filter(|it| ids.contains(&it.id)) {
            it.kept.others.insert("checkout".into(), checkout.into());
        }
        self.keep_forwards(cx);
    }

    /// The same by its process. Whether there was one.
    pub fn stop_forward_of(&mut self, pid: u32, cx: &mut Cx<Self>) -> bool {
        let id = self.forwards().iter().find(|it| it.pid == Some(pid)).map(|it| it.id);
        if let Some(id) = id {
            self.stop_forward(id, cx);
        }
        id.is_some()
    }

    /// All of them, which their file goes on having: nobody took one from the list.
    pub(crate) fn stop_forwards(&mut self) {
        self.forwarded.all.clear();
    }

    /// The contexts were read: those that lead elsewhere now stop. One that came back and
    /// wasn't started may have its context back, too: a file may have been away for a moment.
    pub(crate) fn forwards_follow_contexts(&mut self) {
        for it in &mut self.forwarded.all {
            let name = &it.kept.context;
            let is_same = |now: &&Context| match &it.context {
                _ if it.came_back => Some(now.way()) == it.kept.way,
                Some(then) => now.is_same_way(then),
                None => false,
            };
            let now = self.contexts.get(name);
            if let Some(now) = now.filter(is_same) {
                // Its class may be another.
                it.context = Some(now.clone());
                if it.came_back {
                    it.state = State::Kept;
                }
                continue;
            }
            let why = match now {
                Some(_) if it.kept.way.is_none() => {
                    format!("nobody kept which cluster {name} was. Remove it and start a new one")
                }
                Some(_) => format!("{name} is another cluster or user in the kubeconfig now"),
                None => format!("{name} is no longer in the kubeconfig"),
            };
            if it.came_back || it.context.is_some() {
                (it.context, it.runs, it.wakes, it.pid) = (None, None, None, None);
                it.state = State::Stopped(why);
            }
        }
    }

    pub(crate) fn forwards_are_looked_at(&mut self) {
        for it in &mut self.forwarded.all {
            if let Some(wakes) = it.wakes.take() {
                let _ = wakes.send(());
            }
        }
    }

    /// Somebody is about to go by it, with no page that shows: one that waits for a page goes
    /// on, and one whose pod went meanwhile, of which nobody told, is started anew.
    pub(crate) fn forward_is_wanted(&mut self, id: u64, cx: &mut Cx<Self>) -> Task<()> {
        let Some(ways) = self.ways().cloned() else { return Task::ready(()) };
        let Some(it) = self.forward_mut(id) else { return Task::ready(()) };
        if let Some(wakes) = it.wakes.take() {
            let _ = wakes.send(());
        }
        let (Some(context), Some(line)) = (&it.context, &it.line) else { return Task::ready(()) };
        let looks = ways.leads_nowhere(context, &it.kept.goes.target, line);
        let looks = cx.background_executor().spawn(looks);
        cx.spawn(async move |this, cx| {
            if looks.await.is_none() {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                let Some(it) = this.forward_mut(id) else { return };
                if matches!(it.state, State::Goes(_)) {
                    (it.state, it.pid, it.line) = (State::Checks, None, None);
                    it.runs = Some(runs(id, cx));
                    cx.notify();
                }
            });
        })
    }

    /// The pod it is to lead to while that one is ready.
    pub(crate) fn forward_prefers(&mut self, id: u64, pod: Option<String>) {
        if let Some(it) = self.forward_mut(id).filter(|_| pod.is_some()) {
            it.pod = pod;
        }
    }

    /// `None`: a page shows.
    fn waits_for_a_page(&mut self, id: u64) -> Option<oneshot::Receiver<()>> {
        if self.is_looked_at() {
            return None;
        }
        let (wakes, told) = oneshot::channel();
        self.forward_mut(id)?.wakes = Some(wakes);
        Some(told)
    }
}

fn runs(id: u64, cx: &mut Cx<Clusters>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        let run = Run { this, id, executor: cx.background_executor().clone() };
        if let Some(why) = run.goes(cx).await {
            run.is(State::Stopped(why), None, cx);
        }
    })
}

/// One of them, from its start until it is given up.
struct Run {
    this: WeakEntity<Clusters>,
    id: u64,
    executor: BackgroundExecutor,
}

impl Run {
    fn is(&self, state: State, pid: Option<u32>, cx: &mut AsyncApp) {
        let _ = self.this.update(cx, |this, cx| {
            let Some(it) = this.forward_mut(self.id) else { return };
            if let State::Starts(pod) | State::Goes(pod) = &state {
                it.pod = Some(pod.clone());
            }
            (it.state, it.pid, it.line) = (state, pid, None);
            cx.notify();
        });
    }

    /// As it is now: its context may have another class, and there may be new ways.
    fn wanted(&self, cx: &mut AsyncApp) -> Option<(Ways, Wanted, Option<String>)> {
        let of = |this: &Clusters| {
            let it = this.forward(self.id)?;
            Some((this.ways()?.clone(), it.wanted()?, it.pod.clone()))
        };
        self.this.read_with(cx, |this, _| of(this)).ok().flatten()
    }

    /// Why it is over. `None`: nobody is to be told.
    async fn goes(&self, cx: &mut AsyncApp) -> Option<String> {
        let (ways, wanted, _) = self.wanted(cx)?;
        let may = ways.may_forward(&wanted.context, &wanted.goes.target);
        if let Err(why) = self.executor.spawn(may).await {
            return Some(why);
        }
        let mut backoff = Backoff::default();
        loop {
            let (ways, wanted, before) = self.wanted(cx)?;
            self.is(State::Finds, None, cx);
            let (why, ran) = match self.once(&ways, &wanted, before.as_deref(), cx).await {
                Ok(ended) => ended,
                Err(why) => return Some(why),
            };
            let Some(wait) = backoff.next(ran) else {
                return Some(format!("{why} — given up after {} tries", Backoff::MOST));
            };
            self.is(State::Waits(why), None, cx);
            self.executor.timer(wait).await;
            // Nothing is read for one that nobody looks at.
            let waits = self.this.update(cx, |this, _| this.waits_for_a_page(self.id)).ok()?;
            if let Some(waits) = waits {
                waits.await.ok()?;
            }
        }
    }

    /// One `kubectl`: why it is over, and how long it ran. An error is for good.
    async fn once(
        &self,
        ways: &Ways,
        wanted: &Wanted,
        before: Option<&str>,
        cx: &mut AsyncApp,
    ) -> Result<(String, Duration), String> {
        let Wanted { context, goes: Goes { target, remote, local, .. } } = wanted;
        let points = ways.points(context, target, *remote, before);
        let to = match self.executor.spawn(points).await {
            Ok(Points::At(to)) => to,
            Ok(Points::Nowhere(why)) => return Ok((why, Duration::ZERO)),
            Ok(Points::Gone(why)) => return Err(why),
            Err(it) if it.is_for_good => return Err(it.why),
            Err(it) => return Ok((it.why, Duration::ZERO)),
        };
        let pod = to.pod.clone();
        self.is(State::Starts(pod.clone()), None, cx);
        let line = Line { namespace: target.namespace.clone(), to, local: *local };
        let started = self.executor.spawn(ways.forward(context, line.clone())).await;
        let forward = match started {
            Ok(forward) => forward,
            Err(it) if it.is_for_good => return Err(it.why),
            Err(it) => return Ok((it.why, Duration::ZERO)),
        };
        self.is(State::Goes(pod), Some(forward.pid()), cx);
        let _ = self.this.update(cx, |this, _| {
            if let Some(it) = this.forward_mut(self.id) {
                it.line = Some(line.clone());
            }
        });
        let began = self.executor.now();
        let why = self.ends(ways, wanted, &line, forward.as_ref(), cx).await;
        Ok((why, self.executor.now().saturating_duration_since(began)))
    }

    /// Waits until it ended, or is to go elsewhere, and says why.
    async fn ends(
        &self,
        ways: &Ways,
        wanted: &Wanted,
        line: &Line,
        forward: &dyn Forwards,
        cx: &mut AsyncApp,
    ) -> String {
        let mut unasked = 0;
        loop {
            self.executor.timer(LOOKS).await;
            if !forward.is_running() {
                return match forward.said() {
                    it if it.is_empty() => "kubectl port-forward ended".into(),
                    it => format!("kubectl ended: {it}"),
                };
            }
            unasked += 1;
            let is_shown = self.this.read_with(cx, |this, _| this.is_looked_at());
            if unasked < ASKS || !is_shown.unwrap_or(false) {
                continue;
            }
            unasked = 0;
            let looks = ways.leads_nowhere(&wanted.context, &wanted.goes.target, line);
            if let Some(why) = self.executor.spawn(looks).await {
                return why;
            }
        }
    }
}
