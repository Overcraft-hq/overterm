//! Finding in a text, and replacing what was found.
//!
//! Made to run on a thread of its own over a copy of the rope: a search of a
//! large file is stopped when the query changes ([`Cancel`]). Where a pattern
//! can't match past a line's end the text is read a piece at a time, so it
//! stops within one; a pattern that can (`\s+`, `[^"]*`) needs the text whole,
//! and stops between two matches.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use regex::{Regex, RegexBuilder};
use regex_syntax::hir::{Class, Hir, HirKind, Look};
use ropey::Rope;

use crate::edit::{Change, Selection};
use crate::lines::Scanner;
use crate::position;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Query {
    pub text: String,
    /// `text` is a regular expression, `^` and `$` a line's.
    pub regex: bool,
    pub match_case: bool,
    pub whole_word: bool,
}

/// Stops a search from another thread.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// What a search found, in the text's order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    pub matches: Vec<Selection>,
    /// There may be more: it was cancelled, or found as many as it was asked.
    pub stopped: bool,
}

/// A query ready to search with.
#[derive(Debug, Clone)]
pub struct Finder {
    regex: Regex,
    whole_word: bool,
    is_pattern: bool,
    needs_whole_text: bool,
    new_line: &'static str,
}

/// How much is read at once, to the end of its last line.
const PIECE: usize = 1 << 20;
/// The most new text that replacing makes: `$0$0` for all of a large file, a
/// few times over, is more than there is memory for.
const MOST_NEW: usize = 1 << 30;

impl Finder {
    /// None for an empty query; an error is the pattern's, to show.
    pub fn new(query: &Query) -> Result<Option<Self>, String> {
        if query.text.is_empty() {
            return Ok(None);
        }
        let pattern = if query.regex { query.text.clone() } else { regex::escape(&query.text) };
        let insensitive = !query.match_case;
        let regex = RegexBuilder::new(&pattern)
            .case_insensitive(insensitive)
            .multi_line(true)
            .crlf(true)
            .build()
            .map_err(|error| match error {
                regex::Error::CompiledTooBig(_) => "The pattern is too large".to_owned(),
                error => error.to_string(),
            })?;
        let parsed = regex_syntax::ParserBuilder::new()
            .case_insensitive(insensitive)
            .multi_line(true)
            .crlf(true)
            .build()
            .parse(&pattern);
        Ok(Some(Self {
            regex,
            whole_word: query.whole_word,
            is_pattern: query.regex,
            needs_whole_text: parsed.map_or(true, |parsed| leaves_a_line(&parsed)),
            new_line: "\n",
        }))
    }

    /// What `\n` in a replacement puts in: the text's own way to end a line,
    /// [`LineEnding::for_new_lines`](crate::LineEnding::for_new_lines).
    #[must_use]
    pub fn with_new_line(mut self, new_line: &'static str) -> Self {
        self.new_line = new_line;
        self
    }

    fn template(&self, with: &str) -> String {
        if self.is_pattern { template(with, self.new_line) } else { with.to_owned() }
    }

    /// Every match in `range`, up to `limit`.
    pub fn find_all(&self, text: &Rope, range: Selection, limit: usize, cancel: &Cancel) -> Found {
        self.find_in(text, &[range], limit, cancel)
    }

    /// Every match in each of `parts`, which are in the text's order and apart:
    /// one from one part into the next isn't any.
    pub fn find_in(
        &self,
        text: &Rope,
        parts: &[Selection],
        limit: usize,
        cancel: &Cancel,
    ) -> Found {
        let mut found = Found::default();
        found.stopped = parts.iter().any(|part| {
            self.scan(text, part, cancel, |_, _, place| {
                found.matches.push(place);
                found.matches.len() < limit
            })
        });
        found
    }

    /// The matches in `range` one after another, until `visit` says false:
    /// for whoever counts them, or keeps only the last.
    pub fn visit(
        &self,
        text: &Rope,
        range: Selection,
        cancel: &Cancel,
        mut visit: impl FnMut(Selection) -> bool,
    ) {
        self.scan(text, &range, cancel, |_, _, place| visit(place));
    }

