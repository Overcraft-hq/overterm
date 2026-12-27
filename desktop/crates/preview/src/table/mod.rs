//! A file of rows as a table: CSV, TSV and JSON Lines.

mod chosen;
mod columns;
mod pages;
mod place;
mod view;

use std::sync::Arc;

use overterm_table::{Limits, Row, Scan, Source, Table, Written};

#[cfg(test)]
pub(crate) use view::Seen;
pub(crate) use view::TableView;

/// A table that can be shown at once, with what its columns are as wide as.
pub(crate) struct Opened {
    pub table: Arc<Table>,
    pub titles: Vec<String>,
    pub first: Vec<Row>,
    /// Of the file, or of the text.
    pub bytes: u64,
}

/// As many rows as decide how wide a column is.
const FIRST: u64 = 200;

impl Opened {
    /// On a thread that may wait. The scan is to be run after it was shown.
    pub fn of(source: Source, written: Written) -> Result<(Self, Scan), String> {
        let bytes = match &source {
            Source::File(path) => std::fs::metadata(path).map_or(0, |about| about.len()),
            Source::Text(text) => text.len() as u64,
        };
        let read = || {
            let (table, scan) = Table::open(source, written)?;
            let titles = table.titles()?;
            let first = table.rows(0..FIRST, Limits::SHOWN)?;
            Ok((Self { table: Arc::new(table), titles, first, bytes }, scan))
        };
        read().map_err(|error: overterm_table::Error| error.to_string())
    }
}
