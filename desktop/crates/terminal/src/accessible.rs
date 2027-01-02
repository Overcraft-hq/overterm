//! The screen's text for a screen reader: the pane is a terminal whose
//! children are its lines, the cursor where typing goes.
//!
//! Only what is on the screen is told. What is typed where a program shows
//! nothing, a password, is on no line.

use crate::element::Reading;
use crate::metrics::Metrics;
use ghostty_vt::{CellWidth, Frame, RowContent};
use gpui::accesskit::{Node, Rect, Role, TextDirection, TextPosition, TextSelection};
use gpui::{A11ySubtreeBuilder, Pixels, Point};

/// A line as a screen reader takes it.
#[derive(Debug, PartialEq)]
struct Spoken {
    text: String,
    /// The bytes, the left edge and the width of each character.
    lengths: Vec<u8>,
    positions: Vec<f32>,
    widths: Vec<f32>,
    words: Vec<u8>,
    /// The column each character is in.
    cols: Vec<u16>,
}

/// The row up to its last character, or to the cursor when that is farther.
fn spoken(row: &RowContent, cursor: Option<u16>, cell: f32) -> Spoken {
    let mut line = Spoken {
        text: String::new(),
        lengths: Vec::new(),
        positions: Vec::new(),
        widths: Vec::new(),
        words: Vec::new(),
        cols: Vec::new(),
    };
    let blank = |cell: &ghostty_vt::Cell| cell.char == ' ' && !cell.clustered;
    let written = row.cells.iter().rposition(|cell| !blank(cell)).map_or(0, |last| last + 1);
    let end = written.max(cursor.map_or(0, usize::from));
    let mut between = true;
    for (col, one) in row.cells.iter().enumerate().take(end) {
        if matches!(one.width, CellWidth::Tail | CellWidth::Gap) {
            continue;
        }
        let begin = line.text.len();
        match row.cluster(col as u16).filter(|_| one.clustered && !row.style(*one).invisible) {
            // A character's length has to fit a byte.
            Some(cluster) if cluster.len() <= usize::from(u8::MAX) => line.text.push_str(cluster),
            _ if row.style(*one).invisible => line.text.push(' '),
            _ => line.text.push(one.char),
        }
        let space = line.text[begin..].trim().is_empty();
        if between && !space {
            // Lines are longer than a byte counts; words past that are left
            // to the reader to find.
            line.words.extend(u8::try_from(line.lengths.len()).ok());
        }
        between = space;
        line.lengths.push((line.text.len() - begin) as u8);
        line.positions.push(col as f32 * cell);
        line.widths.push(if one.width == CellWidth::Two { cell * 2.0 } else { cell });
        line.cols.push(col as u16);
    }
    line
}

/// In copy mode what is selected, and the cursor that reads it: of a selection longer than
/// the screen, what shows.
fn ends(frame: &Frame, reading: Option<&Reading>) -> [Option<(u16, u16)>; 2] {
    let Some(reading) = reading else { return [frame.cursor.at; 2] };
    let at = (reading.cols.start, reading.row);
    let selected = |(index, row): (usize, &ghostty_vt::Row)| {
        row.selected.clone().map(|cols| (cols, u16::try_from(index).unwrap_or(u16::MAX)))
    };
    let rows = frame.rows.iter().enumerate();
    let anchor = if reading.is_first {
        rows.rev().find_map(selected).map(|(cols, row)| (cols.end, row))
    } else {
        rows.into_iter().find_map(selected).map(|(cols, row)| (cols.start, row))
    };
    // The cursor's own character is selected, when it is the last.
    let focus = match anchor {
        Some(_) if !reading.is_first => (reading.cols.end, reading.row),
        _ => at,
    };
    [Some(anchor.unwrap_or(at)), Some(focus)]
}

