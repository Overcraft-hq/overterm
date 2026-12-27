//! BigQuery over its REST API (Swift's `BigQueryDriver`): a statement is a
//! job (`jobs.query`), its results asked for until it is done; the tree is
//! the project's datasets → their tables → `INFORMATION_SCHEMA.COLUMNS`.
//!
//! Signing in is a service account's key — a JWT signed with its RSA key
//! (RS256), traded for an access token at its `token_uri` — or the person's
//! own gcloud (`gcloud auth print-access-token`, run through
//! overterm-platform). A token is kept until a minute before it expires.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::{BigQueryAuth, Connection, Kind, SslMode};
use overterm_database::driver::{Answer, Driver};
use overterm_database::error_place;
use overterm_database::monitoring::{
    self, MonitorPart, Monitored, Monitoring, ServerOverview, Session, SessionStop, Sizes,
    SlowQuery,
};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::s3::Url;
use overterm_net::{Method, Net, Request};
use overterm_platform::process::{Command, Environment, Exit, Run, Runner};
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use crate::bigquery_monitor as page;
use crate::http::{Http, Place, escaped, text};

/// Where BigQuery's API is.
pub const API: &str = "https://bigquery.googleapis.com";
/// Google's token endpoint, unless a key names another.
pub const TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
pub const SCOPE: &str = "https://www.googleapis.com/auth/bigquery";

/// How the person's gcloud is run.
#[derive(Clone)]
pub struct Gcloud {
    pub runner: Runner,
    pub environment: Environment,
    /// The person's home: where gcloud runs, and one of the places it is.
    pub home: PathBuf,
    /// Another program in gcloud's place: a test's stand-in.
    pub program: Option<PathBuf>,
}

impl Gcloud {
    /// Where gcloud's installers put it.
    pub fn candidates(home: &Path) -> Vec<PathBuf> {
        vec![
            "/opt/homebrew/bin/gcloud".into(),
            "/usr/local/bin/gcloud".into(),
            home.join("google-cloud-sdk/bin/gcloud"),
            "/opt/homebrew/share/google-cloud-sdk/bin/gcloud".into(),
        ]
    }

    /// An access token, from `gcloud auth print-access-token`.
    pub async fn token(&self) -> Result<String, DatabaseError> {
        let program = match &self.program {
            Some(program) => program.clone(),
            None => Self::candidates(&self.home)
                .into_iter()
                .find(|it| is_executable(it))
                .ok_or_else(|| {
                    DatabaseError::failed("gcloud isn't installed — or use a service account key.")
                })?,
        };
        let command = Command::new(program, self.environment.clone())
            .args(["auth", "print-access-token"])
            .directory(&self.home);
        let finished = self
            .runner
            .run(Run::new(command).timeout(Some(Duration::from_secs(30))))
            .await
            .map_err(|error| DatabaseError::failed(format!("gcloud: {error}")))?;
        if finished.exit != Exit::Code(0) {
            let said = String::from_utf8_lossy(&finished.stderr).trim().to_owned();
            return Err(DatabaseError::failed(format!("gcloud: {said}")));
        }
        let token = String::from_utf8_lossy(&finished.stdout).trim().to_owned();
        if token.is_empty() {
            return Err(DatabaseError::failed("gcloud gave no token — run gcloud auth login."));
        }
        Ok(token)
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|it| it.is_file() && it.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |it| it.as_secs())
}

fn base64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// A PEM's body as DER.
fn der(pem: &str) -> Option<Vec<u8>> {
    let body: String =
        pem.lines().map(str::trim).filter(|line| !line.starts_with("-----")).collect();
    base64::engine::general_purpose::STANDARD.decode(body).ok()
}

/// The JWT a service account signs: RS256, its claims sorted, good for an hour.
pub fn jwt(
    email: &str,
    private_key: &str,
    audience: &str,
    now: u64,
    scope: &str,
) -> Result<String, DatabaseError> {
    let unreadable = || DatabaseError::failed("The service account's private key can't be read.");
    let header = json!({"alg": "RS256", "typ": "JWT"});
    let claims =
        json!({"aud": audience, "exp": now + 3600, "iat": now, "iss": email, "scope": scope});
    let signing = format!(
        "{}.{}",
        base64url(header.to_string().as_bytes()),
        base64url(claims.to_string().as_bytes())
    );
    let key = ring::signature::RsaKeyPair::from_pkcs8(&der(private_key).ok_or_else(unreadable)?)
        .map_err(|_| unreadable())?;
    let mut signature = vec![0; key.public().modulus_len()];
    key.sign(
        &ring::signature::RSA_PKCS1_SHA256,
        &ring::rand::SystemRandom::new(),
        signing.as_bytes(),
        &mut signature,
    )
    .map_err(|_| unreadable())?;
    Ok(format!("{signing}.{}", base64url(&signature)))
}

