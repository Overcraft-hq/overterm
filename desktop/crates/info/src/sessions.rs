//! What the agents of a tab have used, each in its conversation: from the logs
//! that Claude Code and Codex write themselves. They are read on a thread of
//! their own, the first time as a whole and then where they have grown.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use overterm_activity::agent::Agent;
use overterm_activity::process::Id;
use overterm_activity::snapshot::{PaneSlice, Snapshot};
use overterm_activity::tab::TabRuns;
use overterm_agents::card::log_of;
use overterm_agents::logs::{self, Claude as Runs};
use overterm_usage::claude::Claude;
use overterm_usage::codex::Codex;
use overterm_usage::doing::{Doing, Sessions};
use overterm_usage::places::Places;
use overterm_usage::spending::Spending;
use overterm_usage::totals::{Sum, Totals};

/// An agent that runs in one of the tab's panes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// The pane's name, as its programs carry it.
    pub tag: Arc<str>,
    pub agent: Agent,
    pub process: Process,
    pub folder: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process {
    pid: u32,
    /// In microseconds since 1970.
    started: u64,
}

impl Process {
    fn of(id: Id, snapshot: &Snapshot) -> Self {
        let started = snapshot.wall_of(id).as_microsecond();
        Self { pid: id.pid, started: started.try_into().unwrap_or_default() }
    }

    /// It had begun by then.
    fn runs_at(self, at: Timestamp) -> bool {
        u64::try_from(at.as_microsecond()).is_ok_and(|at| at >= self.started)
    }
}

/// Whose logs are to be read: the agents of a tab or of all, and every other Claude Code
/// that runs. Two of them may be in one folder, and each is to have its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    pub agents: Vec<Asked>,
    others: Vec<Process>,
}

impl Question {
    pub fn of(runs: &TabRuns, snapshot: &Snapshot) -> Self {
        let asked = |tag: &Arc<str>| {
            let (id, agent) = snapshot.pane(tag)?.agent?;
            let pane = runs.panes.iter().find(|it| it.tag == *tag)?;
            // It comes with one of the first readings.
            let folder = pane.lines.iter().find(|it| it.id == id)?.folder.as_ref()?.into();
            Some(Asked { tag: tag.clone(), agent, process: Process::of(id, snapshot), folder })
        };
        Self::with_others(runs.panes.iter().filter_map(|it| asked(&it.tag)).collect(), snapshot)
    }

    /// Of every pane that was read. One whose folder isn't known yet comes with a later
    /// reading that looks at it closely.
    pub fn of_all(snapshot: &Snapshot) -> Self {
        let asked = |pane: &PaneSlice| {
            let (id, agent) = pane.agent?;
            let folder = snapshot.facts.get(&id)?.folder.as_ref()?.path()?.into();
            let process = Process::of(id, snapshot);
            Some(Asked { tag: pane.tag.clone(), agent, process, folder })
        };
        Self::with_others(snapshot.panes.iter().filter_map(asked).collect(), snapshot)
    }

    fn with_others(agents: Vec<Asked>, snapshot: &Snapshot) -> Self {
        let is_claude = |name: &str| Agent::of_process(name) == Some(Agent::Claude);
        let mut others: Vec<Process> = Vec::new();
        if agents.iter().any(|it| it.agent == Agent::Claude) {
            let all = snapshot.table.processes().iter().filter(|it| is_claude(&it.short_name));
            others = all.map(|it| Process::of(it.id, snapshot)).collect();
            others.retain(|it| agents.iter().all(|asked| asked.process.pid != it.pid));
        }
        Self { agents, others }
    }
}

/// What one of them has used so far.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Session {
    pub tag: Arc<str>,
    pub agent: Agent,
    pub used: Used,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Used {
    /// Only Claude Code's and Codex's logs are read.
    Unread,
    /// It has written none yet, or nobody can say which of several is its own.
    Unknown,
    So {
        /// The one that answered last.
        model: Option<String>,
        replies: usize,
        sum: Sum,
    },
}

/// The agents' logs, one for the app: what was read of them is kept, so that they
/// aren't read from the beginning at each opening. Clones are the same.
#[derive(Clone)]
pub struct Logs(Arc<Mutex<Inner>>);

struct Inner {
    find: Option<Box<dyn FnOnce() -> Places + Send>>,
    claude: Claude,
    codex: Codex,
    /// Their ends, for what each does now.
    ends: Sessions,
}

impl Logs {
    /// Nothing is read before somebody looks. `variable` has the names of other
    /// folders than those in `home`.
    pub fn new(
        home: PathBuf,
        variable: impl Fn(&str) -> Option<OsString> + Send + 'static,
    ) -> Self {
        let find = move || Places::find(&home, variable);
        let (claude, codex) = (Claude::new(Vec::new()), Codex::new(Vec::new()));
        let ends = Sessions::default();
        Self(Arc::new(Mutex::new(Inner { find: Some(Box::new(find)), claude, codex, ends })))
    }

