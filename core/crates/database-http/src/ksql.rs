//! ksqlDB over its REST API (8088), Swift's `KsqlDBDriver`: statements to
//! `/ksql`, queries to `/query` read a line at a time — a pull query to its
//! end, a push query (`EMIT CHANGES`, `PRINT`) for [`ksql::PUSH_SECONDS`] or
//! the row limit, then closed, which ends it on the server. A read-only
//! connection refuses anything but SHOW, LIST, DESCRIBE, EXPLAIN, SELECT and
//! PRINT before it is sent. The tree is `streams`, `tables` (their columns
//! below them), `queries` and `topics`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::{Connection, Kind};
use overterm_database::console::ksql::{self, Problem, QueryLine};
use overterm_database::driver::{Answer, Driver};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_net::{Cancel, Method, Net};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::said;
use crate::rest::KafkaRest;

const ACCEPT: &str = "application/vnd.ksql.v1+json";

pub struct KsqlDb {
    rest: KafkaRest,
    /// How long a push query is read; tests shorten it.
    push_window: Mutex<Duration>,
    /// The query being read, stopped by Stop or a close.
    running: Mutex<Option<Cancel>>,
}

fn problem(problem: Problem) -> DatabaseError {
    DatabaseError::failed(problem.0)
}

/// Cancels `cancel` after `window`, unless dropped first.
struct Clock {
    stop: Option<mpsc::Sender<()>>,
    rang: Arc<AtomicBool>,
}

impl Clock {
    fn start(window: Duration, cancel: Cancel) -> Clock {
        let (stop, stopped) = mpsc::channel::<()>();
        let rang = Arc::new(AtomicBool::new(false));
        let flag = rang.clone();
        std::thread::spawn(move || {
            if let Err(mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(window) {
                flag.store(true, Ordering::SeqCst);
                cancel.cancel();
            }
        });
        Clock { stop: Some(stop), rang }
    }

    fn rang(&self) -> bool {
        self.rang.load(Ordering::SeqCst)
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        // The thread sees the sender gone, and ends.
        self.stop.take();
    }
}

#[derive(Default)]
struct Gathered {
    columns: Vec<String>,
    types: Vec<String>,
    rows: Vec<Vec<Option<String>>>,
    end: Option<String>,
    error: Option<String>,
}

impl Gathered {
    /// Takes a line; true when no more are wanted.
    fn take(&mut self, line: QueryLine, limit: usize) -> bool {
        match line {
            QueryLine::Header { columns, types, .. } => {
                self.columns = columns;
                self.types = types;
            }
            QueryLine::Row(values) => self.rows.push(values),
            QueryLine::Text(text) => {
                if self.columns.is_empty() {
                    self.columns = vec!["record".into()];
                    self.types = vec!["string".into()];
                }
                self.rows.push(vec![Some(text)]);
            }
            QueryLine::End(message) => {
                self.end = Some(message);
                return true;
            }
            QueryLine::Error(message) => {
                self.error = Some(message);
                return true;
            }
        }
        self.rows.len() >= limit
    }
}

impl KsqlDb {
    pub fn new(
        net: &Net,
        connection: Connection,
        password: Option<Zeroizing<String>>,
        server_name: Option<&str>,
    ) -> Result<KsqlDb, DatabaseError> {
        // A pull query over a big table may take a while; a push query's own
        // clock is the push window.
        let rest =
            KafkaRest::new(net, connection, password, server_name, Duration::from_secs(120))?;
        Ok(KsqlDb {
            rest,
            push_window: Mutex::new(Duration::from_secs(ksql::PUSH_SECONDS)),
            running: Mutex::new(None),
        })
    }

    pub fn set_push_window(&self, window: Duration) {
        *self.push_window.lock().unwrap_or_else(PoisonError::into_inner) = window;
    }

    fn config(&self) -> &Connection {
        self.rest.config()
    }

