//! What the editor's keys do, as VS Code and Zed have them: auto-indent,
//! pairs, comments, lines moved and joined, occurrences. Each is a function
//! of the text and its selections that reads only the lines it touches, and
//! answers with an [`Edit`] for [`Buffer::edit`](crate::Buffer::edit) — or
//! with None when there is nothing to do, or when the key means itself.
//!
//! `language` is a language's id as `overterm-syntax` names it.

use ropey::Rope;
use unicode_segmentation::UnicodeSegmentation;

use crate::edit::{Change, Edit, Selection, carry, carry_place, merged};
use crate::indent::{IndentStyle, LineEnding};
use crate::lines::{Line, Scanner, is_blank, is_word};
use crate::position;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

/// How a language comments a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentStyle {
    /// What starts it: `//`.
    Line(&'static str),
    /// What goes around each line: `<!--` and `-->`.
    Block(&'static str, &'static str),
}

/// What is selected after ⌘D, and whether the next one looks for whole words
/// only: it does when the first began at a caret. The view hands it back, and
/// forgets it when the selection changes any other way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrences {
    pub selections: Vec<Selection>,
    pub whole_word: bool,
}

/// Puts an edit together change by change, in the text's order, each with
/// the selections it leaves, said from where its new text starts.
#[derive(Default)]
struct Builder {
    changes: Vec<Change>,
    selections: Vec<Selection>,
    growth: isize,
}

impl Builder {
    fn add(&mut self, change: Change, caret: usize) {
        self.add_with(change, [(caret as isize, 0)]);
    }

    /// `selections`: their starts from the change's, and their lengths.
    fn add_with(
        &mut self,
        mut change: Change,
        selections: impl IntoIterator<Item = (isize, usize)>,
    ) {
        // Two carets among the same blanks both take them: the first does.
        let end = self.changes.last().map_or(0, |last| last.range.end);
        change.range = change.range.start.max(end)..change.range.end.max(end);
        let start = change.range.start.saturating_add_signed(self.growth);
        self.selections.extend(selections.into_iter().map(|(from, length)| {
            let from = start.saturating_add_signed(from);
            from..from + length
        }));
        self.growth += change.growth();
        self.changes.push(change);
    }

    /// A caret that moves and changes nothing.
    fn caret(&mut self, at: usize) {
        let at = at.saturating_add_signed(self.growth);
        self.selections.push(at..at);
    }

    fn edit(self) -> Edit {
        Edit { changes: self.changes, selections: merged(self.selections) }
    }
}

// Return

/// Return: the new line takes this one's indentation, and a level more after
/// an opener at the end (`{ ( [`; `:` in Python and YAML; `do` and `then` in
/// the shell, Ruby, Lua and Elixir). Between a pair the closer goes to a line
/// of its own. Blanks after the caret don't come along, and a line left with
/// only blanks is left empty.
pub fn newline(
    text: &Rope,
    selections: &[Selection],
    style: IndentStyle,
    language: Option<&str>,
) -> Edit {
    let scan = Scanner(text);
    let ending = LineEnding::for_new_lines(text);
    let mut builder = Builder::default();
    for selection in merged(selections.iter().cloned()) {
        let line = scan.line(selection.start);
        let indent_end = scan.indent_end(line);
        let indent = scan.string(line.start, indent_end.min(selection.start));
        let start = if indent_end >= selection.start { line.start } else { selection.start };
        let last = scan.line(selection.end);
        let end = selection.end
            + text
                .bytes_at(selection.end)
                .take(last.text_end - selection.end.min(last.text_end))
                .take_while(|byte| is_blank(*byte))
                .count();

        let opener = opener(scan, selection.start, line.start, language);
        let mut new = format!("{ending}{indent}");
        if opener.is_some() {
            new += &style.unit();
        }
        let caret = new.len();
        let closer = opener.and_then(partner).map(|(closer, _)| closer);
        if closer.is_some() && end < last.text_end && scan.byte(end) == closer {
            new += ending;
            new += &indent;
        }
        builder.add(Change::new(start..end, new), caret);
    }
    builder.edit()
}

