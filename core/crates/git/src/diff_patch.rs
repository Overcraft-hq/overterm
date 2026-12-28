//! A file's `git diff` cut into its header and its hunks (Swift's
//! `DiffPatch`), each kept exactly as git wrote it — a `\r` before a newline,
//! the `\ No newline at end of file` marker — so a hunk with the header in
//! front of it is a patch `git apply` takes; and a hunk cut down to the lines
//! a person picked, as `git add -p`'s edit does.

use std::collections::BTreeSet;
use std::fmt;

/// The lines, each with its own newline; a last line without one kept
/// without. Split on `\n` alone: a `\r` before it stays in the line.
fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// The text before the first `@@`, then each hunk from its `@@` to the next.
/// Nothing before a hunk — a binary file, a rename alone — no hunks.
pub fn split(diff: &str) -> (String, Vec<String>) {
    let mut header = String::new();
    let mut hunks = Vec::new();
    let mut current: Option<String> = None;
    for line in lines(diff) {
        if line.starts_with("@@") {
            hunks.extend(current.replace(line.to_owned()));
        } else if let Some(hunk) = current.as_mut() {
            hunk.push_str(line);
        } else {
            header.push_str(line);
        }
    }
    hunks.extend(current);
    (header, hunks)
}

/// One hunk as a patch of its own, ending in a newline as `git apply` wants.
pub fn patch(header: &str, hunk: &str) -> String {
    let text = format!("{header}{hunk}");
    if text.ends_with('\n') { text } else { text + "\n" }
}

fn has_new_side(header: &str) -> bool {
    header.contains("\n+++ ") || header.starts_with("+++ ")
}

/// Every hunk of `diff` as a patch of its own, in order.
pub fn patches(diff: &str) -> Vec<String> {
    let (header, hunks) = split(diff);
    if !has_new_side(&header) {
        return Vec::new();
    }
    hunks.iter().map(|hunk| patch(&header, hunk)).collect()
}

/// Which way picked lines are applied: forward to the old side (Stage), or
/// reversed from the new side (Unstage, Discard).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Reverse,
}

/// Why picked lines make no patch, as the pane says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubsetError(pub String);

impl fmt::Display for SubsetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SubsetError {}

/// `@@ -12,7 +12,9 @@ func x()`: both ranges (a count left out is 1) and
/// what follows them, its newline included.
struct HunkRange {
    old_start: i64,
    old_count: i64,
    new_start: i64,
    new_count: i64,
    tail: String,
}

impl HunkRange {
    fn read(line: &str) -> Option<HunkRange> {
        let after_open = line.strip_prefix("@@ -")?;
        let close = after_open.find(" @@")?;
        let parts: Vec<&str> = after_open[..close].split(' ').filter(|it| !it.is_empty()).collect();
        let [old, new] = parts.as_slice() else { return None };
        let new = new.strip_prefix('+')?;
        let pair = |text: &str| -> Option<(i64, i64)> {
            let numbers: Vec<&str> = text.split(',').collect();
            let start = crate::int(numbers[0])?;
            match numbers.as_slice() {
                [_] => Some((start, 1)),
                [_, count] => Some((start, crate::int(count)?)),
                _ => None,
            }
        };
        let ((old_start, old_count), (new_start, new_count)) = (pair(old)?, pair(new)?);
        Some(HunkRange {
            old_start,
            old_count,
            new_start,
            new_count,
            tail: after_open[close + 3..].to_owned(),
        })
    }
}

