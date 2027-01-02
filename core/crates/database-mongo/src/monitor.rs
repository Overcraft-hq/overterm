//! MongoDB's and DocumentDB's Server page (Swift's `MongoOps`): serverStatus
//! and hello as the overview, `$currentOp`'s operations as sessions and as
//! lock waits, the profiler's entries and `$queryStats`' shapes as slow
//! statements, listDatabases and each collection's storage as sizes. Pure:
//! the driver asks, these read.

use std::collections::HashMap;

use overterm_database::bson::{self, Document, Value};
use overterm_database::byte_count;
use overterm_database::monitoring::{
    LockWait, ServerFact, ServerOverview, Session, SessionStop, SizeEntry, SlowQuery, duration,
    percent,
};

fn string(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::String(text)) => Some(text),
        _ => None,
    }
}

fn document(value: Option<&Value>) -> Option<&Document> {
    match value {
        Some(Value::Document(document)) => Some(document),
        _ => None,
    }
}

fn array(value: Option<&Value>) -> Option<&[Value]> {
    match value {
        Some(Value::Array(items)) => Some(items),
        _ => None,
    }
}

fn int(value: Option<&Value>) -> Option<i64> {
    value.and_then(Value::int)
}

/// A double, an int or a long; nothing else is a number here.
fn number(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Double(d)) => Some(*d),
        Some(Value::Int32(n)) => Some(f64::from(*n)),
        Some(Value::Int64(n)) => Some(*n as f64),
        _ => None,
    }
}

/// A namespace's database, as Swift's `split(separator: ".", maxSplits: 1).first`
/// reads it: an empty part left out.
fn database_of(namespace: &str) -> Option<&str> {
    namespace.splitn(2, '.').find(|it| !it.is_empty())
}

/// An operation's id as killOp takes it: a number, or a mongos' `shard:123`.
pub fn operation_id(text: &str) -> Value {
    match text.parse::<i64>() {
        Ok(n) => i32::try_from(n).map_or(Value::Int64(n), Value::Int32),
        Err(_) => Value::String(text.to_string()),
    }
}

pub fn overview(status: &Document, hello: &Document, documentdb: bool) -> ServerOverview {
    let mut facts = Vec::new();
    let version = string(status.get("version")).unwrap_or_default();
    facts.push(ServerFact::new(
        "Version",
        if version.is_empty() { "—" } else { version },
        if documentdb {
            Some("Amazon DocumentDB".into())
        } else {
            string(status.get("process")).map(str::to_string)
        },
    ));
    if let Some(uptime) = number(status.get("uptime")) {
        facts.push(ServerFact::new(
            "Uptime",
            duration(uptime),
            string(status.get("host")).map(str::to_string),
        ));
    }
    if let Some(connections) = document(status.get("connections"))
        && let Some(current) = number(connections.get("current"))
    {
        let available = number(connections.get("available")).unwrap_or(0.0);
        facts.push(ServerFact::new(
            "Connections",
            format!("{} of {}", current as i64, (current + available) as i64),
            number(connections.get("totalCreated"))
                .map(|it| format!("{} opened since start", it as i64)),
        ));
    }
    if let Some(ops) = document(status.get("opcounters")) {
        let names = ["query", "insert", "update", "delete", "getmore", "command"];
        let parts: Vec<String> = names
            .iter()
            .filter_map(|name| number(ops.get(name)).map(|it| format!("{name} {}", it as i64)))
            .collect();
        let total: f64 = names.iter().filter_map(|name| number(ops.get(name))).sum();
        facts.push(ServerFact::new(
            "Operations",
            (total as i64).to_string(),
            Some(parts.join(" · ")),
        ));
    }
    if let Some(cache) = document(status.get("wiredTiger")).and_then(|it| document(it.get("cache")))
        && let (Some(used), Some(max)) = (
            number(cache.get("bytes currently in the cache")),
            number(cache.get("maximum bytes configured")),
        )
        && max > 0.0
    {
        facts.push(ServerFact::new(
            "Cache used",
            percent(used / max),
            Some(format!(
                "{} of {}",
                byte_count::binary(used as i64),
                byte_count::binary(max as i64)
            )),
        ));
    }
    if let Some(resident) = number(document(status.get("mem")).and_then(|it| it.get("resident"))) {
        facts.push(ServerFact::new(
            "Memory",
            byte_count::binary((resident as i64).saturating_mul(1024 * 1024)),
            Some("resident".into()),
        ));
    }
    if let Some(network) = document(status.get("network"))
        && let (Some(bytes_in), Some(bytes_out)) =
            (number(network.get("bytesIn")), number(network.get("bytesOut")))
    {
        facts.push(ServerFact::new(
            "Network",
            byte_count::binary((bytes_in + bytes_out) as i64),
            Some(format!(
                "in {} · out {}",
                byte_count::binary(bytes_in as i64),
                byte_count::binary(bytes_out as i64)
            )),
        ));
    }
    let role = if string(hello.get("msg")) == Some("isdbgrid") {
        "mongos".to_string()
    } else if let Some(set) = string(hello.get("setName")) {
        let primary = hello.get("isWritablePrimary").and_then(Value::bool) == Some(true)
            || hello.get("ismaster").and_then(Value::bool) == Some(true);
        format!("{} of {set}", if primary { "primary" } else { "secondary" })
    } else {
        "standalone".to_string()
    };
    facts.push(ServerFact::new(
        "Topology",
        role,
        array(hello.get("hosts")).map(|it| format!("{} members", it.len())),
    ));
    ServerOverview { facts, notes: Vec::new(), measures: Vec::new() }
}

