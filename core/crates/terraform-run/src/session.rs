//! What Overterm has run since it was started, for whoever asks later: a pane that shows it,
//! an agent that has asked for it. In memory alone, for a plan holds every secret.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::executor::block_on;
use overterm_platform::process::Environment;
use overterm_terraform::backend::{Backend, Identity};
use overterm_terraform::carried::{Agreed, Carried};
use overterm_terraform::closing::Ours;
use overterm_terraform::diagnostic::Diagnostic;
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform::hidden::Hidden;
use overterm_terraform::marked::Mark;
use overterm_terraform::plan::Plan;
use overterm_terraform::said::{SHORT, cut, escaped};
use overterm_terraform::state::{Listed, State};
use overterm_terraform::stream::Message;
use overterm_terraform::testing::Reach;

use crate::apply::{ApplyRun, Old, OnFound};
use crate::ask::{Ask, Patience, Scope};
use crate::basis::{Basis, Ground};
use crate::elsewhere::{Write, Written};
use crate::ending::{Holds, Stopper};
use crate::environment::Purpose;
use crate::heard::Told;
use crate::log::{self, By, Log, Logged, Opened, What};
use crate::long::{Ended, Going, Init, Outcome, Waiting};
use crate::plan_file::{PlanFile, SealedPlan};
use crate::report::Report;
use crate::run::{Error, Refused, Terraform};
use crate::test::Test;
use crate::turns::{Shared, Turns, Who};

/// So many ended plans are kept of a root and workspace: the last, and what it is compared
/// with. And so many in all.
const PLANS_OF_ONE: usize = 2;
const PLANS: usize = 40;

/// Which root something is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    /// The checkout's top, as the disk has it ([`Checkout::top`]).
    pub checkout: PathBuf,
    /// The root, from there; `""` is the top.
    pub root: String,
    pub workspace: String,
}

/// One for the app. Clones are the same one, and know for whom they run what they are
/// asked for.
#[derive(Clone, Default)]
pub struct Session(Arc<Kept>, By);

#[derive(Default)]
struct Kept {
    all: Mutex<All>,
    turns: Turns,
    log: Log,
    /// The providers of a repository that the person has said yes to.
    agreed: Agreed,
    /// Held while applies are looked for.
    finding: Mutex<()>,
}

#[derive(Default)]
pub(crate) struct All {
    began: usize,
    /// How often a state was written that anybody told of.
    clock: usize,
    writes: Vec<Write>,
    pub(crate) applies: Vec<ApplyRun>,
    /// The names of all that this follows, or is about to start.
    pub(crate) followed: HashSet<String>,
    pub(crate) on_found: Option<OnFound>,
    plans: VecDeque<PlanRun>,
    /// The last of each root.
    inits: Vec<InitRun>,
    tests: Vec<TestRun>,
    /// Who hears of each test that is over.
    hear_tests: Vec<UnboundedSender<TestRun>>,
    states: Vec<(Place, Instant, Arc<Contents>)>,
}

/// What a person has read of a state.
#[derive(Clone, Debug)]
pub struct Contents {
    pub listed: Listed,
    /// `None` where only the addresses were read.
    pub state: Option<State>,
}

/// The last look at what a run would start, once it is its turn: the line can be long, and
/// what a person has agreed to before it may be another by then. It waits for what it asks.
/// It says what the repository brings of it, for a plan's apply to be held against, or why
/// the run doesn't start: what a person is to read then, with what to do.
pub type LastLook = Box<dyn FnOnce() -> Result<Option<Carried>, String> + Send>;

/// Why a [`LastLook`] lets nothing start: `again` is what to do.
pub fn brings_another(again: &str) -> String {
    format!(
        "what it would start from the repository isn't what was agreed to: nothing was run, {again}"
    )
}

impl Session {
    pub(crate) fn all(&self) -> MutexGuard<'_, All> {
        self.0.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One yes for whoever starts them: the person's own plan, and an agent's tools.
    pub fn agreed(&self) -> &Agreed {
        &self.0.agreed
    }

    /// The same, for the tools of agents.
    #[must_use]
    pub fn for_agents(&self) -> Self {
        Self(self.0.clone(), By::Agent)
    }

