//! The database client's tools for agents, on the server the app runs for
//! them (`overterm-bridge`; Swift's `DatabaseMCP`): an agent lists the saved
//! connections, reads a schema, runs a query, reads a server's page (its
//! numbers, sessions, slow statements, locks), and browses a bucket and reads
//! a file in it. Reads only, unless
//! Settings ▸ Database lets agents write — and then each write is asked in
//! the window first; on production refused unless that is allowed too, then
//! asked with the connection's name typed. A connection's own setting closes
//! it to agents, opens it for its schema only, or asks before every read.
//! No secret is in an answer: the tools name connections, never their
//! passwords or keys, and a column named like a secret is masked.
//!
//! A call runs on a thread of its own. A connection is opened on the
//! interface's thread, as the page opens it ([`Ask`]); its driver is then
//! reached from the call's thread.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{App, Entity};
use overterm_bridge::{Answer, Call, Feature, Plan, Question, Tool, ToolError};
use overterm_database::agents::{self, Gate};
use overterm_database::byte_count;
use overterm_database::connection::{AgentAccess, Connection, Kind};
use overterm_database::console::kind;
use overterm_database::history::Recorded;
use overterm_database::monitoring::{MonitorPart, Monitored, Session};
use overterm_database::result::DatabaseError;
use overterm_database::result::QueryResult;
use overterm_database::server_text;
use overterm_database_drivers::Opened;
use overterm_database_http::storage::{self, Storage};
use serde_json::{Value, json};

use crate::hub::Databases;
use crate::session::State;

const OFF: &str = "Databases aren't available to agents — Settings ▸ Database.";
const DECLINED: &str = "The user declined to run it.";
const INSTRUCTIONS: &str = "The user's saved database connections (Overterm's Database page): db_connections lists them, db_schema reads a schema, a table's columns, db_query runs one statement and answers with its rows. Reads only unless the user allows writes in Settings ▸ Database — each write is then asked first. Passwords are never given.";
/// How long a connection is waited for to open.
const PATIENCE: Duration = Duration::from_secs(30);
/// What an answer holds at most.
const MAX_CHARS: usize = 60_000;

/// What the person set for agents and databases.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AgentWishes {
    /// `database.enabled` and `database.agentAccess`.
    pub is_on: bool,
    /// `database.agentWrites`.
    pub writes: bool,
    /// `database.agentWritesOnProduction`.
    pub writes_on_production: bool,
}

/// What a call asks of the interface's thread.
pub enum Ask {
    /// The connection opened, as the page opens it; its driver, or why not.
    Open(String, oneshot::Sender<Result<Arc<Opened>, String>>),
    /// What an agent ran or was refused, into the connection's history.
    Record {
        sql: String,
        connection: String,
        rows: Option<i64>,
        error: Option<String>,
        by: String,
        refused: bool,
    },
}

/// The app's databases as the agents' calls reach them.
#[derive(Clone)]
pub struct ForAgents {
    connections: Arc<Mutex<Vec<Connection>>>,
    asks: mpsc::UnboundedSender<Ask>,
}

impl ForAgents {
    /// Over the app's databases: their list kept for the calls, what the
    /// calls ask done on the interface's thread.
    pub fn new(hub: &Entity<Databases>, cx: &mut App) -> Self {
        let connections = Arc::new(Mutex::new(hub.read(cx).connections()));
        let kept = connections.clone();
        cx.observe(hub, move |hub, cx| {
            *kept.lock().unwrap_or_else(PoisonError::into_inner) = hub.read(cx).connections();
        })
        .detach();
        let (asks, mut asked) = mpsc::unbounded::<Ask>();
        let hub = hub.downgrade();
        cx.spawn(async move |cx| {
            while let Some(ask) = asked.next().await {
                match ask {
                    Ask::Open(id, answer) => {
                        let opening = cx.update(|cx| {
                            let hub = hub.upgrade()?;
                            let connection = hub.read(cx).connection(&id)?;
                            let session = hub.update(cx, |it, cx| it.session(&connection, cx));
                            session.update(cx, |it, cx| it.open(cx));
                            Some(session)
                        });
                        let Some(session) = opening else {
                            let _ = answer.send(Err("That connection is gone.".into()));
                            continue;
                        };
                        let started = std::time::Instant::now();
                        loop {
                            let now = cx.update(|cx| {
                                let session = session.read(cx);
                                (session.state.clone(), session.opened())
                            });
                            match now {
                                (State::Open, Some(opened)) => {
                                    let _ = answer.send(Ok(opened));
                                    break;
                                }
                                (State::Failed(why), _) => {
                                    let _ = answer.send(Err(why));
                                    break;
                                }
                                _ if started.elapsed() > PATIENCE => {
                                    let _ = answer.send(Err("The connection didn't open.".into()));
                                    break;
                                }
                                _ => {
                                    cx.background_executor().timer(Duration::from_millis(50)).await
                                }
                            }
                        }
                    }
                    Ask::Record { sql, connection, rows, error, by, refused } => {
                        let _ = cx.update(|cx| {
                            // What it made or dropped is seen without a refresh.
                            let ran = error.is_none() && !refused;
                            let session = hub
                                .upgrade()
                                .and_then(|it| it.read(cx).session_of(&connection).cloned());
                            if let Some(session) = session.filter(|_| ran) {
                                session.update(cx, |it, cx| it.ran_elsewhere(&sql, cx));
                            }
                            let recorded = Recorded {
                                sql: &sql,
                                connection: &connection,
                                rows,
                                error,
                                agent: Some(by),
                                refused,
                            };
                            hub.update(cx, |it, cx| it.record(recorded, cx))
                        });
                    }
                }
            }
        })
        .detach();
        Self { connections, asks }
    }

