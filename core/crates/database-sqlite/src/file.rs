//! A SQLite file of the app's own (the clipboard history's), apart from the
//! database client: opened only if it is already there, never through a
//! link, its statements given their values bound — text by its byte count,
//! so a NUL inside is kept — and their rows read back as SQLite holds them.
//!
//! The connection is SQLite's serialized one, as the driver's: any thread
//! may use it, one call at a time.

use std::ffi::{CString, c_int};
use std::path::Path;
use std::ptr;

use libsqlite3_sys as ffi;

/// A value bound to a statement's `?`.
#[derive(Clone, Copy, Debug)]
pub enum Bound<'a> {
    Text(&'a str),
    Int(i64),
    Real(f64),
    Blob(&'a [u8]),
}

/// A column of a row, as SQLite holds it.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Null,
    Int(i64),
    Real(f64),
    /// Its bytes, a NUL inside kept.
    Text(Vec<u8>),
    Blob(Vec<u8>),
}

impl Cell {
    pub fn int(&self) -> i64 {
        match self {
            Cell::Int(it) => *it,
            _ => 0,
        }
    }

    /// A number, whichever way SQLite holds it.
    pub fn real(&self) -> f64 {
        match self {
            Cell::Real(it) => *it,
            Cell::Int(it) => *it as f64,
            _ => 0.0,
        }
    }

    /// Text as UTF-8, what isn't replaced; none for NULL.
    pub fn text(&self) -> Option<String> {
        match self {
            Cell::Text(bytes) | Cell::Blob(bytes) => {
                Some(String::from_utf8_lossy(bytes).into_owned())
            }
            _ => None,
        }
    }
}

/// Another connection to the same file is waited for so long, in milliseconds.
const WAIT: c_int = 10_000;

/// An open file.
pub struct Connection(*mut ffi::sqlite3);

// SAFETY: a serialized SQLite connection (the bundled build's default) may be
// used from any thread; the pointer is only read through SQLite's own calls.
unsafe impl Send for Connection {}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: opened by `sqlite3_open_v2` and closed once, here; every
        // statement is finalized before the call that made it returns.
        unsafe { ffi::sqlite3_close(self.0) };
    }
}

/// A prepared statement, finalized however its use ends.
struct Statement(*mut ffi::sqlite3_stmt);

impl Drop for Statement {
    fn drop(&mut self) {
        // SAFETY: prepared by `sqlite3_prepare_v2` and finalized once, here.
        unsafe { ffi::sqlite3_finalize(self.0) };
    }
}