    fn place(&self) -> String {
        format!("{}:{}", self.config().host, self.config().port.unwrap_or(8088))
    }

    /// One statement to `/ksql`, its answer read.
    async fn ksql(&self, statement: &str) -> Result<Vec<u8>, DatabaseError> {
        let body = json!({"ksql": format!("{};", ksql::body(statement)), "streamsProperties": {}});
        let request = self.rest.request(Method::POST, "/ksql", &[], Some(&body), ACCEPT);
        let (data, status) = self.rest.send(request).await?;
        if !(200..300).contains(&status) {
            if status == 404 {
                return Err(DatabaseError::failed(format!(
                    "No ksqlDB at {} — its REST API answers POST /ksql.",
                    self.place()
                )));
            }
            return Err(DatabaseError::failed(said(&data, status, Kind::Ksqldb)));
        }
        Ok(data)
    }

    async fn query(&self, statement: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        let body = json!({"ksql": format!("{statement};"), "streamsProperties": {}});
        let request = self.rest.request(Method::POST, "/query", &[], Some(&body), ACCEPT);
        let cancel = Cancel::new();
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = Some(cancel.clone());
        let push = ksql::is_push(statement);
        let window = *self.push_window.lock().unwrap_or_else(PoisonError::into_inner);
        let clock = push.then(|| Clock::start(window, cancel.clone()));
        let mut gathered = Gathered::default();
        let mut stream = match self.rest.stream(request, &cancel).await {
            Ok(stream) => stream,
            Err(_) if cancel.is_cancelled() => {
                return Ok(self.stopped(gathered, limit, push, window, clock.as_ref()));
            }
            Err(error) => return Err(error),
        };
        if stream.status != 200 {
            let mut data = Vec::new();
            while let Some(Ok(chunk)) = stream.next().await {
                data.extend_from_slice(&chunk);
                if data.len() > 100_000 {
                    break;
                }
            }
            if stream.status == 401 {
                let user = &self.config().user;
                return Err(DatabaseError::failed(format!(
                    "ksqlDB refused {} (401).",
                    if user.is_empty() { "the request" } else { user }
                )));
            }
            return Err(DatabaseError::failed(said(&data, stream.status, Kind::Ksqldb)));
        }
        while let Some(line) = stream.next_line().await {
            let Ok(line) = line else { break };
            if let Some(parsed) = ksql::query_line(&line.text)
                && gathered.take(parsed, limit)
            {
                break;
            }
        }
        // Dropped, the stream closes: ksqlDB ends a query whose connection closes.
        drop(stream);
        if let (Some(error), true) = (&gathered.error, gathered.rows.is_empty()) {
            self.running.lock().unwrap_or_else(PoisonError::into_inner).take();
            return Err(DatabaseError::failed(error.clone()));
        }
        Ok(self.stopped(gathered, limit, push, window, clock.as_ref()))
    }

    /// What came, said as Swift says it.
    fn stopped(
        &self,
        got: Gathered,
        limit: usize,
        push: bool,
        window: Duration,
        clock: Option<&Clock>,
    ) -> QueryResult {
        let timed_out = clock.is_some_and(Clock::rang);
        let stopped = self
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .is_some_and(|cancel| cancel.is_cancelled())
            && !timed_out;
        let n = got.rows.len();
        let rows = format!("{n} row{}", if n == 1 { "" } else { "s" });
        let mut result = QueryResult {
            columns: if got.columns.is_empty() { vec!["row".into()] } else { got.columns },
            types: got.types,
            rows: got.rows,
            ..QueryResult::default()
        };
        if let Some(error) = got.error {
            result.message = Some(format!("{rows}, then: {error}"));
        } else if n >= limit && got.end.is_none() {
            result.truncated = true;
            result.message =
                push.then(|| format!("{rows} — the row limit; the push query is closed."));
        } else if timed_out {
            result.message = Some(format!(
                "{rows} in {} s — a push query runs until stopped; it is closed now (LIMIT n ends it sooner).",
                window.as_secs()
            ));
        } else if stopped {
            result.message = Some(format!("Stopped after {rows}."));
        } else if let (Some(end), true) = (got.end, push) {
            result.message = Some(format!("{rows} — {end}."));
        }
        result
    }

