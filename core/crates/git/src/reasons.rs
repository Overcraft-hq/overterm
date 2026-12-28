//! The changes pane's By Reason and the composer's Draft (Swift's
//! `ReasonGroups` and `CommitDraftWriter`): what is not staged yet, hunk by
//! hunk, under the reason the agent gave for the edit that made it — so one
//! reason can be staged and committed alone —, and a commit message written
//! from those reasons in the repository's own style. Nothing leaves the
//! machine and no agent is asked.
//!
//! The edits are the caller's ([`Edit`]): `overterm-usage` reads them from
//! the agents' own files. A hunk goes to the newest edit whose lines it
//! touches, its lines moved by the edits after it; a file whose edits all
//! lack a patch goes whole to its newest, and so does an untracked file.
//! What nothing claims is listed apart, never guessed.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use unicode_segmentation::UnicodeSegmentation;

use crate::diff_patch;

/// One hunk of an edit's patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: i64,
    pub old_lines: i64,
    pub new_start: i64,
    pub new_lines: i64,
}

/// Why an agent made an edit, and whose session said so.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reason {
    pub text: String,
    /// The agent's name as the Swift app spells it: `claude`, `codex`.
    pub agent: String,
}

/// A file edit an agent made, as By Reason and the Draft read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub reason: Option<Reason>,
    /// When it was made, in seconds; none sorts before any time.
    pub time: Option<f64>,
    pub hunks: Vec<Hunk>,
}

fn time(value: Option<f64>) -> f64 {
    value.unwrap_or(f64::NEG_INFINITY)
}

/// Whether edit `a` (at index `x`) is older than edit `b` (at `y`): by time,
/// then by place.
fn older(a: Option<f64>, x: usize, b: Option<f64>, y: usize) -> bool {
    time(a).partial_cmp(&time(b)).unwrap_or(Ordering::Equal).then(x.cmp(&y)) == Ordering::Less
}

/// One file's changes not staged: `git diff`'s header and hunks, or an
/// untracked file, whole.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FileChanges {
    pub path: String,
    pub header: String,
    pub hunks: Vec<String>,
    pub untracked: bool,
}

/// One hunk of a file, or an untracked file whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: String,
    /// Which of its file's hunks; none, the whole file.
    pub hunk: Option<usize>,
    /// The lines it covers in the file now.
    pub lines: Option<(i64, i64)>,
}

impl Item {
    pub fn id(&self) -> String {
        format!("{}#{}", self.path, self.hunk.map_or("file".to_owned(), |it| it.to_string()))
    }

    /// `Sources/a.swift:12–18`, or the path alone.
    pub fn label(&self) -> String {
        match self.lines {
            None => self.path.clone(),
            Some((low, high)) if low == high => format!("{}:{low}", self.path),
            Some((low, high)) => format!("{}:{low}–{high}", self.path),
        }
    }
}

/// The hunks one reason made — or, `reason` none, those none did.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub reason: Option<Reason>,
    /// Its newest edit's.
    pub time: Option<f64>,
    pub items: Vec<Item>,
}

impl Group {
    /// The reason's words and agent: two edits of one agent saying the same are one group.
    pub fn id(&self) -> String {
        match &self.reason {
            Some(reason) => format!("reason:{}:{}", reason.agent, reason.text),
            None => "unmatched".to_owned(),
        }
    }

    pub fn file_count(&self) -> usize {
        let mut paths: Vec<&str> = self.items.iter().map(|it| it.path.as_str()).collect();
        paths.sort_unstable();
        paths.dedup();
        paths.len()
    }

    /// What Commit Alone fills the message with.
    pub fn message(&self) -> String {
        self.reason.as_ref().map_or_else(String::new, |it| message(&it.text))
    }

    /// "2 changes in 1 file".
    pub fn summary(&self) -> String {
        let changes = if self.items.len() == 1 {
            "1 change".to_owned()
        } else {
            format!("{} changes", self.items.len())
        };
        match self.file_count() {
            1 => format!("{changes} in 1 file"),
            count => format!("{changes} in {count} files"),
        }
    }
}

// MARK: Reading the diff

