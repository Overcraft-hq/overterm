//! MySQL — and MariaDB, which speaks its protocol — as a database connection
//! (Swift's `MySQLDriver`). Every statement goes as COM_QUERY: its values
//! come back as the server writes them in text, whatever their types, and a
//! write's OK says how many rows it changed (Swift sent writes as prepared
//! statements for that, and read their binary rows back into text).
//!
//! The protocol is spoken here (`wire`), not through a client library: the
//! maintained ones bring a TLS stack and a value model of their own, and
//! `rsa`, which carries an open advisory. TLS is rustls: Prefer and Require
//! encrypt without checking whose certificate it is; Verify Full checks it
//! and the host's name. A server without TLS is refused under Require and
//! Verify Full (Swift's MySQLNIO went on in plain), used in plain under
//! Prefer.

pub mod edit;
mod manage;
pub mod monitor;
mod rsa;
pub mod users;
pub mod wire;

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex as Plain, PoisonError};
use std::time::Instant;

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::SslMode;
use overterm_database::driver::{Answer, Driver, literal};
use overterm_database::monitoring::{
    self, LockWait, MonitorGap, MonitorPart, Monitored, Monitoring, ServerOverview, Session, Sizes,
    SlowQuery,
};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::{error_place, sql};
use overterm_database_tls::{ClientConfig, Trust};
use tokio::runtime::Handle;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

pub use rsa::encrypt_with as rsa_encrypt;

/// What a MySQL connection opens.
#[derive(Clone)]
pub struct MySqlConfig {
    /// Empty: 127.0.0.1.
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: Option<Zeroizing<String>>,
    /// Empty: none chosen.
    pub database: String,
    pub ssl_mode: SslMode,
    /// A private CA's bundle Verify Full checks against (DB-G10); empty, the
    /// system's.
    pub ca_file: String,
    /// The name TLS checks when `host` is a tunnel's local end.
    pub server_name: Option<String>,
    pub read_only: bool,
}

impl std::fmt::Debug for MySqlConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MySqlConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// The client's TLS for `mode`; `None` for Disable.
pub fn tls(mode: SslMode, ca_file: &str) -> Result<Option<Arc<ClientConfig>>, String> {
    let trust = match mode {
        SslMode::Disable => return Ok(None),
        SslMode::Prefer | SslMode::Require => Trust::Any { sni: true },
        SslMode::VerifyFull if ca_file.trim().is_empty() => Trust::System,
        SslMode::VerifyFull => Trust::Bundle(ca_file.trim().into()),
    };
    overterm_database_tls::client(&trust).map(Some)
}

/// The schemas the server keeps for itself, left out of the tree.
const SYSTEM: [&str; 4] = ["information_schema", "mysql", "performance_schema", "sys"];

pub struct MySqlDriver {
    config: MySqlConfig,
    runtime: Handle,
    /// One operation at a time: a Save's transaction must not have another
    /// read run inside it.
    connection: Arc<Mutex<Option<wire::Connection>>>,
    /// `CONNECTION_ID()`, read at connect: what Stop's `KILL QUERY` names.
    thread: Arc<Plain<Option<u64>>>,
    in_transaction: Arc<Plain<bool>>,
}

fn described(error: wire::Failure) -> String {
    match error {
        wire::Failure::Server(error) => error.message,
        wire::Failure::Io(error) => error,
    }
}

impl MySqlDriver {
    /// A driver whose I/O runs on `runtime`; its futures may be awaited anywhere.
    pub fn new(config: MySqlConfig, runtime: Handle) -> MySqlDriver {
        MySqlDriver {
            config,
            runtime,
            connection: Arc::new(Mutex::new(None)),
            thread: Arc::new(Plain::new(None)),
            in_transaction: Arc::new(Plain::new(false)),
        }
    }

