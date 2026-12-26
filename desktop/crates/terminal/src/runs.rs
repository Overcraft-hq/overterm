//! What a row of cells is made of: stretches of one background, of text the
//! font shapes together, and of lines under, through and over it.

use crate::sprites::is_sprite;
use ghostty_vt::{Cell, CellWidth, Rgb, RowContent, Style, Underline};
use std::ops::Range;
use unicode_properties::{EmojiStatus, UnicodeEmoji};

/// Text shaped in one go, and which column each part of it belongs in.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    /// The byte each cell's text begins at, and its place.
    pub cells: Vec<(usize, Place)>,
    pub bold: bool,
    pub italic: bool,
    /// Icons, which have a font of their own to stand in: neither bold nor
    /// italic.
    pub icons: bool,
    /// Emoji, in a font of colours: neither bold nor italic.
    pub emoji: bool,
}

/// Where a character stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub col: u16,
    /// The cells it has.
    pub width: u16,
    /// Those it may be drawn over, in a font that stands in for its own.
    pub room: u16,
}

impl Span {
    /// The place of the text's character at a byte.
    pub fn place(&self, byte: usize) -> Place {
        let after = self.cells.partition_point(|(start, _)| *start <= byte);
        let first = Place { col: 0, width: 1, room: 1 };
        self.cells.get(after.saturating_sub(1)).map_or(first, |&(_, place)| place)
    }
}

/// The first column past each cell's.
fn width(cell: Cell) -> u16 {
    if cell.width == CellWidth::Two { 2 } else { 1 }
}

/// Whether a character is an icon of the Nerd Fonts': one of the private use
/// areas, or one of the few others that the symbols font has as text.
pub fn is_icon(char: char) -> bool {
    matches!(char,
        '\u{e000}'..='\u{f8ff}'
        | '\u{f0000}'..='\u{ffffd}'
        | '\u{100000}'..='\u{10fffd}'
        | '\u{23fb}'..='\u{23fe}'
        | '\u{2630}'
        | '\u{2665}'
        | '\u{276c}'..='\u{2771}'
        | '\u{2b58}')
}

/// Whether a cell's text is an emoji: by what follows its first character, or
/// else by what Unicode says that one is on its own.
pub fn is_emoji(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else { return false };
    let presented = matches!(
        first.emoji_status(),
        EmojiStatus::EmojiPresentation
            | EmojiStatus::EmojiPresentationAndModifierBase
            | EmojiStatus::EmojiPresentationAndEmojiComponent
            | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
    );
    match chars.next() {
        Some('\u{fe0e}') => false,
        // A digit has to be a key as well.
        Some('\u{fe0f}') => {
            first.is_emoji_char() && (!first.is_ascii() || chars.next() == Some('\u{20e3}'))
        }
        _ => presented,
    }
}

/// The cells an icon may take, as Ghostty has it: the next one too when that
/// is blank, unless there is an icon before it, for a row of them to be even.
fn room(row: &RowContent, col: usize) -> u16 {
    let cell = |col: usize| row.cells.get(col).filter(|cell| !cell.clustered).map(|cell| cell.char);
    let follows = col.checked_sub(1).and_then(cell).is_some_and(|c| is_icon(c) && !is_sprite(c));
    if !follows && cell(col + 1) == Some(' ') { 2 } else { 1 }
}

/// The same for a character no font of the person's has, unless it has two
/// cells itself: \u{23bf}, before an agent's results, is wider than one. Only
/// after plain text or a blank: a word's letters are all of one size.
fn room_of_text(row: &RowContent, col: usize, width: u16) -> u16 {
    let cell = |col: usize| row.cells.get(col).filter(|cell| !cell.clustered).map(|cell| cell.char);
    let alone = match col.checked_sub(1) {
        Some(before) => cell(before).is_some_and(|c| c.is_ascii() || is_sprite(c)),
        None => true,
    };
    if width == 1 && alone && cell(col + 1) == Some(' ') { 2 } else { width }
}