/// A whole checkout's `git diff` cut into its files, each found by its `diff
/// --git a/<path> b/<path>` line among `paths` (a path git had to quote, a
/// combined diff — a conflict's — is left out).
pub fn files(diff: &str, paths: &[String]) -> Vec<FileChanges> {
    let mut out = Vec::new();
    for chunk in chunks(diff) {
        let first = chunk.split('\n').next().unwrap_or("");
        let Some(path) = path_of(first, paths) else { continue };
        let (header, hunks) = diff_patch::split(chunk);
        if hunks.is_empty() || !(header.contains("\n+++ ") || header.contains("\n--- ")) {
            continue;
        }
        out.push(FileChanges { path, header, hunks, untracked: false });
    }
    out
}

/// The text from each `diff ` line to the next.
fn chunks(diff: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = Vec::new();
    if diff.starts_with("diff ") {
        starts.push(0);
    }
    let mut from = 0;
    while let Some(found) = diff[from..].find("\ndiff ") {
        starts.push(from + found + 1);
        from += found + "\ndiff ".len();
    }
    starts
        .iter()
        .enumerate()
        .map(|(at, start)| &diff[*start..starts.get(at + 1).copied().unwrap_or(diff.len())])
        .collect()
}

/// The path a `diff --git a/<path> b/<path>` line names, if it is one of `known`.
fn path_of(line: &str, known: &[String]) -> Option<String> {
    let rest = line.strip_prefix("diff --git a/")?;
    let characters: Vec<&str> = rest.graphemes(true).collect();
    let length = characters.len().checked_sub(3).filter(|it| *it > 0 && it % 2 == 0)?;
    let path = characters[..length / 2].concat();
    (known.contains(&path) && rest.ends_with(&format!(" b/{path}"))).then_some(path)
}

/// The new side of a hunk's `@@ -a,b +c,d @@` line: the lines it covers in
/// the file — a removal alone, the line before and after it.
pub fn new_lines(hunk: &str) -> Option<(i64, i64)> {
    if !hunk.starts_with("@@ -") {
        return None;
    }
    let plus = hunk.find(" +")?;
    let field = hunk[plus + 2..].split(' ').next().unwrap_or("");
    let parts: Vec<&str> = field.split(',').collect();
    let start = crate::int(parts[0])?;
    let count = parts.get(1).map_or(1, |it| crate::int(it).unwrap_or(1));
    if count == 0 {
        return Some((start.max(1), start + 1));
    }
    Some((start, start + count - 1))
}

// MARK: Matching

/// Each edit's lines as they are in the file now: its own patch's, moved by
/// every later edit that added or took lines above them. `edits` of one
/// file, any order; the answer by index into it.
pub fn current_lines(edits: &[Edit]) -> Vec<Vec<(i64, i64)>> {
    let mut order: Vec<usize> = (0..edits.len()).collect();
    order.sort_by(|a, b| {
        time(edits[*a].time)
            .partial_cmp(&time(edits[*b].time))
            .unwrap_or(Ordering::Equal)
            .then(a.cmp(b))
    });
    let mut lines = vec![Vec::new(); edits.len()];
    for (position, &index) in order.iter().enumerate() {
        let mut ranges: Vec<(i64, i64)> = edits[index]
            .hunks
            .iter()
            .map(|it| (it.new_start, it.new_start + it.new_lines.max(1) - 1))
            .collect();
        for &later in &order[position + 1..] {
            let hunks = &edits[later].hunks;
            for range in &mut ranges {
                let shift: i64 = hunks
                    .iter()
                    .filter(|it| it.old_start + it.old_lines.max(1) - 1 < range.0)
                    .map(|it| it.new_lines - it.old_lines)
                    .sum();
                *range = (range.0 + shift, range.1 + shift);
            }
        }
        lines[index] = ranges;
    }
    lines
}

fn overlaps(a: (i64, i64), b: (i64, i64)) -> bool {
    a.0 <= b.1 && b.0 <= a.1
}

