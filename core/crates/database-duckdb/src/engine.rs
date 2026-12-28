//! DuckDB itself, through [`crate::ffi`]: a database opened, its connection,
//! and a statement run with every value read as text. The one module that
//! calls C; each block says why it is sound.

use std::ffi::{CStr, CString, c_char};
use std::path::Path;
use std::ptr;
use std::sync::OnceLock;

use overterm_database::editing::EditStatement;
use overterm_database::error_place;
use overterm_database::result::{DatabaseError, QueryResult};

use crate::ffi;
use crate::ops;

/// The library's version, as it says it: `v2.0.1`.
pub fn version() -> String {
    // SAFETY: a static NUL-terminated string the library owns.
    unsafe { copied(ffi::duckdb_library_version()) }.unwrap_or_default()
}

/// A string DuckDB owns, copied; `None` for a null pointer.
///
/// # Safety
/// `text` is null or a NUL-terminated string valid for the call.
unsafe fn copied(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: the caller's promise.
    Some(unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned())
}

/// A string DuckDB made for the caller, copied and freed.
///
/// # Safety
/// `text` is null or a NUL-terminated string from DuckDB's allocator, not used
/// again after this.
unsafe fn taken(text: *mut c_char) -> Option<String> {
    // SAFETY: the caller's promise.
    let copy = unsafe { copied(text) };
    if !text.is_null() {
        // SAFETY: DuckDB allocated it, and it is freed once, here.
        unsafe { ffi::duckdb_free(text.cast()) };
    }
    copy
}

fn c_string(text: &str, what: &str) -> Result<CString, DatabaseError> {
    CString::new(text).map_err(|_| DatabaseError::failed(format!("The {what} holds a NUL.")))
}

/// The app's databases by file: one instance each, however many connections
/// open it. DuckDB's lock is fcntl's, the process's — a second open of the
/// file here would not be refused, and closing it would drop the first one's
/// lock. The cache hands every connection to a file the same database, and
/// refuses one with other settings (read-only beside writable).
struct Cache(ffi::InstanceCache);
// SAFETY: DuckDB's instance cache is made to be shared: it locks itself.
unsafe impl Send for Cache {}
// SAFETY: as above.
unsafe impl Sync for Cache {}

fn cache() -> ffi::InstanceCache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    // SAFETY: no arguments; the cache lives as long as the process.
    CACHE.get_or_init(|| Cache(unsafe { ffi::duckdb_create_instance_cache() })).0
}

/// A configuration, destroyed however its use ends.
struct Config(ffi::Config);
impl Drop for Config {
    fn drop(&mut self) {
        // SAFETY: made by `duckdb_create_config` and destroyed once, here.
        unsafe { ffi::duckdb_destroy_config(&mut self.0) };
    }
}

/// A database and the one connection to it the driver uses.
pub struct Open {
    database: ffi::Database,
    connection: ffi::Connection,
}

// SAFETY: a DuckDB connection may be used from any thread, one call at a time;
// the driver keeps its calls apart with a lock of its own.
unsafe impl Send for Open {}
// SAFETY: the one call made through a shared reference without that lock is
// `duckdb_interrupt`, which DuckDB makes for another thread to call while a
// statement runs.
unsafe impl Sync for Open {}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: both were opened by `open` and are closed once, here, the
        // connection first; no call holds them (the driver shares them by `Arc`).
        unsafe {
            ffi::duckdb_disconnect(&mut self.connection);
            ffi::duckdb_close(&mut self.database);
        }
    }
}