    /// Over a list and a channel of the tests' own.
    pub fn over(connections: Vec<Connection>, asks: mpsc::UnboundedSender<Ask>) -> Self {
        Self { connections: Arc::new(Mutex::new(connections)), asks }
    }

    fn connections(&self) -> Vec<Connection> {
        self.connections.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn open(&self, call: &Call, connection: &Connection) -> Result<Arc<Opened>, ToolError> {
        let (sent, answer) = oneshot::channel();
        let _ = self.asks.unbounded_send(Ask::Open(connection.id.clone(), sent));
        match call.wait(answer)? {
            Ok(Ok(opened)) => Ok(opened),
            Ok(Err(why)) => Err(ToolError::refused(why)),
            Err(_) => Err(ToolError::refused("The app didn't open the connection.")),
        }
    }

    fn record(&self, call: &Call, connection: &Connection, sql: &str, ran: Ran) {
        let (rows, error, refused) = match ran {
            Ran::Rows(rows) => (rows, None, false),
            Ran::Failed(why) => (None, Some(why), false),
            Ran::Refused(why) => (None, Some(why), true),
        };
        let _ = self.asks.unbounded_send(Ask::Record {
            sql: sql.to_owned(),
            connection: connection.id.clone(),
            rows,
            error,
            by: call.asker(),
            refused,
        });
    }
}

/// What a statement an agent sent came to, for the history.
enum Ran {
    Rows(Option<i64>),
    Failed(String),
    Refused(String),
}

struct Tools {
    databases: ForAgents,
    wishes: Arc<dyn Fn() -> AgentWishes + Send + Sync>,
}

/// Its tools; `wishes` are asked at every list and call.
pub fn feature(
    databases: ForAgents,
    wishes: impl Fn() -> AgentWishes + Send + Sync + 'static,
) -> Feature {
    let wishes: Arc<dyn Fn() -> AgentWishes + Send + Sync> = Arc::new(wishes);
    let on = wishes.clone();
    let tools = Arc::new(Tools { databases, wishes });
    let (listing, schema, query) = (tools.clone(), tools.clone(), tools.clone());
    let mut feature = Feature::new("Databases", move || on().is_on, OFF)
        .instructions(INSTRUCTIONS)
        .tool(Tool::reads("db_connections", CONNECTIONS, object(json!({}), &[]), move |_| {
            Ok(Answer::text(listing.list()))
        }))
        .tool(Tool::reads("db_schema", SCHEMA, schema_schema(), move |call| {
            schema.schema(call).map(Answer::text)
        }))
        .tool(Tool::destroys("db_query", QUERY, query_schema(), move |call| query.query(call)));
    for (name, description, schema) in [
        ("db_server", SERVER, server_schema()),
        ("db_activity", ACTIVITY, activity_schema()),
        ("db_slow_queries", SLOW, slow_schema()),
        ("db_locks", LOCKS, object(json!({"connection": named()}), &[])),
    ] {
        let tools = tools.clone();
        feature = feature.tool(Tool::reads(name, description, schema, move |call| {
            tools.monitor(call, name).map(Answer::text)
        }));
    }
    let (buckets, listing, reading) = (tools.clone(), tools.clone(), tools);
    feature
        .tool(Tool::reads(
            "storage_connections",
            STORAGE_CONNECTIONS,
            object(json!({}), &[]),
            move |_| Ok(Answer::text(buckets.list_storage())),
        ))
        .tool(Tool::reads("storage_list", STORAGE_LIST, storage_list_schema(), move |call| {
            listing.storage_list(call).map(Answer::text)
        }))
        .tool(Tool::reads("storage_read", STORAGE_READ, storage_read_schema(), move |call| {
            reading.storage_read(call).map(Answer::text)
        }))
}

const SERVER: &str = "A database server's headline numbers (version, uptime, connections used of max, cache hit rate, replication) and its sizes (databases, the biggest tables and indexes) — PostgreSQL, MySQL, MariaDB; a SQLite file's pages and journal; Redis's INFO; Neo4j's version, nodes and relationships, each label's and type's count; InfluxDB's version, series, memory, each database's (1.x) or bucket's (2.x) disk and retention; RabbitMQ's nodes (memory, disk, file descriptors, alarms), totals and rates, its queues by size; MongoDB's serverStatus and collections; a search cluster's health, heap and indices; DynamoDB's tables (items, size, billing, capacity, indexes, TTL, PITR); Oracle's instance (schemas as its databases, by dba_segments); ClickHouse's (parts on disk, merges, mutations); a Kafka cluster's brokers, topics, partitions under-replicated or offline, consumer groups; a DuckDB file's size, blocks, WAL and memory; BigQuery's project — its jobs and its datasets' storage.";
const ACTIVITY: &str = "What a database server is running now: each session's id, user, database, client, state, how long, and its statement (cut to a line) — Redis's clients (their last command), Neo4j's transactions, InfluxDB 1's queries, RabbitMQ's connections (their channels, consumers, unacked messages), MongoDB's operations ($currentOp), a search cluster's tasks, Oracle's v$session, ClickHouse's running queries, BigQuery's running and pending jobs. Idle sessions left out unless “idle” is true. Reads only: no tool cancels a session.";
const SLOW: &str = "A database server's own record of its statements, costliest first — PostgreSQL's pg_stat_statements, MySQL's and MariaDB's performance_schema (or MariaDB's slow log table), Redis's SLOWLOG (the same command line together), Neo4j's statements running now by how long (its record is a file on the server), MongoDB's profiler (values left out) or $queryStats, OpenSearch's Query Insights, Oracle's v$sqlstats, ClickHouse's system.query_log (the last 7 days), BigQuery's INFORMATION_SCHEMA.JOBS_BY_PROJECT (the last 7 days; a billed query, with bytes processed and slot time as “cost”): calls, total and mean time, rows. Says what to turn on when the record is off.";
const LOCKS: &str = "Who waits on whom on a database server: the waiting session, the one blocking it, the lock, how long, both statements — PostgreSQL, MySQL, MariaDB, Neo4j (its transactions' “Blocked by”), MongoDB (operations waiting for a lock), Oracle (v$session's blocking_session).";
const STORAGE_CONNECTIONS: &str = "The user's saved S3 / GCS connections: name, kind, bucket.";
const STORAGE_LIST: &str =
    "A bucket's folders and files under a prefix — or, without a bucket, the buckets.";
const STORAGE_READ: &str =
    "Read a text file from a bucket (CSV, JSON, logs…): its size and type, then its first part.";
const DECLINED_READ: &str = "The user declined.";

const CONNECTIONS: &str = "The user's saved database connections (Overterm's Database panel): name, kind, database, read-only, and what agents may do on each — schema only, or each read asked, where not plain reads.";
const SCHEMA: &str = "A database's schema: its tables with their columns — or, with “table”, one table's columns (on PostgreSQL, MySQL, MariaDB and SQLite with their keys, foreign keys, defaults and indexes). Without “schema”, the connection's default.";
const QUERY: &str = "Run one SQL statement — or, on a Redis connection, one Redis command as redis-cli takes it (`HGETALL user:1`, `SCAN 0 MATCH user:* COUNT 100`; `VIEW key` reads any key whatever its type), on MongoDB or DocumentDB one mongo shell statement (`db.orders.find({ status: \"open\" }).sort({ at: -1 })`, `db.orders.aggregate([…])`, `db.orders.countDocuments({})`, `db.getSiblingDB(\"other\").c.findOne({})`, `db.runCommand({ … })`, `show collections` — values only, no JavaScript), or on Elasticsearch / OpenSearch one request as Kibana's Dev Tools writes it (`GET /orders/_search` then its JSON body on the lines below; a search's hits come back as rows, `_cat/indices` too; `POST /_sql` and ES|QL `POST /_query` as their columns), or PromQL / LogQL / TraceQL on Prometheus, Loki, Tempo (over the window the user picked in the console, an hour unless changed; a 32-hex trace id reads that trace; `.targets` and `.alerts` on Prometheus), PartiQL on DynamoDB (`SELECT * FROM \"orders\" WHERE pk = 'a'`), InfluxQL, Flux (2.x) or SQL (3.x) on InfluxDB, Cypher on Neo4j (`MATCH (n:Person) RETURN n LIMIT 10`), on RabbitMQ `PEEK <queue> [n]` (messages read and put back — they stay, marked redelivered; asked first), `PUBLISH <exchange> <routing key> <payload>`, `PURGE <queue>`, `USE <vhost>` or any management API path (`GET /api/queues/%2F?columns=name,messages`), on Kafka `TOPICS`, `DESCRIBE <topic>`, `PEEK <topic> [n] [PARTITION p] [FROM BEGINNING | FROM <offset>]` (read as no consumer group: nobody's offset moves), `GROUPS`, `LAG <group>`, `PUBLISH <topic> [PARTITION p] [KEY k] <value>`, on Kafka Connect `CONNECTORS`, `STATUS <connector>` (its tasks and their errors' traces), `CONFIG <connector>` (secrets masked), `PLUGINS`, `INFO`, and the writes `CREATE <connector> {config}`, `UPDATE <connector> {keys}` (merged: only the keys given change, `\"key\": null` removes one), `REPLACE <connector> {config}` (the whole config), `PAUSE`, `RESUME`, `RESTART <connector> [FAILED | TASK n]`, `DELETE <connector>`, on ksqlDB its own statements (`SHOW STREAMS;`, `SHOW QUERIES;`, `DESCRIBE x;`, a pull query `SELECT * FROM t WHERE …;`, a push query `… EMIT CHANGES LIMIT n;` read for at most 30 s; `TERMINATE <query id>;`, CREATE, DROP and INSERT write) — on a saved connection and get its rows as a Markdown table. Reads only, unless the user allows agents to write in Settings — then they are asked each time. On DuckDB a statement that names a file or a URL (`FROM 'orders.csv'`, `read_parquet(…)`) is held as a write is: only the database's own tables are read freely.";

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required})
}