    pub(crate) fn log(&self) -> &Log {
        &self.0.log
    }

    /// All that was run, by whomever, the last first.
    pub fn logged(&self) -> Vec<Logged> {
        self.0.log.all()
    }

    /// What `line` is of, as long as it is kept: of a root the last few plans, the last init
    /// and test, and an apply until its end was seen.
    pub fn opened(&self, line: &Logged) -> Option<Opened> {
        let (all, number) = (self.all(), line.number());
        let plan = all.plans.iter().find(|it| it.0.logged == number).cloned().map(Opened::Plan);
        let init = || all.inits.iter().find(|it| it.0.logged == number).cloned().map(Opened::Init);
        let test = || all.tests.iter().find(|it| it.0.logged == number).cloned().map(Opened::Test);
        let apply =
            || all.applies.iter().find(|it| it.logged() == number).cloned().map(Opened::Apply);
        plan.or_else(init).or_else(test).or_else(apply)
    }

    pub(crate) fn turns(&self) -> &Turns {
        &self.0.turns
    }

    pub(crate) fn finding(&self) -> &Mutex<()> {
        &self.0.finding
    }

    /// Plans `root`, which is what `terraform`'s folder says now, on a thread of its own, and
    /// keeps what comes of it. It answers as soon as the plan is on its way or in line.
    /// `mark` is what the person has said of the root now.
    pub async fn plan(
        &self,
        terraform: &Terraform,
        root: &Root,
        place: Place,
        mark: Mark,
        ask: &Ask,
        look: LastLook,
    ) -> Result<PlanRun, Refused> {
        // One whose app has just gone is at the state all the same.
        let _ = self.find_again(terraform.runs());
        let file = terraform.runs().plan_file().map_err(Refused::Scratch)?;
        let waiting = terraform.plan(root, ask, file).await?;
        let workspace = root.workspace.name().ok_or(Refused::OddWorkspace)?.to_owned();
        let before = Before {
            mark,
            state: terraform.state_of(root, &workspace),
            environment: terraform.environment(
                Purpose::Reaching,
                Some(&workspace),
                terraform.folder(),
            ),
            program: terraform.program().to_owned(),
            folder: terraform.folder().to_owned(),
            backend: root.backend(),
            workspace,
        };
        let run = {
            let mut all = self.all();
            all.began += 1;
            let now = PlanNow::Waiting(waiting.behind());
            let id = format!("tf-{}", all.began);
            let began = SystemTime::now();
            let what = What::Plan(ask.scope.clone());
            let logged = self.0.log.begin(what, place.clone(), self.1, began);
            let run = PlanRun(Arc::new(PlanInner {
                id,
                logged,
                place,
                scope: ask.scope.clone(),
                files: ask.files.clone(),
                patience: ask.patience,
                began,
                before,
                was_overtaken: AtomicBool::new(false),
                now: Watched::new(now),
                stopper: OnceLock::new(),
            }));
            all.plans.push_back(run.clone());
            all.make_room(&run);
            run
        };
        let (own, session, terraform) = (run.clone(), self.clone(), terraform.clone());
        let thread = thread::Builder::new().name("terraform plan".to_owned());
        let follow = move || block_on(own.follow(&session, &terraform, waiting, look));
        if let Err(error) = thread.spawn(follow) {
            let failed = PlanNow::Failed(Arc::new(Failure {
                why: format!("no thread for it: {error}"),
                told: Told::default(),
                left_behind: None,
            }));
            run.ends(self, failed);
        }
        Ok(run)
    }

    /// The plans of the root at `place`, in whichever workspace, the last first.
    pub fn plans(&self, place: &Place) -> Vec<PlanRun> {
        let is_its = |run: &&PlanRun| {
            let its = run.place();
            its.checkout == place.checkout && its.root == place.root
        };
        self.all().plans.iter().rev().filter(is_its).cloned().collect()
    }

    /// Of every checkout, the last first.
    pub fn all_plans(&self) -> Vec<PlanRun> {
        self.all().plans.iter().rev().cloned().collect()
    }

    pub fn plan_called(&self, id: &str) -> Option<PlanRun> {
        self.all().plans.iter().find(|run| run.id() == id).cloned()
    }