/// A new line under each caret's, indented as Return at its end would.
pub fn insert_line_below(
    text: &Rope,
    selections: &[Selection],
    style: IndentStyle,
    language: Option<&str>,
) -> Edit {
    let scan = Scanner(text);
    let ending = LineEnding::for_new_lines(text);
    let mut builder = Builder::default();
    let mut lines: Vec<_> =
        merged(selections.iter().cloned()).iter().map(|one| scan.line(one.end)).collect();
    lines.dedup();
    for line in lines {
        let mut new = format!("{ending}{}", scan.string(line.start, scan.indent_end(line)));
        if opener(scan, line.text_end, line.start, language).is_some() {
            new += &style.unit();
        }
        let caret = new.len();
        builder.add(Change::new(line.text_end..line.text_end, new), caret);
    }
    builder.edit()
}

/// A new line over each caret's, at its indentation.
pub fn insert_line_above(text: &Rope, selections: &[Selection]) -> Edit {
    let scan = Scanner(text);
    let ending = LineEnding::for_new_lines(text);
    let mut builder = Builder::default();
    let mut lines: Vec<_> =
        merged(selections.iter().cloned()).iter().map(|one| scan.line(one.start)).collect();
    lines.dedup();
    for line in lines {
        let indent = scan.string(line.start, scan.indent_end(line));
        let caret = indent.len();
        builder.add(Change::new(line.start..line.start, indent + ending), caret);
    }
    builder.edit()
}

/// What opens a block at the end of the line before `at`: a bracket, or a
/// `:` for whatever has no closer to go with it.
fn opener(scan: Scanner, at: usize, line_start: usize, language: Option<&str>) -> Option<u8> {
    let end = scan.back_over_blanks(at, line_start);
    if end == line_start {
        return None;
    }
    match (scan.byte(end - 1)?, language) {
        (bracket @ (b'(' | b'[' | b'{'), _) => Some(bracket),
        (b':', Some("python" | "yaml")) => Some(b':'),
        (_, Some("bash" | "ruby" | "lua" | "elixir")) => ["do", "then"]
            .iter()
            .any(|word| {
                let start = end.saturating_sub(word.len());
                start >= line_start
                    && scan.starts_with(word, start, end)
                    && !scan.char_before(start).is_some_and(is_word)
            })
            .then_some(b':'),
        _ => None,
    }
}

/// A bracket's other half, and whether that comes after it.
fn partner(bracket: u8) -> Option<(u8, bool)> {
    Some(match bracket {
        b'(' => (b')', true),
        b'[' => (b']', true),
        b'{' => (b'}', true),
        b')' => (b'(', false),
        b']' => (b'[', false),
        b'}' => (b'{', false),
        _ => return None,
    })
}

// Pairs

fn is_quote(byte: u8) -> bool {
    matches!(byte, b'"' | b'\'' | b'`')
}

/// What closes `byte`, when it opens something; a quote closes itself.
fn closer(byte: u8) -> Option<u8> {
    if is_quote(byte) {
        return Some(byte);
    }
    partner(byte).and_then(|(closer, forward)| forward.then_some(closer))
}

/// A pair opens only before a blank, the line's end, or one of these: typed
/// before a word, `(` is just that.
fn opens_before(next: Option<u8>) -> bool {
    next.is_none_or(|next| b" \t\r\n;:.,=}])>".contains(&next))
}

/// A character typed at every selection, when it means more than itself: an
/// opener or a quote goes around a selection, or opens a pair; a closer steps
/// over the same one, when the line's are balanced — which is how one put in
/// by the pair looks. None: type it as it is.
pub fn type_character(
    text: &Rope,
    selections: &[Selection],
    typed: char,
    language: Option<&str>,
) -> Option<Edit> {
    let byte = u8::try_from(typed).ok().filter(u8::is_ascii)?;
    if closer(byte).is_none() && partner(byte).is_none() {
        return None;
    }
    let scan = Scanner(text);
    let mut builder = Builder::default();
    let mut special = false;
    for selection in merged(selections.iter().cloned()) {
        let at = selection.start;
        let next = scan.byte(selection.end);
        match closer(byte) {
            Some(close) if !selection.is_empty() => {
                let inner = scan.string(at, selection.end);
                let around = format!("{typed}{inner}{}", char::from(close));
                builder.add_with(Change::new(selection, around), [(1, inner.len())]);
                special = true;
            }
            _ if next == Some(byte)
                && selection.is_empty()
                && (is_quote(byte) || closer(byte).is_none())
                && steps_over(scan, byte, at) =>
            {
                builder.caret(at + 1);
                special = true;
            }
            Some(close) if opens_before(next) && pairs_here(scan, byte, at, language) => {
                let pair = format!("{typed}{}", char::from(close));
                builder.add(Change::new(selection, pair), 1);
                special = true;
            }
            _ => builder.add(Change::new(selection, typed), 1),
        }
    }
    special.then(|| builder.edit())
}