/// The groups, newest reason first, what nothing claims last. `edits` by path.
pub fn groups(files: &[FileChanges], edits: &BTreeMap<String, Vec<Edit>>) -> Vec<Group> {
    let mut claimed: Vec<Group> = Vec::new();
    let mut unmatched: Vec<Item> = Vec::new();
    let mut add = |item: Item, edit: Option<&Edit>| {
        let Some((edit, reason)) =
            edit.and_then(|it| it.reason.as_ref().map(|reason| (it, reason)))
        else {
            unmatched.push(item);
            return;
        };
        let key = format!("reason:{}:{}", reason.agent, reason.text);
        let group = match claimed.iter().position(|it| it.id() == key) {
            Some(at) => &mut claimed[at],
            None => {
                claimed.push(Group {
                    reason: Some(reason.clone()),
                    time: edit.time,
                    items: Vec::new(),
                });
                claimed.last_mut().expect("just pushed")
            }
        };
        if let Some(at) = edit.time
            && at > time(group.time)
        {
            group.time = Some(at);
        }
        group.items.push(item);
    };
    for file in files {
        let file_edits: Vec<Edit> = edits
            .get(&file.path)
            .map(|it| it.iter().filter(|edit| edit.reason.is_some()).cloned().collect())
            .unwrap_or_default();
        let newest_of = |indices: &mut dyn Iterator<Item = usize>| {
            indices.reduce(|best, at| {
                if older(file_edits[best].time, best, file_edits[at].time, at) { at } else { best }
            })
        };
        let newest = newest_of(&mut (0..file_edits.len()));
        if file.untracked {
            add(
                Item { path: file.path.clone(), hunk: None, lines: None },
                newest.map(|it| &file_edits[it]),
            );
            continue;
        }
        // No patch for any of them: the newest says why for the whole file.
        let patchless = !file_edits.is_empty() && file_edits.iter().all(|it| it.hunks.is_empty());
        let lines = current_lines(&file_edits);
        for (index, hunk) in file.hunks.iter().enumerate() {
            let range = new_lines(hunk);
            let item = Item { path: file.path.clone(), hunk: Some(index), lines: range };
            if patchless {
                add(item, newest.map(|it| &file_edits[it]));
                continue;
            }
            let pick = newest_of(&mut (0..file_edits.len()).filter(|edit| {
                range.is_some_and(|range| lines[*edit].iter().any(|it| overlaps(*it, range)))
            }));
            add(item, pick.map(|it| &file_edits[it]));
        }
    }
    claimed.sort_by(|a, b| {
        time(b.time)
            .partial_cmp(&time(a.time))
            .unwrap_or(Ordering::Equal)
            .then_with(|| b.id().cmp(&a.id()))
    });
    if !unmatched.is_empty() {
        claimed.push(Group { reason: None, time: None, items: unmatched });
    }
    claimed
}

// MARK: Staging

/// What staging a group applies: one patch — each file's header, then its
/// chosen hunks in order — and the untracked files to add.
pub fn patch(group: &Group, files: &[FileChanges]) -> (String, Vec<String>) {
    let mut patch = String::new();
    let mut untracked = Vec::new();
    for file in files {
        let chosen: Vec<&Item> = group.items.iter().filter(|it| it.path == file.path).collect();
        if chosen.is_empty() {
            continue;
        }
        if file.untracked {
            untracked.push(file.path.clone());
            continue;
        }
        let mut indices: Vec<usize> = chosen.iter().filter_map(|it| it.hunk).collect();
        indices.sort_unstable();
        let hunks: Vec<&str> =
            indices.iter().filter_map(|it| file.hunks.get(*it)).map(String::as_str).collect();
        if hunks.is_empty() {
            continue;
        }
        let mut text = file.header.clone() + &hunks.concat();
        if !text.ends_with('\n') {
            text.push('\n');
        }
        patch += &text;
    }
    (patch, untracked)
}

// MARK: The message

/// Openings Claude's narration starts with that a commit message doesn't.
const OPENINGS: [&str; 10] = [
    "Now let me ",
    "Now I'll ",
    "Now I will ",
    "Let me ",
    "I'll ",
    "I will ",
    "Now ",
    "Next, ",
    "OK, ",
    "Okay, ",
];
/// A subject is cut, at a word, past this many characters.
pub const SUBJECT_LENGTH: usize = 72;

