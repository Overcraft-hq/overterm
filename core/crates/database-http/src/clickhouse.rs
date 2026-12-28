//! ClickHouse over its HTTP interface (Swift's `ClickHouseDriver`): a
//! statement is a POST, a result is JSONCompact (its columns, their types,
//! the rows). The server stops at the row limit itself (`max_result_rows`,
//! `result_overflow_mode=break`), and a read-only connection is ClickHouse's
//! own `readonly=1`.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::{Connection, SslMode};
use overterm_database::dialect::{Dialect, Engine};
use overterm_database::driver::{Answer, Driver, literal};
use overterm_database::monitoring::{
    self, MonitorGap, MonitorPart, Monitored, Monitoring, ServerOverview, Session, SessionStop,
    Sizes, SlowQuery,
};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::{error_place, sql};
use overterm_net::{Method, Net, Request};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::clickhouse_monitor as page;
use crate::http::{Http, Place, form, uuid};

pub struct ClickHouse {
    config: Connection,
    password: Option<Zeroizing<String>>,
    http: Http,
    /// The statement `execute` waits for now, by the id it was sent with.
    running: Mutex<Option<String>>,
}

impl ClickHouse {
    /// https unless SSL is off, on 8123 or 8443.
    pub fn new(
        net: &Net,
        connection: Connection,
        password: Option<Zeroizing<String>>,
        server_name: Option<&str>,
    ) -> Result<ClickHouse, DatabaseError> {
        let tls = connection.ssl_mode != SslMode::Disable;
        let place = Place::with(&connection, tls, if tls { 8443 } else { 8123 });
        let http = Http::new(net, &connection, place, server_name, Duration::from_secs(300))?;
        Ok(ClickHouse { config: connection, password, http, running: Mutex::new(None) })
    }

    pub(crate) fn config(&self) -> &Connection {
        &self.config
    }

    /// `/?default_format=JSONCompact&…`, settings sorted by name.
    pub fn path(&self, database: &str, limit: Option<usize>, settings: &[(&str, &str)]) -> String {
        let limit_text = limit.map(|it| (it + 1).to_string());
        let mut items: Vec<(&str, &str)> = vec![("default_format", "JSONCompact")];
        if !database.is_empty() {
            items.push(("database", database));
        }
        if let Some(limit) = &limit_text {
            items.push(("max_result_rows", limit));
            items.push(("result_overflow_mode", "break"));
        }
        let mut settings = settings.to_vec();
        settings.sort_by_key(|it| it.0);
        items.extend(settings);
        if self.config.read_only {
            items.push(("readonly", "1"));
        }
        format!("/?{}", form(&items))
    }

    /// A statement POSTed, with settings of its own (a Save's `mutations_sync`).
    pub async fn send(
        &self,
        statement: &str,
        limit: usize,
        settings: &[(&str, &str)],
    ) -> Result<QueryResult, DatabaseError> {
        let reads = sql::only_reads(statement);
        let path = self.path(&self.config.database, reads.then_some(limit), settings);
        let user = if self.config.user.is_empty() { "default" } else { &self.config.user };
        let mut request = Request::new(Method::POST, path)
            .header("X-ClickHouse-User", user)
            .body(statement.as_bytes().to_vec());
        if let Some(password) = self.password.as_deref().filter(|it| !it.is_empty()) {
            request = request.header("X-ClickHouse-Key", password.as_str());
        }
        let started = Instant::now();
        let response = self.http.send(request).await?;
        if response.status != 200 {
            let text = String::from_utf8_lossy(&response.body);
            let said = message(text.trim());
            let place = error_place::clickhouse(&said, statement);
            return Err(DatabaseError::Failed(said, place));
        }
        let mut result = parse(&response.body, limit);
        result.duration = started.elapsed();
        Ok(result)
    }

    async fn rows(&self, statement: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        self.execute(statement, limit).await
    }

    /// A read of the page's, marked so its own record of statements leaves it out.
    async fn read(&self, statement: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        self.execute(&format!("{}{statement}", page::MARKER), limit).await
    }
}