    /// Runs an init of `root` as [`Terraform::init`] does, and keeps how it ended until the
    /// next one of the same root. It answers as soon as that is on its way or in line.
    pub async fn init(
        &self,
        terraform: &Terraform,
        root: &Root,
        place: Place,
        settings: &[String],
        look: LastLook,
    ) -> Result<InitRun, Refused> {
        self.follow_init(terraform.init(root, settings).await?, place, true, look)
    }

    /// The same of [`Terraform::prepare`].
    pub async fn prepare(
        &self,
        terraform: &Terraform,
        root: &Root,
        place: Place,
        look: LastLook,
    ) -> Result<InitRun, Refused> {
        self.follow_init(terraform.prepare(root).await?, place, false, look)
    }

    fn follow_init(
        &self,
        waiting: Waiting<Init>,
        place: Place,
        has_backend: bool,
        look: LastLook,
    ) -> Result<InitRun, Refused> {
        let began = SystemTime::now();
        let (what, by) = match has_backend {
            true => (What::Init, self.1),
            false => (What::Prepare, By::Overterm),
        };
        let run = InitRun(Arc::new(InitInner {
            logged: self.0.log.begin(what, place.clone(), by, began),
            place,
            has_backend,
            began,
            stopper: OnceLock::new(),
            now: Watched::new(InitNow { behind: waiting.behind(), ..InitNow::default() }),
        }));
        {
            let mut all = self.all();
            all.inits.retain(|one| !one.is_over() || !one.place().is_the_root_of(run.place()));
            all.inits.push(run.clone());
        }
        let (own, log) = (run.clone(), self.0.log.clone());
        let thread = thread::Builder::new().name("terraform init".to_owned());
        if let Err(error) = thread.spawn(move || block_on(own.follow(&log, waiting, look))) {
            let how = How::Failed(format!("no thread for it: {error}"));
            run.ends(&self.0.log, RunEnd { how, left_behind: None });
        }
        Ok(run)
    }

    /// The last init of the root at `place`.
    pub fn last_init(&self, place: &Place) -> Option<InitRun> {
        self.all().inits.iter().rev().find(|run| run.place().is_the_root_of(place)).cloned()
    }

    /// Runs the tests of `root` as [`Terraform::test`] does, and keeps how they ended until
    /// the next ones of the same root.
    pub async fn test(
        &self,
        terraform: &Terraform,
        root: &Root,
        checkout: &Checkout,
        place: Place,
        only: Option<&str>,
        agreed: &BTreeSet<Reach>,
    ) -> Result<TestRun, Refused> {
        let going = terraform.test(root, checkout, only, agreed).await?;
        let stopper = going.stopper();
        let (began, only) = (SystemTime::now(), only.map(str::to_owned));
        let run = TestRun(Arc::new(TestInner {
            logged: self.0.log.begin(What::Test(only.clone()), place.clone(), self.1, began),
            place,
            only,
            began,
            stopper,
            now: Watched::new(TestNow { report: Report::default(), end: None }),
        }));
        {
            let mut all = self.all();
            all.tests.retain(|one| !one.is_of(run.place()));
            all.tests.push(run.clone());
        }
        let (own, session) = (run.clone(), self.clone());
        let thread = thread::Builder::new().name("terraform test".to_owned());
        let follow = move || {
            block_on(own.follow(&session.0.log, going));
            session.tell_of(&own);
        };
        if let Err(error) = thread.spawn(follow) {
            let how = How::Failed(format!("no thread for it: {error}"));
            run.ends(&self.0.log, RunEnd { how, left_behind: None });
            self.tell_of(&run);
        }
        Ok(run)
    }

    /// Every test that is over from now on, whoever began it: an agent, another window.
    pub fn ended_tests(&self) -> UnboundedReceiver<TestRun> {
        let (tells, hears) = unbounded();
        self.all().hear_tests.push(tells);
        hears
    }

    fn tell_of(&self, run: &TestRun) {
        self.all().hear_tests.retain(|it| it.unbounded_send(run.clone()).is_ok());
    }

    /// The last test of the root at `place`.
    pub fn last_test(&self, place: &Place) -> Option<TestRun> {
        self.all().tests.iter().find(|run| run.is_of(place)).cloned()
    }

