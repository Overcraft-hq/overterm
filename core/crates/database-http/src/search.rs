//! Elasticsearch and OpenSearch over their REST API — one driver, as the two
//! share it (Swift's `SearchDriver`): a base URL (TLS or not, a path behind a
//! proxy, a tunnel's local end), Basic auth with a user, an API key or a
//! bearer token without one, and AWS's SigV4 for a managed OpenSearch signed
//! with a profile's keys.
//!
//! A console's request is Kibana Dev Tools': `GET /orders/_search` and its
//! JSON body. A search's hits come back as rows, `_cat`'s as rows
//! (`format=json` added), SQL's and ES|QL's as their columns, anything else as
//! its JSON in one cell (`overterm_database::console::search`).

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::Connection;
use overterm_database::console::search::{self, Request as SearchRequest};
use overterm_database::driver::{Answer, Driver};
use overterm_database::monitoring::{
    MonitorPart, Monitored, Monitoring, ServerOverview, Session, SessionStop, Sizes, SlowQuery,
};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_net::{Method, Net, Request};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::http::{AwsCredentials, Http, Place};

type Fields = BTreeMap<String, Vec<(String, String)>>;

#[derive(Default)]
struct Caches {
    mappings: Option<Fields>,
    streams: Option<BTreeMap<String, Vec<String>>>,
    aliases: Option<BTreeMap<String, Vec<String>>>,
}

pub struct Search {
    config: Connection,
    password: Option<Zeroizing<String>>,
    aws: Option<AwsCredentials>,
    /// The name AWS's endpoint has, where `host` is a tunnel's local end.
    aws_host: String,
    http: Http,
    product: Mutex<Option<String>>,
    caches: Mutex<Caches>,
}

/// A path's characters as they go on the wire: `*` and `,` as they are (index
/// patterns), a space or a `#` escaped; what is escaped already kept.
pub fn encode_path(path: &str) -> String {
    let escaped_already = path
        .as_bytes()
        .windows(3)
        .any(|it| it[0] == b'%' && it[1].is_ascii_hexdigit() && it[2].is_ascii_hexdigit());
    if escaped_already {
        return path.to_owned();
    }
    // Foundation's `urlPathAllowed`, and `*`, `,`.
    escape_but(path, b"-._~!$&'()*+,;=:@/")
}

/// The query as written, but what may not stand in one: `+` and `#` too.
pub fn encode_query(query: &str) -> String {
    // Foundation's `urlQueryAllowed` and `%`, without `+` and `#`.
    escape_but(query, b"-._~!$&'()*,;=:@/?%")
}

fn escape_but(text: &str, allowed: &[u8]) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || allowed.contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The method sent. A GET with a body to an API that takes POST to read the
/// same — `_search`, `_count`… — goes as that POST, as Swift's had to (its
/// URLSession sends no body with a GET); to any other it is refused rather
/// than sent without its body.
pub fn wire_method(request: &SearchRequest) -> Result<String, DatabaseError> {
    if request.method != "GET" || request.body.is_none() {
        return Ok(request.method.clone());
    }
    match request.endpoint() {
        Some(endpoint) if search::READING_POSTS.contains(&endpoint.as_str()) => Ok("POST".into()),
        _ => Err(DatabaseError::failed(format!(
            "{} can't carry a body from here — only the APIs that read by POST too (_search, _count, _msearch…) can.",
            request.verb()
        ))),
    }
}

impl Search {
    /// `aws`: a profile's keys, when the connection names one.
    pub fn new(
        net: &Net,
        connection: Connection,
        password: Option<Zeroizing<String>>,
        aws: Option<AwsCredentials>,
        server_name: Option<&str>,
    ) -> Result<Search, DatabaseError> {
        let place = Place::of(&connection);
        let http = Http::new(net, &connection, place, server_name, Duration::from_secs(120))?;
        Ok(Search {
            aws_host: server_name.unwrap_or(&connection.host).to_owned(),
            config: connection,
            password,
            aws,
            http,
            product: Mutex::new(None),
            caches: Mutex::new(Caches::default()),
        })
    }

    /// What the server said it is, at connect: "Elasticsearch 8.15.0".
    pub fn product(&self) -> Option<String> {
        self.product.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) fn config(&self) -> &Connection {
        &self.config
    }

