//! What Overterm has run since it was started, for whoever asks later: a pane that shows it,
//! an agent that has asked for it. In memory alone, for a plan holds every secret.

use std::collections::{BTreeSet, VecDeque};
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use futures::executor::block_on;
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform::hidden::Hidden;
use overterm_terraform::plan::Plan;
use overterm_terraform::state::{Listed, State};
use overterm_terraform::stream::Message;
use overterm_terraform::testing::Reach;

use crate::ask::{Ask, Scope};
use crate::ending::{Holds, Stopper};
use crate::heard::Told;
use crate::long::{Going, Outcome, Waiting};
use crate::plan_file::{PlanFile, SealedPlan};
use crate::report::Report;
use crate::run::{Refused, Terraform};
use crate::test::Test;
use crate::turns::Who;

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

/// One for the app. Clones are the same one.
#[derive(Clone, Default)]
pub struct Session(Arc<Kept>);

#[derive(Default)]
struct Kept {
    all: Mutex<All>,
}

#[derive(Default)]
struct All {
    began: usize,
    plans: VecDeque<PlanRun>,
    /// The last of each root.
    tests: Vec<TestRun>,
    states: Vec<(Place, Instant, Arc<Contents>)>,
}

/// What a person has read of a state.
#[derive(Clone, Debug)]
pub struct Contents {
    pub listed: Listed,
    /// `None` where only the addresses were read.
    pub state: Option<State>,
}