    async fn execute_text(&self, text: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        let statement = ksql::body(text);
        if statement.is_empty() {
            return Err(DatabaseError::failed("No statement."));
        }
        if self.config().read_only && !ksql::only_reads(&statement) {
            return Err(DatabaseError::ReadOnly(ksql::verb(&statement)));
        }
        let started = Instant::now();
        let mut result = if ksql::is_query(&statement) {
            self.query(&statement, limit.max(1)).await?
        } else {
            let mut result = ksql::result(&self.ksql(&statement).await?).map_err(problem)?;
            if result.rows.len() > limit {
                result.rows.truncate(limit);
                result.truncated = true;
            }
            result
        };
        result.duration = started.elapsed();
        Ok(result)
    }
}

impl Driver for KsqlDb {
    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async move {
            let request = self.rest.request(Method::GET, "/info", &[], None, ACCEPT);
            let (data, status) = self.rest.send(request).await?;
            let info = serde_json::from_slice::<Value>(&data)
                .ok()
                .and_then(|it| it.get("KsqlServerInfo").cloned())
                .filter(|it| it.is_object() && status == 200);
            let Some(info) = info else {
                return Err(DatabaseError::failed(format!(
                    "No ksqlDB at {} — its REST API answers GET /info with KsqlServerInfo.",
                    self.place()
                )));
            };
            if let Some(state) = info.get("serverStatus").and_then(Value::as_str)
                && state != "RUNNING"
            {
                return Err(DatabaseError::failed(format!(
                    "ksqlDB at {} is {}, not running yet.",
                    self.config().host,
                    state.to_lowercase()
                )));
            }
            Ok(())
        })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            if let Some(cancel) =
                self.running.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
            {
                cancel.cancel();
            }
            self.rest.close();
        })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        Box::pin(self.execute_text(sql, limit))
    }

    /// Stop (DB-U3): the `/query` stream closes, and ksqlDB ends the query
    /// with its connection — nothing more is sent.
    fn cancel_running(&self) -> Option<Answer<'_, ()>> {
        Some(Box::pin(async move {
            if let Some(cancel) =
                self.running.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
            {
                cancel.cancel();
            }
            Ok(())
        }))
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            Ok([
                ksql::STREAMS_SCHEMA,
                ksql::TABLES_SCHEMA,
                ksql::QUERIES_SCHEMA,
                ksql::TOPICS_SCHEMA,
            ]
            .map(str::to_owned)
            .into())
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            match schema {
                ksql::STREAMS_SCHEMA => {
                    ksql::source_tables(&self.ksql("SHOW STREAMS").await?, schema).map_err(problem)
                }
                ksql::TABLES_SCHEMA => {
                    ksql::source_tables(&self.ksql("SHOW TABLES").await?, schema).map_err(problem)
                }
                ksql::QUERIES_SCHEMA => {
                    ksql::query_tables(&self.ksql("SHOW QUERIES").await?).map_err(problem)
                }
                ksql::TOPICS_SCHEMA => {
                    ksql::topic_tables(&self.ksql("SHOW TOPICS").await?).map_err(problem)
                }
                _ => Ok(Vec::new()),
            }
        })
    }

    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            match schema {
                ksql::STREAMS_SCHEMA => {
                    ksql::source_columns(&self.ksql("SHOW STREAMS EXTENDED").await?)
                        .map_err(problem)
                }
                ksql::TABLES_SCHEMA => {
                    ksql::source_columns(&self.ksql("SHOW TABLES EXTENDED").await?).map_err(problem)
                }
                _ => Ok(Vec::new()),
            }
        })
    }
}