/// The file — or a database in memory — opened as Swift's driver opens it.
pub fn open(path: &Path, read_only: bool) -> Result<Open, DatabaseError> {
    let memory = path.as_os_str() == ops::MEMORY;
    if read_only && !memory && !path.exists() {
        return Err(DatabaseError::failed(format!("No file at {}.", path.display())));
    }
    let mut raw: ffi::Config = ptr::null_mut();
    // SAFETY: `raw` receives a configuration, destroyed by `Config`'s drop.
    if unsafe { ffi::duckdb_create_config(&mut raw) } != ffi::SUCCESS {
        return Err(DatabaseError::failed("DuckDB couldn't start."));
    }
    let config = Config(raw);
    // A database in memory has nothing to open read-only: DuckDB refuses it.
    for (key, value) in ops::settings(read_only && !memory) {
        let (name, option) = (c_string(key, "setting")?, c_string(value, "setting")?);
        // SAFETY: the configuration is live; both strings outlive the call.
        if unsafe { ffi::duckdb_set_config(config.0, name.as_ptr(), option.as_ptr()) }
            != ffi::SUCCESS
        {
            return Err(DatabaseError::failed(format!(
                "DuckDB refused its setting {key} = {value}."
            )));
        }
    }
    // A file's path as the cache keys it: links resolved, so two spellings of
    // one file are one database.
    let keyed = if memory { path.to_owned() } else { path.canonicalize().unwrap_or(path.into()) };
    let name = c_string(&keyed.to_string_lossy(), "file's name")?;
    let mut database: ffi::Database = ptr::null_mut();
    let mut error: *mut c_char = ptr::null_mut();
    // SAFETY: `name` and the configuration outlive the call (DuckDB copies
    // what it keeps); `database` and `error` receive what it made.
    let state = unsafe {
        if memory {
            ffi::duckdb_open_ext(name.as_ptr(), &mut database, config.0, &mut error)
        } else {
            ffi::duckdb_get_or_create_from_cache(
                cache(),
                name.as_ptr(),
                &mut database,
                config.0,
                &mut error,
            )
        }
    };
    // SAFETY: `error` is null or DuckDB's message for the caller to free.
    let said = unsafe { taken(error) };
    if state != ffi::SUCCESS || database.is_null() {
        if !database.is_null() {
            // SAFETY: opened, though refused; closed once, here.
            unsafe { ffi::duckdb_close(&mut database) };
        }
        let message = said.unwrap_or_else(|| format!("DuckDB couldn't open {}.", path.display()));
        return Err(DatabaseError::failed(ops::explain_open(&message)));
    }
    let mut connection: ffi::Connection = ptr::null_mut();
    // SAFETY: the database is open; `connection` receives its connection.
    if unsafe { ffi::duckdb_connect(database, &mut connection) } != ffi::SUCCESS
        || connection.is_null()
    {
        // SAFETY: as above; closed once, here.
        unsafe { ffi::duckdb_close(&mut database) };
        return Err(DatabaseError::failed(format!(
            "DuckDB opened {} but gave no connection to it.",
            path.display()
        )));
    }
    Ok(Open { database, connection })
}

/// A result, destroyed however its use ends.
struct Answer(ffi::QueryResult);
impl Drop for Answer {
    fn drop(&mut self) {
        // SAFETY: zeroed or filled by DuckDB, destroyed once, here; destroying
        // an unfilled (zeroed) one does nothing.
        unsafe { ffi::duckdb_destroy_result(&mut self.0) };
    }
}

/// A prepared statement, destroyed however its use ends.
struct Prepared(ffi::Prepared);
impl Drop for Prepared {
    fn drop(&mut self) {
        // SAFETY: made by `duckdb_prepare` (even a failed one, whose error it
        // holds) and destroyed once, here.
        unsafe { ffi::duckdb_destroy_prepare(&mut self.0) };
    }
}

/// A column's type as DuckDB names it: INTEGER, DECIMAL(4,2), JSON (an
/// alias), LIST… — the logical type destroyed after.
///
/// # Safety
/// `logical` is null or a logical type the caller owns, not used after.
unsafe fn type_name(mut logical: ffi::LogicalType) -> String {
    if logical.is_null() {
        return String::new();
    }
    // SAFETY: the caller's promise; the alias is DuckDB's to free.
    let name = unsafe {
        if let Some(alias) = taken(ffi::duckdb_logical_type_get_alias(logical)) {
            alias
        } else {
            let id = ffi::duckdb_get_type_id(logical);
            if id == ffi::TYPE_DECIMAL {
                format!(
                    "DECIMAL({},{})",
                    ffi::duckdb_decimal_width(logical),
                    ffi::duckdb_decimal_scale(logical)
                )
            } else {
                ops::type_name(id).to_owned()
            }
        }
    };
    // SAFETY: the caller's to destroy, once, here.
    unsafe { ffi::duckdb_destroy_logical_type(&mut logical) };
    name
}

impl Open {
    /// Stops what the connection runs, from beside it.
    pub fn interrupt(&self) {
        // SAFETY: the connection is open; DuckDB makes this call for another
        // thread.
        unsafe { ffi::duckdb_interrupt(self.connection) };
    }

    /// The statement prepared; `None` when DuckDB can't.
    fn prepared(&self, sql: &CStr) -> Option<Prepared> {
        let mut raw: ffi::Prepared = ptr::null_mut();
        // SAFETY: the connection is open, `sql` outlives the call; `raw`
        // receives a statement to destroy, even when refused.
        let state = unsafe { ffi::duckdb_prepare(self.connection, sql.as_ptr(), &mut raw) };
        let prepared = Prepared(raw);
        (state == ffi::SUCCESS && !raw.is_null()).then_some(prepared)
    }