/// `$currentOp`'s (or DocumentDB's currentOp's) operations as sessions. An
/// operation without a client is the server's own work (a TTL monitor, a
/// checkpoint): listed as a daemon, out of the busy list.
pub fn activity(operations: &[Document], own: Option<i64>) -> Vec<Session> {
    operations.iter().filter_map(|op| session(op, own)).collect()
}

fn session(op: &Document, own: Option<i64>) -> Option<Session> {
    let id = op.get("opid")?;
    let active = op.get("active").and_then(Value::bool).unwrap_or(false);
    let client = string(op.get("client")).or_else(|| string(op.get("client_s")));
    let users: Vec<&Document> = array(op.get("effectiveUsers"))
        .unwrap_or_default()
        .iter()
        .filter_map(|it| document(Some(it)))
        .collect();
    let user = users
        .first()
        .map(|it| {
            format!(
                "{}@{}",
                string(it.get("user")).unwrap_or_default(),
                string(it.get("db")).unwrap_or_default()
            )
        })
        .or_else(|| string(op.get("user")).map(str::to_string));
    let namespace = string(op.get("ns")).unwrap_or_default();
    let seconds = if let Some(micros) = int(op.get("microsecs_running")) {
        Some(micros as f64 / 1_000_000.0)
    } else {
        int(op.get("secs_running")).map(|it| it as f64)
    };
    let state = if client.is_none() && op.get("connectionId").is_none() {
        "daemon".to_string()
    } else if string(op.get("type")) == Some("idleSession") || !active {
        "idle".to_string()
    } else {
        string(op.get("op")).unwrap_or("active").to_string()
    };
    let waiting = if op.get("waitingForLock").and_then(Value::bool) == Some(true) {
        Some("a lock".to_string())
    } else if op.get("waitingForFlowControl").and_then(Value::bool) == Some(true) {
        Some("flow control".to_string())
    } else {
        None
    };
    let id = match id {
        Value::String(text) => text.clone(),
        other => other.int().map_or_else(|| other.shell(), |it| it.to_string()),
    };
    Some(Session {
        id,
        user,
        database: database_of(namespace).map(str::to_string),
        client: client.map(str::to_string),
        application: string(op.get("appName"))
            .or_else(|| string(op.get("desc")))
            .map(str::to_string),
        state: Some(state),
        statement: statement(op),
        seconds,
        waiting,
        is_own: own.is_some() && int(op.get("connectionId")) == own,
    })
}

/// What an operation runs, as the shell writes it — its session's and the
/// cluster's fields left out, a password never.
pub fn statement(op: &Document) -> Option<String> {
    let mut command = document(op.get("command")).or_else(|| document(op.get("query"))).cloned()?;
    for noise in [
        "lsid",
        "$clusterTime",
        "$db",
        "$readPreference",
        "txnNumber",
        "autocommit",
        "$audit",
        "$client",
    ] {
        command.set(noise, None);
    }
    if command.is_empty() {
        return None;
    }
    Some(bson::shell(&Value::Document(masked(&command))))
}

/// pwd, password, and anything named like a secret, said as ••••.
pub fn masked(document: &Document) -> Document {
    let fields = document
        .fields
        .iter()
        .map(|(key, value)| {
            let lower = key.to_lowercase();
            let secret = ["pwd", "password", "newpassword", "secret", "key"]
                .contains(&lower.as_str())
                || lower.ends_with("password");
            let value = match value {
                _ if secret => Value::String("••••".into()),
                Value::Document(inner) => Value::Document(masked(inner)),
                Value::Array(items) => Value::Array(
                    items
                        .iter()
                        .map(|item| match item {
                            Value::Document(inner) => Value::Document(masked(inner)),
                            other => other.clone(),
                        })
                        .collect(),
                ),
                other => other.clone(),
            };
            (key.clone(), value)
        })
        .collect();
    Document::new(fields)
}

