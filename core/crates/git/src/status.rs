//! A worktree's changed paths: `git status --porcelain=v1 -z`,
//! `git diff --name-status -z` against a commit, and `--numstat -z`.

use std::collections::BTreeMap;

use crate::order;

/// How a path changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
    TypeChanged,
}

impl Kind {
    /// Its name as Swift's `ChangedFile.Kind` says it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Modified => "modified",
            Kind::Added => "added",
            Kind::Deleted => "deleted",
            Kind::Renamed => "renamed",
            Kind::Untracked => "untracked",
            Kind::Conflicted => "conflicted",
            Kind::TypeChanged => "typeChanged",
        }
    }

    /// The letter the list shows.
    pub fn letter(self) -> &'static str {
        match self {
            Kind::Modified => "M",
            Kind::Added => "A",
            Kind::Deleted => "D",
            Kind::Renamed => "R",
            Kind::Untracked => "U",
            Kind::Conflicted => "!",
            Kind::TypeChanged => "T",
        }
    }
}

/// One changed path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    /// A rename's or a copy's source.
    pub original: Option<String>,
    pub kind: Kind,
    /// X of XY: the change is, at least partly, staged.
    pub staged: bool,
    /// Y of XY: there are unstaged changes too, or it is untracked.
    pub unstaged: bool,
    pub added: Option<i64>,
    pub removed: Option<i64>,
    /// A conflicted path's XY (`UU`, `AA`, `DU`…): which side changed it how.
    pub unmerged: Option<String>,
}

/// `git status --porcelain=v1 -z`: `XY path` records, a rename's or a
/// copy's followed by its source. In Finder's order.
pub fn porcelain(output: &str) -> Vec<ChangedFile> {
    let mut fields = output.split('\0').filter(|it| !it.is_empty());
    let mut files = Vec::new();
    while let Some(record) = fields.next() {
        let chars: Vec<char> = record.chars().collect();
        if chars.len() <= 3 {
            continue;
        }
        let (x, y) = (chars[0], chars[1]);
        let path: String = chars[3..].iter().collect();
        let original = if x == 'R' || x == 'C' { fields.next().map(str::to_owned) } else { None };
        let kind = match (x, y) {
            ('?', '?') => Kind::Untracked,
            ('U', _) | (_, 'U') | ('A', 'A') | ('D', 'D') => Kind::Conflicted,
            ('R', _) | ('C', _) => Kind::Renamed,
            ('A', _) => Kind::Added,
            ('D', _) | (_, 'D') => Kind::Deleted,
            ('T', _) | (_, 'T') => Kind::TypeChanged,
            _ => Kind::Modified,
        };
        files.push(ChangedFile {
            path,
            original,
            kind,
            staged: x != ' ' && x != '?',
            unstaged: y != ' ',
            added: None,
            removed: None,
            unmerged: (kind == Kind::Conflicted).then(|| [x, y].iter().collect()),
        });
    }
    files.sort_by(|a, b| order::standard(&a.path, &b.path));
    files
}

/// `git diff --name-status -z -M <base>`: a letter (and a similarity) and a
/// path; a rename or a copy has two, its source first. Against a commit
/// there is no index, so nothing is staged.
pub fn name_status(output: &str) -> Vec<ChangedFile> {
    let mut fields = output.split('\0');
    let mut files = Vec::new();
    while let Some(status) = fields.next() {
        let Some(letter) = status.chars().next() else { continue };
        let original =
            if letter == 'R' || letter == 'C' { fields.next().map(str::to_owned) } else { None };
        let Some(path) = fields.next().filter(|it| !it.is_empty()) else { continue };
        let kind = match letter {
            'A' => Kind::Added,
            'D' => Kind::Deleted,
            'R' => Kind::Renamed,
            // A copy is a new file; its source stays.
            'C' => Kind::Added,
            'T' => Kind::TypeChanged,
            'U' => Kind::Conflicted,
            _ => Kind::Modified,
        };
        files.push(ChangedFile {
            path: path.to_owned(),
            original,
            kind,
            staged: false,
            unstaged: false,
            added: None,
            removed: None,
            unmerged: None,
        });
    }
    files.sort_by(|a, b| order::standard(&a.path, &b.path));
    files
}

/// Lines a path gained and lost; `None` for a binary file's.
pub type Counts = (Option<i64>, Option<i64>);

/// `git diff --numstat -z`: path → counts. A rename is `a\tb\t\0old\0new\0`,
/// keyed by its new path.
pub fn numstat(output: &str) -> BTreeMap<String, Counts> {
    let mut result = BTreeMap::new();
    let mut fields = output.split('\0');
    while let Some(record) = fields.next() {
        let parts: Vec<&str> = record.splitn(3, '\t').collect();
        let [added, removed, path] = parts.as_slice() else { continue };
        let mut path = (*path).to_owned();
        if path.is_empty() {
            // A rename: its two paths follow as fields of their own.
            fields.next();
            path = fields.next().unwrap_or("").to_owned();
        }
        if !path.is_empty() {
            result.insert(path, (crate::int(added), crate::int(removed)));
        }
    }
    result
}
