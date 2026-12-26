//! Text objects: `iw`, `a"`, `i{`, `ap`.

use std::ops::Range;

use crate::Visual;
use crate::command::{Object, What};
use crate::motion::{Span, exclusive};
use crate::scan::{Class, Text};

/// The object at `at`, for an operator. None when there aren't as many of
/// them as `times` asks for: nothing is done then.
pub(crate) fn object(object: Object, at: usize, times: usize, text: &Text) -> Option<Span> {
    let around = object.around;
    match object.what {
        What::Word { big } => {
            let range = Words { text, big, around }.at(at, times)?;
            // The text's last line, when it is empty, isn't one of them.
            if !around && range.end == text.len() && text.is_empty_line(range.end) {
                return Some(exclusive(text, range.start, range.end));
            }
            Some(Span::Letters(range))
        }
        What::Quote(quote) => {
            Some(Span::Letters(quotes(quote, at, text)?.range(around, times, text)))
        }
        What::Pair { open, close } => {
            let opener = opener(at, open, close, text)?;
            let range = block(opener, opener > at, open, close, around, times, text)?;
            Some(exclusive(text, range.start, range.end))
        }
        What::Paragraph => {
            let (first, last) = paragraph(text.number(at), around, times, text)?;
            Some(Span::Lines(first, last))
        }
    }
}

/// What the object makes of a selection: itself when only a letter was
/// selected, more of what is selected otherwise.
pub(crate) fn widen(object: Object, from: Visual, times: usize, text: &Text) -> Option<Visual> {
    let around = object.around;
    let is_one = from.anchor == from.cursor;
    let backward = from.cursor < from.anchor;
    let (start, last) = (from.anchor.min(from.cursor), from.anchor.max(from.cursor));
    let chosen = |range: Range<usize>| {
        let (start, end) = (text.letter(range.start), text.letter(range.end));
        let cursor = if end <= start { start } else { text.previous(end) };
        Some(Visual { anchor: start, cursor, lines: false })
    };
    match object.what {
        What::Word { big } => {
            let words = Words { text, big, around };
            if is_one {
                return chosen(words.at(from.cursor, times)?);
            }
            let cursor = if backward {
                words.back(from.cursor, times)?
            } else {
                text.previous(words.on(from.cursor, times)?)
            };
            Some(Visual { cursor, lines: false, ..from })
        }
        What::Quote(quote) => {
            let end = text.next(last);
            let line = text.line(from.cursor);
            let next = |at| text.quote_after(at, line.text_end, quote);
            let is_inside = |found: &Quotes| found.open < start && end <= found.close;
            let has_quote = (start..end).any(|at| text.byte(at) == Some(quote));
            if !is_one && has_quote && !backward {
                // More than a string: up to the end of the next one.
                let open = next(end)?;
                let next = Quotes { open, close: next(open + 1)? };
                let cursor = text.previous(next.range(around, times, text).end);
                return Some(Visual { cursor, lines: false, ..from });
            }
            let found = if is_one {
                quotes(quote, from.cursor, text)?
            } else {
                strings(quote, line.start, from.cursor, text)?
            };
            if start == text.next(found.open) && end == found.close {
                return chosen(if around {
                    found.range(true, 1, text)
                } else {
                    found.open..text.next(found.close)
                });
            }
            // One it isn't in is one after it: that one and nothing before.
            (is_one || !has_quote || is_inside(&found)).then_some(())?;
            chosen(found.range(around, times, text))
        }
        What::Pair { open, close } => {
            let mut opener = opener(start, open, close, text)?;
            let is_after = opener > start;
            if is_one || is_after {
                return chosen(block(opener, is_after, open, close, around, times, text)?);
            }
            let selected = start..text.next(last);
            let mut left = times;
            loop {
                let range = block(opener, false, open, close, around, 1, text)?;
                let is_more = range.start < selected.start || selected.end < range.end;
                if is_more {
                    left -= 1;
                    if left == 0 {
                        return chosen(range);
                    }
                }
                opener = text.enclosing(opener, open, close)?;
            }
        }
        What::Paragraph => {
            let (first, last) = (text.number(start), text.number(last));
            let runs = if around { times.saturating_mul(2) } else { times };
            // At the text's edge: its first column.
            let to = |line: usize| text.numbered(line).start;
            if first == last {
                // One line that is selected whole and is all there is of it
                // has had its turn.
                let is_whole = alike_back(first, text) == first && alike(first, text) == first;
                let (more, left) = more_on(first, runs, text);
                let (first, last) = if from.lines && is_whole && left == 0 {
                    (first, more)
                } else {
                    paragraph(first, around, times, text)?
                };
                return Some(Visual { anchor: to(first), cursor: to(last), lines: true });
            }
            let line =
                if backward { more_back(first, runs, text) } else { more_on(last, runs, text).0 };
            Some(Visual { cursor: to(line), ..from })
        }
    }
}