    /// Taken before a state is read, for [`was_written`](Self::was_written).
    pub fn clock(&self) -> usize {
        self.all().clock
    }

    /// Whether the state at `place` was written since that.
    pub fn was_written(&self, place: &Place, since: usize) -> bool {
        self.all().writes.iter().any(|it| it.at > since && it.what.is_of(place, None))
    }

    /// What a person has just read of the state at `place`, begun at `since` of the
    /// [`clock`](Self::clock). An agent may be answered from it, unless it was written
    /// meanwhile.
    pub fn keep_state(&self, place: Place, contents: Contents, since: usize) {
        let was_written = self.was_written(&place, since);
        let mut all = self.all();
        if was_written {
            return;
        }
        all.states.retain(|(one, ..)| *one != place);
        all.states.push((place, Instant::now(), Arc::new(contents)));
    }

    /// That, where it isn't older than `most`, and how old it is.
    pub fn state(&self, place: &Place, most: Duration) -> Option<(Arc<Contents>, Duration)> {
        let mut all = self.all();
        all.states.retain(|(one, read, _)| one != place || read.elapsed() <= most);
        let (_, read, contents) = all.states.iter().find(|(one, ..)| one == place)?;
        Some((contents.clone(), read.elapsed()))
    }

    /// Something has written the state at `place`: an apply of ours does say so itself, one in
    /// a terminal is told of here. `identity` says which state it is, where that is known.
    /// Every plan of it that was begun before is old from now on, and what was read of it is
    /// forgotten.
    pub fn state_was_written(&self, place: &Place, identity: Option<&Identity>) {
        self.wrote(place, identity.cloned().map(Shared::State));
    }

    /// The same of a state that nobody can name, in the checkout at `top`: every plan there is
    /// old, whichever root it is of.
    pub fn checkout_was_written(&self, top: &Path) {
        self.has(Written::Some(top.to_owned()));
    }

    pub(crate) fn wrote(&self, place: &Place, state: Option<Shared>) {
        self.has(Written::One(place.clone(), state));
    }

    fn has(&self, what: Written) {
        let mut all = self.all();
        all.states.retain(|(one, ..)| !what.is_of(one, None));
        all.clock += 1;
        let write = Write { what, at: all.clock };
        // Whoever still waits is told before its turn comes.
        let waits = |plan: &&PlanRun| matches!(*plan.0.now.lock(), PlanNow::Waiting(_));
        let is_of = |plan: &&PlanRun| write.what.is_of(plan.place(), Some(&plan.0.before.state));
        for plan in all.plans.iter().filter(is_of).filter(waits) {
            plan.0.was_overtaken.store(true, Ordering::Release);
        }
        all.writes.retain(|one| one.what != write.what);
        all.writes.push(write);
    }

    /// Whether its state was written since it was begun.
    pub(crate) fn is_behind(&self, plan: &PlanRun, shown: &Shown) -> bool {
        let is_of = |write: &Write| write.what.is_of(plan.place(), Some(&plan.0.before.state));
        self.all().writes.iter().any(|write| write.at > shown.made.at && is_of(write))
    }

    /// What something is asked for by.
    pub(crate) fn new_id(&self, kind: &str) -> String {
        let mut all = self.all();
        all.began += 1;
        format!("{kind}-{}", all.began)
    }

    /// Whether a plan that was made is of something else than is there now: other files, or
    /// a state that was written since. How long ago it was made is for the caller to weigh.
    pub fn old(&self, plan: &PlanRun) -> Option<Old> {
        let PlanNow::Planned(shown) = plan.now() else { return None };
        if self.is_behind(plan, &shown) {
            return Some(Old::State);
        }
        let Made { basis, ground, .. } = &shown.made;
        let is_same = basis.as_ref().is_some_and(|it| it.differs(&ground.now()).is_none());
        (!is_same).then_some(Old::Files)
    }

    /// The applies that Overterm has started or found, until each one's end was
    /// [seen](ApplyRun::seen).
    pub fn applies(&self) -> Vec<ApplyRun> {
        self.all().applies.clone()
    }