/// JSONCompact: `{"meta": [{"name", "type"}], "data": [[…]], "rows": n}`; an
/// empty body for a statement that returns nothing.
pub fn parse(data: &[u8], limit: usize) -> QueryResult {
    let Ok(Value::Object(json)) = serde_json::from_slice::<Value>(data) else {
        return QueryResult::said("Done");
    };
    let mut result = QueryResult::default();
    let meta = json.get("meta").and_then(Value::as_array).cloned().unwrap_or_default();
    let field = |item: &Value, key: &str| {
        item.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
    };
    result.columns = meta.iter().map(|it| field(it, "name")).collect();
    result.types = meta.iter().map(|it| field(it, "type")).collect();
    let rows = json.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
    result.rows = rows
        .iter()
        .take(limit)
        .map(|row| row.as_array().map(|row| row.iter().map(cell).collect()).unwrap_or_default())
        .collect();
    let before = json.get("rows_before_limit_at_least").and_then(Value::as_u64);
    result.truncated = rows.len() > limit
        || before.is_some_and(|it| usize::try_from(it).unwrap_or(usize::MAX) > limit);
    if let Some(read) =
        json.get("statistics").and_then(|it| it.get("rows_read")).and_then(Value::as_i64)
    {
        result.message = Some(format!("{read} rows read"));
    }
    result
}

/// A JSON value as Swift's `FileTable.cell` says it: an NSNumber's
/// `stringValue`, so a boolean is `1` or `0`.
fn cell(value: &Value) -> Option<String> {
    match value {
        Value::Bool(it) => Some(if *it { "1" } else { "0" }.to_owned()),
        other => crate::http::text(Some(other)),
    }
}

/// `Code: 60. DB::Exception: Table shop.x does not exist. (UNKNOWN_TABLE)
/// (version …)` → the sentence.
pub fn message(text: &str) -> String {
    let Some(start) = text.find("DB::Exception: ") else {
        return if text.is_empty() { "ClickHouse refused it.".into() } else { text.into() };
    };
    let message = &text[start + "DB::Exception: ".len()..];
    match message.find(" (version") {
        Some(end) => message[..end].to_owned(),
        None => message.to_owned(),
    }
}

/// `KILL QUERY` of a query by its id.
pub fn kill(id: &str) -> String {
    format!("KILL QUERY WHERE query_id = {}", Dialect::new(Engine::Clickhouse).literal(id))
}

impl Driver for ClickHouse {
    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn editing(&self) -> Option<&dyn overterm_database::editing::TableEditing> {
        Some(self)
    }

    fn user_management(&self) -> Option<&dyn overterm_database::users::UserManagement> {
        Some(self)
    }

    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async move { self.execute("SELECT 1", 1).await.map(|_| ()) })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move { self.http.close() })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        Box::pin(async move {
            // Its own query id: what Stop's KILL QUERY names (DB-U3).
            let id = uuid();
            *self.running.lock().unwrap_or_else(PoisonError::into_inner) = Some(id.clone());
            let result = self.send(sql, limit, &[("query_id", &id)]).await;
            let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
            if running.as_deref() == Some(id.as_str()) {
                *running = None;
            }
            result
        })
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            let found = self
                .rows(
                    "SELECT name FROM system.databases WHERE name NOT IN ('system', 'INFORMATION_SCHEMA', 'information_schema') ORDER BY name",
                    10_000,
                )
                .await?;
            let mut names: Vec<String> =
                found.rows.into_iter().filter_map(|row| row.into_iter().next().flatten()).collect();
            let own = &self.config.database;
            names.sort_by(|a, b| ((a != own), a).cmp(&((b != own), b)));
            Ok(names)
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            let statement = format!(
                "SELECT name, engine FROM system.tables WHERE database = {} ORDER BY name",
                literal(schema)
            );
            let found = self.rows(&statement, 100_000).await?;
            Ok(found
                .rows
                .into_iter()
                .map(|row| {
                    let at = |index: usize| row.get(index).cloned().flatten().unwrap_or_default();
                    CatalogTable {
                        schema: schema.to_owned(),
                        name: at(0),
                        is_view: at(1).ends_with("View"),
                        detail: None,
                    }
                })
                .collect())
        })
    }

    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            let statement = format!(
                "SELECT table, name, type FROM system.columns WHERE database = {} ORDER BY table, position",
                literal(schema)
            );
            let found = self.rows(&statement, 1_000_000).await?;
            Ok(found
                .rows
                .into_iter()
                .map(|row| {
                    let at = |index: usize| row.get(index).cloned().flatten().unwrap_or_default();
                    let kind = at(2);
                    CatalogColumn {
                        table: at(0),
                        name: at(1),
                        nullable: kind.starts_with("Nullable"),
                        kind,
                    }
                })
                .collect())
        })
    }

    /// Stop: `KILL QUERY WHERE query_id = …` beside the statement — HTTP holds
    /// no connection to cancel. A read-only user may kill its own.
    fn cancel_running(&self) -> Option<Answer<'_, ()>> {
        Some(Box::pin(async move {
            let running = self.running.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let Some(id) = running else {
                return Err(DatabaseError::failed("Nothing of this connection's is running."));
            };
            self.send(&kill(&id), 1, &[]).await.map(|_| ())
        }))
    }
}

