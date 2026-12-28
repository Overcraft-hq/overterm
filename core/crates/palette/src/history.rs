//! What this machine has run (Swift's `CommandHistory`, `HistoryEntry`,
//! `HistoryFilter`): kept newest first, one entry a command, never one that
//! carries a secret; ranked for ⌘K, browsed in the History list. Times are
//! seconds since 1970; the file is the caller's.

use std::collections::HashSet;
use std::sync::LazyLock;

use overterm_search::fuzzy_score;
use regex::Regex;

/// Past this the oldest go: weeks of commands, few enough to rank in a key.
pub const LIMIT: usize = 2000;

/// A command run, and how it went.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryEntry {
    pub command: String,
    /// Where it ran, for "this folder first".
    pub folder: Option<String>,
    pub exit: Option<i64>,
    pub seconds: Option<f64>,
    pub last_run: f64,
    pub runs: i64,
}

impl HistoryEntry {
    pub fn failed(&self) -> bool {
        self.exit.unwrap_or(0) != 0
    }

    /// "2 h ago", "yesterday": coarse, as a stashed group's.
    pub fn ago(&self, now: f64) -> String {
        let seconds = (now - self.last_run) as i64;
        if seconds < 60 {
            "just now".to_owned()
        } else if seconds < 3600 {
            format!("{} m ago", seconds / 60)
        } else if seconds < 86_400 {
            format!("{} h ago", seconds / 3600)
        } else if seconds < 172_800 {
            "yesterday".to_owned()
        } else {
            format!("{} days ago", seconds / 86_400)
        }
    }

    /// "exit 0 · 48 s", for the detail.
    pub fn outcome(&self) -> String {
        let mut parts = Vec::new();
        if let Some(exit) = self.exit {
            parts.push(format!("exit {exit}"));
        }
        if let Some(seconds) = self.seconds {
            parts.push(if seconds < 10.0 {
                format!("{seconds:.1} s")
            } else {
                format!("{} s", seconds.round() as i64)
            });
        }
        parts.join(" · ")
    }

    /// "1.2 s", "48 s", "3 min", "2 h"; none when nobody timed it.
    pub fn duration(&self) -> Option<String> {
        let seconds = self.seconds.filter(|it| *it >= 0.0)?;
        Some(if seconds < 10.0 {
            format!("{seconds:.1} s")
        } else if seconds < 60.0 {
            format!("{} s", seconds.round() as i64)
        } else if seconds < 3600.0 {
            format!("{} min", (seconds / 60.0).round() as i64)
        } else {
            format!("{} h", (seconds / 3600.0).round() as i64)
        })
    }
}

/// What the History list narrows to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryFilter {
    pub text: String,
    pub failed_only: bool,
    /// On by default: the same command means something else elsewhere.
    pub this_checkout: bool,
}

impl Default for HistoryFilter {
    fn default() -> Self {
        HistoryFilter { text: String::new(), failed_only: false, this_checkout: true }
    }
}

/// `entries` with a command that finished: the same command again is the
/// same entry, moved to the front with its new outcome. None typed with a
/// space first (the shells' way to keep a line out), nor one carrying a
/// secret; the caller leaves out what the ledger says is a prompt.
pub fn record(
    entries: &[HistoryEntry],
    command: &str,
    folder: Option<&str>,
    exit: Option<i64>,
    seconds: Option<f64>,
    now: f64,
) -> Option<Vec<HistoryEntry>> {
    if command.starts_with(' ') {
        return None;
    }
    let command = command.trim();
    if command.is_empty() || carries_secret(command) {
        return None;
    }
    let runs = entries.iter().find(|it| it.command == command).map_or(0, |it| it.runs) + 1;
    let mut next: Vec<HistoryEntry> =
        entries.iter().filter(|it| it.command != command).cloned().collect();
    let entry = HistoryEntry {
        command: command.to_owned(),
        folder: folder.map(str::to_owned),
        exit,
        seconds,
        last_run: now,
        runs,
    };
    next.insert(0, entry);
    next.truncate(LIMIT);
    Some(next)
}

static SECRET_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(authorization|cookie|x-api-key|api-key|private-token)\s*:")
        .expect("a pattern")
});