    /// The applies, and the tests that make real things, that run now: for
    /// [`question`](overterm_terraform::closing::question).
    pub fn going(&self) -> (Vec<Ours>, Vec<Ours>) {
        let all = self.all();
        let applies = all.applies.iter().filter(|run| !run.is_over()).map(ApplyRun::ours);
        let tests = all.tests.iter().filter(|run| run.makes_something()).map(TestRun::ours);
        (applies.collect(), tests.collect())
    }

    /// The roots of the plans that are on their way.
    pub fn planning(&self) -> Vec<String> {
        let all = self.all();
        let going = all.plans.iter().filter(|run| !run.is_over());
        going.map(|run| run.place().name().to_owned()).collect()
    }

    /// And of the inits.
    pub fn setting_up(&self) -> Vec<String> {
        let all = self.all();
        let going = all.inits.iter().filter(|run| !run.is_over());
        going.map(|run| run.place().name().to_owned()).collect()
    }

    /// The tests that make real things and run now.
    pub fn real_tests(&self) -> Vec<TestRun> {
        self.all().tests.iter().filter(|run| run.makes_something()).cloned().collect()
    }
}

impl Place {
    /// As a person calls the root: its path, or its checkout's folder where it is the top.
    pub fn name(&self) -> &str {
        match &*self.root {
            "" => self.checkout.file_name().and_then(|name| name.to_str()).unwrap_or("?"),
            root => root,
        }
    }

    /// In whichever workspace.
    fn is_the_root_of(&self, other: &Self) -> bool {
        self.checkout == other.checkout && self.root == other.root
    }
}

impl All {
    /// Drops what is too old once `newest` is there. One that isn't over stays.
    fn make_room(&mut self, newest: &PlanRun) {
        let mut of_one = 0;
        let mut left = PLANS;
        let mut keep: Vec<bool> = Vec::new();
        for run in self.plans.iter().rev() {
            let is_its = run.place() == newest.place();
            of_one += usize::from(is_its && run.is_over());
            let has_room = left > 0 && !(is_its && run.is_over() && of_one > PLANS_OF_ONE);
            left = left.saturating_sub(1);
            keep.push(has_room || !run.is_over());
        }
        let mut keep = keep.into_iter().rev();
        self.plans.retain(|_| keep.next().unwrap_or(true));
    }
}

/// Something that somebody waits for.
pub(crate) struct Watched<T> {
    now: Mutex<T>,
    changed: Condvar,
}

impl<T: Clone> Watched<T> {
    pub(crate) fn new(now: T) -> Self {
        Self { now: Mutex::new(now), changed: Condvar::new() }
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, T> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn change(&self, change: impl FnOnce(&mut T)) {
        change(&mut self.lock());
        self.changed.notify_all();
    }

    fn set(&self, now: T) {
        self.change(|one| *one = now);
    }

    /// What it is once `is_it`, or after `most`.
    pub(crate) fn wait(&self, most: Duration, is_it: impl Fn(&T) -> bool) -> T {
        let now = self.changed.wait_timeout_while(self.lock(), most, |now| !is_it(now));
        now.unwrap_or_else(PoisonError::into_inner).0.clone()
    }
}

/// A plan that was started, and what came of it.
#[derive(Clone)]
pub struct PlanRun(pub(crate) Arc<PlanInner>);

pub(crate) struct PlanInner {
    id: String,
    logged: usize,
    place: Place,
    scope: Scope,
    files: Vec<String>,
    patience: Patience,
    began: SystemTime,
    pub(crate) before: Before,
    was_overtaken: AtomicBool,
    now: Watched<PlanNow>,
    stopper: OnceLock<Stopper>,
}

/// What it was asked for with, which has to be the same when it is applied. The environment
/// holds credentials: in memory alone.
pub(crate) struct Before {
    pub(crate) mark: Mark,
    pub(crate) state: Shared,
    pub(crate) environment: Environment,
    pub(crate) program: PathBuf,
    pub(crate) folder: PathBuf,
    pub(crate) backend: Option<Backend>,
    pub(crate) workspace: String,
}

impl Before {
    /// The variables that aren't as they were, by their names.
    pub(crate) fn changed(&self, now: &Environment) -> Vec<String> {
        let both = self.environment.iter().chain(now.iter());
        let names: BTreeSet<OsString> = both.map(|(name, _)| name.to_owned()).collect();
        let changed = names.into_iter().filter(|it| self.environment.get(it) != now.get(it));
        changed.map(|name| name.to_string_lossy().into_owned()).collect()
    }
}

/// What it was made with.
pub(crate) struct Made {
    /// `None` where that changed while it was made.
    pub(crate) basis: Option<Basis>,
    ground: Ground,
    /// What its repository brought of all that it started.
    pub(crate) carried: Option<Carried>,
    pub(crate) has_overrides: bool,
    /// When it had its turn, by the clock and by the session's writes.
    pub(crate) began: SystemTime,
    at: usize,
}

#[derive(Clone, Debug)]
pub enum PlanNow {
    /// For another of Overterm's own runs.
    Waiting(Option<Who>),
    Running(Progress),
    Planned(Arc<Shown>),
    Failed(Arc<Failure>),
    Stopped,
    /// Without Overterm, which quits.
    LetGo,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub refreshed: usize,
    pub planned: usize,
    /// While it was in line somebody has written its state, so it is of another one than it
    /// was asked for.
    pub was_overtaken: bool,
}

/// A plan that can be read, and applied.
pub struct Shown {
    pub plan: Plan,
    pub hidden: Hidden,
    pub has_changes: bool,
    /// Taken by its apply: there is one for a plan.
    pub(crate) sealed: Mutex<Option<SealedPlan>>,
    pub(crate) made: Made,
}

#[derive(Clone, Debug)]
pub struct Failure {
    pub why: String,
    pub told: Told,
    pub left_behind: Option<String>,
}

impl PlanRun {
    /// What an agent asks for it by. It is said to nobody of another checkout.
    pub fn id(&self) -> &str {
        &self.0.id
    }

