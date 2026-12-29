//! Live Preview: a note's own text, drawn as what it says. Which parts of it
//! are how, which are markup, that is not seen or is seen as something else,
//! and where its links go. On a line that a selection touches the markup is
//! seen as it is written, for it is edited there.
//!
//! The text itself is never another. What is in a block of code or in the
//! properties is left as the editor has it.

use std::ops::Range;

use crate::code::{Fences, Line as Fence, unquoted};
use crate::mention::Mention;
use crate::parser;

const BLANK: [char; 2] = [' ', '\t'];

/// A line longer than this is left as it is written: nobody wrote it by hand.
const LONGEST: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Markup where it is seen, and what is only told of: an embed, a list's
    /// number, a task that is done.
    Muted,
    Heading,
    Strong,
    Emphasis,
    Struck,
    /// `==so==`
    Marked,
    Code,
    Math,
    Link,
    Tag,
    /// `> [!note] A title`
    Callout,
}

/// What markup is drawn as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shows {
    Nothing,
    /// A bar for each quote that the line is in.
    Quote(usize),
    Bullet,
    /// A box, and where its status is written.
    Task {
        status: Range<usize>,
        is_done: bool,
    },
    /// A line across.
    Rule,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Markup {
    pub range: Range<usize>,
    pub shows: Shows,
}

/// Where a link goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum To {
    /// `[[Target#anchor]]`, or with `is_markdown` `[text](target.md#anchor)`,
    /// which is found from the note's own folder. No target: in the note.
    Note {
        target: String,
        anchor: Option<String>,
        is_markdown: bool,
    },
    Address(String),
    /// A place in a checkout's code, by its name.
    Code(Mention),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    /// Without its ending.
    pub range: Range<usize>,
    /// The lines that are written out together: this one, or all that a comment
    /// is over, which nobody could edit a line at a time.
    pub together: Range<usize>,
    /// A later one is over the earlier.
    pub styles: Vec<(Range<usize>, Style)>,
    /// In the text's order, none in another.
    pub markup: Vec<Markup>,
    pub links: Vec<(Range<usize>, To)>,
}

impl Line {
    /// Whether one of the selections is on it, at its end too, or on another of
    /// those that are written out with it.
    pub fn is_touched(&self, selections: &[Range<usize>]) -> bool {
        selections.iter().any(|it| it.start <= self.together.end && it.end >= self.together.start)
    }
}

/// The lines that have something to draw, in order.
pub fn read(text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut fences = Fences::default();
    // A comment from a line above, to where its closing sign ends.
    let mut comment: Option<usize> = None;
    let mut at = parser::front_matter(text).map_or(0, |(_, end)| end);
    for whole in text[at..].split_inclusive('\n') {
        let line = whole.trim_end_matches(['\n', '\r']);
        let range = at..at + line.len();
        at += whole.len();
        let mut read = Line { range: range.clone(), together: range.clone(), ..Line::default() };
        let after = (at, &text[at..]);
        let reading =
            Reading { line, start: range.start, after, read: &mut read, taken: Vec::new() };
        let opened = if let Some(end) = comment.take() {
            // No block of code begins in it, nor anything else.
            if end > range.end {
                reading.unseen();
                comment = Some(end);
                None
            } else {
                reading.after_comment(end - range.start)
            }
        } else {
            match fences.line(line) {
                Fence::Opening | Fence::Closing => {
                    read.styles.push((range.clone(), Style::Muted));
                    None
                }
                Fence::Inside => None,
                Fence::Text | Fence::After if line.len() > LONGEST => None,
                Fence::Text | Fence::After => reading.whole(),
            }
        };
        if let Some(end) = opened {
            let rest = &text[end..];
            let last = end + rest.lines().next().map_or(0, str::len);
            let first = lines.last().filter(|it| it.together.end >= range.start);
            read.together = first.map_or(range.start, |it| it.together.start)..last;
            let before = lines.iter_mut().rev();
            for line in before.take_while(|it| it.together.start == read.together.start) {
                line.together.end = last;
            }
            comment = Some(end);
        } else if let Some(first) = lines.last().filter(|it| it.together.end >= range.end) {
            read.together = first.together.clone();
        }
        if !(read.styles.is_empty() && read.markup.is_empty()) {
            read.markup.sort_by_key(|it| it.range.start);
            lines.push(read);
        }
    }
    lines
}

