//! A statement cut into tokens that know where they are, as its engine reads
//! it — for rewriting one in place. Where engines or their settings read the
//! same text two ways, it refuses rather than guesses: a clause put in the
//! wrong place is worse than none. Swift's `SQLScanner`.

use std::ops::Range;

use crate::dialect::{Dialect, Engine};
use crate::units;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Word,
    Number,
    String,
    Name,
    Symbol,
    LineComment,
    BlockComment,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    /// As written, its quotes with it.
    pub text: String,
    /// Where, in UTF-16 units.
    pub range: Range<usize>,
    /// The name it gives, unquoted; `None` for anything but a word or a quoted name.
    pub name: Option<String>,
}

impl Token {
    pub fn is_comment(&self) -> bool {
        matches!(self.kind, Kind::LineComment | Kind::BlockComment)
    }

    /// An unquoted word upper-cased; "" for anything else.
    pub fn keyword(&self) -> String {
        if self.kind == Kind::Word { self.text.to_uppercase() } else { String::new() }
    }
}

/// Why text isn't read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    OpenString,
    OpenName,
    OpenComment,
    /// `/*! … */`, which MySQL runs.
    VersionedComment,
    /// Read one way by one engine or setting, another way by the next: what it is.
    Ambiguous(&'static str),
}

fn is_word(c: u16) -> bool {
    (0x30..=0x39).contains(&c)
        || (0x41..=0x5A).contains(&c)
        || (0x61..=0x7A).contains(&c)
        || c == 0x5F
        || c == 0x24
        || c > 0x7F
}

fn word_end(units: &[u16], start: usize) -> usize {
    let mut j = start;
    while j < units.len() && is_word(units[j]) {
        j += 1;
    }
    j
}

/// Where a line comment ends; `None` when a lone CR is in it — an end to
/// PostgreSQL, not to the others.
fn line_end(units: &[u16], start: usize) -> Option<usize> {
    let mut end = units::find(units, start, &[0x0A]).unwrap_or(units.len());
    if end > start && end < units.len() && units[end - 1] == 0x0D {
        end -= 1;
    }
    (!units[start..end].contains(&0x0D)).then_some(end)
}

/// `$tag$` when one starts at `i`.
fn dollar_tag(units: &[u16], i: usize) -> Option<Range<usize>> {
    let mut j = i + 1;
    while j < units.len() && units[j] != 0x24 {
        let c = units[j];
        if !is_word(c) || (j == i + 1 && (0x30..=0x39).contains(&c)) {
            return None;
        }
        j += 1;
    }
    (j < units.len()).then_some(i..j + 1)
}

fn is_digit(c: u16) -> bool {
    (0x30..=0x39).contains(&c)
}

/// Unicode's White_Space and Default_Ignorable_Code_Point, past ASCII.
fn is_odd_space(c: char) -> bool {
    u32::from(c) > 0x7F
        && (c.is_whitespace()
            || matches!(c,
                '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFF8}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'))
}

