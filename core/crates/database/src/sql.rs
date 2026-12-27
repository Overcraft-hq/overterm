//! SQL as text: where its statements are, what a statement does, what an agent
//! may run unasked, and what the caret is in the middle of writing. No
//! database is asked. Places are UTF-16 offsets (`Range<usize>` of units).
//!
//! Swift's `SQLText`, answer for answer (`Tests/Answers/database`).

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::units;

const QUOTE: u16 = 0x27;
const DOUBLE: u16 = 0x22;
const BACKTICK: u16 = 0x60;
const DASH: u16 = 0x2D;
const HASH: u16 = 0x23;
const SLASH: u16 = 0x2F;
const STAR: u16 = 0x2A;
const DOLLAR: u16 = 0x24;
const SEMICOLON: u16 = 0x3B;
const COLON: u16 = 0x3A;
const BACKSLASH: u16 = 0x5C;

fn at(units: &[u16], i: usize) -> u16 {
    units.get(i).copied().unwrap_or(0)
}

fn block_comment_end(units: &[u16], i: usize) -> usize {
    units::find(units, i + 2, &[STAR, SLASH]).map_or(units.len(), |close| close + 2)
}

/// Past a quoted string or name that starts at `i`: a doubled quote is the
/// quote itself, a backslash escapes in strings (MySQL's), never in a
/// backtick name.
fn skip_quoted(units: &[u16], i: usize, quote: u16) -> usize {
    let mut j = i + 1;
    while j < units.len() {
        let c = units[j];
        if c == BACKSLASH && quote != BACKTICK {
            j += 2;
            continue;
        }
        if c == quote {
            if j + 1 < units.len() && units[j + 1] == quote {
                j += 2;
                continue;
            }
            return j + 1;
        }
        j += 1;
    }
    units.len()
}

fn skip_line(units: &[u16], i: usize) -> usize {
    units::find(units, i, &[0x0A]).unwrap_or(units.len())
}

/// Past a PostgreSQL `$tag$ … $tag$` body that starts at `i`; `None` when
/// what starts there isn't one.
fn skip_dollar_quoted(units: &[u16], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while j < units.len() {
        let c = units[j];
        if c == DOLLAR {
            break;
        }
        if !(ascii_alphanumeric(c) || c == 0x5F) {
            return None;
        }
        j += 1;
    }
    if j >= units.len() {
        return None;
    }
    let tag = &units[i..=j];
    Some(units::find(units, j + 1, tag).map_or(units.len(), |close| close + tag.len()))
}

fn ascii_letter(c: u16) -> bool {
    (0x41..=0x5A).contains(&c) || (0x61..=0x7A).contains(&c)
}

fn ascii_alphanumeric(c: u16) -> bool {
    ascii_letter(c) || (0x30..=0x39).contains(&c)
}

/// A word's unit in completion and the agent's reading: ASCII letters,
/// digits, `_`, and anything past ASCII.
fn is_word(c: u16) -> bool {
    ascii_alphanumeric(c) || c == 0x5F || c > 0x7F
}

/// What the scan passes over before looking at a unit: a string, a quoted
/// name, a comment, a `$tag$` body. Where it ends, if one starts at `i`.
fn skipped(units: &[u16], i: usize) -> Option<usize> {
    let c = units[i];
    match c {
        QUOTE | DOUBLE | BACKTICK => Some(skip_quoted(units, i, c)),
        DASH if at(units, i + 1) == DASH => Some(skip_line(units, i)),
        HASH => Some(skip_line(units, i)),
        SLASH if at(units, i + 1) == STAR => Some(block_comment_end(units, i)),
        DOLLAR => skip_dollar_quoted(units, i),
        _ => None,
    }
}

fn trimmed(units: &[u16], range: Range<usize>) -> Range<usize> {
    let (mut start, mut end) = (range.start, range.end);
    while start < end && units::is_space(units[start]) {
        start += 1;
    }
    while end > start && units::is_space(units[end - 1]) {
        end -= 1;
    }
    start..end
}

/// The statements of `text`, each one's range without its `;` and the space
/// around it. A `;` inside a string, a quoted name, a comment or a PostgreSQL
/// `$tag$…$tag$` body doesn't end one.
pub fn statements(text: &str) -> Vec<Range<usize>> {
    statements_of(&units::of(text))
}

