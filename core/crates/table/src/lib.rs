//! A file of rows, of any size: CSV, TSV and JSON Lines.
//!
//! [`Table::open`] looks at its beginning and gives a table with what rows
//! there are, and a [`Scan`]: run on a thread of its own, it goes through the
//! rest, and the table grows meanwhile. What is kept of the file is where every
//! 256th row begins. [`Table::rows`] reads a few from there each time somebody
//! looks at them, so a file of some gigabytes takes some megabytes.
//!
//! The rows are the file's as they are written: the first of a separated text
//! has the columns' names, a row may be short, and nothing is taken for a
//! number but to sort by it.
//!
//! No row is too long and no cell: what is made of one has [`Limits`].

mod cells;
mod copy;
mod index;
mod lines;
mod order;
mod read;
mod source;

use std::fmt;
use std::io;
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use overterm_text::{Encoding, MAX_BYTES};

use cells::{Cells, Step};
use copy::Copy;
pub use copy::Format;
use index::{Index, Shared};
pub use index::{Scan, Written};
use order::Key;
pub use read::{Limits, Row};
pub use source::Source;

/// More are not shown, as no sheet shows more.
pub const COLUMNS: usize = 16_384;

/// More rows aren't sorted: what they are sorted by has to be in memory.
pub const SORTED: u64 = 2_000_000;

/// More isn't copied.
pub const COPIED: usize = 64 << 20;

/// What of a file decides how it is written, and what is there at once.
const HEAD: usize = 256 << 10;

/// Why there are no rows. What it says is for the person.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    Io(io::Error),
    /// Neither text nor rows.
    Binary,
    /// In UTF-16, which is read whole.
    TooLarge(u64),
    TooManyToSort,
    TooMuchToCopy,
    /// Nobody waits for it any more.
    Stopped,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "The file can't be read: {error}."),
            Self::Binary => f.write_str("This file isn't text."),
            Self::TooLarge(bytes) => {
                let megabytes = bytes.div_ceil(1 << 20);
                write!(f, "A file in UTF-16 is shown up to 256 MB, and this one has {megabytes}.")
            }
            Self::TooManyToSort => f.write_str("More than 2,000,000 rows aren't sorted."),
            Self::TooMuchToCopy => f.write_str("That is more than can be copied at once (64 MB)."),
            Self::Stopped => f.write_str("Stopped."),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl Written {
    /// By a name's extension, in small letters.
    pub fn of_extension(extension: &str) -> Option<Self> {
        match extension {
            "csv" => Some(Self::Separated(b',')),
            "tsv" | "tab" => Some(Self::Separated(b'\t')),
            "jsonl" | "ndjson" => Some(Self::Objects),
            _ => None,
        }
    }

    /// A `.csv` without a comma in its first row, and with semicolons there,
    /// is what a sheet writes where a comma is the decimal point.
    fn settled(self, head: &[u8]) -> Self {
        if self != Self::Separated(b',') {
            return self;
        }
        let has = |separator| {
            let (mut cells, mut rest) = (Cells::new(separator), head);
            while !rest.is_empty() {
                let (count, step) = cells.take(rest);
                rest = &rest[count..];
                match step {
                    Step::Cell => return true,
                    Step::Row(_) => return false,
                    _ => {}
                }
            }
            false
        };
        let other = b",;\t".iter().copied().find(|separator| has(*separator));
        Self::Separated(other.unwrap_or(b','))
    }
}

/// What a table has, as far as it was gone through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The names' own is not one of them.
    pub rows: u64,
    pub columns: usize,
    pub has_more_columns: bool,
    /// Lines of JSON Lines that are no object, and no row.
    pub strange: u64,
    /// Not all of it is UTF-8: each byte is shown as a character. It may turn
    /// out late, and rows read before then are to be read again.
    pub is_latin1: bool,
    pub is_done: bool,
    /// Why no more could be read than this.
    pub failed: Option<String>,
}

#[derive(Debug)]
pub struct Table {
    shared: Arc<Shared>,
}

/// Its scan needn't go on.
impl Drop for Table {
    fn drop(&mut self) {
        self.shared.is_unwanted.store(true, Ordering::Relaxed);
    }
}

impl Table {
    /// On a thread that may wait.
    pub fn open(source: Source, written: Written) -> Result<(Self, Scan), Error> {
        let (source, head) = match source {
            Source::File(path) => begin(&path)?,
            Source::Text(_) => {
                let mut head = Vec::new();
                let mut pieces = source.from(0, HEAD)?;
                while head.len() < HEAD {
                    match pieces.next()?.1 {
                        [] => break,
                        piece => head.extend_from_slice(piece),
                    }
                }
                (source, head)
            }
        };
        let start = if head.starts_with(MARK) { MARK.len() } else { 0 };
        let written = written.settled(&head[start..]);
        let (index, is_unwanted) = (RwLock::new(Index::default()), AtomicBool::new(false));
        let shared = Arc::new(Shared { source, written, index, is_unwanted });
        let mut scan = Scan::new(Arc::clone(&shared), start as u64);
        scan.step(HEAD);
        Ok((Self { shared }, scan))
    }

    pub fn written(&self) -> Written {
        self.shared.written
    }

    /// The names have a row of their own.
    fn first(&self) -> u64 {
        u64::from(self.shared.written != Written::Objects)
    }

    pub fn state(&self) -> State {
        let index = self.shared.index();
        State {
            rows: index.rows.saturating_sub(self.first()),
            columns: index.columns,
            has_more_columns: index.has_more_columns,
            strange: index.strange,
            is_latin1: index.is_latin1,
            is_done: index.is_done,
            failed: index.failed.clone(),
        }
    }

