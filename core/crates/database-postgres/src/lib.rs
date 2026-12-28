//! PostgreSQL — and Redshift, which speaks its protocol — as a database
//! connection (Swift's `PostgresDriver`). Statements go as simple queries:
//! every value comes back as the server writes it in text, as psql shows it,
//! whatever its type.
//!
//! The protocol is spoken here over `postgres-protocol`'s messages: the row
//! description's type of each column is wanted (a client library's simple
//! query drops it), and the ready-for-query status says whether a transaction
//! is open. TLS is rustls: Prefer and Require encrypt without checking whose
//! certificate it is, as libpq does; Verify Full checks it and the host's name.

pub mod edit;
mod manage;
pub mod monitor;
mod tls;
pub mod users;
mod wire;

use std::future::Future;
use std::hash::{BuildHasher, Hasher};
use std::pin::Pin;
use std::sync::{Arc, Mutex as Plain, PoisonError};
use std::time::Instant;

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::{Kind, SslMode};
use overterm_database::driver::{Answer, Driver, literal};
use overterm_database::monitoring::{
    self, LockWait, MonitorGap, MonitorPart, Monitored, Monitoring, ServerOverview, Session, Sizes,
    SlowQuery,
};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::{error_place, sql};
use tokio::runtime::Handle;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

pub use wire::type_name;

/// What a PostgreSQL connection opens.
#[derive(Clone)]
pub struct PostgresConfig {
    /// Postgres or Redshift.
    pub kind: Kind,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: Option<Zeroizing<String>>,
    /// Empty: the user's own.
    pub database: String,
    pub ssl_mode: SslMode,
    /// A private CA's bundle Verify Full checks against (DB-G10); empty, the
    /// system's.
    pub ca_file: String,
    /// The name TLS checks when `host` is a tunnel's local end.
    pub server_name: Option<String>,
    pub read_only: bool,
}

impl std::fmt::Debug for PostgresConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PostgresConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

pub struct PostgresDriver {
    config: PostgresConfig,
    runtime: Handle,
    /// One operation at a time: a Save's BEGIN, statements and COMMIT must not
    /// have another read between them.
    connection: Arc<Mutex<Option<wire::Connection>>>,
    /// The backend this connection's statements run in, read at connect.
    backend: Arc<Plain<Option<i64>>>,
    /// Whether the last statement left a transaction open.
    in_transaction: Arc<Plain<bool>>,
    /// `server_version_num`, read once when the page first needs it.
    version: Plain<Option<i64>>,
}

fn failure(error: wire::Failure) -> DatabaseError {
    match error {
        wire::Failure::Server(error) => DatabaseError::failed(described(&error)),
        wire::Failure::Io(error) => DatabaseError::failed(error),
    }
}

impl PostgresDriver {
    /// A driver whose I/O runs on `runtime`; its futures may be awaited anywhere.
    pub fn new(config: PostgresConfig, runtime: Handle) -> PostgresDriver {
        PostgresDriver {
            config,
            runtime,
            connection: Arc::new(Mutex::new(None)),
            backend: Arc::new(Plain::new(None)),
            in_transaction: Arc::new(Plain::new(false)),
            version: Plain::new(None),
        }
    }

    /// The backend's process id, as `pg_backend_pid()` said at connect.
    pub fn backend_pid(&self) -> Option<i64> {
        *self.backend.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn spawn<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T, DatabaseError>> + Send + 'static,
    ) -> Answer<'static, T> {
        let running = self.runtime.spawn(work);
        Box::pin(async move {
            running.await.unwrap_or_else(|_| {
                Err(DatabaseError::failed("The connection's task ended before it answered."))
            })
        })
    }

    fn run_on(&self, sql: String, limit: usize) -> Answer<'static, QueryResult> {
        let connection = self.connection.clone();
        let in_transaction = self.in_transaction.clone();
        let kind = self.config.kind;
        self.spawn(async move {
            let mut guard = connection.lock().await;
            let open = guard.as_mut().ok_or(DatabaseError::NotConnected)?;
            let result = run(open, &sql, limit, kind).await;
            *in_transaction.lock().unwrap_or_else(PoisonError::into_inner) = open.in_transaction();
            if open.is_broken() {
                *guard = None;
            }
            result
        })
    }
}

