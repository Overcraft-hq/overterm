//! One reading of what a server is and what it serves, asked for as it goes.
//!
//! First the version: it is the least there is to ask, so it also finds out
//! whether there is a way to the server at all, before a dozen requests do.
//! Then `/api` and `/apis`, which are all of it where the server aggregates;
//! where it doesn't, a list for each version of each group, a few at a time.
//!
//! One of those that fails, for the group has a server of its own and that is
//! down, is noted and the rest goes on. It isn't asked again now, for the rest
//! waits for it; the next reading asks it.

use std::collections::VecDeque;
use std::time::Duration;

use crate::ask::Ask;
use crate::discovery::{Answer, Discovery, Kinds, MOST_VERSIONS, Version, resources};
use crate::kind::escaped;
use crate::status::Status;
use crate::table::Malformed;
use crate::wire::{Chance, Heard, Now, Request, Step};

const PLAIN: &str = "application/json";
/// Everything in one answer, or whatever the server has.
const AGGREGATED: &str = "application/json;g=apidiscovery.k8s.io;v=v2;as=APIGroupDiscoveryList, \
    application/json;g=apidiscovery.k8s.io;v=v2beta1;as=APIGroupDiscoveryList, application/json";

/// How many requests are open at once.
const AT_ONCE: usize = 8;
/// How often the same is asked.
const TRIES: u32 = 3;
const LONGEST_WAIT: Duration = Duration::from_secs(5);
/// A server gives up a request of its own after a minute; one group's isn't
/// waited for as long, for the rest is there.
const OVERDUE: Duration = Duration::from_secs(90);
const GROUP_OVERDUE: Duration = Duration::from_secs(10);

/// What came of it.
#[derive(Debug)]
pub struct Read {
    /// `None` from a server that doesn't say.
    pub version: Option<Version>,
    pub discovery: Discovery,
}

/// How it is driven: [`wire`](crate::wire).
#[derive(Debug)]
pub struct Walk {
    errands: Vec<Errand>,
    chance: Chance,
    last: u64,
    closing: VecDeque<Request>,
    version: Option<Version>,
    outcome: Option<Result<Read, Status>>,
}

/// One thing to ask. What came of each stays at its place, so that the kinds
/// are in the server's order however the answers come.
#[derive(Debug)]
struct Errand {
    of: Of,
    doing: Doing,
    tries: u32,
}

#[derive(Clone, Debug)]
enum Of {
    Version,
    Core,
    Groups,
    /// A version of a group; the core group has no name.
    Resources(String, String),
}

#[derive(Debug)]
enum Doing {
    Due(Duration),
    Asked(Request, Duration),
    Done(Kinds),
}

impl Walk {
    /// `seed`: any number, another for each.
    pub fn new(seed: u64) -> Self {
        Self {
            errands: vec![Errand::new(Of::Version)],
            chance: Chance::new(seed),
            last: 0,
            closing: VecDeque::new(),
            version: None,
            outcome: None,
        }
    }

    /// What came of it, once: why there is nothing, where the server itself
    /// couldn't be asked.
    pub fn outcome(&mut self) -> Option<Result<Read, Status>> {
        self.outcome.take()
    }

    pub fn wakes(&self) -> Option<Duration> {
        if !self.closing.is_empty() {
            return Some(Duration::ZERO);
        }
        let is_full = self.open() >= AT_ONCE;
        let when = |errand: &Errand| match errand.doing {
            Doing::Due(at) if !is_full => Some(at),
            Doing::Asked(_, until) => Some(until),
            _ => None,
        };
        self.errands.iter().filter_map(when).min()
    }

    fn open(&self) -> usize {
        self.errands.iter().filter(|errand| matches!(errand.doing, Doing::Asked(..))).count()
    }

    pub fn next(&mut self, now: Now) -> Option<Step> {
        for at in 0..self.errands.len() {
            let is_overdue = |errand: &Errand| matches!(errand.doing, Doing::Asked(_, until) if until <= now.since);
            if self.errands.get(at).is_some_and(is_overdue) {
                self.closing.extend(self.errands[at].answered());
                if self.errands[at].of.is_groups_own() {
                    self.errands[at].tries = TRIES;
                }
                let status = Status::unanswered("The server didn't answer in time.");
                self.failed(at, status, now);
            }
        }
        if let Some(request) = self.closing.pop_front() {
            return Some(Step::Close(request));
        }
        if self.open() >= AT_ONCE {
            return None;
        }
        let is_due =
            |errand: &&mut Errand| matches!(errand.doing, Doing::Due(at) if at <= now.since);
        let errand = self.errands.iter_mut().find(is_due)?;
        self.last += 1;
        let request = Request(self.last);
        let overdue = if errand.of.is_groups_own() { GROUP_OVERDUE } else { OVERDUE };
        errand.doing = Doing::Asked(request, now.since + overdue);
        Some(Step::Ask { request, ask: errand.of.ask(), streams: false })
    }

