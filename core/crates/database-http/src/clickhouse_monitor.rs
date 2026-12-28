//! ClickHouse's Server page from its `system` tables (Swift's
//! `ClickHouseOps`): the statements the page sends and their answers read.
//! No Locks tab — ClickHouse takes no row locks for anyone to wait on — and
//! no session to end over HTTP: a query is killed. Pure: the driver asks,
//! these read.

use std::collections::HashSet;

use overterm_database::byte_count;
use overterm_database::dialect::{Dialect, Engine};
use overterm_database::monitoring::{
    MonitorGap, ResultRow, ServerFact, ServerOverview, Session, SessionStop, SlowQuery, duration,
    percent,
};
use overterm_database::result::QueryResult;

/// What the page's own reads start with: system.query_log keeps it, and
/// Slow Queries leaves those out.
pub const MARKER: &str = "/* overterm server page */ ";

/// Aggregates only: a scalar subquery over no rows would fail.
pub const OVERVIEW_SQL: &str = "SELECT version() AS version, uptime() AS uptime, hostName() AS host, currentDatabase() AS db,
  (SELECT count() FROM system.processes) AS running,
  (SELECT sum(value) FROM system.metrics WHERE metric IN ('TCPConnection', 'HTTPConnection', 'MySQLConnection', 'PostgreSQLConnection')) AS connections,
  (SELECT sum(value) FROM system.asynchronous_metrics WHERE metric = 'MemoryResident') AS memory,
  (SELECT sum(value) FROM system.asynchronous_metrics WHERE metric = 'OSMemoryTotal') AS memory_total,
  (SELECT sumIf(value, event = 'MarkCacheHits') FROM system.events) AS mark_hits,
  (SELECT sumIf(value, event = 'MarkCacheMisses') FROM system.events) AS mark_misses,
  (SELECT sumIf(value, event = 'Query') FROM system.events) AS queries,
  (SELECT sumIf(value, event = 'FailedQuery') FROM system.events) AS failed,
  (SELECT count() FROM system.merges) AS merges,
  (SELECT countIf(NOT is_done) FROM system.mutations) AS mutations,
  (SELECT sum(rows) FROM system.parts WHERE active) AS total_rows,
  (SELECT sum(bytes_on_disk) FROM system.parts WHERE active) AS total_bytes";

pub const MAX_CONNECTIONS_SQL: &str =
    "SELECT value FROM system.server_settings WHERE name = 'max_connections'";

pub const REPLICAS_SQL: &str =
    "SELECT count() AS replicas, max(absolute_delay) AS delay FROM system.replicas";

/// Every running query; the page's own read marked.
pub const ACTIVITY_SQL: &str = "SELECT query_id AS id, user, current_database AS db, toString(address) AS client, client_name, http_user_agent, elapsed AS seconds,
  query, is_cancelled, read_rows, formatReadableSize(memory_usage) AS memory, query_id = queryID() AS own
FROM system.processes ORDER BY elapsed DESC";

/// system.query_log's last seven days grouped by the normalized query,
/// biggest first by total or by mean. Aliases unlike any column:
/// ClickHouse's aliases are the whole statement's, so `any(user) AS user`
/// would read itself.
pub fn slow_sql(by_mean: bool) -> String {
    format!(
        "SELECT toString(normalized_query_hash) AS hash, any(current_database) AS db, any(user) AS who, count() AS calls,
  sum(query_duration_ms) / 1000 AS total, avg(query_duration_ms) / 1000 AS mean, sum(result_rows) AS result_count,
  formatReadableSize(sum(read_bytes)) AS read_size, any(query) AS text
FROM system.query_log
WHERE type = 'QueryFinish' AND event_date >= today() - 7 AND NOT startsWith(query, {})
GROUP BY normalized_query_hash ORDER BY {} DESC LIMIT 100",
        Dialect::new(Engine::Clickhouse).literal(MARKER.trim()),
        if by_mean { "mean" } else { "total" }
    )
}

