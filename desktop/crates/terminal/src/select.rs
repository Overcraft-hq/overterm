//! Which cells a press and a drag select.

use ghostty_vt::{Point, Selection, Terminal};

/// How much a press takes: once, twice and three times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Character,
    Word,
    Line,
}

impl Unit {
    pub fn of_clicks(count: usize) -> Self {
        match count % 3 {
            1 => Self::Character,
            2 => Self::Word,
            _ => Self::Line,
        }
    }
}

/// A place between two characters: `col` counts the edges, 0 to the width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub row: u32,
    pub col: u16,
}

/// Where a point lies, in cells from the grid's corner, among the lines held.
/// Outside the grid it is on the nearest cell.
pub fn point(x: f32, y: f32, cols: u16, rows: u16, first: u64) -> Point {
    let within = |value: f32, count: u16| value.floor().clamp(0.0, f32::from(count.max(1) - 1));
    let row = u32::try_from(first).unwrap_or(u32::MAX);
    Point::new(within(x, cols) as u16, row.saturating_add(within(y, rows) as u32))
}

pub fn edge(x: f32, y: f32, cols: u16, rows: u16, first: u64) -> Edge {
    let row = point(x, y, cols, rows, first).row;
    Edge { row, col: x.round().clamp(0.0, f32::from(cols)) as u16 }
}

/// The characters between two edges; none where there are none.
pub fn characters(one: Edge, other: Edge, cols: u16, block: bool) -> Option<Selection> {
    if block {
        let (left, right) = (one.col.min(other.col), one.col.max(other.col));
        let (top, bottom) = (one.row.min(other.row), one.row.max(other.row));
        return (left < right).then(|| Selection {
            start: Point::new(left, top),
            end: Point::new(right - 1, bottom),
            block: true,
        });
    }
    let (from, to) = (one.min(other), one.max(other));
    // From a line's end, or to one's beginning, takes nothing of that line.
    let start =
        if from.col >= cols { Point::new(0, from.row + 1) } else { Point::new(from.col, from.row) };
    let end = match to.col.checked_sub(1) {
        Some(col) => Point::new(col, to.row),
        None => Point::new(cols.saturating_sub(1), to.row.checked_sub(1)?),
    };
    (start <= end).then(|| Selection::new(start, end))
}

/// Both and all between them.
pub fn union(one: Selection, other: Selection) -> Selection {
    let ends = [one.start, one.end, other.start, other.end];
    let (mut start, mut end) = (ends[0], ends[0]);
    for point in ends {
        start = start.min(point);
        end = end.max(point);
    }
    Selection::new(start, end)
}

/// Whole words or lines from one point to another; a point on nothing counts
/// as itself.
pub fn whole(terminal: &Terminal, unit: Unit, from: Point, to: Point) -> Selection {
    let at = |point| {
        let found = match unit {
            Unit::Character => None,
            Unit::Word => terminal.word_at(point),
            Unit::Line => terminal.line_at(point),
        };
        found.unwrap_or(Selection::new(point, point))
    };
    union(at(from), at(to))
}

/// How many lines to scroll while the pointer is `y` cells down a grid of
/// `rows`: farther out is faster.
pub fn scroll_step(y: f32, rows: u16) -> isize {
    let past = if y < 0.0 { y } else { (y - f32::from(rows)).max(0.0) };
    let lines = past.abs().ceil().min(10.0) as isize;
    if past < 0.0 { -lines } else { lines }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ghostty_vt::{Options, Size};

    fn at(row: u32, col: u16) -> Edge {
        Edge { row, col }
    }

    fn cells(start: (u16, u32), end: (u16, u32)) -> Selection {
        Selection::new(Point::new(start.0, start.1), Point::new(end.0, end.1))
    }

    #[test]
    fn a_point_is_a_cell_and_the_nearest_one_outside() {
        assert_eq!(point(3.9, 1.2, 80, 24, 100), Point::new(3, 101));
        assert_eq!(point(-5.0, -1.0, 80, 24, 100), Point::new(0, 100));
        assert_eq!(point(500.0, 90.0, 80, 24, 100), Point::new(79, 123));
        assert_eq!(edge(3.4, 0.0, 80, 24, 0), at(0, 3));
        assert_eq!(edge(3.6, 0.0, 80, 24, 0), at(0, 4));
        assert_eq!(edge(99.0, 0.0, 80, 24, 0), at(0, 80));
    }

    #[test]
    fn a_drag_takes_the_characters_it_passed_the_middle_of() {
        assert_eq!(characters(at(1, 2), at(1, 2), 80, false), None);
        assert_eq!(characters(at(1, 2), at(1, 5), 80, false), Some(cells((2, 1), (4, 1))));
        assert_eq!(characters(at(1, 5), at(1, 2), 80, false), Some(cells((2, 1), (4, 1))));
        assert_eq!(characters(at(1, 5), at(3, 0), 80, false), Some(cells((5, 1), (79, 2))));
        assert_eq!(characters(at(1, 80), at(2, 3), 80, false), Some(cells((0, 2), (2, 2))));
        assert_eq!(characters(at(0, 0), at(0, 0), 80, false), None);
        assert_eq!(characters(at(1, 80), at(2, 0), 80, false), None);
    }

    #[test]
    fn a_block_is_the_same_columns_of_each_line() {
        let block = characters(at(4, 7), at(2, 3), 80, true).unwrap();
        assert!(block.block);
        assert_eq!((block.start, block.end), (Point::new(3, 2), Point::new(6, 4)));
        assert_eq!(characters(at(4, 3), at(2, 3), 80, true), None);
    }

    #[test]
    fn words_and_lines_are_taken_whole_in_either_direction() {
        let size = Size { cols: 20, rows: 3, ..Size::default() };
        let mut terminal = Terminal::new(&Options { size, ..Options::default() }).unwrap();
        terminal.feed(b"one two three\r\nnext line");
        let (two, three) = (Point::new(5, 0), Point::new(9, 0));
        assert_eq!(whole(&terminal, Unit::Word, two, two), cells((4, 0), (6, 0)));
        assert_eq!(whole(&terminal, Unit::Word, two, three), cells((4, 0), (12, 0)));
        assert_eq!(whole(&terminal, Unit::Word, three, two), cells((4, 0), (12, 0)));
        let lines = whole(&terminal, Unit::Line, two, Point::new(1, 1));
        assert_eq!((lines.start.row, lines.end.row), (0, 1));
        assert_eq!(
            [1, 2, 3, 4].map(Unit::of_clicks)[1..],
            [Unit::Word, Unit::Line, Unit::Character]
        );
    }

    #[test]
    fn past_the_edge_it_scrolls_and_faster_farther() {
        assert_eq!([scroll_step(0.0, 24), scroll_step(23.9, 24)], [0, 0]);
        assert_eq!([scroll_step(-0.2, 24), scroll_step(-3.5, 24)], [-1, -4]);
        assert_eq!([scroll_step(24.5, 24), scroll_step(900.0, 24)], [1, 10]);
    }
}