    pub fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        let is_its =
            |errand: &Errand| matches!(errand.doing, Doing::Asked(its, _) if its == request);
        let Some(at) = self.errands.iter().position(is_its) else { return };
        if let Heard::Began | Heard::Bytes(_) = heard {
            // It doesn't stream, and has more to say.
            return;
        }
        self.errands[at].answered();
        match heard {
            Heard::Answer { code: 200..300, body, .. } => {
                if let Err(malformed) = self.answered(at, body) {
                    self.failed(at, Status::unanswered(&malformed.to_string()), now);
                }
            }
            Heard::Answer { code, retry_after, body } => {
                self.failed(at, Status::of_answer(code, retry_after, body), now);
            }
            Heard::Broke(why) => self.failed(at, Status::unanswered(why), now),
            Heard::Ended => self.failed(at, Status::unanswered("The answer never came."), now),
            Heard::Stopped(why) | Heard::TooLong(why) => self.over(Err(Status::unanswered(why))),
            Heard::Began | Heard::Bytes(_) => {}
        }
    }

    fn answered(&mut self, at: usize, body: &[u8]) -> Result<(), Malformed> {
        let kinds = match &self.errands[at].of {
            Of::Version => {
                // An odd one is none.
                self.version = Version::read(body).ok();
                self.go_on(at);
                return Ok(());
            }
            Of::Resources(..) => resources(body)?,
            Of::Core => match Answer::read(body)? {
                Answer::Aggregated(kinds) => kinds,
                Answer::Core(versions) => {
                    let is_there = versions.iter().any(|version| version == "v1");
                    let first = versions.into_iter().next().filter(|_| !is_there);
                    let of = Of::Resources(String::new(), first.unwrap_or_else(|| "v1".into()));
                    self.errands.insert(at + 1, Errand::new(of));
                    Kinds::default()
                }
                Answer::Groups(_) => return Err(Malformed("groups where the core is".into())),
            },
            Of::Groups => match Answer::read(body)? {
                Answer::Aggregated(kinds) => kinds,
                Answer::Groups(groups) => {
                    let of = groups.into_iter().flat_map(|(group, versions)| {
                        versions
                            .into_iter()
                            .map(move |version| Of::Resources(group.clone(), version))
                    });
                    self.errands.extend(of.take(MOST_VERSIONS).map(Errand::new));
                    Kinds::default()
                }
                Answer::Core(_) => return Err(Malformed("versions where the groups are".into())),
            },
        };
        self.errands[at].doing = Doing::Done(kinds);
        self.settle();
        Ok(())
    }

    /// The version is read, or nobody says it.
    fn go_on(&mut self, at: usize) {
        self.errands[at].answered();
        self.errands.extend([Of::Core, Of::Groups].map(Errand::new));
    }

    /// `at` got no answer, or one that is none.
    fn failed(&mut self, at: usize, status: Status, now: Now) {
        let errand = &mut self.errands[at];
        errand.tries += 1;
        let is_down = status.code == 503 && errand.of.is_groups_own();
        if status.is_passing() && !is_down && errand.tries < TRIES {
            let asked = status.retry_after.map(|count| Duration::from_secs(count.into()));
            let wait = self.chance.wait(errand.tries, LONGEST_WAIT, asked);
            errand.doing = Doing::Due(now.since + wait);
            return;
        }
        match errand.of.clone() {
            // Nobody may ask it, or it isn't there: without it lists come in pages.
            Of::Version if !status.is_passing() && status.code != 401 => self.go_on(at),
            Of::Resources(group, version) if errand.of.is_groups_own() && status.code != 401 => {
                let mut kinds = Kinds::default();
                kinds.fail(&group, &version, status.message);
                errand.doing = Doing::Done(kinds);
                self.settle();
            }
            _ => self.over(Err(status)),
        }
    }

    /// Once all is done, all of it together.
    fn settle(&mut self) {
        if self.errands.iter().any(|errand| !matches!(errand.doing, Doing::Done(_))) {
            return;
        }
        let mut all = Kinds::default();
        for errand in std::mem::take(&mut self.errands) {
            if let Doing::Done(kinds) = errand.doing {
                all.append(kinds);
            }
        }
        let version = self.version.take();
        self.over(Ok(Read { version, discovery: all.done() }));
    }

    fn over(&mut self, outcome: Result<Read, Status>) {
        for mut errand in std::mem::take(&mut self.errands) {
            self.closing.extend(errand.answered());
        }
        self.outcome = Some(outcome);
    }
}

impl Errand {
    fn new(of: Of) -> Self {
        Self { of, doing: Doing::Due(Duration::ZERO), tries: 0 }
    }

    /// Its request is over: which that was, if it was asked.
    fn answered(&mut self) -> Option<Request> {
        match std::mem::replace(&mut self.doing, Doing::Done(Kinds::default())) {
            Doing::Asked(request, _) => Some(request),
            _ => None,
        }
    }
}

impl Of {
    /// Whether it may be another server that answers it.
    fn is_groups_own(&self) -> bool {
        matches!(self, Self::Resources(group, _) if !group.is_empty())
    }

    fn ask(&self) -> Ask {
        match self {
            Self::Version => Ask { path: "/version".into(), accept: PLAIN },
            Self::Core => Ask { path: "/api".into(), accept: AGGREGATED },
            Self::Groups => Ask { path: "/apis".into(), accept: AGGREGATED },
            Self::Resources(group, version) if group.is_empty() => {
                Ask { path: format!("/api/{}", escaped(version)), accept: PLAIN }
            }
            Self::Resources(group, version) => Ask {
                path: format!("/apis/{}/{}", escaped(group), escaped(version)),
                accept: PLAIN,
            },
        }
    }
}