    /// A statement's columns and their types when it is one SELECT; `None` for
    /// anything else, and for what DuckDB can't prepare alone (several
    /// statements, a syntax error — which then says itself when it runs).
    fn shape(&self, sql: &CStr) -> Option<(Vec<String>, Vec<String>)> {
        let prepared = self.prepared(sql)?;
        // SAFETY: the statement is prepared, and each column asked is one of
        // its own; the name is DuckDB's to free, the type ours to destroy.
        unsafe {
            if ffi::duckdb_prepared_statement_type(prepared.0) != ffi::STATEMENT_SELECT {
                return None;
            }
            let count = ffi::duckdb_prepared_statement_column_count(prepared.0);
            let (mut columns, mut types) = (Vec::new(), Vec::new());
            for i in 0..count {
                let name = ffi::duckdb_prepared_statement_column_name(prepared.0, i);
                columns.push(taken(name.cast_mut()).unwrap_or_default());
                types.push(type_name(ffi::duckdb_prepared_statement_column_logical_type(
                    prepared.0, i,
                )));
            }
            (!columns.is_empty()).then_some((columns, types))
        }
    }

    /// One statement, as Swift's driver runs it: a SELECT that can be a
    /// subquery runs once inside [`ops::as_text`], so a LIST, a STRUCT or a
    /// MAP reads as `duckdb` prints it and no more rows than the limit are
    /// made; one that can't (DuckDB says so preparing it), or anything else,
    /// runs as it is.
    pub fn run(&self, sql: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        let text = c_string(sql, "statement")?;
        if let Some((columns, types)) = self.shape(&text) {
            let sent = ops::as_text(sql, limit.saturating_add(1));
            if let Some(wrapped) = self.prepared(&c_string(&sent, "statement")?) {
                let mut answer = Answer(ffi::QueryResult::empty());
                // SAFETY: the statement is prepared; `answer` is ours to fill.
                if unsafe { ffi::duckdb_execute_prepared(wrapped.0, &mut answer.0) } != ffi::SUCCESS
                {
                    // What ran is the statement in a wrapper: its place there,
                    // moved back.
                    return Err(failure(&mut answer, &sent, |place| ops::unwrapped(place, sql)));
                }
                let mut result = QueryResult::default();
                // The wrapper's columns are the statement's, one for one;
                // should they not be, its own names, never a second run.
                if column_count(&mut answer) == columns.len() {
                    result.columns = columns;
                    result.types = types;
                } else {
                    result.columns = names(&mut answer);
                }
                (result.rows, result.truncated) = rows(&mut answer, limit);
                return Ok(result);
            }
        }
        let mut answer = Answer(ffi::QueryResult::empty());
        // SAFETY: the connection is open, `text` outlives the call; `answer`
        // is ours to fill.
        if unsafe { ffi::duckdb_query(self.connection, text.as_ptr(), &mut answer.0) }
            != ffi::SUCCESS
        {
            return Err(failure(&mut answer, sql, Some));
        }
        Ok(as_ran(&mut answer, limit))
    }

    /// A statement run as it is, and the rows it changed.
    fn changed(&self, sql: &str) -> Result<u64, DatabaseError> {
        let text = c_string(sql, "statement")?;
        let mut answer = Answer(ffi::QueryResult::empty());
        // SAFETY: as in `run`.
        if unsafe { ffi::duckdb_query(self.connection, text.as_ptr(), &mut answer.0) }
            != ffi::SUCCESS
        {
            return Err(failure(&mut answer, sql, Some));
        }
        // SAFETY: the result is filled.
        Ok(unsafe { ffi::duckdb_rows_changed(&mut answer.0) })
    }

    /// Statements in one transaction, each checked to change the rows it
    /// should; any failure rolls back all of them. The caller holds the
    /// connection's lock from BEGIN to COMMIT: nothing else runs between.
    pub fn transaction(&self, statements: &[EditStatement]) -> Result<(), DatabaseError> {
        self.changed("BEGIN TRANSACTION")?;
        let done = statements
            .iter()
            .enumerate()
            .try_for_each(|(index, statement)| {
                let changed = self.changed(&statement.sql)?;
                if changed != statement.expected_rows {
                    return Err(DatabaseError::failed(ops::wrong_count(
                        index,
                        changed,
                        &statement.sql,
                    )));
                }
                Ok(())
            })
            .and_then(|()| self.changed("COMMIT").map(drop));
        match done {
            Ok(()) => Ok(()),
            Err(error) => {
                let _ = self.changed("ROLLBACK");
                Err(match error {
                    DatabaseError::Failed(message, place)
                        if !message.contains("Nothing was saved") =>
                    {
                        DatabaseError::Failed(message + " — nothing was saved.", place)
                    }
                    other => other,
                })
            }
        }
    }
}

