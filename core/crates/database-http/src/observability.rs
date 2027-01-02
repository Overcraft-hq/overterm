//! Prometheus, Loki and Tempo over their HTTP APIs — one driver, as their
//! connections are alike (Swift's `ObservabilityDriver`): Basic auth with a
//! user, a bearer token without one, a tenant (the database field) as
//! `X-Scope-OrgID`. A query runs over a window of time; what it gives is rows
//! for the grid and, beside them, the series, lines or traces themselves
//! ([`Observed::payload`]). How the answers are read is
//! `overterm_database::observability`'s.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::{Connection, Kind};
use overterm_database::driver::{Answer, Driver};
use overterm_database::observability::{self as obs, LokiLine, Payload, TimeRange, TraceDetail};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_net::{Net, Request};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::http::{Http, Place, escaped, uuid};

/// A query's answer: its rows, and what they were made from.
#[derive(Clone, Debug, PartialEq)]
pub struct Observed {
    pub result: QueryResult,
    pub payload: Option<Payload>,
}

/// Why a request failed: its status kept, for Tempo's fallback.
struct Failure {
    status: u16,
    error: DatabaseError,
}

impl From<DatabaseError> for Failure {
    fn from(error: DatabaseError) -> Failure {
        Failure { status: 0, error }
    }
}

pub struct Observability {
    config: Connection,
    password: Zeroizing<String>,
    http: Http,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |it| it.as_secs_f64())
}

fn seconds(time: f64) -> String {
    format!("{time:.3}")
}

fn nanos(time: f64) -> String {
    #[expect(clippy::cast_possible_truncation, reason = "a time in nanoseconds fits in 64 bits")]
    let nanos = (time * 1e9) as i64;
    nanos.to_string()
}

fn read<T>(answer: Result<T, String>) -> Result<T, DatabaseError> {
    answer.map_err(DatabaseError::failed)
}

impl Observability {
    pub fn new(
        net: &Net,
        connection: Connection,
        password: Option<Zeroizing<String>>,
        server_name: Option<&str>,
    ) -> Result<Observability, DatabaseError> {
        let place = Place::of(&connection);
        let http = Http::new(net, &connection, place, server_name, Duration::from_secs(120))?;
        Ok(Observability { config: connection, password: password.unwrap_or_default(), http })
    }

    fn kind(&self) -> Kind {
        self.config.kind
    }

