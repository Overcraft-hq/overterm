//! Reads around a place: the lines a command touches, never the whole text.

use ropey::Rope;

use crate::edit::Selection;
use crate::position;

/// Letters, digits and `_`, in any script.
pub(crate) fn is_word(char: char) -> bool {
    char == '_' || char.is_alphanumeric()
}

pub(crate) fn is_blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}

/// Where a line starts, where its text ends (before `\n` or `\r\n`), and
/// where the next one starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub start: usize,
    pub text_end: usize,
    pub end: usize,
}

impl Line {
    /// The line `at` is on.
    pub fn at(text: &Rope, at: usize) -> Self {
        Scanner(text).line(at)
    }

    /// A line by its number, from 0; past the last one, the end of the text.
    pub fn numbered(text: &Rope, line: usize) -> Self {
        Scanner(text).numbered(line)
    }

    pub fn has_ending(self) -> bool {
        self.end > self.text_end
    }
}

/// The lines some selections cover.
#[derive(Debug, Clone)]
pub(crate) struct Block {
    pub first: Line,
    pub last: Line,
    pub selections: Vec<Selection>,
}

#[derive(Clone, Copy)]
pub(crate) struct Scanner<'a>(pub &'a Rope);

impl<'a> Scanner<'a> {
    pub fn len(self) -> usize {
        self.0.len()
    }

    pub fn byte(self, at: usize) -> Option<u8> {
        self.0.get_byte(at)
    }

    pub fn string(self, start: usize, end: usize) -> String {
        if start < end { self.0.slice(start..end).to_string() } else { String::new() }
    }

    pub fn line_start(self, at: usize) -> usize {
        position::line_start(self.0, position::line(self.0, at))
    }

    pub fn line(self, at: usize) -> Line {
        self.numbered(position::line(self.0, at))
    }

    pub fn numbered(self, line: usize) -> Line {
        let start = position::line_start(self.0, line);
        let end = position::line_start(self.0, line + 1);
        let mut text_end = end;
        if line + 1 < position::lines(self.0) {
            text_end -= 1;
            if text_end > start && self.byte(text_end - 1) == Some(b'\r') {
                text_end -= 1;
            }
        }
        Line { start, text_end, end }
    }

    pub fn after(self, line: Line) -> Option<Line> {
        line.has_ending().then(|| self.line(line.end))
    }

    pub fn before(self, line: Line) -> Option<Line> {
        (line.start > 0).then(|| self.line(line.start - 1))
    }

    /// The first byte of the line that isn't a space or a tab.
    pub fn indent_end(self, line: Line) -> usize {
        let blanks = self.0.bytes_at(line.start).take_while(|byte| is_blank(*byte)).count();
        (line.start + blanks).min(line.text_end)
    }

    /// After the last byte that isn't one; the line's start when all are.
    pub fn trimmed_end(self, line: Line) -> usize {
        self.back_over_blanks(line.text_end, line.start)
    }

    pub fn back_over_blanks(self, mut at: usize, start: usize) -> usize {
        let mut bytes = self.0.bytes_at(at);
        while at > start && bytes.prev().is_some_and(is_blank) {
            at -= 1;
        }
        at
    }

    pub fn starts_with(self, token: &str, at: usize, end: usize) -> bool {
        at + token.len() <= end
            && self.0.bytes_at(at).take(token.len()).eq(token.as_bytes().iter().copied())
    }

    /// The column as it looks: a tab goes to the next stop.
    pub fn column(self, at: usize, tab_width: usize) -> usize {
        let start = self.line_start(at);
        self.0.slice(start..at).chars().fold(0, |column, char| {
            column + if char == '\t' { tab_width - column % tab_width } else { 1 }
        })
    }

    pub fn char_before(self, at: usize) -> Option<char> {
        self.0.chars_at(at).prev()
    }

    pub fn char_at(self, at: usize) -> Option<char> {
        self.0.chars_at(at).next()
    }

    /// The word around a caret, or just before or after it.
    pub fn word(self, at: usize) -> Option<Selection> {
        let mut back = self.0.chars_at(at);
        let before: usize = std::iter::from_fn(|| back.prev())
            .take_while(|char| is_word(*char))
            .map(char::len_utf8)
            .sum();
        let after: usize =
            self.0.chars_at(at).take_while(|char| is_word(*char)).map(char::len_utf8).sum();
        (before + after > 0).then(|| at - before..at + after)
    }

    pub fn is_whole_word(self, found: &Selection) -> bool {
        !self.char_before(found.start).is_some_and(is_word)
            && !self.char_at(found.end).is_some_and(is_word)
    }

    /// The lines of each selection — one that ends at a line's start doesn't
    /// take that line. Those that share a line are one block, and with
    /// `adjacent` those that touch.
    pub fn blocks(self, selections: &[Selection], adjacent: bool) -> Vec<Block> {
        let mut blocks: Vec<Block> = Vec::new();
        for selection in selections {
            let first = self.line(selection.start);
            let mut end = selection.end;
            if end > first.start && !selection.is_empty() && self.byte(end - 1) == Some(b'\n') {
                end -= 1;
            }
            let last = self.line(end);
            match blocks.last_mut() {
                Some(block)
                    if first.start < block.last.end
                        || first.start == block.last.start
                        || (adjacent && first.start == block.last.end) =>
                {
                    if last.end >= block.last.end {
                        block.last = last;
                    }
                    block.selections.push(selection.clone());
                }
                _ => blocks.push(Block { first, last, selections: vec![selection.clone()] }),
            }
        }
        blocks
    }

    pub fn lines(self, block: &Block) -> Vec<Line> {
        let first = position::line(self.0, block.first.start);
        let last = position::line(self.0, block.last.start);
        (first..=last).map(|line| self.numbered(line)).collect()
    }
}