    /// The connection's thread, as `CONNECTION_ID()` said at connect.
    pub fn thread_id(&self) -> Option<u64> {
        *self.thread.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The server's version, as its greeting said; `None` before connecting.
    pub fn server_version(&self) -> Option<String> {
        let guard = self.connection.try_lock().ok()?;
        guard.as_ref().map(|it| it.handshake.version.clone())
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
        self.spawn(async move {
            let mut guard = connection.lock().await;
            let open = guard.as_mut().ok_or(DatabaseError::NotConnected)?;
            let result = run(open, &sql, limit).await;
            *in_transaction.lock().unwrap_or_else(PoisonError::into_inner) = open.in_transaction();
            if open.is_broken() {
                *guard = None;
            }
            result
        })
    }

    fn texts(&self, sql: String, limit: usize) -> Answer<'static, Vec<Vec<String>>> {
        let rows = self.run_on(sql, limit);
        Box::pin(async move {
            Ok(rows
                .await?
                .rows
                .into_iter()
                .map(|row| row.into_iter().map(Option::unwrap_or_default).collect())
                .collect())
        })
    }
}

async fn run(
    connection: &mut wire::Connection,
    sql: &str,
    limit: usize,
) -> Result<QueryResult, DatabaseError> {
    let started = Instant::now();
    let outcome = match connection.query(sql, limit).await {
        Ok(outcome) => outcome,
        Err(wire::Failure::Server(error)) => {
            let place = error_place::mysql(&error.message, sql);
            return Err(DatabaseError::Failed(error.message, place));
        }
        Err(wire::Failure::Io(error)) => return Err(DatabaseError::failed(error)),
    };
    let mut result = QueryResult {
        columns: outcome.columns.iter().map(|it| it.name.clone()).collect(),
        types: outcome.columns.iter().map(|it| wire::type_name(it.kind)).collect(),
        rows: outcome.rows,
        truncated: outcome.truncated,
        // A write's count, as Swift's (which asked only for writes).
        affected: outcome.affected.filter(|_| !sql::only_reads(sql)),
        ..QueryResult::default()
    };
    if !result.has_rows() {
        result.message = Some("Done".into());
    }
    result.duration = started.elapsed();
    Ok(result)
}

/// The schemas the person made, the connection's own database first.
pub fn user_schemas(names: Vec<String>, own: &str) -> Vec<String> {
    let mut user: Vec<String> =
        names.into_iter().filter(|it| !SYSTEM.contains(&it.as_str())).collect();
    user.sort_by(|a, b| (a != own, a).cmp(&(b != own, b)));
    user
}