/// A bracket always pairs. A quote not after a word or the same quote, and
/// `'` not where it is an apostrophe or a lifetime more often than a quote.
fn pairs_here(scan: Scanner, byte: u8, at: usize, language: Option<&str>) -> bool {
    if !is_quote(byte) {
        return true;
    }
    if byte == b'\'' && matches!(language, None | Some("markdown" | "rust")) {
        return false;
    }
    !scan.char_before(at).is_some_and(|before| is_word(before) || before == char::from(byte))
}

fn steps_over(scan: Scanner, typed: u8, at: usize) -> bool {
    let line = scan.line(at);
    let open = partner(typed).map(|(open, _)| open);
    let (mut opens, mut closes) = (0usize, 0usize);
    for byte in scan.0.slice(line.start..line.text_end).bytes() {
        opens += usize::from(Some(byte) == open);
        closes += usize::from(byte == typed);
    }
    if open.is_none() { closes % 2 == 0 } else { opens <= closes }
}

/// Backspace where a caret is inside an empty pair: both halves go. None when
/// none is, and Backspace is [`delete_character`].
pub fn delete_pair(text: &Rope, selections: &[Selection]) -> Option<Edit> {
    let scan = Scanner(text);
    let in_pair = |one: &Selection| {
        one.is_empty()
            && one.start > 0
            && scan
                .byte(one.start - 1)
                .and_then(closer)
                .is_some_and(|close| scan.byte(one.start) == Some(close))
    };
    selections.iter().any(in_pair).then(|| {
        delete(selections, |one| {
            if in_pair(one) {
                one.start - 1..one.start + 1
            } else {
                grapheme_before(scan, one.start)
            }
        })
    })
}

/// Backspace, or Delete: the selections go, and at a caret the character
/// beside it as a person sees one — an emoji of seven code points is one.
pub fn delete_character(text: &Rope, selections: &[Selection], direction: Direction) -> Edit {
    let scan = Scanner(text);
    delete(selections, |one| match direction {
        Direction::Up => grapheme_before(scan, one.start),
        Direction::Down => grapheme_after(scan, one.start),
    })
}

/// The word beside each caret, with the blanks between; the selections as
/// they are. At a line's start (or its end) the line break is a word.
pub fn delete_word(text: &Rope, selections: &[Selection], direction: Direction) -> Edit {
    let scan = Scanner(text);
    delete(selections, |one| match direction {
        Direction::Up => word_start(scan, one.start)..one.start,
        Direction::Down => one.start..word_end(scan, one.start),
    })
}

/// From each caret to its line's start, or its end; the line break when it is
/// there already.
pub fn delete_to_line_edge(text: &Rope, selections: &[Selection], direction: Direction) -> Edit {
    let scan = Scanner(text);
    delete(selections, |one| {
        let (at, line) = (one.start, scan.line(one.start));
        match direction {
            Direction::Up if at == line.start => grapheme_before(scan, at),
            Direction::Up => line.start..at,
            Direction::Down if at >= line.text_end => at..line.end,
            Direction::Down => at..line.text_end,
        }
    })
}

/// What characters side by side have to be to go together.
#[derive(PartialEq)]
enum Class {
    Word,
    Blank,
    Other,
}

fn class(char: char) -> Class {
    match char {
        _ if is_word(char) => Class::Word,
        _ if char.is_whitespace() => Class::Blank,
        // Said over the letter before it, or joining two: never a sign alone.
        '\u{300}'..='\u{36f}' | '\u{200d}' => Class::Word,
        _ => Class::Other,
    }
}

