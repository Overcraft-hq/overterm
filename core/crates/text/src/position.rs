//! A place in a text said four ways: bytes (ours), characters, UTF-16 (the
//! systems' input methods and language servers), and a line with a column.
//!
//! What comes from outside may be past the end or inside a character: it is
//! brought to the nearest place before it, never a panic.

use ropey::{LineType, Rope};
use unicode_segmentation::UnicodeSegmentation;

const LF: LineType = LineType::LF;

/// A line and the bytes into it, both from 0: tree-sitter's point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Point {
    pub line: usize,
    pub column: usize,
}

/// `byte`, or the nearest place between two characters before it.
pub fn clamp(text: &Rope, byte: usize) -> usize {
    text.floor_char_boundary(byte.min(text.len()))
}

/// The longest a letter may be said to be, in bytes.
const MAX_LETTER: usize = 256;

/// Where the letter before `byte` starts: a letter is what a person sees as
/// one, so an emoji of seven code points, or a `\r\n`, is one.
pub fn letter_before(text: &Rope, byte: usize) -> usize {
    let near = text.slice(clamp(text, byte.saturating_sub(MAX_LETTER))..byte).to_string();
    byte - near.graphemes(true).next_back().map_or(0, str::len)
}

/// Where the letter that starts at `byte` ends.
pub fn letter_after(text: &Rope, byte: usize) -> usize {
    let near = text.slice(byte..clamp(text, byte.saturating_add(MAX_LETTER))).to_string();
    byte + near.graphemes(true).next().map_or(0, str::len)
}

/// `byte`, or the start of the letter it is inside of.
pub fn letter_at(text: &Rope, byte: usize) -> usize {
    let byte = clamp(text, byte);
    let start =
        clamp(text, byte.saturating_sub(MAX_LETTER)).max(line_start(text, line(text, byte)));
    let near = text.slice(start..clamp(text, byte + MAX_LETTER)).to_string();
    let starts = near.grapheme_indices(true).map(|(at, _)| start + at);
    if byte == text.len() {
        byte
    } else {
        starts.take_while(|at| *at <= byte).last().unwrap_or(byte)
    }
}

pub fn chars(text: &Rope, byte: usize) -> usize {
    text.byte_to_char_idx(clamp(text, byte))
}

pub fn from_chars(text: &Rope, chars: usize) -> usize {
    text.char_to_byte_idx(chars.min(text.len_chars()))
}

pub fn utf16(text: &Rope, byte: usize) -> usize {
    text.byte_to_utf16_idx(clamp(text, byte))
}

/// Inside a surrogate pair: the place before the character.
pub fn from_utf16(text: &Rope, units: usize) -> usize {
    text.utf16_to_byte_idx(units.min(text.len_utf16()))
}

/// How many lines there are: one more than there are line endings.
pub fn lines(text: &Rope) -> usize {
    text.len_lines(LF)
}

/// The line `byte` is on, from 0.
pub fn line(text: &Rope, byte: usize) -> usize {
    text.byte_to_line_idx(byte.min(text.len()), LF)
}

/// Where a line starts; past the last one, the end of the text.
pub fn line_start(text: &Rope, line: usize) -> usize {
    if line >= lines(text) { text.len() } else { text.line_to_byte_idx(line, LF) }
}

pub fn point(text: &Rope, byte: usize) -> Point {
    let byte = clamp(text, byte);
    let line = line(text, byte);
    Point { line, column: byte - line_start(text, line) }
}

/// A column past its line's end is the end of the line, before its `\n`.
pub fn from_point(text: &Rope, point: Point) -> usize {
    if point.line >= lines(text) {
        return text.len();
    }
    let next = line_start(text, point.line + 1);
    let end = if point.line + 1 < lines(text) { next - 1 } else { next };
    clamp(text, line_start(text, point.line).saturating_add(point.column).min(end))
}

/// A line with its column in UTF-16 units, as a language server says one.
pub fn utf16_point(text: &Rope, byte: usize) -> Point {
    let at = point(text, byte);
    let start = line_start(text, at.line);
    Point { line: at.line, column: utf16(text, start + at.column) - utf16(text, start) }
}

pub fn from_utf16_point(text: &Rope, point: Point) -> usize {
    if point.line >= lines(text) {
        return text.len();
    }
    let start = line_start(text, point.line);
    let end = from_point(text, Point { line: point.line, column: usize::MAX });
    from_utf16(text, utf16(text, start).saturating_add(point.column)).min(end)
}