impl Driver for MySqlDriver {
    fn connect(&self) -> Answer<'_, ()> {
        let config = self.config.clone();
        let connection = self.connection.clone();
        let thread = self.thread.clone();
        self.spawn(async move {
            let mut guard = connection.lock().await;
            if guard.is_some() {
                return Ok(());
            }
            let mut opened = wire::Connection::open(&config)
                .await
                .map_err(|it| DatabaseError::failed(described(it)))?;
            if config.read_only {
                // One the server wouldn't make so is not opened.
                if let Err(error) = opened.query("SET SESSION TRANSACTION READ ONLY", 0).await {
                    opened.close().await;
                    return Err(DatabaseError::not_made_read_only(&described(error)));
                }
            }
            // Its thread, known before anything runs: Stop kills its query
            // from another connection (DB-U3).
            let id = opened.query("SELECT CONNECTION_ID()", 1).await.ok();
            let id = id
                .and_then(|it| it.rows.first().and_then(|row| row.first().cloned().flatten()))
                .and_then(|it| it.parse().ok());
            *thread.lock().unwrap_or_else(PoisonError::into_inner) = id;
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
        let names = self.texts("SHOW DATABASES".into(), 10_000);
        let own = self.config.database.clone();
        Box::pin(async move {
            let names = names.await?.into_iter().filter_map(|row| row.into_iter().next());
            Ok(user_schemas(names.collect(), &own))
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        let rows = self.texts(
            format!(
                "SELECT table_name, table_type FROM information_schema.tables WHERE table_schema = {} ORDER BY table_name",
                literal(schema)
            ),
            100_000,
        );
        Box::pin(async move {
            Ok(rows
                .await?
                .into_iter()
                .map(|row| CatalogTable {
                    schema: schema.to_string(),
                    name: row.first().cloned().unwrap_or_default(),
                    is_view: row.get(1).map(String::as_str) == Some("VIEW"),
                    detail: None,
                })
                .collect())
        })
    }

    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        let rows = self.texts(
            format!(
                "SELECT table_name, column_name, column_type, is_nullable FROM information_schema.columns\nWHERE table_schema = {} ORDER BY table_name, ordinal_position",
                literal(schema)
            ),
            1_000_000,
        );
        Box::pin(async move {
            let text = |row: &[String], at: usize| row.get(at).cloned().unwrap_or_default();
            Ok(rows
                .await?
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

    /// Stop: `KILL QUERY` from a second connection made for it and closed
    /// after — the first is busy with the statement. A user may always kill
    /// its own threads' queries.
    fn cancel_running(&self) -> Option<Answer<'_, ()>> {
        let config = self.config.clone();
        let thread = self.thread_id();
        Some(self.spawn(async move {
            let thread =
                thread.ok_or(DatabaseError::failed("This connection's thread wasn't read."))?;
            let mut other = wire::Connection::open(&config)
                .await
                .map_err(|it| DatabaseError::failed(described(it)))?;
            let answer = other.query(&format!("KILL QUERY {thread}"), 1).await;
            other.close().await;
            answer.map(|_| ()).map_err(|it| DatabaseError::failed(described(it)))
        }))
    }

    /// The server's own word, from its last OK's status.
    fn in_transaction(&self) -> Option<bool> {
        Some(*self.in_transaction.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn editing(&self) -> Option<&dyn overterm_database::editing::TableEditing> {
        Some(self)
    }

    fn user_management(&self) -> Option<&dyn overterm_database::users::UserManagement> {
        Some(self)
    }
}

impl MySqlDriver {
    /// Whether the server is MariaDB, by its version: the greeting's, else asked.
    async fn is_mariadb(&self) -> bool {
        let version = match self.server_version() {
            Some(version) => version,
            None => self
                .execute("SELECT VERSION()", 1)
                .await
                .ok()
                .and_then(|it| it.rows.into_iter().next())
                .and_then(|row| row.into_iter().next().flatten())
                .unwrap_or_default(),
        };
        version.contains("MariaDB")
    }

    async fn read(&self, sql: &str) -> Result<QueryResult, DatabaseError> {
        self.execute(sql, 10_000).await
    }
}

/// MySQL's and MariaDB's Server page, from information_schema,
/// performance_schema and the mysql schema, through the driver's one
/// connection (Swift's `MySQLDriver` monitoring): every part.
impl Monitoring for MySqlDriver {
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
            let status = self.read(monitor::STATUS_SQL).await?;
            let variables = self.read(monitor::VARIABLES_SQL).await?;
            let replica = self.read(monitor::REPLICA_SQL).await.ok();
            Ok(monitor::overview(&status, &variables, replica.as_ref()))
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async move {
            Ok(Monitored::Value(monitor::activity(&self.read(monitor::ACTIVITY_SQL).await?)))
        })
    }

    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        Box::pin(async move {
            let settings = self.read(monitor::SLOW_SETTINGS_SQL).await?;
            let rows = monitoring::ResultRow::rows(&settings);
            let settings = rows.first();
            if settings.is_some_and(|it| it.bool("ps")) {
                return match self.read(&monitor::digest_sql()).await {
                    Ok(result) => Ok(Monitored::Value(monitoring::slow_queries_of(&result))),
                    Err(error) if monitor::is_privilege(&error.to_string()) => {
                        Ok(Monitored::Unavailable(MonitorGap {
                            reason: format!("This user can't read performance_schema: {error}"),
                            fix: Some("GRANT SELECT ON performance_schema.* TO <this user>; (by an administrator)".into()),
                        }))
                    }
                    Err(error) => Err(error),
                };
            }
            // MariaDB keeps it off by default; its slow log can be a table.
            let to_table = settings
                .and_then(|it| it.get("output"))
                .is_some_and(|it| it.to_uppercase().contains("TABLE"));
            if to_table && settings.is_some_and(|it| it.bool("slow")) {
                return match self.read(monitor::SLOW_LOG_SQL).await {
                    Ok(result) => Ok(Monitored::Value(monitoring::slow_queries_of(&result))),
                    Err(error) if monitor::is_privilege(&error.to_string()) => {
                        Ok(Monitored::gap(&format!("This user can't read mysql.slow_log: {error}")))
                    }
                    Err(error) => Err(error),
                };
            }
            Ok(Monitored::Unavailable(monitor::performance_schema_off(self.is_mariadb().await)))
        })
    }

    fn locks(&self) -> Answer<'_, Monitored<Vec<LockWait>>> {
        Box::pin(async move {
            let mariadb = self.is_mariadb().await;
            if !mariadb {
                let answer = self.read(monitor::PERFORMANCE_SCHEMA_SQL).await?;
                let on =
                    monitoring::ResultRow::rows(&answer).first().is_some_and(|it| it.bool("ps"));
                if !on {
                    return Ok(Monitored::Unavailable(monitor::performance_schema_off(false)));
                }
            }
            let sql = if mariadb { monitor::MARIA_LOCKS_SQL } else { monitor::MYSQL_LOCKS_SQL };
            match self.read(sql).await {
                Ok(result) => Ok(Monitored::Value(monitoring::locks_of(&result))),
                Err(error) if monitor::is_privilege(&error.to_string()) => {
                    Ok(Monitored::Unavailable(MonitorGap {
                        reason: format!("This user can't read who waits on whom: {error}"),
                        fix: Some(
                            if mariadb {
                                "GRANT PROCESS ON *.* TO <this user>;"
                            } else {
                                "GRANT SELECT ON performance_schema.* TO <this user>;"
                            }
                            .into(),
                        ),
                    }))
                }
                Err(error) => Err(error),
            }
        })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async move {
            let mut sizes = Sizes::default();
            let tables = monitor::table_sizes_sql();
            let indexes = monitor::index_sizes_sql();
            for (part, sql) in [
                ("Databases", monitor::DATABASE_SIZES_SQL),
                ("Tables", tables.as_str()),
                ("Indexes", indexes.as_str()),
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
            if !self.is_mariadb().await {
                sizes.notes.push(monitor::MYSQL_SIZES_NOTE.into());
            }
            Ok(Monitored::Value(sizes))
        })
    }

    /// `KILL QUERY` or `KILL`, never of this connection's own thread nor on
    /// a read-only connection.
    fn stop_session<'a>(&'a self, session: &'a str, terminate: bool) -> Answer<'a, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly(
                    if terminate { "KILL" } else { "KILL QUERY" }.into(),
                ));
            }
            let Ok(id) = session.parse::<u64>() else {
                return Err(DatabaseError::failed(format!("No session {session}.")));
            };
            if Some(id) == self.thread_id() {
                return Err(DatabaseError::failed("That is this connection's own session."));
            }
            let statement =
                if terminate { format!("KILL {id}") } else { format!("KILL QUERY {id}") };
            self.execute(&statement, 10_000).await.map(|_| ())
        })
    }

    fn session_stops(&self, session: &Session) -> Option<Vec<monitoring::SessionStop>> {
        Some(monitoring::SessionStop::sql(session, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_own_database_comes_first_and_the_systems_go() {
        let names = ["sys", "b", "shop", "a", "mysql", "information_schema", "performance_schema"];
        let made = user_schemas(names.iter().map(|it| it.to_string()).collect(), "shop");
        assert_eq!(made, ["shop", "a", "b"]);
        let made = user_schemas(vec!["b".into(), "a".into()], "");
        assert_eq!(made, ["a", "b"]);
    }

    #[test]
    fn tls_follows_the_mode() {
        assert!(tls(SslMode::Disable, "").unwrap().is_none());
        assert!(tls(SslMode::Require, "").unwrap().is_some());
        assert!(tls(SslMode::VerifyFull, "/nonexistent/ca.pem").is_err());
    }
}
