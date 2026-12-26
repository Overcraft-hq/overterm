//! Reads of a text: letters, words, lines, brackets. Each starts at a place
//! and stops where its answer is; none reads the text from its start.

use std::cell::Cell;
use std::ops::Range;

use overterm_text::{Line, Rope, position};

/// Past this many bytes into a line a column is counted in characters, tabs
/// too, and a longer line's quotes aren't looked at: a file of one line of
/// 50 MB is one.
const LONG: usize = 1 << 16;

/// What letters next to each other make one word: those of one class. A
/// script written without spaces is a class of its own, as Vim has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Blank,
    Punctuation,
    Word,
    Hiragana,
    Katakana,
    Han,
    Hangul,
    Emoji,
}

fn class(char: char) -> Class {
    match char {
        '_' | '0'..='9' | 'a'..='z' | 'A'..='Z' => Class::Word,
        ' ' | '\t' | '\n' | '\r' => Class::Blank,
        '\0'..='\x7f' => Class::Punctuation,
        // ² ³ ¹ ¼ ½ ¾, which are numbers to Unicode.
        '\u{b2}' | '\u{b3}' | '\u{b9}' | '\u{bc}'..='\u{be}' => Class::Punctuation,
        '\u{3041}'..='\u{309f}' => Class::Hiragana,
        '\u{30a1}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9f}' => {
            Class::Katakana
        }
        '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{3fffd}' => Class::Han,
        '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7ff}' => {
            Class::Hangul
        }
        '\u{2600}'..='\u{27bf}' | '\u{1f000}'..='\u{1faff}' => Class::Emoji,
        char if char.is_whitespace() => Class::Blank,
        char if char.is_alphanumeric() => Class::Word,
        _ => Class::Punctuation,
    }
}

/// A text being read. The piece of the rope last read is held, so that going
/// letter by letter asks the rope for each piece once.
#[derive(Clone)]
pub(crate) struct Text<'a> {
    pub rope: &'a Rope,
    piece: Cell<(&'a str, usize)>,
}

impl<'a> Text<'a> {
    pub fn new(rope: &'a Rope) -> Self {
        Self { rope, piece: Cell::new(("", 0)) }
    }

    pub fn len(&self) -> usize {
        self.rope.len()
    }

    /// The piece that has `at`, which is in the text, and where it is in it.
    fn piece(&self, at: usize) -> (&'a str, usize) {
        let (piece, start) = self.piece.get();
        if start <= at && at < start + piece.len() {
            return (piece, at - start);
        }
        let (piece, start) = self.rope.chunk(at);
        self.piece.set((piece, start));
        (piece, at - start)
    }

    pub fn byte(&self, at: usize) -> Option<u8> {
        if at >= self.len() {
            return None;
        }
        let (piece, at) = self.piece(at);
        piece.as_bytes().get(at).copied()
    }

    fn char(&self, at: usize) -> Option<char> {
        if at >= self.len() {
            return None;
        }
        let (piece, at) = self.piece(at);
        piece.get(at..)?.chars().next()
    }

    pub fn string(&self, range: Range<usize>) -> String {
        self.rope.slice(range).to_string()
    }

    // Letters

    pub fn next(&self, at: usize) -> usize {
        let Some(byte) = self.byte(at) else { return self.len() };
        let alone = byte.is_ascii() && byte != b'\r';
        if alone && self.byte(at + 1).is_none_or(|next| next.is_ascii()) {
            return at + 1;
        }
        position::letter_after(self.rope, at)
    }

    pub fn previous(&self, at: usize) -> usize {
        let Some(before) = at.checked_sub(1) else { return 0 };
        let one_more = before.checked_sub(1).and_then(|before| self.byte(before));
        if self.byte(before) == Some(b'\n') {
            return before - usize::from(one_more == Some(b'\r'));
        }
        // An ASCII letter may end one that begins with what isn't.
        if self.byte(before).is_some_and(|byte| byte.is_ascii())
            && one_more.is_none_or(|byte| byte.is_ascii())
        {
            return before;
        }
        position::letter_before(self.rope, at)
    }

    /// `at`, or the start of the letter it is inside of.
    pub fn letter(&self, at: usize) -> usize {
        position::letter_at(self.rope, at)
    }

