//! All a terminal holds, as text to compare and to keep in a test:
//!
//! ```text
//! 20x4, 1 above
//! cursor 5,2 bar blinking
//!   0 "$ ls"
//!       0-0 #cc6666 bold
//!   1 "日本 e"+
//!       wide 0 2
//!       5 "\u{65}\u{301}"
//! ```
//!
//! A row is its number among the lines held and its letters, one for each
//! column that begins one, with `+` where it goes on in the next. Blanks at its
//! end that show nothing are left out. Under it are the columns that begin a
//! wide letter, the cells of more than one code point, and the runs of cells
//! that aren't plain: their colours as they are seen, inverse applied, then
//! what else they are.

use crate::frame::{Cell, CellWidth, Frame, RowContent, Style, Underline};
use crate::{Rgb, Scroll, Terminal};
use std::fmt::Write as _;

impl Terminal {
    /// Everything held on the present screen (see the module). The viewport
    /// goes through all of it, and ends at the bottom.
    pub fn dump(&mut self) -> String {
        self.scroll(Scroll::Bottom);
        let last = self.frame();
        let shown = last.rows.len() as u64;
        let above = last.scroll.total.saturating_sub(shown);
        let mut out = String::new();
        let _ = writeln!(out, "{}x{shown}, {above} above", last.cols);
        let cursor = last.cursor;
        match cursor.at {
            Some((col, row)) => {
                let _ = write!(out, "cursor {col},{row} {}", name(cursor.shape));
                out.push_str(if cursor.blinking { " blinking\n" } else { "\n" });
            }
            None => out.push_str("cursor hidden\n"),
        }
        let mut at = 0;
        while at < last.scroll.total {
            let before = at;
            self.scroll(Scroll::To(at));
            let frame = self.frame();
            let first = frame.scroll.first;
            for (index, row) in frame.rows.iter().enumerate() {
                let number = first + index as u64;
                if number == at {
                    row_of(&mut out, number, &row.content, &frame);
                    at += 1;
                }
            }
            if at == before {
                break;
            }
        }
        self.scroll(Scroll::Bottom);
        out
    }
}

fn name(shape: crate::CursorShape) -> &'static str {
    match shape {
        crate::CursorShape::Block => "block",
        crate::CursorShape::Bar => "bar",
        crate::CursorShape::Underline => "underline",
        crate::CursorShape::Hollow => "hollow",
    }
}

/// What can be seen of a cell's style: a blank one has no letter to colour.
fn seen(row: &RowContent, cell: Cell, frame: &Frame) -> Style {
    let mut style = *row.style(cell);
    let blank = cell.char == ' ' && !cell.clustered;
    let lines = style.underline != Underline::None || style.strikethrough || style.overline;
    if blank && !lines {
        style = Style { background: style.background, ..plain(frame) };
    }
    // The pane's own, whether it was said or not.
    style.background = style.background.filter(|color| *color != frame.colors.background);
    style
}

fn plain(frame: &Frame) -> Style {
    Style { foreground: frame.colors.foreground, ..Style::default() }
}

fn row_of(out: &mut String, number: u64, row: &RowContent, frame: &Frame) {
    let styles: Vec<Style> = row.cells.iter().map(|cell| seen(row, *cell, frame)).collect();
    let plain = plain(frame);
    let shows = |col: &usize| {
        let cell = row.cells[*col];
        cell.char != ' ' || cell.clustered || styles[*col] != plain
    };
    let end = (0..row.cells.len()).rev().find(shows).map_or(0, |col| col + 1);
    let cells = &row.cells[..end];
    let begins = |cell: &Cell| matches!(cell.width, CellWidth::One | CellWidth::Two);
    let letters: String = cells.iter().filter(|cell| begins(cell)).map(|cell| cell.char).collect();
    let wrapped = if row.wrapped { "+" } else { "" };
    let _ = writeln!(out, "{number:>3} {letters:?}{wrapped}");
    let wide: Vec<String> = cells
        .iter()
        .enumerate()
        .filter(|(_, cell)| cell.width == CellWidth::Two)
        .map(|(col, _)| col.to_string())
        .collect();
    if !wide.is_empty() {
        let _ = writeln!(out, "      wide {}", wide.join(" "));
    }
    for (col, text) in &row.clusters {
        if usize::from(*col) < end {
            let _ = writeln!(out, "      {col} \"{}\"", text.escape_unicode());
        }
    }
    let mut col = 0;
    while col < end {
        let style = styles[col];
        let run = styles[col..end].iter().take_while(|one| **one == style).count();
        if style != plain {
            let _ = writeln!(out, "      {col}-{} {}", col + run - 1, words(&style));
        }
        col += run;
    }
}

fn words(style: &Style) -> String {
    let hex = |color: Rgb| format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b);
    let mut words = vec![hex(style.foreground)];
    if let Some(color) = style.background {
        words.push(format!("on {}", hex(color)));
    }
    let underline = match style.underline {
        Underline::None => "",
        Underline::Single => "underline",
        Underline::Double => "double underline",
        Underline::Curly => "curly underline",
        Underline::Dotted => "dotted underline",
        Underline::Dashed => "dashed underline",
    };
    if !underline.is_empty() {
        words.push(underline.into());
        words.extend(style.underline_color.map(hex));
    }
    for (is, word) in [
        (style.bold, "bold"),
        (style.italic, "italic"),
        (style.faint, "faint"),
        (style.blink, "blink"),
        (style.invisible, "invisible"),
        (style.strikethrough, "strikethrough"),
        (style.overline, "overline"),
    ] {
        if is {
            words.push(word.into());
        }
    }
    words.join(" ")
}
