//! InfluxDB over its HTTP API, whichever version — the connection says
//! (Location: `1`, `2`, `3`) or `/ping`'s `X-Influxdb-Version` does. Swift's
//! `InfluxDBDriver`.
//!
//! - 1.x: InfluxQL at `/query` (a read a GET, anything else a POST), Basic
//!   auth with the user and password; points written at `/write`.
//! - 2.x: Flux at `/api/v2/query` (annotated CSV back), a token (the password
//!   field) and an organization (Project); InfluxQL through the 1.x
//!   compatibility API, a bucket its database; `/api/v2/write`.
//! - 3.x: SQL at `/api/v3/query_sql`, InfluxQL (SHOW…) at
//!   `/api/v3/query_influxql`, a token and a database; `/api/v3/write_lp`.
//!
//! A `WRITE` statement's line protocol is the only write it sends outside the
//! query languages; a read-only connection refuses it, and every statement
//! that isn't a read, before sending.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::Connection;
use overterm_database::console::influx::{self, Series, Version};
use overterm_database::driver::{Answer, Driver};
use overterm_database::monitoring::{
    MonitorGap, MonitorPart, Monitored, Monitoring, ServerFact, ServerOverview, Session,
    SessionStop, Sizes,
};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_net::{Method, Net, Request, Response};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::{Http, Place, form, quoted};
use crate::influx_monitor as page;

pub struct InfluxDb {
    config: Connection,
    password: Zeroizing<String>,
    http: Http,
    version: Mutex<Option<Version>>,
    /// The database (a bucket on 2.x) statements run in: the connection's,
    /// until a `USE`.
    database: Mutex<String>,
}

fn table(schema: &str, name: String) -> CatalogTable {
    CatalogTable { schema: schema.to_owned(), name, is_view: false, detail: None }
}

fn column(table: &str, name: &str, kind: &str) -> CatalogColumn {
    CatalogColumn { table: table.into(), name: name.into(), kind: kind.into(), nullable: true }
}

impl InfluxDb {
    pub fn new(
        net: &Net,
        connection: Connection,
        password: Option<Zeroizing<String>>,
        server_name: Option<&str>,
    ) -> Result<InfluxDb, DatabaseError> {
        let place = Place::of(&connection);
        let http = Http::new(net, &connection, place, server_name, Duration::from_secs(300))?;
        Ok(InfluxDb {
            version: Mutex::new(Version::from_raw(&connection.location)),
            database: Mutex::new(connection.database.clone()),
            password: password.unwrap_or_default(),
            config: connection,
            http,
        })
    }

    fn organization(&self) -> &str {
        self.config.project.trim_matches(|it: char| it.is_whitespace() && it != '\n')
    }

