//! One task.

use std::path::{Path, PathBuf};

use jiff::{RoundMode, Timestamp, TimestampRound, Unit};
use overterm_activity::agent::Agent;
use serde_json::{Map, Value, json};

/// What New Task began in a worktree of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    /// Its folder, by which it is found.
    pub worktree: PathBuf,
    /// The repository that it was made from.
    pub repository: PathBuf,
    pub branch: String,
    /// What the branch began at, as it was typed.
    pub base: String,
    /// What the agent was asked. Empty where nothing was typed.
    pub text: String,
    /// None: a shell, or an agent that this version doesn't know.
    pub agent: Option<Agent>,
    /// The agent's conversation, by its name.
    pub session: Option<String>,
    pub pull_request: Option<PullRequest>,
    /// The ones that were begun together, to be compared, have the same.
    pub comparison: Option<String>,
    /// Of those, the one that the person kept.
    pub is_kept: bool,
    /// Its agent was begun in its own sandbox, and goes on in it.
    pub is_isolated: bool,
    /// It was begun in a container, with this network, and goes on in it. By the word of
    /// whoever makes them: one that isn't known there is the narrowest.
    pub container: Option<String>,
    pub archived: Option<Archived>,
    /// The agent whose idea it was. An agent in such a worktree may have none itself.
    pub proposer: Option<Proposer>,
    pub created: Timestamp,
    pub updated: Timestamp,
    /// What else the file says of it, by name: what is newer than this version, and
    /// what it can't read. Of what has parts, those that aren't known.
    rest: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PullRequest {
    pub number: u64,
    pub state: PullRequestState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PullRequestState {
    Open,
    Draft,
    Merged,
    Closed,
}

/// Its worktree is gone on purpose, its branch is not.
#[derive(Debug, Clone, PartialEq)]
pub struct Archived {
    pub at: Timestamp,
    /// The commit that the branch was left at.
    pub head: Option<String>,
    /// Whether what wasn't committed was, before the worktree went.
    pub is_committed: bool,
}

/// An agent that proposed a task, and where it ran.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Proposer {
    pub agent: String,
    pub pane: String,
    pub checkout: PathBuf,
}

impl Task {
    pub fn new(
        worktree: impl Into<PathBuf>,
        repository: impl Into<PathBuf>,
        branch: impl Into<String>,
        now: Timestamp,
    ) -> Self {
        Self {
            worktree: worktree.into(),
            repository: repository.into(),
            branch: branch.into(),
            base: String::new(),
            text: String::new(),
            agent: None,
            session: None,
            pull_request: None,
            comparison: None,
            is_kept: false,
            is_isolated: false,
            container: None,
            archived: None,
            proposer: None,
            created: now,
            updated: now,
            rest: Map::new(),
        }
    }

    /// What a row is called: the first line of what was asked, else the branch.
    pub fn title(&self) -> &str {
        let line = self.text.lines().map(str::trim).find(|line| !line.is_empty());
        line.unwrap_or(&self.branch)
    }

    /// Whether `other` says the same task, whatever was learnt of it since: the one of a
    /// worktree, or one of those that were archived there.
    pub fn is(&self, other: &Self) -> bool {
        let when = |task: &Self| task.archived.as_ref().map(|it| it.at);
        self.worktree == other.worktree
            && self.is_archived() == other.is_archived()
            && when(self) == when(other)
    }

    /// Also when this version can't read when that was: such a one has no worktree, and
    /// must not be taken for one that was deleted.
    pub fn is_archived(&self) -> bool {
        self.archived.is_some() || self.rest.contains_key(ARCHIVED)
    }

    /// Also when this version can't read which one: it is never taken for the person's.
    pub fn is_an_agents(&self) -> bool {
        self.proposer.is_some() || self.rest.contains_key(PROPOSER)
    }