fn column_count(answer: &mut Answer) -> usize {
    // SAFETY: the result is filled.
    usize::try_from(unsafe { ffi::duckdb_column_count(&mut answer.0) }).unwrap_or(0)
}

fn names(answer: &mut Answer) -> Vec<String> {
    // SAFETY: the result is filled and each column is one of its own; the
    // names are DuckDB's, copied at once.
    (0..column_count(answer) as u64)
        .map(|c| unsafe { copied(ffi::duckdb_column_name(&mut answer.0, c)) }.unwrap_or_default())
        .collect()
}

fn types(answer: &mut Answer) -> Vec<String> {
    // SAFETY: as above; each type is ours to destroy, which `type_name` does.
    (0..column_count(answer) as u64)
        .map(|c| unsafe { type_name(ffi::duckdb_column_logical_type(&mut answer.0, c)) })
        .collect()
}

/// What DuckDB said, and where in what was sent, moved by `place` into the
/// statement as written.
fn failure(
    answer: &mut Answer,
    sent: &str,
    place: impl FnOnce(std::ops::Range<usize>) -> Option<std::ops::Range<usize>>,
) -> DatabaseError {
    // SAFETY: the result holds the error, a string DuckDB owns, copied at once.
    let message = unsafe { copied(ffi::duckdb_result_error(&mut answer.0)) }
        .unwrap_or_else(|| "DuckDB failed.".into());
    DatabaseError::Failed(
        ops::trimmed(&message),
        error_place::duckdb(&message, sent).and_then(place),
    )
}

/// The rows of a result, every value as text: at most `limit`, and whether
/// there were more.
fn rows(answer: &mut Answer, limit: usize) -> (Vec<Vec<Option<String>>>, bool) {
    let columns = column_count(answer) as u64;
    // SAFETY: the result is filled.
    let count = unsafe { ffi::duckdb_row_count(&mut answer.0) };
    let mut rows = Vec::with_capacity(usize::try_from(count).unwrap_or(0).min(limit));
    for r in 0..count {
        if rows.len() >= limit {
            return (rows, true);
        }
        let mut row = Vec::with_capacity(columns as usize);
        for c in 0..columns {
            // SAFETY: `c` and `r` are within the result; the text is DuckDB's
            // for the caller to free, which `taken` does.
            let value = unsafe {
                if ffi::duckdb_value_is_null(&mut answer.0, c, r) {
                    None
                } else if let Some(text) = taken(ffi::duckdb_value_varchar(&mut answer.0, c, r)) {
                    Some(text)
                } else {
                    // Only a statement run as it is gets here with a value the
                    // C API won't say as text (a LIST, a STRUCT): its type.
                    Some(format!(
                        "<{}>",
                        type_name(ffi::duckdb_column_logical_type(&mut answer.0, c))
                    ))
                }
            };
            row.push(value);
        }
        rows.push(row);
    }
    (rows, false)
}

/// A statement run as it is: its rows, or what it changed. DuckDB answers a
/// write with one `Count` column, a transaction's statement or an INSTALL with
/// one `Success` column and no row.
fn as_ran(answer: &mut Answer, limit: usize) -> QueryResult {
    // SAFETY: the call takes the struct by value and only reads it; the copy
    // is plain memory, never destroyed (the original is, once).
    let kind = unsafe { ffi::duckdb_result_statement_type(ptr::read(&answer.0)) };
    let names = names(answer);
    let mut result = QueryResult::default();
    if kind != ffi::STATEMENT_SELECT
        && (names.is_empty() || names == ["Count"] || names == ["Success"])
    {
        if [
            ffi::STATEMENT_INSERT,
            ffi::STATEMENT_UPDATE,
            ffi::STATEMENT_DELETE,
            ffi::STATEMENT_MERGE_INTO,
        ]
        .contains(&kind)
        {
            // SAFETY: the result is filled.
            result.affected = Some(unsafe { ffi::duckdb_rows_changed(&mut answer.0) });
        }
        result.message = Some("Done".into());
        return result;
    }
    result.columns = names;
    result.types = types(answer);
    (result.rows, result.truncated) = rows(answer, limit);
    result
}