    pub fn place(&self) -> &Place {
        &self.0.place
    }

    pub fn scope(&self) -> &Scope {
        &self.0.scope
    }

    /// With values, that it was told to take beside the root's own.
    pub fn files(&self) -> &[String] {
        &self.0.files
    }

    /// For the state's lock.
    pub fn patience(&self) -> Patience {
        self.0.patience
    }

    pub fn began(&self) -> SystemTime {
        self.0.began
    }

    pub fn now(&self) -> PlanNow {
        self.0.now.lock().clone()
    }

    /// How it ended, or how far it is after `most`.
    pub fn wait(&self, most: Duration) -> PlanNow {
        self.0.now.wait(most, PlanNow::is_over)
    }

    pub fn is_over(&self) -> bool {
        self.0.now.lock().is_over()
    }

    /// `None` while it waits for its turn.
    pub fn stopper(&self) -> Option<&Stopper> {
        self.0.stopper.get()
    }

    async fn follow(
        &self,
        session: &Session,
        terraform: &Terraform,
        waiting: Waiting<crate::Plan<PlanFile>>,
        look: LastLook,
    ) {
        waiting.turn().await;
        let failed =
            |why, told, left_behind| PlanNow::Failed(Arc::new(Failure { why, told, left_behind }));
        let carried = match look() {
            Ok(carried) => carried,
            Err(why) => {
                drop(waiting);
                return self.ends(session, failed(why, Told::default(), None));
            }
        };
        let (began, at) = (SystemTime::now(), session.all().clock);
        let was_overtaken = self.0.was_overtaken.load(Ordering::Acquire);
        let going = waiting.await;
        let _ = self.0.stopper.set(going.stopper());
        let mut progress = Progress { was_overtaken, ..Progress::default() };
        self.0.now.set(PlanNow::Running(progress));
        while let Some(heard) = going.next().await {
            for message in &heard.messages {
                match message {
                    Message::Refresh { is_done: true, .. } => progress.refreshed += 1,
                    Message::PlannedChange { .. } => progress.planned += 1,
                    _ => {}
                }
            }
            self.0.now.set(PlanNow::Running(progress));
        }
        let now = match going.ended().await {
            Err(error) => failed(error.to_string(), Told::default(), None),
            Ok(ended) => match ended.outcome {
                Outcome::Done(planned) => match terraform.show(&planned.plan).await {
                    Ok((plan, hidden)) => PlanNow::Planned(Arc::new(Shown {
                        plan,
                        hidden,
                        has_changes: planned.has_changes,
                        sealed: Mutex::new(Some(planned.plan)),
                        made: Made {
                            basis: planned.basis,
                            ground: terraform.ground(),
                            carried,
                            has_overrides: ended.told.has_overrides,
                            began,
                            at,
                        },
                    })),
                    Err(error) => failed(error.to_string(), ended.told, ended.left_behind),
                },
                Outcome::Lost(error) => {
                    failed(format!("the plan can't be read: {error}"), ended.told, None)
                }
                Outcome::Failed(why) => failed(why, ended.told, ended.left_behind),
                Outcome::Stopped if ended.was_cut_off => {
                    failed("it was cut off".to_owned(), ended.told, ended.left_behind)
                }
                Outcome::Stopped => PlanNow::Stopped,
                Outcome::LetGo => PlanNow::LetGo,
            },
        };
        self.ends(session, now);
    }