    /// As the file has it. `None`: it doesn't say where the task is.
    pub fn read(found: &Value) -> Option<Self> {
        let mut rest = found.as_object()?.clone();
        // Nothing said is the same as nothing there.
        rest.retain(|_, value| !value.is_null());
        let mut it = Fields(rest);
        let worktree = it.text("worktree").filter(|path| !path.is_empty())?;
        let created = it.take("created", time).unwrap_or(Timestamp::UNIX_EPOCH);
        Some(Self {
            worktree: worktree.into(),
            repository: it.text("repo").unwrap_or_default().into(),
            branch: it.text("branch").unwrap_or_default(),
            base: it.text("base").unwrap_or_default(),
            text: it.text("task").unwrap_or_default(),
            agent: it.take(AGENT, |value| {
                Agent::ALL.into_iter().find(|agent| Some(agent.command()) == value.as_str())
            }),
            session: it.text("session"),
            pull_request: it.take_parts(PULL_REQUEST, &["number", "state"], PullRequest::read),
            comparison: it.text("comparison"),
            is_kept: it.take("kept", Value::as_bool).unwrap_or_default(),
            is_isolated: it.take("isolated", Value::as_bool).unwrap_or_default(),
            container: it.text("container"),
            archived: it.take_parts(ARCHIVED, &["committed", "date", "head"], Archived::read),
            proposer: it.take_parts(PROPOSER, &["agent", "checkout", "pane"], Proposer::read),
            created,
            updated: it.take("updated", time).unwrap_or(created),
            rest: it.0,
        })
    }

    /// For the file. What was read and wasn't understood stays, but for what is known
    /// now.
    pub fn written(&self) -> Value {
        let mut all = self.rest.clone();
        let mut set = |name: &str, value: Option<Value>| match (value, all.get_mut(name)) {
            (Some(Value::Object(parts)), Some(Value::Object(there))) => there.extend(parts),
            (Some(value), _) => drop(all.insert(name.to_owned(), value)),
            (None, _) => {}
        };
        set("worktree", Some(written_path(&self.worktree)));
        set("repo", Some(written_path(&self.repository)));
        set("branch", Some(json!(self.branch)));
        set("base", Some(json!(self.base)));
        set("task", Some(json!(self.text)));
        set(AGENT, self.agent.map(|agent| json!(agent.command())));
        set("session", self.session.as_ref().map(|it| json!(it)));
        set(PULL_REQUEST, self.pull_request.as_ref().map(PullRequest::written));
        set("comparison", self.comparison.as_ref().map(|it| json!(it)));
        set("kept", Some(json!(self.is_kept)));
        // Swift has no such part, and takes none for no.
        set("isolated", self.is_isolated.then(|| json!(true)));
        set("container", self.container.as_ref().map(|it| json!(it)));
        set(ARCHIVED, self.archived.as_ref().map(Archived::written));
        set(PROPOSER, self.proposer.as_ref().map(Proposer::written));
        set("created", Some(written_time(self.created)));
        set("updated", Some(written_time(self.updated)));
        Value::Object(all)
    }

    /// Its agent, and the conversation that it is in. One is only ever followed by
    /// another: that nobody read it this time doesn't say that there is none.
    /// Says whether that was new.
    pub(crate) fn note_agent(&mut self, agent: Agent, session: Option<&str>) -> bool {
        let is_new = self.agent != Some(agent);
        // One that this version doesn't know was another, too.
        let was_unknown = self.rest.remove(AGENT).is_some();
        if was_unknown || is_new && self.agent.is_some() {
            self.session = None;
        }
        self.agent = Some(agent);
        let session = session.filter(|it| self.session.as_deref() != Some(it));
        if let Some(session) = session {
            self.session = Some(session.to_owned());
        }
        is_new || session.is_some()
    }

    pub(crate) fn note_pull_request(&mut self, found: &PullRequest) -> bool {
        let is_new = self.pull_request.as_ref() != Some(found);
        if self.pull_request.as_ref().is_none_or(|before| before.number != found.number) {
            self.rest.remove(PULL_REQUEST);
        }
        self.pull_request = Some(found.clone());
        is_new
    }