    /// The database statements run in now.
    pub fn database(&self) -> String {
        self.database.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// 1.x: Basic with a user; 2.x: `Token`; 3.x: `Bearer`.
    fn authorized(&self, request: Request, version: Version) -> Request {
        let secret = self.password.as_str();
        let value = match version {
            Version::V1 => Http::basic(&self.config.user, secret),
            Version::V2 => (!secret.is_empty()).then(|| format!("Token {secret}")),
            Version::V3 => (!secret.is_empty()).then(|| format!("Bearer {secret}")),
        };
        match value {
            Some(value) => request.header("Authorization", value),
            None => request,
        }
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<(Vec<u8>, &str)>,
        accept: &str,
    ) -> Result<Vec<u8>, DatabaseError> {
        let version = self.resolved_version().await?;
        let mut request =
            Request::new(method, self.http.path(path, query)).header("Accept", accept);
        if let Some((body, kind)) = body {
            request = request.header("Content-Type", kind).body(body);
        }
        let response = self.http.send(self.authorized(request, version)).await?;
        match response.status {
            200..300 => Ok(response.body),
            401 | 403 => {
                let hint = match version {
                    Version::V1 => "the user and password",
                    Version::V2 => {
                        "the token (in the password field), and that it may read this organization's buckets"
                    }
                    Version::V3 => "the token (in the password field)",
                };
                Err(DatabaseError::failed(format!(
                    "InfluxDB refused the credentials ({}) — check {hint}.",
                    self.http.said(&response)
                )))
            }
            _ => Err(DatabaseError::failed(self.http.said(&response))),
        }
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>, DatabaseError> {
        self.send(Method::GET, path, query, None, "application/json").await
    }

    /// The connection's version, else `/ping`'s word, else a guess from what
    /// the connection has: an organization is 2.x, a token alone 3.x.
    pub async fn resolved_version(&self) -> Result<Version, DatabaseError> {
        if let Some(version) = *self.version.lock().unwrap_or_else(PoisonError::into_inner) {
            return Ok(version);
        }
        let mut request = Request::get(self.http.path("/ping", &[]));
        if !self.password.is_empty() && self.config.user.is_empty() {
            request = request.header("Authorization", format!("Token {}", self.password.as_str()));
        }
        let response: Response = self.http.send(request).await?;
        let found = Version::from_header(response.header("X-Influxdb-Version")).unwrap_or(
            if !self.organization().is_empty() {
                Version::V2
            } else if self.config.user.is_empty() && !self.password.is_empty() {
                Version::V3
            } else {
                Version::V1
            },
        );
        *self.version.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
        Ok(found)
    }

    /// InfluxQL at `/query`: a read a GET, a write a POST (1.x refuses those
    /// as a GET). `db` the database, a bucket through 2.x's compatibility API.
    pub async fn influxql(
        &self,
        q: &str,
        database: Option<&str>,
        write: bool,
    ) -> Result<Vec<Vec<Series>>, DatabaseError> {
        let mut query: Vec<(&str, &str)> = Vec::new();
        if let Some(database) = database.filter(|it| !it.is_empty()) {
            query.push(("db", database));
        }
        let data = if write {
            let mut pairs = vec![("q", q)];
            pairs.extend(query);
            let body = form(&pairs).into_bytes();
            let kind = "application/x-www-form-urlencoded";
            self.send(Method::POST, "/query", &[], Some((body, kind)), "application/json").await?
        } else {
            query.push(("q", q));
            self.get("/query", &query).await?
        };
        influx::influxql(&data)
    }

    async fn last_series(
        &self,
        q: &str,
        database: Option<&str>,
    ) -> Result<Vec<Series>, DatabaseError> {
        Ok(self.influxql(q, database, false).await?.pop().unwrap_or_default())
    }

    async fn flux(&self, query: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        let body = json!({
            "query": query, "type": "flux",
            "dialect": {"header": true, "annotations": ["datatype", "group", "default"], "delimiter": ","},
        });
        let data = self
            .send(
                Method::POST,
                "/api/v2/query",
                &[("org", self.organization())],
                Some((body.to_string().into_bytes(), "application/json")),
                "application/csv",
            )
            .await?;
        let mut result = influx::flux(&String::from_utf8_lossy(&data), limit)?;
        if !result.has_rows() {
            result.message = Some("No rows.".into());
        }
        Ok(result)
    }

    async fn v3(
        &self,
        query: &str,
        database: &str,
        language: &str,
        limit: usize,
    ) -> Result<QueryResult, DatabaseError> {
        if database.is_empty() {
            return Err(DatabaseError::failed(
                "Which database? Set one on the connection, or `USE name` first.",
            ));
        }
        let body = json!({"db": database, "q": query, "format": "csv"});
        let data = self
            .send(
                Method::POST,
                &format!("/api/v3/query_{language}"),
                &[],
                Some((body.to_string().into_bytes(), "application/json")),
                "text/csv",
            )
            .await?;
        let mut result = influx::plain_csv(&String::from_utf8_lossy(&data), limit);
        if !result.has_rows() {
            result.message = Some("No rows.".into());
        }
        Ok(result)
    }

    /// Line protocol, nanosecond times.
    async fn write(
        &self,
        points: &str,
        database: &str,
        version: Version,
    ) -> Result<(), DatabaseError> {
        if database.is_empty() {
            let what = if version == Version::V2 { "bucket" } else { "database" };
            return Err(DatabaseError::failed(format!("Which {what}? `USE name` first.")));
        }
        let org = self.organization().to_owned();
        let (path, query): (&str, Vec<(&str, &str)>) = match version {
            Version::V1 => ("/write", vec![("db", database), ("precision", "ns")]),
            Version::V2 => (
                "/api/v2/write",
                vec![("org", org.as_str()), ("bucket", database), ("precision", "ns")],
            ),
            Version::V3 => {
                ("/api/v3/write_lp", vec![("db", database), ("precision", "nanosecond")])
            }
        };
        let body = Some((points.as_bytes().to_vec(), "text/plain; charset=utf-8"));
        self.send(Method::POST, path, &query, body, "application/json").await.map(|_| ())
    }

    /// `/api/v3/configure/database`: `[{"iox::database": "name"}]`.
    async fn v3_databases(&self) -> Result<Vec<String>, DatabaseError> {
        let data = self.get("/api/v3/configure/database", &[("format", "json")]).await?;
        let rows: Vec<Value> = serde_json::from_slice(&data).unwrap_or_default();
        Ok(rows
            .iter()
            .filter_map(|row| row.get("iox::database").or_else(|| row.get("database")))
            .filter_map(|it| it.as_str().map(str::to_owned))
            .collect())
    }

    async fn run(&self, text: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        let mut statement = text.trim().to_owned();
        if statement.is_empty() {
            return Err(DatabaseError::failed("No statement."));
        }
        if self.config.read_only && !influx::only_reads(&statement) {
            return Err(DatabaseError::ReadOnly(influx::verb(&statement)));
        }
        let started = Instant::now();
        let mut database = self.database();
        if let Some((used, rest)) = influx::use_database(&statement) {
            database = used.clone();
            if rest.is_empty() {
                *self.database.lock().unwrap_or_else(PoisonError::into_inner) = used.clone();
                return Ok(QueryResult::said(format!("Using {used}.")));
            }
            statement = rest;
        }
        while statement.ends_with(';') {
            statement.pop();
        }
        let version = self.resolved_version().await?;
        let mut result = if let Some(points) = influx::line_protocol(&statement) {
            self.write(&points, &database, version).await?;
            let count = points.split('\n').filter(|it| !it.is_empty()).count();
            let plural = if count == 1 { "" } else { "s" };
            QueryResult::said(format!("{count} point{plural} written to {database}."))
        } else if version == Version::V2 && influx::is_flux(&statement) {
            self.flux(&statement, limit).await?
        } else if version == Version::V3 {
            let language = if influx::verb(&statement) == "SHOW" { "influxql" } else { "sql" };
            self.v3(&statement, &database, language, limit).await?
        } else {
            let write = !influx::only_reads(&statement);
            let statements = self.influxql(&statement, Some(&database), write).await?;
            let mut result = influx::rows(statements.last().map_or(&[][..], |it| it), limit);
            if !result.has_rows() {
                result.message = Some("Done".into());
            }
            result
        };
        result.duration = started.elapsed();
        Ok(result)
    }

    async fn influxql_columns(&self, schema: &str) -> Result<Vec<CatalogColumn>, DatabaseError> {
        let mut columns = Vec::new();
        for series in self.last_series("SHOW FIELD KEYS", Some(schema)).await? {
            for value in &series.values {
                let name = value.first().cloned().flatten().unwrap_or_default();
                let kind = value.get(1).cloned().flatten().unwrap_or_default();
                columns.push(column(&series.name, &name, &kind));
            }
        }
        for series in self.last_series("SHOW TAG KEYS", Some(schema)).await? {
            for value in &series.values {
                let name = value.first().cloned().flatten().unwrap_or_default();
                columns.push(column(&series.name, &name, "tag"));
            }
        }
        Ok(columns)
    }
}

impl Driver for InfluxDb {
    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn user_management(&self) -> Option<&dyn overterm_database::users::UserManagement> {
        Some(self)
    }

    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async move {
            match self.resolved_version().await? {
                Version::V1 => self.influxql("SHOW DATABASES", None, false).await.map(|_| ()),
                Version::V2 => {
                    if self.organization().is_empty() {
                        return Err(DatabaseError::failed(
                            "InfluxDB 2 needs the organization — the Organization field.",
                        ));
                    }
                    let query = [("org", self.organization()), ("limit", "1")];
                    self.get("/api/v2/buckets", &query).await.map(|_| ())
                }
                Version::V3 => self.v3_databases().await.map(|_| ()),
            }
        })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move { self.http.close() })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        Box::pin(self.run(sql, limit))
    }

    /// Databases (buckets on 2.x), the connection's first, InfluxDB's own
    /// (`_…`) last.
    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            let mut names = match self.resolved_version().await? {
                Version::V1 => {
                    let series = self.last_series("SHOW DATABASES", None).await?;
                    influx::column("name", &influx::rows(&series, 100_000))
                }
                Version::V2 => {
                    let mut found = Vec::new();
                    let mut offset = 0;
                    loop {
                        let offset_text = offset.to_string();
                        let query = [
                            ("org", self.organization()),
                            ("limit", "100"),
                            ("offset", &offset_text),
                        ];
                        let data = self.get("/api/v2/buckets", &query).await?;
                        let json: Value = serde_json::from_slice(&data).unwrap_or_default();
                        let buckets = json
                            .get("buckets")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        found.extend(
                            buckets
                                .iter()
                                .filter_map(|it| it.get("name")?.as_str().map(str::to_owned)),
                        );
                        if buckets.len() < 100 || found.len() >= 10_000 {
                            break;
                        }
                        offset += 100;
                    }
                    found
                }
                Version::V3 => self.v3_databases().await?,
            };
            let database = self.database();
            let rank = |name: &String| {
                if *name == database {
                    0
                } else if name.starts_with('_') {
                    2
                } else {
                    1
                }
            };
            names.sort_by(|a, b| (rank(a), a).cmp(&(rank(b), b)));
            Ok(names)
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            let names = match self.resolved_version().await? {
                Version::V1 => {
                    let series = self.last_series("SHOW MEASUREMENTS", Some(schema)).await?;
                    influx::column("name", &influx::rows(&series, 100_000))
                }
                Version::V2 => {
                    let query = format!(
                        "import \"influxdata/influxdb/schema\"\nschema.measurements(bucket: {}, start: -30d)",
                        quoted(schema)
                    );
                    influx::column("_value", &self.flux(&query, 100_000).await?)
                }
                Version::V3 => {
                    let query = "SELECT table_name FROM information_schema.tables WHERE table_schema = 'iox' ORDER BY table_name";
                    influx::column("table_name", &self.v3(query, schema, "sql", 100_000).await?)
                }
            };
            Ok(names.into_iter().map(|name| table(schema, name)).collect())
        })
    }

    /// Each measurement's fields (with their types) and tags (`tag`).
    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            match self.resolved_version().await? {
                Version::V1 => self.influxql_columns(schema).await,
                Version::V2 => {
                    // 2.x maps every bucket for InfluxQL (2.4 and later): two
                    // statements for the whole bucket; else Flux a
                    // measurement at a time.
                    if let Ok(found) = self.influxql_columns(schema).await
                        && !found.is_empty()
                    {
                        return Ok(found);
                    }
                    let mut columns = Vec::new();
                    let bucket = quoted(schema);
                    let prelude = "import \"influxdata/influxdb/schema\"\n";
                    for table in self.tables(schema).await?.into_iter().take(50) {
                        let measurement = quoted(&table.name);
                        let fields = self
                            .flux(
                                &format!("{prelude}schema.measurementFieldKeys(bucket: {bucket}, measurement: {measurement}, start: -30d)"),
                                10_000,
                            )
                            .await?;
                        for name in influx::column("_value", &fields) {
                            columns.push(column(&table.name, &name, "field"));
                        }
                        let tags = self
                            .flux(
                                &format!("{prelude}schema.measurementTagKeys(bucket: {bucket}, measurement: {measurement}, start: -30d)"),
                                10_000,
                            )
                            .await?;
                        for name in influx::column("_value", &tags) {
                            if !name.starts_with('_') {
                                columns.push(column(&table.name, &name, "tag"));
                            }
                        }
                    }
                    Ok(columns)
                }
                Version::V3 => {
                    let query = "SELECT table_name, column_name, data_type FROM information_schema.columns WHERE table_schema = 'iox'";
                    let result = self.v3(query, schema, "sql", 1_000_000).await?;
                    Ok(result
                        .rows
                        .iter()
                        .map(|row| {
                            let at = |index: usize| {
                                row.get(index).cloned().flatten().unwrap_or_default()
                            };
                            let kind = at(2);
                            let kind =
                                if kind.starts_with("Dictionary") { "tag".into() } else { kind };
                            column(&at(0), &at(1), &kind)
                        })
                        .collect())
                }
            }
        })
    }
}