/// How far a run of blanks and then one of a kind goes, in bytes.
fn run(chars: impl Iterator<Item = char>) -> usize {
    let mut chars = chars.peekable();
    let mut length = 0;
    while let Some(blank) = chars.next_if(|char| class(*char) == Class::Blank) {
        length += blank.len_utf8();
    }
    let Some(kind) = chars.peek().map(|char| class(*char)) else { return length };
    length + chars.take_while(|char| class(*char) == kind).map(char::len_utf8).sum::<usize>()
}

fn word_start(scan: Scanner, at: usize) -> usize {
    let line = scan.line(at);
    if at == line.start {
        return grapheme_before(scan, at).start;
    }
    let mut chars = scan.0.chars_at(at);
    let back = std::iter::from_fn(|| chars.prev());
    // A letter with its marks is whole, whatever kind they are of.
    let start = at.saturating_sub(run(back)).max(line.start);
    start.min(grapheme_before(scan, at).start)
}

fn word_end(scan: Scanner, at: usize) -> usize {
    let line = scan.line(at);
    if at >= line.text_end {
        return line.end;
    }
    let end = (at + run(scan.0.chars_at(at))).min(line.text_end);
    end.max(grapheme_after(scan, at).end)
}

fn delete(selections: &[Selection], at_caret: impl Fn(&Selection) -> Selection) -> Edit {
    let mut end = 0;
    let mut changes: Vec<Change> = Vec::new();
    for one in merged(selections.iter().cloned()) {
        let range = if one.is_empty() { at_caret(&one) } else { one };
        // Two carets around one character take it once.
        let range = range.start.max(end)..range.end.max(end);
        end = range.end;
        changes.push(Change::new(range, ""));
    }
    let selections = carry(&merged(selections.iter().cloned()), &changes);
    Edit { changes, selections: merged(selections) }
}

/// The longest a character people see may be said to be.
const MAX_GRAPHEME: usize = 256;

fn grapheme_before(scan: Scanner, at: usize) -> Selection {
    let from = position::clamp(scan.0, at.saturating_sub(MAX_GRAPHEME));
    let near = scan.string(from, at);
    at - near.graphemes(true).next_back().map_or(0, str::len)..at
}

fn grapheme_after(scan: Scanner, at: usize) -> Selection {
    let near = scan.string(at, position::clamp(scan.0, at + MAX_GRAPHEME));
    at..at + near.graphemes(true).next().map_or(0, str::len)
}

// Comments

/// The lines of every selection commented, or uncommented when every one of
/// them that isn't blank is. The marks line up at the least indentation.
pub fn toggle_comment(text: &Rope, selections: &[Selection], style: CommentStyle) -> Option<Edit> {
    let scan = Scanner(text);
    let ordered = merged(selections.iter().cloned());
    let blocks: Vec<Vec<Line>> =
        scan.blocks(&ordered, true).iter().map(|block| scan.lines(block)).collect();
    let (open, close) = match style {
        CommentStyle::Line(open) => (open, None),
        CommentStyle::Block(open, close) => (open, Some(close)),
    };
    let is_blank_line = |line: &Line| scan.indent_end(*line) == line.text_end;
    let is_commented = |line: &Line| {
        let start = scan.indent_end(*line);
        let end = scan.trimmed_end(*line);
        scan.starts_with(open, start, line.text_end)
            && close.is_none_or(|close| {
                end - start >= open.len() + close.len()
                    && scan.starts_with(close, end - close.len(), end)
            })
    };
    let mut changes = Vec::new();
    // Closers put in: a caret at the line's end stays before them.
    let mut closers = Vec::new();
    let mut filled = blocks.iter().flatten().filter(|line| !is_blank_line(line)).peekable();
    if filled.peek().is_some() && filled.clone().all(is_commented) {
        for line in filled {
            let start = scan.indent_end(*line);
            let mut open_end = start + open.len();
            if open_end < line.text_end && scan.byte(open_end) == Some(b' ') {
                open_end += 1;
            }
            changes.push(Change::new(start..open_end, ""));
            if let Some(close) = close {
                let end = scan.trimmed_end(*line);
                let mut start = end - close.len();
                if start > open_end && scan.byte(start - 1) == Some(b' ') {
                    start -= 1;
                }
                changes.push(Change::new(start.max(open_end)..end, ""));
            }
        }
    } else {
        for mut lines in blocks {
            // Only blank ones: they are commented where they are.
            if !lines.iter().all(is_blank_line) {
                lines.retain(|line| !is_blank_line(line));
            }
            let column = lines.iter().map(|line| scan.indent_end(*line) - line.start).min();
            for line in lines {
                let start = line.start + column.unwrap_or(0);
                changes.push(Change::new(start..start, format!("{open} ")));
                if let Some(close) = close {
                    let end = scan.trimmed_end(line).max(start);
                    closers.push((end, changes.len()));
                    changes.push(Change::new(end..end, format!(" {close}")));
                }
            }
        }
    }
    if changes.is_empty() {
        return None;
    }
    let selections = ordered
        .iter()
        .zip(carry(&ordered, &changes))
        .map(|(was, now)| {
            let closer = closers.iter().find(|(at, _)| was.is_empty() && *at == was.start);
            if let Some((at, change)) = closer {
                let at = carry_place(*at, &changes[..*change], true);
                return at..at;
            }
            now
        })
        .collect();
    Some(Edit { changes, selections })
}