/// Foundation's `Character.isNewline`, for a character of a line's end.
fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// A one-hunk patch cut down to the picked lines: `selected` are indices
/// into the hunk's body (the lines after its `@@`, `\` markers counted); a
/// context line or a marker picked means nothing. Forward, an unpicked `+`
/// is left out and an unpicked `-` becomes context; reversed, the other way
/// round. A creation or a deletion that now leaves lines on the side it
/// emptied is written as a change to the file. Refused when nothing changed
/// is picked, or when lines would come after a last line with no newline.
pub fn subset(
    patch: &str,
    selected: &BTreeSet<usize>,
    direction: Direction,
) -> Result<String, SubsetError> {
    let refuse = |why: &str| Err(SubsetError(why.to_owned()));
    let (header, hunks) = split(patch);
    if hunks.len() != 1 || !has_new_side(&header) {
        return refuse("Not a patch of one hunk.");
    }
    let hunk_lines = lines(&hunks[0]);
    let Some(range) = hunk_lines.first().and_then(|it| HunkRange::read(it)) else {
        return refuse("The hunk's @@ line can't be read.");
    };
    let forward = direction == Direction::Forward;
    let mut body: Vec<String> = Vec::new();
    // Which side each line of `body` is on: old, new (both: context).
    let mut sides: Vec<(bool, bool)> = Vec::new();
    let (mut previous_kept, mut changed) = (false, false);
    for (index, line) in hunk_lines[1..].iter().enumerate() {
        let marker = line.chars().next().unwrap_or(' ');
        let picked = selected.contains(&index);
        let rest = &line[line.chars().next().map_or(0, char::len_utf8)..];
        match marker {
            '\\' => {
                if previous_kept {
                    body.push((*line).to_owned());
                    sides.push((false, false));
                }
            }
            '+' | '-' if picked => {
                body.push((*line).to_owned());
                sides.push(if marker == '+' { (false, true) } else { (true, false) });
                changed = true;
                previous_kept = true;
            }
            '+' => {
                previous_kept = !forward;
                if !forward {
                    body.push(format!(" {rest}"));
                    sides.push((true, true));
                }
            }
            '-' => {
                previous_kept = forward;
                if forward {
                    body.push(format!(" {rest}"));
                    sides.push((true, true));
                }
            }
            _ => {
                body.push((*line).to_owned());
                sides.push((true, true));
                previous_kept = true;
            }
        }
    }
    if !changed {
        return refuse("No added or removed line is picked.");
    }
    for (index, line) in body.iter().enumerate() {
        if !line.starts_with('\\') || index == 0 {
            continue;
        }
        let (old, new) = sides[index - 1];
        let after = &sides[index + 1..];
        if (old && after.iter().any(|it| it.0)) || (new && after.iter().any(|it| it.1)) {
            return refuse(
                "The file's last line has no newline, and these lines would come after it: pick the lines at the end of the hunk too, or take the whole hunk.",
            );
        }
    }
    let old_count = sides.iter().filter(|it| it.0).count() as i64;
    let new_count = sides.iter().filter(|it| it.1).count() as i64;
    // An empty side's start is the line before it.
    let start = |start: i64, was: i64, now: i64| match (was, now) {
        (0, now) if now > 0 => start + 1,
        (was, 0) if was > 0 => (start - 1).max(0),
        _ => start,
    };
    let old_start = start(range.old_start, range.old_count, old_count);
    let new_start = start(range.new_start, range.new_count, new_count);
    let emptied = if forward {
        (new_count > 0).then_some("+++ /dev/null")
    } else {
        (old_count > 0).then_some("--- /dev/null")
    };
    let header = rewritten(&header, emptied);
    let at = format!("@@ -{old_start},{old_count} +{new_start},{new_count} @@{}", range.tail);
    Ok(self::patch(&header, &(at + &body.concat())))
}

/// A creation's or a deletion's header as a change to the file: the side
/// named `/dev/null` given the file's name again, the mode and `index`
/// lines left out.
fn rewritten(header: &str, emptied: Option<&str>) -> String {
    let Some(emptied) = emptied else { return header.to_owned() };
    let header_lines = lines(header);
    let is_emptied =
        |line: &str| line.strip_prefix(emptied).is_some_and(|rest| rest.chars().all(is_newline));
    if !header_lines.iter().any(|line| is_emptied(line)) {
        return header.to_owned();
    }
    let other_prefix = if emptied.starts_with("+++") { "--- " } else { "+++ " };
    let Some(other) = header_lines.iter().find(|it| it.starts_with(other_prefix)) else {
        return header.to_owned();
    };
    let mut name = other[4..].to_owned();
    let (from, to) = if emptied.starts_with("+++") { ("a/", "b/") } else { ("b/", "a/") };
    if let Some(rest) = name.strip_prefix(&format!("\"{from}")) {
        name = format!("\"{to}{rest}");
    } else if let Some(rest) = name.strip_prefix(from) {
        name = format!("{to}{rest}");
    }
    let replacement = format!("{}{name}", &emptied[..4]);
    header_lines
        .into_iter()
        .filter(|line| {
            !line.starts_with("new file mode ")
                && !line.starts_with("deleted file mode ")
                && !line.starts_with("index ")
        })
        .map(|line| if is_emptied(line) { replacement.clone() } else { line.to_owned() })
        .collect()
}