/// Whether `command` holds a secret the shared rules find: a flag's or an
/// assignment's value, a URL's password, a token, a header with a secret's
/// name. Such a line is never kept.
pub fn carries_secret(command: &str) -> bool {
    let words = overterm_command_line::words(command);
    overterm_masking::arguments::mask_arguments(&words) != words
        || overterm_masking::names::mask_urls(command) != command
        || overterm_masking::scrub(command) != command
        || SECRET_HEADER.is_match(command)
}

/// What ⌘K shows for a query: this folder first, then recency in whole
/// hours, then how often.
pub fn rank(
    entries: &[HistoryEntry],
    query: &str,
    folder: Option<&str>,
    now: f64,
    limit: usize,
) -> Vec<HistoryEntry> {
    let mut scored: Vec<(&HistoryEntry, i64)> = entries
        .iter()
        .filter_map(|entry| {
            let mut score = fuzzy_score(query, &entry.command)?;
            if let (Some(folder), Some(its)) = (folder, entry.folder.as_deref()) {
                if its == folder {
                    score += 4000;
                } else if folder.starts_with(its) || its.starts_with(folder) {
                    score += 1500;
                }
            }
            let hours = (((now - entry.last_run) / 3600.0) as i64).max(0);
            score += (600 - hours * 4).max(0);
            score += entry.runs.min(20) * 10;
            Some((entry, score))
        })
        .collect();
    scored.sort_by_key(|it| std::cmp::Reverse(it.1));
    scored.into_iter().take(limit).map(|(it, _)| it.clone()).collect()
}

/// The History list: what `filter` lets through, newest first, ties in the
/// order kept. `checkout` is what "this checkout" means; with none, that
/// filter lets everything through.
pub fn browse(
    entries: &[HistoryEntry],
    filter: &HistoryFilter,
    checkout: Option<&str>,
) -> Vec<HistoryEntry> {
    let text = filter.text.to_lowercase();
    let words: Vec<&str> = text.split(' ').filter(|it| !it.is_empty()).collect();
    let mut kept: Vec<(usize, &HistoryEntry)> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            if filter.failed_only && !entry.failed() {
                return false;
            }
            if filter.this_checkout
                && let Some(checkout) = checkout
                && !is_inside(entry.folder.as_deref(), checkout)
            {
                return false;
            }
            let command = entry.command.to_lowercase();
            words.iter().all(|word| command.contains(word))
        })
        .collect();
    kept.sort_by(|a, b| b.1.last_run.total_cmp(&a.1.last_run).then(a.0.cmp(&b.0)));
    kept.into_iter().map(|(_, it)| it.clone()).collect()
}

/// Whether `folder` is `checkout` or below it, by whole parts: `/a/app-2`
/// isn't inside `/a/app`. No folder is inside nothing.
pub fn is_inside(folder: Option<&str>, checkout: &str) -> bool {
    let Some(folder) = folder else { return false };
    let root = match checkout.strip_suffix('/') {
        Some(root) if checkout.chars().count() > 1 => root,
        _ => checkout,
    };
    let below = if root == "/" { "/".to_owned() } else { format!("{root}/") };
    folder == root || folder.starts_with(&below)
}

/// `: 1699999999:0;git status`, zsh's extended form, as the command.
pub fn unextended(line: &str) -> &str {
    let line = crate::trim_spaces(line);
    match line.strip_prefix(':').and(line.split_once(';')) {
        Some((_, command)) => crate::trim_spaces(command),
        None => line,
    }
}

/// The shell's own history file's text, once, so ⌘K is of use before
/// anything ran here: newest first, each command once, none too long or
/// carrying a secret. No folders, no exits: the file has none.
pub fn from_shell_history(text: &str, now: f64, limit: usize) -> Vec<HistoryEntry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in text.split('\n').rev() {
        let command = unextended(line);
        if command.is_empty()
            || command.chars().count() >= 400
            || carries_secret(command)
            || !seen.insert(command.to_owned())
        {
            continue;
        }
        out.push(HistoryEntry {
            command: command.to_owned(),
            folder: None,
            exit: None,
            seconds: None,
            last_run: now,
            runs: 1,
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}