struct Words<'a, 'b> {
    text: &'a Text<'b>,
    big: bool,
    around: bool,
}

impl Words<'_, '_> {
    fn is_blank(&self, at: usize) -> bool {
        self.text.class(at, self.big) == Class::Blank
    }

    fn at(&self, at: usize, times: usize) -> Option<Range<usize>> {
        let text = self.text;
        let line = text.line(at);
        let at = at.min(line.text_end);
        let mut start = text.run_start(at, line.start, text.class(at, self.big), self.big);
        if at == line.text_end {
            start = at;
        }
        let end = self.further(start, times)?;
        // The last word of a line has no blanks after it: those before it are
        // taken, but not the line's indentation.
        if self.around && !self.is_blank(at) && !self.is_blank(text.previous(end)) {
            let before = text.back_over_blanks(start, line.start);
            if before > line.start {
                start = before;
            }
        }
        Some(start..end)
    }

    /// From the letter after `cursor`, which is selected.
    fn on(&self, cursor: usize, times: usize) -> Option<usize> {
        let next = self.text.next(cursor);
        let line = self.text.line(cursor);
        // The end of a line that has letters is no letter of its own.
        let next = if next == line.text_end { line.end } else { next };
        (next < self.text.len()).then_some(())?;
        self.further(next, times)
    }

    fn further(&self, from: usize, times: usize) -> Option<usize> {
        let mut end = from;
        for time in 0..times {
            let mut at = end;
            let line = self.text.line(at);
            if time > 0 && at == line.text_end {
                line.has_ending().then_some(())?;
                at = line.end;
            }
            end = if self.around && self.is_blank(at) {
                self.run(self.over_all_blanks(at)?)
            } else {
                self.run(at)
            };
            if self.around && !self.is_blank(at) {
                end = self.text.over_blanks(end, self.text.line(end).text_end);
            }
        }
        Some(end)
    }

    /// The end of the word or the blanks at `at`; an empty line is one of them.
    fn run(&self, at: usize) -> usize {
        self.text.run_end(at, self.text.line(at).text_end, self.big)
    }

    /// The next letter that isn't blank, on a later line too, or the next
    /// empty line.
    fn over_all_blanks(&self, at: usize) -> Option<usize> {
        let mut at = at;
        while at < self.text.len() && self.is_blank(at) {
            at = self.text.next(at);
            if self.text.is_empty_line(at) {
                return Some(at);
            }
        }
        (at < self.text.len()).then_some(at)
    }

    /// Back from `cursor`, which is selected.
    fn back(&self, cursor: usize, times: usize) -> Option<usize> {
        let text = self.text;
        // What is before a place: its start, and whether it is blank. The
        // line before ends with its last letter; an empty one is a blank.
        let run = |end: usize| {
            let mut last = text.previous(end);
            let line = text.line(last);
            if last == line.text_end {
                if line.start == last {
                    return (last, true);
                }
                last = text.previous(last);
            }
            let class = text.class(last, self.big);
            (text.run_start(last, line.start, class, self.big), class == Class::Blank)
        };
        let mut start = cursor;
        for _ in 0..times {
            (start > 0).then_some(())?;
            let (first, was_blank) = run(start);
            start = first;
            if self.around && start > 0 {
                let (next, is_blank) = run(start);
                if was_blank != is_blank {
                    start = next;
                }
            }
        }
        Some(start)
    }
}

struct Quotes {
    open: usize,
    close: usize,
}

impl Quotes {
    /// `2i"` has the quotes, and no blanks.
    fn range(&self, around: bool, times: usize, text: &Text) -> Range<usize> {
        let (start, end) = (self.open, text.next(self.close));
        if !around {
            return if times > 1 { start..end } else { text.next(start)..self.close };
        }
        let line = text.line(start);
        let after = text.over_blanks(end, line.text_end);
        if after > end { start..after } else { text.back_over_blanks(start, line.start)..end }
    }
}

