//! What git prints, read as the Swift app reads it (`GitStatus`,
//! `UnifiedDiff`, `Worktree`, `CommitLog`, `Refs`, `Stashes`, `GitRemoteURL`,
//! `GraphLayout`; Overgit's `CommitShow`, `LineBlame`, `CommitSearch`,
//! `BranchLog`, `GitInProgress`, `BranchTracking`, `OvergitRewrite`,
//! `BranchTree`; `DiffPatch`, `WorktreeStatus`, `GitFailure`, `PushRemote`,
//! `ContainerWorktrees`, `OvergitHistoryEdit`, `OvergitUndo`, `ReflogEntry`;
//! a merge's conflicts and the three-pane resolver's sides; a review's
//! patch, rows and file list, and what changed inside an edited line —
//! `ReviewPatch`, `SplitDiff`, `DiffHighlight`), and the person's own `git`,
//! run ([`program`]). Git keeps its credentials; a remote's address is never
//! shown with any.
//! `Tests/Answers/git` holds every reader to Swift's answers
//! (docs/rust-answers.md), and a garbled output only ever reads as less.

pub mod blame;
pub mod branch_log;
pub mod branch_tree;
pub mod conflict;
pub mod conflict_sides;
pub mod container;
pub mod diff;
pub mod diff_patch;
pub mod failure;
pub mod graph;
pub mod highlight;
pub mod history;
pub mod log;
pub mod merged;
pub mod order;
pub mod program;
pub mod push_remote;
pub mod reasons;
pub mod refs;
pub mod remote;
pub mod review;
pub mod search;
pub mod show;
pub mod stash;
pub mod state;
pub mod status;
pub mod worktree;
pub mod worktree_status;

/// `text` parsed as a whole number as Foundation's `Int(_:)` does: an
/// optional sign and ASCII digits, nothing else.
pub(crate) fn int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// A Unix time as `TimeInterval(_:)` reads it, 0 when it isn't one; whole seconds.
pub(crate) fn seconds(text: &str) -> i64 {
    text.parse::<f64>().ok().filter(|it| it.is_finite()).map_or(0, |it| it as i64)
}

/// A number as Swift's `Double(_:)` reads one; none for anything else.
pub(crate) fn double(text: &str) -> Option<f64> {
    if text.is_empty()
        || text.starts_with(char::is_whitespace)
        || text.ends_with(char::is_whitespace)
    {
        return None;
    }
    text.parse().ok()
}

/// The lines of `text` as Swift splits a string on `"\n"`: a `\r\n` is one
/// character there, and no line end.
pub(crate) fn lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (at, _) in text.match_indices('\n') {
        if at > 0 && text.as_bytes()[at - 1] == b'\r' {
            continue;
        }
        lines.push(&text[start..at]);
        start = at + 1;
    }
    lines.push(&text[start..]);
    lines
}

/// What Foundation's `CharacterSet.whitespaces` holds: spaces and tabs, no
/// line ends.
pub(crate) fn is_blank(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}