pub const DATABASE_SIZES_SQL: &str = "SELECT database AS name, sum(bytes_on_disk) AS size, concat(toString(sum(rows)), ' rows, ', toString(count()), ' parts') AS detail
FROM system.parts WHERE active GROUP BY database ORDER BY size DESC";

pub const TABLE_SIZES_SQL: &str = "SELECT database AS schema, table AS name, sum(bytes_on_disk) AS size,
  concat('rows ', toString(sum(rows)), ', ', toString(count()), ' parts, ', formatReadableSize(sum(data_uncompressed_bytes)), ' raw') AS detail
FROM system.parts WHERE active GROUP BY database, table ORDER BY size DESC LIMIT 50";

pub const SKIP_INDEX_SIZES_SQL: &str = "SELECT database AS schema, name, data_compressed_bytes AS size, concat('on ', table, ', ', type) AS detail
FROM system.data_skipping_indices WHERE data_compressed_bytes > 0 ORDER BY size DESC LIMIT 50";

/// What Sizes says beside its lists, always.
pub const SIZES_NOTE: &str = "Active parts on disk, compressed. ClickHouse's indexes are its data-skipping ones; the primary key lives in the parts.";

/// A refusal for want of a privilege.
pub fn is_privilege(error: &str) -> bool {
    error.contains("ACCESS_DENIED") || error.contains("Not enough privileges")
}

/// A table the server doesn't have.
pub fn is_missing(error: &str) -> bool {
    error.contains("UNKNOWN_TABLE")
        || error.contains("does not exist")
        || error.contains("doesn't exist")
}

pub fn query_log_missing() -> MonitorGap {
    MonitorGap {
        reason: "There is no system.query_log — this server keeps no record of its queries (it is written every 7.5 s, so a new server's appears after its first queries).".into(),
        fix: Some("<query_log> in the server's config.xml (on by default), and the log_queries setting = 1 (on by default)".into()),
    }
}

/// The overview's one row, `max_connections`, and the replicas' count and delay.
pub fn overview(
    result: &QueryResult,
    max_connections: Option<&QueryResult>,
    replicas: Option<&QueryResult>,
    read_only: bool,
) -> ServerOverview {
    let rows = ResultRow::rows(result);
    let Some(row) = rows.first() else { return ServerOverview::default() };
    let dash = || "—".to_string();
    let mut facts = vec![
        ServerFact::new(
            "Version",
            row.get("version").map_or_else(dash, str::to_string),
            row.get("host").map(|it| format!("on {it}")),
        ),
        ServerFact::new("Uptime", row.double("uptime").map_or_else(dash, duration), None),
    ];
    let max = max_connections
        .and_then(|it| it.rows.first())
        .and_then(|row| row.first())
        .and_then(|cell| cell.as_deref())
        .and_then(|it| it.parse::<i64>().ok());
    if let Some(used) = row.int("connections") {
        facts.push(ServerFact::new(
            "Connections",
            max.map_or_else(|| used.to_string(), |max| format!("{used} / {max}")),
            Some(max.map_or_else(
                || "TCP, HTTP, MySQL and PostgreSQL".to_string(),
                |max| format!("{} used", percent(used as f64 / max.max(1) as f64)),
            )),
        ));
    }
    facts.push(ServerFact::new(
        "Running",
        row.get("running").map_or_else(dash, str::to_string),
        Some("queries now".into()),
    ));
    if let Some(memory) = row.int("memory") {
        facts.push(ServerFact::new(
            "Memory",
            byte_count::binary(memory),
            row.int("memory_total").map(|it| format!("of {}", byte_count::binary(it))),
        ));
    }
    if let (Some(hits), Some(misses)) = (row.double("mark_hits"), row.double("mark_misses"))
        && hits + misses > 0.0
    {
        facts.push(ServerFact::new(
            "Mark cache hit",
            percent(hits / (hits + misses)),
            Some("since start".into()),
        ));
    }
    facts.push(ServerFact::new(
        "Queries",
        row.get("queries").map_or_else(dash, str::to_string),
        row.get("failed").map(|it| format!("{it} failed, since start")),
    ));
    if let Some(bytes) = row.int("total_bytes") {
        facts.push(ServerFact::new(
            "Data",
            byte_count::binary(bytes),
            row.get("total_rows").map(|it| format!("{it} rows in active parts")),
        ));
    }
    facts.push(ServerFact::new(
        "Background",
        format!("{} merges", row.get("merges").unwrap_or("0")),
        Some(format!("{} mutations not done", row.get("mutations").unwrap_or("0"))),
    ));
    let replicas = replicas.map(ResultRow::rows).unwrap_or_default();
    if let Some(replica) = replicas.first()
        && let Some(count) = replica.int("replicas").filter(|it| *it > 0)
    {
        facts.push(ServerFact::new(
            "Replicated tables",
            count.to_string(),
            replica.double("delay").map(|it| format!("at most {} behind", duration(it))),
        ));
    }
    let notes = if read_only {
        vec!["Read-only: ClickHouse's readonly = 1.".to_string()]
    } else {
        Vec::new()
    };
    ServerOverview { facts, notes, measures: Vec::new() }
}