// Indentation

/// A level more on every line of every selection; the blank ones of several
/// stay empty.
pub fn indent(text: &Rope, selections: &[Selection], style: IndentStyle) -> Option<Edit> {
    let scan = Scanner(text);
    let ordered = merged(selections.iter().cloned());
    let mut changes = Vec::new();
    for block in scan.blocks(&ordered, true) {
        let lines = scan.lines(&block);
        let alone = lines.len() == 1;
        let starts = lines.iter().filter(|line| alone || line.text_end > line.start);
        changes.extend(starts.map(|line| Change::new(line.start..line.start, style.unit())));
    }
    (!changes.is_empty()).then(|| Edit::carrying(changes, &ordered))
}

/// A level less: a tab, or up to a level of spaces.
pub fn outdent(
    text: &Rope,
    selections: &[Selection],
    style: IndentStyle,
    tab_width: usize,
) -> Option<Edit> {
    let scan = Scanner(text);
    let ordered = merged(selections.iter().cloned());
    let mut changes = Vec::new();
    for line in scan.blocks(&ordered, true).iter().flat_map(|block| scan.lines(block)) {
        let bytes = text.bytes_at(line.start).take(line.text_end - line.start);
        let less = if scan.byte(line.start) == Some(b'\t') {
            1
        } else {
            bytes.take(style.width(tab_width)).take_while(|byte| *byte == b' ').count()
        };
        if less > 0 {
            changes.push(Change::new(line.start..line.start + less, ""));
        }
    }
    (!changes.is_empty()).then(|| Edit::carrying(changes, &ordered))
}

/// Tab: up to the next stop at a caret; a selection of several lines is
/// indented.
pub fn insert_tab(
    text: &Rope,
    selections: &[Selection],
    style: IndentStyle,
    tab_width: usize,
) -> Edit {
    let scan = Scanner(text);
    let ordered = merged(selections.iter().cloned());
    if ordered.iter().any(|one| scan.line_start(one.start) != scan.line_start(one.end))
        && let Some(edit) = indent(text, &ordered, style)
    {
        return edit;
    }
    let mut builder = Builder::default();
    for selection in ordered {
        let new = match style {
            IndentStyle::Tabs => style.unit(),
            IndentStyle::Spaces(count) => {
                let count = count.max(1);
                " ".repeat(count - scan.column(selection.start, tab_width) % count)
            }
        };
        let caret = new.len();
        builder.add(Change::new(selection, new), caret);
    }
    builder.edit()
}

// Lines