fn named() -> Value {
    json!({"type": "string", "description": "Its name, from db_connections (optional when there is one)."})
}

fn schema_schema() -> Value {
    object(
        json!({
            "connection": named(),
            "schema": {"type": "string", "description": "The schema (dataset in BigQuery, database in MySQL/MariaDB/ClickHouse/MongoDB, db0… in Redis — its keys, up to 1000; indices, data streams or aliases in Elasticsearch/OpenSearch, each with its mapping's fields; the region in DynamoDB — tables with their keys and indexes; a database or bucket in InfluxDB — measurements with fields and tags; a database in Neo4j — labels and [:TYPES] with their properties; a vhost in RabbitMQ — queues with their messages and consumers, exchanges, their bindings; `topics` or `groups` in Kafka — topics with their partitions' offsets, consumer groups with their lag; `connectors` or `plugins` in Kafka Connect — connectors with their state and tasks; `streams`, `tables`, `queries` or `topics` in ksqlDB — streams and tables with their columns)."},
            "table": {"type": "string", "description": "One table's columns."},
        }),
        &[],
    )
}

fn server_schema() -> Value {
    object(
        json!({
            "connection": named(),
            "limit": {"type": "integer", "description": "Tables and indexes listed (default 50, at most 200)."},
        }),
        &[],
    )
}

