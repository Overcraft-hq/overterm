//! What a program prints, as a pane would draw it.

mod common;

use common::{fed, options, screen, terminal};
use ghostty_vt::{CellWidth, Colors, CursorShape, Options, Rgb, Size, Style, Terminal, Underline};
use std::sync::Arc;
use std::time::Duration;

fn style_at(terminal: &mut Terminal, col: usize, row: usize) -> Style {
    let frame = terminal.frame();
    let content = &frame.rows[row].content;
    *content.style(content.cells[col])
}

/// The clusters and widths of a row, the tails left out.
fn cells(terminal: &mut Terminal, row: usize) -> Vec<(String, CellWidth)> {
    let frame = terminal.frame();
    let content = &frame.rows[row].content;
    let cells = content.cells.iter().enumerate();
    let mut cells: Vec<_> = cells
        .filter(|(_, cell)| cell.width != CellWidth::Tail)
        .map(|(col, cell)| {
            let text = content.cluster(col as u16).map_or(cell.char.to_string(), str::to_owned);
            (text, cell.width)
        })
        .collect();
    while cells.last().is_some_and(|(text, _)| text == " ") {
        cells.pop();
    }
    cells
}

#[test]
fn the_cursor_moves_and_edits_as_vttest_asks() {
    // Cursor addressing, erasing, and a box drawn from its corners.
    let mut one = fed(10, 5, "\x1b[2;3HX\x1b[1;1HA\x1b[5;10HZ\x1b[3;5H\x1b[1AY\x1b[2DW");
    assert_eq!(screen(&mut one), "A\n  XWY\n\n\n         Z");
    // Insert and delete, characters and lines.
    assert_eq!(screen(&mut fed(10, 5, "abcdef\x1b[1;3H\x1b[2@")), "ab  cdef");
    assert_eq!(screen(&mut fed(10, 5, "abcdef\x1b[1;3H\x1b[2P")), "abef");
    assert_eq!(screen(&mut fed(10, 5, "abcdef\x1b[1;3H\x1b[2X")), "ab  ef");
    assert_eq!(screen(&mut fed(10, 4, "a\r\nb\r\nc\x1b[2;1H\x1b[L")), "a\n\nb\nc");
    assert_eq!(screen(&mut fed(10, 4, "a\r\nb\r\nc\x1b[1;1H\x1b[M")), "b\nc");
    // Erase before, after and all; the cursor stays.
    assert_eq!(screen(&mut fed(5, 3, "aaaaa\r\nbbbbb\r\nccccc\x1b[2;3H\x1b[J")), "aaaaa\nbb");
    assert_eq!(screen(&mut fed(5, 3, "aaaaa\r\nbbbbb\r\nccccc\x1b[2;3H\x1b[1J")), "\n   bb\nccccc");
    // A scrolling region, index and reverse index.
    let region = "1\r\n2\r\n3\r\n4\x1b[2;3r\x1b[3;1H\n";
    assert_eq!(screen(&mut fed(5, 4, region)), "1\n3\n\n4");
    assert_eq!(screen(&mut fed(5, 4, "1\r\n2\r\n3\x1b[1;1H\x1bM")), "\n1\n2\n3");
    // Tabs, and tab stops set and cleared.
    assert_eq!(screen(&mut fed(20, 2, "a\tb\x1b[1;4H\x1bH\r\tc")), "a  c    b");
    // Wrap at the margin is put off until the next character, or off.
    assert_eq!(screen(&mut fed(5, 3, "abcde\rX")), "Xbcde");
    assert_eq!(screen(&mut fed(5, 3, "abcdef")), "abcde\nf");
    assert_eq!(screen(&mut fed(5, 3, "\x1b[?7labcdefg")), "abcdg");
    // Origin mode counts from the region.
    assert_eq!(screen(&mut fed(5, 4, "\x1b[2;4r\x1b[?6h\x1b[1;1HO")), "\nO");
    // The line drawing set, saved and restored with the cursor.
    assert_eq!(screen(&mut fed(9, 2, "\x1b(0lqk\x1b(B lqk")), "\u{250c}\u{2500}\u{2510} lqk");
    assert_eq!(screen(&mut fed(9, 2, "ab\x1b7\x1b[2;5Hx\x1b8c")), "abc\n    x");
    // The alignment pattern, and a repeated character.
    assert_eq!(screen(&mut fed(3, 2, "\x1b#8")), "EEE\nEEE");
    assert_eq!(screen(&mut fed(9, 2, "a\x1b[4b")), "aaaaa");
}

