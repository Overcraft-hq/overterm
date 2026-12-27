//! PostgreSQL's and Redshift's Server page (Swift's `PostgresOps`): the
//! statements it sends — Redshift has system tables of its own (`stv_*`,
//! `sys_*`, `svv_*`) — and their answers read. Pure: the driver asks,
//! these read.

use overterm_database::byte_count;
use overterm_database::monitoring::{
    MeasureUnit, MonitorGap, ResultRow, ServerFact, ServerMeasure, ServerOverview, Session,
    duration, percent,
};
use overterm_database::result::QueryResult;

pub const IDENTIFY_SQL: &str =
    "SELECT pg_backend_pid() AS pid, current_setting('server_version_num') AS version";

pub const OVERVIEW_SQL: &str = "SELECT version() AS version, current_setting('server_version') AS server_version,
  EXTRACT(EPOCH FROM now() - pg_postmaster_start_time())::float8 AS uptime,
  (SELECT count(*) FROM pg_stat_activity WHERE backend_type = 'client backend')::int8 AS connections,
  current_setting('max_connections')::int8 AS max_connections,
  (SELECT sum(blks_hit)::float8 / NULLIF(sum(blks_hit) + sum(blks_read), 0) FROM pg_stat_database) AS cache_hit,
  pg_is_in_recovery() AS replica,
  CASE WHEN pg_is_in_recovery() THEN EXTRACT(EPOCH FROM now() - pg_last_xact_replay_timestamp())::float8 END AS lag,
  (SELECT count(*) FROM pg_stat_replication)::int8 AS replicas,
  current_database() AS database, pg_database_size(current_database()) AS database_size,
  (SELECT sum(xact_commit)::int8 FROM pg_stat_database) AS commits,
  (SELECT sum(xact_rollback)::int8 FROM pg_stat_database) AS rollbacks,
  (SELECT sum(deadlocks)::int8 FROM pg_stat_database) AS deadlocks,
  (SELECT count(*) FROM pg_stat_activity WHERE wait_event_type = 'Lock')::int8 AS waiting";

pub const REDSHIFT_OVERVIEW_SQL: &str =
    "SELECT version() AS version, current_database() AS database,
  (SELECT count(*) FROM stv_sessions)::int8 AS connections,
  (SELECT count(*) FROM stv_recents WHERE status = 'Running')::int8 AS running";

pub const ACTIVITY_SQL: &str = "SELECT pid::text AS id, usename AS user, datname AS database, client_addr::text AS client, application_name AS application,
  state, wait_event_type, wait_event, query,
  EXTRACT(EPOCH FROM now() - CASE WHEN state = 'active' THEN query_start ELSE COALESCE(state_change, backend_start) END)::float8 AS seconds,
  pid = pg_backend_pid() AS own
FROM pg_stat_activity WHERE backend_type = 'client backend'
ORDER BY state = 'active' DESC, seconds DESC NULLS LAST";

pub const REDSHIFT_ACTIVITY_SQL: &str = "SELECT s.process::text AS id, TRIM(s.user_name) AS user, TRIM(s.db_name) AS database,
  CASE WHEN r.pid IS NULL THEN 'idle' ELSE 'active' END AS state, TRIM(r.query) AS query,
  CASE WHEN r.pid IS NULL THEN DATEDIFF(second, s.starttime, GETDATE()) ELSE r.duration / 1000000.0 END AS seconds,
  s.process = pg_backend_pid() AS own
FROM stv_sessions s LEFT JOIN stv_recents r ON r.pid = s.process AND r.status = 'Running'
ORDER BY 4, 6 DESC";

pub const STATEMENTS_INSTALLED_SQL: &str =
    "SELECT extversion FROM pg_extension WHERE extname = 'pg_stat_statements'";

/// pg_stat_statements ranked by total time and by mean, the hundred of
/// each; its columns as `version` (server_version_num) names them, 0 unknown.
pub fn slow_sql(version: i64) -> String {
    let (total, mean) = if version >= 130_000 || version == 0 {
        ("total_exec_time", "mean_exec_time")
    } else {
        ("total_time", "mean_time")
    };
    let select = format!(
        "SELECT s.queryid::text AS id, d.datname AS database, r.rolname AS user, s.calls, s.{total} / 1000 AS total,
  s.{mean} / 1000 AS mean, s.rows, s.query
FROM pg_stat_statements s LEFT JOIN pg_database d ON d.oid = s.dbid LEFT JOIN pg_roles r ON r.oid = s.userid"
    );
    format!(
        "({select} ORDER BY s.{total} DESC LIMIT 100) UNION ({select} ORDER BY s.{mean} DESC LIMIT 100)"
    )
}