    fn title(&self) -> &'static str {
        self.config.kind.title()
    }

    /// `/base/path?query` — the path as written, its query kept.
    pub fn path(&self, path: &str) -> String {
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let base = self.config.base_path.trim_matches('/');
        let mut out = String::new();
        if !base.is_empty() {
            out.push('/');
            out.push_str(&encode_path(base));
        }
        out.push_str(&encode_path(route));
        if !query.is_empty() {
            out.push('?');
            out.push_str(&encode_query(query));
        }
        out
    }

    /// One request, signed in, its answer's body and status.
    pub async fn send(&self, request: &SearchRequest) -> Result<(Vec<u8>, u16), DatabaseError> {
        let method = Method::from_bytes(wire_method(request)?.as_bytes())
            .map_err(|_| DatabaseError::failed(format!("{} isn't a method.", request.method)))?;
        let mut http =
            Request::new(method, self.path(&request.path)).header("Accept", "application/json");
        if let Some(body) = &request.body {
            let kind =
                if request.is_ndjson() { "application/x-ndjson" } else { "application/json" };
            http = http.header("Content-Type", kind).body(body.clone().into_bytes());
        }
        let http = self.sign(http)?;
        let response = self.http.send(http).await.map_err(|error| self.reach(error))?;
        Ok((response.body, response.status))
    }

    /// Why it couldn't be reached, as can be acted on.
    fn reach(&self, error: DatabaseError) -> DatabaseError {
        let said = error.to_string();
        if said.starts_with("TLS failed") {
            return DatabaseError::failed(format!(
                "{said} A self-signed certificate (Elasticsearch's own, at first start) needs TLS “On — don't check the certificate”."
            ));
        }
        error
    }

    /// Basic, ApiKey, Bearer — or AWS's SigV4 with a profile's keys.
    fn sign(&self, request: Request) -> Result<Request, DatabaseError> {
        if !self.config.aws_profile.is_empty() {
            let Some(aws) = &self.aws else {
                return Err(DatabaseError::failed(format!(
                    "The AWS profile “{}” has no access key in ~/.aws/credentials.",
                    self.config.aws_profile
                )));
            };
            let region = if self.config.location.is_empty() {
                search::aws_region(&self.aws_host)
                    .or_else(|| aws.region.clone())
                    .unwrap_or_else(|| "us-east-1".into())
            } else {
                self.config.location.clone()
            };
            let service = search::aws_service(&self.aws_host);
            return Ok(aws.signed(
                request,
                self.http.host_header(),
                self.http.tls(),
                &region,
                service,
            ));
        }
        Ok(
            match search::auth_header(
                &self.config.user,
                self.password.as_deref().map(String::as_str),
            ) {
                Some(header) => request.header("Authorization", header),
                None => request,
            },
        )
    }

    /// The answer's body, or the server's own words for why not.
    pub async fn checked(&self, request: &SearchRequest) -> Result<(Vec<u8>, u16), DatabaseError> {
        let (data, status) = self.send(request).await?;
        let error = || search::error(&data, status);
        match status {
            200..300 => Ok((data, status)),
            404 if request.method == "HEAD" => Ok((data, status)),
            401 => {
                let how = if self.config.user.is_empty() {
                    "an API key (or “Bearer …”) as the password".to_owned()
                } else {
                    format!("user {} and its password", self.config.user)
                };
                Err(DatabaseError::failed(format!(
                    "{} refused the credentials (401) — {how}. {}",
                    self.title(),
                    error()
                )))
            }
            403 if !self.config.aws_profile.is_empty() => Err(DatabaseError::failed(format!(
                "AWS refused the signed request (403): {}",
                error()
            ))),
            403 => Err(DatabaseError::failed(format!("Not allowed (403): {}", error()))),
            _ => Err(DatabaseError::failed(error())),
        }
    }

    async fn json(&self, path: &str) -> Result<Value, DatabaseError> {
        let request = get(path);
        let (data, _) = self.checked(&request).await?;
        serde_json::from_slice(&data).map_err(|error| {
            DatabaseError::failed(format!("{}'s answer isn't JSON: {error}", self.title()))
        })
    }

    async fn run(&self, text: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        let mut request = SearchRequest::parse(text)?;
        if self.config.read_only && !request.only_reads() {
            return Err(DatabaseError::ReadOnly(request.verb()));
        }
        // `_cat`'s text table as rows: its JSON, unless a format is asked for.
        if request.endpoint().as_deref() == Some("_cat") && !request.path.contains("format=") {
            request.path +=
                if request.path.contains('?') { "&format=json" } else { "?format=json" };
        }
        let started = Instant::now();
        let (data, status) = self.checked(&request).await?;
        let mut result = search::result(&data, &request, status, limit);
        result.duration = started.elapsed();
        if !request.only_reads() {
            *self.caches.lock().unwrap_or_else(PoisonError::into_inner) = Caches::default();
        }
        Ok(result)
    }

    /// Whether a folder is listed: it has something in it — or it couldn't be
    /// read, and opening it says why. An API this server doesn't have (an
    /// older one's data streams) is no folder.
    async fn lists(&self, path: &str, empty: Result<bool, DatabaseError>) -> bool {
        match empty {
            Ok(empty) => !empty,
            Err(_) => match self.send(&get(path)).await {
                Ok((_, status)) => ![400, 404, 405, 410, 501].contains(&status),
                Err(_) => true,
            },
        }
    }

    async fn mappings(&self) -> Result<Fields, DatabaseError> {
        if let Some(found) = &self.caches.lock().unwrap_or_else(PoisonError::into_inner).mappings {
            return Ok(found.clone());
        }
        // Hidden too: a data stream's backing indices are.
        let (data, _) = self.checked(&get("/_mapping?expand_wildcards=open,hidden")).await?;
        let found = search::mappings(&data);
        self.caches.lock().unwrap_or_else(PoisonError::into_inner).mappings = Some(found.clone());
        Ok(found)
    }

    /// Data streams, each its backing indices, oldest first.
    async fn streams(&self) -> Result<BTreeMap<String, Vec<String>>, DatabaseError> {
        if let Some(found) = &self.caches.lock().unwrap_or_else(PoisonError::into_inner).streams {
            return Ok(found.clone());
        }
        let object = self.json("/_data_stream").await?;
        let mut found = BTreeMap::new();
        for stream in object.get("data_streams").and_then(Value::as_array).into_iter().flatten() {
            let Some(name) = stream.get("name").and_then(Value::as_str) else { continue };
            if search::is_hidden(name) {
                continue;
            }
            let indices = stream
                .get("indices")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|it| it.get("index_name")?.as_str().map(str::to_owned))
                .collect();
            found.insert(name.to_owned(), indices);
        }
        self.caches.lock().unwrap_or_else(PoisonError::into_inner).streams = Some(found.clone());
        Ok(found)
    }

    /// Aliases, each the indices behind it.
    async fn aliases(&self) -> Result<BTreeMap<String, Vec<String>>, DatabaseError> {
        if let Some(found) = &self.caches.lock().unwrap_or_else(PoisonError::into_inner).aliases {
            return Ok(found.clone());
        }
        let rows = self.json("/_cat/aliases?format=json&h=alias,index").await?;
        let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for row in rows.as_array().into_iter().flatten() {
            let (Some(alias), Some(index)) = (
                row.get("alias").and_then(Value::as_str),
                row.get("index").and_then(Value::as_str),
            ) else {
                continue;
            };
            if !search::is_hidden(alias) {
                found.entry(alias.to_owned()).or_default().push(index.to_owned());
            }
        }
        self.caches.lock().unwrap_or_else(PoisonError::into_inner).aliases = Some(found.clone());
        Ok(found)
    }
}