impl Session {
    fn all(&self) -> MutexGuard<'_, All> {
        self.0.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Plans `root`, which is what `terraform`'s folder says now, on a thread of its own, and
    /// keeps what comes of it. It answers as soon as the plan is on its way or in line.
    pub async fn plan(
        &self,
        terraform: &Terraform,
        root: &Root,
        place: Place,
        ask: &Ask,
    ) -> Result<PlanRun, Refused> {
        let file = terraform.runs().plan_file().map_err(Refused::Scratch)?;
        let waiting = terraform.plan(root, ask, file).await?;
        let run = {
            let mut all = self.all();
            all.began += 1;
            let now = PlanNow::Waiting(waiting.behind());
            let id = format!("tf-{}", all.began);
            let run = PlanRun(Arc::new(PlanInner {
                id,
                place,
                scope: ask.scope.clone(),
                began: SystemTime::now(),
                now: Watched::new(now),
                stopper: OnceLock::new(),
            }));
            all.plans.push_back(run.clone());
            all.make_room(&run);
            run
        };
        let (own, terraform) = (run.clone(), terraform.clone());
        let thread = thread::Builder::new().name("terraform plan".to_owned());
        if let Err(error) = thread.spawn(move || block_on(own.follow(&terraform, waiting))) {
            run.0.now.set(PlanNow::Failed(Arc::new(Failure {
                why: format!("no thread for it: {error}"),
                told: Told::default(),
                left_behind: None,
            })));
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
        let run = TestRun(Arc::new(TestInner {
            place,
            only: only.map(str::to_owned),
            stopper,
            now: Watched::new(TestNow { report: Report::default(), end: None }),
        }));
        {
            let mut all = self.all();
            all.tests.retain(|one| !one.is_of(run.place()));
            all.tests.push(run.clone());
        }
        let own = run.clone();
        let thread = thread::Builder::new().name("terraform test".to_owned());
        if let Err(error) = thread.spawn(move || block_on(own.follow(going))) {
            let how = How::Failed(format!("no thread for it: {error}"));
            run.0.now.change(|now| now.end = Some(TestEnd { how, left_behind: None }));
        }
        Ok(run)
    }

    /// The last test of the root at `place`.
    pub fn last_test(&self, place: &Place) -> Option<TestRun> {
        self.all().tests.iter().find(|run| run.is_of(place)).cloned()
    }

    /// What a person has just read of the state at `place`. An agent may be answered from it.
    pub fn keep_state(&self, place: Place, contents: Contents) {
        let mut all = self.all();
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

    /// Something has written that state.
    pub fn forget_state(&self, place: &Place) {
        self.all().states.retain(|(one, ..)| one != place);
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
struct Watched<T> {
    now: Mutex<T>,
    changed: Condvar,
}

impl<T: Clone> Watched<T> {
    fn new(now: T) -> Self {
        Self { now: Mutex::new(now), changed: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, T> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut T)) {
        change(&mut self.lock());
        self.changed.notify_all();
    }

    fn set(&self, now: T) {
        self.change(|one| *one = now);
    }

    /// What it is once `is_it`, or after `most`.
    fn wait(&self, most: Duration, is_it: impl Fn(&T) -> bool) -> T {
        let now = self.changed.wait_timeout_while(self.lock(), most, |now| !is_it(now));
        now.unwrap_or_else(PoisonError::into_inner).0.clone()
    }
}

/// A plan that was started, and what came of it.
#[derive(Clone)]
pub struct PlanRun(Arc<PlanInner>);

struct PlanInner {
    id: String,
    place: Place,
    scope: Scope,
    began: SystemTime,
    now: Watched<PlanNow>,
    stopper: OnceLock<Stopper>,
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
}

/// A plan that can be read, and applied.
pub struct Shown {
    pub plan: Plan,
    pub hidden: Hidden,
    pub sealed: SealedPlan,
    pub has_changes: bool,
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

    async fn follow(&self, terraform: &Terraform, waiting: Waiting<crate::Plan<PlanFile>>) {
        let going = waiting.await;
        let _ = self.0.stopper.set(going.stopper());
        let mut progress = Progress::default();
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
        let failed =
            |why, told, left_behind| PlanNow::Failed(Arc::new(Failure { why, told, left_behind }));
        let now = match going.ended().await {
            Err(error) => failed(error.to_string(), Told::default(), None),
            Ok(ended) => match ended.outcome {
                Outcome::Done(planned) => match terraform.show(&planned.plan).await {
                    Ok((plan, hidden)) => PlanNow::Planned(Arc::new(Shown {
                        plan,
                        hidden,
                        sealed: planned.plan,
                        has_changes: planned.has_changes,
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
        self.0.now.set(now);
    }
}

impl PlanNow {
    pub fn is_over(&self) -> bool {
        !matches!(self, Self::Waiting(_) | Self::Running(_))
    }
}

/// The tests of a root that were started, and how they went.
#[derive(Clone)]
pub struct TestRun(Arc<TestInner>);

struct TestInner {
    place: Place,
    only: Option<String>,
    stopper: Stopper,
    now: Watched<TestNow>,
}

#[derive(Clone, Debug)]
pub struct TestNow {
    pub report: Report,
    /// `None` while they run.
    pub end: Option<TestEnd>,
}

#[derive(Clone, Debug)]
pub struct TestEnd {
    pub how: How,
    pub left_behind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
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
        self.0.place.checkout == place.checkout && self.0.place.root == place.root
    }

    async fn follow(&self, going: Going<Test>) {
        while let Some(heard) = going.next().await {
            self.0.now.change(|now| heard.messages.iter().for_each(|it| now.report.hear(it)));
        }
        let end = match going.ended().await {
            Err(error) => TestEnd { how: How::Failed(error.to_string()), left_behind: None },
            Ok(ended) => {
                let how = match ended.outcome {
                    Outcome::Done(()) => How::Passed,
                    Outcome::Lost(error) => How::Failed(error.to_string()),
                    Outcome::Failed(why) => How::Failed(why),
                    Outcome::Stopped => How::Stopped,
                    Outcome::LetGo => How::LetGo,
                };
                TestEnd { how, left_behind: ended.left_behind }
            }
        };
        self.0.now.change(|now| now.end = Some(end));
    }
}

impl fmt::Debug for Session {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        let all = self.all();
        write!(out, "Session({} plans, {} tests)", all.plans.len(), all.tests.len())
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

impl fmt::Debug for TestRun {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "TestRun({:?})", self.place().root)
    }
}
