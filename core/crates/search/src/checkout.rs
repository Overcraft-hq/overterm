//! A checkout searched (Swift's `CheckoutSearch`, `GoToFileQuery`): file names
//! ranked, git grep asked and read back, and Go to File's query.

use std::collections::{HashMap, HashSet};

use crate::{fuzzy_score, is_space};

/// A line in a file that matched a content search.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ContentMatch {
    pub path: String,
    pub line: i64,
    pub text: String,
}

/// What a search kept, and whether there was more than that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found<T> {
    pub items: Vec<T>,
    /// Cut at a limit: more matched than `items`.
    pub cut: bool,
    /// The search itself failed.
    pub failed: bool,
    /// git refused the pattern, in its words; `failed` is set too.
    pub refused: Option<String>,
}

impl<T> Found<T> {
    pub fn new(items: Vec<T>, cut: bool) -> Found<T> {
        Found { items, cut, failed: false, refused: None }
    }

    pub fn nothing() -> Found<T> {
        Found::new(Vec::new(), false)
    }

    pub fn failure() -> Found<T> {
        Found { items: Vec::new(), cut: false, failed: true, refused: None }
    }
}

/// How far ⌘F reads a checkout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// File names ranked.
    pub names: usize,
    /// Lines a file.
    pub per_file: usize,
    /// Lines in all.
    pub lines: usize,
    /// git grep's output before it is stopped, in bytes.
    pub output: usize,
}

/// git grep's output before it is stopped.
pub const GREP_OUTPUT_LIMIT: usize = 256 * 1024;

impl Limits {
    /// All: a few of each.
    pub const ALL: Limits = Limits { names: 12, per_file: 3, lines: 50, output: GREP_OUTPUT_LIMIT };
    /// The Files and Notes scopes read wider.
    pub const WIDE: Limits =
        Limits { names: 100, per_file: 10, lines: 300, output: 4 * GREP_OUTPUT_LIMIT };
}

