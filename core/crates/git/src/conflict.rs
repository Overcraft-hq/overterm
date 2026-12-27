//! A merge's conflicts, as git leaves them (Swift's `MergeConflict`,
//! `ConflictMarkers`, `MergeConflictList`, `ConflictProgress`,
//! `ConflictBrief`, `WorktreeConflicts`): what each side did to a path, the
//! markers left in a file, the paths `MERGE_MSG` lists, the Conflicts group's
//! words, what the checkout's agent is told, and whether two branches would
//! conflict at all. The markers' own places in a text being edited are
//! `overterm_text::MergeConflict`'s.

use std::collections::{BTreeSet, HashSet};

use crate::order;
use crate::state::InProgress;
use crate::status::ChangedFile;

/// Which side's version is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Ours,
    Theirs,
}

/// One conflicted path of an operation that stopped, by status's XY: X is
/// ours (HEAD), Y theirs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConflict {
    pub code: String,
}

impl MergeConflict {
    /// None unless `code` is two letters.
    pub fn new(code: Option<&str>) -> Option<MergeConflict> {
        code.filter(|it| it.chars().count() == 2).map(|it| MergeConflict { code: it.to_owned() })
    }

    pub fn of(file: &ChangedFile) -> Option<MergeConflict> {
        MergeConflict::new(file.unmerged.as_deref())
    }

    /// Ours has no version: we deleted it, both did, or only they added it.
    pub fn ours_missing(&self) -> bool {
        matches!(self.code.as_str(), "DU" | "DD" | "UA")
    }

    /// Theirs has none: they deleted it, both did, or only we added it.
    pub fn theirs_missing(&self) -> bool {
        matches!(self.code.as_str(), "UD" | "DD" | "AU")
    }

    /// Both sides have a version: the file carries markers.
    pub fn has_markers(&self) -> bool {
        matches!(self.code.as_str(), "UU" | "AA")
    }

    /// What happened to it, as a row says it.
    pub fn summary(&self) -> &'static str {
        match self.code.as_str() {
            "UU" => "both changed",
            "AA" => "both added",
            "DD" => "both deleted",
            "AU" => "added here",
            "UA" => "added by them",
            "DU" => "deleted here",
            "UD" => "deleted by them",
            _ => "in conflict",
        }
    }

    /// Taking one side: its version checked out and staged, or — the side
    /// has none — the path removed. Each a git command of its own.
    pub fn arguments(&self, side: Side, path: &str) -> Vec<Vec<String>> {
        let missing = if side == Side::Ours { self.ours_missing() } else { self.theirs_missing() };
        let words = |words: &[&str]| words.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
        if missing {
            return vec![words(&["rm", "--quiet", "--", path])];
        }
        let which = if side == Side::Ours { "--ours" } else { "--theirs" };
        vec![words(&["checkout", which, "--", path]), words(&["add", "--", path])]
    }

    /// The menu's item for taking `side` (`titles`: ours, theirs): its
    /// version, or — it has none — the file removed as that side did.
    pub fn take_title(
        side: Side,
        conflict: Option<&MergeConflict>,
        titles: (&str, &str),
    ) -> String {
        let (missing, title) = match side {
            Side::Ours => (conflict.is_some_and(MergeConflict::ours_missing), titles.0),
            Side::Theirs => (conflict.is_some_and(MergeConflict::theirs_missing), titles.1),
        };
        if missing {
            format!("{}…", title.replace(" Version", " Deletion"))
        } else {
            format!("{title}…")
        }
    }
}

/// Larger files are left uncounted.
pub const MARKERS_AT_MOST: usize = 4 << 20;

/// The conflicts left in a file and the line of the first (1-based).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkerCount {
    pub conflicts: usize,
    pub first_line: Option<usize>,
}