/// The statement's tokens as `dialect` reads it, or why it can't be read.
pub fn tokens(sql: &str, dialect: Dialect) -> Result<Vec<Token>, Refusal> {
    let units = units::of(sql);
    let length = units.len();
    let engine = dialect.engine;
    let is_postgres = matches!(engine, Engine::Postgres | Engine::Redshift | Engine::Duckdb);
    let backslashes = matches!(engine, Engine::Clickhouse | Engine::Bigquery)
        || (dialect.is_mysql() && dialect.backslash_escapes);
    let at = |index: usize| units.get(index).copied().unwrap_or(0);
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    let add =
        |out: &mut Vec<Token>, i: &mut usize, kind: Kind, end: usize, name: Option<String>| {
            out.push(Token { kind, text: units::text(&units, *i, end), range: *i..end, name });
            *i = end;
        };
    // Past the closing quote; `None` when there is none.
    let closing = |start: usize, quote: u16, escapes: bool, doubles: bool| -> Option<usize> {
        let mut j = start;
        while j < length {
            let c = at(j);
            if escapes && c == 0x5C {
                j += 2;
            } else if c == quote {
                if doubles && at(j + 1) == quote && j + 1 < length {
                    j += 2;
                } else {
                    return Some(j + 1);
                }
            } else {
                j += 1;
            }
        }
        None
    };
    // The name between quotes, its escapes undone.
    let unquoted = |i: usize, end: usize, quote: &str, escapes: bool| -> String {
        let inner = units::text(&units, i + 1, end.saturating_sub(1).max(i + 1));
        let plain = inner.replace(&quote.repeat(2), quote);
        if escapes {
            plain.replace(&format!("\\{quote}"), quote).replace("\\\\", "\\")
        } else {
            plain
        }
    };
    while i < length {
        let c = at(i);
        match c {
            0 => return Err(Refusal::Ambiguous("a NUL character")),
            0x20 | 0x09..=0x0D => i += 1,
            0x2D if at(i + 1) == 0x2D => {
                // MySQL's is a comment only before a space: `5--1` is five minus minus one.
                if dialect.is_mysql() && i + 2 < length && at(i + 2) > 0x20 {
                    return Err(Refusal::Ambiguous("-- with no space after it"));
                }
                let end = line_end(&units, i)
                    .ok_or(Refusal::Ambiguous("a comment ended by a lone carriage return"))?;
                add(&mut out, &mut i, Kind::LineComment, end, None);
            }
            0x23 if !is_postgres => {
                let end = if dialect.is_mysql() { line_end(&units, i) } else { None }
                    .ok_or(Refusal::Ambiguous("#"))?;
                add(&mut out, &mut i, Kind::LineComment, end, None);
            }
            0x2F if at(i + 1) == 0x2A => {
                let close =
                    units::find(&units, i + 2, &[0x2A, 0x2F]).ok_or(Refusal::OpenComment)?;
                let inner = &units[i + 2..close];
                if inner.starts_with(&[0x21]) || inner.starts_with(&[0x4D, 0x21]) {
                    return Err(Refusal::VersionedComment);
                }
                // PostgreSQL nests comments, MySQL doesn't.
                if units::find(inner, 0, &[0x2F, 0x2A]).is_some() {
                    return Err(Refusal::Ambiguous("a comment inside a comment"));
                }
                add(&mut out, &mut i, Kind::BlockComment, close + 2, None);
            }
            0x27 | 0x22 if c == 0x27 || dialect.is_mysql() || engine == Engine::Bigquery => {
                if engine == Engine::Bigquery && at(i + 1) == c && at(i + 2) == c {
                    return Err(Refusal::Ambiguous("a triple-quoted string"));
                }
                let end = closing(i + 1, c, backslashes, true).ok_or(Refusal::OpenString)?;
                // Redshift's backslash escapes a quote; with ANSI_QUOTES MySQL's "…" is a name.
                if units[i..end].contains(&0x5C)
                    && (engine == Engine::Redshift || (dialect.is_mysql() && c == 0x22))
                {
                    return Err(Refusal::Ambiguous("a backslash in a string"));
                }
                add(&mut out, &mut i, Kind::String, end, None);
            }
            0x22 => {
                let escapes = engine == Engine::Clickhouse;
                let end = closing(i + 1, c, escapes, true).ok_or(Refusal::OpenName)?;
                let name = unquoted(i, end, "\"", escapes);
                add(&mut out, &mut i, Kind::Name, end, Some(name));
            }
            0x60 => {
                if !(dialect.is_mysql()
                    || matches!(engine, Engine::Clickhouse | Engine::Bigquery | Engine::Sqlite))
                {
                    return Err(Refusal::Ambiguous("`"));
                }
                let escapes = matches!(engine, Engine::Clickhouse | Engine::Bigquery);
                let end = closing(i + 1, c, escapes, true).ok_or(Refusal::OpenName)?;
                let name = unquoted(i, end, "`", escapes);
                add(&mut out, &mut i, Kind::Name, end, Some(name));
            }
            0x5B if engine == Engine::Sqlite => {
                let end = closing(i + 1, 0x5D, false, false).ok_or(Refusal::OpenName)?;
                let name = units::text(&units, i + 1, end - 1);
                add(&mut out, &mut i, Kind::Name, end, Some(name));
            }
            0x24 => {
                if !is_postgres {
                    return Err(Refusal::Ambiguous("$"));
                }
                if let Some(tag) = dollar_tag(&units, i) {
                    let tag = &units[tag];
                    let close =
                        units::find(&units, i + tag.len(), tag).ok_or(Refusal::OpenString)?;
                    add(&mut out, &mut i, Kind::String, close + tag.len(), None);
                } else {
                    let end = word_end(&units, i + 1);
                    add(&mut out, &mut i, Kind::Symbol, end, None);
                }
            }
            0x30..=0x39 => {
                let mut j = i;
                while j < length && (is_digit(at(j)) || at(j) == 0x2E) {
                    j += 1;
                }
                if at(j) | 0x20 == 0x65
                    && (is_digit(at(j + 1))
                        || ((at(j + 1) == 0x2B || at(j + 1) == 0x2D) && is_digit(at(j + 2))))
                {
                    j += 2;
                }
                let end = word_end(&units, j);
                add(&mut out, &mut i, Kind::Number, end, None);
            }
            _ => {
                if !is_word(c) {
                    // A space that isn't ASCII's: a name's letter to some engines, a space to others.
                    let end = i + 1;
                    add(&mut out, &mut i, Kind::Symbol, end, None);
                    continue;
                }
                let end = word_end(&units, i);
                let word = units::text(&units, i, end);
                if word.chars().any(is_odd_space) {
                    return Err(Refusal::Ambiguous("a space that isn't a plain one"));
                }
                if at(end) == 0x27 || at(end) == 0x22 {
                    let prefix = word.to_lowercase();
                    if is_postgres && prefix == "e" && at(end) == 0x27 {
                        let close =
                            closing(end + 1, 0x27, true, true).ok_or(Refusal::OpenString)?;
                        add(&mut out, &mut i, Kind::String, close, None);
                        continue;
                    }
                    if engine == Engine::Bigquery
                        && ["r", "b", "rb", "br"].contains(&prefix.as_str())
                    {
                        return Err(Refusal::Ambiguous("a raw or bytes string"));
                    }
                    if engine == Engine::Oracle && ["q", "nq"].contains(&prefix.as_str()) {
                        return Err(Refusal::Ambiguous("a q'…' string"));
                    }
                }
                add(&mut out, &mut i, Kind::Word, end, Some(word));
            }
        }
    }
    Ok(out)
}
