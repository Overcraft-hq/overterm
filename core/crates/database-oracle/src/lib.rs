//! Oracle Database as a database connection (Swift's `OracleDriver`, which
//! spoke through OracleNIO). Oracle's protocol is spoken here — TNS packets,
//! TTC messages, the O5LOGON sign-in — with no Instant Client, ported from
//! OracleNIO 1.0.0-rc.4 (Apache-2.0; Acknowledgements lists it), itself after
//! python-oracledb's thin mode.
//!
//! The connection's Database field is the service name — a SID when its
//! `location` is `sid` ([`SID_MARKER`]). TLS is TCPS from the first byte:
//! Oracle doesn't negotiate, so Prefer is plain. Each statement commits on
//! its own; a read-only connection runs each inside `SET TRANSACTION READ
//! ONLY` and rolls it back after — the server's refusal behind the text's.

pub mod auth;
pub mod buf;
pub mod connection;
pub mod edit;
mod manage;
pub mod monitor;
pub mod packet;
pub mod request;
pub mod response;
pub mod types;
pub mod users;
pub mod users_read;

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex as Plain, PoisonError};
use std::time::Instant;

use base64::Engine;
use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::SslMode;
use overterm_database::console::oracle as text;
use overterm_database::driver::{Answer, Driver, literal};
use overterm_database::monitoring::{
    self, LockWait, MonitorPart, Monitored, Monitoring, ServerOverview, Session as Activity,
    SessionStop, Sizes, SlowQuery,
};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database_tls::Trust;
use tokio::runtime::Handle;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

use crate::connection::{Connection, Failure, Settings};
use crate::request::{Kind, Target};

/// The `location` that makes the Database field a SID.
pub const SID_MARKER: &str = "sid";
/// What the session calls its program (v$session's PROGRAM, MODULE).
pub const PROGRAM: &str = "Overterm";

/// What an Oracle connection opens.
#[derive(Clone)]
pub struct OracleConfig {
    pub host: String,
    /// `None`: 1521.
    pub port: Option<u16>,
    pub user: String,
    pub password: Option<Zeroizing<String>>,
    /// The service name, or the SID.
    pub database: String,
    pub sid: bool,
    pub ssl_mode: SslMode,
    /// A private CA's bundle Verify Full checks against; empty, the system's.
    pub ca_file: String,
    /// The name TLS checks when `host` is a tunnel's local end.
    pub server_name: Option<String>,
    pub read_only: bool,
}

impl std::fmt::Debug for OracleConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OracleConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("database", &self.database)
            .finish_non_exhaustive()
    }
}

impl OracleConfig {
    fn host(&self) -> String {
        let host = self.host.trim();
        if host.is_empty() { "127.0.0.1".into() } else { host.into() }
    }

    fn port(&self) -> u16 {
        self.port.unwrap_or(1521)
    }

    fn place(&self) -> String {
        format!("{}:{}", self.host(), self.port())
    }
}

/// The session and what it has turned on.
struct Session {
    connection: Option<Connection>,
    output_enabled: bool,
}

pub struct OracleDriver {
    config: OracleConfig,
    runtime: Handle,
    /// One operation at a time: a Save's statements then its COMMIT.
    session: Arc<Mutex<Session>>,
    /// AUTH_SESSION_ID: this connection's own SID.
    own_session: Arc<Plain<Option<String>>>,
}

impl OracleDriver {
    /// A driver whose I/O runs on `runtime`; its futures may be awaited anywhere.
    pub fn new(config: OracleConfig, runtime: Handle) -> OracleDriver {
        OracleDriver {
            config,
            runtime,
            session: Arc::new(Mutex::new(Session { connection: None, output_enabled: false })),
            own_session: Arc::new(Plain::new(None)),
        }
    }

    /// This connection's own SID, as the server said at sign-in.
    pub fn own_session(&self) -> Option<String> {
        self.own_session.lock().unwrap_or_else(PoisonError::into_inner).clone()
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

    fn texts(&self, sql: String, limit: usize) -> Answer<'static, Vec<Vec<Option<String>>>> {
        let config = self.config.clone();
        let session = self.session.clone();
        self.spawn(async move {
            let mut guard = session.lock().await;
            Ok(executing(&config, &mut guard, &sql, limit).await?.rows)
        })
    }
}