/// Lines as Foundation's `enumerateLines` gives them: `\n`, `\r`, `\r\n`,
/// U+0085, U+2028 and U+2029 each end one; no empty last line.
fn any_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut characters = text.char_indices().peekable();
    while let Some((at, c)) = characters.next() {
        let end = match c {
            '\r' if characters.peek().is_some_and(|(_, next)| *next == '\n') => {
                characters.next();
                at + 2
            }
            '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => at + c.len_utf8(),
            _ => continue,
        };
        lines.push(&text[start..at]);
        start = end;
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// Seven of `sign` at the line's start, then a space or the end.
fn is_marker(line: &str, sign: char) -> bool {
    let mut characters = line.chars();
    (0..7).all(|_| characters.next() == Some(sign)) && matches!(characters.next(), None | Some(' '))
}

/// A conflict opens with `<<<<<<<` at a line's start and closes with
/// `>>>>>>>`; an opening counts only when its close follows.
pub fn count_markers(text: &str) -> MarkerCount {
    let (mut conflicts, mut first, mut open) = (0, None, None);
    for (index, line) in any_lines(text).into_iter().enumerate() {
        if is_marker(line, '<') {
            open = Some(index + 1);
        } else if is_marker(line, '>')
            && let Some(start) = open.take()
        {
            conflicts += 1;
            first.get_or_insert(start);
        }
    }
    MarkerCount { conflicts, first_line: first }
}

/// Which paths stopped the operation: the `# Conflicts:` list of
/// `MERGE_MSG`.
pub fn conflict_list(merge_message: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut in_list = false;
    for line in crate::lines(merge_message) {
        if line.trim_matches(crate::is_blank) == "# Conflicts:" {
            in_list = true;
            continue;
        }
        if !in_list {
            continue;
        }
        let Some(path) = line.strip_prefix("#\t") else {
            if line == "#" && paths.is_empty() {
                continue;
            }
            break;
        };
        if !path.is_empty() {
            paths.push(path.to_owned());
        }
    }
    paths
}

/// The Conflicts group's state: the operation, what is still in conflict,
/// and of every path that was, how many are resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictProgress {
    pub operation: Option<InProgress>,
    /// Still conflicted, as status lists them.
    pub unresolved: Vec<ChangedFile>,
    /// Every path that was in conflict, resolved or not, in Finder's order.
    pub all: Vec<String>,
    /// Markers left in each unresolved file that has both sides.
    pub markers: std::collections::BTreeMap<String, MarkerCount>,
}

impl ConflictProgress {
    pub fn new(
        operation: Option<InProgress>,
        unresolved: Vec<ChangedFile>,
        known: &HashSet<String>,
        markers: std::collections::BTreeMap<String, MarkerCount>,
    ) -> ConflictProgress {
        let set: BTreeSet<String> =
            known.iter().cloned().chain(unresolved.iter().map(|it| it.path.clone())).collect();
        let mut all: Vec<String> = set.into_iter().collect();
        all.sort_by(|a, b| order::standard(a, b));
        ConflictProgress { operation, unresolved, all, markers }
    }

    pub fn resolved_count(&self) -> usize {
        self.all.len().saturating_sub(self.unresolved.len())
    }

    pub fn resolved(&self) -> Vec<String> {
        let open: HashSet<&str> = self.unresolved.iter().map(|it| it.path.as_str()).collect();
        self.all.iter().filter(|it| !open.contains(it.as_str())).cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// "2 of 5 resolved".
    pub fn counter(&self) -> String {
        format!("{} of {} resolved", self.resolved_count(), self.all.len())
    }

    /// What a row says beside its name.
    pub fn detail(&self, file: &ChangedFile) -> String {
        let kind = MergeConflict::of(file).map_or("in conflict", |it| it.summary());
        match self.markers.get(&file.path).map(|it| it.conflicts) {
            None => kind.to_owned(),
            Some(0) => format!("{kind} · no markers left"),
            Some(1) => format!("{kind} · 1 conflict"),
            Some(count) => format!("{kind} · {count} conflicts"),
        }
    }

    /// What the checkout's agent is told to resolve them: the operation,
    /// each file and what each side did, and that the continue is the
    /// person's. Typed in, never sent.
    pub fn brief(&self, branch: Option<&str>) -> String {
        let operation =
            self.operation.map_or("A merge".to_owned(), |it| format!("The {}", it.command()));
        let on = branch.map_or(String::new(), |it| format!(" on {it}"));
        let mut lines =
            vec![format!("{operation}{on} stopped on conflicts. Resolve them in these files:")];
        for file in &self.unresolved {
            lines.push(format!("- {} ({})", file.path, self.detail(file)));
        }
        let command = self.operation.map_or("merge", InProgress::command);
        lines.push(format!("Keep what both sides meant, remove every conflict marker, then `git add` each file. Don't commit and don't run `git {command} --continue` or `--abort` — I'll continue it once I've looked."));
        lines.join("\n")
    }
}

/// `merge-tree --write-tree` came with git 2.38.
pub const MERGE_TREE_GIT: (i64, i64) = (2, 38);

/// Would `ours` and `theirs` conflict if merged? A merge made in git's
/// object store, never in a checkout: names only, NUL-separated.
pub fn merge_tree_arguments(ours: &str, theirs: &str) -> Vec<String> {
    ["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", ours, theirs]
        .map(str::to_owned)
        .to_vec()
}

/// `git version`'s "git version 2.39.3 (Apple Git-146)" → (2, 39).
pub fn git_version(output: &str) -> Option<(i64, i64)> {
    let word =
        output.split_whitespace().find(|it| it.chars().next().is_some_and(char::is_numeric))?;
    let parts: Vec<Option<i64>> =
        word.split('.').filter(|it| !it.is_empty()).map(crate::int).collect();
    match parts.as_slice() {
        [Some(major), Some(minor), ..] => Some((*major, *minor)),
        _ => None,
    }
}

/// Whether that git can say; none when its version couldn't be read.
pub fn merge_tree_supported(version: &str) -> Option<bool> {
    git_version(version).map(|it| it >= MERGE_TREE_GIT)
}

/// What the row says when it can't: git too old.
pub fn merge_tree_unsupported(version: &str) -> String {
    let said = git_version(version)
        .map_or("unknown".to_owned(), |(major, minor)| format!("{major}.{minor}"));
    format!(
        "Conflict check needs git {}.{} or later (this is {said})",
        MERGE_TREE_GIT.0, MERGE_TREE_GIT.1
    )
}

/// `merge-tree`'s answer: the merged tree's id, then each conflicted file
/// once. Exit 0 or 1 alike, so the tree's id decides: no id, no answer —
/// never "clean".
pub fn merge_tree(output: &str) -> Option<Vec<String>> {
    let mut fields = output.split('\0').filter(|it| !it.is_empty());
    let tree = fields.next()?.trim();
    if tree.chars().count() < 40 || !tree.chars().all(|it| it.is_ascii_hexdigit()) {
        return None;
    }
    let mut seen = HashSet::new();
    Some(
        fields
            .map(|it| {
                it.trim_matches(|c| {
                    matches!(
                        c,
                        '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'
                    )
                })
            })
            .filter(|it| !it.is_empty() && seen.insert(*it))
            .map(str::to_owned)
            .collect(),
    )
}

/// The branches checked against each other, every pair once, in order,
/// `limit` at most.
pub fn merge_tree_pairs(branches: &[String], limit: usize) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for (i, first) in branches.iter().enumerate() {
        for second in &branches[i + 1..] {
            if pairs.len() >= limit {
                return pairs;
            }
            pairs.push((first.clone(), second.clone()));
        }
    }
    pairs
}