fn statements_of(units: &[u16]) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut add = |start: usize, end: usize| {
        let range = trimmed(units, start..end);
        if !range.is_empty() {
            ranges.push(range);
        }
    };
    let (mut start, mut i) = (0, 0);
    while i < units.len() {
        if let Some(end) = skipped(units, i) {
            i = end;
            continue;
        }
        if units[i] == SEMICOLON {
            add(start, i);
            start = i + 1;
        }
        i += 1;
    }
    add(start, units.len());
    ranges
}

/// The statement the caret is in — or, between two, the one it just left.
pub fn statement_at(caret: usize, text: &str) -> Option<Range<usize>> {
    let all = statements(text);
    if let Some(inside) = all.iter().find(|it| caret >= it.start && caret <= it.end) {
        return Some(inside.clone());
    }
    all.iter().rev().find(|it| it.end <= caret).or(all.first()).cloned()
}

/// `range` of `text`, cut by UTF-16 units.
pub fn substring(text: &str, range: &Range<usize>) -> String {
    units::text(&units::of(text), range.start, range.end)
}

// MARK: Parameters (DB-G7)

/// A `:name` in a statement, where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placeholder {
    pub name: String,
    pub range: Range<usize>,
}

/// The `:name` placeholders of `text`, in order — outside strings, quoted
/// names, comments and `$tag$` bodies. Never PostgreSQL's `::type` cast,
/// MySQL's `:=`, an array slice's `[1:n]`, nor `$1` or `?`.
pub fn placeholders(text: &str) -> Vec<Placeholder> {
    let units = units::of(text);
    let length = units.len();
    let name_start = |c: u16| ascii_letter(c) || c == 0x5F;
    let name_char = |c: u16| name_start(c) || (0x30..=0x39).contains(&c);
    let mut found = Vec::new();
    let mut i = 0;
    while i < length {
        if let Some(end) = skipped(&units, i) {
            i = end;
            continue;
        }
        if units[i] == COLON {
            if at(&units, i + 1) == COLON {
                i += 2;
                continue;
            }
            let before = if i > 0 { units[i - 1] } else { 0x20 };
            if i + 1 < length && name_start(units[i + 1]) && !name_char(before) && before != 0x5D {
                let mut end = i + 1;
                while end < length && name_char(units[end]) {
                    end += 1;
                }
                found.push(Placeholder { name: units::text(&units, i + 1, end), range: i..end });
                i = end;
                continue;
            }
        }
        i += 1;
    }
    found
}

/// `text` with each placeholder replaced by `value(name)`; one it gives
/// `None` for kept.
pub fn replacing_placeholders(text: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut units = units::of(text);
    for placeholder in placeholders(text).iter().rev() {
        if let Some(replacement) = value(&placeholder.name) {
            units.splice(placeholder.range.clone(), replacement.encode_utf16());
        }
    }
    String::from_utf16_lossy(&units)
}

// MARK: What a statement does