/// A transport to the server a URL names, and the URL's path.
fn reach(net: &Net, address: &str, timeout: Duration) -> Result<(Http, String), DatabaseError> {
    let url = Url::parse(address)
        .ok_or_else(|| DatabaseError::failed(format!("{address} isn't an address.")))?;
    let mut place = Connection::new("", "", Kind::Bigquery);
    place.host = url.host.clone();
    place.ssl_mode = if url.scheme == "https" { SslMode::VerifyFull } else { SslMode::Disable };
    let tls = url.scheme == "https";
    let port = url.port.unwrap_or(if tls { 443 } else { 80 });
    let http = Http::new(net, &place, Place::with(&place, tls, port), None, timeout)?;
    let path = url.path.trim_end_matches('/').to_owned();
    Ok((http, path))
}

pub struct BigQuery {
    config: Connection,
    net: Net,
    service_account: Option<Zeroizing<String>>,
    gcloud: Option<Gcloud>,
    http: Http,
    /// `/bigquery/v2/projects/<project>`, after the API's own path.
    base: String,
    token: Mutex<Option<(Zeroizing<String>, u64)>>,
    /// The jobs the Server page's own reads ran: never cancelled from it.
    own_jobs: Mutex<HashSet<String>>,
    /// Where each listed job runs, for its cancel.
    job_locations: Mutex<HashMap<String, String>>,
}

impl BigQuery {
    /// `api`: BigQuery's address — [`API`], or a test's server.
    pub fn new(
        net: &Net,
        connection: Connection,
        service_account: Option<Zeroizing<String>>,
        gcloud: Option<Gcloud>,
        api: &str,
    ) -> Result<BigQuery, DatabaseError> {
        let (http, root) = reach(net, api, Duration::from_secs(120))?;
        let base = format!("{root}/bigquery/v2/projects/{}", escaped(&connection.project));
        Ok(BigQuery {
            config: connection,
            net: net.clone(),
            service_account,
            gcloud,
            http,
            base,
            token: Mutex::new(None),
            own_jobs: Mutex::new(HashSet::new()),
            job_locations: Mutex::new(HashMap::new()),
        })
    }

    async fn access_token(&self) -> Result<Zeroizing<String>, DatabaseError> {
        if let Some((token, expires)) = &*self.token.lock().unwrap_or_else(PoisonError::into_inner)
            && *expires > unix_now() + 60
        {
            return Ok(token.clone());
        }
        let fresh = match self.config.big_query_auth {
            BigQueryAuth::ServiceAccount => {
                let key = self.service_account.as_deref().filter(|it| !it.is_empty()).ok_or_else(
                    || DatabaseError::failed("No service account key — Edit Connection to add it."),
                )?;
                self.trade(key).await?
            }
            BigQueryAuth::Gcloud => {
                let gcloud = self.gcloud.as_ref().ok_or_else(|| {
                    DatabaseError::failed("gcloud isn't installed — or use a service account key.")
                })?;
                (Zeroizing::new(gcloud.token().await?), unix_now() + 45 * 60)
            }
        };
        *self.token.lock().unwrap_or_else(PoisonError::into_inner) = Some(fresh.clone());
        Ok(fresh.0)
    }

