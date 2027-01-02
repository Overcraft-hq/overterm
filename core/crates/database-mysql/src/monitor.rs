//! MySQL's and MariaDB's Server page (Swift's `MySQLOps`): the statements
//! it sends — information_schema, performance_schema, the mysql schema —
//! and their answers read. Pure: the driver asks, these read.

use std::collections::HashMap;

use overterm_database::byte_count;
use overterm_database::monitoring::{
    MeasureUnit, MonitorGap, ResultRow, ServerFact, ServerMeasure, ServerOverview, Session,
    duration, percent,
};
use overterm_database::result::QueryResult;

/// The schemas the server keeps for itself.
pub const SYSTEM: &str = "('mysql', 'information_schema', 'performance_schema', 'sys')";

pub const STATUS_SQL: &str = "SHOW GLOBAL STATUS WHERE Variable_name IN ('Uptime', 'Threads_connected', 'Threads_running', 'Max_used_connections', 'Questions',
  'Slow_queries', 'Innodb_buffer_pool_read_requests', 'Innodb_buffer_pool_reads', 'Aborted_connects', 'Innodb_row_lock_waits')";

pub const VARIABLES_SQL: &str = "SELECT @@version AS version, @@version_comment AS comment, @@max_connections AS max_connections, @@read_only AS read_only,
  @@innodb_buffer_pool_size AS pool, DATABASE() AS db";

pub const REPLICA_SQL: &str = "SHOW REPLICA STATUS";

pub const ACTIVITY_SQL: &str = "SELECT ID AS id, USER AS user, HOST AS client, DB AS `database`, COMMAND AS state, TIME AS seconds, STATE AS waiting, INFO AS query,
  ID = CONNECTION_ID() AS own
FROM information_schema.PROCESSLIST WHERE COMMAND <> 'Daemon' ORDER BY COMMAND = 'Sleep', TIME DESC";

pub const SLOW_SETTINGS_SQL: &str =
    "SELECT @@performance_schema AS ps, @@log_output AS output, @@slow_query_log AS slow";

pub const PERFORMANCE_SCHEMA_SQL: &str = "SELECT @@performance_schema AS ps";

/// The hundred costliest statements by total time and the hundred by mean.
pub fn digest_sql() -> String {
    let select = "SELECT DIGEST AS id, SCHEMA_NAME AS `database`, COUNT_STAR AS calls, SUM_TIMER_WAIT / 1e12 AS total,
  AVG_TIMER_WAIT / 1e12 AS mean, SUM_ROWS_SENT AS `rows`, DIGEST_TEXT AS query
FROM performance_schema.events_statements_summary_by_digest WHERE DIGEST_TEXT IS NOT NULL";
    format!(
        "({select} ORDER BY SUM_TIMER_WAIT DESC LIMIT 100) UNION ({select} ORDER BY AVG_TIMER_WAIT DESC LIMIT 100)"
    )
}

pub const SLOW_LOG_SQL: &str = "SELECT MD5(sql_text) AS id, db AS `database`, COUNT(*) AS calls, SUM(TIME_TO_SEC(query_time)) AS total,
  AVG(TIME_TO_SEC(query_time)) AS mean, SUM(rows_sent) AS `rows`, CONVERT(sql_text USING utf8mb4) AS query
FROM mysql.slow_log GROUP BY sql_text, db ORDER BY total DESC LIMIT 100";

pub fn performance_schema_off(mariadb: bool) -> MonitorGap {
    MonitorGap {
        reason: format!(
            "performance_schema is off — it is {}'s record of statements and locks.",
            if mariadb { "MariaDB" } else { "MySQL" }
        ),
        fix: Some(format!(
            "performance_schema = ON in my.cnf, then restart the server{}",
            if mariadb {
                " — or slow_query_log = 1 and log_output = 'TABLE', to read mysql.slow_log"
            } else {
                ""
            }
        )),
    }
}

pub const MYSQL_LOCKS_SQL: &str = "SELECT wt.PROCESSLIST_ID AS waiting, wt.PROCESSLIST_USER AS waiting_user, wt.PROCESSLIST_INFO AS waiting_query,
  bt.PROCESSLIST_ID AS blocking, bt.PROCESSLIST_USER AS blocking_user, bt.PROCESSLIST_INFO AS blocking_query,
  CONCAT(wl.LOCK_MODE, ' on ', wl.OBJECT_SCHEMA, '.', wl.OBJECT_NAME) AS `lock`, wt.PROCESSLIST_TIME AS seconds