#[test]
fn the_alternate_screen_is_apart() {
    let mut terminal = fed(10, 3, "main\x1b[?1049hother");
    assert_eq!(screen(&mut terminal).trim_start(), "other");
    assert!(terminal.modes().alternate_screen);
    terminal.feed(b"\x1b[?1049l");
    assert_eq!(screen(&mut terminal), "main");
    assert!(!terminal.modes().alternate_screen);
}

#[test]
fn colours_and_styles_are_resolved() {
    let colors = Colors::default();
    let plain = Style { foreground: colors.foreground, ..Style::default() };
    let mut terminal = fed(40, 2, "a\x1b[1;3;4;9;53mb\x1b[0;31;42mc\x1b[0;7md\x1b[0;2;5;8me");
    assert_eq!(style_at(&mut terminal, 0, 0), plain);
    let bold = Style {
        bold: true,
        italic: true,
        underline: Underline::Single,
        strikethrough: true,
        overline: true,
        ..plain
    };
    assert_eq!(style_at(&mut terminal, 1, 0), bold);
    let red = Style { foreground: colors.palette[1], background: Some(colors.palette[2]), ..plain };
    assert_eq!(style_at(&mut terminal, 2, 0), red);
    let inverse =
        Style { foreground: colors.background, background: Some(colors.foreground), ..plain };
    assert_eq!(style_at(&mut terminal, 3, 0), inverse);
    let faint = Style { faint: true, blink: true, invisible: true, ..plain };
    assert_eq!(style_at(&mut terminal, 4, 0), faint);

    let mut terminal = fed(
        40,
        3,
        "\x1b[38;5;208ma\x1b[0;38;2;1;2;3mb\x1b[0;48:2::4:5:6mc\x1b[0;4:3;58;2;7;8;9md\x1b[0m\
         \r\n\x1b[44m\x1b[K\r\n\x1b[48;2;9;8;7m\x1b[2X",
    );
    assert_eq!(style_at(&mut terminal, 0, 0).foreground, colors.palette[208]);
    assert_eq!(style_at(&mut terminal, 1, 0).foreground, Rgb::new(1, 2, 3));
    assert_eq!(style_at(&mut terminal, 2, 0).background, Some(Rgb::new(4, 5, 6)));
    assert_eq!(style_at(&mut terminal, 3, 0).underline, Underline::Curly);
    assert_eq!(style_at(&mut terminal, 3, 0).underline_color, Some(Rgb::new(7, 8, 9)));
    // Cells erased with a colour have no text and only a background.
    assert_eq!(style_at(&mut terminal, 39, 1).background, Some(colors.palette[4]));
    assert_eq!(style_at(&mut terminal, 1, 2).background, Some(Rgb::new(9, 8, 7)));
    assert_eq!(style_at(&mut terminal, 2, 2).background, None);
}