/// The row's text by the font it takes. A colour doesn't part it, so that a
/// ligature may have two; more than one blank does.
///
/// In `ours`, the app's own font, a character that is an emoji unless said
/// otherwise is one, though the font has it: as in Ghostty, where the person's
/// font alone is asked before the emoji's. `emoji` says which cells' text is to
/// be looked for in a font of colours by itself.
pub fn spans(row: &RowContent, ours: bool, emoji: impl Fn(&str) -> bool) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    // Whether the last span may go on, and whether it ends in a blank.
    let (mut open, mut blank) = (false, false);
    for (col, &cell) in row.cells.iter().enumerate() {
        let col = col as u16;
        if matches!(cell.width, CellWidth::Tail | CellWidth::Gap) {
            continue;
        }
        let style = row.style(cell);
        let empty = !cell.clustered && cell.char == ' ';
        if style.invisible
            || (!cell.clustered && is_sprite(cell.char))
            || (empty && (blank || !open))
        {
            open = false;
            blank = false;
            continue;
        }
        let icons = !cell.clustered && is_icon(cell.char);
        let colored = !icons
            && !(cell.char.is_ascii() && !cell.clustered)
            && match row.cluster(col).filter(|_| cell.clustered) {
                Some(cluster) => emoji(cluster),
                None => emoji(cell.char.encode_utf8(&mut [0; 4])),
            };
        let plain = !icons && !colored;
        let kind = (style.bold && plain, style.italic && plain, icons, colored);
        let (bold, italic, ..) = kind;
        let same = |span: &&mut Span| (span.bold, span.italic, span.icons, span.emoji) == kind;
        let span = match spans.last_mut().filter(|_| open).filter(same) {
            Some(span) => span,
            // A blank in another font begins nothing.
            None if empty => {
                open = false;
                continue;
            }
            None => {
                spans.push(Span { bold, italic, icons, emoji: colored, ..Span::default() });
                spans.last_mut().expect("just pushed")
            }
        };
        let (at, width) = (usize::from(col), width(cell));
        let room = if icons { room(row, at) } else { room_of_text(row, at, width) };
        span.cells.push((span.text.len(), Place { col, width, room }));
        match row.cluster(col).filter(|_| cell.clustered) {
            Some(cluster) => span.text.push_str(cluster),
            None => {
                span.text.push(cell.char);
                // The only one it has.
                if ours && cell.char == '⚡' {
                    span.text.push('\u{fe0f}');
                }
            }
        }
        (open, blank) = (true, empty);
    }
    for span in &mut spans {
        if span.text.ends_with(' ') && span.cells.last().is_some_and(|c| c.0 + 1 == span.text.len())
        {
            span.text.pop();
            span.cells.pop();
        }
    }
    spans
}

/// The stretches with a background of their own.
pub fn backgrounds(row: &RowContent) -> Vec<(Range<u16>, Rgb)> {
    let mut found: Vec<(Range<u16>, Rgb)> = Vec::new();
    for (col, &cell) in row.cells.iter().enumerate() {
        let col = col as u16;
        let Some(color) = row.style(cell).background else { continue };
        match found.last_mut() {
            Some((cols, last)) if cols.end == col && *last == color => cols.end += 1,
            _ => found.push((col..col + 1, color)),
        }
    }
    found
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Under(Underline),
    Through,
    Over,
}

/// The lines drawn along the text, stretches of one kind and colour whole.
pub fn lines(row: &RowContent, background: Rgb) -> Vec<(Range<u16>, Line, Rgb)> {
    let mut found: Vec<(Range<u16>, Line, Rgb)> = Vec::new();
    for (col, &cell) in row.cells.iter().enumerate() {
        let col = col as u16;
        let style = row.style(cell);
        let text = ink(style, background);
        let mut add = |line, color| {
            let last = found.iter_mut().rev().take(3);
            match { last }
                .find(|(cols, kind, last)| cols.end == col && *kind == line && *last == color)
            {
                Some((cols, ..)) => cols.end += 1,
                None => found.push((col..col + 1, line, color)),
            }
        };
        if style.underline != Underline::None {
            add(Line::Under(style.underline), style.underline_color.unwrap_or(text));
        }
        if style.strikethrough && !style.invisible {
            add(Line::Through, text);
        }
        if style.overline && !style.invisible {
            add(Line::Over, text);
        }
    }
    found
}

/// The colour of a cell's text: a faint one's is half way to what is behind.
pub fn ink(style: &Style, background: Rgb) -> Rgb {
    if style.faint {
        mix(style.foreground, style.background.unwrap_or(background))
    } else {
        style.foreground
    }
}

fn mix(one: Rgb, other: Rgb) -> Rgb {
    let half = |a: u8, b: u8| u8::midpoint(a, b);
    Rgb::new(half(one.r, other.r), half(one.g, other.g), half(one.b, other.b))
}

/// A character of a fallback font in cells that are not made for it: how much
/// smaller it has to be, and how far from their left it begins.
pub fn fit(advance: f32, room: f32) -> (f32, f32) {
    if advance <= 0.0 || !advance.is_finite() {
        return (1.0, 0.0);
    }
    let scale = (room / advance).min(1.0);
    (scale, (room - advance * scale) / 2.0)
}