fn activity_schema() -> Value {
    object(
        json!({
            "connection": named(),
            "idle": {"type": "boolean", "description": "Idle sessions too."},
            "limit": {"type": "integer", "description": "Sessions listed (default 50, at most 200)."},
        }),
        &[],
    )
}

fn slow_schema() -> Value {
    object(
        json!({
            "connection": named(),
            "order": {"type": "string", "description": "“total” (default) or “mean” time."},
            "limit": {"type": "integer", "description": "Statements listed (default 50, at most 200)."},
        }),
        &[],
    )
}

fn storage_named() -> Value {
    json!({"type": "string", "description": "Its name, from storage_connections (optional when there is one)."})
}

fn storage_list_schema() -> Value {
    object(
        json!({
            "connection": storage_named(),
            "bucket": {"type": "string", "description": "The bucket."},
            "prefix": {"type": "string", "description": "A folder, like logs/2026/."},
            "after": {"type": "string", "description": "The next page, as a previous answer gave it."},
        }),
        &[],
    )
}

fn storage_read_schema() -> Value {
    object(
        json!({
            "connection": storage_named(),
            "bucket": {"type": "string", "description": "The bucket."},
            "key": {"type": "string", "description": "The file's key, from storage_list."},
            "max_bytes": {"type": "integer", "description": "How much of it (default 100000)."},
        }),
        &["key"],
    )
}

fn query_schema() -> Value {
    object(
        json!({
            "connection": named(),
            "sql": {"type": "string", "description": "One statement, one Redis command, one mongo shell statement, or one Elasticsearch/OpenSearch request."},
            "limit": {"type": "integer", "description": "Rows to return (default 100, at most 1000)."},
        }),
        &["sql"],
    )
}

impl Tools {
    /// The connections agents may name: not storage, not closed to them.
    fn open_ones(&self) -> Vec<Connection> {
        let all = self.databases.connections();
        all.into_iter()
            .filter(|it| !it.kind.is_storage() && agents::access(it) != AgentAccess::Off)
            .collect()
    }

