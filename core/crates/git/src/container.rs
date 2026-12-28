//! The options git takes in the worktree an agent's container works in
//! (Swift's `ContainerWorktrees`): VirtioFS says another inode on each side,
//! and what the agent could make the host run is cut off twice.

use std::collections::BTreeSet;

/// The options before git's command in such a worktree.
pub const OPTIONS: [&str; 8] = [
    "-c",
    "core.checkStat=minimal",
    "-c",
    "core.trustctime=false",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.hooksPath=/dev/null",
];

/// Whether `directory` is one of `worktrees` or inside one — by whole path
/// components, so `/r/wt-a` never covers `/r/wt-ab`.
pub fn covers(directory: &str, worktrees: &BTreeSet<String>) -> bool {
    if worktrees.is_empty() {
        return false;
    }
    let trimmed = if directory.chars().count() > 1 {
        directory.strip_suffix('/').unwrap_or(directory)
    } else {
        directory
    };
    if worktrees.contains(trimmed) {
        return true;
    }
    worktrees.iter().any(|worktree| {
        let prefix =
            if worktree.ends_with('/') { worktree.clone() } else { format!("{worktree}/") };
        trimmed.starts_with(&prefix)
    })
}

/// [`OPTIONS`] where `directory` is in one of `worktrees`, else none.
pub fn options(directory: &str, worktrees: &BTreeSet<String>) -> Vec<String> {
    if covers(directory, worktrees) { OPTIONS.map(str::to_owned).to_vec() } else { Vec::new() }
}