    /// Bearer with a token alone, Basic with a user; the tenant as
    /// `X-Scope-OrgID`. The query sorted by name.
    fn request(&self, path: &str, query: &[(&str, &str)]) -> Request {
        let mut query = query.to_vec();
        query.sort_by_key(|it| it.0);
        let mut request =
            Request::get(self.http.path(path, &query)).header("Accept", "application/json");
        let (user, password) = (&self.config.user, self.password.as_str());
        if !password.is_empty() && user.is_empty() {
            request = request.header("Authorization", format!("Bearer {password}"));
        } else if !user.is_empty() {
            request = request.header("Authorization", Http::basic_always(user, password));
        }
        let tenant = self.config.database.trim();
        if !tenant.is_empty() {
            request = request.header("X-Scope-OrgID", tenant);
        }
        request
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>, Failure> {
        let response = self.http.send(self.request(path, query)).await?;
        let title = self.kind().title();
        match response.status {
            200..300 => Ok(response.body),
            401 | 403 => Err(DatabaseError::failed(format!(
                "{title} refused the credentials ({}) — a user and password for Basic auth, or only a token for Bearer.",
                response.status
            ))
            .into()),
            404 if path.ends_with("/status/buildinfo") || path == "/api/echo" => Ok(response.body),
            status => {
                // The server's own words: Prometheus's JSON `error`, Loki's
                // and Tempo's text.
                let json = serde_json::from_slice::<Value>(&response.body).ok();
                let message = match json.as_ref().and_then(|it| it.get("error")).and_then(Value::as_str) {
                    Some(error) => error.to_owned(),
                    None => {
                        let body = &response.body[..response.body.len().min(1000)];
                        let text = String::from_utf8_lossy(body).trim().to_owned();
                        if text.is_empty() { format!("{title} answered {status}.") } else { text }
                    }
                };
                Err(Failure { status, error: DatabaseError::failed(message) })
            }
        }
    }

    async fn data(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<u8>, DatabaseError> {
        self.get(path, query).await.map_err(|failure| failure.error)
    }

    /// A query over `range`, as of `now` (seconds since 1970).
    pub async fn observe(
        &self,
        text: &str,
        limit: usize,
        range: TimeRange,
        now: f64,
    ) -> Result<Observed, DatabaseError> {
        let query = obs::clean(text);
        if query.is_empty() {
            return Err(DatabaseError::failed("No query."));
        }
        let started = Instant::now();
        let mut observed = match self.kind() {
            Kind::Prometheus => self.prometheus(&query, limit, range, now).await?,
            Kind::Loki => self.loki(&query, limit, range, now).await?,
            _ => self.tempo(&query, limit, range, now).await?,
        };
        observed.result.duration = started.elapsed();
        Ok(observed)
    }

    fn rows(payload: Payload, limit: usize) -> Observed {
        Observed { result: obs::result(&payload, limit), payload: Some(payload) }
    }

    async fn prometheus(
        &self,
        query: &str,
        limit: usize,
        range: TimeRange,
        now: f64,
    ) -> Result<Observed, DatabaseError> {
        let plain = |result| Observed { result, payload: None };
        match query {
            ".targets" => {
                return Ok(plain(read(obs::targets(
                    &self.data("/api/v1/targets", &[("state", "active")]).await?,
                ))?));
            }
            ".alerts" => {
                return Ok(plain(read(obs::alerts(&self.data("/api/v1/alerts", &[]).await?))?));
            }
            ".rules" => return Ok(plain(rules(&self.data("/api/v1/rules", &[]).await?))),
            _ => {}
        }
        let (start, end) = range.window(now);
        let step = range.step().to_string();
        let (start_text, end_text) = (seconds(start), seconds(end));
        let ranged = self
            .data(
                "/api/v1/query_range",
                &[("query", query), ("start", &start_text), ("end", &end_text), ("step", &step)],
            )
            .await;
        match ranged {
            Ok(data) => Ok(Self::rows(Payload::Series(read(obs::prometheus(&data))?), limit)),
            Err(error) => {
                // `x[5m]`, a string: not a graph — what it is now, then.
                let said = error.to_string();
                if !said.contains("range vector") && !said.contains("string") {
                    return Err(error);
                }
                let data =
                    self.data("/api/v1/query", &[("query", query), ("time", &end_text)]).await?;
                let json: Value = serde_json::from_slice(&data).unwrap_or_default();
                let object =
                    json.get("data").and_then(Value::as_object).cloned().unwrap_or_default();
                if object.get("resultType").and_then(Value::as_str) == Some("matrix") {
                    // Each sample of each series a row.
                    let mut rows = Vec::new();
                    for series in obs::series(&object) {
                        for point in &series.points {
                            rows.push(vec![
                                Some(obs::signature(&series.labels)),
                                Some(obs::timestamp(point.time)),
                                Some(obs::format(point.value)),
                            ]);
                        }
                    }
                    let mut result = QueryResult::table(&["series", "time", "value"], rows, limit);
                    result.types = vec![String::new(); 3];
                    return Ok(plain(result));
                }
                Ok(Self::rows(Payload::Series(obs::series(&object)), limit))
            }
        }
    }

    async fn loki(
        &self,
        query: &str,
        limit: usize,
        range: TimeRange,
        now: f64,
    ) -> Result<Observed, DatabaseError> {
        let (start, end) = range.window(now);
        let (start, end, limit_text, step) =
            (nanos(start), nanos(end), limit.to_string(), range.step().to_string());
        let data = self
            .data(
                "/loki/api/v1/query_range",
                &[
                    ("query", query),
                    ("start", &start),
                    ("end", &end),
                    ("limit", &limit_text),
                    ("direction", "backward"),
                    ("step", &step),
                ],
            )
            .await?;
        Ok(Self::rows(read(obs::loki(&data))?, limit))
    }

    /// A log query's lines between two times, newest first.
    pub async fn logs(
        &self,
        text: &str,
        start: f64,
        end: f64,
        limit: usize,
    ) -> Result<Vec<LokiLine>, DatabaseError> {
        let query = obs::clean(text);
        let (start, end, limit) = (nanos(start), nanos(end), limit.to_string());
        let data = self
            .data(
                "/loki/api/v1/query_range",
                &[
                    ("query", &query),
                    ("start", &start),
                    ("end", &end),
                    ("limit", &limit),
                    ("direction", "backward"),
                ],
            )
            .await?;
        match read(obs::loki(&data))? {
            Payload::Logs(lines) => Ok(lines),
            _ => Err(DatabaseError::failed("A log query reads lines — a metric query isn't one.")),
        }
    }

    /// Live: the lines after `after` (nanoseconds), oldest first.
    pub async fn tail(
        &self,
        text: &str,
        after: i64,
        limit: usize,
    ) -> Result<Vec<LokiLine>, DatabaseError> {
        let query = obs::clean(text);
        let (start, end, limit) = ((after + 1).to_string(), nanos(now()), limit.to_string());
        let data = self
            .data(
                "/loki/api/v1/query_range",
                &[
                    ("query", &query),
                    ("start", &start),
                    ("end", &end),
                    ("limit", &limit),
                    ("direction", "forward"),
                ],
            )
            .await?;
        match read(obs::loki(&data))? {
            Payload::Logs(lines) => Ok(lines),
            _ => Err(DatabaseError::failed("Live follows log lines — a metric query isn't one.")),
        }
    }

    async fn tempo(
        &self,
        query: &str,
        limit: usize,
        range: TimeRange,
        now: f64,
    ) -> Result<Observed, DatabaseError> {
        if obs::is_trace_id(query) {
            return Ok(Self::rows(Payload::Trace(self.trace(query).await?), 10_000));
        }
        let (start, end) = range.window(now);
        #[expect(clippy::cast_possible_truncation, reason = "seconds since 1970")]
        let (start, end) = ((start as i64).to_string(), (end as i64).to_string());
        let most = limit.min(500).to_string();
        let data = self
            .data(
                "/api/search",
                &[("q", query), ("start", &start), ("end", &end), ("limit", &most)],
            )
            .await?;
        let mut observed = Self::rows(Payload::Traces(read(obs::tempo_search(&data))?), limit);
        if observed.result.rows.is_empty() {
            let zone = jiff::tz::TimeZone::system();
            observed.result.message = Some(format!("No traces in the {}.", range.phrase(&zone)));
        }
        Ok(observed)
    }

    /// A trace by its id: Tempo's v2 API, else v1 (before 2.5).
    pub async fn trace(&self, id: &str) -> Result<TraceDetail, DatabaseError> {
        let data = match self.get(&format!("/api/v2/traces/{id}"), &[]).await {
            Ok(data) => data,
            Err(failure) if failure.status == 404 => {
                self.data(&format!("/api/traces/{id}"), &[]).await?
            }
            Err(failure) => return Err(failure.error),
        };
        read(obs::tempo_trace(&data, id, &mut uuid))
    }

    /// Metric names, Loki's labels, Tempo's tags.
    pub async fn names(&self) -> Result<Vec<String>, DatabaseError> {
        let (start, end) = TimeRange::H6.window(now());
        match self.kind() {
            Kind::Prometheus => {
                read(obs::names(&self.data("/api/v1/label/__name__/values", &[]).await?))
            }
            Kind::Loki => {
                let (start, end) = (nanos(start), nanos(end));
                read(obs::names(
                    &self.data("/loki/api/v1/labels", &[("start", &start), ("end", &end)]).await?,
                ))
            }
            _ => match self.data("/api/v2/search/tags", &[]).await {
                Ok(data) => read(obs::tempo_tags(&data)),
                Err(_) => read(obs::tempo_tags(&self.data("/api/search/tags", &[]).await?)),
            },
        }
    }

    /// A metric's labels, a Loki label's values, a Tempo tag's values.
    pub async fn values(&self, name: &str) -> Result<Vec<String>, DatabaseError> {
        let (start, end) = TimeRange::H6.window(now());
        match self.kind() {
            Kind::Prometheus => {
                let (start, end) = (seconds(start), seconds(end));
                let data = self
                    .data("/api/v1/labels", &[("match[]", name), ("start", &start), ("end", &end)])
                    .await?;
                Ok(read(obs::names(&data))?.into_iter().filter(|it| it != "__name__").collect())
            }
            Kind::Loki => {
                let (start, end) = (nanos(start), nanos(end));
                let path = format!("/loki/api/v1/label/{}/values", escaped(name));
                read(obs::names(&self.data(&path, &[("start", &start), ("end", &end)]).await?))
            }
            _ => {
                let tag = escaped(name);
                match self.data(&format!("/api/v2/search/tag/{tag}/values"), &[]).await {
                    Ok(data) => read(obs::tempo_values(&data)),
                    Err(_) => read(obs::tempo_values(
                        &self.data(&format!("/api/search/tag/{tag}/values"), &[]).await?,
                    )),
                }
            }
        }
    }
}

/// Prometheus's rules, a row each.
fn rules(data: &[u8]) -> QueryResult {
    let json: Value = serde_json::from_slice(data).unwrap_or_default();
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut rows = Vec::new();
    let groups = json.get("data").and_then(|it| it.get("groups")).and_then(Value::as_array);
    for group in groups.into_iter().flatten() {
        for rule in group.get("rules").and_then(Value::as_array).into_iter().flatten() {
            rows.push(vec![
                text(group, "name"),
                text(rule, "name"),
                text(rule, "type"),
                text(rule, "health"),
                text(rule, "state"),
                text(rule, "query"),
            ]);
        }
    }
    let mut result = QueryResult::table(
        &["group", "rule", "type", "health", "state", "query"],
        rows,
        usize::MAX,
    );
    result.truncated = false;
    result
}

impl Driver for Observability {
    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async move {
            let path = match self.kind() {
                Kind::Prometheus => "/api/v1/status/buildinfo",
                Kind::Loki => "/loki/api/v1/labels",
                _ => "/api/echo",
            };
            self.data(path, &[]).await.map(|_| ())
        })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move { self.http.close() })
    }

    /// For the page's own window of time, Live and the trace's waterfall.
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    /// Over the last hour.
    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        Box::pin(async move { Ok(self.observe(sql, limit, TimeRange::H1, now()).await?.result) })
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            Ok(vec![
                match self.kind() {
                    Kind::Prometheus => "metrics",
                    Kind::Loki => "labels",
                    _ => "tags",
                }
                .to_owned(),
            ])
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            Ok(self
                .names()
                .await?
                .into_iter()
                .map(|name| CatalogTable {
                    schema: schema.to_owned(),
                    name,
                    is_view: false,
                    detail: None,
                })
                .collect())
        })
    }

    fn columns<'a>(&'a self, _schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move { Ok(Vec::new()) })
    }
}