    fn list(&self) -> String {
        let open = self.open_ones();
        agents::describe(&open.iter().collect::<Vec<_>>(), false, &BTreeSet::new())
    }

    /// The connection a call names; the only one, where it names none.
    fn connection(&self, call: &Call, tool: &str) -> Result<Connection, ToolError> {
        self.named(call, tool, false)
    }

    /// The connection a call names among databases, or among storage.
    fn named(&self, call: &Call, tool: &str, storage: bool) -> Result<Connection, ToolError> {
        let all: Vec<Connection> = self
            .databases
            .connections()
            .into_iter()
            .filter(|it| it.kind.is_storage() == storage)
            .collect();
        let (lister, noun) = if storage {
            ("storage_connections", "storage")
        } else {
            ("db_connections", "database")
        };
        let open: Vec<&Connection> =
            all.iter().filter(|it| agents::access(it) != AgentAccess::Off).collect();
        let Some(wanted) = call.text("connection").filter(|it| !it.is_empty()) else {
            return match open.as_slice() {
                [only] => Ok((*only).clone()),
                _ => Err(ToolError::arguments(format!(
                    "{tool} needs “connection” — {lister} lists them."
                ))),
            };
        };
        let named =
            |it: &&Connection| it.name.to_lowercase() == wanted.to_lowercase() || it.id == wanted;
        if let Some(closed) =
            all.iter().find(named).filter(|it| agents::access(it) == AgentAccess::Off)
        {
            return Err(ToolError::refused(agents::closed(&closed.name)));
        }
        open.into_iter().find(named).cloned().ok_or_else(|| {
            let names: Vec<&str> = self.open_ones_names(&all);
            let there = if names.is_empty() {
                "none.".to_owned()
            } else {
                format!("{}.", names.join(", "))
            };
            ToolError::refused(format!("No {noun} connection “{wanted}”. There are: {there}"))
        })
    }