impl InfluxDb {
    /// An InfluxQL read's last series; a refusal for want of admin a gap.
    async fn admin(&self, statement: &str) -> Result<Monitored<Vec<Series>>, DatabaseError> {
        match self.influxql(statement, None, false).await {
            Ok(mut results) => Ok(Monitored::Value(results.pop().unwrap_or_default())),
            Err(error) => {
                let message = error.to_string();
                if !(message.contains("authoriz") || message.contains("admin privilege")) {
                    return Err(error);
                }
                let user = &self.config.user;
                Ok(Monitored::Unavailable(MonitorGap {
                    reason: format!("{statement} needs an admin user: {message}"),
                    fix: Some(if user.is_empty() {
                        "GRANT ALL PRIVILEGES TO \"<user>\"".into()
                    } else {
                        format!("GRANT ALL PRIVILEGES TO {}", influx_name(user))
                    }),
                }))
            }
        }
    }

    async fn metrics(&self) -> Result<Vec<page::Sample>, DatabaseError> {
        let data = self.send(Method::GET, "/metrics", &[], None, "text/plain").await?;
        Ok(page::metrics(&String::from_utf8_lossy(&data)))
    }
}

/// A user's name in InfluxQL: `"a \"b\""`.
fn influx_name(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// InfluxDB's Server page, by version (Swift's `InfluxDBDriver` monitoring).
/// Only 1.x lists its queries and kills one.
impl Monitoring for InfluxDb {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![MonitorPart::Overview, MonitorPart::Activity, MonitorPart::Sizes]
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async move {
            match self.resolved_version().await? {
                Version::V1 => {
                    let diagnostics = self.admin("SHOW DIAGNOSTICS").await?;
                    let stats = self.admin("SHOW STATS").await?;
                    let gap = match (&diagnostics, &stats) {
                        (Monitored::Unavailable(gap), _) | (_, Monitored::Unavailable(gap)) => {
                            Some(gap.reason.clone())
                        }
                        _ => None,
                    };
                    let values = |it: Monitored<Vec<Series>>| match it {
                        Monitored::Value(series) => series,
                        Monitored::Unavailable(_) => Vec::new(),
                    };
                    let mut overview = page::overview1(&values(diagnostics), &values(stats));
                    overview.notes.extend(gap);
                    Ok(overview)
                }
                Version::V2 => {
                    let health = self
                        .get("/health", &[])
                        .await
                        .ok()
                        .and_then(|it| serde_json::from_slice::<Value>(&it).ok())
                        .and_then(|it| it.as_object().cloned())
                        .unwrap_or_default();
                    let metrics = self.metrics().await.ok();
                    let mut overview =
                        page::overview2(&health, metrics.as_deref().unwrap_or_default());
                    if metrics.is_none() {
                        overview.notes.push(
                            "/metrics didn't answer — it is off (metrics-disabled) or behind a proxy.".into(),
                        );
                    }
                    Ok(overview)
                }
                Version::V3 => {
                    let health = self
                        .send(Method::GET, "/health", &[], None, "text/plain")
                        .await
                        .map_or_else(
                            |_| "—".to_string(),
                            |it| String::from_utf8_lossy(&it).trim().to_string(),
                        );
                    Ok(ServerOverview {
                        facts: vec![ServerFact::new("InfluxDB", "3", Some(health))],
                        notes: vec!["InfluxDB 3 lists neither its running queries nor its storage over HTTP; `influxdb3 show system` reads them from its own tables.".into()],
                        measures: Vec::new(),
                    })
                }
            }
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async move {
            Ok(match self.resolved_version().await? {
                Version::V1 => match self.admin("SHOW QUERIES").await? {
                    Monitored::Value(series) => Monitored::Value(page::queries(&series)),
                    Monitored::Unavailable(gap) => Monitored::Unavailable(gap),
                },
                Version::V2 => Monitored::gap(
                    "InfluxDB 2 doesn't list the queries it is running — its /metrics counts them (Queries running, on the Overview).",
                ),
                Version::V3 => Monitored::gap(
                    "InfluxDB 3 doesn't list its queries over HTTP — `influxdb3 show system table queries` does.",
                ),
            })
        })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async move {
            match self.resolved_version().await? {
                Version::V1 => Ok(match self.admin("SHOW STATS FOR 'shard'").await? {
                    Monitored::Value(series) => Monitored::Value(page::shard_sizes(&series)),
                    Monitored::Unavailable(gap) => Monitored::Unavailable(gap),
                }),
                Version::V2 => {
                    let mut buckets = Vec::new();
                    let mut offset = 0;
                    loop {
                        let at = offset.to_string();
                        let query = [
                            ("org", self.organization()),
                            ("limit", "100"),
                            ("offset", at.as_str()),
                        ];
                        let data = self.get("/api/v2/buckets", &query).await?;
                        let answer: Value = serde_json::from_slice(&data).unwrap_or_default();
                        let found: Vec<_> = answer
                            .get("buckets")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(|it| it.as_object().cloned())
                            .collect();
                        let page_size = found.len();
                        buckets.extend(found);
                        if page_size < 100 || buckets.len() >= 5000 {
                            break;
                        }
                        offset += 100;
                    }
                    let metrics = self.metrics().await.ok();
                    Ok(Monitored::Value(page::bucket_sizes(&buckets, metrics.as_deref())))
                }
                Version::V3 => Ok(Monitored::gap("InfluxDB 3 doesn't say its storage over HTTP.")),
            }
        })
    }

    fn stop_session<'a>(&'a self, session: &'a str, _terminate: bool) -> Answer<'a, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("KILL QUERY".into()));
            }
            if self.resolved_version().await? != Version::V1 {
                return Err(DatabaseError::failed("Only InfluxDB 1 kills a query."));
            }
            let Ok(id) = session.parse::<i64>() else {
                return Err(DatabaseError::failed(format!("{session} isn't a query's id.")));
            };
            if let Monitored::Value(series) = self.admin("SHOW QUERIES").await?
                && page::queries(&series).iter().any(|it| it.id == session && it.is_own)
            {
                return Err(DatabaseError::failed("That is this page's own query."));
            }
            self.influxql(&format!("KILL QUERY {id}"), None, true).await.map(|_| ())
        })
    }

    fn session_stops(&self, session: &Session) -> Option<Vec<SessionStop>> {
        Some(page::session_stops(session))
    }
}

