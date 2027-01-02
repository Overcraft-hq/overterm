//! Which worktrees are done with: those whose branch is merged.
//!
//! One is when it was pushed, and its last commit is in the branch that everything goes
//! to; or when it was pushed and is gone there, with nothing here that no server has.
//! Being in the main branch alone says nothing: a new one without a commit of its own is
//! in it too. After a squash that took the branch away its commits are on no server any
//! more: only its pull request could say it, and git isn't asked for those.

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::path::Path;

use overterm_platform::process::Cancel;

use crate::program::Git;
use crate::worktree::Worktree;

/// Why a branch counts as merged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Pushed, and gone from the server.
    Gone,
    /// All of it is in this branch.
    Into(String),
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("its branch is gone from the remote"),
            Self::Into(base) => write!(f, "merged into {base}"),
        }
    }
}

/// A branch here, and what is known of the one that it was pushed to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Branch<'a> {
    name: &'a str,
    was_pushed: bool,
    is_gone: bool,
}

const FORMAT: &str = "--format=%(refname:short)%00%(upstream:short)%00%(upstream:track)";

fn parse(refs: &str) -> impl Iterator<Item = Branch<'_>> {
    refs.lines().filter_map(|line| {
        let mut fields = line.split('\0');
        let name = fields.next().filter(|it| !it.is_empty())?;
        let was_pushed = fields.next().is_some_and(|it| !it.is_empty());
        Some(Branch { name, was_pushed, is_gone: fields.next() == Some("[gone]") })
    })
}

/// The branches of the linked `worktrees` of one repository that are merged, as far as its
/// git knows: nothing is fetched. For a thread that may wait.
pub fn find(
    git: &Git,
    repository: &Path,
    worktrees: &[Worktree],
    cancel: &Cancel,
) -> BTreeMap<String, Reason> {
    let mut merged = BTreeMap::new();
    let main = worktrees.iter().find(|it| it.main).and_then(|it| it.branch.as_deref());
    let linked = worktrees.iter().filter(|it| !it.main && !it.bare);
    let mut linked: HashSet<&str> = linked.filter_map(|it| it.branch.as_deref()).collect();
    if linked.is_empty() {
        return merged;
    }
    let ask = |arguments: &[&str]| {
        git.run(repository, arguments, cancel).ok().map(|it| it.text.trim_end().to_owned())
    };
    let head = ask(&["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]);
    let head = head.filter(|it| !it.is_empty());
    let Some(base) = head.or_else(|| main.map(str::to_owned)) else { return merged };
    // The branches that others go into are never done with.
    let own = base.split_once('/').map_or(&*base, |it| it.1);
    linked.retain(|it| *it != own && Some(*it) != main);
    let refs = ask(&["for-each-ref", FORMAT, "refs/heads"]).unwrap_or_default();
    let pushed: Vec<_> =
        parse(&refs).filter(|it| it.was_pushed && linked.contains(it.name)).collect();
    if pushed.is_empty() {
        return merged;
    }
    let inside = ask(&["branch", "--format=%(refname:short)", "--merged", &base]);
    let inside = inside.unwrap_or_default();
    let inside: HashSet<&str> = inside.lines().collect();
    for Branch { name, is_gone, .. } in pushed {
        let reason = if is_gone {
            // Somebody may have gone on here, and never pushed that.
            let branch = format!("refs/heads/{name}");
            let more = ask(&["rev-list", "--max-count=1", &branch, "--not", "--remotes"]);
            more.is_some_and(|it| it.is_empty()).then_some(Reason::Gone)
        } else {
            inside.contains(name).then(|| Reason::Into(base.clone()))
        };
        merged.extend(reason.map(|it| (name.to_owned(), it)));
    }
    merged
}