/// Swift's `Character.isNewline`.
fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Foundation's `.whitespaces`: spaces and tabs, no line ends.
fn is_horizontal_space(c: char) -> bool {
    c == '\t' || (c.is_whitespace() && !is_newline(c))
}

/// `text` cut to `most` characters, back to its last space when it has one.
fn cut_at_word(text: &str, most: usize) -> String {
    let cut: String = text.graphemes(true).take(most).collect();
    match cut.rfind(' ') {
        Some(at) => cut[..at].to_owned(),
        None => cut,
    }
}

/// `text` without the full stops, colons, semicolons and commas at its end.
fn without_stops(text: &str) -> &str {
    text.trim_end_matches(['.', ':', ';', ','])
}

/// The first character of a single scalar.
fn single(character: &str) -> Option<char> {
    let mut chars = character.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// Swift's `Character.isLetter`, by its first scalar.
fn is_letter(character: &str) -> bool {
    character.chars().next().is_some_and(char::is_alphabetic)
}

/// Swift's `Character.isLowercase`.
fn is_lowercase(character: &str) -> bool {
    match single(character) {
        Some(c) => c.is_lowercase(),
        None => character.to_lowercase() == character && character.to_uppercase() != character,
    }
}

/// A commit subject from a reason: its first sentence, the narration's
/// opening dropped, a plain first word capitalised, cut at a word past 72
/// characters.
pub fn message(reason: &str) -> String {
    let line = reason.split(is_newline).find(|it| !it.is_empty()).unwrap_or("");
    let mut text = line.trim_matches(is_horizontal_space);
    if let Some(opening) = OPENINGS.iter().find(|it| text.starts_with(**it)) {
        text = &text[opening.len()..];
    }
    if let Some(end) = text.find(". ").or_else(|| text.find(": ")) {
        text = &text[..end];
    }
    let mut text = without_stops(text).to_owned();
    if text.graphemes(true).count() > SUBJECT_LENGTH {
        text = cut_at_word(&text, SUBJECT_LENGTH);
    }
    // A plain word capitalised; a name (`a.txt`, `fooBar`) kept as it is.
    let first = text.split(' ').next().unwrap_or("");
    if !first.graphemes(true).all(|it| is_letter(it) && is_lowercase(it)) {
        return text;
    }
    let mut characters = text.graphemes(true);
    match characters.next() {
        Some(head) => head.to_uppercase() + characters.as_str(),
        None => text,
    }
}

// MARK: The draft

/// A commit of the repository's recent history: its subject and the files it touched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentCommit {
    pub subject: String,
    pub files: Vec<String>,
}

/// How the repository writes its subjects, by what most of the last ones do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Style {
    /// `area: what changed`.
    pub area_prefixed: bool,
    /// The words after the area (or the subject) start in lower case.
    pub lowercase: bool,
    /// A full stop at the end.
    pub period: bool,
}

/// The last commits read, merges left out.
pub const RECENT_COUNT: usize = 30;
/// Files a commit is counted by at most.
pub const FILES_PER_COMMIT: usize = 50;
/// Commits seen before a habit is one.
pub const MINIMUM_FOR_STYLE: usize = 3;

/// The recent log, NUL-separated: the file names as git has them, never quoted.
pub fn log_arguments() -> Vec<String> {
    [
        "log",
        "-n",
        &RECENT_COUNT.to_string(),
        "--no-merges",
        "--no-show-signature",
        "-z",
        "--format=%x1e%s",
        "--name-only",
    ]
    .iter()
    .map(|it| (*it).to_owned())
    .collect()
}

/// [`log_arguments`]' output: a record separator, the subject, a NUL, a
/// newline, then the files, each ended by a NUL.
pub fn parse_log(text: &str) -> Vec<RecentCommit> {
    text.split('\u{1E}')
        .filter(|it| !it.is_empty())
        .filter_map(|record| {
            let mut parts: Vec<&str> = record.split('\0').collect();
            let subject = parts.remove(0).trim_matches(char::is_whitespace);
            if subject.is_empty() {
                return None;
            }
            if let Some(first) = parts.first_mut() {
                *first = first.strip_prefix('\n').unwrap_or(first);
            }
            let files = parts
                .into_iter()
                .filter(|it| !it.is_empty())
                .take(FILES_PER_COMMIT)
                .map(str::to_owned)
                .collect();
            Some(RecentCommit { subject: subject.to_owned(), files })
        })
        .collect()
}