/// What the server said when it refused: its message, then its detail and hint.
fn described(error: &wire::ServerError) -> String {
    let detail = error.detail.as_ref().map(|it| format!(" — {it}")).unwrap_or_default();
    let hint = error.hint.as_ref().map(|it| format!(" ({it})")).unwrap_or_default();
    format!("{}{detail}{hint}", error.message)
}

async fn run(
    connection: &mut wire::Connection,
    sql: &str,
    limit: usize,
    kind: Kind,
) -> Result<QueryResult, DatabaseError> {
    let started = Instant::now();
    let mut result = match connection.simple_query(sql, limit).await {
        Ok(result) => result,
        Err(wire::Failure::Server(error)) => {
            let place = error_place::postgres(error.position.as_deref(), sql);
            return Err(DatabaseError::Failed(described(&error), place));
        }
        Err(wire::Failure::Io(error)) => return Err(DatabaseError::failed(error)),
    };
    // No rows, no row description to read the columns from: for a read, ask
    // for them by making it a view for a moment.
    if result.rows.is_empty()
        && sql::only_reads(sql)
        && ["SELECT", "WITH", "VALUES", "TABLE"].contains(&sql::verb(sql).as_str())
    {
        let (columns, types) = describe(connection, sql, kind).await;
        result.columns = columns;
        result.types = types;
    }
    if !result.has_rows() {
        result.message = Some("Done".into());
    }
    result.duration = started.elapsed();
    Ok(result)
}

/// A read's columns, without its rows: a temporary view's attributes.
async fn describe(
    connection: &mut wire::Connection,
    statement: &str,
    kind: Kind,
) -> (Vec<String>, Vec<String>) {
    if kind != Kind::Postgres {
        return (Vec::new(), Vec::new());
    }
    let name = format!(
        "overterm_describe_{}",
        std::collections::hash_map::RandomState::new().build_hasher().finish() as u32
    );
    let body = statement.trim().trim_matches(';');
    if connection.simple_query(&format!("CREATE TEMP VIEW {name} AS {body}"), 0).await.is_err() {
        return (Vec::new(), Vec::new());
    }
    let read = connection
        .simple_query(
            &format!(
                "SELECT attname, format_type(atttypid, atttypmod) FROM pg_attribute WHERE attrelid = '{name}'::regclass AND attnum > 0 ORDER BY attnum"
            ),
            10_000,
        )
        .await;
    let _ = connection.simple_query(&format!("DROP VIEW IF EXISTS {name}"), 0).await;
    let rows = read.map(|it| it.rows).unwrap_or_default();
    let text =
        |row: &Vec<Option<String>>, at: usize| row.get(at).cloned().flatten().unwrap_or_default();
    (rows.iter().map(|row| text(row, 0)).collect(), rows.iter().map(|row| text(row, 1)).collect())
}