struct Reading<'a> {
    line: &'a str,
    /// Where it starts in the text.
    start: usize,
    /// The text under it, and where that starts.
    after: (usize, &'a str),
    read: &'a mut Line,
    /// What is read already, in the line's bytes: nothing else is looked for
    /// there.
    taken: Vec<Range<usize>>,
}

impl Reading<'_> {
    fn style(&mut self, range: Range<usize>, style: Style) {
        if !range.is_empty() {
            self.read.styles.push((self.start + range.start..self.start + range.end, style));
        }
    }

    fn markup(&mut self, range: Range<usize>, shows: Shows) {
        self.taken.push(range.clone());
        let range = self.start + range.start..self.start + range.end;
        self.read.markup.push(Markup { range, shows });
    }

    fn link(&mut self, range: Range<usize>, to: To) {
        self.style(range.clone(), Style::Link);
        self.read.links.push((self.start + range.start..self.start + range.end, to));
    }

    fn is_free(&self, range: &Range<usize>) -> bool {
        self.taken.iter().all(|it| it.end <= range.start || range.end <= it.start)
    }

    /// A line that a comment is over: the bars of a quote stay.
    fn unseen(mut self) {
        let at = self.quote();
        if at < self.line.len() {
            self.markup(at..self.line.len(), Shows::Nothing);
        }
    }

    /// A line that a comment from above ends on, at `end`. Where one that opens
    /// after it ends.
    fn after_comment(mut self, end: usize) -> Option<usize> {
        let at = self.quote();
        self.markup(at..end, Shows::Nothing);
        if self.line.len() > LONGEST { None } else { self.inline(end) }
    }

    /// Where a comment ends that opens here and goes on under the line.
    fn whole(mut self) -> Option<usize> {
        let end = self.line.len();
        let mut at = self.quote();
        let rest = &self.line[at..];
        if is_rule(rest) {
            self.markup(at..end, Shows::Rule);
            return None;
        }
        if let Some(marks) = heading(rest) {
            self.style(at..end, Style::Heading);
            self.markup(at..at + marks, Shows::Nothing);
            at += marks;
        } else {
            at = self.item(at);
        }
        self.inline(at)
    }

    /// The `>`s before a line, and the kind of a callout.
    fn quote(&mut self) -> usize {
        let (mut at, mut depth) = (0, 0);
        loop {
            let rest = &self.line[at..];
            let words = rest.trim_start_matches(BLANK);
            let Some(after) = words.strip_prefix('>') else { break };
            depth += 1;
            at = self.line.len() - after.len() + usize::from(after.starts_with(BLANK));
        }
        if depth == 0 {
            return 0;
        }
        self.markup(0..at, Shows::Quote(depth));
        let Some(kind) = callout(&self.line[at..]) else { return at };
        self.markup(at..at + kind, Shows::Nothing);
        self.style(at + kind..self.line.len(), Style::Callout);
        at + kind
    }

    /// A list item's sign, and its box.
    fn item(&mut self, from: usize) -> usize {
        let line = self.line;
        let rest = line[from..].trim_start_matches(BLANK);
        let sign = line.len() - rest.len();
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let is_number = (1..=9).contains(&digits) && rest[digits..].starts_with(['.', ')']);
        if !(is_number || rest.starts_with(['-', '*', '+'])) {
            return from;
        }
        let after = &rest[if is_number { digits + 1 } else { 1 }..];
        let words = after.trim_start_matches(BLANK);
        if words.len() == after.len() {
            return from;
        }
        // One blank after the sign goes with it; more are the person's.
        let signed = line.len() - after.len();
        let text = line.len() - words.len();
        if is_number {
            self.style(sign..signed, Style::Muted);
        }
        let status = words.strip_prefix('[').and_then(|it| it.chars().next());
        let boxed = status.and_then(|status| {
            let close = text + 1 + status.len_utf8();
            let after = line[close..].strip_prefix(']')?;
            after.starts_with(BLANK).then_some((status, close))
        });
        let Some((status, close)) = boxed else {
            if !is_number {
                self.markup(sign..signed, Shows::Bullet);
            }
            return text;
        };
        let is_done = matches!(status, 'x' | 'X');
        let place = self.start + text + 1..self.start + close;
        let from = if is_number { text } else { sign };
        self.markup(from..close + 1, Shows::Task { status: place, is_done });
        if is_done {
            let blanks = line[close + 1..].len() - line[close + 1..].trim_start().len();
            let words = close + 1 + blanks..line.len();
            self.style(words.clone(), Style::Muted);
            self.style(words, Style::Struck);
        }
        close + 1
    }

    /// What is in the words, from the strongest: nothing is looked for in what
    /// one of them took.
    fn inline(&mut self, from: usize) -> Option<usize> {
        self.code(from);
        let opened = self.comments(from);
        self.links(from);
        self.addresses(from);
        self.tags(from);
        self.math(from);
        for (mark, style) in [("~~", Style::Struck), ("==", Style::Marked)] {
            self.pairs(from, mark, style);
        }
        self.emphasis(from);
        opened
    }

    fn code(&mut self, from: usize) {
        for span in parser::spans(self.line).into_iter().filter(|it| it.start >= from) {
            let ticks = self.line[span.clone()].bytes().take_while(|it| *it == b'`').count();
            self.markup(span.start..span.start + ticks, Shows::Nothing);
            self.markup(span.end - ticks..span.end, Shows::Nothing);
            let words = span.start + ticks..span.end - ticks;
            self.style(words.clone(), Style::Code);
            if let Some(mention) = Mention::parse(&self.line[words.clone()]) {
                // Seen as code all the same.
                let place = self.start + words.start..self.start + words.end;
                self.read.links.push((place, To::Code(mention)));
            }
            self.taken.push(span);
        }
    }

    /// `%%unseen%%`; and where one ends that is over the lines under this one too.
    fn comments(&mut self, from: usize) -> Option<usize> {
        while let Some(range) = self.pair(from, "%%", |_| true) {
            self.comment(range);
        }
        let is_sign = |at: &usize| self.is_free(&(*at..at + 2)) && !is_escaped(self.line, *at);
        let signs = self.line[from..].match_indices("%%").map(|(at, _)| from + at);
        let open = signs.into_iter().find(is_sign)?;
        let end = self.closes(open)?;
        self.comment(open..self.line.len());
        Some(end)
    }

    fn comment(&mut self, range: Range<usize>) {
        let (start, end) = (self.start + range.start, self.start + range.end);
        // Code in it isn't seen either.
        self.read.markup.retain(|it| it.range.end <= start || end <= it.range.start);
        self.markup(range, Shows::Nothing);
    }

    /// Where the comment that opens at `open` ends in the lines under it, as the
    /// reading view has it: one that begins its line has all up to its closing
    /// sign, in a quote what is in the quote; one in words, only what goes on
    /// with these. One that is never closed is none.
    fn closes(&self, open: usize) -> Option<usize> {
        let is_first = unquoted(&self.line[..open]).is_empty();
        let is_quoted = self.line.trim_start().starts_with('>');
        let (mut at, under) = self.after;
        for whole in under.split_inclusive('\n') {
            let line = whole.trim_end_matches(['\n', '\r']);
            let is_out = if is_first {
                is_quoted && !line.trim_start().starts_with('>')
            } else {
                begins(line)
            };
            if is_out {
                return None;
            }
            if let Some(found) = line.find("%%") {
                return Some(at + found + 2);
            }
            at += whole.len();
        }
        None
    }

    fn links(&mut self, from: usize) {
        let mut at = from;
        while let Some(found) = self.line[at..].find('[') {
            let start = at + found;
            at = start + 1;
            if !self.is_free(&(start..start + 1)) || is_escaped(self.line, start) {
                continue;
            }
            let is_embed = start > from && self.line[..start].ends_with('!');
            if let Some(end) =
                self.wikilink(start, is_embed).or_else(|| self.named(start, is_embed))
            {
                at = end;
            }
        }
    }

    /// `[[Target#anchor|alias]]`, whose first `[` is at `start`; where it ends.
    fn wikilink(&mut self, start: usize, is_embed: bool) -> Option<usize> {
        let inner = self.line[start..].strip_prefix("[[")?;
        let inner = &inner[..inner.find(['[', ']'])?];
        let (from, close) = (start + 2, start + 2 + inner.len());
        if inner.is_empty() || !self.line[close..].starts_with("]]") {
            return None;
        }
        let whole = start..close + 2;
        if !self.is_free(&whole) {
            return None;
        }
        if is_embed {
            self.embed(whole.clone());
            return Some(whole.end);
        }
        let (named, words) = match inner.split_once('|') {
            // In a table the bar is escaped.
            Some((named, _)) => (named.strip_suffix('\\').unwrap_or(named), from + named.len() + 1),
            None => (inner, from),
        };
        let (target, anchor) = anchored(named);
        let to = To::Note { target: target.trim().to_owned(), anchor, is_markdown: false };
        self.markup(start..words, Shows::Nothing);
        self.markup(close..whole.end, Shows::Nothing);
        self.link(words..close, to);
        self.taken.push(whole.clone());
        Some(whole.end)
    }

    /// `[words](destination)`; where it ends. Emphasis may be in the words.
    fn named(&mut self, start: usize, is_embed: bool) -> Option<usize> {
        let mut depth = 0;
        let close = self.line[start..].char_indices().find_map(|(at, char)| {
            depth += match char {
                '[' => 1,
                ']' => -1,
                _ => 0,
            };
            (depth == 0).then_some(start + at)
        })?;
        if !self.line[close..].starts_with("](") {
            return None;
        }
        let (destination, end) = parser::destination(self.line, close + 2)?;
        if is_embed {
            self.embed(start..end);
            return Some(end);
        }
        if close == start + 1 || !self.is_free(&(close..end)) {
            return None;
        }
        let written = &self.line[destination];
        let to = if parser::is_url(written) {
            To::Address(written.to_owned())
        } else {
            let (target, anchor) = anchored(written);
            let anchor = anchor.map(|it| parser::decoded(&it));
            To::Note { target: parser::decoded(target), anchor, is_markdown: true }
        };
        self.markup(start..start + 1, Shows::Nothing);
        self.markup(close..end, Shows::Nothing);
        self.link(start + 1..close, to);
        Some(end)
    }

    /// Told of, with the `!` before it: it is the reading view that shows it.
    fn embed(&mut self, range: Range<usize>) {
        let range = range.start - 1..range.end;
        self.style(range.clone(), Style::Muted);
        self.taken.push(range);
    }

    /// An address by itself.
    fn addresses(&mut self, from: usize) {
        let mut at = from;
        while let Some(found) = self.line[at..].find("http") {
            let start = at + found;
            at = start + 4;
            let rest = &self.line[start..];
            let Some(scheme) = ["http://", "https://"].iter().find(|it| rest.starts_with(**it))
            else {
                continue;
            };
            let ends = |char: char| char.is_whitespace() || "<>()[]".contains(char);
            let address = &rest[..rest.find(ends).unwrap_or(rest.len())];
            // What ends a sentence isn't of it.
            let address = address.trim_end_matches(['.', ',', ';', ':', '!', '?', '"', '\'', '*']);
            let range = start..start + address.len();
            let is_word = self.line[..start].ends_with(|char: char| char.is_alphanumeric());
            let place = self.start + start;
            let is_in_link = self.read.links.iter().any(|(it, _)| it.contains(&place));
            if address.len() > scheme.len() && !is_word && !is_in_link && self.is_free(&range) {
                self.link(range.clone(), To::Address(address.to_owned()));
                at = range.end;
                self.taken.push(range);
            }
        }
    }

    fn tags(&mut self, from: usize) {
        let mut at = from;
        while let Some(found) = self.line[at..].find('#') {
            let start = at + found;
            let rest = &self.line[start + 1..];
            let length = rest.find(|char| !parser::is_in_tag(char)).unwrap_or(rest.len());
            at = start + 1 + length;
            let is_first = start == from || parser::is_before_tag(self.line, start);
            let is_name =
                rest[..length].trim_matches('/').contains(|char: char| !char.is_numeric());
            if is_first && is_name && self.is_free(&(start..at)) {
                self.style(start..at, Style::Tag);
                self.taken.push(start..at);
            }
        }
    }

    /// `$x$` and `$$x$$`, as they are written: it is the reading view that sets
    /// them.
    fn math(&mut self, from: usize) {
        for mark in ["$$", "$"] {
            // `$5 and $10` is money.
            let is_math = |after: &str| !after.starts_with(|char: char| char.is_ascii_digit());
            while let Some(range) = self.pair(from, mark, is_math) {
                self.style(range.start + mark.len()..range.end - mark.len(), Style::Math);
                self.markup(range.start..range.start + mark.len(), Shows::Nothing);
                self.markup(range.end - mark.len()..range.end, Shows::Nothing);
                self.taken.push(range);
            }
        }
    }

    fn pairs(&mut self, from: usize, mark: &str, style: Style) {
        while let Some(range) = self.pair(from, mark, |_| true) {
            let (start, end) = (range.start + mark.len(), range.end - mark.len());
            self.markup(range.start..start, Shows::Nothing);
            self.markup(end..range.end, Shows::Nothing);
            self.style(start..end, style);
        }
    }

    /// The first two of a mark that have words right between them, and are in
    /// nothing that is taken.
    fn pair(&self, from: usize, mark: &str, ends: impl Fn(&str) -> bool) -> Option<Range<usize>> {
        let line = self.line;
        let mut open: Option<usize> = None;
        let mut at = from;
        while let Some(found) = line[at..].find(mark) {
            let place = at + found;
            let after = place + mark.len();
            at = after;
            if !self.is_free(&(place..after)) || is_escaped(line, place) {
                continue;
            }
            let closes = !line[..place].ends_with(char::is_whitespace) && ends(&line[after..]);
            match open {
                Some(start) if place > start + mark.len() && closes => return Some(start..after),
                Some(_) if mark == "%%" => return open.map(|start| start..after),
                _ if line[after..].starts_with(|char: char| !char.is_whitespace()) => {
                    open = Some(place);
                }
                _ if mark == "%%" => open = Some(place),
                _ => {}
            }
        }
        None
    }

    /// `*so*`, `**so**` and both, with `_` too, as CommonMark pairs them.
    fn emphasis(&mut self, from: usize) {
        struct Run {
            sign: u8,
            /// What is left of it.
            range: Range<usize>,
            length: usize,
            opens: bool,
            closes: bool,
        }
        let (line, bytes) = (self.line, self.line.as_bytes());
        let mut runs: Vec<Run> = Vec::new();
        let mut at = from;
        while let Some(found) = line[at..].find(['*', '_']) {
            let start = at + found;
            let sign = bytes[start];
            let length = bytes[start..].iter().take_while(|it| **it == sign).count();
            at = start + length;
            if !self.is_free(&(start..at)) || is_escaped(line, start) {
                continue;
            }
            let (before, after) = (line[..start].chars().next_back(), line[at..].chars().next());
            let is_blank = |char: Option<char>| char.is_none_or(char::is_whitespace);
            let is_sign = |char: Option<char>| char.is_some_and(|it| it.is_ascii_punctuation());
            let left = !is_blank(after) && (!is_sign(after) || is_blank(before) || is_sign(before));
            let right =
                !is_blank(before) && (!is_sign(before) || is_blank(after) || is_sign(after));
            let is_star = sign == b'*';
            runs.push(Run {
                sign,
                range: start..at,
                length,
                opens: left && (is_star || !right || is_sign(before)),
                closes: right && (is_star || !left || is_sign(after)),
            });
        }
        let mut open: Vec<Run> = Vec::new();
        for mut run in runs {
            while run.closes && !run.range.is_empty() {
                let pairs = |it: &Run| {
                    it.sign == run.sign
                        && !((it.closes || run.opens)
                            && (it.length + run.length).is_multiple_of(3)
                            && !(it.length.is_multiple_of(3) && run.length.is_multiple_of(3)))
                };
                let Some(place) = open.iter().rposition(pairs) else { break };
                // What was opened in between stays as it is written.
                open.truncate(place + 1);
                let Some(opening) = open.last_mut() else { break };
                let taken = if opening.range.len() >= 2 && run.range.len() >= 2 { 2 } else { 1 };
                let style = if taken == 2 { Style::Strong } else { Style::Emphasis };
                let (start, end) = (opening.range.end, run.range.start);
                opening.range.end -= taken;
                run.range.start += taken;
                let is_spent = opening.range.is_empty();
                self.markup(start - taken..start, Shows::Nothing);
                self.markup(end..end + taken, Shows::Nothing);
                self.style(start..end, style);
                if is_spent {
                    open.pop();
                }
            }
            if run.opens && !run.range.is_empty() {
                open.push(run);
            }
        }
    }
}