fn is_newline(grapheme: &str) -> bool {
    grapheme.chars().next().is_some_and(|c| {
        matches!(c, '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    })
}

fn first_is(grapheme: &str, test: impl Fn(char) -> bool) -> bool {
    grapheme.chars().next().is_some_and(test)
}

/// Its first word, upper-cased, comments skipped: SELECT, INSERT, WITH…
pub fn verb(statement: &str) -> String {
    let mut text = statement;
    loop {
        text = drop_graphemes(text, |g| first_is(g, char::is_whitespace));
        if text.starts_with("--") || text.starts_with('#') {
            text = drop_graphemes(text, |g| !is_newline(g));
        } else if let Some(rest) =
            text.strip_prefix("/*").and(text.find("*/").map(|at| &text[at + 2..]))
        {
            text = rest;
        } else {
            break;
        }
    }
    let word: String =
        text.graphemes(true).take_while(|g| first_is(g, char::is_alphabetic)).collect();
    word.to_uppercase()
}

fn drop_graphemes(text: &str, test: impl Fn(&str) -> bool) -> &str {
    match text.grapheme_indices(true).find(|(_, grapheme)| !test(grapheme)) {
        Some((at, _)) => &text[at..],
        None => "",
    }
}

/// Statements that only read. Everything else is refused on a read-only
/// connection. WITH counts as a read: the database's own read-only mode
/// catches a CTE that writes.
pub fn only_reads(statement: &str) -> bool {
    ["SELECT", "WITH", "SHOW", "DESCRIBE", "DESC", "EXPLAIN", "VALUES", "TABLE", "PRAGMA"]
        .contains(&verb(statement).as_str())
}

static WHERE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bWHERE\b").expect("a pattern"));

/// Why a statement should be asked about first; `None` when it needn't be.
pub fn danger(statement: &str) -> Option<String> {
    let verb = verb(statement);
    let upper = stripped(statement).to_uppercase();
    match verb.as_str() {
        "DROP" => {
            let words = space_separated(&upper);
            let named: Vec<&str> = words.iter().skip(1).take(2).map(String::as_str).collect();
            Some(format!("It drops {}.", named.join(" ").to_lowercase()))
        }
        "TRUNCATE" => Some("It empties the table.".into()),
        "DELETE" | "UPDATE" if !WHERE.is_match(&upper) => Some(format!(
            "It has no WHERE: every row of the table is {}.",
            if verb == "DELETE" { "deleted" } else { "changed" }
        )),
        _ => None,
    }
}

/// The words between spaces, as Swift splits on the character " ": a space
/// that carries a combining mark is no space.
fn space_separated(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    for grapheme in text.graphemes(true) {
        if grapheme == " " {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
        } else {
            word.push_str(grapheme);
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// The statement with its strings and comments blanked — so a WHERE in a
/// string isn't taken for one. A unit of a surrogate pair is copied alone, so
/// reads as U+FFFD, as Swift's does.
pub fn stripped(statement: &str) -> String {
    let units = units::of(statement);
    let mut out = String::new();
    let mut i = 0;
    while i < units.len() {
        let c = units[i];
        if c == QUOTE || c == DOUBLE {
            i = skip_quoted(&units, i, c);
            out.push_str(" ''");
            continue;
        }
        if c == DASH && at(&units, i + 1) == DASH {
            i = skip_line(&units, i);
            continue;
        }
        if c == SLASH && at(&units, i + 1) == STAR {
            i = block_comment_end(&units, i);
            // `DELETE/**/FROM` is two words.
            out.push(' ');
            continue;
        }
        out.push_str(&units::text(&units, i, i + 1));
        i += 1;
    }
    out
}

// MARK: Completion

/// What the caret is in the middle of writing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompletionContext {
    /// A table (or view) — after FROM, JOIN, INTO, UPDATE, TABLE.
    Table { schema: Option<String>, prefix: String },
    /// A column of `table` — after `alias.` or `table.`.
    QualifiedColumn { table: String, prefix: String },
    /// Anything: a keyword, a column of the statement's tables, a table.
    Any { prefix: String },
}

/// The words after which a table is named.
pub const TABLE_KEYWORDS: [&str; 7] =
    ["FROM", "JOIN", "INTO", "UPDATE", "TABLE", "DESCRIBE", "DESC"];

/// From the statement's text up to the caret.
pub fn completion_context(before: &str) -> CompletionContext {
    let units = units::of(before);
    let mut start = units.len();
    while start > 0 && is_word(units[start - 1]) {
        start -= 1;
    }
    let prefix = units::text(&units, start, units.len());
    let after_table =
        |text: &str| last_keyword(text).is_some_and(|it| TABLE_KEYWORDS.contains(&it.as_str()));
    if start > 0 && units[start - 1] == 0x2E {
        let mut qualifier_start = start - 1;
        while qualifier_start > 0 && {
            let c = units[qualifier_start - 1];
            is_word(c) || c == DOUBLE || c == BACKTICK
        } {
            qualifier_start -= 1;
        }
        let qualifier = unquote(&units::text(&units, qualifier_start, start - 1)).to_string();
        if after_table(&units::text(&units, 0, qualifier_start)) {
            return CompletionContext::Table { schema: Some(qualifier), prefix };
        }
        return CompletionContext::QualifiedColumn { table: qualifier, prefix };
    }
    if after_table(&units::text(&units, 0, start)) {
        return CompletionContext::Table { schema: None, prefix };
    }
    CompletionContext::Any { prefix }
}

/// The word before the caret's word, upper-cased; `None` when what is before
/// it isn't a word (a comma, a parenthesis).
fn last_keyword(text: &str) -> Option<String> {
    let trimmed = units::trim_space(text);
    let word: Vec<&str> =
        trimmed.graphemes(true).rev().take_while(|g| first_is(g, char::is_alphabetic)).collect();
    if word.is_empty() {
        return None;
    }
    Some(word.into_iter().rev().collect::<String>().to_uppercase())
}

/// A table a statement names, with what it is called in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedTable {
    pub name: String,
    pub schema: Option<String>,
    pub alias: Option<String>,
}

// ICU's `\s` (Foundation's regular expressions), not Rust's: no U+000B, no U+0085.
static TABLES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(?:FROM|JOIN|UPDATE|INTO)[\t\n\f\r\p{Z}]+((?:[`"]?[\w$]+[`"]?\.)?[`"]?[\w$]+[`"]?)(?:[\t\n\f\r\p{Z}]+(?:AS[\t\n\f\r\p{Z}]+)?([A-Za-z_][\w$]*))?"#)
        .expect("a pattern")
});

/// The tables a statement names, with what they are called in it:
/// `FROM orders o JOIN public.users AS u` → o: orders, u: public.users.
pub fn tables(statement: &str) -> Vec<NamedTable> {
    const RESERVED: [&str; 23] = [
        "WHERE", "JOIN", "LEFT", "RIGHT", "INNER", "OUTER", "FULL", "CROSS", "ON", "USING",
        "GROUP", "ORDER", "LIMIT", "SET", "VALUES", "SELECT", "UNION", "HAVING", "WINDOW",
        "OFFSET", "NATURAL", "LATERAL", "AS",
    ];
    let text = stripped(statement);
    TABLES
        .captures_iter(&text)
        .map(|found| {
            let qualified = found.get(1).map_or("", |it| it.as_str());
            let parts: Vec<String> = qualified
                .split('.')
                .filter(|it| !it.is_empty())
                .map(|it| unquote(it).to_string())
                .collect();
            let alias = found
                .get(2)
                .map(|it| it.as_str().to_string())
                .filter(|it| !RESERVED.contains(&it.to_uppercase().as_str()));
            NamedTable {
                name: parts.last().cloned().unwrap_or_else(|| qualified.to_string()),
                schema: if parts.len() > 1 { parts.first().cloned() } else { None },
                alias,
            }
        })
        .collect()
}

/// A name without the quotes around it: `"…"`, `` `…` ``, `[…]`.
pub fn unquote(name: &str) -> &str {
    name.trim_matches(|c| matches!(c, '"' | '`' | '[' | ']'))
}

/// The keywords completion offers, the common ones.
pub const KEYWORDS: [&str; 61] = [
    "SELECT",
    "FROM",
    "WHERE",
    "AND",
    "OR",
    "NOT",
    "IN",
    "IS",
    "NULL",
    "LIKE",
    "ILIKE",
    "BETWEEN",
    "EXISTS",
    "JOIN",
    "LEFT JOIN",
    "RIGHT JOIN",
    "INNER JOIN",
    "FULL JOIN",
    "CROSS JOIN",
    "ON",
    "USING",
    "GROUP BY",
    "ORDER BY",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "DISTINCT",
    "AS",
    "CASE",
    "WHEN",
    "THEN",
    "ELSE",
    "END",
    "UNION",
    "UNION ALL",
    "INSERT INTO",
    "VALUES",
    "UPDATE",
    "SET",
    "DELETE FROM",
    "CREATE TABLE",
    "ALTER TABLE",
    "DROP TABLE",
    "WITH",
    "RETURNING",
    "COUNT",
    "SUM",
    "AVG",
    "MIN",
    "MAX",
    "COALESCE",
    "CAST",
    "NOW()",
    "CURRENT_DATE",
    "ASC",
    "DESC",
    "TRUE",
    "FALSE",
    "EXPLAIN",
    "DESCRIBE",
    "SHOW TABLES",
];

// MARK: What an agent may run unasked

static WRITES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(INSERT|UPDATE|DELETE|MERGE|DROP|ALTER|CREATE|TRUNCATE|GRANT|REVOKE|COPY|CALL|INTO)\b",
    )
    .expect("a pattern")
});
static RUNS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(EXECUTE|REFRESH)\b").expect("a pattern"));
// ICU's `\s`, and its `$`: the end, or before a line's end that ends the text.
static PRAGMA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\A[\t\n\f\r\p{Z}]*PRAGMA[\t\n\f\r\p{Z}]+(?:\w+[\t\n\f\r\p{Z}]*\.[\t\n\f\r\p{Z}]*)?(\w+)[\t\n\f\r\p{Z}]*([=(]|;|(?:\r\n|[\n\x0B\x0C\r\x{85}\x{2028}\x{2029}])?\z)",
    )
    .expect("a pattern")
});

/// Whether an agent's statement only reads, judged more strictly than a
/// person's: a WITH that hides a write, an INTO, a PRAGMA that sets, and a
/// second statement write. A read-only connection is the database's own
/// guarantee; this is text.
pub fn agent_reads(statement: &str) -> bool {
    if !only_reads(statement) {
        return false;
    }
    let upper = agent_text(statement);
    if !is_one(&upper) || WRITES.is_match(&upper) {
        return false;
    }
    match verb(statement).as_str() {
        // EXPLAIN ANALYZE runs what it explains.
        "EXPLAIN" => !RUNS.is_match(&upper),
        "PRAGMA" => pragma_reads(&upper),
        _ => true,
    }
}

/// What an agent's statement is judged by, upper-cased: itself without its
/// strings and comments where every engine finds those in the same places,
/// else all of it.
pub fn agent_text(statement: &str) -> String {
    if reads_alike(statement) { stripped(statement) } else { statement.to_string() }.to_uppercase()
}

/// No `;` but at its end.
pub fn is_one(text: &str) -> bool {
    !text.trim_matches(|c| c == ';' || units::is_space_char(c)).contains(';')
}

/// Whether every engine finds this text's strings, names and comments in the
/// same places. A backslash ends no string in PostgreSQL and escapes its quote
/// in MySQL; `#`, `$tag$`, `[…]`, `/*!`, a comment in a comment, a lone
/// carriage return after `--`: each is read two ways.
pub fn reads_alike(statement: &str) -> bool {
    let units = units::of(statement);
    let count = units.len();
    let at = |i: usize| at(&units, i);
    let marks =
        |c: u16| matches!(c, QUOTE | DOUBLE | BACKTICK | SEMICOLON | BACKSLASH | HASH | DOLLAR);
    let starts_comment =
        |i: usize| at(i) == DASH && at(i + 1) == DASH || at(i) == SLASH && at(i + 1) == STAR;
    // The next `close`, with nothing on the way that would mean something outside.
    let plain_end = |start: usize, close: u16| -> Option<usize> {
        let mut j = start;
        while j < count && units[j] != close {
            if marks(units[j]) || starts_comment(j) {
                return None;
            }
            j += 1;
        }
        (j < count).then_some(j)
    };
    let mut i = 0;
    // Up to here brackets are known to close.
    let mut closed = 0;
    while i < count {
        let c = units[i];
        match c {
            QUOTE | DOUBLE => {
                // BigQuery's '''…''' holds single ones.
                if at(i + 1) == c && at(i + 2) == c {
                    return false;
                }
                let mut j = i + 1;
                while at(j) != c || at(j + 1) == c {
                    if j >= count || units[j] == BACKSLASH {
                        return false;
                    }
                    j += if units[j] == c { 2 } else { 1 };
                }
                i = j + 1;
            }
            BACKTICK => match plain_end(i + 1, c) {
                Some(end) => i = end + 1,
                None => return false,
            },
            0x5B => {
                // [ — a name in SQLite, an array elsewhere.
                if i >= closed {
                    match plain_end(i + 1, 0x5D) {
                        Some(end) => closed = end,
                        None => return false,
                    }
                }
                i += 1;
            }
            DASH if at(i + 1) == DASH => {
                // `5--1` is a sum to MySQL.
                if i + 2 < count && at(i + 2) > 0x20 {
                    return false;
                }
                while i < count && units[i] != 0x0A {
                    if units[i] == 0x0D && at(i + 1) != 0x0A {
                        return false;
                    }
                    i += 1;
                }
            }
            SLASH if at(i + 1) == STAR => {
                // MySQL runs what is in `/*! … */`, MariaDB in `/*M! … */`.
                if at(i + 2) == 0x21 || at(i + 2) == 0x4D && at(i + 3) == 0x21 {
                    return false;
                }
                i += 2;
                while at(i) != STAR || at(i + 1) != SLASH {
                    if i >= count || starts_comment(i) && at(i) == SLASH {
                        return false;
                    }
                    i += 1;
                }
                i += 2;
            }
            SLASH if at(i + 1) == SLASH => return false,
            DOLLAR => {
                let mut j = i + 1;
                while j < count && is_word(units[j]) {
                    j += 1;
                }
                if at(j) == DOLLAR {
                    return false;
                }
                i = j;
            }
            0 | HASH | BACKSLASH => return false,
            // ‘ ’ “ ” are quotes to ClickHouse.
            0x2018 | 0x2019 | 0x201C | 0x201D => return false,
            _ => i += 1,
        }
    }
    true
}

fn pragma_reads(upper: &str) -> bool {
    // SQLite's PRAGMAs that look something up: what stands in their
    // parentheses is what for. Any other sets it.
    const LOOKUPS: [&str; 10] = [
        "TABLE_INFO",
        "TABLE_XINFO",
        "TABLE_LIST",
        "INDEX_LIST",
        "INDEX_INFO",
        "INDEX_XINFO",
        "FOREIGN_KEY_LIST",
        "FOREIGN_KEY_CHECK",
        "INTEGRITY_CHECK",
        "QUICK_CHECK",
    ];
    // Those that do something by their name alone.
    const ACTS: [&str; 4] = ["OPTIMIZE", "WAL_CHECKPOINT", "INCREMENTAL_VACUUM", "SHRINK_MEMORY"];
    let Some(found) = PRAGMA.captures(upper) else { return false };
    let name = found.get(1).map_or("", |it| it.as_str());
    match found.get(2).map_or("", |it| it.as_str()) {
        "=" => false,
        "(" => LOOKUPS.contains(&name),
        _ => !ACTS.contains(&name),
    }
}

// MARK: Tokens

/// One piece of a statement as its words are read: comments are gone, a string
/// is only a string, a quoted name is the name it quotes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    /// An unquoted word — a keyword or a name — as written.
    Word(String),
    /// A name in `"…"`, `` `…` `` or `[…]`, without its quotes.
    Quoted(String),
    /// A string literal or a `$tag$…$tag$` body.
    String,
    /// Anything else, one character: `.`, `,`, `(`, `)`, `;`…
    Symbol(char),
}

