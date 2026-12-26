//! Places in a text as the protocol says them: a line, and how far into it.
//!
//! Lines end at `\n`, with or without a `\r` before it, as our rope has them.
//! The protocol also ends one at a `\r` alone, and servers don't agree about
//! it, so a text with such a line is given to none ([`has_old_line_ends`]).

use overterm_text::position::{self, Point};
use overterm_text::{Rope, Selection};

/// What a column counts. Ours are bytes; a server that offers UTF-8 is asked
/// for it, and any other counts UTF-16.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    Utf8,
    #[default]
    Utf16,
}

/// A place in a text a server speaks of, from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

impl Encoding {
    pub fn position(self, text: &Rope, byte: usize) -> Position {
        let Point { line, column } = match self {
            Self::Utf8 => position::point(text, byte),
            Self::Utf16 => position::utf16_point(text, byte),
        };
        let number = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
        Position { line: number(line), character: number(column) }
    }

    /// Past a line's end: its end, before a `\r\n`. Past the last: the text's.
    pub fn byte(self, text: &Rope, place: Position) -> usize {
        let point = Point { line: place.line as usize, column: place.character as usize };
        let byte = match self {
            Self::Utf8 => position::from_point(text, point),
            Self::Utf16 => position::from_utf16_point(text, point),
        };
        let is_inside_an_end = byte > 0
            && byte < text.len()
            && text.byte(byte) == b'\n'
            && text.byte(byte - 1) == b'\r';
        byte - usize::from(is_inside_an_end)
    }

    pub fn bytes(self, text: &Rope, range: Range) -> Selection {
        let start = self.byte(text, range.start);
        start..self.byte(text, range.end).max(start)
    }
}

/// Whether some line ends in a `\r` alone.
pub(crate) fn has_old_line_ends(text: &Rope) -> bool {
    let mut after_return = false;
    for chunk in text.chunks() {
        let bytes = chunk.as_bytes();
        if after_return && bytes.first() != Some(&b'\n') {
            return true;
        }
        let is_alone = |at: usize| bytes.get(at + 1).is_some_and(|&next| next != b'\n');
        if chunk.match_indices('\r').any(|(at, _)| is_alone(at)) {
            return true;
        }
        after_return = bytes.last() == Some(&b'\r');
    }
    after_return
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    #[test]
    fn places_and_bytes() {
        let text = Rope::from_str("a🎉\nbc\nd");
        // The byte, and the column in both.
        for (byte, line, utf8, utf16) in
            [(0, 0, 0, 0), (1, 0, 1, 1), (5, 0, 5, 3), (6, 1, 0, 0), (7, 1, 1, 1), (10, 2, 1, 1)]
        {
            for (encoding, column) in [(Encoding::Utf8, utf8), (Encoding::Utf16, utf16)] {
                assert_eq!(encoding.position(&text, byte), at(line, column), "{byte}");
                assert_eq!(encoding.byte(&text, at(line, column)), byte, "{line}:{column}");
            }
        }
        let range = Range { start: at(0, 1), end: at(0, 3) };
        assert_eq!(Encoding::Utf16.bytes(&text, range), 1..5);
        assert_eq!(Encoding::Utf16.byte(&Rope::new(), at(0, 0)), 0);
        // Inside a character: before it.
        assert_eq!(Encoding::Utf16.byte(&text, at(0, 2)), 1);
        assert_eq!(Encoding::Utf8.byte(&text, at(0, 3)), 1);
        // The wrong way round is nothing there.
        assert_eq!(Encoding::Utf8.bytes(&text, Range { start: at(1, 0), end: at(0, 0) }), 6..6);
    }

    #[test]
    fn past_the_end_is_the_end() {
        let text = Rope::from_str("a🎉b\r\nüx\r\n");
        for encoding in [Encoding::Utf8, Encoding::Utf16] {
            assert_eq!(encoding.byte(&text, at(0, u32::MAX)), 6);
            assert_eq!(encoding.byte(&text, at(1, 50)), 11);
            assert_eq!(encoding.byte(&text, at(9, 0)), text.len());
        }
        assert_eq!(Encoding::Utf16.byte(&text, at(1, 3)), 11, "between the \\r and the \\n");
    }

    #[test]
    fn a_return_alone_is_seen() {
        let has = |text: &str| has_old_line_ends(&Rope::from_str(text));
        assert!(!has("") && !has("a\r\nb\n") && !has("\r\n\r\n"));
        assert!(has("a\rb") && has("\r") && has("a\r\r\n") && has("a\r\nb\r"));
        // Wherever the rope cuts it.
        let long = "x\r\n".repeat(10_000);
        assert!(!has(&long) && has(&format!("{long}\r{long}")));
    }
}
