//! What a review is of, and the pieces every review reads with (Swift's
//! `ReviewSource`, `ReviewPatch`, `SplitDiff`, `ReviewModel.ordered`,
//! `ReviewListRow` and `ReviewFileFilter`): a whole `git diff` or `gh pr
//! diff` cut into its files, each with what its header says; a file's diff
//! side by side; the file list in its order, its rows and its filter.
//!
//! Swift reads these by characters: a line ends at a `\n` that isn't part of a
//! `\r\n` (one character there), and a prefix is one only where a character
//! ends after it. The helpers here keep to that.

use icu_normalizer::DecomposingNormalizerBorrowed;
use unicode_segmentation::UnicodeSegmentation;

use crate::diff::{Kind as LineKind, Line};
use crate::order;
use crate::status::{ChangedFile, Kind};

/// What a review is of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The checkout's branch since it left `base`, with what isn't committed
    /// yet. `branch` is only its name, for the title.
    Branch { merge_base: String, base: String, branch: String },
    /// What isn't committed yet — staged, unstaged and untracked — against HEAD.
    Uncommitted { branch: Option<String> },
    /// What `head` has that `base` doesn't: `base...head`.
    Range { base: String, head: String },
    /// Commits `from` through `to`, oldest first; one when they are the same.
    Commits { from: String, to: String },
    /// A pull request on GitHub, by `gh pr diff`.
    PullRequest(i64),
    /// What changed from `base` to `head` under these paths only.
    Paths { base: String, head: String, paths: Vec<String> },
}

impl Source {
    /// The tab's name.
    pub fn title(&self) -> String {
        match self {
            Source::Branch { branch, .. } => branch.clone(),
            Source::Uncommitted { .. } => "Uncommitted".to_owned(),
            Source::Range { base, head } => format!("{}…{}", short(base), short(head)),
            Source::Commits { from, to } if from == to => short(from),
            Source::Commits { from, to } => format!("{}…{}", short(from), short(to)),
            Source::PullRequest(number) => format!("#{number}"),
            Source::Paths { base, head, .. } => format!("{}..{}", short(base), short(head)),
        }
    }

    /// Under the title: what it is compared with.
    pub fn subtitle(&self) -> String {
        match self {
            Source::Branch { base, branch, .. } => {
                format!("{branch} against {base}, with uncommitted changes")
            }
            Source::Uncommitted { branch: Some(branch) } => {
                format!("Changes on {branch} not yet committed")
            }
            Source::Uncommitted { branch: None } => "Changes not yet committed".to_owned(),
            Source::Range { base, head } => format!("What {head} has that {base} doesn't"),
            Source::Commits { from, to } if from == to => "One commit".to_owned(),
            Source::Commits { from, to } => {
                format!("Commits {} through {}", short(from), short(to))
            }
            Source::PullRequest(number) => format!("Pull request #{number}"),
            Source::Paths { base, head, paths } => {
                let paths: Vec<&str> = paths
                    .iter()
                    .map(|it| if it == "." { "the repository's root" } else { it.as_str() })
                    .collect();
                format!("{} to {} under {}", short(base), short(head), paths.join(", "))
            }
        }
    }
}

/// A SHA is shortened to seven characters; a branch's name is kept.
pub fn short(reference: &str) -> String {
    let characters: Vec<&str> = reference.graphemes(true).collect();
    let hex = |it: &&str| {
        let mut chars = it.chars();
        matches!((chars.next(), chars.next()), (Some(c), None) if is_hex_digit(c))
    };
    if characters.len() == 40 && characters.iter().all(hex) {
        return characters[..7].concat();
    }
    reference.to_owned()
}

/// Swift's `Character.isHexDigit`: ASCII's, and their fullwidth forms.
fn is_hex_digit(c: char) -> bool {
    c.is_ascii_hexdigit()
        || matches!(c, '\u{FF10}'..='\u{FF19}' | '\u{FF21}'..='\u{FF26}' | '\u{FF41}'..='\u{FF46}')
}

/// One file of a whole patch: what its header says, and its own patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchFile {
    pub file: ChangedFile,
    pub patch: String,
}

