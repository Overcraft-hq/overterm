//! Which linked worktrees are done with: their branch is merged (Swift's
//! `MergedWorktrees`). Merged is a gone upstream on a pushed branch — what a
//! squash merge leaves — or a pushed tip reachable from the default branch,
//! or a merged pull request still at the branch's tip. Never pushed means
//! never merged here: Clean Up would delete those commits with the branch.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use overterm_git::program::Git;
use overterm_git::worktree::{self, Worktree};
use overterm_platform::process::Cancel;

use crate::pull_request::{State, Summary};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub has_upstream: bool,
    pub upstream_gone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    UpstreamGone,
    MergedInto(String),
    /// Its pull request is merged, and the branch has nothing since.
    PullRequestMerged(i64),
}

impl Reason {
    /// As the answers say it.
    pub fn said(&self) -> String {
        match self {
            Reason::UpstreamGone => "upstreamGone".to_owned(),
            Reason::MergedInto(base) => format!("mergedInto {base}"),
            Reason::PullRequestMerged(number) => format!("pullRequestMerged {number}"),
        }
    }
}

/// Merged pull requests of `branches`, where the branch still points at the
/// merged head: a reused name with new work on it is not merged.
pub fn merged_by_pull_request(
    pull_requests: &BTreeMap<String, Summary>,
    branches: &[String],
    tips: &BTreeMap<String, String>,
) -> BTreeMap<String, Reason> {
    let mut result = BTreeMap::new();
    for branch in branches {
        let Some(pr) = pull_requests.get(branch).filter(|it| it.state == State::Merged) else {
            continue;
        };
        if pr.head_oid.is_some() && tips.get(branch) == pr.head_oid.as_ref() {
            result.insert(branch.clone(), Reason::PullRequestMerged(pr.number));
        }
    }
    result
}

/// The refs' format [`parse_refs`] reads.
pub const REFS_FORMAT: &str = "--format=%(refname:short)%00%(upstream:short)%00%(upstream:track)";

/// `git for-each-ref` [`REFS_FORMAT`] `refs/heads`.
pub fn parse_refs(output: &str) -> Vec<Branch> {
    output
        .split('\n')
        .filter(|it| !it.is_empty())
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\0').collect();
            let name = fields.first().filter(|it| !it.is_empty())?;
            Some(Branch {
                name: (*name).to_owned(),
                has_upstream: fields.get(1).is_some_and(|it| !it.is_empty()),
                upstream_gone: fields.get(2) == Some(&"[gone]"),
            })
        })
        .collect()
}

/// The decision: `reachable` is `git branch --merged <base>`; `pushed` the
/// branches whose tip is on some remote ref.
pub fn merged(
    branches: &[Branch],
    reachable: &HashSet<String>,
    pushed: &HashSet<String>,
    base: &str,
    protected: &HashSet<String>,
) -> BTreeMap<String, Reason> {
    let mut result = BTreeMap::new();
    for branch in branches.iter().filter(|it| !protected.contains(&it.name)) {
        if branch.upstream_gone {
            if pushed.contains(&branch.name) {
                result.insert(branch.name.clone(), Reason::UpstreamGone);
            }
        } else if branch.has_upstream && reachable.contains(&branch.name) {
            result.insert(branch.name.clone(), Reason::MergedInto(base.to_owned()));
        }
    }
    result
}

/// The default branch to compare against: the remote's HEAD (`origin/main`),
/// else the main worktree's branch.
pub fn base(git: &Git, repo: &Path, main_branch: Option<&str>, cancel: &Cancel) -> Option<String> {
    let remote_head =
        git.run(repo, &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"], cancel);
    match remote_head.map(|it| it.text.trim().to_owned()) {
        Ok(head) if !head.is_empty() => Some(head),
        _ => main_branch.map(str::to_owned),
    }
}

/// The same, finding the main worktree's branch itself.
pub fn find_base(git: &Git, repo: &Path, cancel: &Cancel) -> Option<String> {
    let listed = git
        .run(repo, &["worktree", "list", "--porcelain"], cancel)
        .map(|it| worktree::parse(&it.text));
    let main =
        listed.ok().and_then(|it| it.into_iter().find(|it| it.main).and_then(|it| it.branch));
    base(git, repo, main.as_deref(), cancel)
}

/// Branches whose tip is on some remote ref: one `rev-list` of every local
/// commit no remote has, not one call a branch.
pub fn pushed_branches(git: &Git, repo: &Path, cancel: &Cancel) -> HashSet<String> {
    let tips = git.run(
        repo,
        &["for-each-ref", "--format=%(refname:short)%00%(objectname)", "refs/heads"],
        cancel,
    );
    let unpushed = git.run(repo, &["rev-list", "--branches", "--not", "--remotes"], cancel);
    let (Ok(tips), Ok(unpushed)) = (tips, unpushed) else { return HashSet::new() };
    let local: HashSet<&str> = unpushed.text.split('\n').filter(|it| !it.is_empty()).collect();
    tips.text
        .split('\n')
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\0').filter(|it| !it.is_empty()).collect();
            match fields.as_slice() {
                [name, sha] if !local.contains(sha) => Some((*name).to_owned()),
                _ => None,
            }
        })
        .collect()
}

/// Merged branches among `worktrees`' (the main worktree's is never one).
pub fn find(
    git: &Git,
    repo: &Path,
    worktrees: &[Worktree],
    cancel: &Cancel,
) -> BTreeMap<String, Reason> {
    let main_branch = worktrees.iter().find(|it| it.main).and_then(|it| it.branch.clone());
    let Some(base) = base(git, repo, main_branch.as_deref(), cancel) else {
        return BTreeMap::new();
    };
    let Ok(refs) = git.run(repo, &["for-each-ref", REFS_FORMAT, "refs/heads"], cancel) else {
        return BTreeMap::new();
    };
    let listed = git
        .run(repo, &["branch", "--format=%(refname:short)", "--merged", &base], cancel)
        .map(|it| it.text)
        .unwrap_or_default();
    let reachable: HashSet<String> =
        listed.split('\n').filter(|it| !it.is_empty()).map(str::to_owned).collect();
    // The base itself, and main's branch, are never "merged away".
    let short_base = base.split_once('/').map_or(base.as_str(), |(_, rest)| rest).to_owned();
    let protected: HashSet<String> = main_branch.into_iter().chain([short_base]).collect();
    let in_worktrees: BTreeSet<String> =
        worktrees.iter().filter(|it| !it.main).filter_map(|it| it.branch.clone()).collect();
    let pushed = pushed_branches(git, repo, cancel);
    merged(&parse_refs(&refs.text), &reachable, &pushed, &base, &protected)
        .into_iter()
        .filter(|(name, _)| in_worktrees.contains(name))
        .collect()
}

/// `git fetch --prune`, so gone upstreams and new merges show. Best effort;
/// an ssh passphrase nobody can see is never waited for.
pub fn fetch(git: &Git, repo: &Path, cancel: &Cancel) {
    let _ = git.run(
        repo,
        &["-c", "core.sshCommand=ssh -o BatchMode=yes", "fetch", "--prune", "--quiet"],
        cancel,
    );
}