impl Connection {
    /// The file at `path`, read and written: it must be there already (made
    /// by the caller, with the mode it wants), and no name of its path may
    /// be a link (`SQLITE_OPEN_NOFOLLOW`).
    pub fn open_existing(path: &Path) -> Result<Connection, String> {
        let name = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| "The file's name holds a NUL.".to_string())?;
        let flags = ffi::SQLITE_OPEN_READWRITE | ffi::SQLITE_OPEN_NOFOLLOW;
        let mut raw: *mut ffi::sqlite3 = ptr::null_mut();
        // SAFETY: `name` is NUL-terminated and outlives the call; `raw` receives
        // a handle (even on failure, to be closed), no VFS is named.
        let status = unsafe { ffi::sqlite3_open_v2(name.as_ptr(), &mut raw, flags, ptr::null()) };
        if raw.is_null() {
            return Err(format!("SQLite could not open {}.", path.display()));
        }
        let connection = Connection(raw);
        if status != ffi::SQLITE_OK {
            return Err(connection.message());
        }
        // SAFETY: the handle is open. Another connection of the app's may be writing
        // at this moment ([`Connection::with_theirs`]): it is waited for.
        unsafe { ffi::sqlite3_busy_timeout(connection.0, WAIT) };
        Ok(connection)
    }

    /// Whether `tables` are there and whole, said by SQLite's own check. Others in
    /// the file aren't asked about.
    pub fn is_sound(&self, tables: &[&str]) -> bool {
        tables.iter().all(|table| {
            let real = "SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?;";
            let is_there = self.query(real, &[Bound::Text(table)]).is_ok_and(|it| it.len() == 1);
            let says = self.query(&format!("PRAGMA quick_check('{table}');"), &[]);
            let whole = [vec![Cell::Text(b"ok".to_vec())]];
            is_there && says.is_ok_and(|it| it == whole)
        })
    }

    /// Does `work` with the file at `from` beside this one, as `theirs`: all of it or,
    /// where `work` fails, nothing. `from` is opened as any other, which may write
    /// beside it: a copy, never somebody else's own file.
    pub fn with_theirs<T>(
        &self,
        from: &Path,
        work: impl FnOnce(&Self) -> Result<T, String>,
    ) -> Result<T, String> {
        // What SQLite sets aside on the way stays in memory: it may be secret.
        self.exec("PRAGMA temp_store = MEMORY;")?;
        self.query("ATTACH ? AS theirs;", &[Bound::Text(&from.to_string_lossy())])?;
        let done = self.exec("BEGIN IMMEDIATE;").and_then(|()| {
            let done = work(self).and_then(|it| self.exec("COMMIT;").map(|()| it));
            if done.is_err() {
                let _ = self.exec("ROLLBACK;");
            }
            done
        });
        let _ = self.exec("DETACH theirs;");
        done
    }

    /// SQLite's last word on the connection.
    fn message(&self) -> String {
        // SAFETY: `sqlite3_errmsg` gives a NUL-terminated string SQLite owns,
        // good until the next call on the connection; it is copied at once.
        unsafe { std::ffi::CStr::from_ptr(ffi::sqlite3_errmsg(self.0)) }
            .to_string_lossy()
            .into_owned()
    }

    /// Statements with no values and no rows wanted, one after another.
    pub fn exec(&self, sql: &str) -> Result<(), String> {
        let text = CString::new(sql).map_err(|_| "The statement holds a NUL.".to_string())?;
        // SAFETY: the handle is open, `text` is NUL-terminated for the call, no
        // callback is given and no error string asked for.
        let status = unsafe {
            ffi::sqlite3_exec(self.0, text.as_ptr(), None, ptr::null_mut(), ptr::null_mut())
        };
        if status == ffi::SQLITE_OK { Ok(()) } else { Err(self.message()) }
    }

    /// One statement with `values` bound in order, run to its end: its rows.
    /// `Err` when it can't be prepared or doesn't run to its end.
    pub fn query(&self, sql: &str, values: &[Bound<'_>]) -> Result<Vec<Vec<Cell>>, String> {
        let bytes = sql.as_bytes();
        let length = c_int::try_from(bytes.len()).map_err(|_| "The statement is too long.")?;
        let mut raw: *mut ffi::sqlite3_stmt = ptr::null_mut();
        // SAFETY: `bytes` is valid for `length` bytes during the call; `raw`
        // receives the statement or null.
        let status = unsafe {
            ffi::sqlite3_prepare_v2(
                self.0,
                bytes.as_ptr().cast(),
                length,
                &mut raw,
                ptr::null_mut(),
            )
        };
        if raw.is_null() {
            return Err(if status == ffi::SQLITE_OK {
                "Nothing to run.".into()
            } else {
                self.message()
            });
        }
        let statement = Statement(raw);
        if status != ffi::SQLITE_OK {
            return Err(self.message());
        }
        for (index, value) in values.iter().enumerate() {
            let place = c_int::try_from(index + 1).map_err(|_| "Too many values.")?;
            // SAFETY: the statement is prepared; SQLITE_TRANSIENT makes SQLite
            // copy what is bound before the call returns, so the borrowed text
            // and bytes need outlive only the call, which they do.
            let bound = unsafe {
                match value {
                    Bound::Int(number) => ffi::sqlite3_bind_int64(statement.0, place, *number),
                    Bound::Real(number) => ffi::sqlite3_bind_double(statement.0, place, *number),
                    Bound::Text(text) => ffi::sqlite3_bind_text64(
                        statement.0,
                        place,
                        text.as_ptr().cast(),
                        text.len() as u64,
                        ffi::SQLITE_TRANSIENT(),
                        ffi::SQLITE_UTF8 as u8,
                    ),
                    Bound::Blob(bytes) => ffi::sqlite3_bind_blob64(
                        statement.0,
                        place,
                        bytes.as_ptr().cast(),
                        bytes.len() as u64,
                        ffi::SQLITE_TRANSIENT(),
                    ),
                }
            };
            if bound != ffi::SQLITE_OK {
                return Err(self.message());
            }
        }
        // SAFETY: the statement is prepared.
        let count = unsafe { ffi::sqlite3_column_count(statement.0) };
        let mut rows = Vec::new();
        loop {
            // SAFETY: the statement is prepared and stepped by this call alone.
            let step = unsafe { ffi::sqlite3_step(statement.0) };
            if step == ffi::SQLITE_DONE {
                return Ok(rows);
            }
            if step != ffi::SQLITE_ROW {
                return Err(self.message());
            }
            let row = (0..count).map(|column| cell(&statement, column)).collect();
            rows.push(row);
        }
    }

    /// The rows the last statement changed.
    pub fn changes(&self) -> i64 {
        // SAFETY: the handle is open.
        unsafe { ffi::sqlite3_changes64(self.0) }
    }
}