pub const REDSHIFT_SLOW_SQL: &str = "SELECT md5(query_text) AS id, database_name AS database, COUNT(*) AS calls, SUM(elapsed_time) / 1000000.0 AS total,
  AVG(elapsed_time) / 1000000.0 AS mean, SUM(returned_rows) AS rows, query_text AS query
FROM sys_query_history GROUP BY query_text, database_name ORDER BY total DESC LIMIT 100";

pub fn statements_missing(database: &str) -> MonitorGap {
    MonitorGap {
        reason: format!(
            "pg_stat_statements isn't installed{} — it is PostgreSQL's record of statements.",
            if database.is_empty() { String::new() } else { format!(" in {database}") }
        ),
        fix: Some("shared_preload_libraries = 'pg_stat_statements' in postgresql.conf (a restart), then: CREATE EXTENSION pg_stat_statements;".into()),
    }
}

pub const LOCKS_SQL: &str = "SELECT w.pid::text AS waiting, w.usename AS waiting_user, w.query AS waiting_query,
  b.pid::text AS blocking, b.usename AS blocking_user, b.query AS blocking_query,
  (SELECT string_agg(DISTINCT l.mode || COALESCE(' on ' || l.relation::regclass::text, ' (' || l.locktype || ')'), ', ')
     FROM pg_locks l WHERE l.pid = w.pid AND NOT l.granted) AS lock,
  EXTRACT(EPOCH FROM now() - w.state_change)::float8 AS seconds
FROM pg_stat_activity w
CROSS JOIN LATERAL unnest(pg_blocking_pids(w.pid)) AS bp(pid)
JOIN pg_stat_activity b ON b.pid = bp.pid
ORDER BY seconds DESC NULLS LAST";

pub const REDSHIFT_LOCKS_SQL: &str = "SELECT w.pid::text AS waiting, TRIM(w.txn_owner) AS waiting_user, h.pid::text AS blocking, TRIM(h.txn_owner) AS blocking_user,
  w.lock_mode || ' on ' || w.relation AS lock, DATEDIFF(second, w.txn_start, GETDATE()) AS seconds
FROM svv_transactions w JOIN svv_transactions h ON h.relation = w.relation AND h.granted AND h.pid <> w.pid
WHERE NOT w.granted";

pub const DATABASE_SIZES_SQL: &str = "SELECT datname AS name, CASE WHEN has_database_privilege(datname, 'CONNECT') THEN pg_database_size(datname) END AS bytes
FROM pg_database WHERE NOT datistemplate ORDER BY bytes DESC NULLS LAST";

pub const TABLE_SIZES_SQL: &str = r"SELECT n.nspname AS schema, c.relname AS name, pg_total_relation_size(c.oid) AS bytes,
  'rows ≈ ' || GREATEST(c.reltuples, 0)::int8 || ', data ' || pg_size_pretty(pg_relation_size(c.oid)) AS detail
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'm', 'p') AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\_toast%'
ORDER BY bytes DESC NULLS LAST LIMIT 50";

pub const INDEX_SIZES_SQL: &str = r"SELECT n.nspname AS schema, c.relname AS name, pg_relation_size(c.oid) AS bytes, 'on ' || t.relname AS detail
FROM pg_class c JOIN pg_index i ON i.indexrelid = c.oid JOIN pg_class t ON t.oid = i.indrelid JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\_toast%'
ORDER BY bytes DESC NULLS LAST LIMIT 50";

pub const REDSHIFT_TABLES_SQL: &str = r#"SELECT "schema" AS schema, "table" AS name, size::int8 * 1048576 AS bytes, 'rows ≈ ' || tbl_rows AS detail
FROM svv_table_info ORDER BY size DESC LIMIT 50"#;

/// What Redshift's Sizes says beside its tables, always.
pub const REDSHIFT_SIZES_NOTE: &str = "Redshift has no indexes; svv_table_info says tables' sizes.";

fn measure(
    name: &str,
    value: f64,
    unit: MeasureUnit,
    limit: Option<f64>,
    cumulative: bool,
) -> ServerMeasure {
    ServerMeasure { name: name.into(), value, unit, limit, cumulative }
}

