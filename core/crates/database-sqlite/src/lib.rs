//! A SQLite file — or one in memory — as a database connection (Swift's
//! `SQLiteDriver`): read-only when the connection says so, at the file's own
//! level; values as SQLite itself says them in text.
//!
//! SQLite is called through its C interface, as the Swift app calls the
//! system's, so that a value reads as SQLite writes it: `sqlite3_column_text`
//! is the only way to have its own words for a REAL. Each call runs on a
//! thread of its own; the handle is SQLite's serialized one, which any thread
//! may use, and `sqlite3_interrupt` stops a statement from beside it. A stop
//! asked before the statement's thread has begun stepping is kept as a ticket
//! (`Tickets`): `sqlite3_interrupt` alone is forgotten when no statement is
//! active, and the statement would then run on.

// It calls C: each block says why it is sound.
#![allow(unsafe_code)]

pub mod edit;
pub mod file;
mod manage;

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_int, c_void};
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use futures::channel::oneshot;
use libsqlite3_sys as ffi;
use overterm_database::byte_count;
use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::driver::{Answer, Driver};
use overterm_database::error_place;
use overterm_database::monitoring::{MonitorPart, Monitoring, ServerFact, ServerOverview, percent};
use overterm_database::result::{DatabaseError, QueryResult};

/// What a SQLite connection opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqliteConfig {
    /// The file, `~` already expanded; `:memory:` for one in memory.
    pub path: PathBuf,
    pub read_only: bool,
}

/// SQLite's handle. SQLite is built serialized (`SQLITE_THREADSAFE=1`, the
/// bundled build's default), so one connection may be used from any thread,
/// its own mutex keeping calls apart.
struct Handle(*mut ffi::sqlite3, Arc<Tickets>);

/// Which of a connection's runs a stop reaches: each `execute` takes the next
/// ticket as it is asked for, before its thread starts; a stop covers every
/// ticket issued until then, whether its statement steps yet or not.
#[derive(Default)]
struct Tickets {
    issued: AtomicU64,
    stopped: AtomicU64,
}

thread_local! {
    /// The run this thread steps, for the progress handler.
    static STEPPING: RefCell<Option<(Arc<Tickets>, u64)>> = const { RefCell::new(None) };
}

/// SQLite's progress handler, called on the stepping thread every
/// `PROGRESS_STEPS` instructions: non-zero ends the step with SQLITE_INTERRUPT
/// once a stop covers the run's ticket.
unsafe extern "C" fn progress(_: *mut c_void) -> c_int {
    STEPPING
        .with(|it| {
            it.borrow()
                .as_ref()
                .is_some_and(|(tickets, ticket)| tickets.stopped.load(Ordering::SeqCst) >= *ticket)
        })
        .into()
}

/// How many virtual-machine instructions go between two looks at a stop.
const PROGRESS_STEPS: c_int = 1000;

// SAFETY: a serialized SQLite connection may be used from any thread; the
// pointer is only read through SQLite's own calls.
unsafe impl Send for Handle {}
// SAFETY: as above; `sqlite3_interrupt` is documented as safe to call from
// another thread while a statement runs.
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `sqlite3_open_v2` and is closed once,
        // here, when no call holds it (it is shared by `Arc`, and every
        // statement is finalized before its call returns).
        unsafe { ffi::sqlite3_close(self.0) };
    }
}

pub struct SqliteDriver {
    config: SqliteConfig,
    db: Mutex<Option<Arc<Handle>>>,
}

impl SqliteDriver {
    pub fn new(config: SqliteConfig) -> SqliteDriver {
        SqliteDriver { config, db: Mutex::new(None) }
    }

    fn handle(&self) -> Option<Arc<Handle>> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn open(&self) -> Result<(), DatabaseError> {
        if self.handle().is_some() {
            return Ok(());
        }
        let path = &self.config.path;
        let memory = path.as_os_str() == ":memory:";
        if self.config.read_only && !memory && !path.exists() {
            return Err(DatabaseError::failed(format!("No file at {}.", path.display())));
        }
        let name = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| DatabaseError::failed("The file's name holds a NUL."))?;
        let flags = if self.config.read_only {
            ffi::SQLITE_OPEN_READONLY
        } else {
            ffi::SQLITE_OPEN_READWRITE | ffi::SQLITE_OPEN_CREATE
        };
        let mut raw: *mut ffi::sqlite3 = ptr::null_mut();
        // SAFETY: `name` is a NUL-terminated string that outlives the call; `raw`
        // receives a handle (even on failure, to be closed), no VFS is named.
        let status = unsafe { ffi::sqlite3_open_v2(name.as_ptr(), &mut raw, flags, ptr::null()) };
        if raw.is_null() {
            return Err(DatabaseError::failed(format!(
                "SQLite could not open {}.",
                path.display()
            )));
        }
        let handle = Handle(raw, Arc::default());
        if status != ffi::SQLITE_OK {
            return Err(DatabaseError::failed(message(&handle)));
        }
        // SAFETY: the handle is open.
        unsafe { ffi::sqlite3_busy_timeout(handle.0, 5000) };
        // SAFETY: the handle is open; the handler reads only this thread's
        // own `STEPPING` and is given no pointer.
        unsafe {
            ffi::sqlite3_progress_handler(handle.0, PROGRESS_STEPS, Some(progress), ptr::null_mut())
        };
        *self.db.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(handle));
        Ok(())
    }
}