/// A whole `git diff` (or `gh pr diff`) cut into its files. Nothing before
/// the first `diff --git` is a file; empty lines at the end are dropped.
pub fn split_patch(diff: &str) -> Vec<PatchFile> {
    let mut files = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let finish = |current: &mut Vec<&str>, files: &mut Vec<PatchFile>| {
        if current.is_empty() {
            return;
        }
        if let Some(file) = describe(current) {
            files.push(PatchFile { file, patch: current.join("\n") + "\n" });
        }
        current.clear();
    };
    for line in lines(diff) {
        let starts = has_prefix(line, "diff --git ");
        if starts {
            finish(&mut current, &mut files);
        }
        if starts || !current.is_empty() {
            current.push(line);
        }
    }
    while current.last().is_some_and(|it| it.is_empty()) {
        current.pop();
    }
    finish(&mut current, &mut files);
    files
}

/// What one file's header says: its path (and where it came from), how it
/// changed, and its lines added and removed — none for a binary file's.
pub fn describe(lines: &[&str]) -> Option<ChangedFile> {
    let first = lines.first()?;
    let mut kind = Kind::Modified;
    let (mut path, mut original, mut old_path) = (None, None, None);
    let (mut added, mut removed) = (0, 0);
    let (mut binary, mut in_hunk) = (false, false);
    for line in &lines[1..] {
        if in_hunk {
            if has_prefix(line, "+") {
                added += 1;
            } else if has_prefix(line, "-") {
                removed += 1;
            }
            continue;
        }
        if has_prefix(line, "@@") {
            in_hunk = true;
        } else if has_prefix(line, "new file mode") {
            kind = Kind::Added;
        } else if has_prefix(line, "deleted file mode") {
            kind = Kind::Deleted;
        } else if let Some(name) = after(line, "rename from ") {
            kind = Kind::Renamed;
            original = Some(unquote(name));
        } else if let Some(name) = after(line, "rename to ") {
            path = Some(unquote(name));
        } else if let Some(name) = after(line, "copy to ") {
            kind = Kind::Added;
            path = Some(unquote(name));
        } else if let Some(name) = after(line, "+++ ") {
            if name != "/dev/null" && path.is_none() {
                path = Some(unquote(after(name, "b/").unwrap_or(name)));
            }
        } else if let Some(name) = after(line, "--- ") {
            if name != "/dev/null" {
                old_path = Some(unquote(after(name, "a/").unwrap_or(name)));
            }
        } else if has_prefix(line, "Binary files ") || has_prefix(line, "GIT binary patch") {
            binary = true;
        }
    }
    // A deleted file's path is its old one; one without ---/+++ (binary, a
    // mode change) is named by `diff --git a/x b/x`.
    let path = path.or(old_path).or_else(|| header_path(first))?;
    Some(ChangedFile {
        path,
        original,
        kind,
        staged: false,
        unstaged: false,
        added: (!binary).then_some(added),
        removed: (!binary).then_some(removed),
        unmerged: None,
    })
}

/// `diff --git a/x b/x` → x. Only certain when both sides are the same
/// name, which is when nothing else in the header names the file.
fn header_path(line: &str) -> Option<String> {
    let rest = drop_characters(line, "diff --git ".len());
    if has_prefix(rest, "\"") {
        // Quoted: "a/x y" "b/x y".
        let last = split_characters(rest, "\"")
            .into_iter()
            .rfind(|it| !it.trim_matches(is_horizontal_space).is_empty())?;
        return after(last, "b/").map(str::to_owned);
    }
    let body: Vec<&str> = after(rest, "a/")?.graphemes(true).collect();
    // "x b/x": the name is the first half when both halves agree.
    let length = (body.len() as i64 - 3) / 2;
    if length <= 0 || body.len() as i64 != length * 2 + 3 {
        return None;
    }
    let length = length as usize;
    let (a, b) = (body[..length].concat(), body[body.len() - length..].concat());
    let nfd = DecomposingNormalizerBorrowed::new_nfd();
    let gap = body[length] == " " && body[length + 1] == "b" && body[length + 2] == "/";
    (gap && nfd.normalize(&a) == nfd.normalize(&b)).then_some(a)
}