    pub fn letters(&self, range: Range<usize>) -> usize {
        let mut at = range.start;
        let mut count = 0;
        while at < range.end {
            at = self.next(at);
            count += 1;
        }
        count
    }

    /// The next letter, or the line's end: what `a` and `d%` are past.
    pub fn after(&self, at: usize) -> usize {
        self.next(at).min(self.line(at).text_end).max(at)
    }

    /// The end of `count` letters on the line, or of as many as there are, and
    /// how many those are.
    pub fn some(&self, at: usize, count: usize) -> (usize, usize) {
        let end = self.line(at).text_end;
        let (mut at, mut letters) = (at, 0);
        while letters < count && at < end {
            at = self.next(at);
            letters += 1;
        }
        (at, letters)
    }

    /// Whether the letter at `at` is `letter`.
    pub fn is(&self, at: usize, letter: &str) -> bool {
        let end = at + letter.len();
        self.byte(at) == letter.bytes().next()
            && self.next(at) == end
            && self.rope.slice(at..end) == letter
    }

    // Lines

    pub fn lines(&self) -> usize {
        position::lines(self.rope)
    }

    pub fn number(&self, at: usize) -> usize {
        position::line(self.rope, at)
    }

    pub fn numbered(&self, line: usize) -> Line {
        Line::numbered(self.rope, line)
    }

    pub fn line(&self, at: usize) -> Line {
        Line::at(self.rope, at)
    }

    /// `count` lines further, or the last; None where there is none further.
    pub fn down(&self, line: usize, count: usize) -> Option<usize> {
        let last = self.lines() - 1;
        (count == 0 || line < last).then(|| line.saturating_add(count).min(last))
    }

    pub fn up(&self, line: usize, count: usize) -> Option<usize> {
        (count == 0 || line > 0).then(|| line.saturating_sub(count))
    }

    pub fn is_blank(&self, at: usize) -> bool {
        matches!(self.byte(at), Some(b' ' | b'\t'))
    }

    pub fn over_blanks(&self, mut at: usize, end: usize) -> usize {
        while at < end && self.is_blank(at) {
            at += 1;
        }
        at
    }

    pub fn back_over_blanks(&self, mut at: usize, start: usize) -> usize {
        while at > start && self.is_blank(at - 1) {
            at -= 1;
        }
        at
    }

    /// The first letter of a line that isn't blank, or its end.
    pub fn first_non_blank(&self, line: Line) -> usize {
        self.over_blanks(line.start, line.text_end)
    }

    pub fn is_blank_line(&self, line: Line) -> bool {
        self.first_non_blank(line) == line.text_end
    }

    /// Whether `at` is on a line with nothing in it.
    pub fn is_empty_line(&self, at: usize) -> bool {
        (at == 0 || self.byte(at - 1) == Some(b'\n'))
            && match self.byte(at) {
                None | Some(b'\n') => true,
                Some(b'\r') => self.byte(at + 1) == Some(b'\n'),
                _ => false,
            }
    }

    /// Where the cursor may be: on a letter, or on an empty line.
    pub fn cursor(&self, at: usize) -> usize {
        let line = self.line(at);
        if at < line.text_end || line.text_end == line.start {
            return self.letter(at).min(line.text_end);
        }
        self.previous(line.text_end)
    }

    /// The column of `at` as it looks: a tab goes to the next stop.
    pub fn column(&self, at: usize, tab_width: usize) -> usize {
        let start = self.line(at).start;
        if at - start > LONG {
            return position::chars(self.rope, at) - position::chars(self.rope, start);
        }
        let mut column = 0;
        let mut here = start;
        while here < at {
            column += self.width(here, column, tab_width);
            here = self.next(here);
        }
        column
    }

    fn width(&self, at: usize, column: usize, tab_width: usize) -> usize {
        if self.byte(at) == Some(b'\t') {
            let tab_width = tab_width.max(1);
            return tab_width - column % tab_width;
        }
        1
    }

    /// The letter over `column`, or the line's end.
    pub fn at_column(&self, line: Line, column: usize, tab_width: usize) -> usize {
        if column > LONG {
            let start = position::chars(self.rope, line.start);
            let at = position::from_chars(self.rope, start.saturating_add(column));
            return self.letter(at).min(line.text_end);
        }
        let mut at = line.start;
        let mut here = 0;
        while at < line.text_end {
            here += self.width(at, here, tab_width);
            if here > column {
                break;
            }
            at = self.next(at);
        }
        at
    }

