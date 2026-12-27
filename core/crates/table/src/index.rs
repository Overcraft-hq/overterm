//! Where the rows are. A scan goes through the source once, on a thread of its
//! own, and notes every so often where a row begins: from the note before it,
//! a row is found by reading a little. The notes on 100 million rows have
//! 6 MB, and nothing else of the source is kept.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use memchr::memchr2;

use crate::cells::{Cells, Step};
use crate::source::{Pieces, Source};
use crate::{COLUMNS, lines};

/// A row is noted when so many came since the last note, or so many bytes.
const ROWS: u64 = 256;
pub(crate) const BYTES: u64 = 64 << 10;

/// What a scan reads at once, and tells of at once.
const PIECE: usize = 1 << 20;

/// A key that is longer is no column.
const NAME: usize = 1000;

/// How the rows are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// Cells with this between them; the first row has their names.
    Separated(u8),
    /// JSON Lines.
    Objects,
}

/// The beginning of row `row`, or of empty lines before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark {
    row: u64,
    at: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Index {
    marks: Vec<Mark>,
    /// Those that ended, the names' own among them.
    pub rows: u64,
    pub columns: usize,
    /// There are more columns than are shown.
    pub has_more_columns: bool,
    pub names: Arc<Names>,
    /// Lines that are no object.
    pub strange: u64,
    /// Not all of it is UTF-8.
    pub is_latin1: bool,
    pub is_done: bool,
    /// Why no more could be read.
    pub failed: Option<String>,
}

impl Index {
    /// The last note at or before the row.
    pub fn before(&self, row: u64) -> Option<(u64, u64)> {
        let after = self.marks.partition_point(|mark| mark.row <= row);
        self.marks[..after].last().map(|mark| (mark.row, mark.at))
    }

    /// Where exactly this row begins, if that was noted.
    pub fn exactly(&self, row: u64) -> Option<u64> {
        self.before(row).filter(|mark| mark.0 == row).map(|mark| mark.1)
    }
}

/// The keys of objects, each a column.
#[derive(Debug, Clone, Default)]
pub(crate) struct Names {
    pub list: Vec<Arc<str>>,
    places: HashMap<Arc<str>, usize>,
}

impl Names {
    pub fn place(&self, name: &str) -> Option<usize> {
        self.places.get(name).copied()
    }

    fn add(&mut self, name: &str) {
        let name: Arc<str> = name.into();
        self.places.insert(Arc::clone(&name), self.list.len());
        self.list.push(name);
    }
}

/// What a table and its scan have in common.
#[derive(Debug)]
pub(crate) struct Shared {
    pub source: Source,
    pub written: Written,
    pub index: RwLock<Index>,
    pub is_unwanted: AtomicBool,
}

impl Shared {
    pub fn index(&self) -> RwLockReadGuard<'_, Index> {
        self.index.read().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The rest of the way through a table: to be run on a thread that may take
/// its time. It stops when the table is dropped.
#[derive(Debug)]
pub struct Scan {
    shared: Arc<Shared>,
    at: u64,
    rows: Rows,
    /// The last bytes read, where they are the beginning of a character.
    character: Vec<u8>,
    found: Found,
    is_done: bool,
}

#[derive(Debug)]
enum Rows {
    Cells(Cells),
    Lines(Line),
}

#[derive(Debug, Default)]
struct Line {
    /// What was read of it before.
    held: Vec<u8>,
    is_too_long: bool,
    names: Names,
}

/// What the table doesn't know yet.
#[derive(Debug, Default)]
struct Found {
    marks: Vec<Mark>,
    last: Option<Mark>,
    rows: u64,
    columns: usize,
    strange: u64,
    is_latin1: bool,
    has_more_columns: bool,
}

impl Found {
    /// A row may begin here.
    fn begins(&mut self, at: u64) {
        let mark = Mark { row: self.rows, at };
        let is_far = |last: Mark| mark.row - last.row >= ROWS || at - last.at >= BYTES;
        if self.last.is_none_or(is_far) {
            self.marks.push(mark);
            self.last = Some(mark);
        }
    }

    fn ends(&mut self, columns: usize, next: u64) {
        self.rows += 1;
        self.has_more_columns |= columns > COLUMNS;
        self.columns = self.columns.max(columns.min(COLUMNS));
        self.begins(next);
    }
}

impl Scan {
    pub(crate) fn new(shared: Arc<Shared>, start: u64) -> Self {
        let rows = match shared.written {
            Written::Separated(separator) => Rows::Cells(Cells::new(separator)),
            Written::Objects => Rows::Lines(Line::default()),
        };
        let mut found = Found::default();
        found.begins(start);
        Self { shared, at: start, rows, character: Vec::new(), found, is_done: false }
    }

    /// Goes on to the end, or until nobody wants the table any more.
    pub fn run(mut self) {
        while self.step(PIECE) {}
    }