    fn ends(&self, session: &Session, now: PlanNow) {
        let (went, words) = log::of_a_plan(&now);
        session.log().end(self.0.logged, went, &words);
        self.0.now.set(now);
    }
}

impl PlanNow {
    pub fn is_over(&self) -> bool {
        !matches!(self, Self::Waiting(_) | Self::Running(_))
    }
}

/// An init that was started, and how it went.
#[derive(Clone)]
pub struct InitRun(Arc<InitInner>);

struct InitInner {
    logged: usize,
    place: Place,
    has_backend: bool,
    began: SystemTime,
    stopper: OnceLock<Stopper>,
    now: Watched<InitNow>,
}

#[derive(Clone, Debug, Default)]
pub struct InitNow {
    /// For another of Overterm's own runs, while it waits.
    pub behind: Option<Who>,
    pub is_running: bool,
    /// The last lines that it said.
    pub log: VecDeque<String>,
    pub diagnostics: Vec<Diagnostic>,
    /// `None` until it is over.
    pub end: Option<RunEnd>,
}

impl InitRun {
    pub fn place(&self) -> &Place {
        &self.0.place
    }

    pub fn began(&self) -> SystemTime {
        self.0.began
    }

    /// Without it a plan still needs an init.
    pub fn has_backend(&self) -> bool {
        self.0.has_backend
    }

    pub fn now(&self) -> InitNow {
        self.0.now.lock().clone()
    }

    pub fn is_over(&self) -> bool {
        self.0.now.lock().end.is_some()
    }

    /// How it ended, or how far it is after `most`.
    pub fn wait(&self, most: Duration) -> InitNow {
        self.0.now.wait(most, |now| now.end.is_some())
    }

    /// `None` while it waits for its turn.
    pub fn stopper(&self) -> Option<&Stopper> {
        self.0.stopper.get()
    }

    async fn follow(&self, log: &Log, waiting: Waiting<Init>, look: LastLook) {
        waiting.turn().await;
        if let Err(why) = look() {
            drop(waiting);
            return self.ends(log, RunEnd { how: How::Failed(why), left_behind: None });
        }
        let going = waiting.await;
        let _ = self.0.stopper.set(going.stopper());
        self.0.now.change(|now| (now.behind, now.is_running) = (None, true));
        while let Some(heard) = going.next().await {
            self.0.now.change(|now| heard.messages.into_iter().for_each(|it| now.hear(it)));
        }
        self.ends(log, RunEnd::of(going.ended().await));
    }

