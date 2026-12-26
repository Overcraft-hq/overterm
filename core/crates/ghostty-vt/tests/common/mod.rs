//! What the tests share.
#![allow(dead_code)] // Each test file uses its own part.

use ghostty_vt::{Event, Frame, Options, Point, Size, Terminal};

pub fn options(cols: u16, rows: u16) -> Options {
    let size = Size { cols, rows, cell_width: 10, cell_height: 20 };
    Options { size, ..Options::default() }
}

pub fn terminal(cols: u16, rows: u16) -> Terminal {
    Terminal::new(&options(cols, rows)).expect("made")
}

/// A terminal that was fed a text.
pub fn fed(cols: u16, rows: u16, text: &str) -> Terminal {
    let mut terminal = terminal(cols, rows);
    terminal.feed(text.as_bytes());
    terminal
}

/// The screen's text, the empty rows at its end left out.
pub fn screen(terminal: &mut Terminal) -> String {
    terminal.frame().text().trim_end_matches('\n').to_owned()
}

/// What a text is answered with.
pub fn replies(terminal: &mut Terminal, text: &str) -> String {
    terminal.take_output();
    terminal.feed(text.as_bytes());
    String::from_utf8(terminal.take_output().replies).expect("text")
}

pub fn events(terminal: &mut Terminal, text: &str) -> Vec<Event> {
    terminal.take_output();
    terminal.feed(text.as_bytes());
    terminal.take_output().events
}

pub fn at(col: u16, row: u32) -> Point {
    Point::new(col, row)
}

/// Whether two terminals show the same, cell by cell.
pub fn same(one: &Frame, other: &Frame) -> bool {
    let rows = one.rows.iter().zip(&other.rows).all(|(one, other)| {
        let (one, other) = (&one.content, &other.content);
        one.cells == other.cells
            && one.styles == other.styles
            && one.clusters == other.clusters
            && one.wrapped == other.wrapped
    });
    rows && one.rows.len() == other.rows.len()
        && one.cursor == other.cursor
        && one.colors == other.colors
        && one.scroll == other.scroll
}