#[test]
fn a_programs_colours_go_over_the_persons() {
    let mut terminal = fed(10, 2, "\x1b[31mred\x1b[0m plain");
    let before = terminal.frame();
    terminal.feed(b"\x1b]4;1;#010203\x07\x1b]10;#111111\x07\x1b]11;#222222\x07\x1b]12;#333333\x07");
    let frame = terminal.frame();
    assert_eq!(frame.changed_rows(&before).count(), 2, "every row, in new colours");
    assert_eq!(frame.colors.foreground, Rgb::new(17, 17, 17));
    assert_eq!(frame.colors.background, Rgb::new(34, 34, 34));
    assert_eq!(frame.colors.cursor, Some(Rgb::new(51, 51, 51)));
    assert_eq!(frame.cursor.color, Some(Rgb::new(51, 51, 51)));
    assert_eq!(style_at(&mut terminal, 0, 0).foreground, Rgb::new(1, 2, 3));
    assert_eq!(style_at(&mut terminal, 5, 0).foreground, Rgb::new(17, 17, 17));

    // A new theme changes what the program left alone, and shows when it
    // gives its own back.
    let mut theme = Colors { foreground: Rgb::new(5, 5, 5), ..Colors::default() };
    theme.palette[1] = Rgb::new(200, 0, 0);
    theme.palette[2] = Rgb::new(0, 200, 0);
    terminal.set_colors(&theme).expect("set");
    let frame = terminal.frame();
    assert_eq!(frame.colors.foreground, Rgb::new(17, 17, 17));
    assert_eq!(frame.colors.palette[2], Rgb::new(0, 200, 0));
    assert_eq!(frame.colors.palette[1], Rgb::new(1, 2, 3));
    terminal.feed(b"\x1b]104\x07\x1b]110\x07\x1b]111\x07\x1b]112\x07");
    assert_eq!(*terminal.frame().colors, theme);
    assert_eq!(style_at(&mut terminal, 0, 0).foreground, Rgb::new(200, 0, 0));
}

#[test]
fn text_of_every_script_keeps_its_clusters_and_widths() {
    use CellWidth::{One, Two};
    let cell = |text: &str, width| (text.to_owned(), width);
    // Turkish, composed and combining.
    let mut turkish = fed(20, 2, "\u{131}\u{130}\u{15f}g\u{306}");
    let expected =
        [cell("\u{131}", One), cell("\u{130}", One), cell("\u{15f}", One), cell("g\u{306}", One)];
    assert_eq!(cells(&mut turkish, 0), expected);
    // Arabic: letters in the order they are said, marks on theirs.
    let mut arabic = fed(20, 2, "\u{633}\u{64e}\u{644}\u{627}\u{645}");
    let expected = [
        cell("\u{633}\u{64e}", One),
        cell("\u{644}", One),
        cell("\u{627}", One),
        cell("\u{645}", One),
    ];
    assert_eq!(cells(&mut arabic, 0), expected);
    // Japanese is wide, halfwidth katakana is not.
    let mut japanese = fed(20, 2, "\u{65e5}\u{672c}\u{ff76}\u{304c}");
    let expected = [
        cell("\u{65e5}", Two),
        cell("\u{672c}", Two),
        cell("\u{ff76}", One),
        cell("\u{304c}", Two),
    ];
    assert_eq!(cells(&mut japanese, 0), expected);
    assert_eq!(screen(&mut japanese), "\u{65e5}\u{672c}\u{ff76}\u{304c}");
    // Emoji: a family of joined ones, a flag, a skin tone, a heart made emoji.
    let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}";
    let (flag, wave, heart) = ("\u{1f1f9}\u{1f1f7}", "\u{1f44b}\u{1f3fd}", "\u{2764}\u{fe0f}");
    let mut emoji = fed(20, 2, &format!("{family}{flag}{wave}{heart}x"));
    let expected =
        [cell(family, Two), cell(flag, Two), cell(wave, Two), cell(heart, Two), cell("x", One)];
    assert_eq!(cells(&mut emoji, 0), expected);
    assert_eq!(emoji.frame().cursor.at, Some((9, 0)));
}

#[test]
fn a_wide_character_does_not_fit_in_the_last_column() {
    let mut terminal = fed(3, 3, "ab\u{65e5}c");
    let frame = terminal.frame();
    let widths: Vec<_> = frame.rows[0].content.cells.iter().map(|cell| cell.width).collect();
    assert_eq!(widths, [CellWidth::One, CellWidth::One, CellWidth::Gap]);
    assert!(frame.rows[0].content.wrapped);
    assert_eq!(frame.text(), "ab\n\u{65e5}c\n");
    // On its second half the cursor covers both.
    terminal.feed(b"\x1b[2;2H");
    let cursor = terminal.frame().cursor;
    assert_eq!((cursor.at, cursor.wide), (Some((0, 1)), true));
}

