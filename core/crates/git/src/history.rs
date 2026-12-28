//! An earlier commit of the current branch edited without a terminal
//! (Swift's `OvergitHistoryEdit`), by `git rebase -i` over a todo written
//! here and handed to git as its sequence editor; and the way back from the
//! last thing Overgit did to HEAD or a branch (`OvergitUndo`,
//! `ReflogEntry`), in memory only.

use std::collections::HashMap;

use crate::log::Commit;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryEdit {
    /// A new message, asked for.
    Reword,
    /// Into its parent, both messages kept, the parent's first.
    SquashIntoParent,
    /// Into `into` (an older commit of the branch), that commit's message kept.
    Fixup { into: String },
    /// Out of the branch.
    Drop,
}

fn seven(sha: &str) -> String {
    sha.chars().take(7).collect()
}

fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

impl HistoryEdit {
    /// The menu's words.
    pub fn title(&self, commit: &Commit) -> String {
        match self {
            HistoryEdit::Reword => format!("Reword {}", commit.short),
            HistoryEdit::SquashIntoParent => format!("Squash {} into its parent", commit.short),
            HistoryEdit::Fixup { into } => format!("Fix up {} into {}", commit.short, seven(into)),
            HistoryEdit::Drop => format!("Drop {}", commit.short),
        }
    }

    /// The oldest commit the edit changes: the rebase starts at its parent.
    pub fn oldest(&self, commit: &Commit) -> Option<String> {
        match self {
            HistoryEdit::Reword | HistoryEdit::Drop => Some(commit.sha.clone()),
            HistoryEdit::SquashIntoParent => commit.parents.first().cloned(),
            HistoryEdit::Fixup { into } => Some(into.clone()),
        }
    }

    /// The todo: `commits` oldest first (from [`linear`]); none when the
    /// commit (or the one to fix up into) isn't among them, or the edit
    /// can't be done there.
    pub fn todo(&self, commit: &str, commits: &[String], amend: Option<&str>) -> Option<String> {
        let index = commits.iter().position(|it| it == commit)?;
        let mut lines: Vec<String> = commits.iter().map(|it| format!("pick {it}")).collect();
        match self {
            HistoryEdit::Reword => lines.insert(index + 1, format!("exec {}", amend?)),
            HistoryEdit::Drop => lines[index] = format!("drop {commit}"),
            HistoryEdit::SquashIntoParent => {
                if index == 0 {
                    return None;
                }
                let amend = amend?;
                lines[index] = format!("fixup {commit}");
                lines.insert(index + 1, format!("exec {amend}"));
            }
            HistoryEdit::Fixup { into } => {
                let target = commits.iter().position(|it| it == into).filter(|it| *it < index)?;
                lines.remove(index);
                lines.insert(target + 1, format!("fixup {commit}"));
            }
        }
        Some(lines.join("\n") + "\n")
    }

    /// What it always asks first: the commits made again after it, and how
    /// many of those a remote already has.
    pub fn question(
        &self,
        commit: &Commit,
        branch: &str,
        rewritten: i64,
        pushed: i64,
    ) -> (String, String) {
        let short = &commit.short;
        let what = match self {
            HistoryEdit::Reword => format!("Reword {short} on {branch}?"),
            HistoryEdit::SquashIntoParent => format!("Squash {short} into its parent on {branch}?"),
            HistoryEdit::Fixup { into } => {
                format!("Fix up {short} into {} on {branch}?", seven(into))
            }
            HistoryEdit::Drop => format!("Drop {short} from {branch}?"),
        };
        let mut detail = match self {
            HistoryEdit::Reword => "Only its message changes.".to_owned(),
            HistoryEdit::SquashIntoParent => {
                "The two become one commit with both messages.".to_owned()
            }
            HistoryEdit::Fixup { .. } => {
                "Its changes join that commit, which keeps its own message.".to_owned()
            }
            HistoryEdit::Drop => format!("Its changes leave the branch (“{}”).", commit.subject),
        };
        let commits = if rewritten == 1 {
            "1 commit is".to_owned()
        } else {
            format!("{rewritten} commits are")
        };
        detail += &format!(
            " {commits} made again as new ones; changes in the files are put aside and back."
        );
        if pushed > 0 {
            let them = if pushed == 1 {
                "1 of them is".to_owned()
            } else {
                format!("{pushed} of them are")
            };
            detail += &format!(
                "\n\n{them} already on a remote: pushing after needs --force, and anyone who has them is left with the old ones."
            );
        }
        (what, detail)
    }
}