    /// The key's JWT for an access token, at its `token_uri`.
    async fn trade(&self, key: &str) -> Result<(Zeroizing<String>, u64), DatabaseError> {
        let parsed: Value = serde_json::from_str(key).unwrap_or_default();
        let (Some(email), Some(pem)) = (
            parsed.get("client_email").and_then(Value::as_str),
            parsed.get("private_key").and_then(Value::as_str),
        ) else {
            return Err(DatabaseError::failed(
                "That isn't a service account key: it has no client_email or private_key.",
            ));
        };
        let audience = parsed.get("token_uri").and_then(Value::as_str).unwrap_or(TOKEN_URI);
        let assertion = jwt(email, pem, audience, unix_now(), SCOPE)?;
        let (http, path) = reach(&self.net, audience, Duration::from_secs(30))?;
        let body = format!(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={assertion}"
        );
        let request = Request::new(Method::POST, if path.is_empty() { "/".into() } else { path })
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body.into_bytes());
        let response = http.send(request).await?;
        let answer: Value = serde_json::from_slice(&response.body).unwrap_or_default();
        let Some(token) = answer.get("access_token").and_then(Value::as_str) else {
            let reason = answer.get("error_description").and_then(Value::as_str).map_or_else(
                || String::from_utf8_lossy(&response.body).into_owned(),
                str::to_owned,
            );
            return Err(DatabaseError::failed(format!(
                "Google refused the service account: {reason}"
            )));
        };
        let lasts = answer.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
        Ok((Zeroizing::new(token.to_owned()), unix_now() + lasts))
    }

    async fn send(&self, request: Request) -> Result<Map<String, Value>, DatabaseError> {
        let token = self.access_token().await?;
        let request = request.header("Authorization", format!("Bearer {}", token.as_str()));
        let response = self.http.send(request).await?;
        let json = match serde_json::from_slice::<Value>(&response.body) {
            Ok(Value::Object(object)) => object,
            _ => Map::new(),
        };
        if !(200..300).contains(&response.status) {
            let message =
                json.get("error").and_then(|it| it.get("message")).and_then(Value::as_str);
            return Err(DatabaseError::failed(message.map_or_else(
                || format!("BigQuery answered {}.", response.status),
                str::to_owned,
            )));
        }
        Ok(json)
    }

    async fn get(&self, path: &str) -> Result<Map<String, Value>, DatabaseError> {
        self.send(Request::get(format!("{}{path}", self.base))).await
    }

    /// A statement as a job, its results asked for until it is done.
    async fn query(&self, sql: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        self.query_as(sql, limit, false).await
    }

    /// The same; `own`, the Server page's read, its job remembered.
    async fn query_as(
        &self,
        sql: &str,
        limit: usize,
        own: bool,
    ) -> Result<QueryResult, DatabaseError> {
        let started = Instant::now();
        let mut body =
            json!({"query": sql, "useLegacySql": false, "maxResults": limit, "timeoutMs": 30_000});
        if !self.config.location.is_empty() {
            body["location"] = json!(self.config.location);
        }
        if !self.config.database.is_empty() {
            body["defaultDataset"] =
                json!({"projectId": self.config.project, "datasetId": self.config.database});
        }
        let request = Request::new(Method::POST, format!("{}/queries", self.base))
            .header("Content-Type", "application/json")
            .body(body.to_string().into_bytes());
        let mut answer = self.send(request).await.map_err(|error| match error {
            DatabaseError::Failed(message, _) => {
                let place = error_place::bigquery(&message, sql);
                DatabaseError::Failed(message, place)
            }
            other => other,
        })?;
        if own
            && let Some(id) =
                answer.get("jobReference").and_then(|it| it.get("jobId")).and_then(Value::as_str)
        {
            self.own_jobs.lock().unwrap_or_else(PoisonError::into_inner).insert(id.to_owned());
        }
        // Not done in time: its results, asked for until it is.
        while answer.get("jobComplete").and_then(Value::as_bool) == Some(false) {
            let job = answer.get("jobReference").cloned().unwrap_or_default();
            let Some(id) = job.get("jobId").and_then(Value::as_str) else { break };
            let mut path = format!("/queries/{}?maxResults={limit}&timeoutMs=10000", escaped(id));
            if let Some(location) = job.get("location").and_then(Value::as_str) {
                path.push_str(&format!("&location={}", escaped(location)));
            }
            answer = self.get(&path).await?;
        }
        let mut result = parse(&answer, limit);
        result.duration = started.elapsed();
        Ok(result)
    }
}

/// `schema.fields` and `rows[].f[].v`; nested and repeated fields as JSON.
pub fn parse(answer: &Map<String, Value>, limit: usize) -> QueryResult {
    let mut result = QueryResult::default();
    let fields: Vec<&Value> = answer
        .get("schema")
        .and_then(|it| it.get("fields"))
        .and_then(Value::as_array)
        .map(|it| it.iter().collect())
        .unwrap_or_default();
    let field = |item: &Value, key: &str| {
        item.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
    };
    result.columns = fields.iter().map(|it| field(it, "name")).collect();
    result.types = fields
        .iter()
        .map(|it| {
            let kind = field(it, "type");
            if field(it, "mode") == "REPEATED" { format!("ARRAY<{kind}>") } else { kind }
        })
        .collect();
    let rows: Vec<&Value> = answer
        .get("rows")
        .and_then(Value::as_array)
        .map(|it| it.iter().collect())
        .unwrap_or_default();
    result.rows = rows
        .iter()
        .take(limit)
        .map(|row| {
            let cells = row.get("f").and_then(Value::as_array).cloned().unwrap_or_default();
            cells
                .iter()
                .enumerate()
                .map(|(index, cell)| {
                    value(cell.get("v"), result.types.get(index).map_or("", String::as_str))
                })
                .collect()
        })
        .collect();
    let total = answer
        .get("totalRows")
        .and_then(Value::as_str)
        .and_then(|it| it.parse::<usize>().ok())
        .unwrap_or(rows.len());
    result.truncated = total > result.rows.len();
    result.affected =
        answer.get("numDmlAffectedRows").and_then(Value::as_str).and_then(|it| it.parse().ok());
    let mut notes = Vec::new();
    if let Some(bytes) = answer
        .get("totalBytesProcessed")
        .and_then(Value::as_str)
        .and_then(|it| it.parse::<u64>().ok())
    {
        notes.push(format!("{} processed", byte_count(bytes)));
    }
    if answer.get("cacheHit").and_then(Value::as_bool) == Some(true) {
        notes.push("from cache".to_owned());
    }
    result.message = if notes.is_empty() {
        (!result.has_rows()).then(|| "Done".to_owned())
    } else {
        Some(notes.join(" · "))
    };
    result
}