/// ClickHouse's Server page from its `system` tables (Swift's
/// `ClickHouseDriver` monitoring), each read a request of its own: HTTP has
/// no session to share. A query is killed; there is no session to end.
impl Monitoring for ClickHouse {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![
            MonitorPart::Overview,
            MonitorPart::Activity,
            MonitorPart::SlowQueries,
            MonitorPart::Sizes,
        ]
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async move {
            let result = self.read(page::OVERVIEW_SQL, 1).await?;
            let max = self.read(page::MAX_CONNECTIONS_SQL, 1).await.ok();
            let replicas = self.read(page::REPLICAS_SQL, 1).await.ok();
            Ok(page::overview(&result, max.as_ref(), replicas.as_ref(), self.config.read_only))
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async move {
            match self.read(page::ACTIVITY_SQL, 10_000).await {
                Ok(result) => Ok(Monitored::Value(page::activity(&result))),
                Err(error) if page::is_privilege(&error.to_string()) => {
                    Ok(Monitored::Unavailable(MonitorGap {
                        reason: format!("This user can't read system.processes: {error}"),
                        fix: Some("GRANT SHOW PROCESSLIST ON *.* TO <this user>;".into()),
                    }))
                }
                Err(error) => Err(error),
            }
        })
    }

    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        Box::pin(async move {
            let read = async {
                let by_total = self.read(&page::slow_sql(false), 100).await?;
                let by_mean = self.read(&page::slow_sql(true), 100).await?;
                Ok::<_, DatabaseError>([by_total, by_mean])
            };
            match read.await {
                Ok(results) => Ok(Monitored::Value(page::slow_queries(&results))),
                Err(error) if page::is_missing(&error.to_string()) => {
                    Ok(Monitored::Unavailable(page::query_log_missing()))
                }
                Err(error) if page::is_privilege(&error.to_string()) => {
                    Ok(Monitored::Unavailable(MonitorGap {
                        reason: format!("This user can't read system.query_log: {error}"),
                        fix: Some("GRANT SELECT ON system.query_log TO <this user>;".into()),
                    }))
                }
                Err(error) => Err(error),
            }
        })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async move {
            let mut sizes = Sizes::default();
            let parts = async {
                let databases = self.read(page::DATABASE_SIZES_SQL, 200).await?;
                let tables = self.read(page::TABLE_SIZES_SQL, 50).await?;
                Ok::<_, DatabaseError>((databases, tables))
            };
            match parts.await {
                Ok((databases, tables)) => {
                    sizes.databases = monitoring::sizes_of(&databases);
                    sizes.tables = monitoring::sizes_of(&tables);
                }
                Err(error) if page::is_privilege(&error.to_string()) => {
                    return Ok(Monitored::gap(&format!(
                        "This user can't read system.parts: {error}"
                    )));
                }
                Err(error) => return Err(error),
            }
            match self.read(page::SKIP_INDEX_SIZES_SQL, 50).await {
                Ok(indexes) => sizes.indexes = monitoring::sizes_of(&indexes),
                Err(error) => sizes.notes.push(format!("Data-skipping indexes: {error}")),
            }
            sizes.notes.push(page::SIZES_NOTE.into());
            Ok(Monitored::Value(sizes))
        })
    }

    /// `KILL QUERY` — a query is cancelled; HTTP has no session to end.
    fn stop_session<'a>(&'a self, session: &'a str, terminate: bool) -> Answer<'a, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("KILL QUERY".into()));
            }
            if terminate {
                return Err(DatabaseError::failed(
                    "ClickHouse ends no session: a query is cancelled (KILL QUERY).",
                ));
            }
            if session.is_empty() {
                return Err(DatabaseError::failed(format!("No query {session}.")));
            }
            // The page's own read is the one query it never cancels.
            let killed = self.execute(&kill(session), 10).await?;
            if killed.columns.is_empty() {
                return Err(DatabaseError::failed(format!(
                    "{session} has finished — nothing to cancel."
                )));
            }
            Ok(())
        })
    }

    fn session_stops(&self, session: &Session) -> Option<Vec<SessionStop>> {
        Some(page::session_stops(session))
    }
}
