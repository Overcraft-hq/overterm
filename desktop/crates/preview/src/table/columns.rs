//! How wide the columns are, and which of them are seen.

use std::ops::Range;

/// A letter of the app's own font, times its size.
const LETTER: f32 = 0.6;
/// The size cells are written in.
pub(crate) const SIZE: f32 = 12.0;
/// Beside a cell's text, both sides together, and its line.
const BESIDE: f32 = 17.0;
/// A title has an arrow behind it once it is sorted by.
const ARROW: f32 = 14.0;

const NARROWEST: f32 = 36.0;
/// As a person may have it.
const WIDEST: f32 = 4000.0;
/// Of itself, and when it is asked for.
pub(crate) const USUAL: f32 = 420.0;
pub(crate) const FITTED: f32 = 900.0;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Columns {
    /// Where each begins, and where the last ends.
    starts: Vec<f32>,
}

impl Default for Columns {
    fn default() -> Self {
        Self { starts: vec![0.0] }
    }
}

impl Columns {
    #[cfg(test)]
    fn new<const COUNT: usize>(widths: [f32; COUNT]) -> Self {
        let mut columns = Self::default();
        columns.add(widths);
        columns
    }

    pub fn add(&mut self, widths: impl IntoIterator<Item = f32>) {
        for width in widths {
            self.starts.push(self.total() + width);
        }
    }

    pub fn len(&self) -> usize {
        self.starts.len() - 1
    }

    pub fn total(&self) -> f32 {
        self.starts.last().copied().unwrap_or(0.0)
    }

    pub fn range(&self, column: usize) -> Range<f32> {
        self.starts[column]..self.starts[column + 1]
    }

    pub fn width(&self, column: usize) -> f32 {
        let range = self.range(column);
        range.end - range.start
    }

    pub fn set_width(&mut self, column: usize, width: f32) {
        let by = width.clamp(NARROWEST, WIDEST) - self.width(column);
        for start in &mut self.starts[column + 1..] {
            *start += by;
        }
    }

    /// Those any of which is between these.
    pub fn between(&self, left: f32, right: f32) -> Range<usize> {
        let first = self.starts.partition_point(|start| *start <= left).saturating_sub(1);
        let last = self.starts.partition_point(|start| *start < right).min(self.len());
        first.min(last)..last
    }

    pub fn at(&self, x: f32) -> Option<usize> {
        self.between(x, x + 0.01).next().filter(|_| (0.0..self.total()).contains(&x))
    }
}

/// As wide as the widest of these, within reason.
pub(crate) fn fitting<'a>(title: &str, cells: impl Iterator<Item = &'a str>, most: f32) -> f32 {
    let one = LETTER * SIZE;
    let widest = cells.map(|cell| letters(cell, most) * one).fold(0.0, f32::max);
    let title = letters(title, most) * one + ARROW;
    (widest.max(title) + BESIDE).min(most).max(NARROWEST).ceil()
}

/// Whether a cell so wide can't hold all of it.
pub(crate) fn is_cut(cell: &str, width: f32) -> bool {
    letters(cell, width) * LETTER * SIZE + BESIDE > width
}

/// Those that are two letters wide count as two. No more than `most` pixels
/// can hold are looked at.
fn letters(text: &str, most: f32) -> f32 {
    let wide = |letter: char| match u32::from(letter) {
        0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF => 2.0,
        0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1FAFF => 2.0,
        0x20000..=0x3FFFD => 2.0,
        _ => 1.0,
    };
    text.chars().take((most / (LETTER * SIZE)) as usize + 1).map(wide).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_columns_are_seen() {
        let mut columns = Columns::new([100.0, 50.0, 200.0]);
        assert_eq!((columns.len(), columns.total()), (3, 350.0));
        assert_eq!(columns.between(0.0, 400.0), 0..3);
        assert_eq!(columns.between(99.0, 149.0), 0..2);
        assert_eq!(columns.between(100.0, 150.0), 1..2);
        assert_eq!(columns.between(120.0, 160.0), 1..3);
        assert_eq!(columns.between(900.0, 950.0), 3..3);
        assert_eq!(
            [-1.0, 0.0, 99.9, 100.0, 350.0].map(|x| columns.at(x)),
            [None, Some(0), Some(0), Some(1), None]
        );
        columns.set_width(1, 80.0);
        assert_eq!((columns.range(1), columns.range(2)), (100.0..180.0, 180.0..380.0));
        columns.set_width(1, -5.0);
        assert_eq!(columns.width(1), NARROWEST);
        assert_eq!(Columns::new([]).between(0.0, 10.0), 0..0);
        assert_eq!(Columns::default().len(), 0);
    }

    #[test]
    fn a_column_is_as_wide_as_what_is_in_it() {
        let wide = |title, cells: &[&str]| fitting(title, cells.iter().copied(), USUAL);
        assert_eq!(wide("", &[""]), NARROWEST);
        assert_eq!(wide("id", &["1234567890"]), (72.0 + BESIDE).ceil());
        assert_eq!(wide("a longer title", &["1"]), (14.0 * 7.2 + ARROW + BESIDE).ceil());
        assert_eq!(wide("", &["日本語日本語"]), (12.0 * 7.2 + BESIDE).ceil());
        assert!(is_cut("12345", 5.0 * 7.2 + 16.0) && !is_cut("12345", 5.0 * 7.2 + 17.5));
        assert_eq!(wide("", &["x".repeat(100_000).as_str()]), USUAL);
    }
}