/// Whether a line is no more of the words above it.
fn begins(line: &str) -> bool {
    let words = line.trim_start_matches(BLANK);
    let number = words.trim_start_matches(|char: char| char.is_ascii_digit());
    words.is_empty()
        || words.starts_with(['#', '>', '-', '*', '+', '|', '`', '~'])
        || number.len() < words.len() && number.starts_with(['.', ')'])
}

fn anchored(named: &str) -> (&str, Option<String>) {
    match named.split_once('#') {
        Some((target, anchor)) => (target, Some(anchor.trim().to_owned())),
        None => (named, None),
    }
}

/// `\*` is only a star, `\\*` a backslash and a star.
fn is_escaped(line: &str, at: usize) -> bool {
    line[..at].bytes().rev().take_while(|it| *it == b'\\').count() % 2 == 1
}

/// `## ` and how long that is.
fn heading(line: &str) -> Option<usize> {
    let level = line.bytes().take_while(|it| *it == b'#').count();
    let blank = line[level..].len() - line[level..].trim_start_matches(BLANK).len();
    ((1..=6).contains(&level) && blank > 0).then_some(level + blank)
}

/// `---`, `* * *`, `___`
fn is_rule(line: &str) -> bool {
    let mut signs = line.bytes().filter(|it| !matches!(it, b' ' | b'\t'));
    let Some(sign @ (b'-' | b'*' | b'_')) = signs.next() else { return false };
    let mut count = 1;
    signs.all(|it| {
        count += 1;
        it == sign
    }) && count >= 3
}