/// git quotes a name with unusual characters in C style: `"a/caf\303\251"`.
/// What follows a tab (a date `diff -u` writes) is left out, and so is an
/// `a/` or `b/` inside the quotes.
pub fn unquote(name: &str) -> String {
    let text = match name.grapheme_indices(true).find(|(_, it)| *it == "\t") {
        Some((at, _)) => &name[..at],
        None => name,
    };
    if !(has_prefix(text, "\"") && has_suffix(text, "\"") && text.graphemes(true).nth(1).is_some())
    {
        return text.to_owned();
    }
    let inner = &text.as_bytes()[1..text.len() - 1];
    let mut bytes = Vec::new();
    let mut at = 0;
    while at < inner.len() {
        let byte = inner[at];
        at += 1;
        if byte != b'\\' || at == inner.len() {
            bytes.push(byte);
            continue;
        }
        let next = inner[at];
        at += 1;
        match next {
            b'n' => bytes.push(10),
            b't' => bytes.push(9),
            b'0'..=b'7' => {
                let mut value = u32::from(next - b'0');
                for _ in 0..2 {
                    match inner.get(at) {
                        Some(&digit @ b'0'..=b'7') => {
                            value = value * 8 + u32::from(digit - b'0');
                            at += 1;
                        }
                        _ => break,
                    }
                }
                bytes.push(value as u8);
            }
            other => bytes.push(other),
        }
    }
    let unquoted = String::from_utf8_lossy(&bytes).into_owned();
    match after(&unquoted, "a/").or_else(|| after(&unquoted, "b/")) {
        Some(rest) => rest.to_owned(),
        None => unquoted,
    }
}

/// A row of a diff side by side: the old file's line on the left, the new
/// one's on the right, or a hunk's header or a note across both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitRow {
    /// The first line's id: rows keep their identity across a reload.
    pub id: usize,
    pub left: Option<Line>,
    pub right: Option<Line>,
    pub full: Option<Line>,
}

/// A file's diff side by side. Context is on both sides; a run of removed
/// lines and the added run right after it pair up in order, and the longer
/// run's rest faces an empty side.
pub fn split_rows(lines: &[Line]) -> Vec<SplitRow> {
    let mut rows = Vec::new();
    let (mut removed, mut added): (Vec<&Line>, Vec<&Line>) = (Vec::new(), Vec::new());
    let flush = |rows: &mut Vec<SplitRow>, removed: &mut Vec<&Line>, added: &mut Vec<&Line>| {
        for at in 0..removed.len().max(added.len()) {
            let (left, right) = (removed.get(at).copied(), added.get(at).copied());
            let id = left.or(right).map_or(0, |it| it.id);
            rows.push(SplitRow { id, left: left.cloned(), right: right.cloned(), full: None });
        }
        removed.clear();
        added.clear();
    };
    for line in lines {
        match line.kind {
            LineKind::Removed => {
                // A removal after additions starts a new change.
                if !added.is_empty() {
                    flush(&mut rows, &mut removed, &mut added);
                }
                removed.push(line);
            }
            LineKind::Added => added.push(line),
            LineKind::Context => {
                flush(&mut rows, &mut removed, &mut added);
                let both = Some(line.clone());
                rows.push(SplitRow { id: line.id, left: both.clone(), right: both, full: None });
            }
            LineKind::Hunk | LineKind::Meta => {
                flush(&mut rows, &mut removed, &mut added);
                rows.push(SplitRow {
                    id: line.id,
                    left: None,
                    right: None,
                    full: Some(line.clone()),
                });
            }
        }
    }
    flush(&mut rows, &mut removed, &mut added);
    rows
}

/// The folder a path is in, as `NSString.deletingLastPathComponent` says:
/// none for a name alone.
fn parent(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        None if path.starts_with('/') => "/",
        None => "",
        Some(0) => "/",
        Some(at) => &trimmed[..at],
    }
}

/// The review's files by folder, then by name, as Finder orders names; a
/// stable sort, as Swift's is.
pub fn ordered(files: &[ChangedFile]) -> Vec<ChangedFile> {
    let mut files = files.to_vec();
    files.sort_by(|a, b| {
        let (x, y) = (parent(&a.path), parent(&b.path));
        if x != y { finder(x, y) } else { finder(&a.path, &b.path) }
    });
    files
}

/// Finder's order with no tie broken: names that differ only in case are
/// the same to `localizedStandardCompare`, and stay in the order they came.
fn finder(a: &str, b: &str) -> std::cmp::Ordering {
    order::standard(&a.to_lowercase(), &b.to_lowercase())
}

/// A row of the review's file list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListRow {
    Folder(String),
    File { file: ChangedFile, indented: bool },
}