/// The same for one whose own cell is the first of the `cols` it may be in: it
/// stands in the middle of that, or begins at its left when it needs the next.
pub fn fit_narrow(advance: f32, cell: f32, cols: u16) -> (f32, f32) {
    let (scale, _) = fit(advance, cell * f32::from(cols));
    (scale, ((cell - advance * scale) / 2.0).max(0.0))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ghostty_vt::{Frame, Options, Size, Terminal};
    use std::sync::Arc;

    pub fn frame(cols: u16, rows: u16, bytes: &str) -> Arc<Frame> {
        let size = Size { cols, rows, cell_width: 8, cell_height: 16 };
        let mut terminal = Terminal::new(&Options { size, ..Options::default() }).unwrap();
        terminal.feed(bytes.as_bytes());
        terminal.frame()
    }

    fn texts(bytes: &str) -> Vec<String> {
        let frame = frame(40, 1, bytes);
        spans(&frame.rows[0].content, false, |_| false).into_iter().map(|span| span.text).collect()
    }

    #[test]
    fn text_is_parted_by_font_and_by_blanks_but_not_by_colour() {
        assert_eq!(texts("one two   three"), ["one two", "three"]);
        assert_eq!(texts("a \x1b[1mbold\x1b[0m b"), ["a", "bold", "b"]);
        assert_eq!(texts("=\x1b[31m=>\x1b[0m x"), ["==> x"]);
        assert_eq!(texts("│ in a box │"), ["in a box"]);
        assert_eq!(texts("\x1b[8mhidden\x1b[0m seen"), ["seen"]);
        assert!(texts("").is_empty());
    }

    /// Each character's byte, column and room.
    fn rooms(span: &Span) -> Vec<(usize, u16, u16)> {
        span.cells.iter().map(|&(byte, place)| (byte, place.col, place.room)).collect()
    }

    #[test]
    fn a_character_may_lie_over_a_blank_but_not_over_text() {
        let room = |bytes: &str, col| {
            let frame = frame(20, 1, bytes);
            let spans = spans(&frame.rows[0].content, false, |_| false);
            let mut cells = spans.iter().flat_map(|span| &span.cells);
            cells.find(|(_, place)| place.col == col).unwrap().1.room
        };
        assert_eq!(room("  ⎿  Read", 2), 2);
        assert_eq!(room("⎿", 0), 2);
        assert_eq!(room("⎿Read", 0), 1);
        assert_eq!(room("│⎿ ", 1), 2);
        // The end of a word is as large as the rest of it.
        assert_eq!([room("שלום ", 2), room("שלום ", 3)], [1, 1]);
        assert_eq!(room("日 ", 0), 2);
    }

    #[test]
    fn icons_are_parted_from_text_and_may_take_a_blank_beside_them() {
        let frame = frame(40, 1, "a\u{f015} b \x1b[1m\u{f0a1e}\u{e0a0} \u{f07b}x");
        let spans = spans(&frame.rows[0].content, false, |_| false);
        let icons: Vec<_> = spans.iter().filter(|span| span.icons).collect();
        assert_eq!(icons.len(), 3);
        assert_eq!(rooms(icons[0]), [(0, 1, 2)]);
        // The second would lie over nothing, but the first is beside it.
        assert_eq!(rooms(icons[1]), [(0, 5, 1), (4, 6, 1)]);
        assert_eq!(rooms(icons[2]), [(0, 8, 1)]);
        assert!(icons.iter().all(|span| !span.bold));
        assert_eq!(spans.last().unwrap().text, "x");
        assert!(spans.last().unwrap().bold);
        assert!(!is_icon('⚡') && !is_icon('→'));
    }

    #[test]
    fn an_emoji_is_one_by_default_or_by_what_follows_it() {
        for text in ["😀", "⌚", "⚡", "✅", "❤\u{fe0f}", "✔\u{fe0f}", "©\u{fe0f}"] {
            assert!(is_emoji(text), "{text}");
        }
        for text in ["❤", "✔", "©", "⌚\u{fe0e}", "😀\u{fe0e}", "a", "1", "#", "é", "日", ""]
        {
            assert!(!is_emoji(text), "{text}");
        }
        // Keys, and what only asks to be one.
        assert!(is_emoji("1\u{fe0f}\u{20e3}") && is_emoji("#\u{fe0f}\u{20e3}"));
        for text in ["1\u{fe0f}", "1\u{20e3}", "a\u{fe0f}", "日\u{fe0f}"] {
            assert!(!is_emoji(text), "{text}");
        }
        // Joined ones, a tone and flags.
        for text in [
            "👨\u{200d}👩\u{200d}👧",
            "❤\u{fe0f}\u{200d}🔥",
            "🏳\u{fe0f}\u{200d}🌈",
            "👍\u{1f3fd}",
            "🇹🇷",
            "🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
        ] {
            assert!(is_emoji(text), "{text}");
        }
    }

    #[test]
    fn emoji_are_parted_from_text_and_are_neither_bold_nor_italic() {
        let frame = frame(20, 1, "\x1b[1;3ma😀👍b ❤ c");
        let spans = spans(&frame.rows[0].content, false, is_emoji);
        let parts: Vec<_> = spans.iter().map(|s| (&*s.text, s.emoji, s.bold, s.italic)).collect();
        let text = |text| (text, false, true, true);
        assert_eq!(parts, [text("a"), ("😀👍", true, false, false), text("b ❤ c")]);
        assert_eq!(rooms(&spans[1]), [(0, 1, 2), (4, 3, 2)]);
    }

    #[test]
    fn an_emoji_the_apps_own_font_has_as_text_is_still_one() {
        let frame = frame(10, 1, "⚡a");
        let text = |ours| spans(&frame.rows[0].content, ours, |_| false).remove(0);
        assert_eq!([text(false).text, text(true).text], ["⚡a", "⚡\u{fe0f}a"]);
        assert_eq!(text(true).place("⚡\u{fe0f}".len()).col, 2);
    }

    #[test]
    fn each_byte_is_in_its_cell() {
        let frame = frame(40, 1, "aş日e\u{301}x👩‍💻y");
        let spans = spans(&frame.rows[0].content, false, |_| false);
        assert_eq!(spans.len(), 1);
        let at = |text: &str| {
            let place = spans[0].place(spans[0].text.find(text).unwrap());
            (place.col, place.width)
        };
        assert_eq!([at("a"), at("ş"), at("日")], [(0, 1), (1, 1), (2, 2)]);
        // Combined with the e, and drawn in its cell.
        assert_eq!([at("e"), at("\u{301}"), at("x")], [(4, 1), (4, 1), (5, 1)]);
        assert_eq!(at("👩").0, 6);
        assert_eq!(
            at("y").0,
            frame.rows[0].content.cells.iter().position(|c| c.char == 'y').unwrap() as u16
        );
    }

    #[test]
    fn neighbours_of_one_background_are_one_stretch() {
        let frame = frame(10, 1, "a\x1b[48;2;1;2;3mbc\x1b[7md\x1b[0me");
        let default = frame.colors.foreground;
        assert_eq!(
            backgrounds(&frame.rows[0].content),
            [(1..3, Rgb::new(1, 2, 3)), (3..4, default)]
        );
    }

    #[test]
    fn lines_keep_their_kind_and_colour() {
        let frame = frame(12, 1, "\x1b[4mab\x1b[9mc\x1b[0md\x1b[4:3;58;2;9;8;7mef\x1b[0m");
        let lines = lines(&frame.rows[0].content, frame.colors.background);
        let text = frame.colors.foreground;
        assert_eq!(
            lines,
            [
                (0..3, Line::Under(Underline::Single), text),
                (2..3, Line::Through, text),
                (4..6, Line::Under(Underline::Curly), Rgb::new(9, 8, 7)),
            ]
        );
    }

    #[test]
    fn faint_text_is_half_way_to_what_is_behind_it() {
        let style = Style { foreground: Rgb::new(200, 100, 0), faint: true, ..Style::default() };
        assert_eq!(ink(&style, Rgb::new(0, 0, 0)), Rgb::new(100, 50, 0));
        let on = Style { background: Some(Rgb::new(0, 100, 200)), ..style };
        assert_eq!(ink(&on, Rgb::new(0, 0, 0)), Rgb::new(100, 100, 100));
    }

    #[test]
    fn a_fallback_fits_its_cells_and_stands_in_their_middle() {
        assert_eq!(fit(10.0, 16.0), (1.0, 3.0));
        assert_eq!(fit(20.0, 16.0), (0.8, 0.0));
        assert_eq!(fit(0.0, 16.0), (1.0, 0.0));
        assert_eq!(fit_narrow(16.0, 8.0, 1), (0.5, 0.0));
        assert_eq!(fit_narrow(12.0, 8.0, 2), (1.0, 0.0));
        assert_eq!(fit_narrow(6.0, 8.0, 2), (1.0, 1.0));
    }
}