    /// The next match from `at`, from the start again past the end.
    pub fn find_next(&self, text: &Rope, at: usize, cancel: &Cancel) -> Option<Selection> {
        let at = position::clamp(text, at);
        let first = |range| self.find_all(text, range, 1, cancel).matches.pop();
        first(at..text.len()).or_else(|| first(0..text.len()))
    }

    /// What replaces every match in `range`, as one edit's changes. For a
    /// pattern `$1` and `${name}` are its groups, `$0` all of it, `$$` a
    /// dollar, and `\n` and `\t` what they say. None when cancelled, or when it
    /// comes to more than a gigabyte: half of them replaced is nothing anyone
    /// asked for.
    pub fn replace_all(
        &self,
        text: &Rope,
        range: Selection,
        with: &str,
        cancel: &Cancel,
    ) -> Option<Vec<Change>> {
        self.replace_up_to(MOST_NEW, text, &[range], with, cancel)
    }

    /// The same in each of `parts`, as [`Self::find_in`] finds them.
    pub fn replace_in(
        &self,
        text: &Rope,
        parts: &[Selection],
        with: &str,
        cancel: &Cancel,
    ) -> Option<Vec<Change>> {
        self.replace_up_to(MOST_NEW, text, parts, with, cancel)
    }

    fn replace_up_to(
        &self,
        most: usize,
        text: &Rope,
        parts: &[Selection],
        with: &str,
        cancel: &Cancel,
    ) -> Option<Vec<Change>> {
        let template = self.template(with);
        let mut changes: Vec<Change> = Vec::new();
        let mut size = 0;
        let mut visit = |piece: &str, start, place| {
            let new = if self.is_pattern {
                let groups = self.regex.captures_at(piece, start).expect("it matched there");
                let mut new = String::new();
                groups.expand(&template, &mut new);
                new
            } else {
                template.clone()
            };
            // Each change is something by itself, whatever it says.
            size += new.len() + size_of::<Change>();
            changes.push(Change::new(place, new));
            size <= most
        };
        parts.iter().any(|part| self.scan(text, part, cancel, &mut visit));
        (!cancel.is_cancelled() && size <= most).then_some(changes)
    }

    /// What replaces the first match in each of `lines`, or with `all` every
    /// one, as Vim's `:s` does: a line is matched by itself, whatever the
    /// pattern, and nothing at its end counts once the line had a match.
    /// `with` is as for [`Self::replace_all`].
    pub fn replace_in_lines(
        &self,
        text: &Rope,
        lines: Range<usize>,
        all: bool,
        with: &str,
    ) -> Vec<Change> {
        let scan = Scanner(text);
        let template = self.template(with);
        let mut changes = Vec::new();
        let mut piece = String::new();
        for line in lines.start..lines.end.min(position::lines(text)) {
            let line = scan.numbered(line);
            piece.clear();
            text.slice(line.start..line.text_end).chunks().for_each(|chunk| piece.push_str(chunk));
            let mut had = false;
            for groups in self.regex.captures_iter(&piece) {
                let found = groups.get_match();
                let place = line.start + found.start()..line.start + found.end();
                let at_the_end = found.is_empty() && found.start() == piece.len();
                if (had && at_the_end) || (self.whole_word && !scan.is_whole_word(&place)) {
                    continue;
                }
                let mut new = String::new();
                if self.is_pattern {
                    groups.expand(&template, &mut new);
                } else {
                    new.push_str(&template);
                }
                changes.push(Change::new(place, new));
                had = true;
                if !all {
                    break;
                }
            }
        }
        changes
    }

