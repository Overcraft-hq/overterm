//! Writing Markdown, as Obsidian helps with it. Each is a function of the
//! text and answers with the changes to make, for an editor's buffer or a
//! closed file; nothing else of the note is touched.

use overterm_text::position::{line, line_start};
use overterm_text::{Change, Edit, LineEnding, Rope, Selection};

use crate::code;
use crate::parser;
use crate::yaml::{self, Value};

const BLANK: [char; 2] = [' ', '\t'];

/// A list item's line.
struct Item<'a> {
    indent: &'a str,
    marker: Marker<'a>,
    /// The blanks after the marker.
    space: &'a str,
    /// Its box: where the status is in the line, and what it is.
    task: Option<(usize, char)>,
    /// Where its words start.
    text: usize,
}

enum Marker<'a> {
    Bullet(&'a str),
    Number(u64, &'a str),
}

impl<'a> Item<'a> {
    fn of(line: &'a str) -> Option<Self> {
        let rest = line.trim_start_matches(BLANK);
        let indent = &line[..line.len() - rest.len()];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let sign = rest.get(digits..digits + 1)?;
        let marker = match sign {
            "-" | "*" | "+" if digits == 0 => Marker::Bullet(sign),
            "." | ")" if (1..=9).contains(&digits) => {
                Marker::Number(rest[..digits].parse().ok()?, sign)
            }
            _ => return None,
        };
        let rest = &rest[digits + 1..];
        let words = rest.trim_start_matches(BLANK);
        let space = &rest[..rest.len() - words.len()];
        if space.is_empty() {
            return None;
        }
        let task = words.strip_prefix('[').and_then(|inner| {
            let status = inner.chars().next()?;
            inner[status.len_utf8()..].strip_prefix(']')?;
            Some((line.len() - inner.len(), status))
        });
        Some(Self { indent, marker, space, task, text: line.len() - words.len() })
    }

    /// How the next one starts, and where this one's words do, past its box.
    fn next(&self, line: &str) -> (String, usize) {
        let boxed = self.task.and_then(|(at, status)| {
            let rest = &line[at + status.len_utf8() + 1..];
            let words = rest.trim_start_matches(BLANK);
            (words.len() < rest.len()).then(|| line.len() - words.len())
        });
        let marker = match self.marker {
            Marker::Bullet(sign) => sign.to_owned(),
            Marker::Number(number, sign) => format!("{}{sign}", number + 1),
        };
        let task = if boxed.is_some() { "[ ] " } else { "" };
        let next = format!("{}{marker}{}{task}", self.indent, self.space);
        (next, boxed.unwrap_or(self.text))
    }
}

/// `> `, `> > `: how the quote's next line starts, and where its words do.
fn quote(line: &str) -> Option<(String, usize)> {
    let start = line.len() - line.trim_start_matches(BLANK).len();
    let mut at = start;
    while line[at..].starts_with('>') {
        at += 1;
        at += usize::from(line[at..].starts_with(BLANK));
    }
    let space = if line[..at].ends_with(BLANK) { "" } else { " " };
    (at > start).then(|| (format!("{}{space}", &line[..at]), at))
}

fn line_text(text: &Rope, number: usize) -> (usize, String) {
    let start = line_start(text, number);
    let mut line = text.slice(start..line_start(text, number + 1)).to_string();
    line.truncate(line.trim_end_matches(['\n', '\r']).len());
    (start, line)
}

/// Return at the end of, or in, a list item, a task or a quote: the next one
/// is begun, a number one more, a task's box empty. On one with nothing
/// written its marker goes, and the list ends. None anywhere else, where
/// Return is Return.
pub fn newline(text: &Rope, selections: &[Selection]) -> Option<Edit> {
    let mut changes: Vec<Change> = Vec::new();
    for caret in selections {
        if !caret.is_empty() {
            return None;
        }
        let (start, line) = line_text(text, line(text, caret.start));
        let (next, words) = match Item::of(&line) {
            Some(item) => item.next(&line),
            None => quote(&line)?,
        };
        if caret.start < start + words || code::is_in_block(text, start) {
            return None;
        }
        if line[words..].trim().is_empty() {
            changes.push(Change::new(start..start + line.len(), ""));
        } else {
            let ending = LineEnding::for_new_lines(text);
            changes.push(Change::new(caret.clone(), format!("{ending}{next}")));
        }
    }
    changes.dedup();
    let is_in_order = changes.is_sorted_by(|one, next| one.range.end <= next.range.start);
    (!changes.is_empty() && is_in_order).then(|| Edit::carrying(changes, selections))
}

/// Toggle Task, on every line the selections touch: a box is ticked, or
/// emptied of any other status; a list item gets an empty box; any other line
/// becomes a task. Of several lines the empty ones stay so.
pub fn toggle_tasks(text: &Rope, selections: &[Selection]) -> Option<Edit> {
    let mut numbers: Vec<usize> = Vec::new();
    for selection in selections {
        let first = line(text, selection.start);
        let mut last = line(text, selection.end);
        // One that ends where a line starts doesn't take that line.
        if last > first && line_start(text, last) == selection.end {
            last -= 1;
        }
        numbers.extend(first..=last);
    }
    numbers.sort_unstable();
    numbers.dedup();
    let is_only = numbers.len() == 1;
    let change = |number| {
        let (start, line) = line_text(text, number);
        let words = line.trim_start_matches(BLANK);
        let indent = start + line.len() - words.len();
        Some(match Item::of(&line) {
            Some(Item { task: Some((at, status)), .. }) => {
                let range = start + at..start + at + status.len_utf8();
                Change::new(range, if status == ' ' { "x" } else { " " })
            }
            Some(item) => Change::new(start + item.text..start + item.text, "[ ] "),
            None if words.is_empty() && !is_only => return None,
            None => Change::new(indent..indent, "- [ ] "),
        })
    };
    let changes: Vec<Change> = numbers.into_iter().filter_map(change).collect();
    (!changes.is_empty()).then(|| Edit::carrying(changes, selections))
}

/// Bold (`**`) or italic (`_`) around each selection, which stays on the same
/// words. One between the marks already, or that holds them at its ends, has
/// them taken off; a caret gets an empty pair around it.
pub fn emphasize(text: &Rope, selections: &[Selection], mark: &str) -> Edit {
    let length = mark.len();
    let is_marked = |start: Option<usize>| {
        start.is_some_and(|start| text.bytes_at(start).take(length).eq(mark.bytes()))
    };
    let mut edit = Edit::default();
    let mut growth = 0isize;
    let mut end = 0;
    let mut selections = selections.to_vec();
    selections.sort_by_key(|selection| (selection.start, selection.end));
    for Selection { start, end: stop } in selections {
        if start < end {
            continue;
        }
        let before = start.checked_sub(length).filter(|before| *before >= end);
        let moved = |at: usize| at.saturating_add_signed(growth);
        let after;
        if start < stop && is_marked(before) && is_marked(Some(stop)) {
            edit.changes.push(Change::new(start - length..start, ""));
            edit.changes.push(Change::new(stop..stop + length, ""));
            after = moved(start) - length..moved(stop) - length;
            growth -= 2 * length as isize;
            end = stop + length;
        } else if stop - start >= 2 * length
            && is_marked(Some(start))
            && is_marked(Some(stop - length))
        {
            edit.changes.push(Change::new(start..start + length, ""));
            edit.changes.push(Change::new(stop - length..stop, ""));
            after = moved(start)..moved(stop) - 2 * length;
            growth -= 2 * length as isize;
            end = stop;
        } else {
            if start == stop {
                edit.changes.push(Change::new(start..start, mark.repeat(2)));
            } else {
                edit.changes.push(Change::new(start..start, mark));
                edit.changes.push(Change::new(stop..stop, mark));
            }
            after = moved(start) + length..moved(stop) + length;
            growth += 2 * length as isize;
            end = stop;
        }
        edit.selections.push(after);
    }
    edit
}

/// An address pasted over words of one line makes them a link to it.
pub fn paste_link(text: &Rope, selection: &Selection, pasted: &str) -> Option<Edit> {
    let is_address = |text: &str| {
        let text = text.to_ascii_lowercase();
        text.starts_with("http://") || text.starts_with("https://")
    };
    let address = pasted.trim();
    let breaks = |char: char| char.is_whitespace() || "<>()[]".contains(char);
    let is_whole = !address.ends_with("//") && !address.contains(breaks);
    if selection.is_empty() || !is_address(address) || !is_whole {
        return None;
    }
    let words = text.slice(selection.clone()).to_string();
    if words.contains('\n') || is_address(&words) {
        return None;
    }
    let change = Change::new(selection.clone(), format!("[{words}]({address})"));
    let end = selection.start + change.text.len();
    Some(Edit { changes: vec![change], selections: std::iter::once(end..end).collect() })
}

/// Ticks the task on `line`, or unticks one that is done. When its words are
/// given the line may be old: it is the nearest task that says them, and none
/// when no task does.
pub fn tick(text: &str, line: usize, words: Option<&str>) -> Option<Change> {
    let tasks = parser::parse(text).tasks;
    let task = match words {
        Some(words) => {
            let same = tasks.into_iter().filter(|task| task.text == words);
            same.min_by_key(|task| task.line.abs_diff(line))
        }
        None => tasks.into_iter().find(|task| task.line == line),
    }?;
    let mark = if task.is_done() { " " } else { "x" };
    Some(Change::new(task.status_range, mark))
}

/// Gives a note's property a value, or takes it away with None: only its own
/// lines are written, whatever the others hold and however they are said. A
/// note without properties gets them. None when nothing changes, and when
/// what is there isn't properties that can be read.
pub fn set_property(text: &str, name: &str, value: Option<&Value>) -> Option<Change> {
    let note = parser::parse(text);
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let said = value.map(|value| property_text(name, value).replace('\n', ending));
    let Some(front) = &note.front_matter else {
        return Some(Change::new(0..0, format!("---{ending}{}---{ending}", said?)));
    };
    let yaml = &text[front.yaml.clone()];
    let readable = matches!(yaml::parse(yaml), Ok(Value::Map(_) | Value::Null));
    if !readable || note.property(name) == value {
        return None;
    }
    // Its own line, and those under it, up to the next name.
    let mut own: Option<std::ops::Range<usize>> = None;
    let mut at = front.yaml.start;
    for line in yaml.split_inclusive('\n') {
        let end = at + line.len();
        let is_under = line.starts_with([' ', '\t', '-']) || line.trim().is_empty();
        match &mut own {
            Some(own) if is_under && own.end == at => own.end = end,
            None if key_of(line).as_deref() == Some(name) => own = Some(at..end),
            _ => {}
        }
        at = end;
    }
    let is_there = note.property(name).is_some();
    let range = match own {
        Some(own) => {
            // The empty lines after it are not its own.
            let block = &text[own.clone()];
            let kept = block.trim_end().len();
            let ending = block[kept..].find('\n').map_or(block.len(), |at| kept + at + 1);
            own.start..own.start + ending
        }
        // Said in a way this doesn't know, `{a: 1}` on one line.
        None if is_there => return None,
        None => front.yaml.end..front.yaml.end,
    };
    Some(Change::new(range, said.unwrap_or_default()))
}

/// The name a line of properties gives a value to.
fn key_of(line: &str) -> Option<String> {
    if line.starts_with([' ', '\t', '-', '#', '{']) {
        return None;
    }
    match yaml::parse(line).ok()? {
        Value::Map(pairs) => pairs.into_iter().next().map(|(name, _)| name),
        // `name: |`, `name: [` go on below.
        _ => None,
    }
    .or_else(|| line.split_once(':').map(|(name, _)| name.trim().to_owned()))
}

fn property_text(name: &str, value: &Value) -> String {
    let name = yaml_word(name);
    match value {
        Value::Null => format!("{name}:\n"),
        Value::List(items) if items.is_empty() => format!("{name}: []\n"),
        Value::List(items) => {
            let items = items.iter().map(|item| format!("  - {}\n", yaml_value(item)));
            format!("{name}:\n{}", items.collect::<String>())
        }
        value => format!("{name}: {}\n", yaml_value(value)),
    }
}

/// On one line; what is in a list or a map as JSON says it, which YAML reads.
fn yaml_value(value: &Value) -> String {
    match value {
        Value::Text(text) => yaml_word(text),
        value => value.to_json(),
    }
}

/// Text as it is where YAML reads the same text back, else in quotes.
pub(crate) fn yaml_word(text: &str) -> String {
    let is_plain = text.chars().all(|char| !char.is_control())
        && !text.contains(['"', '\\', ':', '#', '[', ']', '{', '}', ','])
        && !text.starts_with(|char: char| "-?!&*|>%@`'\" ".contains(char))
        && !text.ends_with(' ')
        && yaml::parse(text) == Ok(Value::Text(text.to_owned()));
    if is_plain { text.to_owned() } else { serde_json::Value::from(text).to_string() }
}