/// The lines of each selection change places with the one above or below;
/// those at the edge stay.
pub fn move_lines(text: &Rope, selections: &[Selection], direction: Direction) -> Option<Edit> {
    let scan = Scanner(text);
    let mut changes = Vec::new();
    let mut result = Vec::new();
    for block in scan.blocks(&merged(selections.iter().cloned()), true) {
        let body = scan.string(block.first.start, block.last.text_end);
        let mut shift = 0isize;
        // The line ending that comes after them now.
        let mut ending = block.last.end - block.last.text_end;
        match direction {
            Direction::Up => {
                if let Some(above) = scan.before(block.first) {
                    let new = body
                        + &scan.string(above.text_end, above.end)
                        + &scan.string(above.start, above.text_end);
                    changes.push(Change::new(above.start..block.last.text_end, new));
                    shift = above.start as isize - block.first.start as isize;
                    ending = above.end - above.text_end;
                }
            }
            Direction::Down => {
                if let Some(below) = scan.after(block.last) {
                    let new = scan.string(below.start, below.text_end)
                        + &scan.string(block.last.text_end, block.last.end)
                        + &body;
                    changes.push(Change::new(block.first.start..below.text_end, new));
                    shift = (below.text_end - block.last.text_end) as isize;
                    ending = below.end - below.text_end;
                }
            }
        }
        // What changes places keeps its length: nothing else moves. Selected
        // with its ending, a line may have another now, or none.
        let place = |at: usize| {
            let end = block.last.text_end.saturating_add_signed(shift);
            match at {
                at if at <= block.last.text_end => at.saturating_add_signed(shift),
                at if at == block.last.end => end + ending,
                _ => end,
            }
        };
        result.extend(block.selections.iter().map(|one| place(one.start)..place(one.end)));
    }
    (!changes.is_empty()).then_some(Edit { changes, selections: result })
}

/// Each selection's lines again, below (the selection goes to the copy) or
/// above (it stays on the upper one).
pub fn duplicate_lines(text: &Rope, selections: &[Selection], direction: Direction) -> Edit {
    let scan = Scanner(text);
    let mut builder = Builder::default();
    // Carets on lines that touch duplicate one each, not both together.
    for block in scan.blocks(&merged(selections.iter().cloned()), false) {
        let (start, end) = (block.first.start, block.last.text_end);
        let body = scan.string(start, end);
        let ending = if block.last.has_ending() {
            scan.string(end, block.last.end)
        } else {
            LineEnding::for_new_lines(text).to_owned()
        };
        let (at, new, shift) = match direction {
            Direction::Down => {
                let new = ending + &body;
                let length = new.len() as isize;
                (end, new, length)
            }
            Direction::Up => (start, body + &ending, 0),
        };
        let selections = block
            .selections
            .iter()
            .map(|one| (one.start as isize - at as isize + shift, one.len()));
        builder.add_with(Change::new(at..at, new), selections);
    }
    builder.edit()
}

/// Each selection's lines go, the caret to the line that takes their place,
/// at the column it had. The last line goes with the ending before it.
pub fn delete_lines(text: &Rope, selections: &[Selection]) -> Edit {
    let scan = Scanner(text);
    let mut builder = Builder::default();
    for block in scan.blocks(&merged(selections.iter().cloned()), true) {
        let caret = block.selections[0].start;
        // In characters: a byte column would land elsewhere past an `ş`.
        let column = position::chars(text, caret) - position::chars(text, scan.line_start(caret));
        let place = |line: Line| {
            let at = position::chars(text, line.start) + column;
            position::from_chars(text, at).min(line.text_end)
        };
        let (start, end) = (block.first.start, block.last.end);
        if block.last.has_ending() {
            let caret = place(scan.line(end)) - end;
            builder.add(Change::new(start..end, ""), caret);
        } else if let Some(above) = scan.before(block.first) {
            // Before the change: on the line above.
            let caret = place(above) as isize - above.text_end as isize;
            builder.add_with(Change::new(above.text_end..end, ""), [(caret, 0)]);
        } else {
            builder.add(Change::new(start..end, ""), 0);
        }
    }
    builder.edit()
}

/// The whole lines of each selection, with their endings.
pub fn select_lines(text: &Rope, selections: &[Selection]) -> Vec<Selection> {
    let blocks = Scanner(text).blocks(&merged(selections.iter().cloned()), true);
    blocks.iter().map(|block| block.first.start..block.last.end).collect()
}

