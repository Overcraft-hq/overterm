//! The lines above the screen: scrolling, places that stay, selecting, reading
//! and finding.

mod common;

use common::{at, fed, options, screen, terminal};
use ghostty_vt::{
    Adjust, Matches, Options, Scroll, ScrollPosition, Selection, SharedTerminal, Size, Terminal,
    TextFormat,
};

fn numbered(count: usize) -> String {
    (0..count).map(|line| format!("line {line}\r\n")).collect()
}

fn text(terminal: &Terminal, range: Option<Selection>) -> String {
    terminal.text(&range.expect("something"), TextFormat::Plain)
}

fn size(cols: u16, rows: u16) -> Size {
    Size { cols, rows, cell_width: 10, cell_height: 20 }
}

#[test]
fn the_viewport_scrolls_over_the_lines() {
    let mut terminal = fed(20, 4, &numbered(100));
    let position = terminal.frame().scroll;
    assert_eq!(position, ScrollPosition { total: 101, first: 97, shown: 4 });
    assert!(position.is_at_bottom());
    terminal.scroll(Scroll::Lines(-10));
    assert_eq!(screen(&mut terminal), "line 87\nline 88\nline 89\nline 90");
    assert_eq!(terminal.frame().cursor.at, None, "out of view");
    // It stays there while output comes.
    terminal.feed(numbered(5).as_bytes());
    assert_eq!(screen(&mut terminal), "line 87\nline 88\nline 89\nline 90");
    assert_eq!(terminal.scroll_position().first, 87);
    terminal.scroll(Scroll::Top);
    assert_eq!(screen(&mut terminal), "line 0\nline 1\nline 2\nline 3");
    terminal.scroll(Scroll::To(50));
    assert!(screen(&mut terminal).starts_with("line 50\n"));
    terminal.scroll(Scroll::Lines(isize::MIN + 1));
    assert_eq!(terminal.scroll_position().first, 0);
    terminal.scroll(Scroll::To(u64::MAX));
    assert!(terminal.scroll_position().is_at_bottom());
    terminal.scroll(Scroll::Bottom);
    assert_eq!(screen(&mut terminal), "line 2\nline 3\nline 4");
}

#[test]
fn a_row_is_read_by_its_characters() {
    let mut terminal = fed(6, 3, "a日\x1b[41m  \x1b[0m\r\nlonger row\r\n e\u{301} ");
    let read = |terminal: &Terminal, row| {
        let row = terminal.written(row);
        let letters = row.letters.iter().map(|it| (it.col, it.char, it.wide));
        (letters.collect::<Vec<_>>(), row.wraps)
    };
    // The first is above the screen; what is blank at its end is left out.
    assert_eq!(terminal.scroll_position().total, 4);
    assert_eq!(read(&terminal, 0), (vec![(0, 'a', false), (1, '日', true)], false));
    let (letters, wraps) = read(&terminal, 1);
    assert_eq!((letters.len(), letters[5], wraps), (6, (5, 'r', false), true));
    assert_eq!(read(&terminal, 2).0[0], (0, ' ', false), "the blank a line was broken at");
    assert_eq!(read(&terminal, 3), (vec![(0, ' ', false), (1, 'e', false)], false));
    assert_eq!(read(&terminal, 99), (vec![], false));
    terminal.feed(b"\x1b[2J");
    assert_eq!(read(&terminal, 3), (vec![], false));
}

#[test]
fn prompts_are_jumped_between() {
    let command = |name: &str| {
        format!(
            "\x1b]133;A\x07$ \x1b]133;B\x07{name}\r\n\x1b]133;C\x07{}\x1b]133;D;0\x07",
            numbered(10)
        )
    };
    let mut terminal = fed(20, 4, &(command("one") + &command("two") + &command("three")));
    terminal.scroll(Scroll::Prompts(-1));
    assert!(screen(&mut terminal).starts_with("$ three"));
    terminal.scroll(Scroll::Prompts(-2));
    assert!(screen(&mut terminal).starts_with("$ one"));
    terminal.scroll(Scroll::Prompts(1));
    assert!(screen(&mut terminal).starts_with("$ two"));
    // A command's output, from a place in it.
    let output = terminal.command_output_at(at(0, 14));
    assert_eq!(text(&terminal, output), numbered(10).replace('\r', "").trim_end());
}

