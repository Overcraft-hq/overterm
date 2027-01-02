//! A DuckDB file — or a database in memory, nothing kept — as a database
//! connection (Swift's `DuckDBDriver` and `DuckDBOperations`), through DuckDB's
//! own release library: read-only when the connection says so, at the file's
//! own level (`access_mode`); no extension fetched or loaded by itself.
//!
//! The library is the release's, pinned and SHA-checked by
//! `Scripts/fetch-duckdb.sh --rust` and linked by build.rs from the folder it
//! fills; never DuckDB's C++ compiled here (minutes, and gigabytes of disk).
//! Built without it, the driver says so when it connects ([`linked`]).
//!
//! Values come as text, as every driver gives them: a SELECT runs inside
//! `SELECT CAST(COLUMNS(*) AS VARCHAR) FROM (…) LIMIT n` ([`ops::as_text`]).
//! Each call runs on a thread of its own, one at a time on the connection;
//! `duckdb_interrupt` stops one from beside it.
//!
//! What an agent may run without asking — nothing naming a file or a URL —
//! is `overterm_database::console::duck`'s.

#[cfg(duckdb_linked)]
#[allow(unsafe_code)]
mod engine;
#[cfg(duckdb_linked)]
#[allow(unsafe_code)]
mod ffi;
pub mod ops;

use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(duckdb_linked)]
use std::sync::{Arc, Mutex, PoisonError};

use futures::channel::oneshot;
use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::dialect::{self, Dialect, TableName};
use overterm_database::driver::{Answer, Driver, Told, literal};
use overterm_database::editing::{EditStatement, TableEditing, TableKey};
use overterm_database::monitoring::{MonitorPart, Monitoring, ServerFact, ServerOverview};
use overterm_database::result::{DatabaseError, QueryResult};

/// The release this crate is built against: `Scripts/fetch-duckdb.sh`'s pin.
pub const PINNED: &str = env!("OVERTERM_DUCKDB_VERSION");

/// Whether DuckDB's library is in this build.
pub const fn linked() -> bool {
    cfg!(duckdb_linked)
}

/// The library's version as it says it (`v2.0.1`); `None` without it.
pub fn version() -> Option<String> {
    #[cfg(duckdb_linked)]
    return Some(engine::version());
    #[cfg(not(duckdb_linked))]
    None
}

/// What a DuckDB connection opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuckDbConfig {
    /// The file, `~` already expanded; [`ops::MEMORY`] for one in memory.
    pub path: PathBuf,
    pub read_only: bool,
}

/// The database open, and the lock that keeps its calls apart.
#[cfg(duckdb_linked)]
struct Engine {
    open: engine::Open,
    turn: Mutex<()>,
}

#[cfg(duckdb_linked)]
impl Engine {
    fn run<T>(&self, work: impl FnOnce(&engine::Open) -> T) -> T {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        work(&self.open)
    }
}

pub struct DuckDbDriver {
    config: DuckDbConfig,
    #[cfg(duckdb_linked)]
    open: Mutex<Option<Arc<Engine>>>,
}

/// `work` on a thread of its own, its answer awaited.
#[cfg_attr(not(duckdb_linked), allow(dead_code))]
fn beside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, DatabaseError> + Send + 'static,
) -> Answer<'static, T> {
    let (tell, told) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tell.send(work());
    });
    Box::pin(async move {
        told.await.unwrap_or_else(|_| {
            Err(DatabaseError::failed("DuckDB's thread ended before it answered."))
        })
    })
}

impl DuckDbDriver {
    pub fn new(config: DuckDbConfig) -> DuckDbDriver {
        DuckDbDriver {
            config,
            #[cfg(duckdb_linked)]
            open: Mutex::new(None),
        }
    }

    pub fn config(&self) -> &DuckDbConfig {
        &self.config
    }