impl Driver for PostgresDriver {
    fn connect(&self) -> Answer<'_, ()> {
        let config = self.config.clone();
        let connection = self.connection.clone();
        let backend = self.backend.clone();
        self.spawn(async move {
            let mut guard = connection.lock().await;
            if guard.is_some() {
                return Ok(());
            }
            let mut opened = wire::Connection::open(&config).await.map_err(failure)?;
            if config.read_only {
                // Nothing else keeps this connection to reading: one the
                // server wouldn't make so is not opened.
                if let Err(error) = opened
                    .simple_query("SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY", 0)
                    .await
                {
                    opened.close().await;
                    let words = match error {
                        wire::Failure::Server(error) => described(&error),
                        wire::Failure::Io(error) => error,
                    };
                    return Err(DatabaseError::not_made_read_only(&words));
                }
            }
            // Its backend, known before anything runs: Stop cancels it from
            // another connection (DB-U3).
            let pid = opened.simple_query("SELECT pg_backend_pid()", 1).await.ok();
            let pid = pid
                .and_then(|it| it.rows.first().and_then(|row| row.first().cloned().flatten()))
                .and_then(|it| it.parse().ok());
            *backend.lock().unwrap_or_else(PoisonError::into_inner) = pid;
            *guard = Some(opened);
            Ok(())
        })
    }

    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        let connection = self.connection.clone();
        let running = self.runtime.spawn(async move {
            if let Some(mut open) = connection.lock().await.take() {
                open.close().await;
            }
        });
        Box::pin(async move {
            let _ = running.await;
        })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        self.run_on(sql.to_string(), limit)
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        let rows = self.run_on(
            "SELECT schema_name FROM information_schema.schemata\nWHERE schema_name NOT IN ('pg_catalog', 'information_schema') AND schema_name NOT LIKE 'pg\\_%'\nORDER BY schema_name = 'public' DESC, schema_name".into(),
            10_000,
        );
        Box::pin(async move {
            Ok(rows
                .await?
                .rows
                .into_iter()
                .filter_map(|row| row.into_iter().next().flatten())
                .collect())
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        let rows = self.run_on(
            format!(
                "SELECT table_name, table_type FROM information_schema.tables\nWHERE table_schema = {} ORDER BY table_name",
                literal(schema)
            ),
            100_000,
        );
        Box::pin(async move {
            Ok(rows
                .await?
                .rows
                .into_iter()
                .map(|row| CatalogTable {
                    schema: schema.to_string(),
                    name: row.first().cloned().flatten().unwrap_or_default(),
                    is_view: row.get(1).cloned().flatten().as_deref() == Some("VIEW"),
                    detail: None,
                })
                .collect())
        })
    }

    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        let rows = self.run_on(
            format!(
                "SELECT table_name, column_name, data_type, is_nullable FROM information_schema.columns\nWHERE table_schema = {} ORDER BY table_name, ordinal_position",
                literal(schema)
            ),
            1_000_000,
        );
        Box::pin(async move {
            let text = |row: &Vec<Option<String>>, at: usize| {
                row.get(at).cloned().flatten().unwrap_or_default()
            };
            Ok(rows
                .await?
                .rows
                .iter()
                .map(|row| CatalogColumn {
                    table: text(row, 0),
                    name: text(row, 1),
                    kind: text(row, 2),
                    nullable: text(row, 3) == "YES",
                })
                .collect())
        })
    }

    /// Stop: `pg_cancel_backend` from a second connection made for it and
    /// closed after — the first is busy with the statement. A role may always
    /// cancel its own backends.
    fn cancel_running(&self) -> Option<Answer<'_, ()>> {
        let config = self.config.clone();
        let pid = self.backend_pid();
        Some(self.spawn(async move {
            let pid = pid.ok_or(DatabaseError::failed("This connection's backend wasn't read."))?;
            let mut other = wire::Connection::open(&config).await.map_err(failure)?;
            let answer = other.simple_query(&format!("SELECT pg_cancel_backend({pid})"), 1).await;
            other.close().await;
            let answer = answer.map_err(failure)?;
            let said = answer.rows.first().and_then(|row| row.first().cloned().flatten());
            if !matches!(said.as_deref(), Some("t" | "true")) {
                return Err(DatabaseError::failed("The server didn't cancel it."));
            }
            Ok(())
        }))
    }

    /// The server's own word, from its last ready-for-query.
    fn in_transaction(&self) -> Option<bool> {
        Some(*self.in_transaction.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    /// Redshift declares primary keys but never enforces them: a "key" may
    /// find two rows, so its rows aren't edited.
    fn editing(&self) -> Option<&dyn overterm_database::editing::TableEditing> {
        edit::edits_rows(self.config.kind).then_some(self as _)
    }

    fn user_management(&self) -> Option<&dyn overterm_database::users::UserManagement> {
        Some(self)
    }
}

impl PostgresDriver {
    fn is_redshift(&self) -> bool {
        self.config.kind == Kind::Redshift
    }

    /// The server's version number, once; 0 when it couldn't be read.
    async fn version_number(&self) -> i64 {
        if let Some(known) = *self.version.lock().unwrap_or_else(PoisonError::into_inner) {
            return known;
        }
        let Ok(result) = self.execute(monitor::IDENTIFY_SQL, 1).await else { return 0 };
        let number = result
            .rows
            .first()
            .and_then(|row| row.get(1).cloned().flatten())
            .and_then(|it| it.parse::<i64>().ok());
        *self.version.lock().unwrap_or_else(PoisonError::into_inner) = number;
        number.unwrap_or(0)
    }
}

/// PostgreSQL's (and Redshift's) Server page, from its statistics views and
/// catalog, through the driver's one connection (Swift's `PostgresDriver`
/// monitoring): every part. Redshift asks its own system tables.
impl Monitoring for PostgresDriver {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![
            MonitorPart::Overview,
            MonitorPart::Activity,
            MonitorPart::SlowQueries,
            MonitorPart::Locks,
            MonitorPart::Sizes,
        ]
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async move {
            let redshift = self.is_redshift();
            let sql = if redshift { monitor::REDSHIFT_OVERVIEW_SQL } else { monitor::OVERVIEW_SQL };
            Ok(monitor::overview(&self.execute(sql, 10_000).await?, redshift))
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async move {
            let sql = if self.is_redshift() {
                monitor::REDSHIFT_ACTIVITY_SQL
            } else {
                monitor::ACTIVITY_SQL
            };
            Ok(Monitored::Value(monitor::activity(&self.execute(sql, 10_000).await?)))
        })
    }

    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        Box::pin(async move {
            if self.is_redshift() {
                return Ok(match self.execute(monitor::REDSHIFT_SLOW_SQL, 10_000).await {
                    Ok(result) => Monitored::Value(monitoring::slow_queries_of(&result)),
                    Err(error) => Monitored::gap(&format!(
                        "Redshift's sys_query_history couldn't be read: {error}"
                    )),
                });
            }
            let version = self.version_number().await;
            let installed = self.execute(monitor::STATEMENTS_INSTALLED_SQL, 10_000).await?;
            if installed.rows.is_empty() {
                return Ok(Monitored::Unavailable(monitor::statements_missing(
                    &self.config.database,
                )));
            }
            match self.execute(&monitor::slow_sql(version), 10_000).await {
                Ok(result) => Ok(Monitored::Value(monitoring::slow_queries_of(&result))),
                // Installed, but not preloaded: the view refuses to be read.
                Err(error) if error.to_string().contains("shared_preload_libraries") => {
                    Ok(Monitored::Unavailable(MonitorGap {
                        reason: format!("pg_stat_statements is installed but not loaded: {error}"),
                        fix: Some("shared_preload_libraries = 'pg_stat_statements' in postgresql.conf, then restart the server".into()),
                    }))
                }
                Err(error) => Err(error),
            }
        })
    }

    fn locks(&self) -> Answer<'_, Monitored<Vec<LockWait>>> {
        Box::pin(async move {
            let sql =
                if self.is_redshift() { monitor::REDSHIFT_LOCKS_SQL } else { monitor::LOCKS_SQL };
            Ok(Monitored::Value(monitoring::locks_of(&self.execute(sql, 10_000).await?)))
        })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async move {
            let mut sizes = Sizes::default();
            if self.is_redshift() {
                match self.execute(monitor::REDSHIFT_TABLES_SQL, 10_000).await {
                    Ok(result) => sizes.tables = monitoring::sizes_of(&result),
                    Err(error) => sizes.notes.push(format!("Tables: {error}")),
                }
                sizes.notes.push(monitor::REDSHIFT_SIZES_NOTE.into());
                return Ok(Monitored::Value(sizes));
            }
            for (part, sql) in [
                ("Databases", monitor::DATABASE_SIZES_SQL),
                ("Tables", monitor::TABLE_SIZES_SQL),
                ("Indexes", monitor::INDEX_SIZES_SQL),
            ] {
                match self.execute(sql, 200).await {
                    Ok(result) => {
                        let entries = monitoring::sizes_of(&result);
                        match part {
                            "Databases" => sizes.databases = entries,
                            "Tables" => sizes.tables = entries,
                            _ => sizes.indexes = entries,
                        }
                    }
                    Err(error) => sizes.notes.push(format!("{part}: {error}")),
                }
            }
            Ok(Monitored::Value(sizes))
        })
    }

    /// `pg_cancel_backend` or `pg_terminate_backend`, never of this
    /// connection's own backend nor on a read-only connection.
    fn stop_session<'a>(&'a self, session: &'a str, terminate: bool) -> Answer<'a, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly(
                    if terminate { "terminating a session" } else { "cancelling a statement" }
                        .into(),
                ));
            }
            let Ok(pid) = session.parse::<i64>() else {
                return Err(DatabaseError::failed(format!("No session {session}.")));
            };
            if Some(pid) == self.backend_pid() {
                return Err(DatabaseError::failed("That is this connection's own session."));
            }
            let function = if terminate { "pg_terminate_backend" } else { "pg_cancel_backend" };
            let answer = self.execute(&format!("SELECT {function}({pid})"), 10_000).await?;
            let said = answer.rows.first().and_then(|row| row.first().cloned().flatten());
            if !matches!(said.as_deref(), Some("t" | "true")) {
                return Err(DatabaseError::failed(format!(
                    "{pid} wasn't {} — it has ended, or isn't this user's to signal (pg_signal_backend).",
                    if terminate { "terminated" } else { "cancelled" }
                )));
            }
            Ok(())
        })
    }
}