#[test]
fn scrollback_keeps_to_its_limits() {
    let lines = Options { scrollback_lines: 1000, ..options(80, 24) };
    let mut terminal = Terminal::new(&lines).expect("made");
    for _ in 0..20 {
        terminal.feed(numbered(1000).as_bytes());
    }
    let total = terminal.scroll_position().total;
    assert!((1024..3500).contains(&total), "{total} lines of 1000");
    let last = terminal.scroll_position();
    terminal.scroll(Scroll::To(last.total - 24));
    assert!(screen(&mut terminal).ends_with("line 999"));

    let bytes =
        Options { scrollback_lines: usize::MAX, scrollback_bytes: 2 << 20, ..options(200, 50) };
    let mut terminal = Terminal::new(&bytes).expect("made");
    for _ in 0..100 {
        terminal.feed(numbered(1000).as_bytes());
    }
    let memory = terminal.memory().lines;
    assert!(memory < 5 << 20, "{memory} bytes of 2 MB");

    let none = Options { scrollback_lines: 0, ..options(20, 4) };
    let mut terminal = Terminal::new(&none).expect("made");
    terminal.feed(numbered(100).as_bytes());
    assert_eq!(terminal.scroll_position().total, 4);
}

#[test]
fn a_mark_stays_with_its_text() {
    let limited = Options { scrollback_lines: 500, ..options(20, 4) };
    let mut terminal = Terminal::new(&limited).expect("made");
    terminal.feed(b"start\r\nhere is a longer line\r\nend\r\n");
    let mark = terminal.mark(at(5, 1)).expect("a place");
    assert!(terminal.mark(at(0, 999)).is_none());
    let letter =
        |terminal: &mut Terminal, at| terminal.text(&Selection::new(at, at), TextFormat::Plain);
    let place = terminal.position(&mark).expect("held");
    assert_eq!((place, letter(&mut terminal, place)), (at(5, 1), "i".into()));
    // New lines, then a width at which its line wraps elsewhere.
    terminal.feed(numbered(100).as_bytes());
    assert_eq!(terminal.position(&mark), Some(at(5, 1)));
    terminal.resize(size(4, 4)).expect("resized");
    let place = terminal.position(&mark).expect("held");
    assert_eq!((place, letter(&mut terminal, place)), (at(1, 3), "i".into()));
    terminal.resize(size(20, 4)).expect("resized");
    assert_eq!(terminal.position(&mark), Some(at(5, 1)));
    // The other screen has no part in it.
    terminal.feed(b"\x1b[?1049h");
    assert_eq!(terminal.position(&mark), Some(at(5, 1)));
    terminal.feed(b"\x1b[?1049l");
    // A place of another terminal's means nothing here.
    let other = common::terminal(20, 4).mark(at(0, 0)).expect("a place");
    assert_eq!(terminal.position(&other), None);
    // Gone with its line, and dropped after its terminal without harm.
    for _ in 0..10 {
        terminal.feed(numbered(1000).as_bytes());
    }
    assert_eq!(terminal.position(&mark), None);
    drop(terminal);
    drop(mark);
}

#[test]
fn text_is_read_by_range() {
    let mut terminal = fed(10, 4, "one two three four\r\n\x1b[31mred\x1b[0m \r\n\u{65e5}\u{672c}");
    let range = Selection::new(at(4, 0), at(2, 2));
    assert_eq!(terminal.text(&range, TextFormat::Plain), "two three four\nred");
    let backwards = Selection::new(at(2, 2), at(4, 0));
    assert_eq!(terminal.text(&backwards, TextFormat::Plain), "two three four\nred");
    let block = Selection { block: true, ..Selection::new(at(0, 0), at(2, 2)) };
    assert_eq!(terminal.text(&block, TextFormat::Plain), "one\nree\nred");
    let red = Selection::new(at(0, 2), at(2, 2));
    assert!(terminal.text(&red, TextFormat::Styled).contains("\x1b["));
    assert!(terminal.text(&red, TextFormat::Html).contains("red"));
    assert_eq!(terminal.text(&Selection::new(at(0, 0), at(0, 900)), TextFormat::Plain), "");
    let all = terminal.all();
    assert_eq!(text(&terminal, all), "one two three four\nred\n\u{65e5}\u{672c}");
    assert_eq!(terminal.frame().scroll.total, 4);
}