    #[cfg(duckdb_linked)]
    fn engine(&self) -> Option<Arc<Engine>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// `work` on the open connection, on a thread of its own.
    fn on_connection<T: Send + 'static>(
        &self,
        #[cfg_attr(not(duckdb_linked), allow(unused_variables))] work: impl FnOnce(
            &engine_type::Open,
        ) -> Result<
            T,
            DatabaseError,
        > + Send
        + 'static,
    ) -> Answer<'static, T> {
        #[cfg(duckdb_linked)]
        {
            let Some(engine) = self.engine() else {
                return Box::pin(async { Err(DatabaseError::NotConnected) });
            };
            beside(move || engine.run(work))
        }
        #[cfg(not(duckdb_linked))]
        Box::pin(async { Err(DatabaseError::NotConnected) })
    }
}

/// The engine's type where it is linked; a stand-in that is never made where
/// it isn't, so the driver's signatures are the same in both builds.
#[cfg(duckdb_linked)]
use engine as engine_type;
#[cfg(not(duckdb_linked))]
mod engine_type {
    use overterm_database::editing::EditStatement;
    use overterm_database::result::{DatabaseError, QueryResult};

    pub enum Open {}
    impl Open {
        pub fn run(&self, _: &str, _: usize) -> Result<QueryResult, DatabaseError> {
            match *self {}
        }
        pub fn transaction(&self, _: &[EditStatement]) -> Result<(), DatabaseError> {
            match *self {}
        }
    }
}

/// DuckDB's rows edited (Swift's `DuckDBDriver: DatabaseTableEditing`).
impl TableEditing for DuckDbDriver {
    fn edit_dialect(&self) -> Told<'_, Dialect> {
        Box::pin(async { Dialect::new(dialect::Engine::Duckdb) })
    }

    /// The key a table's rows are edited by: its primary key, else a unique
    /// key over NOT NULL columns — never `rowid`, which DuckDB may give a row
    /// again once deleted rows are compacted. `None` for a view, a table not
    /// found or found twice, or one with neither key.
    fn key<'a>(&'a self, table: &'a TableName) -> Answer<'a, Option<TableKey>> {
        Box::pin(async move {
            // DuckDB's names are matched without case, as an unquoted name is.
            let in_schema = match &table.schema {
                Some(schema) => format!("lower(table_schema) = lower({})", literal(schema)),
                None => "table_schema = current_schema()".into(),
            };
            let found = self
                .execute(
                    &format!(
                        "SELECT table_schema, table_name, table_type FROM information_schema.tables WHERE table_catalog = current_database() AND {in_schema} AND lower(table_name) = lower({})",
                        literal(&table.name)
                    ),
                    2,
                )
                .await?;
            let [row] = found.rows.as_slice() else { return Ok(None) };
            let (Some(schema), Some(name), Some("BASE TABLE")) =
                (row[0].clone(), row[1].clone(), row[2].as_deref())
            else {
                return Ok(None);
            };
            let columns = self
                .execute(
                    &format!(
                        "SELECT column_name, data_type, is_nullable FROM information_schema.columns WHERE table_catalog = current_database() AND table_schema = {} AND table_name = {} ORDER BY ordinal_position",
                        literal(&schema),
                        literal(&name)
                    ),
                    10_000,
                )
                .await?;
            // A key's columns, a row each, in the key's order.
            let constraints = self
                .execute(
                    &format!(
                        "SELECT constraint_index, constraint_type, constraint_name, unnest(constraint_column_names) AS column_name, generate_subscripts(constraint_column_names, 1) AS position FROM duckdb_constraints() WHERE database_name = current_database() AND schema_name = {} AND table_name = {} AND constraint_type IN ('PRIMARY KEY', 'UNIQUE') ORDER BY constraint_index, position",
                        literal(&schema),
                        literal(&name)
                    ),
                    10_000,
                )
                .await?;
            Ok(ops::key(TableName { schema: Some(schema), name }, &columns, &constraints))
        })
    }

    /// A Save's statements in one transaction, each checked to change the
    /// rows it should; any failure rolls all of them back.
    fn apply(&self, statements: Vec<EditStatement>) -> Answer<'_, ()> {
        if self.config.read_only {
            return Box::pin(async { Err(DatabaseError::ReadOnly("saving the edits".into())) });
        }
        self.on_connection(move |open| open.transaction(&statements))
    }
}

