//! A few rows, read from the source as they are looked at.

use std::io;
use std::ops::Range;
use std::sync::Arc;

use memchr::memchr2;

use crate::cells::{Cells, Step};
use crate::index::{BYTES, Names, Shared, Written};
use crate::{COLUMNS, lines};

/// How much of a row is made. What is longer is cut, and the row says so.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Bytes of a cell.
    pub cell: usize,
    /// Bytes of a row, as it is written.
    pub row: u64,
}

impl Limits {
    /// For the screen: a page of the longest rows is still read at once.
    pub const SHOWN: Self = Self { cell: 1000, row: 256 << 10 };
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    text: String,
    cells: Vec<Option<(u32, u32)>>,
    /// The row has more than was made of it.
    pub is_cut: bool,
}

impl Row {
    /// None where the row has no such cell, or null.
    pub fn cell(&self, column: usize) -> Option<&str> {
        let (from, to) = (*self.cells.get(column)?)?;
        self.text.get(from as usize..to as usize)
    }

    /// What it takes of memory.
    pub fn bytes(&self) -> usize {
        self.text.capacity() + self.cells.capacity() * size_of::<Option<(u32, u32)>>()
    }

    fn set(&mut self, column: usize, text: &str) {
        let Ok(end) = u32::try_from(self.text.len() + text.len()) else {
            self.is_cut = true;
            return;
        };
        if self.cells.len() <= column {
            self.cells.resize(column + 1, None);
        }
        self.cells[column] = Some((self.text.len() as u32, end));
        self.text.push_str(text);
    }
}

/// `text`, or as much of it as has `most` bytes.
fn cut(text: &str, most: usize) -> &str {
    &text[..text.floor_char_boundary(most.min(text.len()))]
}

/// Tells of the rows of `range` one after another, the names' own row being
/// one, until `told` says that it is enough.
pub(crate) fn each(
    shared: &Shared,
    range: Range<u64>,
    limits: Limits,
    told: impl FnMut(u64, Row) -> bool,
) -> io::Result<()> {
    let (mark, names, is_latin1) = {
        let index = shared.index();
        (index.before(range.start), Arc::clone(&index.names), index.is_latin1)
    };
    let Some((row, at)) = mark.filter(|_| !range.is_empty()) else { return Ok(()) };
    let reading = Reading { range, row, at, limits, told };
    match shared.written {
        Written::Separated(separator) => reading.cells(shared, separator, is_latin1),
        Written::Objects => reading.lines(shared, &names),
    }
}

struct Reading<F> {
    range: Range<u64>,
    /// The one that begins at `at`.
    row: u64,
    at: u64,
    limits: Limits,
    told: F,
}

impl<F: FnMut(u64, Row) -> bool> Reading<F> {
    /// Whether there is another to come.
    fn tell(&mut self, row: Row) -> bool {
        let goes_on = self.row < self.range.start || (self.told)(self.row, row);
        self.row += 1;
        goes_on && self.row < self.range.end
    }

    fn cells(mut self, shared: &Shared, separator: u8, is_latin1: bool) -> io::Result<()> {
        let mut pieces = shared.source.from(self.at, BYTES as usize)?;
        let mut cells = Cells::new(separator);
        let mut making = Making::new(self.limits.cell, is_latin1);
        let mut taken = 0;
        'pieces: loop {
            let (_, piece) = pieces.next()?;
            if piece.is_empty() {
                if cells.count().is_some() {
                    self.tell(making.row());
                }
                return Ok(());
            }
            let mut rest = piece;
            while !rest.is_empty() {
                let (count, step) = cells.take(rest);
                let bytes;
                (bytes, rest) = rest.split_at(count);
                taken += count as u64;
                match step {
                    Step::Nothing => {}
                    Step::Blank => taken = 0,
                    Step::Row(_) => {
                        taken = 0;
                        if !self.tell(making.row()) {
                            return Ok(());
                        }
                    }
                    // Of those before the first that is wanted nothing is made.
                    _ if self.row < self.range.start => {}
                    Step::Text => making.text(bytes),
                    Step::Cell => making.cell(),
                }
                if taken > self.limits.row && self.row >= self.range.start {
                    // One this long has a note after it, unless it is the last.
                    making.is_cut = true;
                    if !self.tell(making.row()) {
                        return Ok(());
                    }
                    let Some(at) = shared.index().exactly(self.row) else { return Ok(()) };
                    pieces.go_to(at)?;
                    (cells, taken) = (Cells::new(separator), 0);
                    continue 'pieces;
                }
            }
        }
    }

    fn lines(mut self, shared: &Shared, names: &Names) -> io::Result<()> {
        let mut pieces = shared.source.from(self.at, BYTES as usize)?;
        let (mut held, mut is_too_long) = (Vec::new(), false);
        loop {
            let (_, piece) = pieces.next()?;
            let mut rest = piece;
            loop {
                let end = memchr2(b'\n', b'\r', rest);
                let more = &rest[..end.unwrap_or(rest.len())];
                if held.len() + more.len() > lines::LINE {
                    (is_too_long, held) = (true, Vec::new());
                }
                if !is_too_long {
                    held.extend_from_slice(more);
                }
                if end.is_none() && !piece.is_empty() {
                    break;
                }
                if let Some(row) = self.line(&held, names).filter(|_| !is_too_long)
                    && !self.tell(row)
                {
                    return Ok(());
                }
                held.clear();
                is_too_long = false;
                let Some(end) = end else { return Ok(()) };
                rest = &rest[end + 1..];
            }
        }
    }

    /// None for what is no row.
    fn line(&self, line: &[u8], names: &Names) -> Option<Row> {
        if self.row < self.range.start {
            return lines::keys(line, |_| ()).then(Row::default);
        }
        let mut row = Row::default();
        let is_object = lines::values(line, |key, value| {
            // The last of a key that is there twice, as everywhere in JSON.
            let Some(column) = names.place(key) else { return };
            match value {
                Some(value) => row.set(column, cut(&value, self.limits.cell)),
                None => {
                    if let Some(cell) = row.cells.get_mut(column) {
                        *cell = None;
                    }
                }
            }
        });
        is_object.then_some(row)
    }
}

/// A row being made from its bytes.
struct Making {
    row: Row,
    cell: Vec<u8>,
    most: usize,
    is_latin1: bool,
    is_cut: bool,
}

impl Making {
    fn new(most: usize, is_latin1: bool) -> Self {
        Self { row: Row::default(), cell: Vec::new(), most, is_latin1, is_cut: false }
    }

    fn text(&mut self, bytes: &[u8]) {
        let room = self.most.saturating_sub(self.cell.len());
        self.cell.extend_from_slice(&bytes[..bytes.len().min(room)]);
    }

    fn cell(&mut self) {
        let column = self.row.cells.len();
        if column >= COLUMNS {
            self.is_cut = true;
        } else if self.is_latin1 {
            let text: String = self.cell.iter().copied().map(char::from).collect();
            self.row.set(column, &text);
        } else {
            let text = match std::str::from_utf8(&self.cell) {
                Ok(text) => text.into(),
                // Cut within a character.
                Err(error) if error.error_len().is_none() => {
                    String::from_utf8_lossy(&self.cell[..error.valid_up_to()])
                }
                // Another file by now; it will be read again.
                Err(_) => String::from_utf8_lossy(&self.cell),
            };
            self.row.set(column, &text);
        }
        self.cell.clear();
    }

    fn row(&mut self) -> Row {
        self.cell();
        let mut row = std::mem::take(&mut self.row);
        row.is_cut |= std::mem::take(&mut self.is_cut);
        row
    }
}