    /// Each column's name, empty for one that the first row doesn't have.
    /// Reads the file.
    pub fn titles(&self) -> Result<Vec<String>, Error> {
        if self.shared.written == Written::Objects {
            let names = Arc::clone(&self.shared.index().names);
            return Ok(names.list.iter().map(|name| (**name).to_owned()).collect());
        }
        let mut titles = Vec::new();
        read::each(&self.shared, 0..1, Limits::SHOWN, |_, row| {
            titles = (0..COLUMNS).map_while(|at| row.cell(at).map(str::to_owned)).collect();
            false
        })?;
        titles.resize(titles.len().max(self.shared.index().columns), String::new());
        Ok(titles)
    }

    /// Fewer than asked for where the table ends, or isn't gone through yet.
    pub fn rows(&self, range: Range<u64>, limits: Limits) -> Result<Vec<Row>, Error> {
        let mut rows = Vec::new();
        self.each(range, limits, |_, row| {
            rows.push(row);
            true
        })?;
        Ok(rows)
    }

    fn each(
        &self,
        range: Range<u64>,
        limits: Limits,
        told: impl FnMut(u64, Row) -> bool,
    ) -> Result<(), Error> {
        let first = self.first();
        let range = range.start.saturating_add(first)..range.end.saturating_add(first);
        Ok(read::each(&self.shared, range, limits, told)?)
    }

    /// Of the rows with these numbers.
    pub fn picked(&self, numbers: &[u32], limits: Limits) -> Result<Vec<Row>, Error> {
        let mut rows = Vec::with_capacity(numbers.len());
        for number in numbers {
            let number = u64::from(*number);
            rows.append(&mut self.rows(number..number + 1, limits)?);
        }
        Ok(rows)
    }

    /// The rows' numbers in the order of a column. Goes through all of the
    /// file, as long as it `is_wanted`.
    pub fn sorted(
        &self,
        column: usize,
        is_descending: bool,
        is_wanted: impl Fn() -> bool,
    ) -> Result<Vec<u32>, Error> {
        let count = self.state().rows;
        if count > SORTED {
            return Err(Error::TooManyToSort);
        }
        let mut keys = Vec::with_capacity(count as usize);
        let limits = Limits { cell: 256, ..Limits::SHOWN };
        self.each(0..count, limits, |_, row| {
            keys.push(Key::of(row.cell(column)));
            is_wanted()
        })?;
        if !is_wanted() {
            return Err(Error::Stopped);
        }
        let mut order: Vec<u32> = (0..keys.len() as u32).collect();
        order.sort_by(|a, b| keys[*a as usize].order(&keys[*b as usize], is_descending));
        Ok(order)
    }

    /// The rows of `ranges` as text; places in `order` where that is given.
    /// `name`: the table's, for [`Format::Insert`].
    pub fn copied(
        &self,
        ranges: &[Range<u64>],
        order: Option<&[u32]>,
        format: Format,
        name: &str,
        has_titles: bool,
    ) -> Result<String, Error> {
        let mut copy = Copy::new(format, &self.titles()?, name, has_titles);
        let limits = Limits { cell: COPIED, row: COPIED as u64 };
        let mut is_too_much = false;
        for range in ranges {
            let mut one = |_, row: Row| {
                copy.row(&row);
                is_too_much = row.is_cut || copy.text.len() > COPIED;
                !is_too_much
            };
            match order {
                None => self.each(range.clone(), limits, &mut one)?,
                Some(order) => {
                    let places = range.start as usize..(range.end as usize).min(order.len());
                    for number in order.get(places).unwrap_or_default() {
                        let number = u64::from(*number);
                        self.each(number..number + 1, limits, &mut one)?;
                    }
                }
            }
            if is_too_much {
                return Err(Error::TooMuchToCopy);
            }
        }
        Ok(copy.done())
    }

    /// One cell, whole.
    pub fn value(&self, row: u64, column: usize) -> Result<Option<String>, Error> {
        let limits = Limits { cell: COPIED + 1, row: COPIED as u64 };
        let mut value = None;
        self.each(row..row + 1, limits, |_, row| {
            value = row.cell(column).map(str::to_owned);
            false
        })?;
        match value {
            Some(value) if value.len() > COPIED => Err(Error::TooMuchToCopy),
            value => Ok(value),
        }
    }
}

/// UTF-8's own, before the text.
const MARK: &[u8] = b"\xEF\xBB\xBF";

/// The file's first bytes; one in UTF-16 whole, as a text.
fn begin(path: &Path) -> Result<(Source, Vec<u8>), Error> {
    let source = Source::File(path.to_owned());
    // A pipe would have us wait for it.
    let about = std::fs::metadata(path)?;
    if !about.is_file() {
        return Err(Error::Binary);
    }
    let head = source.from(0, HEAD)?.next()?.1.to_vec();
    if head.starts_with(b"\xFF\xFE") || head.starts_with(b"\xFE\xFF") {
        if about.len() > MAX_BYTES {
            return Err(Error::TooLarge(about.len()));
        }
        let (text, _) = Encoding::decode(std::fs::read(path)?).ok_or(Error::Binary)?;
        let head = text.chunk(0).0.as_bytes().to_vec();
        return Ok((Source::Text(text), head));
    }
    if head.iter().take(8192).any(|byte| *byte == 0) {
        return Err(Error::Binary);
    }
    Ok((source, head))
}
