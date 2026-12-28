//! What a worktree's own git says of it (Swift's `WorktreeStatus`,
//! `WorktreeAttention`): how far it is from the base, what it hasn't
//! committed, how old its last commit is, and which worktrees need the
//! person first.

use crate::conflict::short_base;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorktreeStatus {
    /// Commits it has that the base hasn't, and the other way round; none
    /// when there is no base to count against.
    pub ahead: Option<i64>,
    pub behind: Option<i64>,
    /// Tracked changes not committed, against HEAD.
    pub files: i64,
    pub insertions: i64,
    pub deletions: i64,
    /// Seconds since 1970.
    pub last_commit: Option<f64>,
    /// The base it was counted against (`origin/main`).
    pub base: Option<String>,
}

/// `git rev-list --left-right --count <base>...HEAD`: (behind, ahead).
pub fn left_right(output: &str) -> Option<(i64, i64)> {
    let parts: Vec<i64> = output
        .split(['\t', ' ', '\n'])
        .filter(|it| !it.is_empty())
        .filter_map(crate::int)
        .collect();
    match parts.as_slice() {
        [behind, ahead] => Some((*behind, *ahead)),
        _ => None,
    }
}

/// `git diff --shortstat`: (files, insertions, deletions), a part left out
/// when it is zero.
pub fn shortstat(output: &str) -> (i64, i64, i64) {
    let (mut files, mut insertions, mut deletions) = (0, 0, 0);
    for part in output.split(',') {
        let words: Vec<&str> = part.split(' ').filter(|it| !it.is_empty()).collect();
        let Some(number) = words.first().and_then(|it| crate::int(it)) else { continue };
        let Some(kind) = words.get(1) else { continue };
        if kind.starts_with("file") {
            files = number;
        } else if kind.starts_with("insertion") {
            insertions = number;
        } else if kind.starts_with("deletion") {
            deletions = number;
        }
    }
    (files, insertions, deletions)
}

/// `git log -1 --format=%ct`: the commit time in seconds.
pub fn commit_time(output: &str) -> Option<f64> {
    crate::double(output.trim())
}

/// "now", "12m", "3h", "5d", "8w": an age at a glance.
pub fn age(date: f64, now: f64) -> String {
    let seconds = (now - date).max(0.0);
    if seconds < 60.0 {
        "now".to_owned()
    } else if seconds < 3600.0 {
        format!("{}m", (seconds / 60.0) as i64)
    } else if seconds < 86_400.0 {
        format!("{}h", (seconds / 3600.0) as i64)
    } else if seconds < 14.0 * 86_400.0 {
        format!("{}d", (seconds / 86_400.0) as i64)
    } else {
        format!("{}w", (seconds / (7.0 * 86_400.0)) as i64)
    }
}

impl WorktreeStatus {
    pub fn is_dirty(&self) -> bool {
        self.files > 0
    }

    /// The row's line: "↑3 ↓5 · +12 −4 · 2h". What is unknown is left out;
    /// level with the base, "level with main".
    pub fn summary(&self, now: f64) -> String {
        let mut parts = Vec::new();
        if let (Some(ahead), Some(behind)) = (self.ahead, self.behind) {
            if ahead == 0 && behind == 0 {
                parts.push(format!("level with {}", short_base(self.base.as_deref())));
            } else {
                let counts: Vec<String> = [
                    (ahead > 0).then(|| format!("↑{ahead}")),
                    (behind > 0).then(|| format!("↓{behind}")),
                ]
                .into_iter()
                .flatten()
                .collect();
                parts.push(counts.join(" "));
            }
        }
        if self.is_dirty() {
            parts.push(format!("+{} −{}", self.insertions, self.deletions));
        }
        if let Some(last) = self.last_commit {
            parts.push(age(last, now));
        }
        parts.join(" · ")
    }

    /// The same in words, for its tooltip.
    pub fn help(&self, now: f64) -> String {
        let mut lines = Vec::new();
        if let (Some(ahead), Some(behind), Some(base)) = (self.ahead, self.behind, &self.base) {
            lines.push(format!(
                "{ahead} commit{} ahead of {base}, {behind} behind",
                if ahead == 1 { "" } else { "s" }
            ));
        }
        lines.push(if self.is_dirty() {
            format!(
                "{} file{} changed, not committed: +{} −{}",
                self.files,
                if self.files == 1 { "" } else { "s" },
                self.insertions,
                self.deletions
            )
        } else {
            "Nothing uncommitted".to_owned()
        });
        if let Some(last) = self.last_commit {
            lines.push(format!("Last commit {} ago", age(last, now)));
        }
        lines.join("\n")
    }
}

/// Why a worktree is listed first: what needs the person, worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Attention {
    /// Its agent asks something.
    AgentWaiting = 0,
    /// Its pull request's checks failed.
    ChecksFailed = 1,
    /// A reviewer asked for changes.
    ChangesRequested = 2,
    None = 9,
}

impl Attention {
    pub fn said(self) -> Option<&'static str> {
        match self {
            Attention::AgentWaiting => Some("agent waiting"),
            Attention::ChecksFailed => Some("checks failed"),
            Attention::ChangesRequested => Some("changes requested"),
            Attention::None => None,
        }
    }

    /// The worktrees in the order the section lists them: what needs the
    /// person first, worst first; the rest as git lists them.
    pub fn ordered<T: Clone>(items: &[T], attention: impl Fn(&T) -> Attention) -> Vec<T> {
        let mut items = items.to_vec();
        items.sort_by_key(|it| attention(it));
        items
    }
}