#[test]
fn a_very_long_cluster_is_whole() {
    let zalgo = format!("a{}", "\u{301}".repeat(60));
    let mut terminal = fed(5, 2, &zalgo);
    assert_eq!(terminal.frame().rows[0].content.cluster(0), Some(zalgo.as_str()));
}

#[test]
fn the_cursor_has_its_shape() {
    let options = Options { cursor: CursorShape::Bar, cursor_blinks: false, ..options(10, 3) };
    let mut terminal = Terminal::new(&options).expect("made");
    let cursor = terminal.frame().cursor;
    assert_eq!((cursor.shape, cursor.blinking, cursor.at), (CursorShape::Bar, false, Some((0, 0))));
    terminal.feed(b"\x1b[3 qab");
    let cursor = terminal.frame().cursor;
    assert_eq!((cursor.shape, cursor.blinking), (CursorShape::Underline, true));
    assert_eq!(cursor.at, Some((2, 0)));
    terminal.feed(b"\x1b[2 q\x1b[?25l");
    let cursor = terminal.frame().cursor;
    assert_eq!((cursor.shape, cursor.blinking, cursor.at), (CursorShape::Block, false, None));
    terminal.feed(b"\x1b[0 q\x1b[?25h");
    let cursor = terminal.frame().cursor;
    assert_eq!((cursor.shape, cursor.at), (CursorShape::Bar, Some((2, 0))));
}

#[test]
fn a_frame_shares_what_did_not_change() {
    let mut terminal = fed(20, 5, "one\r\ntwo\r\nthree\r\nfour\r\nfive");
    let first = terminal.frame();
    assert!(Arc::ptr_eq(&first, &terminal.frame()), "nothing happened");
    // Bytes that change nothing seen.
    terminal.feed(b"\x1b]2;title\x07");
    assert!(Arc::ptr_eq(&first, &terminal.frame()));

    terminal.feed(b"\x1b[2;1HTWO");
    let second = terminal.frame();
    assert_eq!(second.changed_rows(&first).collect::<Vec<_>>(), [1]);
    // The same again: the row is written, and is no different.
    terminal.feed(b"\x1b[2;1HTWO");
    assert_eq!(terminal.frame().changed_rows(&second).count(), 0);

    // Lines that only move keep what was prepared for them.
    let kept: Vec<u64> = second.rows.iter().map(|row| row.content.version).collect();
    terminal.feed(b"\x1b[5;1H\r\nsix");
    let third = terminal.frame();
    let moved: Vec<u64> = third.rows.iter().map(|row| row.content.version).collect();
    assert_eq!(moved[..4], kept[1..]);
    assert_eq!(third.text(), "TWO\nthree\nfour\nfive\nsix");
    // And back in view, are the same again or read anew, but right.
    terminal.scroll(ghostty_vt::Scroll::Lines(-1));
    let fourth = terminal.frame();
    assert_eq!(fourth.text(), "one\nTWO\nthree\nfour\nfive");
    assert_eq!(fourth.rows[2].content.version, moved[1]);
}

#[test]
fn a_program_can_hold_the_screen_for_a_second() {
    let mut terminal = fed(10, 3, "before");
    terminal.feed(b"\x1b[?2026h\x1b[2J\x1b[1;1Hhalf");
    let held = terminal.frame();
    assert_eq!(held.text().trim_end(), "before");
    assert!(held.again_at.is_some(), "the end of the hold has a time");
    terminal.feed(b" whole\x1b[?2026l");
    let frame = terminal.frame();
    assert_eq!((frame.text().trim_end(), frame.again_at), ("half whole", None));

    // One that never lets go is let go of.
    terminal.feed(b"\x1b[?2026h\x1b[2J\x1b[1;1Hstuck");
    assert_eq!(screen(&mut terminal), "half whole");
    std::thread::sleep(Duration::from_millis(1050));
    assert_eq!(screen(&mut terminal), "stuck");
    terminal.feed(b" on");
    assert!(!terminal.modes().synchronized_output);
    assert_eq!(screen(&mut terminal), "stuck on");

    // The person scrolling sees what they scroll to.
    terminal.feed(b"\x1b[?2026h\r\n1\r\n2\r\n3\r\n4");
    terminal.scroll(ghostty_vt::Scroll::Top);
    assert_eq!(screen(&mut terminal), "stuck on\n1\n2");
}