#[test]
fn words_lines_and_drags() {
    let terminal = fed(20, 5, "see src/main.rs:12 \"now\"\r\n  \u{130}stanbul'da ara\r\nend");
    let word = |col, row| terminal.word_at(at(col, row)).map(|word| text(&terminal, Some(word)));
    assert_eq!(word(6, 0).as_deref(), Some("src/main.rs"));
    // It wraps into the second row; the quotes are not part of it.
    assert_eq!(word(1, 1).as_deref(), Some("now"));
    assert_eq!(word(4, 2).as_deref(), Some("\u{130}stanbul"));
    assert_eq!(text(&terminal, terminal.line_at(at(15, 0))), "see src/main.rs:12 \"now\"");
    assert_eq!(text(&terminal, terminal.line_at(at(9, 2))), "\u{130}stanbul'da ara");
    let drag = terminal.words_between(at(6, 0), at(14, 2));
    assert_eq!(drag, terminal.words_between(at(14, 2), at(6, 0)));
    assert_eq!(text(&terminal, drag), "src/main.rs:12 \"now\"\n  \u{130}stanbul'da ara");
    assert_eq!(terminal.word_at(at(0, 999)), None);
}

#[test]
fn a_selection_shows_and_stays_on_its_text() {
    let mut terminal = fed(10, 3, "abc\r\ndef\r\nghi");
    let before = terminal.frame();
    let range = Selection::new(at(1, 0), at(1, 1));
    terminal.select(Some(range)).expect("selected");
    let frame = terminal.frame();
    let selected: Vec<_> = frame.rows.iter().map(|row| row.selected.clone()).collect();
    assert_eq!(selected, [Some(1..10), Some(0..2), None]);
    assert_eq!(frame.changed_rows(&before).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(frame.rows[0].content.version, before.rows[0].content.version);
    let longer = terminal.adjusted(range, Adjust::Right).expect("moved");
    assert_eq!(longer.end, at(2, 1));

    terminal.feed(b"\r\njkl\r\nmno");
    assert_eq!(text(&terminal, terminal.selection()), "bc\nde");
    let frame = terminal.frame();
    assert!(frame.rows.iter().all(|row| row.selected.is_none()), "scrolled away");
    terminal.select(None).expect("let go");
    assert_eq!(terminal.selection(), None);
}

#[test]
fn links_are_whole() {
    let link = "\x1b]8;id=1;https://example.com/a\x1b\\";
    let end = "\x1b]8;;\x1b\\";
    let mut terminal = fed(10, 4, &format!("see {link}the whole page{end} now"));
    let frame = terminal.frame();
    let cells = &frame.rows[0].content.cells;
    assert!(!cells[3].link && cells[4].link);
    let found = terminal.link_at(at(2, 1)).expect("a link");
    assert_eq!(found.uri, "https://example.com/a");
    assert_eq!(terminal.text(&found.range, TextFormat::Plain), "the whole page");
    assert_eq!(terminal.link_at(at(3, 0)), None);
    assert_eq!(terminal.link_at(at(9, 1)), None);
    let long = format!("https://example.com/{}", "x".repeat(1000));
    terminal.feed(format!("\r\n\x1b]8;;{long}\x1b\\L{end}").as_bytes());
    let row = terminal.cursor().row;
    assert_eq!(terminal.link_at(at(0, row)).expect("a link").uri, long);
}

#[test]
fn a_run_of_text_is_read_over_the_ends_of_rows() {
    let run = |terminal: &Terminal, col, row| {
        let run = terminal.run_at(at(col, row))?;
        let whole = run.place(0..run.text.len()).expect("a place");
        Some((run.text.iter().collect::<String>(), run.at, whole.start, whole.end))
    };
    let mut terminal = fed(10, 6, "ab cdefghijklmnop qr\r\n0123456789\r\nnext");
    let long = Some(("cdefghijklmnop".to_owned(), 9, at(3, 0), at(6, 1)));
    assert_eq!(run(&terminal, 2, 1), long);
    assert_eq!(run(&terminal, 7, 1), None);
    // A row filled to its end by a line that ended there goes on in no other.
    let full = Some(("0123456789".to_owned(), 0, at(0, 2), at(9, 2)));
    assert_eq!(run(&terminal, 0, 2), full);
    // Out of view too.
    terminal.feed(numbered(100).as_bytes());
    assert_eq!(run(&terminal, 2, 1), long);

    // A wide character that didn't fit at the row's end, and its halves.
    let terminal = fed(10, 4, "123456789\u{65e5}\u{672c}x");
    let wide = |at_| Some(("123456789\u{65e5}\u{672c}x".to_owned(), at_, at(0, 0), at(4, 1)));
    assert_eq!((run(&terminal, 0, 1), run(&terminal, 1, 1)), (wide(9), wide(9)));
    assert_eq!(run(&terminal, 9, 0), None);
    let run = terminal.run_at(at(0, 0)).expect("text");
    assert_eq!(run.place(9..10), Some(Selection::new(at(0, 1), at(1, 1))));
    assert_eq!((run.place(3..3), run.place(5..99)), (None, None));

    // What shows less than it says ends it: hidden text, a program's link, a
    // character with others on it.
    for between in ["\x1b[8mx\x1b[0m", "\x1b]8;;http://b\x07x\x1b]8;;\x07", "e\u{200d}", "\u{a0}"] {
        let terminal = fed(40, 4, &format!("left{between}right"));
        let run = terminal.run_at(at(0, 0)).expect("text");
        assert_eq!(run.text.iter().collect::<String>(), "left", "{between:?}");
    }
    let terminal = fed(80, 400, &"x".repeat(30_000));
    assert_eq!(terminal.run_at(at(0, 200)), None);
}

fn find_all(terminal: &mut Terminal, text: &str) -> Matches {
    terminal.find(text).expect("searched");
    for _ in 0..10_000 {
        let matches = terminal.find_more();
        if matches.complete {
            return matches;
        }
    }
    panic!("the search never ends");
}

#[test]
fn text_is_found_on_the_screen_and_above() {
    let mut terminal = fed(20, 5, &numbered(3000));
    let matches = find_all(&mut terminal, "LINE 299");
    assert_eq!((matches.found, matches.chosen), (11, None));
    let newest = terminal.choose_older().expect("one");
    assert_eq!(text(&terminal, Some(newest)), "line 299");
    assert_eq!(newest.start.row, 2999);
    assert_eq!(terminal.matches().chosen, Some(0));
    for _ in 0..10 {
        terminal.choose_older();
    }
    // The oldest is far above, and in view.
    assert_eq!(terminal.matches().chosen, Some(10));
    assert!(screen(&mut terminal).contains("line 299"));
    assert!(terminal.scroll_position().first < 300);
    let seen = terminal.matches_in_view();
    assert!(seen.iter().any(|seen| seen.start == at(0, 299)), "{seen:?}");
    assert_eq!(terminal.choose_older().expect("round").start.row, 2999);
    assert_eq!(terminal.choose_newer().expect("back").start.row, 299);
    assert_eq!(terminal.all_matches().len(), 11);

    // New output is found too, and an end is an end.
    terminal.feed(b"line 2999 again");
    assert_eq!(find_all(&mut terminal, "line 299").found, 12);
    assert_eq!(find_all(&mut terminal, "nowhere").found, 0);
    assert_eq!(terminal.choose_older(), None);
    terminal.find("").expect("ended");
    assert_eq!(terminal.matches(), Matches { complete: true, ..Matches::default() });
    // Only ASCII letters match in either case.
    let mut terminal = fed(20, 5, "\u{15e}e\u{15f}e \u{15f}E");
    assert_eq!(find_all(&mut terminal, "\u{15f}e").found, 2);
}

#[test]
fn a_match_goes_over_the_end_of_a_row_and_stays_on_its_text() {
    let mut terminal = fed(10, 4, "one two three\r\nfour\r\n");
    assert_eq!(find_all(&mut terminal, "THREE").found, 1);
    let three = terminal.choose_older().expect("one");
    assert_eq!((three.start, three.end), (at(8, 0), at(2, 1)));
    // A line that ended there goes on in no other.
    assert_eq!(find_all(&mut terminal, "eefour").found, 0);
    assert_eq!(find_all(&mut terminal, "three").found, 1);
    terminal.choose_older();
    terminal.feed(numbered(50).as_bytes());
    terminal.find_more();
    assert_eq!(terminal.chosen_start(), Some(at(8, 0)));
    terminal.resize(size(40, 4)).expect("resized");
    find_all(&mut terminal, "three");
    let found = terminal.all_matches();
    assert_eq!(text(&terminal, found.first().copied()), "three");
}

/// What a pane keeps by default is tens of thousands of lines, and a letter is
/// in them a million times: only the newest are read, and going through those
/// is as it is in a few.
#[test]
fn a_letter_is_found_in_a_full_scrollback() {
    let options =
        Options { scrollback_bytes: 50_000_000, scrollback_lines: 1 << 30, ..options(80, 22) };
    let shared = SharedTerminal::new(&options).expect("a terminal");
    let line = |n: usize| format!("{n} here we see the tree, and the sea between\r\n");
    let block: String = (0..5_000).map(line).collect();
    for _ in 0..16 {
        shared.feed(block.as_bytes());
    }
    assert!(shared.with(|terminal| terminal.scroll_position().total) > 60_000);
    let read = || {
        while !shared.with(|terminal| terminal.find_more()).complete {}
        shared.with(|terminal| terminal.matches())
    };
    shared.with(|terminal| terminal.find("e")).expect("asked");
    let found = read();
    assert!(found.more && (10_000..40_000).contains(&found.found), "{found:?}");

    // Up and down again, one after the other.
    let older = || shared.with(|terminal| terminal.choose_older()).expect("one").start;
    let newer = || shared.with(|terminal| terminal.choose_newer()).expect("one").start;
    let up: Vec<_> = (0..100).map(|_| older()).collect();
    assert!(up.windows(2).all(|two| two[1] < two[0]), "{up:?}");
    let down: Vec<_> = (0..99).map(|_| newer()).collect();
    assert!(down.iter().eq(up[..99].iter().rev()));
    assert_eq!(shared.with(|terminal| terminal.matches()).chosen, Some(0));

    // Output takes the chosen one above all that are kept: it stays chosen,
    // without a number, and the one after it is the oldest known.
    shared.feed(block.as_bytes());
    let found = read();
    assert_eq!((found.chosen, found.more), (None, true));
    assert!(found.found < 50_000, "{found:?}");
    let chosen = shared.with(|terminal| terminal.chosen_start()).expect("still there");
    let after = newer();
    assert!(after > chosen);
    let all = shared.with(|terminal| terminal.all_matches());
    assert_eq!(all.last().map(|found| found.start), Some(after));

    // All of it gone, and all there is read again.
    for _ in 0..16 {
        shared.feed(block.as_bytes());
    }
    assert_eq!(shared.with(|terminal| terminal.chosen_start()), None);
    assert!(read().found >= 10_000);
    let all = shared.with(|terminal| terminal.all_matches());
    assert!(all.windows(2).all(|two| two[1].start < two[0].start));

    // What is rare is found to the first line.
    shared.with(|terminal| terminal.find("4999 here")).expect("asked");
    let found = read();
    assert!(!found.more && found.found > 10, "{found:?}");
    let up: Vec<_> = (0..found.found).map(|_| older()).collect();
    assert!(up.windows(2).all(|two| two[1].row + 5_000 == two[0].row), "{up:?}");
    assert_eq!(older(), up[0], "round");
}

/// A choice made before the lines above are read doesn't go round.
#[test]
fn a_choice_waits_for_the_lines_above() {
    let mut terminal = fed(80, 5, &(numbered(60_000) + "line 7 again"));
    terminal.find("line 7 ").expect("asked");
    let newest = terminal.choose_older().expect("on the screen").start;
    for _ in 0..1_000 {
        let next = terminal.choose_older().expect("one").start;
        assert!(next <= newest);
        if terminal.matches().complete {
            break;
        }
        assert_eq!(next, newest);
    }
}

/// Ghostty's own list is not in order while the screen's rows are on two of
/// its pages, which comes round every few hundred lines.
#[test]
fn matches_are_gone_through_in_order_whatever_page_they_are_on() {
    let mut terminal = fed(80, 22, &numbered(300));
    find_all(&mut terminal, "line");
    for line in 300..900 {
        terminal.feed(format!("line {line}\r\n").as_bytes());
        while !terminal.find_more().complete {}
        let rows: Vec<_> = terminal.all_matches().iter().map(|found| found.start.row).collect();
        assert!(rows.iter().copied().eq((0..=line).rev()), "at {line}: {rows:?}");
        terminal.find("line").expect("again");
        while !terminal.find_more().complete {}
        assert_eq!(terminal.choose_older().expect("the newest").start.row, line);
        assert_eq!(terminal.choose_older().expect("above it").start.row, line - 1);
        assert_eq!(terminal.matches().chosen, Some(1));
        assert_eq!(terminal.choose_newer().expect("back").start.row, line);
        assert_eq!(terminal.choose_newer().expect("round").start.row, 0);
        assert_eq!(terminal.matches().chosen, Some(line as usize));
        terminal.scroll(Scroll::Bottom);
    }
}

#[test]
fn the_chosen_match_is_counted_again_as_output_comes() {
    let mut terminal = fed(20, 5, &numbered(50));
    find_all(&mut terminal, "line");
    terminal.choose_older();
    terminal.feed(b"line after line");
    assert_eq!(terminal.find_more().chosen, Some(2));
    assert_eq!(terminal.chosen_start(), Some(at(0, 49)));
    // The other screen has not got it.
    terminal.feed(b"\x1b[?1049h\x1b[Hline");
    assert_eq!(terminal.find_more().chosen, None);
    assert_eq!(terminal.choose_older().expect("here").start.row, 0);
}

#[test]
fn the_turkish_i_is_two_letters() {
    // I is i's capital here, as in Ghostty; the dotless and the dotted capital
    // are themselves only.
    let mut terminal = fed(40, 5, "\u{131}\u{15f}\u{131}k ISIK isik \u{130}S\u{130}K");
    assert_eq!(find_all(&mut terminal, "isik").found, 2);
    assert_eq!(find_all(&mut terminal, "\u{131}\u{15f}\u{131}k").found, 1);
    assert_eq!(find_all(&mut terminal, "\u{131}").found, 2);
    assert_eq!(find_all(&mut terminal, "\u{130}").found, 2);
}

#[test]
fn a_search_may_outlive_what_it_found() {
    let mut terminal = terminal(20, 5);
    terminal.feed(numbered(500).as_bytes());
    assert_eq!(find_all(&mut terminal, "line 7").found, 11);
    terminal.reset();
    assert_eq!(terminal.choose_older(), None);
    assert_eq!(terminal.all_matches(), []);
    terminal.resize(size(7, 3)).expect("resized");
    terminal.find_more();
}

#[test]
fn lines_out_of_view_are_packed() {
    let mut terminal = fed(200, 50, &numbered(9000));
    let before = terminal.memory().lines;
    let mut steps = 0;
    while terminal.compress() {
        steps += 1;
        assert!(steps < 100_000);
    }
    let after = terminal.memory().lines;
    assert!(after < before / 2, "{before} to {after}");
    terminal.scroll(Scroll::Top);
    assert!(screen(&mut terminal).starts_with("line 0\nline 1\n"));
}

#[test]
fn clearing_keeps_the_line_the_cursor_is_on() {
    let mut terminal = fed(20, 4, &numbered(10));
    terminal.feed(b"half");
    assert_eq!(terminal.clear().as_deref(), Some(&b""[..]));
    assert_eq!(screen(&mut terminal), "half");
    assert_eq!(terminal.scroll_position().total, 4);
    assert_eq!(terminal.frame().cursor.at, Some((4, 0)));

    // The shell is asked to draw its prompt again.
    let mut terminal = fed(20, 4, &(numbered(10) + "\x1b]133;A\x07$ \x1b]133;B\x07ls"));
    assert_eq!(terminal.clear().as_deref(), Some(&b"\x0c"[..]));
    assert_eq!(terminal.scroll_position().total, 4);
}

#[test]
fn clearing_waits_for_no_program() {
    let mut terminal = fed(20, 4, &(numbered(10) + "\x1b[?1049heditor"));
    assert_eq!(terminal.clear(), None);
    assert!(screen(&mut terminal).ends_with("editor"));
    // Ours would be read as the rest of what has not come yet.
    let mut long = "\x1b]0;".to_owned();
    long.push_str(&"x".repeat(9000));
    for unfinished in ["\x1b[3", "\x1b]0;ti", "\u{e9}", &long] {
        let bytes = unfinished.as_bytes();
        let mut terminal = fed(20, 4, &numbered(10));
        terminal.feed(if unfinished == "\u{e9}" { &bytes[..1] } else { bytes });
        assert_eq!(terminal.clear(), None, "{unfinished:.9}");
    }
}