/// The client's TLS for `mode`; `None` for Disable and Prefer (Oracle's TLS
/// starts with the first byte: nothing to prefer).
pub fn tls(
    mode: SslMode,
    ca_file: &str,
) -> Result<Option<Arc<overterm_database_tls::ClientConfig>>, String> {
    let trust = match mode {
        SslMode::Disable | SslMode::Prefer => return Ok(None),
        SslMode::Require => Trust::Any { sni: true },
        SslMode::VerifyFull if ca_file.trim().is_empty() => Trust::System,
        SslMode::VerifyFull => Trust::Bundle(ca_file.trim().into()),
    };
    overterm_database_tls::client(&trust).map(Some)
}

/// This machine's name for the connect data, as `hostname` says it.
fn machine() -> String {
    ["HOSTNAME", "COMPUTERNAME"]
        .iter()
        .find_map(|it| std::env::var(it).ok().filter(|it| !it.is_empty()))
        .unwrap_or_else(|| "localhost".into())
}

fn os_user() -> String {
    ["USER", "USERNAME"]
        .iter()
        .find_map(|it| std::env::var(it).ok().filter(|it| !it.is_empty()))
        .unwrap_or_else(|| "unknown".into())
}

/// The computer's offset from UTC now, as `ALTER SESSION SET TIME_ZONE` takes it.
fn time_zone() -> String {
    let seconds = jiff::tz::TimeZone::system().to_offset(jiff::Timestamp::now()).seconds();
    let sign = if seconds < 0 { '-' } else { '+' };
    let seconds = seconds.unsigned_abs();
    format!("{sign}{:02}:{:02}", seconds / 3600, seconds % 3600 / 60)
}

fn connection_id() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

async fn open(config: &OracleConfig) -> Result<Connection, DatabaseError> {
    let service = config.database.trim();
    if service.is_empty() {
        return Err(DatabaseError::failed(
            "The service name, please — FREEPDB1, XEPDB1, ORCLPDB1, or your database's (Database field).",
        ));
    }
    let host = config.host();
    let tls = tls(config.ssl_mode, &config.ca_file).map_err(DatabaseError::failed)?;
    let name = config.server_name.clone().unwrap_or_else(|| host.clone());
    let settings = Settings {
        target: Target {
            host: host.clone(),
            port: config.port(),
            tls: tls.is_some(),
            service: service.into(),
            sid: config.sid,
            dn_match: config.ssl_mode == SslMode::VerifyFull,
            program: PROGRAM.into(),
            machine: machine(),
            os_user: os_user(),
            connection_id: connection_id(),
        },
        user: config.user.clone(),
        password: config.password.clone().unwrap_or_default(),
        tls: tls.map(|it| (it, name)),
        time_zone: time_zone(),
    };
    Connection::open(&settings)
        .await
        .map_err(|it| DatabaseError::failed(describe(&it, config, true)))
}

/// A failure in plain words: nobody at the address, no such host, the
/// listener not knowing the service, a refused sign-in, TLS (Swift's
/// `OracleDriver.describe`).
pub fn describe(failure: &Failure, config: &OracleConfig, connecting: bool) -> String {
    let place = config.place();
    let service = config.database.trim();
    match failure {
        Failure::Server(error) => explain(error.number, &error.message, &place, service),
        Failure::Refused(Some(number), text) => explain(*number, text, &place, service),
        Failure::Refused(None, _) if connecting => format!(
            "Oracle's listener at {place} closed the connection before signing in — most often it doesn't serve “{service}” (ORA-12514): check the service name (lsnrctl services lists them; Oracle Free's is FREEPDB1, XE's XEPDB1), or SID if it is one."
        ),
        Failure::Refused(None, text) => text.clone(),
        Failure::Io(text) if text.starts_with("TLS failed") => format!(
            "TLS failed with {place}: {} — turn SSL off for a listener that speaks plain TCP, or Require to not verify a self-signed certificate.",
            text.trim_start_matches("TLS failed: ")
        ),
        Failure::Io(text) if text.contains("lookup") || text.contains("nodename nor servname") => {
            format!("There's no host {} — check the name.", config.host())
        }
        Failure::Io(text) => text.clone(),
    }
}