FROM performance_schema.data_lock_waits w
JOIN performance_schema.data_locks wl ON wl.ENGINE_LOCK_ID = w.REQUESTING_ENGINE_LOCK_ID
JOIN performance_schema.threads wt ON wt.THREAD_ID = w.REQUESTING_THREAD_ID
JOIN performance_schema.threads bt ON bt.THREAD_ID = w.BLOCKING_THREAD_ID";

pub const MARIA_LOCKS_SQL: &str = "SELECT r.trx_mysql_thread_id AS waiting, rp.USER AS waiting_user, r.trx_query AS waiting_query,
  b.trx_mysql_thread_id AS blocking, bp.USER AS blocking_user, b.trx_query AS blocking_query,
  CONCAT(l.lock_mode, ' on ', l.lock_table) AS `lock`, TIMESTAMPDIFF(SECOND, r.trx_wait_started, NOW()) AS seconds
FROM information_schema.INNODB_LOCK_WAITS w
JOIN information_schema.INNODB_TRX r ON r.trx_id = w.requesting_trx_id
JOIN information_schema.INNODB_TRX b ON b.trx_id = w.blocking_trx_id
LEFT JOIN information_schema.INNODB_LOCKS l ON l.lock_id = w.requested_lock_id
LEFT JOIN information_schema.PROCESSLIST rp ON rp.ID = r.trx_mysql_thread_id
LEFT JOIN information_schema.PROCESSLIST bp ON bp.ID = b.trx_mysql_thread_id";

/// Every database, an empty one too.
pub const DATABASE_SIZES_SQL: &str = "SELECT s.SCHEMA_NAME AS name, COALESCE(SUM(t.DATA_LENGTH + t.INDEX_LENGTH), 0) AS bytes
FROM information_schema.SCHEMATA s LEFT JOIN information_schema.TABLES t ON t.TABLE_SCHEMA = s.SCHEMA_NAME
GROUP BY s.SCHEMA_NAME ORDER BY bytes DESC";

pub fn table_sizes_sql() -> String {
    format!(
        "SELECT TABLE_SCHEMA AS `schema`, TABLE_NAME AS name, DATA_LENGTH + INDEX_LENGTH AS bytes,
  CONCAT('rows ≈ ', COALESCE(TABLE_ROWS, 0), ', ', COALESCE(ENGINE, '')) AS detail
FROM information_schema.TABLES WHERE TABLE_TYPE = 'BASE TABLE' AND TABLE_SCHEMA NOT IN {SYSTEM}
ORDER BY bytes DESC LIMIT 50"
    )
}

pub fn index_sizes_sql() -> String {
    format!(
        "SELECT database_name AS `schema`, index_name AS name, stat_value * @@innodb_page_size AS bytes, CONCAT('on ', table_name) AS detail
FROM mysql.innodb_index_stats WHERE stat_name = 'size' AND database_name NOT IN {SYSTEM}
ORDER BY bytes DESC LIMIT 50"
    )
}

/// What MySQL's Sizes says beside its lists.
pub const MYSQL_SIZES_NOTE: &str =
    "MySQL keeps these figures up to a day old (information_schema_stats_expiry).";

/// An error the server says for a privilege missing: 1142 (command
/// denied), 1227 (needs a privilege), 1044 (access to a database).
pub fn is_privilege(error: &str) -> bool {
    let text = error.to_lowercase();
    text.contains("denied") || text.contains("privilege")
}

fn measure(
    name: &str,
    value: f64,
    unit: MeasureUnit,
    limit: Option<f64>,
    cumulative: bool,
) -> ServerMeasure {
    ServerMeasure { name: name.into(), value, unit, limit, cumulative }
}