#[test]
fn a_new_width_wraps_the_lines_again() {
    let text = "0123456789abcdef\r\n\u{65e5}\u{672c}\u{8a9e}\r\nend";
    let mut terminal = fed(20, 6, text);
    let size = |cols, rows| Size { cols, rows, cell_width: 10, cell_height: 20 };
    terminal.resize(size(8, 6)).expect("resized");
    assert_eq!(screen(&mut terminal), "01234567\n89abcdef\n\u{65e5}\u{672c}\u{8a9e}\nend");
    terminal.resize(size(5, 6)).expect("resized");
    assert_eq!(
        screen(&mut terminal),
        "01234\n56789\nabcde\nf\n\u{65e5}\u{672c}\n\u{8a9e}\nend".split_once('\n').expect("rows").1
    );
    terminal.resize(size(20, 6)).expect("resized");
    assert_eq!(screen(&mut terminal), text.replace('\r', ""));
    assert_eq!(terminal.frame().cursor.at, Some((3, 2)));
    // No size is refused, or as large as it says.
    terminal.resize(Size { cols: 0, rows: 0, cell_width: 0, cell_height: 0 }).expect("resized");
    assert_eq!((terminal.frame().cols, terminal.frame().rows.len()), (1, 1));
}

#[test]
fn a_reset_forgets_everything() {
    let mut terminal = fed(10, 2, "\x1b[31ma\r\nb\r\nc\x1b[?1000h\x1b[?25l");
    terminal.reset();
    assert_eq!(screen(&mut terminal), "");
    let frame = terminal.frame();
    assert_eq!((frame.scroll.total, frame.cursor.at), (2, Some((0, 0))));
    assert_eq!(terminal.modes(), terminal_modes());
}

fn terminal_modes() -> ghostty_vt::Modes {
    terminal(10, 2).modes()
}

#[test]
fn the_persons_cursor_can_change_until_a_program_sets_one() {
    let mut terminal = fed(20, 4, "text");
    terminal.set_cursor(CursorShape::Bar, false).expect("set");
    let cursor = terminal.frame().cursor;
    assert_eq!((cursor.shape, cursor.blinking), (CursorShape::Bar, false));
    terminal.feed(b"\x1b[3 q");
    terminal.set_cursor(CursorShape::Block, false).expect("set");
    let cursor = terminal.frame().cursor;
    assert_eq!((cursor.shape, cursor.blinking), (CursorShape::Underline, true));
}

#[test]
fn a_dump_says_what_every_cell_is() {
    let mut terminal = fed(
        12,
        3,
        "gone\r\n\x1b[31;1mno\x1b[m 日本 e\u{301}\r\n\x1b[44m  \x1b[m\r\nit goes on and on",
    );
    let red = "#cc6666";
    let expected = [
        "12x3, 2 above",
        "cursor 5,2 block blinking",
        "  0 \"gone\"",
        "  1 \"no 日本 e\"",
        "      wide 3 5",
        "      8 \"\\u{65}\\u{301}\"",
        &format!("      0-1 {red} bold"),
        "  2 \"  \"",
        "      0-1 #ffffff on #81a2be",
        "  3 \"it goes on a\"+",
        "  4 \"nd on\"",
    ];
    assert_eq!(terminal.dump().lines().collect::<Vec<_>>(), expected);
    assert!(terminal.scroll_position().is_at_bottom());
}