/// A cell's value as the grid shows it; a TIMESTAMP's seconds as ISO 8601.
pub fn value(v: Option<&Value>, kind: &str) -> Option<String> {
    match v? {
        Value::Null => None,
        Value::String(text) => {
            if kind == "TIMESTAMP"
                && let Ok(seconds) = text.parse::<f64>()
            {
                #[expect(clippy::cast_possible_truncation, reason = "milliseconds since 1970 fit")]
                let millis = (seconds * 1000.0).round() as i64;
                if let Ok(time) = jiff::Timestamp::from_millisecond(millis) {
                    return Some(format!("{}", time.strftime("%Y-%m-%dT%H:%M:%S%.3fZ")));
                }
            }
            Some(text.clone())
        }
        Value::Array(items) => {
            let inner: Vec<Value> =
                items.iter().map(|it| it.get("v").cloned().unwrap_or_else(|| it.clone())).collect();
            text(Some(&Value::Array(inner)))
        }
        Value::Object(object) => match object.get("f").and_then(Value::as_array) {
            Some(fields) => {
                let inner: Vec<Value> =
                    fields.iter().map(|it| it.get("v").cloned().unwrap_or(Value::Null)).collect();
                text(Some(&Value::Array(inner)))
            }
            None => text(Some(&Value::Object(object.clone()))),
        },
        other => text(Some(other)),
    }
}

/// Bytes as macOS' `ByteCountFormatter` says a file's: `1.5 MB`, `512 bytes`.
pub fn byte_count(count: u64) -> String {
    let bytes = u128::from(count);
    if bytes == 1 {
        return "1 byte".into();
    }
    if bytes < 1000 {
        return format!("{bytes} bytes");
    }
    const NAMES: [(&str, u32); 6] =
        [("KB", 0), ("MB", 1), ("GB", 2), ("TB", 2), ("PB", 2), ("EB", 2)];
    let mut unit = 1000_u128;
    for (at, (name, digits)) in NAMES.into_iter().enumerate() {
        let parts = 10_u128.pow(digits);
        // Halves go up, and what rounds to a thousand is one of the next.
        let amount = (bytes * parts * 2 + unit) / (unit * 2);
        if amount < 1_000 * parts || at == NAMES.len() - 1 {
            let (whole, rest) = (amount / parts, amount % parts);
            if rest == 0 {
                return format!("{whole} {name}");
            }
            let rest = format!("{rest:0width$}", width = digits as usize);
            return format!("{whole}.{} {name}", rest.trim_end_matches('0'));
        }
        unit *= 1000;
    }
    unreachable!("the last unit takes what is left")
}

