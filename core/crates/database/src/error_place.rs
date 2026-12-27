//! Where in a statement its server says it failed: each engine's own words or
//! field, read into UTF-16 offsets of the text that was sent — a token, or the
//! line where only the line is known. Whatever doesn't fit that text is `None`:
//! no place is better than a wrong one. Swift's `SQLErrorPlace`.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::dialect::Dialect;
use crate::{parameters, sql, units};

type Place = Range<usize>;

// MARK: The engines

/// PostgreSQL's `position`: characters from 1, not bytes nor UTF-16.
pub fn postgres(position: Option<&str>, sql: &str) -> Option<Place> {
    let position: usize = position?.parse::<i64>().ok().filter(|it| *it >= 1)? as usize;
    let count = sql.chars().count();
    if position - 1 > count {
        return None;
    }
    let offset: usize = sql.chars().take(position - 1).map(char::len_utf16).sum();
    token(offset, sql)
}

/// `sqlite3_error_offset`: UTF-8 bytes from 0, -1 when it can't say. A name
/// the message gives must be there: a view's or a trigger's own text has
/// offsets too.
pub fn sqlite(offset: i64, message: &str, sql: &str) -> Option<Place> {
    let start = utf16_of_byte(offset, sql)?;
    let found = token(start, sql)?;
    for lead in [
        "no such column: ",
        "no such table: ",
        "no such function: ",
        "ambiguous column name: ",
        "near \"",
    ] {
        let Some(at) = message.find(lead) else { continue };
        let word = bare(&units::text(&units::of(sql), found.start, found.end)).to_lowercase();
        return (!word.is_empty() && message[at + lead.len()..].to_lowercase().contains(&word))
            .then_some(found);
    }
    Some(found)
}

static MYSQL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)near '(.*)' at line (\d+)\s*\z").expect("a pattern"));

/// `… near 'FROM t WHERE …' at line 2`: the text from the error on, cut at 80
/// — its place where that is certain, else the whole line.
pub fn mysql(message: &str, sql: &str) -> Option<Place> {
    let said = groups(&MYSQL, message)?;
    let number: usize = said[1].parse().ok()?;
    let ns = units::of(sql);
    let near = units::of(&said[0]);
    let whole = line(number, &ns)?;
    // Nothing left: the statement ended too soon.
    if near.is_empty() {
        return token(ns.len(), sql);
    }
    let is_there = |at: usize| at >= whole.start && at <= whole.end;
    if ns.ends_with(&near) && is_there(ns.len() - near.len()) {
        return token(ns.len() - near.len(), sql);
    }
    let mut found = Vec::new();
    let mut from = whole.start;
    while from <= whole.end && found.len() < 2 {
        let Some(next) = units::find(&ns, from, &near) else { break };
        if !is_there(next) {
            break;
        }
        found.push(next);
        from = next + 1;
    }
    if found.len() == 1 { token(found[0], sql) } else { trimmed(whole, &ns) }
}

static CLICKHOUSE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"failed at position (\d+)(?: \((end of query|'(?s:.*?)')\))?").expect("a pattern")
});

/// `failed at position 15 ('FORM') (line 1, col 15)`: bytes from 1, and the
/// text there, which must be the statement's.
pub fn clickhouse(message: &str, sql: &str) -> Option<Place> {
    let said = groups(&CLICKHOUSE, message)?;
    let position: i64 = said[0].parse().ok()?;
    if said[1] == "end of query" {
        return token(sql.encode_utf16().count(), sql);
    }
    let start = utf16_of_byte(position - 1, sql)?;
    let found = token(start, sql)?;
    if said[1].is_empty() {
        return Some(found);
    }
    let quoted = drop_ends(&said[1]);
    let ns = units::of(sql);
    (!quoted.is_empty() && units::text(&ns, start, ns.len()).starts_with(quoted.as_str()))
        .then_some(found)
}

/// The text without its first and last characters.
fn drop_ends(text: &str) -> String {
    let graphemes: Vec<&str> = text.graphemes(true).collect();
    if graphemes.len() < 2 {
        return String::new();
    }
    graphemes[1..graphemes.len() - 1].concat()
}

static BIGQUERY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r" at \[(\d+):(\d+)\]\.?\s*\z").expect("a pattern"));
static VIEW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bview\b").expect("a pattern"));