pub fn describe(
    frame: &Frame,
    reading: Option<&Reading>,
    metrics: &Metrics,
    origin: Point<Pixels>,
    builder: &mut A11ySubtreeBuilder,
) {
    let (wide, high) = (metrics.width, metrics.height);
    // The tree is in pixels of the screen.
    let left = f64::from(f32::from(origin.x) * metrics.scale);
    let top = f64::from(f32::from(origin.y) * metrics.scale);
    let ends = ends(frame, reading);
    let mut places = [None; 2];
    for (index, row) in frame.rows.iter().enumerate() {
        let here = ends.map(|end| end.filter(|at| usize::from(at.1) == index).map(|at| at.0));
        let mut line = spoken(&row.content, here[0].max(here[1]), wide);
        let at =
            here.map(|end| end.map(|end| line.cols.iter().take_while(|col| **col < end).count()));
        if index + 1 < frame.rows.len() && !row.content.wrapped {
            line.text.push('\n');
            line.lengths.push(1);
            line.positions.push(line.cols.last().map_or(0.0, |col| f32::from(*col + 1) * wide));
            line.widths.push(0.0);
        }
        let id = builder.synthetic_node_id(index);
        let mut node = Node::new(Role::TextRun);
        let y = top + index as f64 * f64::from(high);
        node.set_bounds(Rect {
            x0: left,
            y0: y,
            x1: left + f64::from(f32::from(frame.cols) * wide),
            y1: y + f64::from(high),
        });
        node.set_value(line.text);
        node.set_character_lengths(line.lengths);
        node.set_character_positions(line.positions);
        node.set_character_widths(line.widths);
        node.set_word_starts(line.words);
        node.set_text_direction(TextDirection::LeftToRight);
        builder.push_child(id, node);
        for (place, at) in places.iter_mut().zip(at) {
            *place = at.map(|at| TextPosition { node: id, character_index: at }).or(*place);
        }
    }
    if let [Some(anchor), Some(focus)] = places {
        builder.parent_node().set_text_selection(TextSelection { anchor, focus });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::tests::frame;

    #[test]
    fn a_line_is_its_characters_and_where_they_are() {
        let frame = frame(20, 1, "ab 日 ş");
        let line = spoken(&frame.rows[0].content, None, 8.0);
        assert_eq!(line.text, "ab 日 ş");
        assert_eq!(line.lengths, [1, 1, 1, 3, 1, 2]);
        assert_eq!(line.positions, [0.0, 8.0, 16.0, 24.0, 40.0, 48.0]);
        assert_eq!(line.widths, [8.0, 8.0, 8.0, 16.0, 8.0, 8.0]);
        assert_eq!(line.words, [0, 3, 5]);
    }

    #[test]
    fn copy_modes_cursor_and_what_it_selects_are_the_selection() {
        let mut frame = frame(20, 3, "one\r\ntwo\r\n日");
        assert_eq!(ends(&frame, None), [Some((2, 2)); 2]);
        let first = Reading { row: 0, cols: 1..2, is_first: true };
        assert_eq!(ends(&frame, Some(&first)), [Some((1, 0)); 2]);
        let shown = std::sync::Arc::make_mut(&mut frame);
        (shown.rows[0].selected, shown.rows[1].selected) = (Some(1..20), Some(0..2));
        assert_eq!(ends(&frame, Some(&first)), [Some((2, 1)), Some((1, 0))]);
        let last = Reading { row: 1, cols: 1..2, is_first: false };
        assert_eq!(ends(&frame, Some(&last)), [Some((1, 0)), Some((2, 1))]);
    }

    #[test]
    fn it_goes_as_far_as_the_cursor_and_tells_nothing_hidden() {
        let frame = frame(20, 1, "$ ");
        assert_eq!(spoken(&frame.rows[0].content, Some(5), 8.0).text, "$    ");
        assert_eq!(spoken(&frame.rows[0].content, None, 8.0).text, "$");
        let hidden = super::super::runs::tests::frame(20, 1, "a\x1b[8msecret\x1b[0mb");
        assert_eq!(spoken(&hidden.rows[0].content, None, 8.0).text, "a      b");
    }
}