fn get(path: &str) -> SearchRequest {
    SearchRequest { method: "GET".into(), path: path.into(), body: None }
}

fn table(schema: &str, name: &str, is_view: bool, detail: Option<String>) -> CatalogTable {
    CatalogTable { schema: schema.to_owned(), name: name.to_owned(), is_view, detail }
}

impl Driver for Search {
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
        Box::pin(async move {
            // AWS's Serverless has no root; its indices answer.
            if search::aws_service(&self.aws_host) == "aoss" {
                self.checked(&get("/_cat/indices?format=json")).await?;
                *self.product.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some("OpenSearch Serverless".into());
                return Ok(());
            }
            let root = self.json("/").await?;
            let version = root.get("version");
            let distribution = version
                .and_then(|it| it.get("distribution"))
                .and_then(Value::as_str)
                .map(str::to_lowercase);
            let name = if distribution.as_deref() == Some("opensearch") {
                "OpenSearch"
            } else {
                "Elasticsearch"
            };
            let number =
                version.and_then(|it| it.get("number")).and_then(Value::as_str).unwrap_or("");
            *self.product.lock().unwrap_or_else(PoisonError::into_inner) =
                Some(format!("{name} {number}").trim().to_owned());
            Ok(())
        })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move { self.http.close() })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        Box::pin(self.run(sql, limit))
    }

    /// Indices, data streams, aliases — the folders that have any.
    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            let mut out = vec![search::INDICES_SCHEMA.to_owned()];
            let streams = self.streams().await.map(|it| it.is_empty());
            if self.lists("/_data_stream", streams).await {
                out.push(search::DATA_STREAMS_SCHEMA.to_owned());
            }
            let aliases = self.aliases().await.map(|it| it.is_empty());
            if self.lists("/_cat/aliases?format=json&h=alias,index", aliases).await {
                out.push(search::ALIASES_SCHEMA.to_owned());
            }
            Ok(out)
        })
    }

    /// A folder's names, each with its documents counted.
    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            Ok(match schema {
                search::DATA_STREAMS_SCHEMA => self
                    .streams()
                    .await?
                    .keys()
                    .map(|name| table(schema, name, false, Some("data stream".into())))
                    .collect(),
                search::ALIASES_SCHEMA => self
                    .aliases()
                    .await?
                    .iter()
                    .map(|(name, indices)| {
                        let detail = if indices.len() == 1 {
                            indices[0].clone()
                        } else {
                            format!("{} indices", indices.len())
                        };
                        table(schema, name, true, Some(detail))
                    })
                    .collect(),
                _ => {
                    let rows = self
                        .json("/_cat/indices?format=json&h=index,docs.count,health,status&s=index")
                        .await?;
                    rows.as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|row| {
                            let name = row.get("index")?.as_str()?;
                            if search::is_hidden(name) {
                                return None;
                            }
                            let closed = row.get("status").and_then(Value::as_str) == Some("close");
                            let detail = if closed {
                                Some("closed".into())
                            } else {
                                search::docs(row.get("docs.count").and_then(Value::as_str))
                            };
                            Some(table(schema, name, false, detail))
                        })
                        .collect()
                }
            })
        })
    }

    /// Every field of the folder's indices: an index's mapping, a data
    /// stream's newest backing index's, an alias's first index's.
    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            let mappings = self.mappings().await?;
            let columns = |name: &str, index: Option<&String>| -> Vec<CatalogColumn> {
                let Some(fields) = index.and_then(|index| mappings.get(index)) else {
                    return Vec::new();
                };
                fields
                    .iter()
                    .map(|(field, kind)| CatalogColumn {
                        table: name.to_owned(),
                        name: field.clone(),
                        kind: kind.clone(),
                        nullable: true,
                    })
                    .collect()
            };
            Ok(match schema {
                search::DATA_STREAMS_SCHEMA => self
                    .streams()
                    .await?
                    .iter()
                    .flat_map(|(name, indices)| columns(name, indices.last()))
                    .collect(),
                search::ALIASES_SCHEMA => self
                    .aliases()
                    .await?
                    .iter()
                    .flat_map(|(name, indices)| columns(name, indices.first()))
                    .collect(),
                _ => mappings
                    .keys()
                    .filter(|name| !search::is_hidden(name))
                    .flat_map(|name| columns(name, Some(name)))
                    .collect(),
            })
        })
    }
}