impl Token {
    /// The word upper-cased; `None` for anything but a word.
    pub fn keyword(&self) -> Option<String> {
        match self {
            Token::Word(word) => Some(word.to_uppercase()),
            _ => None,
        }
    }

    /// The name it gives, quoted or not; `None` for a string or a symbol.
    pub fn name(&self) -> Option<&str> {
        match self {
            Token::Word(name) | Token::Quoted(name) => Some(name),
            _ => None,
        }
    }
}

/// How many tokens [`tokens`] reads unless told.
pub const TOKEN_LIMIT: usize = 4_000;

/// The statement's first `limit` tokens — skipping what [`statements`] skips:
/// strings, comments, `$tag$` bodies.
pub fn tokens(statement: &str, limit: usize) -> Vec<Token> {
    let units = units::of(statement);
    let length = units.len();
    let word = |c: u16| ascii_alphanumeric(c) || c == 0x5F || c == DOLLAR || c > 0x7F;
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < length && tokens.len() < limit {
        let c = units[i];
        match c {
            QUOTE => {
                i = skip_quoted(&units, i, c);
                tokens.push(Token::String);
            }
            DOUBLE | BACKTICK => {
                let end = skip_quoted(&units, i, c);
                let inner_end =
                    (i + 1 + (end.min(length) as isize - i as isize - 2).max(0) as usize)
                        .min(length);
                let inner = units::text(&units, i + 1, inner_end);
                let quote = char::from_u32(u32::from(c)).unwrap_or('"').to_string();
                tokens.push(Token::Quoted(inner.replace(&quote.repeat(2), &quote)));
                i = end;
            }
            0x5B => {
                let end = units::find(&units, i + 1, &[0x5D]).unwrap_or(length);
                tokens.push(Token::Quoted(units::text(&units, i + 1, end)));
                i = length.min(end + 1);
            }
            DASH if at(&units, i + 1) == DASH => i = skip_line(&units, i),
            HASH => i = skip_line(&units, i),
            SLASH if at(&units, i + 1) == STAR => i = block_comment_end(&units, i),
            DOLLAR if skip_dollar_quoted(&units, i).is_some() => {
                i = skip_dollar_quoted(&units, i).unwrap_or(length);
                tokens.push(Token::String);
            }
            _ if units::is_space(c) => i += 1,
            _ if word(c) => {
                let mut end = i + 1;
                while end < length && word(units[end]) {
                    end += 1;
                }
                tokens.push(Token::Word(units::text(&units, i, end)));
                i = end;
            }
            _ => {
                tokens.push(Token::Symbol(char::from_u32(u32::from(c)).unwrap_or(' ')));
                i += 1;
            }
        }
    }
    tokens
}