/// The list's rows for files already in order ([`ordered`]): each folder
/// named once, above its files; files at the top level under no name.
pub fn list_rows(files: &[ChangedFile]) -> Vec<ListRow> {
    let mut rows = Vec::new();
    let mut folder: Option<&str> = None;
    for file in files {
        let parent = parent(&file.path);
        if folder != Some(parent) {
            folder = Some(parent);
            if !parent.is_empty() {
                rows.push(ListRow::Folder(parent.to_owned()));
            }
        }
        rows.push(ListRow::File { file: file.clone(), indented: !parent.is_empty() });
    }
    rows
}

/// Which files the filter keeps by their Viewed mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewed {
    Any,
    Viewed,
    Unviewed,
}

/// The review's file list filtered: the field's words, each in the file's
/// path (or where it came from), and `is:viewed` / `is:unviewed`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilter {
    /// Lowercased, each to be found in the path.
    pub words: Vec<String>,
    pub viewed: Viewed,
}

impl FileFilter {
    pub fn new(query: &str) -> FileFilter {
        let mut words = Vec::new();
        let mut viewed = Viewed::Any;
        for word in query.split_whitespace().map(str::to_lowercase) {
            match word.as_str() {
                "is:unviewed" => viewed = Viewed::Unviewed,
                "is:viewed" => viewed = Viewed::Viewed,
                _ => words.push(word),
            }
        }
        FileFilter { words, viewed }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty() && self.viewed == Viewed::Any
    }

    /// Whether `file` is kept; `marked` holds the paths marked Viewed.
    pub fn matches(&self, file: &ChangedFile, marked: &[&str]) -> bool {
        let seen = marked.contains(&file.path.as_str());
        match self.viewed {
            Viewed::Viewed if !seen => return false,
            Viewed::Unviewed if seen => return false,
            _ => {}
        }
        let path = file.path.to_lowercase();
        let original = file.original.as_deref().map(str::to_lowercase);
        self.words.iter().all(|word| {
            path.contains(word.as_str())
                || original.as_deref().is_some_and(|it| it.contains(word.as_str()))
        })
    }

    pub fn files(&self, files: &[ChangedFile], marked: &[&str]) -> Vec<ChangedFile> {
        files.iter().filter(|it| self.is_empty() || self.matches(it, marked)).cloned().collect()
    }
}

/// `text` split at each `\n` that ends a character — not one of `\r\n`.
pub(crate) fn lines(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    for (at, &byte) in bytes.iter().enumerate() {
        if byte == b'\n' && (at == 0 || bytes[at - 1] != b'\r') {
            out.push(&text[start..at]);
            start = at + 1;
        }
    }
    out.push(&text[start..]);
    out
}

/// Whether a character ends at byte `at` of `text`.
fn boundary(text: &str, at: usize) -> bool {
    if at == 0 || at == text.len() {
        return true;
    }
    if !text.is_char_boundary(at) {
        return false;
    }
    let bytes = text.as_bytes();
    // The common case: ASCII on both sides, which only `\r\n` holds together.
    if bytes[at].is_ascii() && bytes[at - 1].is_ascii() && bytes[at] >= 0x20 {
        return true;
    }
    text.grapheme_indices(true).any(|(start, _)| start == at)
}

/// Swift's `hasPrefix`: `prefix`'s characters begin `text`'s.
pub(crate) fn has_prefix(text: &str, prefix: &str) -> bool {
    text.starts_with(prefix) && boundary(text, prefix.len())
}

fn has_suffix(text: &str, suffix: &str) -> bool {
    text.ends_with(suffix) && boundary(text, text.len() - suffix.len())
}

/// What follows `prefix`, when `text` begins with it.
fn after<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    has_prefix(text, prefix).then(|| &text[prefix.len()..])
}

/// `text` without its first `count` characters.
fn drop_characters(text: &str, count: usize) -> &str {
    match text.grapheme_indices(true).nth(count) {
        Some((at, _)) => &text[at..],
        None => "",
    }
}

/// `text` split at each character that is `separator`, empty pieces left out.
fn split_characters<'a>(text: &'a str, separator: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, character) in text.grapheme_indices(true) {
        if character == separator {
            if at > start {
                out.push(&text[start..at]);
            }
            start = at + character.len();
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// Foundation's `.whitespaces`: spaces and tabs, no line ends.
fn is_horizontal_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}