/// A subject's area, `terminal` of `terminal: what changed`: a short word
/// (paths and dots allowed), then ": " and the text.
pub fn area_of(subject: &str) -> Option<String> {
    let colon = subject.find(": ")?;
    let area = &subject[..colon];
    let characters: Vec<&str> = area.graphemes(true).collect();
    let word = |it: &&str| is_letter(it) || is_number(it);
    let fits = (1..=30).contains(&characters.len())
        && characters.first().is_some_and(word)
        && characters.iter().all(|it| word(it) || ["_", "-", ".", "/"].contains(it))
        && !subject[colon + 2..].trim_matches(is_horizontal_space).is_empty();
    fits.then(|| area.to_owned())
}

/// Swift's `Character.isNumber`, by its first scalar.
fn is_number(character: &str) -> bool {
    character.chars().next().is_some_and(char::is_numeric)
}

pub fn style(subjects: &[String]) -> Style {
    if subjects.len() < MINIMUM_FOR_STYLE {
        return Style::default();
    }
    let prefixed =
        subjects.iter().filter(|it| area_of(it).is_some()).count() * 5 >= subjects.len() * 3;
    let texts: Vec<String> = subjects
        .iter()
        .map(|subject| match area_of(subject).filter(|_| prefixed) {
            Some(area) => subject.graphemes(true).skip(area.graphemes(true).count() + 2).collect(),
            None => subject.clone(),
        })
        .collect();
    let starts: Vec<&str> = texts
        .iter()
        .filter_map(|it| it.graphemes(true).next())
        .filter(|it| is_letter(it))
        .collect();
    let lowercase = starts.iter().filter(|it| is_lowercase(it)).count() * 2 > starts.len();
    let period = texts.iter().filter(|it| it.ends_with('.')).count() * 2 > texts.len();
    Style { area_prefixed: prefixed, lowercase, period }
}

/// Folders two paths share from the top, and one more for the same file.
fn shared(a: &str, b: &str) -> usize {
    let parts = |path: &str| {
        path.split('/').filter(|it| !it.is_empty()).map(str::to_owned).collect::<Vec<_>>()
    };
    if a == b {
        return parts(a).len() + 1;
    }
    let (left, right) = (parts(a), parts(b));
    let (left, right) =
        (&left[..left.len().saturating_sub(1)], &right[..right.len().saturating_sub(1)]);
    left.iter().zip(right).take_while(|(x, y)| x == y).count()
}

/// The area the recent commits gave the files most like these: for each
/// file, the areas of the commits whose files share the most folders with it
/// get its vote; most votes win, the newest a tie. Else the files' common
/// folder's name; else none.
pub fn area_for(paths: &[String], recent: &[RecentCommit]) -> Option<String> {
    // Each area: its votes and its newest commit's place.
    let mut votes: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for path in paths {
        let mut best = 0;
        let mut areas: Vec<(String, usize)> = Vec::new();
        for (order, commit) in recent.iter().enumerate() {
            let Some(area) = area_of(&commit.subject) else { continue };
            let score = commit.files.iter().map(|it| shared(path, it)).max().unwrap_or(0);
            if score == 0 || score < best {
                continue;
            }
            if score > best {
                areas.clear();
            }
            best = score;
            areas.push((area, order));
        }
        let mut seen: Vec<&str> = Vec::new();
        for (area, order) in &areas {
            if seen.contains(&area.as_str()) {
                continue;
            }
            seen.push(area);
            let entry = votes.entry(area.clone()).or_insert((0, *order));
            entry.0 += 1;
            entry.1 = entry.1.min(*order);
        }
    }
    let best = votes.iter().max_by(|a, b| a.1.0.cmp(&b.1.0).then(b.1.1.cmp(&a.1.1)));
    if let Some((area, _)) = best {
        return Some(area.clone());
    }
    let folders: Vec<Vec<&str>> = paths
        .iter()
        .map(|it| {
            let parts: Vec<&str> = it.split('/').filter(|part| !part.is_empty()).collect();
            parts[..parts.len().saturating_sub(1)].to_vec()
        })
        .collect();
    let mut common = folders.first()?.clone();
    for folder in &folders[1..] {
        let same = common.iter().zip(folder).take_while(|(x, y)| x == y).count();
        common.truncate(same);
    }
    common.last().map(|it| it.to_lowercase())
}