/// The connection for one call and what SQLite says of it. Statements run beside each
/// other, and a second one's call would put its own word in the place of the first's:
/// "not an error" for a table that isn't there.
struct Alone<'h>(*mut ffi::sqlite3_mutex, std::marker::PhantomData<&'h Handle>);

impl<'h> Alone<'h> {
    fn with(handle: &'h Handle) -> Self {
        // SAFETY: the handle is open for as long as it is borrowed; its mutex is the one
        // that each call takes itself, and a thread may take it again.
        let mutex = unsafe { ffi::sqlite3_db_mutex(handle.0) };
        // SAFETY: as above.
        unsafe { ffi::sqlite3_mutex_enter(mutex) };
        Self(mutex, std::marker::PhantomData)
    }
}

impl Drop for Alone<'_> {
    fn drop(&mut self) {
        // SAFETY: this thread took it: a pointer keeps this from being sent to another.
        unsafe { ffi::sqlite3_mutex_leave(self.0) };
    }
}

/// SQLite's last word on the connection, for who is [`Alone`] with it since the call.
fn message(handle: &Handle) -> String {
    // SAFETY: `sqlite3_errmsg` gives a NUL-terminated UTF-8 string SQLite owns,
    // good until the next call on the connection; it is copied at once.
    unsafe { CStr::from_ptr(ffi::sqlite3_errmsg(handle.0)) }.to_string_lossy().into_owned()
}

/// A string SQLite owns, copied; `None` for a null pointer.
///
/// # Safety
/// `text` is null or a NUL-terminated string valid for the call.
unsafe fn copied(text: *const std::ffi::c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: the caller's promise.
    Some(unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned())
}

/// A prepared statement, finalized however its use ends.
struct Statement(*mut ffi::sqlite3_stmt);

impl Drop for Statement {
    fn drop(&mut self) {
        // SAFETY: prepared by `sqlite3_prepare_v2` and finalized once, here.
        unsafe { ffi::sqlite3_finalize(self.0) };
    }
}

/// One statement on `handle`, as Swift's driver runs it.
fn run(handle: &Handle, sql: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
    let started = Instant::now();
    let bytes = sql.as_bytes();
    let length = c_int::try_from(bytes.len())
        .map_err(|_| DatabaseError::failed("The statement is too long."))?;
    let mut raw: *mut ffi::sqlite3_stmt = ptr::null_mut();
    let alone = Alone::with(handle);
    // SAFETY: `bytes` is valid for `length` bytes during the call (no NUL is
    // needed with a length); `raw` receives the statement or null.
    let status = unsafe {
        ffi::sqlite3_prepare_v2(handle.0, bytes.as_ptr().cast(), length, &mut raw, ptr::null_mut())
    };
    if status != ffi::SQLITE_OK || raw.is_null() {
        if !raw.is_null() {
            drop(Statement(raw));
        }
        // Read before anything else is asked of the connection.
        // SAFETY: the handle is open.
        let offset = unsafe { ffi::sqlite3_error_offset(handle.0) };
        let said =
            if status == ffi::SQLITE_OK { "Nothing to run.".to_string() } else { message(handle) };
        let place = error_place::sqlite(i64::from(offset), &said, sql);
        return Err(DatabaseError::Failed(said, place));
    }
    drop(alone);
    let statement = Statement(raw);
    let mut result = QueryResult::default();
    // SAFETY: the statement is prepared.
    let count = unsafe { ffi::sqlite3_column_count(statement.0) };
    for i in 0..count {
        // SAFETY: `i` is a column of the statement; the names are copied at once.
        let name = unsafe { copied(ffi::sqlite3_column_name(statement.0, i)) };
        // SAFETY: as above.
        let declared = unsafe { copied(ffi::sqlite3_column_decltype(statement.0, i)) };
        result.columns.push(name.unwrap_or_default());
        result.types.push(declared.unwrap_or_default());
    }
    let mut changed = 0;
    loop {
        let alone = Alone::with(handle);
        // SAFETY: the statement is prepared and stepped on this thread alone.
        let step = unsafe { ffi::sqlite3_step(statement.0) };
        if step == ffi::SQLITE_DONE {
            // SAFETY: the handle is open.
            changed = unsafe { ffi::sqlite3_changes64(handle.0) };
            break;
        }
        if step != ffi::SQLITE_ROW {
            return Err(DatabaseError::failed(message(handle)));
        }
        drop(alone);
        if result.rows.len() >= limit {
            result.truncated = true;
            break;
        }
        let mut row = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
        for i in 0..count {
            // SAFETY: a row is current and `i` is one of its columns; the text is
            // copied before the next step.
            let value = unsafe {
                match ffi::sqlite3_column_type(statement.0, i) {
                    ffi::SQLITE_NULL => None,
                    ffi::SQLITE_BLOB => {
                        Some(format!("<{} bytes>", ffi::sqlite3_column_bytes(statement.0, i)))
                    }
                    _ => Some(
                        copied(ffi::sqlite3_column_text(statement.0, i).cast()).unwrap_or_default(),
                    ),
                }
            };
            row.push(value);
        }
        result.rows.push(row);
    }
    if count == 0 {
        result.affected = Some(u64::try_from(changed).unwrap_or(0));
        result.message = Some("Done".into());
    }
    result.duration = started.elapsed();
    Ok(result)
}