/// A command's shape: every value a `?`, so one statement is one row
/// whatever its values (and no value is shown).
pub fn shape(value: &Value) -> Value {
    match value {
        Value::Document(document) => Value::Document(Document::new(
            document.fields.iter().map(|(key, value)| (key.clone(), shape(value))).collect(),
        )),
        Value::Array(items) => Value::Array(items.first().map(shape).into_iter().collect()),
        _ => Value::String("?".into()),
    }
}

struct Sum {
    statement: String,
    database: Option<String>,
    user: Option<String>,
    calls: i64,
    millis: f64,
    rows: i64,
}

/// The profiler's entries summed by statement: its namespace, its kind, its
/// query hash or its shape — in the order each first came.
pub fn profiled(entries: &[Document]) -> Vec<SlowQuery> {
    let mut sums: HashMap<String, Sum> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for entry in entries {
        let mut command = document(entry.get("command")).cloned().unwrap_or_default();
        for noise in [
            "lsid",
            "$clusterTime",
            "$db",
            "$readPreference",
            "txnNumber",
            "autocommit",
            "comment",
            "batchSize",
            "cursor",
        ] {
            command.set(noise, None);
        }
        let shaped = bson::shell(&shape(&Value::Document(command)));
        let namespace = string(entry.get("ns")).unwrap_or_default();
        let key = format!(
            "{namespace}|{}|{}",
            string(entry.get("op")).unwrap_or_default(),
            string(entry.get("queryHash")).unwrap_or(&shaped)
        );
        let sum = sums.entry(key.clone()).or_insert_with(|| {
            order.push(key.clone());
            Sum {
                statement: format!("{namespace} {shaped}"),
                database: database_of(namespace).map(str::to_string),
                user: string(entry.get("user")).map(str::to_string),
                calls: 0,
                millis: 0.0,
                rows: 0,
            }
        });
        sum.calls += 1;
        sum.millis += int(entry.get("millis")).unwrap_or(0) as f64;
        sum.rows += int(entry.get("nreturned")).unwrap_or(0);
    }
    order
        .into_iter()
        .filter_map(|key| {
            let sum = sums.remove(&key)?;
            let total = sum.millis / 1000.0;
            Some(SlowQuery {
                id: key,
                statement: sum.statement,
                calls: sum.calls,
                total,
                mean: total / sum.calls.max(1) as f64,
                rows: Some(sum.rows),
                database: sum.database,
                user: sum.user,
                detail: None,
            })
        })
        .collect()
}

/// `$queryStats`' query shapes: each its count and its time.
pub fn query_stats(entries: &[Document]) -> Vec<SlowQuery> {
    let empty = Document::default();
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let key = document(entry.get("key")).unwrap_or(&empty);
            let metrics = document(entry.get("metrics")).unwrap_or(&empty);
            let calls = int(metrics.get("execCount")).unwrap_or(0);
            let micros = int(document(metrics.get("totalExecMicros")).and_then(|it| it.get("sum")))
                .unwrap_or(0);
            let total = micros as f64 / 1_000_000.0;
            let query_shape = document(key.get("queryShape"));
            let namespace = query_shape.and_then(|it| document(it.get("cmdNs")));
            let database = namespace.and_then(|it| string(it.get("db")));
            let collection = namespace.and_then(|it| string(it.get("coll")));
            let shown: Vec<&str> = [database, collection].into_iter().flatten().collect();
            SlowQuery {
                id: string(entry.get("queryShapeHash"))
                    .map_or_else(|| index.to_string(), str::to_string),
                statement: format!(
                    "{} {}",
                    shown.join("."),
                    bson::shell(&Value::Document(masked(query_shape.unwrap_or(key))))
                ),
                calls,
                total,
                mean: total / calls.max(1) as f64,
                rows: int(document(metrics.get("docsReturned")).and_then(|it| it.get("sum"))),
                database: database.map(str::to_string),
                user: None,
                detail: None,
            }
        })
        .collect()
}