/// `[!note]- ` and how long that is.
fn callout(line: &str) -> Option<usize> {
    let inner = line.strip_prefix("[!")?;
    let kind = &inner[..inner.find(']')?];
    let is_kind = |char: char| char.is_alphanumeric() || matches!(char, '-' | '_');
    if kind.is_empty() || !kind.chars().all(is_kind) {
        return None;
    }
    let after = &inner[kind.len() + 1..];
    let after = after.strip_prefix(['+', '-']).unwrap_or(after).trim_start_matches(BLANK);
    Some(line.len() - after.len())
}

/// What a line of a note names at `at`, written out or not: a link, with its brackets, an
/// address, or a place in a checkout's code, in backticks or in the text.
pub fn at(line: &str, at: usize) -> Option<(Range<usize>, To)> {
    let note = parser::parse(line);
    if let Some(link) = note.link_at(at) {
        let anchor = link.block.as_ref().map(|it| format!("^{it}")).or(link.heading.clone());
        let to = To::Note { target: link.target.clone(), anchor, is_markdown: link.is_markdown };
        return Some((link.range.clone(), to));
    }
    let shown = read(line);
    let mut links = shown.iter().flat_map(|it| &it.links);
    if let Some((range, to)) = links.find(|(range, _)| range.contains(&at)) {
        return Some((range.clone(), to.clone()));
    }
    let (range, mention) = Mention::found_at(line, at)?;
    Some((range, To::Code(mention)))
}