// MARK: Users

/// `%41` as `A`; `None` where a sequence isn't one, or isn't UTF-8 (Swift's
/// `removingPercentEncoding`).
fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = std::str::from_utf8(bytes.get(at + 1..at + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

impl InfluxDb {
    /// A 2.x user's id by name; `None`: there's none.
    async fn user_id(&self, name: &str) -> Result<Option<String>, DatabaseError> {
        let data = match self.get("/api/v2/users", &[("name", name)]).await {
            Ok(data) => data,
            // No such user is a 404.
            Err(error) if error.to_string().contains("not found") => return Ok(None),
            Err(error) => return Err(error),
        };
        let object: Value = serde_json::from_slice(&data).unwrap_or_default();
        let found = object["users"].as_array().and_then(|users| {
            users.iter().find(|it| it["name"].as_str() == Some(name))?["id"]
                .as_str()
                .map(str::to_owned)
        });
        Ok(found)
    }

    /// `{user:alice}` → alice's id, `{org}` → the organization's.
    async fn resolved(&self, text: &str) -> Result<String, DatabaseError> {
        let mut out = text.to_owned();
        while let Some(start) = out.find("{user:") {
            let Some(length) = out[start..].find('}') else { break };
            let encoded = out[start + 6..start + length].to_owned();
            let name = percent_decoded(&encoded).unwrap_or_else(|| encoded.clone());
            let Some(id) = self.user_id(&name).await? else {
                return Err(DatabaseError::failed(format!("There's no user {name}.")));
            };
            out.replace_range(start..=start + length, &id);
        }
        if out.contains("{org}") {
            let organization = self.organization().to_owned();
            let data = self.get("/api/v2/orgs", &[("org", &organization)]).await?;
            let object: Value = serde_json::from_slice(&data).unwrap_or_default();
            let Some(id) = object["orgs"].as_array().and_then(|it| it.first()?["id"].as_str())
            else {
                return Err(DatabaseError::failed(format!(
                    "There's no organization {organization}."
                )));
            };
            out = out.replace("{org}", id);
        }
        Ok(out)
    }

    /// One user statement: 1.x's InfluxQL a POST; 2.x's a request, its ids
    /// looked up first.
    async fn run_user_statement(
        &self,
        statement: &overterm_database::users::UserStatement,
        version: Version,
    ) -> Result<(), DatabaseError> {
        use crate::influx_users::Influx2UserStatements;
        use overterm_database::users::UserRequest;
        if version != Version::V2 {
            self.influxql(&statement.sql, None, true).await?;
            return Ok(());
        }
        let Some(request) = UserRequest::parse(&statement.sql) else {
            return Err(DatabaseError::failed(format!("Couldn't read {}.", statement.shown)));
        };
        let path = self.resolved(&request.path).await?;
        let body = match &request.body {
            Some(raw) => Some(self.resolved(raw).await?),
            None => None,
        };
        if request.only_new {
            let name = Influx2UserStatements::new_name(request.body.as_deref()).unwrap_or_default();
            if self.user_id(&name).await?.is_some() {
                return Err(DatabaseError::failed(
                    "There is already such a user — nothing was changed.",
                ));
            }
        }
        let method = Method::from_bytes(request.method.as_bytes())
            .map_err(|_| DatabaseError::failed(format!("Couldn't read {}.", statement.shown)))?;
        let body = body.map(|it| (it.into_bytes(), "application/json"));
        self.send(method, &path, &[], body, "application/json").await?;
        Ok(())
    }
}

impl overterm_database::users::UserManagement for InfluxDb {
    fn users(&self) -> Answer<'_, Monitored<Vec<overterm_database::users::DatabaseUser>>> {
        use crate::influx_users;
        Box::pin(async move {
            match self.resolved_version().await? {
                Version::V1 => Ok(match self.admin("SHOW USERS").await? {
                    Monitored::Value(series) => Monitored::Value(influx_users::users1(&series)),
                    Monitored::Unavailable(gap) => Monitored::Unavailable(gap),
                }),
                Version::V2 => {
                    // A page is 100 at most.
                    let mut users = Vec::new();
                    let mut offset = 0;
                    loop {
                        let offset_text = offset.to_string();
                        let page = match self
                            .get("/api/v2/users", &[("limit", "100"), ("offset", &offset_text)])
                            .await
                        {
                            Ok(data) => influx_users::users2(&data),
                            Err(error) => {
                                return Ok(Monitored::Unavailable(MonitorGap {
                                    reason: format!("This token may not read the users: {error}"),
                                    fix: Some(
                                        "influx auth create --read-users …  (or the operator token)"
                                            .into(),
                                    ),
                                }));
                            }
                        };
                        let count = page.len();
                        users.extend(page);
                        if count < 100 || users.len() >= 10_000 {
                            break;
                        }
                        offset += 100;
                    }
                    Ok(Monitored::Value(users))
                }
                Version::V3 => Ok(Monitored::gap(
                    "InfluxDB 3 has tokens, not users — `influxdb3 create token` makes them.",
                )),
            }
        })
    }

    fn grants<'a>(
        &'a self,
        user: &'a overterm_database::users::DatabaseUser,
    ) -> Answer<'a, Monitored<Vec<overterm_database::users::DatabaseGrant>>> {
        use crate::influx_users;
        Box::pin(async move {
            match self.resolved_version().await? {
                Version::V1 => {
                    if user.superuser {
                        return Ok(Monitored::Value(vec![influx_users::admin_grant()]));
                    }
                    let statement = format!("SHOW GRANTS FOR {}", influx_users::name(&user.name));
                    let series =
                        self.influxql(&statement, None, false).await?.pop().unwrap_or_default();
                    Ok(Monitored::Value(influx_users::grants1(&series)))
                }
                Version::V2 => {
                    let Some(id) = self.user_id(&user.name).await? else {
                        return Ok(Monitored::gap(&format!("{} is gone.", user.name)));
                    };
                    let data = self.get("/api/v2/authorizations", &[("userID", &id)]).await?;
                    Ok(Monitored::Value(influx_users::tokens(&data)))
                }
                Version::V3 => Ok(Monitored::gap("InfluxDB 3 has tokens, not users.")),
            }
        })
    }

    /// 1.x: each statement InfluxQL, a POST. 2.x: each a request, its
    /// `{user:name}` and `{org}` the ids they name, looked up first.
    fn run(&self, statements: Vec<overterm_database::users::UserStatement>) -> Answer<'_, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("changing users".into()));
            }
            let version = self.resolved_version().await?;
            for statement in &statements {
                if let Err(error) = self.run_user_statement(statement, version).await {
                    return Err(DatabaseError::failed(statement.scrub(&error.to_string())));
                }
            }
            Ok(())
        })
    }

    fn statements(
        &self,
    ) -> overterm_database::driver::Told<'_, Box<dyn overterm_database::users::UserStatementMaking>>
    {
        use crate::influx_users::{Influx2UserStatements, InfluxUserStatements};
        use overterm_database::users::UserStatementMaking;
        Box::pin(async move {
            if self.resolved_version().await.ok() == Some(Version::V2) {
                Box::new(Influx2UserStatements) as Box<dyn UserStatementMaking>
            } else {
                Box::new(InfluxUserStatements) as Box<dyn UserStatementMaking>
            }
        })
    }
}