/// `NSString.lastPathComponent`.
fn last_path_component(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() { "" } else { "/" };
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// Best name matches for `query`: the file name counts more than the folders
/// above it; equal scores by `recent` (most recent first), then the files'
/// own order. Says whether more matched than `limit`.
pub fn ranked(files: &[String], query: &str, limit: usize, recent: &[String]) -> Found<String> {
    if query.is_empty() {
        return Found::nothing();
    }
    let mut recency: HashMap<&str, usize> = HashMap::new();
    for (index, path) in recent.iter().enumerate() {
        recency.entry(path.as_str()).or_insert(index);
    }
    let mut scored: Vec<(&String, i64, usize, usize)> = files
        .iter()
        .enumerate()
        .filter_map(|(offset, path)| {
            let by_name = fuzzy_score(query, last_path_component(path)).map(|it| it + 1_000_000);
            let by_path = fuzzy_score(query, path);
            let best = by_name.into_iter().chain(by_path).max()?;
            Some((path, best, recency.get(path.as_str()).copied().unwrap_or(usize::MAX), offset))
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));
    let cut = scored.len() > limit;
    Found::new(scored.into_iter().take(limit).map(|it| it.0.clone()).collect(), cut)
}

/// [`ranked`]'s names alone.
pub fn rank(files: &[String], query: &str, limit: usize, recent: &[String]) -> Vec<String> {
    ranked(files, query, limit, recent).items
}

/// How a content search reads its query: literal and case-insensitive unless
/// switched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// git grep's arguments for `query`: NUL between path, line and text; `-F` or
/// `-E`; `-i` unless Match Case; `-w` for Whole Word; a line more a file than
/// kept; the query after `-e`, never read as an option.
pub fn grep_arguments(query: &str, options: Options, per_file: usize) -> Vec<String> {
    let mut arguments: Vec<String> =
        ["grep", "-z", "-n", "-I", if options.regex { "-E" } else { "-F" }]
            .map(String::from)
            .to_vec();
    if !options.match_case {
        arguments.push("-i".into());
    }
    if options.whole_word {
        arguments.push("-w".into());
    }
    arguments.extend([
        "--no-color".into(),
        "--untracked".into(),
        format!("--max-count={}", per_file + 1),
        "-e".into(),
        query.into(),
    ]);
    arguments
}

/// What git said of a regular expression it couldn't read, as the line under
/// the chips; none when its error was something else.
pub fn regex_refusal(stderr: &str) -> Option<String> {
    let origins = ["fatal: -e option,", "fatal: command line,"];
    let line = stderr
        .split('\n')
        .filter(|it| !it.is_empty())
        .find(|line| origins.iter().any(|it| line.starts_with(it)))?;
    let plain = "Not a regular expression git can read";
    let Some(quote) = line.rfind("': ") else { return Some(plain.into()) };
    let reason = line[quote + 3..].trim_matches(is_space);
    Some(if reason.is_empty() { plain.into() } else { format!("{plain}: {reason}") })
}

/// At most `per_file` lines a file and `limit` in all, in git's order; cut
/// when a file had more, more were left over, or git was stopped.
pub fn collect(
    matches: &[ContentMatch],
    per_file: usize,
    limit: usize,
    stopped: bool,
) -> Found<ContentMatch> {
    let mut kept = Vec::new();
    let mut per_path: HashMap<&str, usize> = HashMap::new();
    let mut cut = stopped;
    for found in matches {
        let count = per_path.entry(found.path.as_str()).or_insert(0);
        *count += 1;
        if *count > per_file {
            cut = true;
            continue;
        }
        if kept.len() >= limit {
            cut = true;
            break;
        }
        kept.push(found.clone());
    }
    Found::new(kept, cut)
}

/// `git grep -z -n` output: path NUL line NUL text NEWLINE. A line of a file
/// with Windows' line endings ends `\r\n`: its `\r` is the file's, left out
/// of the text (Swift's reading takes the pair for one character and joins
/// the record with the next).
pub fn parse_grep(output: &str) -> Vec<ContentMatch> {
    output
        .split('\n')
        .filter(|it| !it.is_empty())
        .filter_map(|record| {
            let mut parts = record.splitn(3, '\0');
            let (path, line, text) = (parts.next()?, parts.next()?, parts.next()?);
            Some(ContentMatch {
                path: path.into(),
                line: swift_int(line)?,
                text: text.trim_end_matches('\r').trim_matches(is_space).into(),
            })
        })
        .collect()
}

/// Swift's `Int(String)`: digits with an optional sign, nothing else.
fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Output stopped at the limit: the last record may be cut, so what follows
/// its last line ending is dropped. Whether it was stopped, and the output.
pub fn stopped_output(output: &str, limit: usize) -> (bool, &str) {
    let stopped = output.len() >= limit;
    if stopped && let Some(end) = output.rfind('\n') {
        return (true, &output[..=end]);
    }
    (stopped, output)
}

/// What Go to File was asked: a name to rank, and the line and column after
/// a colon — `main.swift:12`, `main.swift:12:4`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoToFileQuery {
    pub name: String,
    pub line: Option<i64>,
    pub column: Option<i64>,
}

impl GoToFileQuery {
    pub fn parse(text: &str) -> GoToFileQuery {
        let trimmed = text.trim_matches(is_space);
        let mut parts: Vec<&str> = trimmed.split(':').collect();
        let mut numbers: Vec<i64> = Vec::new();
        // Up to two numbers off the end, line then column; a colon in a name
        // stays in it.
        while parts.len() > 1 && numbers.len() < 2 {
            let last = parts[parts.len() - 1];
            if last.is_empty() && numbers.is_empty() {
                // `name:` while the line is being typed.
                parts.pop();
                continue;
            }
            let Some(number) = swift_int(last.trim_matches(is_space)).filter(|it| *it >= 0) else {
                break;
            };
            numbers.insert(0, number);
            parts.pop();
        }
        GoToFileQuery {
            name: parts.join(":").trim_matches(is_space).to_string(),
            line: numbers.first().map(|it| (*it).max(1)),
            column: numbers.get(1).map(|it| (*it).max(1)),
        }
    }

    /// The picker's rows: ranked; with no name yet, the files used last, then
    /// the rest in order.
    pub fn ranked(&self, files: &[String], recent: &[String], limit: usize) -> Vec<String> {
        if !self.name.is_empty() {
            return rank(files, &self.name, limit, recent);
        }
        let mut rows: Vec<String> = recent.iter().take(limit).cloned().collect();
        let mut seen: HashSet<String> = rows.iter().cloned().collect();
        for file in files {
            if rows.len() >= limit {
                break;
            }
            if seen.insert(file.clone()) {
                rows.push(file.clone());
            }
        }
        rows
    }
}
