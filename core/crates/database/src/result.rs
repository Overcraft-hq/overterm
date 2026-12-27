//! What a statement gave back, the one shape every engine's driver answers in:
//! columns and rows as text — the grid, the exports and completion read only
//! this — or what it did. Swift's `QueryResult` and `DatabaseError`.

use std::fmt;
use std::ops::Range;
use std::time::Duration;

/// A statement's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QueryResult {
    pub columns: Vec<String>,
    /// Each column's type as the database names it (int4, VARCHAR, STRING…).
    pub types: Vec<String>,
    /// `None` is NULL.
    pub rows: Vec<Vec<Option<String>>>,
    /// The database had more rows than were fetched (the row limit).
    pub truncated: bool,
    /// Rows a statement changed, when the database says.
    pub affected: Option<u64>,
    /// What it said besides: "Done", BigQuery's bytes processed…
    pub message: Option<String>,
    pub duration: Duration,
}

impl QueryResult {
    /// A message alone: a statement that gave no rows.
    pub fn said(message: impl Into<String>) -> QueryResult {
        QueryResult { message: Some(message.into()), ..QueryResult::default() }
    }

    /// Rows under `columns` of no known type, the first `limit` kept.
    pub fn table(columns: &[&str], rows: Vec<Vec<Option<String>>>, limit: usize) -> QueryResult {
        let truncated = rows.len() > limit;
        QueryResult {
            columns: columns.iter().map(|it| (*it).to_string()).collect(),
            types: columns.iter().map(|_| String::new()).collect(),
            rows: rows.into_iter().take(limit).collect(),
            truncated,
            ..QueryResult::default()
        }
    }

    pub fn has_rows(&self) -> bool {
        !self.columns.is_empty()
    }
}

/// Why a statement or a connection failed, in words a person reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DatabaseError {
    NotConnected,
    /// A read-only connection refused it before sending: its verb.
    ReadOnly(String),
    /// What the server or the driver said; where in the statement, when the
    /// server says (UTF-16 units).
    Failed(String, Option<Range<usize>>),
}

impl DatabaseError {
    pub fn failed(message: impl Into<String>) -> DatabaseError {
        DatabaseError::Failed(message.into(), None)
    }

    /// A read-only connection whose server refused to make it so.
    pub fn not_made_read_only(words: &str) -> DatabaseError {
        DatabaseError::failed(format!(
            "Not connected: this connection is marked read-only, and the server refused to make it so — {words}"
        ))
    }
}

impl fmt::Display for DatabaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DatabaseError::NotConnected => f.write_str("Not connected."),
            DatabaseError::ReadOnly(verb) => {
                write!(
                    f,
                    "This connection only reads: {} was not sent.",
                    if verb.is_empty() { "the statement" } else { verb }
                )
            }
            DatabaseError::Failed(message, _) => f.write_str(message),
        }
    }
}

impl std::error::Error for DatabaseError {}