/// ORA- errors a person meets connecting, said in Overterm's words with
/// Oracle's own beside them (Swift's `OracleErrors.explain`).
pub fn explain(number: u32, message: &str, place: &str, service: &str) -> String {
    match number {
        1017 => format!("Oracle refused the user or password ({message})."),
        28000 => format!(
            "The account is locked ({message}) — a DBA unlocks it: ALTER USER … ACCOUNT UNLOCK."
        ),
        28001 => format!(
            "The password has expired ({message}) — change it in SQL*Plus or SQL Developer first."
        ),
        12514 => format!(
            "The listener at {place} doesn't know the service {} — check the service name (lsnrctl services lists them; Oracle Free's is FREEPDB1, XE's XEPDB1).",
            if service.is_empty() { "named".to_string() } else { format!("“{service}”") }
        ),
        12505 => format!(
            "The listener at {place} doesn't know the SID “{service}” — a pluggable database is a service name, not a SID."
        ),
        12541 => format!("No listener at {place} — is Oracle running, and on that port?"),
        12545 => format!("There's no host for {place} — check the name."),
        1033 | 1034 => {
            format!("Oracle at {place} isn't open yet ({message}) — it may still be starting.")
        }
        _ => message.to_string(),
    }
}

/// One console statement on the session, opened first if it isn't.
async fn executing(
    config: &OracleConfig,
    session: &mut Session,
    sql: &str,
    limit: usize,
) -> Result<QueryResult, DatabaseError> {
    let started = Instant::now();
    if config.read_only && !text::only_reads(sql) {
        return Err(DatabaseError::ReadOnly(text::verb(sql)));
    }
    let mut result = match text::described(sql) {
        Some((owner, name)) => describe_object(config, session, owner, &name).await?,
        None => run(config, session, &text::prepared(sql), limit).await?,
    };
    result.duration = started.elapsed();
    Ok(result)
}

fn connection(session: &mut Session) -> Result<&mut Connection, DatabaseError> {
    session.connection.as_mut().ok_or(DatabaseError::NotConnected)
}

/// The statement run as Swift's `run`: DBMS_OUTPUT on before a block, a
/// read-only transaction around it, its output after.
async fn run(
    config: &OracleConfig,
    session: &mut Session,
    sql: &str,
    limit: usize,
) -> Result<QueryResult, DatabaseError> {
    let block = text::is_block(sql);
    if block && !session.output_enabled {
        let open = connection(session)?;
        let _ =
            open.query("BEGIN DBMS_OUTPUT.ENABLE(NULL); END;", Kind::PlSql, 0, false, false).await;
        session.output_enabled = true;
    }
    let open = connection(session)?;
    let kind = Kind::of(text::words(sql, 1).first().map(String::as_str).unwrap_or(""));
    let answer = async {
        if config.read_only {
            open.query("SET TRANSACTION READ ONLY", Kind::Plain, 0, false, false).await?;
        }
        open.query(sql, kind, limit, !config.read_only, false).await
    }
    .await;
    let outcome = match answer {
        Ok(outcome) => outcome,
        Err(failure) => {
            if config.read_only {
                let _ = open.rollback().await;
            }
            let broken = open.is_broken();
            if broken {
                session.connection = None;
            }
            return Err(DatabaseError::failed(describe(&failure, config, false)));
        }
    };
    // A read-only transaction ends after each statement: the next one sees
    // what was committed since.
    if config.read_only {
        let _ = open.rollback().await;
    }
    let mut result = QueryResult {
        columns: outcome.columns.iter().map(|it| it.name.clone()).collect(),
        types: outcome.columns.iter().map(types::type_name).collect(),
        rows: outcome.rows,
        truncated: outcome.truncated,
        affected: (outcome.columns.is_empty() && !block).then_some(outcome.row_count),
        ..QueryResult::default()
    };
    if !result.has_rows() {
        result.message =
            Some(if block { "PL/SQL procedure successfully completed." } else { "Done" }.into());
    }
    if block
        && session.output_enabled
        && let Some(output) = server_output(connection(session)?).await
        && !output.is_empty()
    {
        let said = result.message.take().unwrap_or_default();
        result.message = Some(format!("{said}\n{output}"));
    }
    Ok(result)
}