/// The string at `at`, or the next one on its line.
fn quotes(quote: u8, at: usize, text: &Text) -> Option<Quotes> {
    let line = text.line(at);
    let next = |at| text.quote_after(at, line.text_end, quote);
    if text.byte(at) == Some(quote) {
        // Which of the two it is only the line says.
        return strings(quote, line.start, at, text);
    }
    match text.quote_before(at, line.start, quote) {
        Some(before) => Some(Quotes { open: before, close: next(at)? }),
        None => strings(quote, at, at, text),
    }
}

/// The first of the line's strings, counted from `from`, that ends at `at` or
/// after it.
fn strings(quote: u8, from: usize, at: usize, text: &Text) -> Option<Quotes> {
    let line = text.line(at);
    let next = |at| text.quote_after(at, line.text_end, quote);
    let mut open = next(from)?;
    loop {
        let close = next(open + 1)?;
        if at <= close {
            return Some(Quotes { open, close });
        }
        open = next(close + 1)?;
    }
}

/// The bracket the block at `at` opens with; not in one, the next that opens.
fn opener(at: usize, open: u8, close: u8, text: &Text) -> Option<usize> {
    if text.byte(at) == Some(open) {
        return Some(at);
    }
    if let Some(opener) = text.enclosing(at, open, close) {
        return Some(opener);
    }
    // One that closes, but for one here, takes the next that opens for its own.
    let mut depth = 0usize;
    for at in at + 1..text.len() {
        let byte = text.byte(at);
        if byte == Some(close) {
            depth += 1;
        } else if byte == Some(open) {
            if depth == 0 {
                return Some(at);
            }
            depth -= 1;
        }
    }
    None
}

fn block(
    opener: usize,
    is_ahead: bool,
    open: u8,
    close: u8,
    around: bool,
    times: usize,
    text: &Text,
) -> Option<Range<usize>> {
    let mut opener = opener;
    for _ in 1..times {
        opener = if is_ahead {
            // One further on, more of them is further in.
            let bracket = |at: &usize| matches!(text.byte(*at), Some(b) if b == open || b == close);
            (opener + 1..text.len()).find(bracket).filter(|at| text.byte(*at) == Some(open))?
        } else {
            text.enclosing(opener, open, close)?
        };
    }
    let closer = text.closing(opener, open, close)?;
    if around {
        return Some(opener..text.next(closer));
    }
    // A block of lines is the lines between, without its brackets' own.
    let mut start = text.next(opener);
    let first = text.line(start);
    if start == first.text_end && first.has_ending() {
        start = first.end;
    }
    let last = text.line(closer).start;
    let is_alone = last > opener && text.over_blanks(last, closer) == closer;
    let end = if is_alone { last } else { closer };
    Some(start.min(end)..end)
}

/// The lines after `line` that are as blank as it is, and it.
fn alike(line: usize, text: &Text) -> usize {
    let is_blank = |line| text.is_blank_line(text.numbered(line));
    let blank = is_blank(line);
    let mut last = line;
    while last + 1 < text.lines() && is_blank(last + 1) == blank {
        last += 1;
    }
    last
}

fn alike_back(line: usize, text: &Text) -> usize {
    let is_blank = |line| text.is_blank_line(text.numbered(line));
    let blank = is_blank(line);
    let mut first = line;
    while first > 0 && is_blank(first - 1) == blank {
        first -= 1;
    }
    first
}

fn paragraph(line: usize, around: bool, times: usize, text: &Text) -> Option<(usize, usize)> {
    let is_blank = |line| text.is_blank_line(text.numbered(line));
    let mut first = alike_back(line, text);
    let mut last = alike(line, text);
    let runs = if around { times.saturating_mul(2) } else { times };
    for run in 1..runs {
        if last + 1 < text.lines() {
            last = alike(last + 1, text);
        } else if around && run + 1 == runs && !is_blank(last) {
            // No blank lines after the last paragraph: those before it.
            first = if first > 0 { alike_back(first - 1, text) } else { 0 };
        } else {
            return None;
        }
    }
    Some((first, last))
}

/// So many paragraphs and runs of blank lines more, or as many as there are;
/// and how many there weren't.
fn more_on(line: usize, runs: usize, text: &Text) -> (usize, usize) {
    let mut last = line;
    for run in 0..runs {
        if last + 1 == text.lines() {
            return (last, runs - run);
        }
        last = alike(last + 1, text);
    }
    (last, 0)
}

fn more_back(line: usize, runs: usize, text: &Text) -> usize {
    let mut first = line;
    for _ in 0..runs {
        if first == 0 {
            break;
        }
        first = alike_back(first - 1, text);
    }
    first
}