    fn ends(&self, log: &Log, end: RunEnd) {
        let (went, words) = log::of_a_run(&end);
        log.end(self.0.logged, went, &words);
        self.0.now.change(|now| now.end = Some(end));
    }
}

impl InitNow {
    fn hear(&mut self, message: Message) {
        /// So many lines are kept, and so many of what was wrong.
        const LINES: usize = 200;
        const DIAGNOSTICS: usize = 50;
        match message {
            Message::Diagnostic(diagnostic) => {
                if self.diagnostics.len() < DIAGNOSTICS {
                    self.diagnostics.push(diagnostic);
                }
            }
            Message::Version { .. } => {}
            other => {
                let said = other.said();
                for line in said.lines().map(str::trim_end).filter(|line| !line.is_empty()) {
                    if self.log.len() == LINES {
                        self.log.pop_front();
                    }
                    self.log.push_back(escaped(&cut(line, SHORT)).into_owned());
                }
            }
        }
    }
}

/// The tests of a root that were started, and how they went.
#[derive(Clone)]
pub struct TestRun(Arc<TestInner>);

struct TestInner {
    logged: usize,
    place: Place,
    only: Option<String>,
    began: SystemTime,
    stopper: Stopper,
    now: Watched<TestNow>,
}

#[derive(Clone, Debug)]
pub struct TestNow {
    pub report: Report,
    /// `None` while they run.
    pub end: Option<RunEnd>,
}

/// Of an init, and of tests.
#[derive(Clone, Debug)]
pub struct RunEnd {
    pub how: How,
    pub left_behind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// All of it went well.
    Passed,
    /// With the first of what was wrong.
    Failed(String),
    Stopped,
    /// Without Overterm, which quits.
    LetGo,
}

impl TestRun {
    pub fn place(&self) -> &Place {
        &self.0.place
    }

    pub fn began(&self) -> SystemTime {
        self.0.began
    }

    fn makes_something(&self) -> bool {
        !self.is_over() && !self.is_mocked()
    }

    /// For [`question`](overterm_terraform::closing::question).
    pub fn ours(&self) -> Ours {
        Ours {
            root: self.place().name().to_owned(),
            age: self.0.began.elapsed().unwrap_or_default(),
            outlives_the_app: true,
        }
    }

    /// The one file that was asked for.
    pub fn only(&self) -> Option<&str> {
        self.0.only.as_deref()
    }

    /// Nothing real was made, and there was no credential.
    pub fn is_mocked(&self) -> bool {
        self.0.stopper.holds() == Holds::Nothing
    }

    pub fn stopper(&self) -> &Stopper {
        &self.0.stopper
    }

    pub fn now(&self) -> TestNow {
        self.0.now.lock().clone()
    }

    pub fn is_over(&self) -> bool {
        self.0.now.lock().end.is_some()
    }

    /// How they ended, or how far they are after `most`.
    pub fn wait(&self, most: Duration) -> TestNow {
        self.0.now.wait(most, |now| now.end.is_some())
    }

    fn is_of(&self, place: &Place) -> bool {
        self.0.place.is_the_root_of(place)
    }

    async fn follow(&self, log: &Log, going: Going<Test>) {
        while let Some(heard) = going.next().await {
            self.0.now.change(|now| heard.messages.iter().for_each(|it| now.report.hear(it)));
        }
        self.ends(log, RunEnd::of(going.ended().await));
    }

    fn ends(&self, log: &Log, end: RunEnd) {
        let (went, words) = log::of_a_run(&end);
        log.end(self.0.logged, went, &words);
        self.0.now.change(|now| now.end = Some(end));
    }
}

impl RunEnd {
    fn of(ended: Result<Ended<()>, Error>) -> Self {
        let ended = match ended {
            Err(error) => {
                return Self { how: How::Failed(error.to_string()), left_behind: None };
            }
            Ok(ended) => ended,
        };
        let how = match ended.outcome {
            Outcome::Done(()) => How::Passed,
            Outcome::Lost(error) => How::Failed(error.to_string()),
            Outcome::Failed(why) => How::Failed(why),
            Outcome::Stopped => How::Stopped,
            Outcome::LetGo => How::LetGo,
        };
        Self { how, left_behind: ended.left_behind }
    }
}

impl fmt::Debug for Session {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        let all = self.all();
        let (plans, tests, applies) = (all.plans.len(), all.tests.len(), all.applies.len());
        write!(out, "Session({plans} plans, {tests} tests, {applies} applies)")
    }
}

impl Shown {
    /// Whether its plan can still be applied, as far as only that goes.
    pub(crate) fn is_there(&self) -> bool {
        self.sealed.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }
}

impl fmt::Debug for Shown {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "Shown({})", self.plan.counts().bar())
    }
}

impl fmt::Debug for PlanRun {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "PlanRun({} of {:?})", self.id(), self.place().root)
    }
}

impl fmt::Debug for InitRun {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "InitRun({:?})", self.place().root)
    }
}

impl fmt::Debug for TestRun {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "TestRun({:?})", self.place().root)
    }
}