/// Operations waiting for a lock, and who may hold it. MongoDB says an
/// operation waits, not on whom: the blocker is the longest-running
/// operation not waiting that holds an exclusive lock (W or X) on the same
/// database, or the whole server — else "?".
pub fn locks(operations: &[Document]) -> Vec<LockWait> {
    let pairs: Vec<(Session, &Document)> =
        operations.iter().filter_map(|op| session(op, None).map(|it| (it, op))).collect();
    let mut by_id: HashMap<&str, &Document> = HashMap::new();
    for (session, op) in &pairs {
        by_id.entry(session.id.as_str()).or_insert(op);
    }
    let database = |op: &Document| {
        database_of(string(op.get("ns")).unwrap_or_default()).unwrap_or_default().to_string()
    };
    let exclusive = |op: &Document| {
        document(op.get("locks")).is_some_and(|locks| {
            locks.fields.iter().any(|(_, value)| matches!(string(Some(value)), Some("W" | "X")))
        })
    };
    let empty = Document::default();
    pairs
        .iter()
        .filter(|(session, _)| session.waiting.as_deref() == Some("a lock"))
        .map(|(waiting, _)| {
            let op = by_id.get(waiting.id.as_str()).copied().unwrap_or(&empty);
            let wanted: Vec<String> = document(op.get("locks"))
                .map(|locks| {
                    locks
                        .fields
                        .iter()
                        .map(|(key, value)| {
                            format!("{key} {}", string(Some(value)).unwrap_or_default())
                        })
                        .collect()
                })
                .unwrap_or_default();
            let mut holders: Vec<&Session> = pairs
                .iter()
                .map(|(candidate, _)| candidate)
                .filter(|candidate| {
                    if candidate.id == waiting.id || candidate.waiting.is_some() {
                        return false;
                    }
                    let Some(held) = by_id.get(candidate.id.as_str()) else { return false };
                    if !exclusive(held) {
                        return false;
                    }
                    let place = database(held);
                    place.is_empty() || place == database(op)
                })
                .collect();
            holders.sort_by(|a, b| b.seconds.unwrap_or(0.0).total_cmp(&a.seconds.unwrap_or(0.0)));
            let blocker = holders.first();
            let place = database(op);
            LockWait {
                waiting: waiting.id.clone(),
                waiting_user: waiting.user.clone(),
                waiting_statement: waiting.statement.clone(),
                blocking: blocker.map_or_else(|| "?".to_string(), |it| it.id.clone()),
                blocking_user: blocker.and_then(|it| it.user.clone()),
                blocking_statement: match blocker {
                    Some(blocker) => blocker.statement.clone(),
                    None => Some("MongoDB doesn't say who holds it".into()),
                },
                lock: (!wanted.is_empty()).then(|| {
                    format!(
                        "wants {} on {}",
                        wanted.join(", "),
                        if place.is_empty() { "the server" } else { &place }
                    )
                }),
                seconds: waiting.seconds,
            }
        })
        .collect()
}

/// listDatabases' databases, biggest first.
pub fn databases(reply: &Document) -> Vec<SizeEntry> {
    let mut found: Vec<SizeEntry> = array(reply.get("databases"))
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| {
            let entry = document(Some(entry))?;
            Some(SizeEntry {
                name: string(entry.get("name"))?.to_string(),
                schema: None,
                bytes: int(entry.get("sizeOnDisk")).unwrap_or(0),
                detail: (entry.get("empty").and_then(Value::bool) == Some(true))
                    .then(|| "empty".to_string()),
                unit: None,
            })
        })
        .collect();
    found.sort_by_key(|it| std::cmp::Reverse(it.bytes));
    found
}

/// Collections by their storage on disk, and their indexes, the 50 largest
/// of each.
pub fn collections(
    stats: &[(String, Document)],
    database: &str,
) -> (Vec<SizeEntry>, Vec<SizeEntry>) {
    let mut tables = Vec::new();
    let mut indexes = Vec::new();
    for (name, stat) in stats {
        let count = int(stat.get("count")).unwrap_or(0);
        let data = int(stat.get("size")).unwrap_or(0);
        tables.push(SizeEntry {
            name: name.clone(),
            schema: Some(database.to_string()),
            bytes: int(stat.get("storageSize")).unwrap_or(data),
            detail: Some(format!(
                "{count} doc{} · data {}",
                if count == 1 { "" } else { "s" },
                byte_count::binary(data)
            )),
            unit: None,
        });
        for (index, size) in
            document(stat.get("indexSizes")).map(|it| it.fields.as_slice()).unwrap_or_default()
        {
            indexes.push(SizeEntry {
                name: index.clone(),
                schema: Some(database.to_string()),
                bytes: size.int().unwrap_or(0),
                detail: Some(format!("on {name}")),
                unit: None,
            });
        }
    }
    tables.sort_by_key(|it| std::cmp::Reverse(it.bytes));
    indexes.sort_by_key(|it| std::cmp::Reverse(it.bytes));
    tables.truncate(50);
    indexes.truncate(50);
    (tables, indexes)
}

/// killOp only: an operation stops at its next yield; the connection it
/// came on isn't the page's to end.
pub fn session_stops(session: &Session) -> Vec<SessionStop> {
    vec![SessionStop {
        terminate: false,
        menu: "Kill Operation…".into(),
        title: format!("Kill operation {}?", session.id),
        command: format!(
            "db.adminCommand({{ killOp: 1, op: {} }})",
            bson::shell(&operation_id(&session.id))
        ),
        effect: format!(
            "{}\n\nIt stops at its next yield; a write it began is undone only inside a transaction.",
            SessionStop::said(session)
        ),
        button: "Kill Operation".into(),
    }]
}