/// ⌘L: the caret's line; what is whole lines already takes the next one too.
pub fn expand_to_lines(text: &Rope, selections: &[Selection]) -> Vec<Selection> {
    let scan = Scanner(text);
    merged(merged(selections.iter().cloned()).into_iter().map(|one| {
        let whole = !one.is_empty()
            && scan.line_start(one.start) == one.start
            && (one.end == scan.len() || scan.byte(one.end - 1) == Some(b'\n'));
        if whole {
            return one.start..scan.line(one.end).end;
        }
        let block = &scan.blocks(std::slice::from_ref(&one), true)[0];
        block.first.start..block.last.end
    }))
}

/// A caret's line joins the next; a selection's lines join each other. One
/// space where they meet, none beside a blank line; the caret goes there.
pub fn join_lines(text: &Rope, selections: &[Selection]) -> Option<Edit> {
    let scan = Scanner(text);
    let ordered = merged(selections.iter().cloned());
    let mut changes: Vec<Change> = Vec::new();
    // Carets that go to their join, and which change that is.
    let mut joins = Vec::new();
    for block in scan.blocks(&ordered, true) {
        let mut lines = scan.lines(&block);
        if lines.len() == 1 {
            let Some(next) = scan.after(block.last) else { continue };
            lines.push(next);
            let carets = block.selections.iter().filter(|one| one.is_empty());
            joins.extend(carets.map(|one| (one.start, changes.len())));
        }
        let mut any = false;
        for pair in lines.windows(2) {
            let end = scan.trimmed_end(pair[0]);
            any |= end > pair[0].start;
            // A line of blanks went with the line before it.
            let end = end.max(changes.last().map_or(0, |last| last.range.end));
            let next = scan.indent_end(pair[1]);
            let space = any && next < pair[1].text_end;
            changes.push(Change::new(end..next, if space { " " } else { "" }));
        }
    }
    if changes.is_empty() {
        return None;
    }
    let carried = carry(&ordered, &changes);
    let selections = ordered.iter().zip(carried).map(|(was, now)| {
        match joins.iter().find(|(caret, _)| was.is_empty() && *caret == was.start) {
            Some((_, change)) => {
                let at = carry_place(changes[*change].range.start, &changes[..*change], true);
                at..at
            }
            None => now,
        }
    });
    let selections = merged(selections);
    Some(Edit { changes, selections })
}

// Occurrences

/// More carets than anyone can follow.
pub const MAX_OCCURRENCES: usize = 10_000;

/// ⌘D: carets take the word they are in; then the next occurrence of the last
/// selection's text is added, from the start again past the end. None: there
/// is no other.
pub fn select_next_occurrence(
    text: &Rope,
    selections: &[Selection],
    whole_word: bool,
) -> Option<Occurrences> {
    let scan = Scanner(text);
    let mut ordered = merged(selections.iter().cloned());
    if ordered.iter().any(Selection::is_empty) {
        let words = ordered.iter().map(|one| {
            if one.is_empty() { scan.word(one.start) } else { None }.unwrap_or(one.clone())
        });
        let words = merged(words);
        return (words != ordered).then_some(Occurrences { selections: words, whole_word: true });
    }
    let last = ordered.last()?.clone();
    let needle = scan.string(last.start, last.end);
    let is_new = |found: &Selection| {
        (!whole_word || scan.is_whole_word(found))
            && !ordered.iter().any(|one| one.start < found.end && found.start < one.end)
    };
    let found = occurrences(text, &needle, last.end..text.len())
        .find(|found| is_new(found))
        .or_else(|| occurrences(text, &needle, 0..last.end).find(|found| is_new(found)))?;
    ordered.push(found);
    ordered.sort_by_key(|one| one.start);
    Some(Occurrences { selections: ordered, whole_word })
}

/// ⇧⌘L: every occurrence of the last selection's text, or of the word at a
/// caret.
pub fn select_all_occurrences(
    text: &Rope,
    selections: &[Selection],
    whole_word: bool,
) -> Option<Occurrences> {
    let scan = Scanner(text);
    let last = merged(selections.iter().cloned()).pop()?;
    let whole_word = whole_word || last.is_empty();
    let last = if last.is_empty() { scan.word(last.start)? } else { last };
    let needle = scan.string(last.start, last.end);
    let mut end = 0;
    let selections: Vec<_> = occurrences(text, &needle, 0..text.len())
        .filter(|found| !whole_word || scan.is_whole_word(found))
        .filter(|found| {
            let apart = found.start >= end;
            if apart {
                end = found.end;
            }
            apart
        })
        .take(MAX_OCCURRENCES)
        .collect();
    (!selections.is_empty()).then_some(Occurrences { selections, whole_word })
}

