//! What Overterm has run of terraform since it was started, a line each: what of which root,
//! who asked for it, and how it ended. In memory alone, and of a plan no more than its counts:
//! a line stays when what it is of has gone.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use overterm_terraform::said::{SHORT, cut, escaped};
use overterm_terraform::stream::Counts;

use crate::apply::{ApplyEnd, ApplyHow, ApplyRun};
use crate::ask::Scope;
use crate::session::{How, InitRun, Place, PlanNow, PlanRun, RunEnd, TestRun};

/// So many are kept, and those that go on besides.
const MOST: usize = 200;

/// Whose press or call began it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    #[default]
    Person,
    /// Asked for by one of the tools for agents, once a person had agreed.
    Agent,
    /// For a new worktree.
    Overterm,
    /// An Overterm that is gone began it, and this one has found it.
    Before,
    /// Somebody at a terminal of Overterm's: the person, a script of theirs, an agent.
    Terminal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Plan(Scope),
    Init,
    /// Without its backend.
    Prepare,
    /// Of one file, or all.
    Test(Option<String>),
    Apply,
    /// The lock with this ID was taken away.
    Unlock(String),
    /// A command that writes and that Overterm didn't start: `terraform apply`.
    Typed {
        said: String,
        /// Nobody can say which state of the checkout it was at: its root and workspace are
        /// empty.
        is_whole: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Went {
    Well,
    /// Asked to.
    Stopped,
    /// Or nobody knows, of one of the app's own.
    Badly,
    /// One in a terminal, which nobody has said the end of.
    NotSaid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logged {
    number: usize,
    pub what: What,
    pub place: Place,
    pub by: By,
    pub began: SystemTime,
    /// How it went, in a few words. `None` while it goes on or waits.
    pub end: Option<(Went, String)>,
}

impl Logged {
    /// Another for each line, for as long as the app runs.
    pub fn number(&self) -> usize {
        self.number
    }
}

/// Something that is still there to be looked at.
#[derive(Clone, Debug)]
pub enum Opened {
    Plan(PlanRun),
    Init(InitRun),
    Test(TestRun),
    Apply(ApplyRun),
}

/// One for a session. Clones are the same one.
#[derive(Clone, Debug, Default)]
pub(crate) struct Log(Arc<Mutex<Vec<Logged>>>);

impl Log {
    fn lines(&self) -> MutexGuard<'_, Vec<Logged>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The number by which its [`end`](Self::end) is told.
    pub fn begin(&self, what: What, place: Place, by: By, began: SystemTime) -> usize {
        let mut lines = self.lines();
        let number = lines.last().map_or(0, |it| it.number) + 1;
        lines.push(Logged { number, what, place, by, began, end: None });
        let mut much = lines.iter().filter(|it| it.end.is_some()).count().saturating_sub(MOST);
        lines.retain(|it| {
            let goes = much > 0 && it.end.is_some();
            much -= usize::from(goes);
            !goes
        });
        number
    }

    pub fn end(&self, number: usize, went: Went, words: &str) {
        let words =
            cut(&escaped(words.trim().lines().next().unwrap_or_default()), SHORT).into_owned();
        if let Some(it) = self.lines().iter_mut().find(|it| it.number == number) {
            it.end = Some((went, words));
        }
    }

    /// It never was.
    pub fn forget(&self, number: usize) {
        self.lines().retain(|it| it.number != number);
    }

    /// The last first.
    pub fn all(&self) -> Vec<Logged> {
        self.lines().iter().rev().cloned().collect()
    }
}

pub(crate) fn of_a_plan(now: &PlanNow) -> (Went, String) {
    match now {
        PlanNow::Planned(shown) if shown.plan.has_errored => {
            (Went::Badly, "ended with an error".to_owned())
        }
        PlanNow::Planned(shown) if shown.has_changes || shown.plan.counts().drift > 0 => {
            (Went::Well, shown.plan.counts().bar())
        }
        PlanNow::Planned(_) => (Went::Well, "nothing changes".to_owned()),
        PlanNow::Failed(failure) => (Went::Badly, failure.why.clone()),
        PlanNow::Stopped => (Went::Stopped, "stopped".to_owned()),
        PlanNow::LetGo | PlanNow::Waiting(_) | PlanNow::Running(_) => {
            (Went::Badly, "goes on without Overterm".to_owned())
        }
    }
}

pub(crate) fn of_a_run(end: &RunEnd) -> (Went, String) {
    match &end.how {
        How::Passed => (Went::Well, "done".to_owned()),
        How::Failed(why) => (Went::Badly, why.clone()),
        How::Stopped => (Went::Stopped, "stopped".to_owned()),
        How::LetGo => (Went::Badly, "goes on without Overterm".to_owned()),
    }
}

pub(crate) fn of_an_apply(end: &ApplyEnd) -> (Went, String) {
    let counts = |Counts { add, change, remove, .. }: &Counts| {
        format!("{add} added, {change} changed, {remove} destroyed")
    };
    let counts = end.counts.as_ref().map(counts);
    let went = match &end.how {
        _ if end.unsaved.is_some() => Went::Badly,
        ApplyHow::Applied | ApplyHow::StillLocked => Went::Well,
        ApplyHow::Stopped => Went::Stopped,
        ApplyHow::Failed(_) | ApplyHow::NeverBegan(_) | ApplyHow::NotKnown(_) => Went::Badly,
    };
    let unsaved = end.unsaved.as_ref().map(|_| "its state isn't saved".to_owned());
    let how = match end.how {
        ApplyHow::Applied => counts.unwrap_or_else(|| end.how.to_string()),
        _ => end.how.to_string(),
    };
    (went, [Some(how), unsaved].into_iter().flatten().collect::<Vec<_>>().join("; "))
}
