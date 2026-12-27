//! What git prints, read as the Swift app reads it (`GitStatus`,
//! `UnifiedDiff`, `Worktree`, `CommitLog`, `Refs`, `Stashes`, `GitRemoteURL`,
//! `GraphLayout`), and the person's own `git`, run ([`program`]). Git keeps
//! its credentials; a remote's address is never shown with any.
//! `Tests/Answers/git` holds every reader to Swift's answers
//! (docs/rust-answers.md), and a garbled output only ever reads as less.

pub mod diff;
pub mod graph;
pub mod log;
pub mod order;
pub mod program;
pub mod refs;
pub mod remote;
pub mod stash;
pub mod status;
pub mod worktree;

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