impl Driver for DuckDbDriver {
    fn connect(&self) -> Answer<'_, ()> {
        #[cfg(duckdb_linked)]
        {
            if self.engine().is_some() {
                return Box::pin(async { Ok(()) });
            }
            let config = self.config.clone();
            let opened = beside(move || engine::open(&config.path, config.read_only));
            Box::pin(async move {
                let open = opened.await?;
                let mut slot = self.open.lock().unwrap_or_else(PoisonError::into_inner);
                slot.get_or_insert_with(|| Arc::new(Engine { open, turn: Mutex::new(()) }));
                Ok(())
            })
        }
        #[cfg(not(duckdb_linked))]
        Box::pin(async {
            Err(DatabaseError::failed(
                "DuckDB's library isn't in this build of Overterm (Scripts/fetch-duckdb.sh --rust fetches it; then build again).",
            ))
        })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        #[cfg(duckdb_linked)]
        self.open.lock().unwrap_or_else(PoisonError::into_inner).take();
        Box::pin(async {})
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        let sql = sql.to_owned();
        let ran = self.on_connection(move |open| {
            let started = std::time::Instant::now();
            let mut result = open.run(&sql, limit)?;
            result.duration = started.elapsed();
            Ok(result)
        });
        Box::pin(ran)
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            let rows = self
                .execute(
                    "SELECT schema_name FROM duckdb_schemas() WHERE database_name = current_database() AND (NOT internal OR schema_name = 'main') ORDER BY schema_name <> 'main', schema_name",
                    10_000,
                )
                .await?
                .rows;
            Ok(rows.into_iter().filter_map(|row| row.into_iter().next().flatten()).collect())
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            let rows = self
                .execute(
                    &format!(
                        "SELECT table_name, table_type FROM information_schema.tables WHERE table_catalog = current_database() AND table_schema = {} ORDER BY table_name",
                        literal(schema)
                    ),
                    100_000,
                )
                .await?
                .rows;
            Ok(rows
                .into_iter()
                .map(|row| CatalogTable {
                    schema: schema.to_owned(),
                    name: row.first().cloned().flatten().unwrap_or_default(),
                    is_view: row.get(1).cloned().flatten().as_deref() == Some("VIEW"),
                    detail: None,
                })
                .collect())
        })
    }

    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            let rows = self
                .execute(
                    &format!(
                        "SELECT table_name, column_name, data_type, is_nullable FROM information_schema.columns WHERE table_catalog = current_database() AND table_schema = {} ORDER BY table_name, ordinal_position",
                        literal(schema)
                    ),
                    1_000_000,
                )
                .await?
                .rows;
            Ok(rows
                .into_iter()
                .map(|row| {
                    let at = |i: usize| row.get(i).cloned().flatten().unwrap_or_default();
                    CatalogColumn {
                        table: at(0),
                        name: at(1),
                        kind: at(2),
                        nullable: at(3) == "YES",
                    }
                })
                .collect())
        })
    }

    /// `duckdb_interrupt`, from beside the statement: a long scan of a Parquet
    /// file stops.
    fn cancel_running(&self) -> Option<Answer<'_, ()>> {
        #[cfg(duckdb_linked)]
        {
            let engine = self.engine();
            Some(Box::pin(async move {
                engine.ok_or(DatabaseError::NotConnected)?.open.interrupt();
                Ok(())
            }))
        }
        #[cfg(not(duckdb_linked))]
        None
    }

    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn editing(&self) -> Option<&dyn TableEditing> {
        Some(self)
    }
}