#[cfg(test)]
mod tests {
    use std::slice;

    use proptest::prelude::*;

    use super::*;

    /// What is seen, with a box, a dot, a bar or a line where one is.
    fn seen(text: &str, selections: &[Range<usize>]) -> String {
        let (mut said, mut at) = (String::new(), 0);
        for line in read(text).iter().filter(|it| !it.is_touched(selections)) {
            for Markup { range, shows } in &line.markup {
                said.push_str(&text[at..range.start]);
                said.push_str(&match shows {
                    Shows::Nothing => String::new(),
                    Shows::Quote(depth) => "|".repeat(*depth),
                    Shows::Bullet => "•".to_owned(),
                    Shows::Task { is_done, .. } => if *is_done { "[done]" } else { "[ ]" }.into(),
                    Shows::Rule => "----".to_owned(),
                });
                at = range.end;
            }
        }
        said + &text[at..]
    }

    fn styled(text: &str) -> Vec<(&str, Style)> {
        let lines = read(text);
        let styles = lines.iter().flat_map(|it| &it.styles);
        styles.map(|(range, style)| (&text[range.clone()], *style)).collect()
    }

    #[test]
    fn markup_is_not_seen_away_from_the_caret() {
        let text = "# Title\nSome **bold**, *it*, ~~gone~~, ==mark== and `code **not**`.\nSee [[Plan#Goals|the plan]] and [site](https://x.dev).";
        let clean = "Title\nSome bold, it, gone, mark and code **not**.\nSee the plan and site.";
        assert_eq!(seen(text, &[]), clean);
        assert_eq!(seen("a %%secret%% b", &[]), "a  b");
        assert_eq!(seen("%% all of it %%", &[]), "");
        // On its line, at either end of it, everything is as it is written.
        let line = text.find("Some").unwrap()..text.find("\nSee").unwrap();
        for caret in [line.start, line.start + 9, line.end] {
            let shown = seen(text, slice::from_ref(&(caret..caret)));
            assert!(shown.starts_with("Title\nSome **bold**, *it*"), "{shown}");
            assert!(shown.ends_with("See the plan and site."), "{shown}");
        }
        assert_eq!(seen(text, slice::from_ref(&(3..text.len()))), text);
    }