/// Every place `needle` starts at in `range`, overlapping ones too. Read a
/// piece at a time: the first is usually near.
fn occurrences<'a>(
    text: &'a Rope,
    needle: &'a str,
    range: Selection,
) -> impl Iterator<Item = Selection> + 'a {
    const PIECE: usize = 64 * 1024;
    let step = needle.chars().next().map_or(1, char::len_utf8);
    let mut from = range.start;
    let mut piece = (from, String::new());
    let mut found_to = 0;
    std::iter::from_fn(move || {
        if needle.is_empty() {
            return None;
        }
        loop {
            if let Some(at) = piece.1[found_to..].find(needle) {
                let start = found_to + at;
                found_to = start + step;
                return Some(piece.0 + start..piece.0 + start + needle.len());
            }
            if from >= range.end {
                return None;
            }
            // With room for a needle that begins in it, and no other.
            let next = text.ceil_char_boundary((from + PIECE).min(range.end));
            let end = text.floor_char_boundary((next + needle.len() - 1).min(range.end));
            piece = (from, text.slice(from..end).to_string());
            from = next;
            found_to = 0;
        }
    })
}

// Brackets

/// How far a bracket's partner is looked for, each way, in bytes.
pub const MAX_BRACKET_SCAN: usize = 200_000;

/// The bracket just before the caret, or else at it, and its partner. `skip`
/// says which places are in strings or comments, whose brackets don't count.
pub fn matching_bracket(
    text: &Rope,
    at: usize,
    skip: impl Fn(usize) -> bool,
) -> Option<(usize, usize)> {
    let places = [at.checked_sub(1), Some(at)];
    places.into_iter().flatten().filter(|place| !skip(*place)).find_map(|place| {
        let bracket = text.get_byte(place)?;
        let (partner, forward) = partner(bracket)?;
        let mut bytes = text.bytes_at(if forward { place + 1 } else { place });
        let mut depth = 1usize;
        for away in 1..=MAX_BRACKET_SCAN {
            let byte = if forward { bytes.next() } else { bytes.prev() }?;
            let here = if forward { place + away } else { place - away };
            if (byte == bracket || byte == partner) && !skip(here) {
                if byte == bracket {
                    depth += 1
                } else {
                    depth -= 1
                }
                if depth == 0 {
                    return Some((place, here));
                }
            }
        }
        None
    })
}

// Indent guides

/// How far a blank line looks for the lines around it.
const MAX_GUIDE_LINES: usize = 1000;

/// How many levels deep each of `lines` is, for the guides drawn through
/// them. A blank line takes the shallower of the ones around it, so that a
/// guide goes through a block's gaps and stops where the block does.
pub fn indent_guides(
    text: &Rope,
    lines: std::ops::Range<usize>,
    indent_width: usize,
    tab_width: usize,
) -> Vec<usize> {
    let scan = Scanner(text);
    let count = position::lines(text);
    let level = |line: usize| {
        let line = scan.numbered(line);
        let end = scan.indent_end(line);
        (end < line.text_end).then(|| scan.column(end, tab_width) / indent_width.max(1))
    };
    let lines = lines.start.min(count)..lines.end.min(count);
    let levels: Vec<Option<usize>> = lines.clone().map(level).collect();
    let above = (0..lines.start).rev().take(MAX_GUIDE_LINES).find_map(level);
    let below = (lines.end..count).take(MAX_GUIDE_LINES).find_map(level);

    let mut last = above;
    let before: Vec<_> = levels
        .iter()
        .map(|level| {
            let before = last;
            last = level.or(last);
            before
        })
        .collect();
    let mut next = below;
    let mut guides: Vec<usize> = levels
        .iter()
        .zip(before)
        .rev()
        .map(|(level, before)| {
            next = level.or(next);
            level.unwrap_or_else(|| before.unwrap_or(0).min(next.unwrap_or(0)))
        })
        .collect();
    guides.reverse();
    guides
}