/// `work` on a thread of its own, its answer awaited.
fn beside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, DatabaseError> + Send + 'static,
) -> Answer<'static, T> {
    let (tell, told) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tell.send(work());
    });
    Box::pin(async move {
        told.await.unwrap_or_else(|_| {
            Err(DatabaseError::failed("SQLite's thread ended before it answered."))
        })
    })
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

impl Driver for SqliteDriver {
    fn connect(&self) -> Answer<'_, ()> {
        let result = self.open();
        Box::pin(async move { result })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner).take();
        Box::pin(async {})
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        let Some(handle) = self.handle() else {
            return Box::pin(async { Err(DatabaseError::NotConnected) });
        };
        let sql = sql.to_string();
        let ticket = handle.1.issued.fetch_add(1, Ordering::SeqCst) + 1;
        beside(move || {
            let tickets = handle.1.clone();
            if tickets.stopped.load(Ordering::SeqCst) >= ticket {
                return Err(DatabaseError::failed("interrupted"));
            }
            STEPPING.with(|it| *it.borrow_mut() = Some((tickets, ticket)));
            let ran = run(&handle, &sql, limit);
            STEPPING.with(|it| *it.borrow_mut() = None);
            ran
        })
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            let attached = self.execute("PRAGMA database_list", 100).await?;
            Ok(attached
                .rows
                .into_iter()
                .filter_map(|row| row.into_iter().nth(1).flatten())
                .collect())
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            let sql = format!(
                "SELECT name, type FROM {}.sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' ORDER BY name",
                quoted(schema)
            );
            let rows = self.execute(&sql, 100_000).await?.rows;
            Ok(rows
                .into_iter()
                .map(|row| CatalogTable {
                    schema: schema.to_string(),
                    name: row.first().cloned().flatten().unwrap_or_default(),
                    is_view: row.get(1).cloned().flatten().as_deref() == Some("view"),
                    detail: None,
                })
                .collect())
        })
    }

    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            let mut columns = Vec::new();
            for table in self.tables(schema).await? {
                let info = self
                    .execute(
                        &format!("PRAGMA \"{schema}\".table_info({})", quoted(&table.name)),
                        10_000,
                    )
                    .await?;
                // cid, name, type, notnull, dflt_value, pk
                columns.extend(info.rows.into_iter().map(|row| CatalogColumn {
                    table: table.name.clone(),
                    name: row.get(1).cloned().flatten().unwrap_or_default(),
                    kind: row.get(2).cloned().flatten().unwrap_or_default(),
                    nullable: row.get(3).cloned().flatten().as_deref() == Some("0"),
                }));
            }
            Ok(columns)
        })
    }

    /// Every run asked for until now is stopped, at once: one stepping ends
    /// with SQLITE_INTERRUPT at the progress handler's next look, one whose
    /// thread hasn't begun never steps. `sqlite3_interrupt` beside it, for
    /// what runs without a ticket (a transaction of `manage`'s).
    fn cancel_running(&self) -> Option<Answer<'_, ()>> {
        let handle = self.handle();
        if let Some(handle) = &handle {
            let issued = handle.1.issued.load(Ordering::SeqCst);
            handle.1.stopped.fetch_max(issued, Ordering::SeqCst);
        }
        Some(Box::pin(async move {
            let handle = handle.ok_or(DatabaseError::NotConnected)?;
            // SAFETY: the handle is open; interrupting from another thread is
            // what the call is for.
            unsafe { ffi::sqlite3_interrupt(handle.0) };
            Ok(())
        }))
    }

    /// SQLite's own word (DB-G8): not in autocommit is in a transaction.
    fn in_transaction(&self) -> Option<bool> {
        let handle = self.handle()?;
        // SAFETY: the handle is open.
        Some(unsafe { ffi::sqlite3_get_autocommit(handle.0) } == 0)
    }

    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn editing(&self) -> Option<&dyn overterm_database::editing::TableEditing> {
        Some(self)
    }
}