/// `… at [2:8]`: a line and a column of characters from 1, a tab going on to
/// the next multiple of 8. A view's own text has places too.
pub fn bigquery(message: &str, sql: &str) -> Option<Place> {
    let said = groups(&BIGQUERY, message)?;
    let number: usize = said[0].parse().ok()?;
    let column: usize = said[1].parse().ok()?;
    if column < 1 || VIEW.is_match(message) {
        return None;
    }
    let ns = units::of(sql);
    let whole = line(number, &ns)?;
    let mut at = 1;
    let mut offset = whole.start;
    for scalar in units::text(&ns, whole.start, whole.end).chars() {
        if at >= column {
            break;
        }
        at = if scalar == '\t' { ((at - 1) / 8 + 1) * 8 + 1 } else { at + 1 };
        offset += scalar.len_utf16();
    }
    if at == column { token(offset, sql) } else { None }
}

static DUCK_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\ALINE \d+: ").expect("a pattern"));
// ICU's `.` stops at any line end, and its `$` comes before one that ends the text.
static DUCK_SAID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\ALINE (\d+): ([^\n\x0B\x0C\r\x{85}\x{2028}\x{2029}]*)(?:\r\n|[\n\x0B\x0C\r\x{85}\x{2028}\x{2029}])?\z").expect("a pattern")
});

/// DuckDB draws it: `LINE 2: …the line` and a `^` under the place. The caret
/// counts columns on screen, so after anything but ASCII only the line is known.
pub fn duckdb(message: &str, sql: &str) -> Option<Place> {
    let lines: Vec<&str> = message.split('\n').collect();
    let at = lines.iter().rposition(|it| DUCK_LINE.is_match(it))?;
    let below: Vec<&str> = lines.get(at + 1)?.graphemes(true).collect();
    let caret = below.iter().position(|it| *it == "^")?;
    if !below[..caret].iter().all(|it| *it == " ") {
        return None;
    }
    let said = groups(&DUCK_SAID, lines[at])?;
    let number: usize = said[0].parse().ok()?;
    let ns = units::of(sql);
    let whole = line(number, &ns)?;
    let mut shown = said[1].clone();
    let mut column = caret as i64
        - (lines[at].encode_utf16().count() as i64 - shown.encode_utf16().count() as i64);
    // A long line is cut at both ends.
    let is_cut = shown.starts_with("...");
    if is_cut {
        shown = shown[3..].to_string();
        column -= 3;
    }
    if shown.ends_with("...") {
        shown.truncate(shown.len() - 3);
    }
    while shown
        .graphemes(true)
        .next_back()
        .is_some_and(|g| g.chars().next().is_some_and(char::is_whitespace))
    {
        let last = shown.graphemes(true).next_back().map_or(0, str::len);
        shown.truncate(shown.len() - last);
    }
    let shown_units = units::of(&shown);
    let place = find_in(&ns, &shown_units, &whole);
    let place = place.filter(|_| !shown.is_empty())?;
    if !(is_cut || place == whole.start) {
        return None;
    }
    let fits = column >= 0
        && (column as usize) <= shown_units.len()
        && {
            let before = units::text(&shown_units, 0, column as usize);
            before.is_ascii() && !before.contains('\t')
        }
        && (!is_cut || rfind_in(&ns, &shown_units, &whole) == Some(place));
    if !fits {
        return trimmed(whole, &ns);
    }
    token(place + column as usize, sql)
}

fn find_in(units: &[u16], needle: &[u16], within: &Range<usize>) -> Option<usize> {
    if needle.is_empty() || needle.len() > within.len() {
        return None;
    }
    units[within.clone()]
        .windows(needle.len())
        .position(|it| it == needle)
        .map(|at| within.start + at)
}

fn rfind_in(units: &[u16], needle: &[u16], within: &Range<usize>) -> Option<usize> {
    if needle.is_empty() || needle.len() > within.len() {
        return None;
    }
    units[within.clone()]
        .windows(needle.len())
        .rposition(|it| it == needle)
        .map(|at| within.start + at)
}

// MARK: From what was sent to what is written

