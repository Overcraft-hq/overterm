//! A separated text taken apart: RFC 4180, and what people write besides.
//!
//! A quote opens a cell only where nothing of it was written yet, and what
//! comes after the closing one belongs to it too; a quote anywhere else is a
//! letter. A line break ends a row, be it `\n`, `\r` or both, unless it is
//! within quotes. An empty line is no row.

use memchr::{memchr, memchr3};

/// What the bytes that [`Cells::take`] took are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// The cell's own text, all of them.
    Text,
    /// A quote that is not shown.
    Nothing,
    /// The cell ends.
    Cell,
    /// The row ends, and its last cell: it had so many.
    Row(usize),
    /// A line ends that nothing was in.
    Blank,
}

#[derive(Debug, Clone)]
pub(crate) struct Cells {
    separator: u8,
    place: Place,
    /// Nothing of the cell's own was seen yet.
    is_empty: bool,
    /// How many of the row's cells have ended.
    ended: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Plain,
    Quoted,
    /// After a quote within quotes: the closing one, or the first of two.
    Quote,
}

impl Cells {
    /// At the beginning of a row.
    pub fn new(separator: u8) -> Self {
        Self { separator, place: Place::Plain, is_empty: true, ended: 0 }
    }

    /// Takes the next of `bytes`, at least one, wherever they are cut.
    pub fn take(&mut self, bytes: &[u8]) -> (usize, Step) {
        let first = bytes[0];
        match self.place {
            Place::Quoted => match memchr(b'"', bytes) {
                Some(0) => {
                    self.place = Place::Quote;
                    (1, Step::Nothing)
                }
                end => self.text(end.unwrap_or(bytes.len())),
            },
            Place::Quote if first == b'"' => {
                self.place = Place::Quoted;
                self.text(1)
            }
            Place::Quote => {
                self.place = Place::Plain;
                self.take(bytes)
            }
            Place::Plain if first == b'"' && self.is_empty => {
                self.place = Place::Quoted;
                (1, Step::Nothing)
            }
            Place::Plain if first == self.separator => {
                self.is_empty = true;
                self.ended += 1;
                (1, Step::Cell)
            }
            Place::Plain if matches!(first, b'\n' | b'\r') => {
                let row = self.count();
                *self = Self::new(self.separator);
                (1, row.map_or(Step::Blank, Step::Row))
            }
            Place::Plain => {
                let end = memchr3(self.separator, b'\n', b'\r', &bytes[1..]);
                self.text(end.map_or(bytes.len(), |end| end + 1))
            }
        }
    }

    fn text(&mut self, count: usize) -> (usize, Step) {
        self.is_empty = false;
        (count, Step::Text)
    }

    /// How many cells the row has, should it end here. None: nothing is in it.
    pub fn count(&self) -> Option<usize> {
        (self.ended > 0 || !self.is_empty).then_some(self.ended + 1)
    }
}