/// The overview's one row; its numbers also drawn over time while the page
/// shows (connections of max, transactions a second, cache hit, sessions
/// waiting on a lock, a replica's lag).
pub fn overview(result: &QueryResult, redshift: bool) -> ServerOverview {
    let rows = ResultRow::rows(result);
    let Some(row) = rows.first() else { return ServerOverview::default() };
    let dash = || "—".to_string();
    let text = |name: &str| row.get(name).map(str::to_string);
    let version = row.get("version").unwrap_or_default();
    let mut facts = Vec::new();
    if redshift {
        let named = version
            .rsplit("Redshift ")
            .next()
            .map_or_else(|| version.to_string(), |it| format!("Redshift {it}"));
        facts.push(ServerFact::new("Version", named, None));
        facts.push(ServerFact::new(
            "Sessions",
            text("connections").unwrap_or_else(dash),
            text("running").map(|it| format!("{it} running")),
        ));
        facts.push(ServerFact::new("Database", text("database").unwrap_or_else(dash), None));
        return ServerOverview { facts, notes: Vec::new(), measures: Vec::new() };
    }
    facts.push(ServerFact::new(
        "Version",
        text("server_version").unwrap_or_else(dash),
        version.rsplit(" on ").next().map(str::to_string),
    ));
    facts.push(ServerFact::new("Uptime", row.double("uptime").map_or_else(dash, duration), None));
    if let (Some(used), Some(max)) = (row.int("connections"), row.int("max_connections")) {
        facts.push(ServerFact::new(
            "Connections",
            format!("{used} / {max}"),
            Some(format!("{} used", percent(used as f64 / max.max(1) as f64))),
        ));
    }
    facts.push(ServerFact::new(
        "Cache hit",
        row.double("cache_hit").map_or_else(dash, percent),
        Some("shared buffers, every database".into()),
    ));
    if let Some(size) = row.int("database_size") {
        facts.push(ServerFact::new("Database", byte_count::binary(size), text("database")));
    }
    if row.bool("replica") {
        facts.push(ServerFact::new(
            "Replica",
            row.double("lag")
                .map_or_else(|| "replaying".into(), |it| format!("{} behind", duration(it))),
            Some("since the last replayed commit".into()),
        ));
    } else {
        facts.push(ServerFact::new(
            "Role",
            "Primary",
            row.int("replicas")
                .map(|it| format!("{it} replica{} streaming", if it == 1 { "" } else { "s" })),
        ));
    }
    facts.push(ServerFact::new(
        "Transactions",
        text("commits").unwrap_or_else(dash),
        text("rollbacks").map(|it| format!("{it} rolled back")),
    ));
    facts.push(ServerFact::new(
        "Deadlocks",
        text("deadlocks").unwrap_or_else(dash),
        Some("since the statistics were reset".into()),
    ));
    let mut measures = Vec::new();
    if let Some(used) = row.double("connections") {
        measures.push(measure(
            "Connections",
            used,
            MeasureUnit::Count,
            row.double("max_connections"),
            false,
        ));
    }
    if let Some(commits) = row.double("commits") {
        measures.push(measure("Transactions/s", commits, MeasureUnit::Count, None, true));
    }
    if let Some(hit) = row.double("cache_hit") {
        measures.push(measure("Cache hit", hit, MeasureUnit::Ratio, None, false));
    }
    if let Some(waiting) = row.double("waiting") {
        measures.push(measure("Waiting on a lock", waiting, MeasureUnit::Count, None, false));
    }
    if row.bool("replica")
        && let Some(lag) = row.double("lag")
    {
        measures.push(measure("Replica lag", lag, MeasureUnit::Seconds, None, false));
    }
    ServerOverview { facts, notes: Vec::new(), measures }
}

fn not_empty(text: Option<&str>) -> Option<String> {
    text.filter(|it| !it.is_empty()).map(str::to_string)
}

pub fn activity(result: &QueryResult) -> Vec<Session> {
    ResultRow::rows(result)
        .iter()
        .map(|row| {
            let wait: Vec<&str> = [row.get("wait_event_type"), row.get("wait_event")]
                .into_iter()
                .flatten()
                .filter(|it| !it.is_empty())
                .collect();
            Session {
                id: row.get("id").unwrap_or_default().to_string(),
                user: row.get("user").map(str::to_string),
                database: row.get("database").map(str::to_string),
                client: row.get("client").map(str::to_string),
                application: not_empty(row.get("application")),
                state: row.get("state").map(str::to_string),
                statement: not_empty(row.get("query")),
                seconds: row.double("seconds"),
                waiting: (!wait.is_empty()).then(|| wait.join(": ")),
                is_own: row.bool("own"),
            }
        })
        .collect()
}