/// The commits from `base` (excluded; none: from the root) to HEAD, oldest
/// first, each with its parents.
pub fn range_arguments(base: Option<&str>) -> Vec<String> {
    let range = base.map_or_else(|| "HEAD".to_owned(), |it| format!("{it}..HEAD"));
    vec![
        "rev-list".to_owned(),
        "--reverse".to_owned(),
        "--topo-order".to_owned(),
        "--parents".to_owned(),
        range,
    ]
}

/// Those of them no remote branch has.
pub fn unpushed_arguments(base: Option<&str>) -> Vec<String> {
    let mut words = vec!["rev-list".to_owned(), "--count".to_owned(), "HEAD".to_owned()];
    words.extend(base.map(|it| format!("^{it}")));
    words.extend(["--not".to_owned(), "--remotes".to_owned()]);
    words
}

/// A commit's parent, or nothing for a root commit.
pub fn parent_arguments(sha: &str) -> Vec<String> {
    ["rev-list", "--parents", "-n", "1", sha].map(str::to_owned).to_vec()
}

/// A commit's whole message.
pub fn message_arguments(sha: &str) -> Vec<String> {
    ["log", "-1", "--format=%B", sha].map(str::to_owned).to_vec()
}

/// rev-list's `sha parent…` lines → the shas, or none when one is a merge:
/// a todo of picks would flatten it.
pub fn linear(output: &str) -> Option<Vec<String>> {
    let mut shas = Vec::new();
    for line in output.split('\n').filter(|it| !it.is_empty()) {
        let words: Vec<&str> = line.split(' ').filter(|it| !it.is_empty()).collect();
        let Some(sha) = words.first() else { continue };
        if words.len() > 2 {
            return None;
        }
        shas.push((*sha).to_owned());
    }
    Some(shas)
}

/// The rebase, from `base` or the root; `--autostash` so changes in the
/// files neither stop it nor are lost.
pub fn rebase_arguments(base: Option<&str>) -> Vec<String> {
    let mut words: Vec<String> =
        ["rebase", "--interactive", "--autostash", "--no-autosquash"].map(str::to_owned).to_vec();
    words.push(base.map_or_else(|| "--root".to_owned(), str::to_owned));
    words
}

/// The environment the rebase runs with: the todo copied over git's own,
/// and no editor for anything else.
pub fn environment(todo: &str) -> Vec<(String, String)> {
    vec![
        ("GIT_EDITOR".to_owned(), "true".to_owned()),
        ("GIT_SEQUENCE_EDITOR".to_owned(), format!("cp {}", shell_quoted(todo))),
    ]
}

/// The amend a reword or squash runs right after its commit.
pub fn amend_command(message_file: &str) -> String {
    format!("git commit --amend --allow-empty --cleanup=strip -F {}", shell_quoted(message_file))
}

/// A squash's message: the parent's, then the commit's.
pub fn squashed_message(parent: &str, commit: &str) -> String {
    [parent, commit]
        .iter()
        .map(|it| it.trim())
        .filter(|it| !it.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
        + "\n"
}

/// The current branch's commits among those loaded, newest first: from
/// HEAD's row along first parents. Empty when HEAD isn't loaded.
pub fn branch_line(commits: &[Commit]) -> Vec<Commit> {
    let Some(mut current) =
        commits.iter().find(|it| it.refs.iter().any(|reference| reference.head))
    else {
        return Vec::new();
    };
    let mut by_sha: HashMap<&str, &Commit> = HashMap::new();
    for commit in commits {
        by_sha.entry(commit.sha.as_str()).or_insert(commit);
    }
    let mut line = vec![current.clone()];
    while line.len() < commits.len() {
        let Some(next) = current.parents.first().and_then(|it| by_sha.get(it.as_str())) else {
            break;
        };
        line.push((*next).clone());
        current = next;
    }
    line
}

/// What was moved, deleted or dropped, and how it is put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoKind {
    /// `branch` (none: detached) moved from `from` to `to`.
    Moved {
        branch: Option<String>,
        from: String,
        to: String,
    },
    DeletedBranch {
        name: String,
        sha: String,
    },
    DroppedStash {
        sha: String,
        message: String,
    },
}