    fn open_ones_names<'a>(&self, all: &'a [Connection]) -> Vec<&'a str> {
        all.iter()
            .filter(|it| agents::access(it) != AgentAccess::Off)
            .map(|it| it.name.as_str())
            .collect()
    }

    fn schema(&self, call: &Call) -> Result<String, ToolError> {
        let target = self.connection(call, "db_schema")?;
        let opened = self.databases.open(call, &target)?;
        let driver = &opened.driver;
        let failed =
            |what: &str, why: String| ToolError::refused(format!("{what} couldn't be read: {why}"));
        let schemas =
            call.wait(driver.schemas())?.map_err(|it| failed("The schemas", it.to_string()))?;
        // Without one, the connection's default: its database, `public`, or the only one.
        let default = [target.database.as_str(), "public", "main"]
            .into_iter()
            .find(|it| !it.is_empty() && schemas.iter().any(|schema| schema == it))
            .map(str::to_owned)
            .or_else(|| (schemas.len() == 1).then(|| schemas[0].clone()));
        let given = call.text("schema").filter(|it| !it.is_empty()).map(str::to_owned);
        let Some(schema) = given.or(default) else {
            return Ok(format!("Schemas: {}", schemas.join(", ")));
        };
        let tables = call
            .wait(driver.tables(&schema))?
            .map_err(|it| failed(&format!("What is in {schema}"), it.to_string()))?;
        let columns = if target.kind.is_observability() {
            Vec::new()
        } else {
            call.wait(driver.columns(&schema))?.unwrap_or_default()
        };
        let of = |table: &str| -> Vec<String> {
            columns
                .iter()
                .filter(|it| it.table == table)
                .map(|it| format!("{} {}", it.name, it.kind))
                .collect()
        };
        if let Some(table) = call.text("table").filter(|it| !it.is_empty()) {
            let found = of(table);
            if found.is_empty() {
                return Err(ToolError::refused(format!("No table “{table}” in {schema}.")));
            }
            let lines: Vec<String> = found.iter().map(|it| format!("- {it}")).collect();
            return Ok(format!("{schema}.{table}:\n{}", lines.join("\n")));
        }
        if target.kind.is_observability() {
            let what = match target.kind {
                Kind::Prometheus => "Metrics",
                Kind::Loki => "Labels",
                _ => "Tags",
            };
            if tables.is_empty() {
                return Ok(format!("No {} in the last 6 hours.", what.to_lowercase()));
            }
            let names: Vec<String> =
                tables.iter().take(2000).map(|it| format!("- {}", it.name)).collect();
            return Ok(format!("{what} ({}):\n{}", tables.len(), names.join("\n")));
        }
        if tables.is_empty() {
            return Ok(format!("{schema} has no tables. Schemas: {}", schemas.join(", ")));
        }
        let others: Vec<&str> =
            schemas.iter().filter(|it| **it != schema).map(String::as_str).collect();
        let mut out = format!("Schema {schema} (others: {})\n", others.join(", "));
        for table in tables.iter().take(300) {
            let noun = if table.is_view { "view" } else { "table" };
            out.push_str(&format!("\n{noun} {}({})", table.name, of(&table.name).join(", ")));
        }
        if tables.len() > 300 {
            out.push_str(&format!(
                "\n… {} more; db_schema with “table” for one.",
                tables.len() - 300
            ));
        }
        Ok(out)
    }

    /// A read the connection lets agents make: on, asked first, or refused.
    fn read_allowed(
        &self,
        call: &Call,
        target: &Connection,
        reading: &str,
        what: &str,
        detail: &str,
    ) -> Result<(), ToolError> {
        match agents::gate(agents::access(target), reading, &target.name) {
            Gate::Refused(words) => Err(ToolError::refused(words)),
            Gate::Allowed => Ok(()),
            Gate::Asked => {
                let mut question = Question::new(
                    format!("An agent wants to read {what} on “{}”", target.name),
                    format!("{detail}\n\nThis connection asks before every read by an agent."),
                    "Allow",
                )
                .or_says(DECLINED_READ);
                question.cancel = "Don't Allow".into();
                question.production = target.is_production;
                call.ask(question)?;
                Ok(())
            }
        }
    }

    /// The Server page's reads, as text (Swift's `DatabaseMCP.monitor`).
    fn monitor(&self, call: &Call, tool: &str) -> Result<String, ToolError> {
        let target = self.connection(call, tool)?;
        self.read_allowed(
            call,
            &target,
            "its server's sessions and statements",
            &format!("its server ({tool})"),
            "What the server is running and has run, statements cut to a line.",
        )?;
        if !server_text::has_page(target.kind) {
            return Err(ToolError::refused(server_text::no_page(target.kind, tool)));
        }
        let opened = self.databases.open(call, &target)?;
        let Some(driver) = opened.driver.monitoring() else {
            return Err(ToolError::refused("Not connected."));
        };
        let parts = driver.parts();
        let limit = call.whole("limit").unwrap_or(50).clamp(1, 200);
        let limit = usize::try_from(limit).unwrap_or(50);
        let title = target.kind.title();
        let failed = |error: DatabaseError| ToolError::refused(error.to_string());
        match tool {
            "db_server" => {
                let overview = call.wait(driver.overview())?.map_err(failed)?;
                let mut out =
                    format!("{} ({title})\n{}", target.name, server_text::overview(&overview));
                if parts.contains(&MonitorPart::Sizes)
                    && let Monitored::Value(sizes) = call.wait(driver.sizes())?.map_err(failed)?
                {
                    out.push_str(&format!("\n\n{}", server_text::sizes(&sizes, limit)));
                }
                Ok(out)
            }
            "db_activity" => {
                if !parts.contains(&MonitorPart::Activity) {
                    return Ok(format!("{title} has no sessions to list."));
                }
                Ok(match call.wait(driver.activity())?.map_err(failed)? {
                    Monitored::Value(sessions) => {
                        let total = sessions.len();
                        let shown: Vec<Session> = if call.flag("idle") {
                            sessions
                        } else {
                            sessions.into_iter().filter(|it| it.is_active() || it.is_own).collect()
                        };
                        server_text::activity(&shown, total, limit)
                    }
                    Monitored::Unavailable(gap) => server_text::gap(&gap),
                })
            }
            "db_slow_queries" => {
                if !parts.contains(&MonitorPart::SlowQueries) {
                    return Ok(format!("{title} keeps no record of slow queries."));
                }
                Ok(match call.wait(driver.slow_queries())?.map_err(failed)? {
                    Monitored::Value(queries) => {
                        let by_mean =
                            call.text("order").is_some_and(|it| it.eq_ignore_ascii_case("mean"));
                        server_text::slow_queries(&queries, by_mean, limit)
                    }
                    Monitored::Unavailable(gap) => server_text::gap(&gap),
                })
            }
            _ => {
                if !parts.contains(&MonitorPart::Locks) {
                    return Ok(format!("{title} doesn't say who waits on whom."));
                }
                Ok(match call.wait(driver.locks())?.map_err(failed)? {
                    Monitored::Value(waits) => server_text::locks(&waits),
                    Monitored::Unavailable(gap) => server_text::gap(&gap),
                })
            }
        }
    }

    fn list_storage(&self) -> String {
        let open: Vec<Connection> = self
            .databases
            .connections()
            .into_iter()
            .filter(|it| it.kind.is_storage() && agents::access(it) != AgentAccess::Off)
            .collect();
        agents::describe(&open.iter().collect::<Vec<_>>(), true, &BTreeSet::new())
    }

    /// A storage connection opened, and its client.
    fn storage(&self, call: &Call, target: &Connection) -> Result<Arc<Opened>, ToolError> {
        let opened = self.databases.open(call, target)?;
        if opened.driver.as_any().and_then(|it| it.downcast_ref::<Storage>()).is_none() {
            return Err(ToolError::refused("This connection isn't storage."));
        }
        Ok(opened)
    }

    fn storage_list(&self, call: &Call) -> Result<String, ToolError> {
        let target = self.named(call, "storage_list", true)?;
        let opened = self.storage(call, &target)?;
        let client = client(&opened);
        let failed = |error: DatabaseError| ToolError::refused(error.to_string());
        let bucket = call
            .text("bucket")
            .filter(|it| !it.is_empty())
            .map(str::to_owned)
            .or_else(|| (!target.database.is_empty()).then(|| target.database.clone()));
        let Some(bucket) = bucket else {
            let buckets = call.wait(client.buckets())?.map_err(failed)?;
            let lines: Vec<String> = buckets.iter().map(|it| format!("- {}", it.name)).collect();
            return Ok(format!("Buckets:\n{}", lines.join("\n")));
        };
        let mut prefix = call.text("prefix").unwrap_or_default().to_owned();
        if !prefix.is_empty() && !prefix.ends_with('/') {
            prefix.push('/');
        }
        let after = call.text("after").filter(|it| !it.is_empty());
        let page = call.wait(client.list(&bucket, &prefix, after))?.map_err(failed)?;
        Ok(storage::describe(&page, &bucket, &prefix))
    }

    fn storage_read(&self, call: &Call) -> Result<String, ToolError> {
        let target = self.named(call, "storage_read", true)?;
        let bucket = call
            .text("bucket")
            .filter(|it| !it.is_empty())
            .map(str::to_owned)
            .or_else(|| (!target.database.is_empty()).then(|| target.database.clone()));
        let (Some(bucket), Some(key)) = (bucket, call.text("key").filter(|it| !it.is_empty()))
        else {
            return Err(ToolError::arguments(
                "storage_read needs “bucket” and “key” — storage_list finds them.",
            ));
        };
        let scheme = if target.kind == Kind::Gcs { "gs" } else { "s3" };
        let path = format!("{scheme}://{bucket}/{key}");
        self.read_allowed(call, &target, "a file", "a file", &path)?;
        let opened = self.storage(call, &target)?;
        let client = client(&opened);
        let failed = |error: DatabaseError| ToolError::refused(error.to_string());
        let metadata = call.wait(client.head(&bucket, key))?.map_err(failed)?;
        let limit = call.whole("max_bytes").unwrap_or(100_000).clamp(100, 2_000_000);
        let mut out = format!("{path} — {}", byte_count::file(metadata.size));
        if let Some(kind) = &metadata.content_type {
            out.push_str(&format!(", {kind}"));
        }
        if metadata.size <= 0 {
            return Ok(format!("{out}\n(empty)"));
        }
        let cut = metadata.size > limit;
        let range = cut.then(|| (0, u64::try_from(limit - 1).unwrap_or(0)));
        let data = call.wait(client.read(&bucket, key, range))?.map_err(failed)?;
        Ok(file_text(out, &data, cut, limit))
    }

    fn query(self: &Arc<Self>, call: &Call) -> Result<Plan, ToolError> {
        let target = self.connection(call, "db_query")?;
        let sql = call
            .text("sql")
            .or_else(|| call.text("statement"))
            .filter(|it| !it.trim().is_empty())
            .ok_or_else(|| ToolError::arguments("db_query needs “sql”."))?
            .to_owned();
        let refuse = |why: String| {
            self.databases.record(call, &target, &sql, Ran::Refused(why.clone()));
            ToolError::refused(why)
        };
        let gate = agents::gate(agents::access(&target), "a query", &target.name);
        if let Gate::Refused(words) = gate {
            return Err(refuse(words));
        }
        let statements: Vec<String> = kind::statements(target.kind, &sql)
            .into_iter()
            .map(|range| sql[range].trim().to_owned())
            .filter(|it| !it.is_empty())
            .collect();
        let [statement] = statements.as_slice() else {
            return Err(ToolError::arguments(format!(
                "One statement at a time — this has {}.",
                statements.len()
            )));
        };
        let statement = statement.clone();
        let limit = call.whole("limit").unwrap_or(100).clamp(1, 1000);
        let limit = usize::try_from(limit).unwrap_or(100);
        let wishes = (self.wishes)();
        if !kind::agent_reads(target.kind, &statement) {
            if !wishes.writes {
                let verb = kind::verb(target.kind, &statement);
                let why = if kind::only_reads(target.kind, &statement) {
                    format!("this {verb} may write, or can't be told from one that does")
                } else {
                    format!("{verb} writes")
                };
                return Err(refuse(format!(
                    "Agents only read here: {why}. The user can allow writes in Settings ▸ Database."
                )));
            }
            if target.read_only {
                return Err(refuse(format!("“{}” is read-only.", target.name)));
            }
            if let Some(why) = agents::production_refusal(&target, wishes.writes_on_production) {
                return Err(refuse(why));
            }
            let question = question(&statement, &target);
            let (tools, declined) = (self.clone(), self.clone());
            let (refused, said) = (target.clone(), statement.clone());
            return Ok(Plan::ask(question, move |call, _| {
                tools.run(call, &target, &statement, limit)
            })
            .otherwise(move |_| declined.databases.record_refused(&refused, &said)));
        }
        if gate == Gate::Asked {
            let mut question = Question::new(
                format!("An agent wants to read this statement on “{}”", target.name),
                format!(
                    "{}\n\nThis connection asks before every read by an agent.",
                    overterm_settings::visible::displayed(&statement)
                ),
                "Allow",
            )
            .or_says(DECLINED);
            question.cancel = "Don't Allow".into();
            question.production = target.is_production;
            let tools = self.clone();
            return Ok(Plan::ask(question, move |call, _| {
                tools.run(call, &target, &statement, limit)
            }));
        }
        let tools = self.clone();
        Ok(Plan::only_reads(move |call| tools.run(call, &target, &statement, limit)))
    }

    fn run(
        &self,
        call: &Call,
        target: &Connection,
        statement: &str,
        limit: usize,
    ) -> Result<Answer, ToolError> {
        let opened = self.databases.open(call, target)?;
        match call.wait(opened.driver.execute(statement, limit))? {
            Ok(result) => {
                self.databases.record(call, target, statement, Ran::Rows(rows(&result)));
                Ok(Answer::text(agents::report(&result, MAX_CHARS, target.agent_sees_secrets)))
            }
            Err(error) => {
                let why = error.to_string();
                self.databases.record(call, target, statement, Ran::Failed(why.clone()));
                Ok(Answer::error(why))
            }
        }
    }
}

