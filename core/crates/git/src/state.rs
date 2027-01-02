//! What stands in a checkout besides its files (Swift's `GitInProgress`,
//! `BranchTracking`, `OvergitRewrite`): a merge, rebase, cherry-pick or
//! revert that stopped and waits; the branch against its upstream; and the
//! question before a rewrite of commits a remote already has.

use std::path::Path;

/// An operation that stopped — on a conflict, usually — and waits to be
/// continued or aborted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InProgress {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

impl InProgress {
    pub const ALL: [InProgress; 4] =
        [InProgress::Merge, InProgress::Rebase, InProgress::CherryPick, InProgress::Revert];

    /// Read off the files git leaves in `git_dir` (`git rev-parse
    /// --absolute-git-dir`, a worktree's own) while one is under way.
    pub fn read(git_dir: &Path) -> Option<InProgress> {
        let exists = |name: &str| git_dir.join(name).exists();
        if exists("rebase-merge") || exists("rebase-apply") {
            Some(InProgress::Rebase)
        } else if exists("MERGE_HEAD") {
            Some(InProgress::Merge)
        } else if exists("CHERRY_PICK_HEAD") {
            Some(InProgress::CherryPick)
        } else if exists("REVERT_HEAD") {
            Some(InProgress::Revert)
        } else {
            None
        }
    }

    /// Swift's raw value: `merge`, `rebase`, `cherryPick`, `revert`.
    pub fn name(self) -> &'static str {
        match self {
            InProgress::Merge => "merge",
            InProgress::Rebase => "rebase",
            InProgress::CherryPick => "cherryPick",
            InProgress::Revert => "revert",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            InProgress::Merge => "Merging",
            InProgress::Rebase => "Rebasing",
            InProgress::CherryPick => "Cherry-picking",
            InProgress::Revert => "Reverting",
        }
    }

    pub fn command(self) -> &'static str {
        match self {
            InProgress::Merge => "merge",
            InProgress::Rebase => "rebase",
            InProgress::CherryPick => "cherry-pick",
            InProgress::Revert => "revert",
        }
    }

    /// No editor to wait for: the message git prepared is the one used.
    pub fn continue_arguments(self) -> Vec<String> {
        ["-c", "core.editor=true", self.command(), "--continue"].map(str::to_owned).to_vec()
    }

    pub fn abort_arguments(self) -> Vec<String> {
        [self.command(), "--abort"].map(str::to_owned).to_vec()
    }

    /// The two sides as Take's menu names them. In a merge, a cherry-pick or
    /// a revert "ours" is the checkout's branch; in a rebase it is the
    /// branch being rebased onto, and "theirs" the commit replayed on it.
    pub fn side_titles(self, branch: Option<&str>) -> (String, String) {
        let keep = format!("Keep {}’s Version", branch.unwrap_or("HEAD"));
        match self {
            InProgress::Merge => (keep, "Take the Merged Branch’s Version".to_owned()),
            InProgress::Rebase => {
                ("Take the Upstream’s Version".to_owned(), "Keep Your Commit’s Version".to_owned())
            }
            InProgress::CherryPick => (keep, "Take the Picked Commit’s Version".to_owned()),
            InProgress::Revert => (keep, "Take the Revert’s Version".to_owned()),
        }
    }
}

/// The checked-out branch against its upstream: what Pull and Push say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tracking {
    pub upstream: Option<String>,
    pub ahead: i64,
    pub behind: i64,
}

pub const TRACKING_ARGUMENTS: [&str; 4] =
    ["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"];
pub const TRACKING_COUNT_ARGUMENTS: [&str; 4] =
    ["rev-list", "--left-right", "--count", "HEAD...@{u}"];

impl Tracking {
    /// `upstream`: rev-parse's answer (none when there is none); `counts`:
    /// rev-list's "ahead<TAB>behind".
    pub fn parse(upstream: Option<&str>, counts: Option<&str>) -> Tracking {
        let Some(name) = upstream.map(str::trim).filter(|it| !it.is_empty()) else {
            return Tracking::default();
        };
        let numbers: Vec<i64> =
            counts.unwrap_or("").split_whitespace().filter_map(crate::int).collect();
        Tracking {
            upstream: Some(name.to_owned()),
            ahead: numbers.first().copied().unwrap_or(0),
            behind: numbers.get(1).copied().unwrap_or(0),
        }
    }
}

/// `origin/feature/x` → (`origin`, `feature/x`), by the remotes there are;
/// else at the first slash.
pub fn split_remote_branch(name: &str, remotes: &[String]) -> Option<(String, String)> {
    let mut remotes: Vec<&String> = remotes.iter().collect();
    remotes.sort_by_key(|it| std::cmp::Reverse(it.chars().count()));
    for remote in remotes {
        if let Some(branch) = name.strip_prefix(remote.as_str()).and_then(|it| it.strip_prefix('/'))
        {
            return Some((remote.clone(), branch.to_owned()));
        }
    }
    let slash = name.find('/')?;
    Some((name[..slash].to_owned(), name[slash + 1..].to_owned()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

/// What rewrites the branch: a rebase, or a reset to a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rewrite {
    Rebase { onto: String },
    Reset { short_sha: String, mode: ResetMode },
}

/// The commits leaving the branch: `HEAD` without `base`'s.
pub fn rewrite_count_arguments(base: &str) -> Vec<String> {
    ["rev-list", "--count", "HEAD", &format!("^{base}")].map(str::to_owned).to_vec()
}

/// Those of them no remote branch has.
pub fn rewrite_unpushed_arguments(base: &str) -> Vec<String> {
    ["rev-list", "--count", "HEAD", &format!("^{base}"), "--not", "--remotes"]
        .map(str::to_owned)
        .to_vec()
}

/// A rebase onto an ancestor of HEAD rewrites nothing (exit 0: it is one).
pub fn rewrite_ancestor_arguments(base: &str) -> Vec<String> {
    ["merge-base", "--is-ancestor", base, "HEAD"].map(str::to_owned).to_vec()
}

impl Rewrite {
    /// The question before it, or none when nothing pushed is touched:
    /// commits only this checkout has go without a word.
    pub fn question(&self, current: Option<&str>, pushed: i64) -> Option<(String, String)> {
        if pushed <= 0 {
            return None;
        }
        let branch = current.unwrap_or("HEAD");
        let commits = if pushed == 1 { "1 commit".to_owned() } else { format!("{pushed} commits") };
        let them = if pushed == 1 { "it" } else { "them" };
        match self {
            Rewrite::Rebase { onto } => Some((
                format!("Rebase {branch} onto {onto}?"),
                format!(
                    "{commits} of {branch} already on a remote will be made again as new ones. Pushing after needs --force, and anyone who has {them} is left with the old ones."
                ),
            )),
            Rewrite::Reset { short_sha, mode } if *mode != ResetMode::Hard => {
                let kept = if *mode == ResetMode::Soft { "staged" } else { "unstaged" };
                Some((
                    format!("Reset {branch} to {short_sha}?"),
                    format!(
                        "{commits} already on a remote will leave {branch}; their changes stay in the files, {kept}. Pushing after needs --force."
                    ),
                ))
            }
            Rewrite::Reset { .. } => None,
        }
    }
}