    // Words

    /// `big`: a WORD, whatever isn't blank.
    pub fn class(&self, at: usize, big: bool) -> Class {
        match self.char(at).map_or(Class::Blank, class) {
            Class::Blank => Class::Blank,
            _ if big => Class::Word,
            class => class,
        }
    }

    /// The end of the letters of one class from `at`, on its line.
    pub fn run_end(&self, at: usize, end: usize, big: bool) -> usize {
        let class = self.class(at, big);
        let mut at = at;
        while at < end && self.class(at, big) == class {
            at = self.next(at);
        }
        at
    }

    pub fn run_start(&self, at: usize, start: usize, class: Class, big: bool) -> usize {
        let mut at = at;
        while at > start {
            let before = self.previous(at);
            if self.class(before, big) != class {
                break;
            }
            at = before;
        }
        at
    }

    /// Where the next word starts; an empty line is one. The text's end when
    /// there is none.
    pub fn word(&self, at: usize, big: bool) -> usize {
        let mut next = at;
        if self.class(at, big) != Class::Blank {
            next = self.run_end(at, self.len(), big);
        }
        while next < self.len() && self.class(next, big) == Class::Blank {
            if next != at && self.is_empty_line(next) {
                break;
            }
            next = self.next(next);
        }
        next
    }

    /// The last letter of the word after `at`, or of this one before it.
    pub fn word_end(&self, at: usize, big: bool) -> usize {
        let mut next = self.next(at);
        while next < self.len() && self.class(next, big) == Class::Blank {
            next = self.next(next);
        }
        if next >= self.len() {
            return self.len();
        }
        self.previous(self.run_end(next, self.len(), big))
    }

    pub fn word_back(&self, at: usize, big: bool) -> usize {
        let mut before = at;
        loop {
            if before == 0 {
                return 0;
            }
            before = self.previous(before);
            if self.class(before, big) != Class::Blank {
                return self.run_start(before, 0, self.class(before, big), big);
            }
            if self.is_empty_line(before) {
                return before;
            }
        }
    }

    pub fn word_end_back(&self, at: usize, big: bool) -> usize {
        let class = self.class(at, big);
        let mut before = at;
        if class != Class::Blank {
            before = self.run_start(at, 0, class, big);
        }
        loop {
            if before == 0 {
                return 0;
            }
            before = self.previous(before);
            if self.class(before, big) != Class::Blank || self.is_empty_line(before) {
                return before;
            }
        }
    }

    // Paragraphs

    /// The next empty line after the lines with something in them, from the
    /// start of a line; the text's end, and that there was none.
    pub fn paragraph_end(&self, line: usize) -> Result<usize, usize> {
        let mut at = line;
        while self.is_empty_line(at) {
            if at >= self.len() {
                return Err(at);
            }
            at = self.next(at);
        }
        while let Some(byte) = self.byte(at) {
            at += 1;
            if byte == b'\n' && self.is_empty_line(at) {
                return Ok(at);
            }
        }
        Err(self.len())
    }

    pub fn paragraph_start(&self, line: usize) -> Result<usize, usize> {
        let mut at = line;
        while at > 0 && self.is_empty_line(at) {
            at = self.line(at - 1).start;
        }
        while at > 0 {
            at -= 1;
            if self.byte(at) == Some(b'\n') {
                let is_crlf = at > 0 && self.byte(at - 1) == Some(b'\r');
                let line_end = at - usize::from(is_crlf);
                if self.is_empty_line(line_end) {
                    return Ok(line_end);
                }
            }
        }
        Err(0)
    }

    // Brackets

    /// Whether `at` has an odd number of backslashes before it.
    fn is_escaped(&self, at: usize) -> bool {
        let mut before = at;
        while before > 0 && self.byte(before - 1) == Some(b'\\') {
            before -= 1;
        }
        (at - before) % 2 == 1
    }