/// The way back from the last thing Overgit did; one at a time, the newest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undo {
    pub kind: UndoKind,
    /// What was done, as the overview's row says it.
    pub what: String,
}

/// The SHA HEAD names.
pub const HEAD_ARGUMENTS: [&str; 4] = ["rev-parse", "--verify", "-q", "HEAD"];

impl Undo {
    pub fn title(&self) -> String {
        format!("Undo {}", self.what)
    }

    /// Whether it can still be undone: the branch where the command left it.
    pub fn still_applies(&self, branch: Option<&str>, head: Option<&str>) -> bool {
        match &self.kind {
            UndoKind::Moved { branch: moved, to, .. } => {
                moved.as_deref() == branch && head == Some(to.as_str())
            }
            UndoKind::DeletedBranch { .. } | UndoKind::DroppedStash { .. } => true,
        }
    }

    /// The git command that undoes it; a move is `reset --keep`.
    pub fn arguments(&self) -> Vec<String> {
        match &self.kind {
            UndoKind::Moved { from, .. } => {
                vec!["reset".to_owned(), "--keep".to_owned(), from.clone()]
            }
            UndoKind::DeletedBranch { name, sha } => {
                vec!["branch".to_owned(), name.clone(), sha.clone()]
            }
            UndoKind::DroppedStash { sha, message } => {
                vec![
                    "stash".to_owned(),
                    "store".to_owned(),
                    "-m".to_owned(),
                    message.clone(),
                    sha.clone(),
                ]
            }
        }
    }

    /// What the question says before a move is undone.
    pub fn question(&self, branch: Option<&str>) -> (String, String) {
        let name = branch.unwrap_or("HEAD");
        let UndoKind::Moved { from, .. } = &self.kind else { return (self.title(), String::new()) };
        (
            format!("{} on {name}?", self.title()),
            format!(
                "{name} goes back to {}, where it was before. Uncommitted changes are kept; git refuses if one of them would be lost.\n\nEquals: git {}",
                seven(from),
                self.arguments().join(" ")
            ),
        )
    }
}

/// What moved HEAD, for an undo's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moving {
    Pull,
    Merge(String),
    Rebase(String),
    CherryPick(String),
    Revert(String),
    Reset(String),
    ResetHere(String),
    EditHistory(String),
    Continue,
}

impl Moving {
    /// The one-line name: "Reset to abc1234". Commits by their short hash.
    pub fn what(&self) -> String {
        match self {
            Moving::Pull => "Pull".to_owned(),
            Moving::Merge(reference) => format!("Merge of {reference}"),
            Moving::Rebase(onto) => format!("Rebase onto {onto}"),
            Moving::CherryPick(short) => format!("Cherry-Pick of {short}"),
            Moving::Revert(short) => format!("Revert of {short}"),
            Moving::Reset(short) => format!("Reset to {short}"),
            Moving::ResetHere(sha) => format!("Reset to {}", seven(sha)),
            Moving::EditHistory(short) => format!("Edit of {short}"),
            Moving::Continue => "Continue".to_owned(),
        }
    }
}

/// One line of HEAD's reflog: where HEAD was, and what moved it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReflogEntry {
    pub sha: String,
    pub short: String,
    /// `HEAD@{3}`.
    pub selector: String,
    /// git's own words: `reset: moving to HEAD~1`.
    pub subject: String,
    pub relative: String,
}

pub fn reflog_arguments(limit: usize) -> Vec<String> {
    vec![
        "reflog".to_owned(),
        "show".to_owned(),
        "-n".to_owned(),
        limit.to_string(),
        "--format=%H%x00%h%x00%gd%x00%gs%x00%cr".to_owned(),
        "HEAD".to_owned(),
        "--".to_owned(),
    ]
}

pub fn reflog(output: &str) -> Vec<ReflogEntry> {
    output
        .split('\n')
        .filter(|it| !it.is_empty())
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\0').collect();
            if fields.len() < 5 || fields[0].chars().count() < 7 {
                return None;
            }
            Some(ReflogEntry {
                sha: fields[0].to_owned(),
                short: fields[1].to_owned(),
                selector: fields[2].to_owned(),
                subject: fields[3].to_owned(),
                relative: fields[4].to_owned(),
            })
        })
        .collect()
}
