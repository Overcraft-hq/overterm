//! One task given to two or three agents at once, each in a worktree of its own, and then
//! compared: one is kept. Nothing is removed by that. The others are wound down as any
//! worktree is, each asked about.

use std::fs;
use std::path::Path;

use jiff::{SignedDuration, Timestamp};
use overterm_activity::agent::Agent;
use overterm_git::program::Git;
use overterm_git::status::{Kind, numstat, porcelain};
use overterm_platform::process::Cancel;

use crate::board::{Column, Row};
use crate::task::Task;

/// Each one's branch, `feat/x-claude`, in their order.
pub fn branches(branch: &str, agents: &[Agent]) -> Vec<(Agent, String)> {
    agents.iter().map(|agent| (*agent, format!("{branch}-{}", agent.command()))).collect()
}

/// What was typed for it.
pub fn stem(branch: &str, agent: Option<Agent>) -> &str {
    let own = agent.and_then(|agent| branch.strip_suffix(agent.command())?.strip_suffix('-'));
    own.unwrap_or(branch)
}

/// Why these can't be tried.
pub fn problem(agents: &[Agent]) -> Option<&'static str> {
    let is_twice = |(at, agent): (usize, &Agent)| agents[..at].contains(agent);
    if agents.iter().enumerate().any(is_twice) {
        Some("Each agent only once.")
    } else if agents.len() < 2 {
        Some("Pick two or three agents to compare.")
    } else if agents.len() > 3 {
        Some("Three agents at most.")
    } else {
        None
    }
}

/// What it changed since its base.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Changed {
    pub files: usize,
    pub added: u64,
    pub removed: u64,
}

impl Changed {
    /// Committed or not, and the files that git doesn't know. None: it can't be read. It
    /// takes its thread until it is done.
    pub fn read(git: &Git, worktree: &Path, base: &str) -> Option<Self> {
        let ask = |arguments: &[&str]| {
            let said = git.run(worktree, arguments, &Cancel::new()).ok()?;
            (!said.cut).then_some(said.text)
        };
        if base.is_empty() || base.starts_with('-') {
            return None;
        }
        let since = ask(&["merge-base", "HEAD", base])?;
        let counts = numstat(&ask(&["diff", "--numstat", "-z", "-M", since.trim()])?);
        let status = ask(&["status", "--porcelain=v1", "-z", "--untracked-files=all"])?;
        let mut all = Self { files: counts.len(), ..Self::default() };
        for (added, removed) in counts.values().map(|it| (it.0, it.1)) {
            all.added += added.and_then(|it| u64::try_from(it).ok()).unwrap_or_default();
            all.removed += removed.and_then(|it| u64::try_from(it).ok()).unwrap_or_default();
        }
        let new = porcelain(&status).into_iter();
        for file in new.filter(|it| it.kind == Kind::Untracked && !counts.contains_key(&it.path)) {
            all.files += 1;
            all.added += lines(&worktree.join(&file.path)).unwrap_or_default();
        }
        Some(all)
    }
}

/// Of a small file of text.
fn lines(file: &Path) -> Option<u64> {
    const MOST: u64 = 1 << 20;
    const LOOKS: usize = 8192;
    let about = fs::symlink_metadata(file).ok()?;
    if !about.is_file() || about.len() > MOST {
        return None;
    }
    let text = fs::read(file).ok()?;
    if text[..text.len().min(LOOKS)].contains(&0) {
        return None;
    }
    let ends = text.iter().filter(|it| **it == b'\n').count() as u64;
    Some(ends + u64::from(!text.is_empty() && !text.ends_with(b"\n")))
}

/// What it cost, by its agent's own log.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cost {
    /// That agent's isn't read.
    NotRead,
    NotFound,
    Read {
        /// None: no price is known for one of its models.
        dollars: Option<f64>,
        tokens: u64,
        /// The log's last line.
        last: Option<Timestamp>,
    },
}

/// One of them, with what was read of it so far.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tried<'a> {
    pub task: &'a Task,
    pub column: Column,
    pub tabs: usize,
    pub changed: Option<Changed>,
    pub cost: Option<Cost>,
    /// Files that would go with its worktree.
    pub uncommitted: Option<usize>,
}