    /// What is in quotes on a line, the quotes with it: strings, when its `"`
    /// are even, and one letter between two `'`.
    fn quoted(&self, line: Line) -> Vec<Range<usize>> {
        let (mut strings, mut letters) = (Vec::new(), Vec::new());
        if line.text_end - line.start > LONG {
            return strings;
        }
        let mut open = None;
        let mut at = line.start;
        while at < line.text_end {
            let byte = self.byte(at);
            match (byte, open) {
                (Some(b'\\'), _) => at += 1,
                (Some(b'"'), None) => open = Some(at),
                (Some(b'"'), Some(start)) => {
                    strings.push(start..at + 1);
                    open = None;
                }
                (Some(b'\''), None) => {
                    let inside = at + 1 + usize::from(self.byte(at + 1) == Some(b'\\'));
                    let end = self.next(inside);
                    if end < line.text_end && self.byte(end) == Some(b'\'') {
                        letters.push(at..end + 1);
                        at = end;
                    }
                }
                _ => {}
            }
            at += 1;
        }
        if open.is_some() {
            strings.clear();
        }
        strings.extend(letters);
        strings
    }

    /// The bracket that goes with one of `open` and `close`, looked for from
    /// `at`: forward past it, or back before it. One in quotes goes with one
    /// in the same quotes, and any other with none in quotes.
    fn partner(
        &self,
        at: usize,
        forward: bool,
        open: u8,
        close: u8,
        home: Option<&Range<usize>>,
    ) -> Option<usize> {
        let mut quoted: Option<(Line, Vec<Range<usize>>)> = None;
        let (ours, theirs) = if forward { (open, close) } else { (close, open) };
        let mut depth = 1usize;
        let mut here = at;
        loop {
            if forward {
                here += 1;
            } else {
                here = here.checked_sub(1)?;
            }
            let byte = self.byte(here)?;
            if home.is_some_and(|home| !home.contains(&here)) {
                return None;
            }
            if (byte != ours && byte != theirs) || self.is_escaped(here) {
                continue;
            }
            if home.is_none() {
                if !quoted.as_ref().is_some_and(|(line, _)| (line.start..line.end).contains(&here))
                {
                    let line = self.line(here);
                    quoted = Some((line, self.quoted(line)));
                }
                let quoted = quoted.iter().flat_map(|(_, quoted)| quoted);
                if quoted.into_iter().any(|quoted| quoted.contains(&here)) {
                    continue;
                }
            }
            if byte == ours {
                depth += 1;
            } else {
                depth -= 1;
            }
            if depth == 0 {
                return Some(here);
            }
        }
    }

    /// The string `at` is in, on neither of its quotes.
    fn string_around(&self, at: usize) -> Option<Range<usize>> {
        let mut quoted = self.quoted(self.line(at)).into_iter();
        quoted.find(|quoted| {
            quoted.start < at && at + 1 < quoted.end && self.byte(quoted.start) == Some(b'"')
        })
    }

    /// The other of the brackets at `at`.
    pub fn other_bracket(&self, at: usize) -> Option<usize> {
        let (open, close, forward) = match self.byte(at)? {
            b'(' => (b'(', b')', true),
            b'[' => (b'[', b']', true),
            b'{' => (b'{', b'}', true),
            b')' => (b'(', b')', false),
            b']' => (b'[', b']', false),
            b'}' => (b'{', b'}', false),
            _ => return None,
        };
        self.partner(at, forward, open, close, self.string_around(at).as_ref())
    }

    /// What closes the bracket at `at`.
    pub fn closing(&self, at: usize, open: u8, close: u8) -> Option<usize> {
        self.partner(at, true, open, close, self.string_around(at).as_ref())
    }

    /// The bracket open around `at`. Quotes say nothing here, to Vim either.
    pub fn enclosing(&self, at: usize, open: u8, close: u8) -> Option<usize> {
        let mut depth = 0usize;
        for here in (0..at).rev() {
            let byte = self.byte(here);
            if (byte != Some(open) && byte != Some(close)) || self.is_escaped(here) {
                continue;
            }
            if byte == Some(close) {
                depth += 1;
            } else if depth == 0 {
                return Some(here);
            } else {
                depth -= 1;
            }
        }
        None
    }

    /// The first `quote` from `at` that isn't escaped, before `end`.
    pub fn quote_after(&self, at: usize, end: usize, quote: u8) -> Option<usize> {
        (at..end).find(|at| self.byte(*at) == Some(quote) && !self.is_escaped(*at))
    }

    pub fn quote_before(&self, at: usize, start: usize, quote: u8) -> Option<usize> {
        (start..at).rev().find(|at| self.byte(*at) == Some(quote) && !self.is_escaped(*at))
    }
}