/// A cache key: the two tips in either order.
pub fn merge_tree_key(a: &str, b: &str) -> String {
    if a < b { format!("{a} {b}") } else { format!("{b} {a}") }
}

/// One branch a worktree's would conflict with, and in which files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeConflict {
    /// The base (`main`) or another worktree's branch.
    pub other: String,
    pub files: Vec<String>,
    pub is_base: bool,
}

/// What a trial merge can't see.
pub const UNCOMMITTED_NOTE: &str = "Committed work only: uncommitted changes aren't compared.";

/// A base as a row names it: `origin/` left out.
pub fn short_base(base: Option<&str>) -> String {
    match base {
        None => "base".to_owned(),
        Some(base) => base.strip_prefix("origin/").unwrap_or(base).to_owned(),
    }
}

/// `NSString.lastPathComponent`.
fn last_component(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() { "" } else { "/" };
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

fn base_first(conflicts: &[WorktreeConflict]) -> Vec<&WorktreeConflict> {
    let mut ordered: Vec<&WorktreeConflict> = conflicts.iter().collect();
    ordered.sort_by_key(|it| !it.is_base);
    ordered
}

impl WorktreeConflict {
    /// "conflicts with main in auth.swift", "… in auth.swift +2",
    /// "… with main, feat/login": the base first.
    pub fn summary(conflicts: &[WorktreeConflict]) -> Option<String> {
        let ordered = base_first(conflicts);
        let first = ordered.first()?;
        let others: Vec<String> = ordered
            .iter()
            .map(|it| if it.is_base { short_base(Some(&it.other)) } else { it.other.clone() })
            .collect();
        if ordered.len() == 1 {
            let more = if first.files.len() > 1 {
                format!(" +{}", first.files.len() - 1)
            } else {
                String::new()
            };
            let place = first
                .files
                .first()
                .map_or(String::new(), |it| format!(" in {}{more}", last_component(it)));
            return Some(format!("conflicts with {}{place}", others[0]));
        }
        Some(format!("conflicts with {}", others.join(", ")))
    }

    /// The same in full for its tooltip, and what it can't see.
    pub fn help(conflicts: &[WorktreeConflict]) -> String {
        let mut lines: Vec<String> = base_first(conflicts)
            .iter()
            .map(|it| {
                let shown = it.files.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
                let more = if it.files.len() > 8 {
                    format!(" and {} more", it.files.len() - 8)
                } else {
                    String::new()
                };
                format!("Merging with {} would conflict in {shown}{more}", it.other)
            })
            .collect();
        lines.push(UNCOMMITTED_NOTE.to_owned());
        lines.join("\n")
    }
}
