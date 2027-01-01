//! Why each file changed (Swift's `DiffModel+Reasons`, `ReasonGroups`, `CommitDraftWriter`):
//! what the agents' own logs say of the edits they made in the checkout
//! (`overterm_usage::edits`), read on a thread of the runner's, never sent anywhere and never
//! written; By Reason's groups of the hunks not staged (`overterm_git::reasons`); and the
//! composer's Draft. Nothing is asked of an agent.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use overterm_git::reasons::{self, FileChanges, Group};
use overterm_platform::{Folder, Platform};
use overterm_usage::edits::{Checkout, Edit, Edits, Source};
use overterm_usage::places::Places;
use overterm_usage::reasons::differing;
use overterm_usage::spending::Agent;

/// A file's reasons shown when opened, at most: each a different one.
pub const REASONS: usize = 5;
/// The logs are read this far back when the branch says nothing better (on
/// the base branch, before the first commit).
pub const WINDOW: Duration = Duration::from_secs(7 * 86_400);

/// The agents' logs, read once somebody looks: one for the pane, whichever checkout it shows.
#[derive(Clone)]
pub struct Agents(Arc<Mutex<Logs>>);

struct Logs {
    find: Option<Box<dyn FnOnce() -> Places + Send>>,
    edits: Option<Edits>,
}

impl Agents {
    pub fn new(find: impl FnOnce() -> Places + Send + 'static) -> Self {
        Self(Arc::new(Mutex::new(Logs { find: Some(Box::new(find)), edits: None })))
    }

    /// Where the agents of this home keep their logs: an isolated run's home is its own.
    pub fn of(platform: &Platform) -> Self {
        let home = platform.folders().path(Folder::Home).to_owned();
        let environment = platform.environment();
        Self::new(move || Places::find(&home, |name| environment.get(name).map(ToOwned::to_owned)))
    }

    /// The edits made in `folder` since then, by file, the newest first. It reads the disk:
    /// never on the interface's thread.
    pub fn made(
        &self,
        folder: &Path,
        worktrees: &[String],
        since: Timestamp,
        cancel: &AtomicBool,
    ) -> HashMap<String, Vec<Edit>> {
        let mut logs = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(find) = logs.find.take() {
            logs.edits = Some(Edits::new(find()));
        }
        let Some(edits) = logs.edits.as_mut() else { return HashMap::new() };
        let folder = folder.to_string_lossy();
        let checkout = Checkout { folder: &folder, worktrees };
        edits.made(checkout, since, cancel).files
    }
}

/// Since when an edit can be about the checkout's changes: since the branch left its base —
/// the oldest time of `git log --boundary --format='%at %ct' <base>..HEAD` (a rebase moves
/// the base on, not the work) — else [`WINDOW`] back.
pub fn since(times: Option<&str>, now: Timestamp) -> Timestamp {
    let fallback = now.checked_sub(WINDOW).unwrap_or(now);
    let oldest = times.into_iter().flat_map(str::split_whitespace).filter_map(|it| it.parse().ok());
    oldest.min().and_then(|it: i64| Timestamp::from_second(it).ok()).unwrap_or(fallback)
}

/// What was read of the agents' logs for a checkout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Why {
    /// By the file as git names it, the newest first.
    pub files: HashMap<String, Vec<Edit>>,
}

impl Why {
    /// A file's different reasons, the newest first.
    pub fn of(&self, path: &str) -> Vec<&Edit> {
        self.files.get(path).map(|it| differing(it, REASONS)).unwrap_or_default()
    }

    /// The edits as By Reason and Draft read them.
    pub fn edits(&self) -> BTreeMap<String, Vec<reasons::Edit>> {
        let files = self.files.iter();
        files.map(|(path, edits)| (path.clone(), edits.iter().map(plain).collect())).collect()
    }

    /// The draft for these files: their reasons, in the way the last commits are written.
    pub fn draft(&self, paths: &[String], log: &str) -> String {
        reasons::draft(paths, &self.edits(), &reasons::parse_log(log))
    }
}

fn plain(edit: &Edit) -> reasons::Edit {
    let hunk = |it: &overterm_usage::edits::Hunk| reasons::Hunk {
        old_start: it.old_start.into(),
        old_lines: it.old_lines.into(),
        new_start: it.new_start.into(),
        new_lines: it.new_lines.into(),
    };
    reasons::Edit {
        reason: Some(reasons::Reason {
            text: edit.reason.text.clone(),
            agent: agent_name(edit.agent).to_owned(),
        }),
        time: edit.at.map(|it| it.as_millisecond() as f64 / 1000.0),
        hunks: edit.hunks.iter().map(hunk).collect(),
    }
}

/// As the Swift app spells it in a group's id.
fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude",
        Agent::Codex => "codex",
    }
}

/// What the person sees of the agent: Claude Code, Codex.
pub fn agent_title(agent: &str) -> &'static str {
    match agent {
        "codex" => "Codex",
        _ => "Claude Code",
    }
}

/// A reason's tooltip, naming whose log it was read from.
pub fn said_by(edit: &Edit) -> String {
    let agent = agent_title(agent_name(edit.agent));
    match edit.reason.source {
        Source::Said => format!("What {agent} said making this edit"),
        Source::Asked => format!("What {agent} was asked: it said nothing before this edit"),
        Source::Title => "The session's title: nothing was said or asked before this edit".into(),
    }
}

/// `3 min ago`.
pub fn ago(at: Option<Timestamp>, now: Timestamp) -> Option<String> {
    let seconds = now.as_second().saturating_sub(at?.as_second()).max(0);
    Some(overterm_agents::told::ago(Duration::from_secs(seconds as u64)))
}

/// By Reason's reading: the changes not staged, by file, and their groups.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ByReason {
    pub files: Vec<FileChanges>,
    pub groups: Vec<Group>,
}

impl ByReason {
    /// `diff`: the index against the files, of `tracked`; `untracked` whole.
    pub fn new(diff: &str, tracked: &[String], untracked: &[String], why: &Why) -> Self {
        let mut files = reasons::files(diff, tracked);
        let whole = |path: &String| FileChanges {
            path: path.clone(),
            untracked: true,
            ..Default::default()
        };
        files.extend(untracked.iter().map(whole));
        let groups = reasons::groups(&files, &why.edits());
        Self { files, groups }
    }

    pub fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|it| it.id() == id)
    }
}