/// Those of one comparison among the board's rows, in the order in which they were begun.
pub fn tried<'a, I>(comparison: &str, rows: &[Row<'a, I>]) -> Vec<Tried<'a>> {
    let is_of = |task: &&Task| task.comparison.as_deref() == Some(comparison);
    let one = |row: &Row<'a, I>| {
        let task = row.task.filter(is_of)?;
        let (column, tabs) = (row.column, row.tabs);
        Some(Tried { task, column, tabs, changed: None, cost: None, uncommitted: None })
    };
    let mut all: Vec<Tried<'a>> = rows.iter().filter_map(one).collect();
    all.sort_by_key(|it| it.task.created);
    all
}

impl Tried<'_> {
    pub fn state(&self) -> &'static str {
        match self.column {
            Column::NeedsYou => "Needs you",
            Column::Working => "Working",
            Column::InReview => "In review",
            Column::Open => "Idle",
            Column::NoTab => "No tab",
            Column::Done => "Done",
            Column::Archived => "Archived",
        }
    }

    /// How long it has been at it: until now, or until the last word of one that is idle.
    pub fn took(&self, now: Timestamp) -> SignedDuration {
        let end = match self.cost {
            Some(Cost::Read { last: Some(last), .. }) if self.column != Column::Working => {
                last.clamp(self.task.created.min(now), now)
            }
            _ => now,
        };
        end.duration_since(self.task.created).max(SignedDuration::ZERO)
    }

    /// `3 files +40 −12`
    pub fn changes(&self) -> String {
        let Some(Changed { files, added, removed }) = self.changed else {
            return "changes not read".to_owned();
        };
        if files == 0 {
            let base = Some(self.task.base.as_str()).filter(|base| !base.is_empty());
            return format!("no changes since {}", base.unwrap_or("its base"));
        }
        format!("{} +{added} −{removed}", count(files, "file"))
    }

    /// `$1.20 · 340k tokens (estimate)`
    pub fn cost(&self) -> String {
        match self.cost {
            None => "cost not read yet".to_owned(),
            Some(Cost::NotRead) => "cost not read".to_owned(),
            Some(Cost::NotFound) => "no log found".to_owned(),
            Some(Cost::Read { dollars, tokens, .. }) => {
                let tokens = if tokens >= 1000 {
                    format!("{}k tokens", tokens / 1000)
                } else {
                    format!("{tokens} tokens")
                };
                dollars.map_or(tokens.clone(), |it| format!("${it:.2} · {tokens} (estimate)"))
            }
        }
    }

    /// What is next for one that isn't the one that was kept.
    pub fn wind_down(&self) -> String {
        match (self.tabs, self.uncommitted) {
            (1, _) => "Close its tab first: a shell would be left in a deleted folder.".to_owned(),
            (tabs @ 2.., _) => format!("Close its {tabs} tabs first."),
            (0, Some(files @ 1..)) => format!(
                "{} not committed go with it — asked again, with Force. Its branch is kept.",
                count(files, "file")
            ),
            (0, _) => "Its branch is kept.".to_owned(),
        }
    }
}

/// `2 h 5 min`
pub fn duration(it: SignedDuration) -> String {
    let (hours, minutes) = (it.as_hours(), it.as_mins() % 60);
    match (hours, minutes) {
        (0, ..1) => "under a minute".to_owned(),
        (0, _) => format!("{minutes} min"),
        (_, 0) => format!("{hours} h"),
        _ => format!("{hours} h {minutes} min"),
    }
}

/// The question before one is kept, and under it what becomes of the others: nothing yet.
pub fn keeping(kept: &Path, all: &[Tried<'_>]) -> Option<(String, String)> {
    let one = all.iter().find(|it| it.task.worktree == kept)?.task;
    let whose = one.agent.map(|agent| format!("{}’s ", agent.name())).unwrap_or_default();
    let mut said = "Nothing is removed by this answer. The others are offered for removal next, \
                    each asked on its own, as Remove Worktree… asks; their branches are kept:"
        .to_owned();
    for other in all.iter().filter(|it| it.task.worktree != kept) {
        let agent = other.task.agent.map(|agent| format!("{}: ", agent.name()));
        said += &format!("\n• {}{}", agent.unwrap_or_default(), other.task.branch);
        if let Some(files @ 1..) = other.uncommitted {
            said += &format!(" — {} not committed", count(files, "file"));
        }
        match other.tabs {
            0 => {}
            1 => said += ", a tab open",
            tabs => said += &format!(", {tabs} tabs open"),
        }
    }
    Some((format!("Keep {whose}{}?", one.branch), said))
}

/// `1 file`, `3 files`
pub(crate) fn count(number: usize, what: &str) -> String {
    if number == 1 { format!("1 {what}") } else { format!("{number} {what}s") }
}