/// One column of the current row, copied before the next step.
fn cell(statement: &Statement, column: c_int) -> Cell {
    // SAFETY: a row is current and `column` is one of its columns. The type is
    // read first; the pointer `sqlite3_column_text`/`_blob` gives is valid for
    // `sqlite3_column_bytes` bytes, asked after it as SQLite says to, and the
    // bytes are copied before anything else is asked of the statement.
    unsafe {
        let copy = |pointer: *const u8| {
            let length =
                usize::try_from(ffi::sqlite3_column_bytes(statement.0, column)).unwrap_or(0);
            if pointer.is_null() || length == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(pointer, length).to_vec()
            }
        };
        match ffi::sqlite3_column_type(statement.0, column) {
            ffi::SQLITE_NULL => Cell::Null,
            ffi::SQLITE_INTEGER => Cell::Int(ffi::sqlite3_column_int64(statement.0, column)),
            ffi::SQLITE_FLOAT => Cell::Real(ffi::sqlite3_column_double(statement.0, column)),
            ffi::SQLITE_BLOB => {
                Cell::Blob(copy(ffi::sqlite3_column_blob(statement.0, column).cast()))
            }
            _ => Cell::Text(copy(ffi::sqlite3_column_text(statement.0, column))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_go_in_and_come_back_as_they_were() {
        let folder = tempfile::tempdir().expect("a folder");
        // The temporary folder is often behind a link (/var is /private/var).
        let path = std::fs::canonicalize(folder.path()).expect("real").join("a.sqlite");
        assert!(Connection::open_existing(&path).is_err(), "never made here");
        std::fs::write(&path, b"").expect("made");
        let db = Connection::open_existing(&path).expect("opened");
        db.exec("CREATE TABLE t(a TEXT, b BLOB, c INTEGER);").expect("made");
        let rows = db
            .query(
                "INSERT INTO t VALUES(?,?,?);",
                &[Bound::Text("nul\0inside é"), Bound::Blob(&[0, 1, 2]), Bound::Int(-7)],
            )
            .expect("inserted");
        assert!(rows.is_empty());
        assert_eq!(db.changes(), 1);
        let rows = db.query("SELECT a, b, c, NULL, 1.5 FROM t;", &[]).expect("read");
        assert_eq!(
            rows,
            vec![vec![
                Cell::Text("nul\0inside é".as_bytes().to_vec()),
                Cell::Blob(vec![0, 1, 2]),
                Cell::Int(-7),
                Cell::Null,
                Cell::Real(1.5),
            ]]
        );
        assert!(db.query("SELECT nothing FROM nowhere;", &[]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_opened() {
        let folder = tempfile::tempdir().expect("a folder");
        let place = std::fs::canonicalize(folder.path()).expect("real");
        let real = place.join("real.sqlite");
        std::fs::write(&real, b"").expect("made");
        assert!(Connection::open_existing(&real).is_ok());
        let link = place.join("link.sqlite");
        std::os::unix::fs::symlink(&real, &link).expect("linked");
        assert!(Connection::open_existing(&link).is_err());
    }
}