    /// Each match to `visit`, with the piece read and where in it the match
    /// begins; false stops. Whether it was stopped.
    fn scan(
        &self,
        text: &Rope,
        range: &Selection,
        cancel: &Cancel,
        mut visit: impl FnMut(&str, usize, Selection) -> bool,
    ) -> bool {
        let range = position::clamp(text, range.start)..position::clamp(text, range.end);
        let scan = Scanner(text);
        let mut from = range.start;
        // From a line's start, for `^` and `\b` to see what is before.
        let mut piece_start = if self.needs_whole_text { 0 } else { scan.line_start(from) };
        loop {
            if cancel.is_cancelled() {
                return true;
            }
            let piece_end = if self.needs_whole_text {
                text.len()
            } else {
                // No further than the last line that is looked in.
                scan.line(piece_start.saturating_add(PIECE).min(range.end)).end
            };
            let piece = text.slice(piece_start..piece_end).to_string();
            let mut at = from.max(piece_start) - piece_start;
            while let Some(found) = self.regex.find_at(&piece, at) {
                let place = piece_start + found.start()..piece_start + found.end();
                // An empty match at a piece's end is the next one's start.
                if place.end > range.end || (place.start == piece_end && piece_end < text.len()) {
                    break;
                }
                let next_char = || piece[found.start()..].chars().next().map_or(1, char::len_utf8);
                if self.whole_word && !scan.is_whole_word(&place) {
                    at = found.start() + next_char();
                } else {
                    if !visit(&piece, at, place) {
                        return true;
                    }
                    at = found.end() + if found.is_empty() { next_char() } else { 0 };
                }
                if cancel.is_cancelled() {
                    return true;
                }
                if at > piece.len() {
                    break;
                }
            }
            if piece_end >= range.end.min(text.len()) {
                return false;
            }
            piece_start = piece_end;
            from = piece_end;
        }
    }
}

/// Whether a match may hold a line's end, or the pattern asks where the text
/// begins or ends.
fn leaves_a_line(pattern: &Hir) -> bool {
    match pattern.kind() {
        HirKind::Empty => false,
        HirKind::Look(look) => matches!(look, Look::Start | Look::End),
        HirKind::Literal(literal) => literal.0.contains(&b'\n'),
        HirKind::Class(Class::Unicode(class)) => {
            class.iter().any(|range| range.start() <= '\n' && '\n' <= range.end())
        }
        HirKind::Class(Class::Bytes(class)) => {
            class.iter().any(|range| range.start() <= b'\n' && b'\n' <= range.end())
        }
        HirKind::Repetition(repetition) => leaves_a_line(&repetition.sub),
        HirKind::Capture(capture) => leaves_a_line(&capture.sub),
        HirKind::Concat(parts) | HirKind::Alternation(parts) => parts.iter().any(leaves_a_line),
    }
}

/// `$1st` is group 1 and `st`, as editors have it: the regex crate would look
/// for a group named `1st`.
fn template(with: &str, new_line: &str) -> String {
    let mut result = String::with_capacity(with.len());
    let mut chars = with.chars().peekable();
    while let Some(char) = chars.next() {
        match (char, chars.peek().copied()) {
            ('\\', Some(next @ ('n' | 't' | '\\'))) => {
                chars.next();
                match next {
                    'n' => result.push_str(new_line),
                    't' => result.push('\t'),
                    other => result.push(other),
                }
            }
            ('$', Some('$')) => {
                chars.next();
                result.push_str("$$");
            }
            ('$', Some('0'..='9')) => {
                result.push_str("${");
                while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                    result.push(digit);
                }
                result.push('}');
            }
            _ => result.push(char),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_more_is_made_than_there_is_room_for() {
        let query = Query { text: ".".into(), regex: true, ..Query::default() };
        let finder = Finder::new(&query).unwrap().unwrap();
        let text = Rope::from_str("0123456789");
        let replaced = |most, cancel: &Cancel| {
            // In both parts together.
            let changes = finder.replace_up_to(most, &text, &[0..4, 4..10], "$0$0", cancel);
            changes.map(|changes| changes.len())
        };
        assert_eq!(replaced(1_000, &Cancel::default()), Some(10));
        assert_eq!(replaced(400, &Cancel::default()), None);
    }
}
