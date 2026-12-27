//! What a git row says to a screen reader (Swift's `GitRowSpeech`):
//! Overgit's, the changes pane's, the Pull Request pane's and the review's.
//! The name first, then what its marks and icons only show.

use overterm_git::branch_tree::BranchNode;
use overterm_git::stash::Stash;
use overterm_git::status::{ChangedFile, Kind};

use crate::pull_request::{Check, CheckState, Overall, State, Summary};

/// What a file's letter means.
pub fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Modified => "modified",
        Kind::Added => "added",
        Kind::Deleted => "deleted",
        Kind::Renamed => "renamed",
        Kind::Untracked => "untracked",
        Kind::Conflicted => "conflicted",
        Kind::TypeChanged => "type changed",
    }
}

/// The stage box's state, as a checkbox's value is said.
pub fn stage(file: &ChangedFile) -> &'static str {
    match (file.staged, file.unstaged) {
        (false, _) => "not staged",
        (true, true) => "partly staged",
        (true, false) => "staged",
    }
}

/// Lines added and removed, in words: "3 lines added, 1 removed".
pub fn counts(added: Option<i64>, removed: Option<i64>) -> Option<String> {
    let (added, removed) = (added?, removed?);
    Some(format!("{added} {} added, {removed} removed", if added == 1 { "line" } else { "lines" }))
}

/// `NSString`'s last path component and the folder before it.
fn name_and_folder(path: &str) -> (String, String) {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() {
            (String::new(), String::new())
        } else {
            ("/".to_owned(), "/".to_owned())
        };
    }
    match trimmed.rfind('/') {
        Some(0) => (trimmed[1..].to_owned(), "/".to_owned()),
        Some(at) => (trimmed[at + 1..].to_owned(), trimmed[..at].trim_end_matches('/').to_owned()),
        None => (trimmed.to_owned(), String::new()),
    }
}

/// A changed file: its name, what happened, its folder, renamed from where,
/// its counts.
pub fn file(file: &ChangedFile) -> String {
    let (name, folder) = name_and_folder(&file.path);
    let mut parts = vec![name, kind(file.kind).to_owned()];
    if !folder.is_empty() {
        parts.push(format!("in {folder}"));
    }
    if file.kind == Kind::Renamed
        && let Some(original) = &file.original
    {
        parts.push(format!("from {original}"));
    }
    parts.extend(counts(file.added, file.removed));
    parts.join(", ")
}

/// A conflicted file and what each side did.
pub fn conflict(file: &ChangedFile, detail: &str) -> String {
    let (name, folder) = name_and_folder(&file.path);
    let mut parts = vec![name, "conflicted".to_owned()];
    if !folder.is_empty() {
        parts.push(format!("in {folder}"));
    }
    if !detail.is_empty() {
        parts.push(detail.to_owned());
    }
    parts.join(", ")
}

/// A branch row, or the folder a `/` makes.
pub fn branch(node: &BranchNode, is_current: bool, is_open: bool) -> String {
    let Some(branch) = &node.branch else {
        let count = if node.count == 1 {
            "1 branch".to_owned()
        } else {
            format!("{} branches", node.count)
        };
        return format!(
            "{}, folder of {count}, {}",
            node.name,
            if is_open { "open" } else { "closed" }
        );
    };
    let mut parts = vec![node.name.clone()];
    if is_current {
        parts.push("checked out".to_owned());
    }
    if branch.remote {
        parts.push("remote branch".to_owned());
    }
    if branch.ahead > 0 {
        parts.push(format!("{} ahead", branch.ahead));
    }
    if branch.behind > 0 {
        parts.push(format!("{} behind", branch.behind));
    }
    if branch.gone {
        parts.push("its upstream is gone".to_owned());
    }
    parts.join(", ")
}

/// CI in words, as the glyph beside it shows it.
pub fn checks(overall: Overall) -> Option<&'static str> {
    match overall {
        Overall::Passing => Some("checks passing"),
        Overall::Failing => Some("checks failing"),
        Overall::Pending => Some("checks running"),
        Overall::None => None,
    }
}

/// One check's state, as its glyph shows it.
pub fn check(state: CheckState) -> &'static str {
    match state {
        CheckState::Success => "passed",
        CheckState::Failure => "failed",
        CheckState::Pending => "running",
        CheckState::Skipped => "skipped",
    }
}

pub fn state(state: State) -> &'static str {
    state.name()
}

/// A pull request row: number, title, branch, its state unless open, this
/// checkout's, the marks beside it (their tooltips), CI.
pub fn pull_request(pr: &Summary, is_current: bool, marks: &[String]) -> String {
    let mut parts =
        vec![format!("Pull request {}, {}", pr.number, pr.title), format!("branch {}", pr.branch)];
    if pr.state != State::Open {
        parts.push(state(pr.state).to_owned());
    }
    if is_current {
        parts.push("this checkout's".to_owned());
    }
    for mark in marks {
        let mut characters = mark.chars();
        let first: String =
            characters.next().map(|it| it.to_lowercase().collect()).unwrap_or_default();
        parts.push(first + characters.as_str());
    }
    parts.extend(checks(pr.checks.overall()).map(str::to_owned));
    parts.join(", ")
}

/// A stash row.
pub fn stash(stash: &Stash) -> String {
    format!("{}, {}, {}", stash.subject, stash.reference, stash.relative)
}

/// A check row in the Pull Request pane.
pub fn check_row(item: &Check) -> String {
    [Some(item.name.clone()), item.workflow.clone(), Some(check(item.state).to_owned())]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
}