/// A result's first row, by column name; `None` without one.
fn first_row(result: Result<QueryResult, DatabaseError>) -> Option<HashMap<String, String>> {
    let result = result.ok()?;
    let row = result.rows.into_iter().next()?;
    Some(
        result
            .columns
            .into_iter()
            .zip(row)
            .filter_map(|(column, value)| Some((column, value?)))
            .collect(),
    )
}

/// A file's page — no sessions or users: its size, blocks, WAL and memory
/// (Swift's `DuckDBDriver.overview`).
impl Monitoring for DuckDbDriver {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![MonitorPart::Overview]
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async move {
            let memory = self.config.path.as_os_str() == ops::MEMORY;
            let size = first_row(
                self.execute(
                    "SELECT * FROM pragma_database_size() WHERE database_name = current_database()",
                    1,
                )
                .await,
            );
            let counts = first_row(
                self.execute(
                    "SELECT (SELECT count(*) FROM duckdb_tables() WHERE database_name = current_database()) AS tables, (SELECT count(*) FROM duckdb_views() WHERE database_name = current_database() AND NOT internal) AS views",
                    1,
                )
                .await,
            );
            let settings = first_row(
                self.execute(
                    "SELECT current_setting('threads') AS threads, current_setting('access_mode') AS mode",
                    1,
                )
                .await,
            );
            let dash = || "—".to_string();
            let mut facts = vec![ServerFact::new(
                "DuckDB",
                version().unwrap_or_default(),
                Some("its own release's library".into()),
            )];
            if memory {
                facts.push(ServerFact::new(
                    "File",
                    "In memory",
                    Some("nothing is kept when it closes".into()),
                ));
            } else {
                let metadata = std::fs::metadata(&self.config.path).ok();
                let bytes = metadata.as_ref().and_then(|it| i64::try_from(it.len()).ok());
                let changed = metadata.and_then(|it| it.modified().ok()).and_then(|at| {
                    let at = jiff::Timestamp::try_from(at).ok()?;
                    let local = at.to_zoned_datetime(jiff::tz::TimeZone::system());
                    Some(format!("changed {}", local.strftime("%Y-%m-%d %H:%M")))
                });
                facts.push(ServerFact::new(
                    "File",
                    bytes.map_or_else(dash, overterm_database::byte_count::binary),
                    changed,
                ));
            }
            if let Some(size) = &size {
                let get = |name: &str| size.get(name).cloned();
                facts.push(ServerFact::new(
                    "Database",
                    get("database_size").unwrap_or_else(dash),
                    Some(format!(
                        "{} of {} blocks used",
                        get("used_blocks").unwrap_or_else(dash),
                        get("total_blocks").unwrap_or_else(dash)
                    )),
                ));
                facts.push(ServerFact::new(
                    "WAL",
                    get("wal_size").unwrap_or_else(dash),
                    Some("written into the file at a checkpoint".into()),
                ));
                facts.push(ServerFact::new(
                    "Memory",
                    get("memory_usage").unwrap_or_else(dash),
                    get("memory_limit").map(|it| format!("of {it} allowed")),
                ));
            }
            let count = |name: &str| counts.as_ref().and_then(|it| it.get(name).cloned());
            facts.push(ServerFact::new(
                "Tables",
                count("tables").unwrap_or_else(dash),
                count("views").map(|it| format!("{it} view{}", if it == "1" { "" } else { "s" })),
            ));
            facts.push(ServerFact::new(
                "Threads",
                settings.and_then(|it| it.get("threads").cloned()).unwrap_or_else(dash),
                None,
            ));
            let mut notes = Vec::new();
            if self.config.read_only && !memory {
                notes.push("Opened read-only.".to_string());
            }
            Ok(ServerOverview { facts, notes, measures: Vec::new() })
        })
    }
}