/// The running queries as sessions; the page's marker taken off its own.
pub fn activity(result: &QueryResult) -> Vec<Session> {
    ResultRow::rows(result)
        .iter()
        .map(|row| {
            let agent = [row.get("client_name"), row.get("http_user_agent")]
                .into_iter()
                .flatten()
                .find(|it| !it.is_empty());
            let doing: Vec<String> = [
                row.get("memory").map(|it| format!("{it} memory")),
                row.get("read_rows").map(|it| format!("{it} rows read")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let doing = (!doing.is_empty()).then(|| doing.join(", "));
            let application: Vec<String> =
                [agent.map(str::to_string), doing].into_iter().flatten().collect();
            Session {
                id: row.get("id").unwrap_or_default().to_string(),
                user: row.get("user").map(str::to_string),
                database: row.get("db").filter(|it| !it.is_empty()).map(str::to_string),
                client: row.get("client").map(|it| it.replace("::ffff:", "")),
                application: Some(application.join(" · ")),
                state: Some(if row.bool("is_cancelled") { "cancelling" } else { "running" }.into()),
                statement: row.get("query").map(|it| it.replace(MARKER, "")),
                seconds: row.double("seconds"),
                waiting: None,
                is_own: row.bool("own"),
            }
        })
        .collect()
}

/// By total and by mean together, each statement once, by total.
pub fn slow_queries(results: &[QueryResult]) -> Vec<SlowQuery> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for result in results {
        for row in ResultRow::rows(result) {
            let Some(id) = row.get("hash") else { continue };
            if !seen.insert(id.to_string()) {
                continue;
            }
            out.push(SlowQuery {
                id: id.to_string(),
                statement: row.get("text").unwrap_or_default().to_string(),
                calls: row.int("calls").unwrap_or(0),
                total: row.double("total").unwrap_or(0.0),
                mean: row.double("mean").unwrap_or(0.0),
                rows: row.int("result_count"),
                database: row.get("db").filter(|it| !it.is_empty()).map(str::to_string),
                user: row.get("who").map(str::to_string),
                detail: row.get("read_size").map(|it| format!("{it} read")),
            });
        }
    }
    out.sort_by(|a, b| b.total.total_cmp(&a.total));
    out
}

/// KILL QUERY alone: over HTTP there is no session to end.
pub fn session_stops(session: &Session) -> Vec<SessionStop> {
    if session.id.is_empty() {
        return Vec::new();
    }
    vec![SessionStop {
        terminate: false,
        menu: "Kill Query…".into(),
        title: format!("Kill query {}?", session.id),
        command: crate::clickhouse::kill(&session.id),
        effect: format!(
            "{}\n\nThe query stops; ClickHouse has no transaction to roll back — what an INSERT had written stays.",
            SessionStop::said(session)
        ),
        button: "Kill Query".into(),
    }]
}
