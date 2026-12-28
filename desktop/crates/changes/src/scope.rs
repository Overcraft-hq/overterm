//! What the pane lists and what it is compared with, without git: Swift's
//! `DiffModel.Scope`, `BranchComparison`, `branchBase`, `Badge` and their words.

use overterm_git::program::GitError;
use overterm_git::status::ChangedFile;

/// The pane's Uncommitted | Branch switch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scope {
    /// Staged, unstaged and untracked, against HEAD (or the empty tree before
    /// the first commit): what staging and committing act on.
    #[default]
    Uncommitted,
    /// Everything since the branch left its base, committed or not, against
    /// their merge base: the work stays in sight after the agent commits.
    Branch,
}

/// What Branch compares the checkout with, or why it can't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Comparison {
    /// The merge base of HEAD and `base`, as [`branch_base`] names it.
    Since {
        merge_base: String,
        base: String,
    },
    NoCommits,
    /// No origin/HEAD, no main worktree on another branch, none of
    /// [`FALLBACK_BASES`].
    NoBase,
    /// HEAD is on the base itself.
    OnBase(String),
    /// HEAD shares no history with the base.
    Unrelated(String),
}

impl Comparison {
    pub fn merge_base(&self) -> Option<&str> {
        match self {
            Comparison::Since { merge_base, .. } => Some(merge_base),
            _ => None,
        }
    }

    /// Why Branch can't be shown; none when it can.
    pub fn unavailable(&self) -> Option<String> {
        match self {
            Comparison::Since { .. } => None,
            Comparison::NoCommits => Some("No commits yet — nothing to compare with".into()),
            Comparison::NoBase => Some("No default branch found — nothing to compare with".into()),
            Comparison::OnBase(branch) => Some(format!("On {branch} — nothing to compare with")),
            Comparison::Unrelated(base) => {
                Some(format!("No history shared with {base} — nothing to compare with"))
            }
        }
    }
}

/// Tried in order when the default branch won't do.
pub const FALLBACK_BASES: [&str; 4] = ["origin/main", "origin/master", "main", "master"];

/// git's empty tree: what is compared with before a repository's first commit.
pub const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// `base` names `branch`: the branch itself, or its origin/ twin.
pub fn is_branch(base: &str, branch: &str) -> bool {
    base == branch || base.strip_prefix("origin/") == Some(branch)
}

/// What Branch compares with: `preferred` (origin/HEAD, else the main
/// worktree's branch) unless it is missing or is `current` itself; then the
/// first of [`FALLBACK_BASES`] that exists and isn't.
pub fn branch_base(
    preferred: Option<&str>,
    current: Option<&str>,
    existing: &[String],
) -> Option<String> {
    let is_current = |base: &str| current.is_some_and(|it| is_branch(base, it));
    if let Some(preferred) = preferred.filter(|it| !is_current(it)) {
        return Some(preferred.to_owned());
    }
    let exists = |base: &&str| existing.iter().any(|it| it == base);
    FALLBACK_BASES.iter().find(|it| exists(it) && !is_current(it)).map(|it| (*it).to_owned())
}

/// "3 commits", "100+ commits".
pub fn commit_count(count: usize, more: bool) -> String {
    match (count, more) {
        (count, true) => format!("{count}+ commits"),
        (0, _) => "no commits yet".into(),
        (1, _) => "1 commit".into(),
        (count, _) => format!("{count} commits"),
    }
}

/// Lines added and removed, over the files that say.
pub fn totals(files: &[ChangedFile]) -> (i64, i64) {
    files.iter().fold((0, 0), |(added, removed), file| {
        (added + file.added.unwrap_or(0), removed + file.removed.unwrap_or(0))
    })
}

/// What the pane's button says of a repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Uncommitted {
        added: i64,
        removed: i64,
    },
    Branch {
        added: i64,
        removed: i64,
    },
    /// A repository with nothing to count.
    Plain,
}

impl Badge {
    /// What is uncommitted while there is some, else the branch's totals,
    /// else a plain ±.
    pub fn of(uncommitted: &[ChangedFile], branch: &[ChangedFile]) -> Badge {
        if !uncommitted.is_empty() {
            let (added, removed) = totals(uncommitted);
            return Badge::Uncommitted { added, removed };
        }
        if !branch.is_empty() {
            let (added, removed) = totals(branch);
            return Badge::Branch { added, removed };
        }
        Badge::Plain
    }

    /// The scope a press on it opens.
    pub fn scope(self) -> Option<Scope> {
        match self {
            Badge::Uncommitted { .. } => Some(Scope::Uncommitted),
            Badge::Branch { .. } => Some(Scope::Branch),
            Badge::Plain => None,
        }
    }

    /// `+12 −4`, none for the plain one.
    pub fn words(self) -> Option<String> {
        match self {
            Badge::Uncommitted { added, removed } | Badge::Branch { added, removed } => {
                Some(format!("+{added} −{removed}"))
            }
            Badge::Plain => None,
        }
    }
}

/// What a watcher saw change that says nothing of the checkout: what
/// `terraform init` writes under `.terraform/` but its `modules/` and the
/// folder itself, and Terragrunt's cache.
pub fn is_noise(path: &str) -> bool {
    let path = path.strip_suffix('/').unwrap_or(path);
    if path.contains("/.terragrunt-cache/") || path.ends_with("/.terragrunt-cache") {
        return true;
    }
    let Some(at) = path.find("/.terraform/") else { return false };
    let below = &path[at + "/.terraform/".len()..];
    !(below == "modules" || below.starts_with("modules/"))
}

/// git saying the folder is in no repository: not a timeout, a lock, a
/// missing git or a folder it may not read.
pub fn is_not_a_repository(error: &GitError) -> bool {
    let GitError::Failed { status, stderr, .. } = error else { return false };
    let said = stderr.trim();
    said.to_lowercase().contains("not a git repository")
        || (*status == Some(128) && said.ends_with(": .git"))
}