impl ForAgents {
    /// A write the person said no to, kept beside what agents ran.
    fn record_refused(&self, connection: &Connection, sql: &str) {
        let _ = self.asks.unbounded_send(Ask::Record {
            sql: sql.to_owned(),
            connection: connection.id.clone(),
            rows: None,
            error: Some(DECLINED.into()),
            by: "An agent".into(),
            refused: true,
        });
    }
}

fn client(opened: &Opened) -> &Storage {
    opened
        .driver
        .as_any()
        .and_then(|it| it.downcast_ref::<Storage>())
        .expect("checked to be storage when it was opened")
}

/// A file's first part as an agent reads it (Swift's `storage_read`): text
/// only — a cut one whose last character was split read without its last
/// bytes —, never one that holds a NUL.
pub fn file_text(head: String, data: &[u8], cut: bool, limit: i64) -> String {
    let text = match std::str::from_utf8(data) {
        Ok(text) => Some(text.to_owned()),
        Err(_) if cut => {
            let end = data.len().saturating_sub(4);
            Some(String::from_utf8_lossy(&data[..end]).into_owned())
        }
        Err(_) => None,
    };
    match text {
        Some(text) if !text.contains('\0') => {
            let more = if cut {
                format!("\n… (the first {}; max_bytes for more)", byte_count::file(limit))
            } else {
                String::new()
            };
            format!("{head}\n\n{text}{more}")
        }
        _ => format!("{head}\nNot text — nothing to show."),
    }
}