/// DBMS_OUTPUT's lines, after a block: what PUT_LINE said, as SQL*Plus's
/// SERVEROUTPUT shows it.
async fn server_output(open: &mut Connection) -> Option<String> {
    const SQL: &str = "WITH FUNCTION ot_lines RETURN CLOB IS\n  line VARCHAR2(32767); status INTEGER; lines CLOB;\nBEGIN\n  LOOP\n    DBMS_OUTPUT.GET_LINE(line, status);\n    EXIT WHEN status <> 0;\n    lines := lines || line || CHR(10);\n  END LOOP;\n  RETURN lines;\nEND;\nSELECT ot_lines() FROM dual";
    let outcome = open.query(SQL, Kind::Query, 1, false, true).await.ok()?;
    let text = outcome.rows.into_iter().next()?.into_iter().next()??;
    Some(text.trim_matches('\n').to_string())
}

/// SQL*Plus's DESC: the object's columns from the dictionary — the name's
/// own, else what its synonym names, as SQL*Plus resolves it: the schema's
/// synonym, then a public one when the name has no owner (`DESC dual` is
/// `PUBLIC.DUAL` → `SYS.DUAL`). A chain of synonyms is followed a few hops;
/// one over a database link isn't.
async fn describe_object(
    config: &OracleConfig,
    session: &mut Session,
    owner: Option<String>,
    name: &str,
) -> Result<QueryResult, DatabaseError> {
    let public = owner.is_none();
    let mut owner_sql = owner
        .map(|it| literal(&it))
        .unwrap_or_else(|| "SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA')".into());
    let mut target = name.to_string();
    let mut found = QueryResult::default();
    for hop in 0..4 {
        let sql = format!(
            "SELECT column_name, nullable, data_type, data_length, data_precision, data_scale, char_length, char_used\nFROM all_tab_columns WHERE owner = {owner_sql} AND table_name = {} ORDER BY column_id",
            literal(&target)
        );
        found = run(config, session, &sql, 10_000).await?;
        if !found.rows.is_empty() {
            break;
        }
        let owners =
            if public && hop == 0 { format!("{owner_sql}, 'PUBLIC'") } else { owner_sql.clone() };
        let sql = format!(
            "SELECT table_owner, table_name FROM all_synonyms\nWHERE synonym_name = {} AND owner IN ({owners}) AND db_link IS NULL\nORDER BY DECODE(owner, 'PUBLIC', 1, 0)",
            literal(&target)
        );
        let synonym = run(config, session, &sql, 1).await?;
        let Some([Some(next_owner), Some(next_name)]) =
            synonym.rows.first().and_then(|row| <&[_; 2]>::try_from(row.as_slice()).ok())
        else {
            break;
        };
        owner_sql = literal(next_owner);
        target = next_name.clone();
    }
    if found.rows.is_empty() {
        return Err(DatabaseError::failed(format!("ORA-04043: object {name} does not exist")));
    }
    Ok(QueryResult {
        columns: vec!["Name".into(), "Null?".into(), "Type".into()],
        types: vec![String::new(); 3],
        rows: found
            .rows
            .iter()
            .map(|row| {
                vec![
                    row[0].clone(),
                    (row[1].as_deref() == Some("N")).then(|| "NOT NULL".into()),
                    Some(column_type(row, 2)),
                ]
            })
            .collect(),
        ..QueryResult::default()
    })
}

/// A dictionary row's type, from `at`: type, length, precision, scale,
/// char length, char used.
pub fn column_type(row: &[Option<String>], at: usize) -> String {
    let number =
        |i: usize| row.get(at + i).cloned().flatten().and_then(|it| it.parse::<i64>().ok());
    text::type_name(
        row.get(at).cloned().flatten().as_deref().unwrap_or(""),
        number(1),
        number(2),
        number(3),
        number(4),
        row.get(at + 5).cloned().flatten().as_deref(),
    )
}

