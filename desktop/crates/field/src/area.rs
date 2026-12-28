//! The text of a field that has more than one line, laid out: broken where the field ends,
//! and scrolled where it has more rows than it may be high.

use std::ops::Range;

use gpui::{Bounds, Pixels, Point, SharedString, TextRun, Window, WrappedLine, point, px};

/// How many rows a field is high, at least and at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rows {
    pub least: usize,
    pub most: usize,
}

impl Rows {
    pub fn of(self, laid: usize) -> usize {
        laid.clamp(self.least, self.most)
    }
}

/// One line of the text, which may take several rows.
struct Piece {
    /// Its first byte in the text, and its first row.
    start: usize,
    row: usize,
    line: WrappedLine,
}

impl Piece {
    /// Where each of its rows begins, in its own bytes.
    fn starts(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        let layout = &self.line.unwrapped_layout;
        let broken = self.line.wrap_boundaries().iter().map(|it| {
            let glyphs = &layout.runs[it.run_ix].glyphs;
            glyphs[it.glyph_ix].index
        });
        [0].into_iter().chain(broken)
    }

    fn rows(&self) -> usize {
        self.line.wrap_boundaries().len() + 1
    }

    /// The bytes of one of its rows.
    fn row(&self, row: usize) -> Range<usize> {
        let start = self.starts().nth(row).unwrap_or(0);
        start..self.starts().nth(row + 1).unwrap_or(self.line.len())
    }
}

pub(crate) struct Area {
    pieces: Vec<Piece>,
    pub bounds: Bounds<Pixels>,
    high: Pixels,
    rows: usize,
}

impl Area {
    pub fn new(
        text: SharedString,
        size: Pixels,
        runs: &[TextRun],
        bounds: Bounds<Pixels>,
        window: &Window,
    ) -> Self {
        // The cursor stands behind the last letter of a full row.
        let width = (bounds.size.width - px(2.)).max(px(1.));
        let shaped = window.text_system().shape_text(text, size, runs, Some(width), None);
        let (mut pieces, mut start, mut rows) = (Vec::new(), 0, 0);
        for line in shaped.unwrap_or_default() {
            let piece = Piece { start, row: rows, line };
            // And the end of the line.
            start += piece.line.len() + 1;
            rows += piece.rows();
            pieces.push(piece);
        }
        Self { pieces, bounds, high: window.line_height(), rows: rows.max(1) }
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn high(&self) -> Pixels {
        self.high
    }

    /// How far it can be scrolled.
    pub fn most_scrolled(&self) -> Pixels {
        (self.high * self.rows - self.bounds.size.height).max(px(0.))
    }

    fn piece(&self, at: usize) -> Option<&Piece> {
        self.pieces.iter().rev().find(|it| it.start <= at)
    }

    /// The row a place in the text is in, and how far to the right. One where a row was
    /// broken is in the next.
    fn place(&self, at: usize) -> (usize, Pixels) {
        let Some(piece) = self.piece(at) else { return (0, px(0.)) };
        let at = (at - piece.start).min(piece.line.len());
        let row = piece.starts().take_while(|it| *it <= at).count().saturating_sub(1);
        let layout = &piece.line.unwrapped_layout;
        (piece.row + row, layout.x_for_index(at) - layout.x_for_index(piece.row(row).start))
    }

    /// Where a place in the text is drawn: the upper left of what stands there.
    pub fn point(&self, at: usize, scrolled: Pixels) -> Point<Pixels> {
        let (row, x) = self.place(at);
        self.bounds.origin + point(x, self.high * row - scrolled)
    }

    /// The place in the text that is nearest to one in the window.
    pub fn at(&self, place: Point<Pixels>, scrolled: Pixels) -> usize {
        let down = place.y - self.bounds.top() + scrolled;
        // Rows are few: as many as fit in what one types.
        let row = (0..self.rows).rev().find(|it| self.high * *it <= down).unwrap_or(0);
        self.in_row(row, place.x - self.bounds.left())
    }

    fn in_row(&self, row: usize, x: Pixels) -> usize {
        let Some(piece) = self.pieces.iter().rev().find(|it| it.row <= row) else { return 0 };
        let row = row - piece.row;
        let bytes = piece.row(row);
        let layout = &piece.line.unwrapped_layout;
        let nearest = layout.closest_index_for_x(layout.x_for_index(bytes.start) + x);
        // The end of a broken row is the beginning of the next.
        let last = match row + 1 < piece.rows() {
            true => {
                let text = &piece.line.text[bytes.clone()];
                bytes.start + text.char_indices().next_back().map_or(0, |(at, _)| at)
            }
            false => bytes.end,
        };
        piece.start + nearest.clamp(bytes.start, last)
    }

    /// Up or down by so many rows from `at`, `x` to the right. None: there is no row there.
    pub fn moved(&self, at: usize, by: isize, x: Pixels) -> Option<usize> {
        let row = self.place(at).0.checked_add_signed(by).filter(|it| *it < self.rows)?;
        Some(self.in_row(row, x))
    }

    pub fn x(&self, at: usize) -> Pixels {
        self.place(at).1
    }

    /// The beginning and the end of the row that a place is in.
    pub fn around(&self, at: usize) -> Range<usize> {
        let row = self.place(at).0;
        self.in_row(row, px(0.))..self.in_row(row, Pixels::MAX)
    }

    /// The boxes behind what is selected.
    pub fn boxes(&self, selected: &Range<usize>, scrolled: Pixels) -> Vec<Bounds<Pixels>> {
        if selected.is_empty() {
            return Vec::new();
        }
        let ((first, from), (last, to)) = (self.place(selected.start), self.place(selected.end));
        let boxes = (first..=last).map(|row| {
            let left = if row == first { from } else { px(0.) };
            let right = if row == last { to } else { self.bounds.size.width };
            let top = self.high * row - scrolled;
            let corner = |x, y| self.bounds.origin + point(x, y);
            Bounds::from_corners(corner(left, top), corner(right, top + self.high))
        });
        boxes.collect()
    }

    pub fn paint(&self, scrolled: Pixels, window: &mut Window, cx: &mut gpui::App) {
        for piece in &self.pieces {
            let origin = self.bounds.origin + point(px(0.), self.high * piece.row - scrolled);
            let _ = piece.line.paint(origin, self.high, gpui::TextAlign::Left, None, window, cx);
        }
    }

    /// So far it has to be scrolled for the row of `at` to be in sight.
    pub fn scrolled_to(&self, at: usize, scrolled: Pixels) -> Pixels {
        let top = self.high * self.place(at).0;
        let room = self.bounds.size.height - self.high;
        scrolled.min(top).max(top - room).clamp(px(0.), self.most_scrolled())
    }
}