/// Elasticsearch's and OpenSearch's Server page, every request through the
/// driver's own session and credentials (Swift's `SearchDriver`
/// monitoring). No Locks: a search engine has none a client takes.
impl Monitoring for Search {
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
            if self.product().is_none() {
                self.connect().await?;
            }
            let mut notes = Vec::new();
            let health =
                self.json("/_cluster/health").await.ok().and_then(|it| it.as_object().cloned());
            if health.is_none() {
                notes.push(
                    "_cluster/health wasn't readable — it takes the monitor cluster privilege."
                        .to_string(),
                );
            }
            let nodes = self
                .json("/_nodes/stats/jvm,os,fs")
                .await
                .ok()
                .and_then(|it| it.as_object().cloned());
            let product = self.product().unwrap_or_else(|| self.title().to_string());
            let mut overview = crate::search_monitor::overview(
                &product,
                &health.unwrap_or_default(),
                &nodes.unwrap_or_default(),
            );
            // What the nodes are busy with: hot_threads' headline lines.
            if let Ok((data, _)) =
                self.checked(&get("/_nodes/hot_threads?threads=3&interval=200ms")).await
            {
                overview
                    .notes
                    .extend(crate::search_monitor::hot_threads(&String::from_utf8_lossy(&data)));
            }
            notes.append(&mut overview.notes);
            overview.notes = notes;
            Ok(overview)
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async move {
            Ok(match self.json("/_tasks?detailed=true&group_by=none").await {
                Ok(answer) => Monitored::Value(crate::search_monitor::tasks(&answer)),
                Err(error) => Monitored::gap(&format!(
                    "The tasks couldn't be listed: {error} — it takes the monitor cluster privilege."
                )),
            })
        })
    }

    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        Box::pin(async move {
            let opensearch = self.config.kind == overterm_database::connection::Kind::Opensearch;
            if opensearch {
                // OpenSearch's Query Insights plugin keeps the slowest searches.
                let (data, status) = self.send(&get("/_insights/top_queries?type=latency")).await?;
                if status == 200 {
                    let top = crate::search_monitor::top_queries(&data);
                    if !top.is_empty() {
                        return Ok(Monitored::Value(top));
                    }
                    // Off, it answers an empty list: the setting says why.
                    let settings = self
                        .json("/_cluster/settings?include_defaults=true&flat_settings=true")
                        .await
                        .ok();
                    if !crate::search_monitor::insights_off(settings.as_ref()) {
                        return Ok(Monitored::Value(top));
                    }
                }
                let said = search::error(&data, status);
                if status == 200 || said.contains("not enabled") {
                    return Ok(Monitored::Unavailable(crate::search_monitor::insights_gap()));
                }
            }
            let thresholds = self
                .json("/_all/_settings/index.search.slowlog.threshold.*?flat_settings=true")
                .await
                .ok()
                .and_then(|it| it.as_object().cloned())
                .unwrap_or_default();
            Ok(Monitored::Unavailable(crate::search_monitor::slowlog_gap(
                &thresholds,
                self.title(),
                opensearch,
            )))
        })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async move {
            let path = "/_cat/indices?format=json&bytes=b&h=index,docs.count,store.size,pri,rep,health,status&s=store.size:desc";
            Ok(match self.json(path).await {
                Ok(rows) => {
                    let rows: Vec<_> = rows
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|it| it.as_object().cloned())
                        .collect();
                    Monitored::Value(crate::search_monitor::sizes(&rows))
                }
                Err(error) => Monitored::gap(&format!("The indices couldn't be listed: {error}")),
            })
        })
    }

    fn stop_session<'a>(&'a self, session: &'a str, terminate: bool) -> Answer<'a, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("POST _tasks/_cancel".into()));
            }
            if terminate {
                return Err(DatabaseError::failed(
                    "A task is cancelled; there is no session to end.",
                ));
            }
            if !crate::search_monitor::is_task_id(session) {
                return Err(DatabaseError::failed(format!(
                    "“{session}” isn't a task's id (node:number)."
                )));
            }
            let request = SearchRequest {
                method: "POST".into(),
                path: format!("/_tasks/{session}/_cancel"),
                body: None,
            };
            let (data, _) = self.checked(&request).await?;
            // A task or node not found is a 200 with its failure inside.
            if let Some(failure) = crate::search_monitor::cancel_failure(&data) {
                return Err(DatabaseError::failed(format!(
                    "Task {session} wasn't cancelled: {failure}"
                )));
            }
            Ok(())
        })
    }

    fn session_stops(&self, session: &Session) -> Option<Vec<SessionStop>> {
        Some(crate::search_monitor::session_stops(session))
    }
}