    /// What one conversation has used: `session`, by the agent's own name for it, else the
    /// last one in `folder`. For a thread that may wait. `None`: nobody can say, or the
    /// agent's logs aren't read ([`reads`](Self::reads)).
    pub fn spent(
        &self,
        agent: Agent,
        session: Option<&str>,
        folder: &Path,
        now: Timestamp,
    ) -> Option<Sum> {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inner.finds();
        let Inner { claude, codex, .. } = &mut *inner;
        let goes_on = AtomicBool::new(false);
        let spending = match agent {
            Agent::Claude => {
                let named = session.map(|it| claude.log_of(it, folder));
                // One that is named and isn't there isn't another's.
                let log = named.unwrap_or_else(|| claude.newest_in(folder).into_iter().next())?;
                claude.session(&log, now, &goes_on)?
            }
            Agent::Codex => {
                let log = codex.newest_in(&folder.to_string_lossy())?;
                codex.session(&log, now, &goes_on)?
            }
            _ => return None,
        };
        match used(&spending, now) {
            Used::So { sum, .. } => Some(sum),
            Used::Unread | Used::Unknown => None,
        }
    }

    /// What each does now, by its pane's name. One isn't among them whose log isn't read,
    /// or where nobody can say which is its own: another's words are never shown for them.
    /// For a thread that may wait.
    pub fn doing(&self, question: &Question, cancel: &AtomicBool) -> HashMap<Arc<str>, Doing> {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inner.finds();
        let Inner { claude, codex, ends, .. } = &mut *inner;
        let mut claudes = whose(question, claude).into_iter();
        let codexes = |folder: &Path| {
            let of = question.agents.iter().filter(|it| it.agent == Agent::Codex);
            of.filter(|it| it.folder == folder).count()
        };
        let (mut all, mut logs) = (HashMap::new(), Vec::new());
        for Asked { tag, agent, process, folder } in &question.agents {
            let log = match agent {
                Agent::Claude => claudes.next().flatten(),
                // Its process doesn't say which conversation it has.
                Agent::Codex if codexes(folder) == 1 => codex.newest_in(&folder.to_string_lossy()),
                _ => None,
            };
            let Some((of, log)) = log_of(*agent).zip(log) else { continue };
            let doing = ends.doing(of, &log, cancel);
            // Not written to since it was started: an earlier one's.
            let is_its_own = |it: &Doing| {
                *agent != Agent::Codex || it.updated.is_some_and(|it| process.runs_at(it))
            };
            all.extend(doing.filter(is_its_own).map(|it| (tag.clone(), it)));
            logs.push(log);
        }
        ends.forget_all_but(logs.iter().map(PathBuf::as_path));
        all
    }

    pub fn reads(agent: Agent) -> bool {
        matches!(agent, Agent::Claude | Agent::Codex)
    }

    /// For a thread that may wait. `None`: it was told to stop.
    pub(crate) fn read(
        &self,
        question: &Question,
        now: Timestamp,
        cancel: &AtomicBool,
    ) -> Option<Vec<Session>> {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inner.finds();
        let Inner { claude, codex, .. } = &mut *inner;
        let mut claudes = whose(question, claude).into_iter();
        let mut sessions = Vec::new();
        for Asked { tag, agent, folder, .. } in &question.agents {
            let read = match agent {
                Agent::Claude => {
                    let log = claudes.next().flatten();
                    log.and_then(|log| claude.session(&log, now, cancel))
                }
                Agent::Codex => {
                    let log = codex.newest_in(&folder.to_string_lossy());
                    log.and_then(|log| codex.session(&log, now, cancel))
                }
                _ => {
                    sessions.push(Session { tag: tag.clone(), agent: *agent, used: Used::Unread });
                    continue;
                }
            };
            if read.as_ref().is_some_and(|it| it.missing.is_cancelled) {
                return None;
            }
            let used = read.map_or(Used::Unknown, |it| used(&it, now));
            sessions.push(Session { tag: tag.clone(), agent: *agent, used });
        }
        Some(sessions)
    }
}

impl Inner {
    /// Where the logs are, once somebody asks.
    fn finds(&mut self) {
        if let Some(find) = self.find.take() {
            let places = find();
            (self.claude, self.codex) = (Claude::new(places.claude), Codex::new(places.codex));
        }
    }
}

/// The logs of the tab's Claude Codes, in their order.
fn whose(question: &Question, claude: &Claude) -> Vec<Option<PathBuf>> {
    let conversation = |it: &Process| claude.conversation(it.pid, it.started);
    let ours = question.agents.iter().filter(|it| it.agent == Agent::Claude);
    let mut all: Vec<Runs> = ours
        .map(|it| Runs { folder: it.folder.clone(), session: conversation(&it.process) })
        .collect();
    let count = all.len();
    // Where the others are isn't known, so each may be where ours is.
    let others: Vec<_> = question.others.iter().map(conversation).collect();
    let mut folders: Vec<PathBuf> = all.iter().map(|it| it.folder.clone()).collect();
    folders.sort_unstable();
    folders.dedup();
    for folder in folders {
        let there =
            |session: &Option<String>| Runs { folder: folder.clone(), session: session.clone() };
        all.extend(others.iter().map(there));
    }
    let of_session = |session: &str, folder: &Path| claude.log_of(session, folder);
    let mut logs = logs::whose(&all, of_session, |folder| claude.newest_in(folder));
    logs.truncate(count);
    logs
}

fn used(spending: &Spending, now: Timestamp) -> Used {
    let last = spending.replies().max_by_key(|it| it.at);
    let Some(last) = last else { return Used::Unknown };
    let model = last.model.map(str::to_owned);
    let replies = spending.replies().len();
    // Of one day, whichever that is: only the sum is asked for.
    let sum = Totals::of(std::slice::from_ref(spending), now, now, &TimeZone::UTC).sum();
    Used::So { model, replies, sum }
}