/// The first word lowered or raised to the repository's habit — a plain word
/// only: a name (`README`, `fooBar`, `a.txt`) is kept as it is.
pub fn cased(text: &str, lowercase: bool) -> String {
    let first = text.split(' ').next().unwrap_or("");
    let mut characters = first.graphemes(true);
    let Some(head) = characters.next() else { return text.to_owned() };
    if !first.graphemes(true).all(is_letter) || !characters.all(is_lowercase) {
        return text.to_owned();
    }
    let changed = if lowercase { head.to_lowercase() } else { head.to_uppercase() };
    changed + &text[head.len()..]
}

/// Up to two file names, else how many.
fn listed(paths: &[String]) -> String {
    let names: Vec<&str> = paths
        .iter()
        .map(|it| {
            let trimmed = it.trim_end_matches('/');
            trimmed.rsplit('/').next().unwrap_or(trimmed)
        })
        .collect();
    match names.len() {
        1 => names[0].to_owned(),
        2 => format!("{} and {}", names[0], names[1]),
        count => format!("{count} files"),
    }
}

/// The draft for these files: the reason most of them were changed for as
/// the subject, in the repository's style; the other reasons below it, a line
/// each with its files. No reason at all: "Update" and the files. `reasons`
/// by path, each file's newest edit first.
pub fn draft(
    paths: &[String],
    reasons: &BTreeMap<String, Vec<Edit>>,
    recent: &[RecentCommit],
) -> String {
    if paths.is_empty() {
        return String::new();
    }
    let style = style(&recent.iter().map(|it| it.subject.clone()).collect::<Vec<_>>());
    // Each file's newest reason, as a subject, with the files it covers.
    let mut groups: Vec<(String, Vec<String>, f64)> = Vec::new();
    for path in paths {
        let Some(edit) = reasons.get(path).and_then(|it| it.first()) else { continue };
        let Some(reason) = &edit.reason else { continue };
        let message = message(&reason.text);
        if message.is_empty() {
            continue;
        }
        let at = time(edit.time);
        match groups.iter_mut().find(|it| it.0 == message) {
            Some(group) => {
                group.1.push(path.clone());
                group.2 = group.2.max(at);
            }
            None => groups.push((message, vec![path.clone()], at)),
        }
    }
    groups.sort_by(|a, b| {
        b.1.len().cmp(&a.1.len()).then(b.2.partial_cmp(&a.2).unwrap_or(Ordering::Equal))
    });
    let what =
        groups.first().map_or_else(|| format!("Update {}", listed(paths)), |it| it.0.clone());
    let prefix = match area_for(paths, recent).filter(|_| style.area_prefixed) {
        Some(area) => format!("{area}: "),
        None => String::new(),
    };
    let mut subject = cased(&what, style.lowercase);
    let room =
        SUBJECT_LENGTH as i64 - prefix.graphemes(true).count() as i64 - i64::from(style.period);
    if subject.graphemes(true).count() as i64 > room {
        subject = cut_at_word(&subject, room.max(1) as usize);
    }
    let subject =
        format!("{prefix}{}{}", without_stops(&subject), if style.period { "." } else { "" });
    let rest: Vec<String> = groups
        .iter()
        .skip(1)
        .map(|(message, files, _)| {
            format!("- {} ({})", cased(message, style.lowercase), listed(files))
        })
        .collect();
    if rest.is_empty() { subject } else { format!("{subject}\n\n{}", rest.join("\n")) }
}