    #[test]
    fn a_comment_over_lines_is_not_seen() {
        for (text, clean) in [
            ("a\n%%\nnot **so**\n\n```\n- [ ] x\n%%\n**b**", "a\n\n\n\n\n\n\nb"),
            ("%% one\r\ntwo %% **b** %% c\nd %% e", "\r\n b \n e"),
            ("so %% one\ntwo %% **b**", "so \n b"),
            ("- %% one\n  two %% b", "• \n b"),
            ("> %%\n> one\n> %%\n> b", "|\n|\n|\n|b"),
            // Never closed; or by another line's words, or outside its quote.
            ("%%\n**b**", "%%\nb"),
            ("- 100%% a\n- 200%% b", "• 100%% a\n• 200%% b"),
            ("so %% a\n\nb %% c", "so %% a\n\nb %% c"),
            ("> %%\n\n%% b", "|%%\n\n%% b"),
            ("```\n%%\n```\n**b** %%", "```\n%%\n```\nb %%"),
            ("`%%`\n%%", "%%\n%%"),
        ] {
            assert_eq!(seen(text, &[]), clean, "{text}");
        }
        // All of it is written out for whoever is in it, also on its empty line.
        let text = "**a**\n%% one\n\ntwo %% %% c\nd %%\n**b**";
        for place in [6, 13, 15, text.len() - 7] {
            let caret = place..place;
            let shown = seen(text, slice::from_ref(&caret));
            assert_eq!(shown, "a\n%% one\n\ntwo %% %% c\nd %%\nb", "{place}");
        }
        assert_eq!(seen(text, slice::from_ref(&(0..0))), "**a**\n\n\n \n\nb");
    }