/// `SHOW GLOBAL STATUS`, the variables' row and, when this user may read
/// it, `SHOW REPLICA STATUS`; the numbers also drawn over time.
pub fn overview(
    status: &QueryResult,
    variables: &QueryResult,
    replica: Option<&QueryResult>,
) -> ServerOverview {
    let mut values: HashMap<String, &str> = HashMap::new();
    for row in &status.rows {
        if row.len() >= 2
            && let (Some(name), Some(value)) = (&row[0], &row[1])
        {
            values.insert(name.to_lowercase(), value);
        }
    }
    let int = |name: &str| values.get(name).and_then(|it| it.parse::<i64>().ok());
    let text = |name: &str| values.get(name).map(|it| it.to_string());
    let settings = ResultRow::rows(variables);
    let settings = settings.first();
    let dash = || "—".to_string();
    let mut facts = vec![
        ServerFact::new(
            "Version",
            settings.and_then(|it| it.get("version")).map_or_else(dash, str::to_string),
            settings.and_then(|it| it.get("comment")).map(str::to_string),
        ),
        ServerFact::new("Uptime", int("uptime").map_or_else(dash, |it| duration(it as f64)), None),
    ];
    let max = settings.and_then(|it| it.int("max_connections"));
    if let (Some(used), Some(max)) = (int("threads_connected"), max) {
        facts.push(ServerFact::new(
            "Connections",
            format!("{used} / {max}"),
            int("max_used_connections").map(|it| format!("at most {it} since start")),
        ));
    }
    facts.push(ServerFact::new(
        "Running",
        text("threads_running").unwrap_or_else(dash),
        Some("threads doing something now".into()),
    ));
    let hit = match (int("innodb_buffer_pool_read_requests"), int("innodb_buffer_pool_reads")) {
        (Some(requests), Some(reads)) if requests > 0 => Some(1.0 - reads as f64 / requests as f64),
        _ => None,
    };
    if let Some(hit) = hit {
        facts.push(ServerFact::new(
            "Buffer pool hit",
            percent(hit),
            settings
                .and_then(|it| it.int("pool"))
                .map(|it| format!("of {}", byte_count::binary(it))),
        ));
    }
    facts.push(ServerFact::new(
        "Queries",
        text("questions").unwrap_or_else(dash),
        text("slow_queries").map(|it| format!("{it} slow")),
    ));
    facts.push(ServerFact::new(
        "Row lock waits",
        text("innodb_row_lock_waits").unwrap_or_else(dash),
        Some("since start".into()),
    ));
    let replicas = replica.map(ResultRow::rows).unwrap_or_default();
    let behind = replicas.first().map(|row| {
        row.get("seconds_behind_source")
            .or_else(|| row.get("seconds_behind_master"))
            .and_then(|it| it.parse::<f64>().ok())
    });
    if let Some(row) = replicas.first() {
        facts.push(ServerFact::new(
            "Replica",
            behind
                .flatten()
                .map_or_else(|| "not running".into(), |it| format!("{} behind", duration(it))),
            row.get("source_host").or_else(|| row.get("master_host")).map(str::to_string),
        ));
    }
    if settings.is_some_and(|it| it.bool("read_only")) {
        facts.push(ServerFact::new("Read-only", "Yes", Some("@@read_only".into())));
    }
    let mut measures = Vec::new();
    if let Some(used) = int("threads_connected") {
        measures.push(measure(
            "Connections",
            used as f64,
            MeasureUnit::Count,
            max.map(|it| it as f64),
            false,
        ));
    }
    if let Some(questions) = int("questions") {
        measures.push(measure("Queries/s", questions as f64, MeasureUnit::Count, None, true));
    }
    if let Some(running) = int("threads_running") {
        measures.push(measure("Running", running as f64, MeasureUnit::Count, None, false));
    }
    if let Some(hit) = hit {
        measures.push(measure("Buffer pool hit", hit, MeasureUnit::Ratio, None, false));
    }
    if let Some(Some(behind)) = behind {
        measures.push(measure("Replica lag", behind, MeasureUnit::Seconds, None, false));
    }
    ServerOverview { facts, notes: Vec::new(), measures }
}

fn not_empty(text: Option<&str>) -> Option<String> {
    text.filter(|it| !it.is_empty()).map(str::to_string)
}

pub fn activity(result: &QueryResult) -> Vec<Session> {
    ResultRow::rows(result)
        .iter()
        .map(|row| Session {
            id: row.get("id").unwrap_or_default().to_string(),
            user: row.get("user").map(str::to_string),
            database: row.get("database").map(str::to_string),
            client: row.get("client").map(str::to_string),
            application: None,
            state: row.get("state").map(str::to_string),
            statement: not_empty(row.get("query")),
            seconds: row.double("seconds"),
            waiting: not_empty(row.get("waiting")),
            is_own: row.bool("own"),
        })
        .collect()
}