/// The place in the statement as the console has it, its `:name`s not filled
/// in: one inside a value is the whole `:name`. `None` when the two don't match.
pub fn written(
    place: &Place,
    statement: &str,
    values: &HashMap<String, String>,
    dialect: Dialect,
    sent: &str,
) -> Option<Place> {
    struct Piece {
        sent: Range<usize>,
        written: Range<usize>,
        is_value: bool,
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let (mut from, mut to) = (0, 0);
    let mut add =
        |sent: usize, written: usize, is_value: bool, from: &mut usize, to: &mut usize| {
            pieces.push(Piece { sent: *to..*to + sent, written: *from..*from + written, is_value });
            *from += written;
            *to += sent;
        };
    for placeholder in sql::placeholders(statement) {
        let value = values.get(&placeholder.name)?;
        let plain = placeholder.range.start - from;
        add(plain, plain, false, &mut from, &mut to);
        add(
            parameters::value(value, dialect).encode_utf16().count(),
            placeholder.range.len(),
            true,
            &mut from,
            &mut to,
        );
    }
    let rest = statement.encode_utf16().count() - from;
    add(rest, rest, false, &mut from, &mut to);
    if to != sent.encode_utf16().count() || place.is_empty() || place.end > to {
        return None;
    }
    let piece = |offset: usize| pieces.iter().find(|it| it.sent.contains(&offset));
    let first = piece(place.start)?;
    let last = piece(place.end - 1)?;
    let start = if first.is_value {
        first.written.start
    } else {
        first.written.start + place.start - first.sent.start
    };
    let end = if last.is_value {
        last.written.end
    } else {
        last.written.start + place.end - last.sent.start
    };
    Some(start..end)
}

// MARK: Text

/// The grapheme around the unit at `at`, in units.
fn composed_at(units: &[u16], at: usize) -> Place {
    let text = String::from_utf16_lossy(units);
    let mut offset = 0;
    for grapheme in text.graphemes(true) {
        let length = grapheme.encode_utf16().count();
        if at < offset + length {
            return offset..offset + length;
        }
        offset += length;
    }
    at..at + 1
}

/// The word, the quoted name or the one character at `offset`; the last of
/// the statement when it is past what is written.
pub fn token(offset: usize, sql: &str) -> Option<Place> {
    let ns = units::of(sql);
    if offset > ns.len() {
        return None;
    }
    let is_space = |i: usize| matches!(ns[i], 0x20 | 0x09..=0x0D);
    let is_word = |i: usize| {
        let c = ns[i];
        (0x30..=0x39).contains(&c)
            || (0x41..=0x5A).contains(&c)
            || (0x61..=0x7A).contains(&c)
            || c == 0x5F
            || c > 0x7F
    };
    let mut end = ns.len();
    while end > 0 && is_space(end - 1) {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    if offset >= end {
        let mut start = end - 1;
        while start > 0 && is_word(start) && is_word(start - 1) {
            start -= 1;
        }
        return Some(if is_word(start) { start..end } else { composed_at(&ns, end - 1) });
    }
    let mut at = offset;
    while is_space(at) {
        at += 1;
    }
    let c = ns[at];
    if matches!(c, 0x22 | 0x27 | 0x60) {
        let line = units::line_range(&ns, at);
        let stop = end.min(line.end);
        if let Some(close) = (at + 1..stop).find(|i| ns[*i] == c) {
            return Some(at..close + 1);
        }
    }
    if !is_word(at) {
        return Some(composed_at(&ns, at));
    }
    let mut stop = at;
    while stop < end && is_word(stop) {
        stop += 1;
    }
    Some(at..stop)
}

/// The UTF-16 offset of a UTF-8 one; `None` past the end or inside a character.
fn utf16_of_byte(offset: i64, sql: &str) -> Option<usize> {
    let offset = usize::try_from(offset).ok()?;
    if offset > sql.len() || !sql.is_char_boundary(offset) {
        return None;
    }
    Some(sql[..offset].encode_utf16().count())
}

/// The nth line, from 1, without its end — `\n`'s, a `\r` before it left out.
fn line(number: usize, ns: &[u16]) -> Option<Place> {
    if number < 1 {
        return None;
    }
    let mut start = 0;
    for _ in 1..number {
        start = units::find(ns, start, &[0x0A])? + 1;
    }
    let mut end = units::find(ns, start, &[0x0A]).unwrap_or(ns.len());
    if end > start && ns[end - 1] == 0x0D {
        end -= 1;
    }
    Some(start..end)
}

/// A line without the space around it; `None` when that is all it is.
fn trimmed(range: Place, ns: &[u16]) -> Option<Place> {
    let text = units::text(ns, range.start, range.end);
    let lead: usize = text.chars().take_while(|c| c.is_whitespace()).map(char::len_utf16).sum();
    let body = units::trim_space(&text).encode_utf16().count();
    (body > 0).then_some(range.start + lead..range.start + lead + body)
}

fn bare(text: &str) -> &str {
    text.trim_matches(|c| matches!(c, '"' | '\'' | '`' | '[' | ']'))
}

fn groups(pattern: &Regex, text: &str) -> Option<Vec<String>> {
    let found = pattern.captures(text)?;
    Some(
        (1..found.len())
            .map(|at| found.get(at).map_or(String::new(), |it| it.as_str().to_string()))
            .collect(),
    )
}