/// A pragma's one value: `PRAGMA "main".page_count`.
async fn pragma(driver: &SqliteDriver, name: &str) -> Option<String> {
    let result = driver.execute(&format!("PRAGMA {}.{name}", quoted("main")), 1).await.ok()?;
    result.rows.into_iter().next()?.into_iter().next()?
}

/// SQLite's own release, as `sqlite3_libversion` says it.
pub fn version() -> String {
    // SAFETY: a static string SQLite owns, never freed.
    unsafe { CStr::from_ptr(ffi::sqlite3_libversion()) }.to_string_lossy().into_owned()
}

/// A SQLite file's page — no sessions, no users: the file's numbers, and
/// `integrity_check` on request (Swift's `SQLiteDriver` monitoring).
impl Monitoring for SqliteDriver {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![MonitorPart::Overview]
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async move {
            let number = |text: Option<String>| text.and_then(|it| it.parse::<i64>().ok());
            let pages = number(pragma(self, "page_count").await).unwrap_or(0);
            let page_size = number(pragma(self, "page_size").await).unwrap_or(0);
            let free = number(pragma(self, "freelist_count").await).unwrap_or(0);
            let metadata = std::fs::metadata(&self.config.path).ok();
            let bytes = metadata.as_ref().and_then(|it| i64::try_from(it.len()).ok());
            let changed = metadata.and_then(|it| it.modified().ok()).and_then(|at| {
                let at = jiff::Timestamp::try_from(at).ok()?;
                let local = at.to_zoned_datetime(jiff::tz::TimeZone::system());
                Some(format!("changed {}", local.strftime("%Y-%m-%d %H:%M")))
            });
            let dash = || "—".to_string();
            let mut facts = vec![
                ServerFact::new("SQLite", version(), Some("its own release's library".into())),
                ServerFact::new("File", bytes.map_or_else(dash, byte_count::binary), changed),
                ServerFact::new(
                    "Pages",
                    pages.to_string(),
                    Some(format!("of {}", byte_count::binary(page_size))),
                ),
                ServerFact::new(
                    "Free pages",
                    free.to_string(),
                    (pages > 0).then(|| {
                        format!("{} — VACUUM gives them back", percent(free as f64 / pages as f64))
                    }),
                ),
                ServerFact::new(
                    "Journal",
                    pragma(self, "journal_mode").await.unwrap_or_else(dash),
                    Some("journal_mode".into()),
                ),
                ServerFact::new(
                    "Encoding",
                    pragma(self, "encoding").await.unwrap_or_else(dash),
                    None,
                ),
            ];
            let tables = self
                .execute(
                    "SELECT count(*) FROM main.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
                    1,
                )
                .await
                .ok()
                .and_then(|it| it.rows.into_iter().next())
                .and_then(|row| row.into_iter().next().flatten());
            facts.push(ServerFact::new(
                "Tables",
                tables.unwrap_or_else(dash),
                pragma(self, "user_version").await.map(|it| format!("user_version {it}")),
            ));
            let notes = if self.config.read_only {
                vec!["Opened read-only.".to_string()]
            } else {
                Vec::new()
            };
            Ok(ServerOverview { facts, notes, measures: Vec::new() })
        })
    }

    /// `PRAGMA integrity_check`'s first hundred lines; "ok" said as no problems.
    fn integrity_check(&self) -> Answer<'_, Option<String>> {
        Box::pin(async move {
            let result = self.execute("PRAGMA integrity_check", 100).await?;
            let lines: Vec<String> = result
                .rows
                .into_iter()
                .filter_map(|row| row.into_iter().next().flatten())
                .collect();
            if lines == ["ok"] {
                return Ok(Some("ok — no problems found.".to_string()));
            }
            let mut said = lines.join("\n");
            if result.truncated {
                said.push_str("\n…");
            }
            Ok(Some(said))
        })
    }
}