    /// So much of it. Whether there is more.
    pub(crate) fn step(&mut self, bytes: usize) -> bool {
        if self.is_done || self.shared.is_unwanted.load(Ordering::Relaxed) {
            return false;
        }
        let shared = Arc::clone(&self.shared);
        let read = shared
            .source
            .from(self.at, bytes.min(PIECE))
            .and_then(|mut pieces| self.go_through(&mut pieces, bytes as u64));
        let failed;
        (self.is_done, failed) = match read {
            Ok(is_done) => (is_done, None),
            Err(error) => (true, Some(error.to_string())),
        };
        self.tell(failed);
        !self.is_done
    }

    /// Whether that was the end.
    fn go_through(&mut self, pieces: &mut Pieces, bytes: u64) -> io::Result<bool> {
        let until = self.at + bytes;
        while self.at < until {
            let (at, piece) = pieces.next()?;
            if piece.is_empty() {
                self.end();
                return Ok(true);
            }
            match &mut self.rows {
                Rows::Cells(cells) => {
                    if !self.found.is_latin1 {
                        self.found.is_latin1 = !goes_on_as_utf8(&mut self.character, piece);
                    }
                    let mut rest = piece;
                    while !rest.is_empty() {
                        let (count, step) = cells.take(rest);
                        rest = &rest[count..];
                        if let Step::Row(columns) = step {
                            let next = at + (piece.len() - rest.len()) as u64;
                            self.found.ends(columns, next);
                        }
                    }
                }
                Rows::Lines(line) => {
                    let mut from = 0;
                    while let Some(end) = memchr2(b'\n', b'\r', &piece[from..]) {
                        let next = at + (from + end + 1) as u64;
                        line.ends(&piece[from..from + end], next, &mut self.found);
                        from += end + 1;
                    }
                    line.goes_on(&piece[from..]);
                }
            }
            self.at = at + piece.len() as u64;
        }
        Ok(false)
    }

    /// The last row, where no line break ends it.
    fn end(&mut self) {
        match &mut self.rows {
            Rows::Cells(cells) => {
                self.found.is_latin1 |= !self.character.is_empty();
                if let Some(columns) = cells.count() {
                    self.found.ends(columns, self.at);
                }
            }
            Rows::Lines(line) => line.ends(&[], self.at, &mut self.found),
        }
    }

    fn tell(&mut self, failed: Option<String>) {
        let mut index = self.shared.index.write().unwrap_or_else(PoisonError::into_inner);
        let found = &mut self.found;
        index.marks.append(&mut found.marks);
        index.rows = found.rows;
        index.columns = found.columns;
        index.has_more_columns = found.has_more_columns;
        index.strange = found.strange;
        index.is_latin1 = found.is_latin1;
        if let Rows::Lines(line) = &self.rows
            && line.names.list.len() > index.names.list.len()
        {
            index.names = Arc::new(line.names.clone());
        }
        index.is_done = self.is_done;
        index.failed = failed;
    }
}

impl Line {
    fn goes_on(&mut self, more: &[u8]) {
        if self.held.len() + more.len() > lines::LINE {
            (self.is_too_long, self.held) = (true, Vec::new());
        }
        if !self.is_too_long {
            self.held.extend_from_slice(more);
        }
    }

    fn ends(&mut self, more: &[u8], next: u64, found: &mut Found) {
        let whole = if self.held.is_empty() && !self.is_too_long {
            more
        } else {
            self.goes_on(more);
            &self.held
        };
        if !whole.trim_ascii().is_empty() || self.is_too_long {
            let names = &mut self.names;
            let is_object = !self.is_too_long
                && lines::keys(whole, |key| {
                    if names.place(key).is_none() {
                        if names.list.len() < COLUMNS && key.len() <= NAME {
                            names.add(key);
                        } else {
                            found.has_more_columns = true;
                        }
                    }
                });
            match is_object {
                true => found.ends(names.list.len(), next),
                false => found.strange += 1,
            }
        }
        self.held.clear();
        self.is_too_long = false;
    }
}

/// Whether what was read is UTF-8 up to here, `character` being the bytes at
/// the end of the piece before that were only the beginning of one.
fn goes_on_as_utf8(character: &mut Vec<u8>, mut piece: &[u8]) -> bool {
    while !character.is_empty() && !piece.is_empty() {
        character.push(piece[0]);
        piece = &piece[1..];
        match std::str::from_utf8(character) {
            Ok(_) => character.clear(),
            Err(error) if error.error_len().is_some() => return false,
            Err(_) => {}
        }
    }
    match std::str::from_utf8(piece) {
        Ok(_) => true,
        Err(error) if error.error_len().is_some() => false,
        Err(error) => {
            character.extend_from_slice(&piece[error.valid_up_to()..]);
            true
        }
    }
}