impl Driver for OracleDriver {
    fn connect(&self) -> Answer<'_, ()> {
        let config = self.config.clone();
        let session = self.session.clone();
        let own = self.own_session.clone();
        self.spawn(async move {
            let mut guard = session.lock().await;
            if guard.connection.is_some() {
                return Ok(());
            }
            let opened = open(&config).await?;
            *own.lock().unwrap_or_else(PoisonError::into_inner) = opened.session_id.clone();
            guard.connection = Some(opened);
            guard.output_enabled = false;
            Ok(())
        })
    }

    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        let session = self.session.clone();
        let running = self.runtime.spawn(async move {
            if let Some(mut open) = session.lock().await.connection.take() {
                open.close().await;
            }
        });
        Box::pin(async move {
            let _ = running.await;
        })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        let config = self.config.clone();
        let session = self.session.clone();
        let sql = sql.to_string();
        self.spawn(async move {
            let mut guard = session.lock().await;
            executing(&config, &mut guard, &sql, limit).await
        })
    }

    /// The user's own schema first, then every other that isn't Oracle's
    /// own (`oracle_maintained`, 12c+; before it, every one).
    fn schemas(&self) -> Answer<'_, Vec<String>> {
        let me = self.texts("SELECT SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA') FROM dual".into(), 1);
        let maintained = self.texts(
            "SELECT username FROM all_users WHERE oracle_maintained = 'N' ORDER BY username".into(),
            100_000,
        );
        let every = self.texts("SELECT username FROM all_users ORDER BY username".into(), 100_000);
        Box::pin(async move {
            let me = me.await?.into_iter().next().and_then(|row| row.into_iter().next().flatten());
            let rows = match maintained.await {
                Ok(rows) => rows,
                Err(_) => every.await?,
            };
            let names: Vec<String> =
                rows.into_iter().filter_map(|row| row.into_iter().next().flatten()).collect();
            Ok(match me {
                Some(me) => {
                    let mut out = vec![me.clone()];
                    out.extend(names.into_iter().filter(|it| *it != me));
                    out
                }
                None => names,
            })
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        let owner = literal(schema);
        let rows = self.texts(
            format!(
                "SELECT table_name, 'TABLE' FROM all_tables WHERE owner = {owner} AND nested = 'NO' AND secondary = 'N' AND table_name NOT LIKE 'BIN$%'\nUNION ALL SELECT view_name, 'VIEW' FROM all_views WHERE owner = {owner}\nORDER BY 1"
            ),
            100_000,
        );
        Box::pin(async move {
            Ok(rows
                .await?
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
        let rows = self.texts(
            format!(
                "SELECT table_name, column_name, nullable, data_type, data_length, data_precision, data_scale, char_length, char_used\nFROM all_tab_columns WHERE owner = {} ORDER BY table_name, column_id",
                literal(schema)
            ),
            1_000_000,
        );
        Box::pin(async move {
            Ok(rows
                .await?
                .iter()
                .map(|row| CatalogColumn {
                    table: row.first().cloned().flatten().unwrap_or_default(),
                    name: row.get(1).cloned().flatten().unwrap_or_default(),
                    kind: column_type(row, 3),
                    nullable: row.get(2).cloned().flatten().as_deref() != Some("N"),
                })
                .collect())
        })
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

impl OracleDriver {
    /// This connection's own SID: the sign-in's, else asked once.
    async fn identify(&self) -> Option<String> {
        if let Some(known) = self.own_session() {
            return Some(known);
        }
        let result = self.execute(monitor::IDENTIFY_SQL, 1).await.ok()?;
        let sid = result.rows.into_iter().next()?.into_iter().next()??;
        *self.own_session.lock().unwrap_or_else(PoisonError::into_inner) = Some(sid.clone());
        Some(sid)
    }

    /// A part's read, or — a view this user may not read — the gap with its grant.
    async fn monitored<T>(
        &self,
        what: &str,
        read: impl Future<Output = Result<T, DatabaseError>>,
    ) -> Result<Monitored<T>, DatabaseError> {
        match read.await {
            Ok(value) => Ok(Monitored::Value(value)),
            Err(error) if monitor::is_privilege(&error.to_string()) => Ok(Monitored::Unavailable(
                monitor::gap(&error.to_string(), what, &self.config.user),
            )),
            Err(error) => Err(error),
        }
    }
}

/// Oracle's Server page, from its dynamic performance views and dictionary,
/// through the driver's one connection (Swift's `OracleDriver` monitoring):
/// every part. A user without the privilege to read them is told which
/// grant gives it (SELECT_CATALOG_ROLE).
impl Monitoring for OracleDriver {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![
            MonitorPart::Overview,
            MonitorPart::Activity,
            MonitorPart::SlowQueries,
            MonitorPart::Locks,
            MonitorPart::Sizes,
        ]
    }

    /// v$instance and v$database (`version_full` is 18c's; before it,
    /// `version`); without the privilege, what every user may read, said.
    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async move {
            let read = async {
                match self.execute(&monitor::overview_sql(true), 1).await {
                    Err(error) if !monitor::is_privilege(&error.to_string()) => {
                        self.execute(&monitor::overview_sql(false), 1).await
                    }
                    other => other,
                }
            };
            match read.await {
                Ok(result) => Ok(monitor::overview(&result)),
                Err(error) if monitor::is_privilege(&error.to_string()) => {
                    let gap = monitor::gap(&error.to_string(), "v$instance", &self.config.user);
                    let mut overview = match self.execute(monitor::BASIC_OVERVIEW_SQL, 1).await {
                        Ok(basic) => monitor::overview(&basic),
                        Err(_) => ServerOverview::default(),
                    };
                    overview.notes.push(format!(
                        "{} — {}",
                        gap.reason,
                        gap.fix.unwrap_or_default()
                    ));
                    Ok(overview)
                }
                Err(error) => Err(error),
            }
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Activity>>> {
        Box::pin(async move {
            self.monitored("v$session", async {
                Ok(monitor::activity(&self.execute(monitor::ACTIVITY_SQL, 10_000).await?))
            })
            .await
        })
    }

    /// v$sqlstats ranked by total time and by a call's, merged.
    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        Box::pin(async move {
            self.monitored("v$sqlstats", async {
                let by_total = self.execute(&monitor::slow_sql(false), 100).await?;
                let by_mean = self.execute(&monitor::slow_sql(true), 100).await?;
                Ok(monitor::slow_queries(&[by_total, by_mean]))
            })
            .await
        })
    }

    fn locks(&self) -> Answer<'_, Monitored<Vec<LockWait>>> {
        Box::pin(async move {
            self.monitored("v$session", async {
                Ok(monitoring::locks_of(&self.execute(monitor::LOCKS_SQL, 10_000).await?))
            })
            .await
        })
    }

    /// dba_segments; without it, user_segments — this user's own, said.
    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async move {
            let mut sizes = Sizes::default();
            // Swift's order: what was read before a refusal stays.
            let every = async {
                sizes.databases =
                    monitoring::sizes_of(&self.execute(monitor::SCHEMA_SIZES_SQL, 50).await?);
                sizes.tables = monitoring::sizes_of(
                    &self
                        .execute(&monitor::segment_sizes_sql(monitor::Segments::Every, false), 50)
                        .await?,
                );
                sizes.indexes = monitoring::sizes_of(
                    &self
                        .execute(&monitor::segment_sizes_sql(monitor::Segments::Every, true), 50)
                        .await?,
                );
                Ok::<_, DatabaseError>(())
            };
            match every.await {
                Ok(()) => sizes.notes.push(monitor::SCHEMAS_NOTE.into()),
                Err(error) if monitor::is_privilege(&error.to_string()) => {
                    let tables = self
                        .execute(&monitor::segment_sizes_sql(monitor::Segments::Own, false), 50)
                        .await?;
                    let indexes = self
                        .execute(&monitor::segment_sizes_sql(monitor::Segments::Own, true), 50)
                        .await?;
                    sizes.tables = monitoring::sizes_of(&tables);
                    sizes.indexes = monitoring::sizes_of(&indexes);
                    sizes.notes.push(monitor::OWN_SEGMENTS_NOTE.into());
                }
                Err(error) => return Err(error),
            }
            Ok(Monitored::Value(sizes))
        })
    }

    /// `ALTER SYSTEM CANCEL SQL` (the statement stops) or `KILL SESSION …
    /// IMMEDIATE` — the ALTER SYSTEM privilege's. Never on a read-only
    /// connection, never this connection's own session, and never killing
    /// one of Overterm's own connections (its statement is cancelled, the
    /// connection closed from the panel).
    fn stop_session<'a>(&'a self, session: &'a str, terminate: bool) -> Answer<'a, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly(
                    if terminate { "KILL SESSION" } else { "CANCEL SQL" }.into(),
                ));
            }
            let Some(statement) = monitor::stop_statement(session, terminate) else {
                return Err(DatabaseError::failed(format!("No session {session}.")));
            };
            let (sid, serial) = session.split_once(',').unwrap_or((session, ""));
            if self.identify().await.as_deref() == Some(sid) {
                return Err(DatabaseError::failed("That is this connection's own session."));
            }
            if terminate {
                let program = self
                    .execute(
                        &format!(
                            "SELECT program FROM v$session WHERE sid = {sid} AND serial# = {serial}"
                        ),
                        1,
                    )
                    .await
                    .ok()
                    .and_then(|it| it.rows.into_iter().next())
                    .and_then(|row| row.into_iter().next().flatten());
                if program.as_deref() == Some(PROGRAM) {
                    return Err(DatabaseError::failed(format!(
                        "{session} is one of Overterm's own connections: cancel its statement, or disconnect it in the Database panel — ending it from here would leave it hanging."
                    )));
                }
            }
            match self.execute(&statement, 1).await {
                Ok(_) => Ok(()),
                Err(error) if monitor::is_privilege(&error.to_string()) => {
                    Err(DatabaseError::failed(format!(
                        "{error} — cancelling another session needs ALTER SYSTEM."
                    )))
                }
                Err(error) => Err(error),
            }
        })
    }

    fn session_stops(&self, session: &Activity) -> Option<Vec<SessionStop>> {
        Some(monitor::stops(session))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ora_errors_in_overterms_words() {
        assert_eq!(
            explain(
                1017,
                "ORA-01017: invalid username/password; logon denied",
                "db:1521",
                "FREEPDB1"
            ),
            "Oracle refused the user or password (ORA-01017: invalid username/password; logon denied)."
        );
        assert_eq!(
            explain(12514, "", "db:1521", ""),
            "The listener at db:1521 doesn't know the service named — check the service name (lsnrctl services lists them; Oracle Free's is FREEPDB1, XE's XEPDB1)."
        );
        assert_eq!(
            explain(942, "ORA-00942: table or view does not exist", "", ""),
            "ORA-00942: table or view does not exist"
        );
    }

    #[test]
    fn tls_follows_the_mode() {
        assert!(tls(SslMode::Disable, "").unwrap().is_none());
        assert!(tls(SslMode::Prefer, "").unwrap().is_none());
        assert!(tls(SslMode::Require, "").unwrap().is_some());
        assert!(tls(SslMode::VerifyFull, "/nonexistent/ca.pem").is_err());
    }

    #[test]
    fn the_time_zone_as_oracle_takes_it() {
        let zone = time_zone();
        assert_eq!(zone.len(), 6);
        assert!(zone.starts_with('+') || zone.starts_with('-'));
        assert_eq!(&zone[3..4], ":");
    }

    #[test]
    fn a_dictionary_rows_type() {
        let row: Vec<Option<String>> = ["T", "VARCHAR2", "400", "", "", "100", "C"]
            .iter()
            .map(|it| (!it.is_empty()).then(|| it.to_string()))
            .collect();
        assert_eq!(column_type(&row, 1), "VARCHAR2(100 CHAR)");
    }
}