    #[test]
    fn lists_quotes_and_rules_are_drawn() {
        let text = "- one\n  * two\n- [ ] open\n- [x] done\n1. first\n2) [x] second\n> said\n> > again\n> [!note]- A title\n***\n- - -\n-not\n-";
        let clean = "• one\n  • two\n[ ] open\n[done] done\n1. first\n2) [done] second\n|said\n||again\n|A title\n----\n----\n-not\n-";
        assert_eq!(seen(text, &[]), clean);
        let done = read("- [x] done").remove(0);
        let status = Shows::Task { status: 3..4, is_done: true };
        assert_eq!(done.markup, [Markup { range: 0..5, shows: status }]);
        assert_eq!(done.styles, [(6..10, Style::Muted), (6..10, Style::Struck)]);
        assert_eq!(styled("> [!note] A title"), [("A title", Style::Callout)]);
    }

    #[test]
    fn code_and_properties_are_left_alone() {
        let text = "---\ntags: [**a**]\n---\n```sh\n# not **this**\n```\n~~~\n- [ ] nor this\n~~~\n**but** this";
        assert_eq!(seen(text, &[]), text.replace("**but**", "but"));
        assert_eq!(styled("```sh\nls\n```"), [("```sh", Style::Muted), ("```", Style::Muted)]);
        // One that is never closed runs to the end.
        assert_eq!(seen("```\n**a**", &[]), "```\n**a**");
    }

    #[test]
    fn links_know_where_they_go() {
        let text = "[[Plan#Goals|the plan]] [[#^b1]] [n](My%20Note.md#A%20b) [s](https://x.dev \"t\") https://y.dev/a, <mailto:a@b.c> ![[pic.png]] ![p](https://z.dev/p.png) \\[[no]]";
        let line = read(text).remove(0);
        let note = |target: &str, anchor: &str, is_markdown| To::Note {
            target: target.into(),
            anchor: Some(anchor.into()),
            is_markdown,
        };
        let links: Vec<_> = line.links.iter().map(|(at, to)| (&text[at.clone()], to)).collect();
        assert_eq!(
            links,
            [
                ("the plan", &note("Plan", "Goals", false)),
                ("#^b1", &note("", "^b1", false)),
                ("n", &note("My Note.md", "A b", true)),
                ("s", &To::Address("https://x.dev".into())),
                ("https://y.dev/a", &To::Address("https://y.dev/a".into())),
            ]
        );
        let shown = seen(text, &[]);
        assert!(shown.contains("![[pic.png]] ![p](https://z.dev/p.png)"), "{shown}");
        assert_eq!(seen("| [[Plan\\|it]] |", &[]), "| it |");
        assert_eq!(seen("[**b** x](a.md)", &[]), "b x");
        assert_eq!(seen("[https://a.dev](https://a.dev)", &[]), "https://a.dev");
    }