    pub(crate) fn archive(&mut self, archived: Option<Archived>) {
        self.rest.remove(ARCHIVED);
        self.archived = archived;
    }
}

const AGENT: &str = "agent";
const PULL_REQUEST: &str = "pullRequest";
const ARCHIVED: &str = "archived";
const PROPOSER: &str = "startedByAgent";

/// What isn't taken stays.
struct Fields(Map<String, Value>);

impl Fields {
    /// Takes the parts that are known.
    fn take_parts<T>(
        &mut self,
        name: &str,
        known: &[&str],
        read: impl FnOnce(&Value) -> Option<T>,
    ) -> Option<T> {
        let parts = self.0.get_mut(name)?;
        let found = read(parts)?;
        let parts = parts.as_object_mut()?;
        parts.retain(|part, value| !value.is_null() && !known.contains(&part.as_str()));
        if parts.is_empty() {
            self.0.remove(name);
        }
        Some(found)
    }

    fn take<T>(&mut self, name: &str, read: impl FnOnce(&Value) -> Option<T>) -> Option<T> {
        let read = read(self.0.get(name)?)?;
        self.0.remove(name);
        Some(read)
    }

    fn text(&mut self, name: &str) -> Option<String> {
        self.take(name, |value| value.as_str().map(str::to_owned))
    }
}

/// In whole seconds, as `2026-12-01T10:00:00Z`.
fn written_time(at: Timestamp) -> Value {
    let whole = TimestampRound::new().smallest(Unit::Second).mode(RoundMode::Trunc);
    json!(at.round(whole).unwrap_or(at).to_string())
}

/// One that isn't text can't be kept, and is somewhere where nothing is.
fn written_path(path: &Path) -> Value {
    json!(path.to_string_lossy())
}

fn time(value: &Value) -> Option<Timestamp> {
    value.as_str()?.parse().ok()
}

fn text_of(value: &Value, name: &str) -> Option<String> {
    value.get(name)?.as_str().map(str::to_owned)
}

impl PullRequestState {
    pub const ALL: [Self; 4] = [Self::Open, Self::Draft, Self::Merged, Self::Closed];

    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Draft => "draft",
            Self::Merged => "merged",
            Self::Closed => "closed",
        }
    }
}

impl PullRequest {
    fn read(value: &Value) -> Option<Self> {
        let name = value.get("state")?.as_str()?;
        let state = PullRequestState::ALL.into_iter().find(|state| state.name() == name)?;
        Some(Self { number: value.get("number")?.as_u64()?, state })
    }

    fn written(&self) -> Value {
        json!({"number": self.number, "state": self.state.name()})
    }
}

impl Archived {
    fn read(value: &Value) -> Option<Self> {
        let head = match value.get("head") {
            None | Some(Value::Null) => None,
            Some(head) => Some(head.as_str()?.to_owned()),
        };
        Some(Self {
            at: time(value.get("date")?)?,
            head,
            is_committed: value.get("committed").map_or(Some(false), Value::as_bool)?,
        })
    }

    fn written(&self) -> Value {
        let mut all = json!({"committed": self.is_committed, "date": written_time(self.at)});
        if let Some(head) = &self.head {
            all["head"] = json!(head);
        }
        all
    }
}

impl Proposer {
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            agent: text_of(value, "agent")?,
            pane: text_of(value, "pane")?,
            checkout: text_of(value, "checkout")?.into(),
        })
    }

    fn written(&self) -> Value {
        let checkout = written_path(&self.checkout);
        json!({"agent": self.agent, "checkout": checkout, "pane": self.pane})
    }
}

/// Which of `worktrees` the folder is in: the innermost, since one may lie in the main
/// checkout.
pub fn worktree_of<'a>(
    folder: &Path,
    worktrees: impl IntoIterator<Item = &'a Path>,
) -> Option<&'a Path> {
    let around = worktrees.into_iter().filter(|worktree| folder.starts_with(worktree));
    around.max_by_key(|worktree| worktree.components().count())
}