impl Driver for BigQuery {
    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async move { self.get("/datasets?maxResults=1").await.map(|_| ()) })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            self.token.lock().unwrap_or_else(PoisonError::into_inner).take();
            self.http.close();
        })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        Box::pin(self.query(sql, limit))
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            let answer = self.get("/datasets?maxResults=1000").await?;
            let mut names: Vec<String> = answer
                .get("datasets")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|it| {
                    it.get("datasetReference")?.get("datasetId")?.as_str().map(str::to_owned)
                })
                .collect();
            let own = &self.config.database;
            names.sort_by(|a, b| ((a != own), a).cmp(&((b != own), b)));
            Ok(names)
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            let answer =
                self.get(&format!("/datasets/{}/tables?maxResults=1000", escaped(schema))).await?;
            let mut tables: Vec<CatalogTable> = answer
                .get("tables")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|table| {
                    Some(CatalogTable {
                        schema: schema.to_owned(),
                        name: table.get("tableReference")?.get("tableId")?.as_str()?.to_owned(),
                        is_view: table.get("type").and_then(Value::as_str) == Some("VIEW"),
                        detail: None,
                    })
                })
                .collect();
            tables.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(tables)
        })
    }

    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            let statement = format!(
                "SELECT table_name, column_name, data_type, is_nullable FROM `{}.{schema}`.INFORMATION_SCHEMA.COLUMNS\nORDER BY table_name, ordinal_position",
                self.config.project
            );
            let result = self.query(&statement, 1_000_000).await?;
            Ok(result
                .rows
                .iter()
                .map(|row| {
                    let at = |index: usize| row.get(index).cloned().flatten().unwrap_or_default();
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
}

impl BigQuery {
    /// Running and pending jobs — everyone's with `bigquery.jobs.listAll`,
    /// else this account's own — and whether they are everyone's.
    async fn jobs(&self) -> Result<(Vec<Session>, bool), DatabaseError> {
        let query = "/jobs?stateFilter=running&stateFilter=pending&projection=full&maxResults=200";
        let (answer, everyone) = match self.get(&format!("{query}&allUsers=true")).await {
            Ok(answer) => (answer, true),
            Err(_) => (self.get(query).await?, false),
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |it| it.as_secs_f64());
        let own = self.own_jobs.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let (jobs, locations) = page::jobs(&answer, now, &own);
        self.job_locations.lock().unwrap_or_else(PoisonError::into_inner).extend(locations);
        Ok((jobs, everyone))
    }

    fn region(&self) -> (String, bool) {
        page::region(&self.config.location)
    }
}

/// BigQuery's Server page: the project's jobs, INFORMATION_SCHEMA's costliest
/// statements and storage (Swift's `BigQueryDriver` monitoring). No Locks:
/// nothing waits on a row. A job is cancelled; no session is ended.
impl Monitoring for BigQuery {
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
            let (jobs, everyone) = self.jobs().await?;
            let datasets = self
                .get("/datasets?maxResults=1000")
                .await
                .ok()
                .and_then(|it| it.get("datasets").and_then(Value::as_array).map(Vec::len));
            Ok(page::overview(
                &self.config.project,
                &self.config.location,
                datasets,
                &jobs,
                everyone,
            ))
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async move { Ok(Monitored::Value(self.jobs().await?.0)) })
    }

    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        Box::pin(async move {
            let (region, assumed) = self.region();
            Ok(match self.query_as(&page::slow_sql(&region), 200, true).await {
                Ok(result) => Monitored::Value(page::slow_queries(&result)),
                Err(error) => {
                    Monitored::Unavailable(page::jobs_gap(&error.to_string(), &region, assumed))
                }
            })
        })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async move {
            let (region, assumed) = self.region();
            let read = async {
                let datasets = self.query_as(&page::dataset_sizes_sql(&region), 200, true).await?;
                let tables = self.query_as(&page::table_sizes_sql(&region), 50, true).await?;
                Ok::<_, DatabaseError>((datasets, tables))
            };
            Ok(match read.await {
                Ok((datasets, tables)) => Monitored::Value(Sizes {
                    databases: monitoring::sizes_of(&datasets),
                    tables: monitoring::sizes_of(&tables),
                    indexes: Vec::new(),
                    notes: vec![page::sizes_note(&region, assumed)],
                }),
                Err(error) => {
                    Monitored::Unavailable(page::sizes_gap(&error.to_string(), &region, assumed))
                }
            })
        })
    }

    /// `jobs.cancel` — a job is cancelled; there is no session to end.
    fn stop_session<'a>(&'a self, session: &'a str, terminate: bool) -> Answer<'a, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("cancelling a job".into()));
            }
            if terminate {
                return Err(DatabaseError::failed("BigQuery ends no session: a job is cancelled."));
            }
            if !page::is_job_id(session) {
                return Err(DatabaseError::failed(format!("No job {session}.")));
            }
            if self.own_jobs.lock().unwrap_or_else(PoisonError::into_inner).contains(session) {
                return Err(DatabaseError::failed("That is this page's own read."));
            }
            let mut path = format!("{}/jobs/{session}/cancel", self.base);
            let known = self
                .job_locations
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(session)
                .cloned();
            let location = known.or_else(|| {
                (!self.config.location.is_empty()).then(|| self.config.location.clone())
            });
            if let Some(location) = location {
                path.push_str(&format!("?location={}", escaped(&location)));
            }
            let request = Request::new(Method::POST, path)
                .header("Content-Type", "application/json")
                .body(b"{}".to_vec());
            self.send(request).await.map(|_| ())
        })
    }

    fn session_stops(&self, session: &Session) -> Option<Vec<SessionStop>> {
        Some(page::session_stops(session))
    }
}