    #[test]
    fn a_place_in_the_code_is_known() {
        let mention = |path: &str, line| Mention {
            path: path.into(),
            line: Some(line),
            ..Mention::default()
        };
        let text = "- in `src/a.rs:42`, not `let a = 1`, [[Plan#^b|it]] or lib/b.rs:7.";
        let shown = read(text).remove(0);
        let place = 6..17;
        assert_eq!(shown.links[0], (place.clone(), To::Code(mention("src/a.rs", 42))));
        assert_eq!(shown.links.len(), 2);
        // Wherever it stands, for who asks about a letter.
        let found = |before: &str| {
            let (range, to) = at(text, text.find(before).unwrap())?;
            Some((&text[range], to))
        };
        assert_eq!(found("a.rs"), Some((&text[place], To::Code(mention("src/a.rs", 42)))));
        assert_eq!(found("b.rs"), Some(("lib/b.rs:7.", To::Code(mention("lib/b.rs", 7)))));
        let to = To::Note { target: "Plan".into(), anchor: Some("^b".into()), is_markdown: false };
        assert_eq!(found("lan#"), Some(("[[Plan#^b|it]]", to)));
        assert_eq!((found("let"), found("or ")), (None, None));
    }

    #[test]
    fn emphasis_is_paired_as_markdown_pairs_it() {
        for (text, clean) in [
            ("***both***", "both"),
            ("**a *b* c**", "a b c"),
            ("*a **b** c*", "a b c"),
            ("**a_b**", "a_b"),
            ("snake_case_name", "snake_case_name"),
            ("__init__ and _so_", "init and so"),
            ("2 * 3 * 4", "2 * 3 * 4"),
            ("**open", "**open"),
            ("\\*not\\* *so*", "\\*not\\* so"),
            ("****", "----"),
            ("a **", "a **"),
            ("**x", "**x"),
            ("*a **b*", "*a *b"),
            ("$5 and $10", "$5 and $10"),
            ("$a_1 * b_2$ is", "a_1 * b_2 is"),
            ("$$x^2$$", "x^2"),
            ("a == b == c", "a == b == c"),
        ] {
            assert_eq!(seen(text, &[]), clean, "{text}");
        }
        let both = [("**both**", Style::Emphasis), ("both", Style::Strong)];
        let mut found = styled("***both***");
        found.sort_by_key(|it| it.0.len());
        found.reverse();
        assert_eq!(found, both);
        assert_eq!(seen("%% `a` **b** %%c", &[]), "c");
        assert_eq!(styled("a #tag/one #12 b#c"), [("#tag/one", Style::Tag)]);
    }

    proptest! {
        /// Whatever a note says, its markup is in order, on its line, and
        /// between characters.
        #[test]
        fn it_holds_for_any_text(text in "([-*_`~=%$#>! \\[\\]()|\\\\a-c0-1é\r\n]|https://|\\[\\[|\\]\\]|- \\[ \\] ){0,60}") {
            let mut last = 0;
            let mut group = 0..0;
            for line in read(&text) {
                prop_assert!(line.range.start >= last);
                let together = line.together.clone();
                prop_assert!(together.start <= line.range.start && line.range.end <= together.end);
                prop_assert!(together == group || together.start >= group.end, "{line:?}");
                group = together;
                for Markup { range, .. } in &line.markup {
                    prop_assert!(range.start >= last && range.start < range.end, "{line:?}");
                    prop_assert!(range.end <= line.range.end);
                    prop_assert!(text.get(range.clone()).is_some());
                    last = range.end;
                }
                for range in line.styles.iter().map(|it| &it.0).chain(line.links.iter().map(|it| &it.0)) {
                    prop_assert!(line.range.start <= range.start && range.end <= line.range.end);
                    prop_assert!(text.get(range.clone()).is_some());
                }
                last = line.range.end;
            }
        }
    }
}