fn rows(result: &QueryResult) -> Option<i64> {
    if result.has_rows() {
        i64::try_from(result.rows.len()).ok()
    } else {
        result.affected.and_then(|it| i64::try_from(it).ok())
    }
}

/// The one question every write an agent wants is asked with (Swift's
/// `DatabaseMCP.question`): the connection by name and where it is, all of
/// the statement with every character visible; a DROP or a TRUNCATE leaves
/// Return on Don't Run; on production the scope is red and the
/// connection's name typed.
pub fn question(statement: &str, connection: &Connection) -> Question {
    let danger = kind::danger(connection.kind, statement);
    let typed = kind::typed_name(connection.kind, statement);
    let mut detail = overterm_settings::visible::displayed(statement);
    if let Some(danger) = &danger {
        detail.push_str(&format!("\n\n{danger}"));
    }
    if let Some(name) = &typed {
        detail.push_str(&format!("\n\nType “{name}” to run it."));
    }
    let title = format!("An agent wants to run this on “{}”", connection.name);
    let mut question = Question::new(title, detail, "Run It").or_says(DECLINED);
    question.cancel = "Don't Run".into();
    question.scope =
        Some(format!("{} · {}", connection.kind.title(), crate::statements::summary(connection)));
    question.destroys = danger.is_some();
    if let Some(name) = typed {
        question = question.typed(name);
    }
    if connection.is_production {
        (question.production, question.critical) = (true, true);
        question = question.typed(connection.name.clone());
    }
    question
}
