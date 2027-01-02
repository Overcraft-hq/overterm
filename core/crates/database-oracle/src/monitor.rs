//! Oracle's Server page (Swift's `OracleOps`): the statements it sends to the
//! dynamic performance views (`v$session`, `v$sqlstats`, `v$instance`…) and
//! the dictionary (`dba_segments`, `user_segments`), and their answers read.
//! Pure: the driver asks, these read.

use overterm_database::monitoring::{
    MonitorGap, ResultRow, ServerFact, ServerOverview, Session, SessionStop, SlowQuery, duration,
    percent,
};
use overterm_database::result::QueryResult;

/// What Overterm's connections call themselves (`v$session.program`).
use crate::PROGRAM;

/// This connection's own SID (SYS_CONTEXT needs no privilege).
pub const IDENTIFY_SQL: &str = "SELECT SYS_CONTEXT('USERENV', 'SID') AS sid FROM dual";

/// What every user may read when v$instance isn't: the version and where it is.
pub const BASIC_OVERVIEW_SQL: &str = "SELECT banner_full AS version, SYS_CONTEXT('USERENV', 'CON_NAME') AS container, SYS_CONTEXT('USERENV', 'DB_NAME') AS db_name FROM v$version WHERE ROWNUM = 1";

/// `sid,serial#`, digits only — what goes into ALTER SYSTEM's literal.
pub fn is_session(id: &str) -> bool {
    let digits =
        |part: &str| (1..=10).contains(&part.len()) && part.bytes().all(|it| it.is_ascii_digit());
    match id.split_once(',') {
        Some((sid, serial)) => digits(sid) && digits(serial),
        None => false,
    }
}

/// The statement that stops a session — `None` unless the id is `sid,serial#`.
pub fn stop_statement(session: &str, terminate: bool) -> Option<String> {
    if !is_session(session) {
        return None;
    }
    Some(if terminate {
        format!("ALTER SYSTEM KILL SESSION '{session}' IMMEDIATE")
    } else {
        format!("ALTER SYSTEM CANCEL SQL '{session}'")
    })
}

/// Cancel the statement; end the session — not one of Overterm's own,
/// which is disconnected in the panel instead.
pub fn stops(session: &Session) -> Vec<SessionStop> {
    let (Some(cancel), Some(kill)) =
        (stop_statement(&session.id, false), stop_statement(&session.id, true))
    else {
        return Vec::new();
    };
    let id = &session.id;
    let said = SessionStop::said(session);
    let mut stops = vec![SessionStop {
        terminate: false,
        menu: "Cancel Statement…".into(),
        title: format!("Cancel session {id}'s statement?"),
        command: cancel,
        effect: format!("{said}\n\nThe statement stops with ORA-01013; the session stays."),
        button: "Cancel Statement".into(),
    }];
    if session.application.as_deref() != Some(PROGRAM) {
        stops.push(SessionStop {
            terminate: true,
            menu: "Kill Session…".into(),
            title: format!("Kill session {id}?"),
            command: kill,
            effect: format!(
                "{said}\n\nIts connection is ended; what it hadn't committed is rolled back."
            ),
            button: "Kill Session".into(),
        });
    }
    stops
}

/// ORA-00942 (no such view — or no privilege to see it), ORA-01031
/// (insufficient privileges), ORA-01039.
pub fn is_privilege(text: &str) -> bool {
    ["ORA-00942", "ORA-01031", "ORA-01039", "insufficient privileges", "does not exist"]
        .iter()
        .any(|it| text.contains(it))
}

/// A v$ or dba_ view this user may not read: said, with the grant.
pub fn gap(error: &str, what: &str, user: &str) -> MonitorGap {
    MonitorGap {
        reason: format!("This user can't read {what}: {error}"),
        fix: Some(format!(
            "GRANT SELECT_CATALOG_ROLE TO {}; (by a DBA — or SELECT ANY DICTIONARY)",
            grantee(user)
        )),
    }
}

fn grantee(user: &str) -> String {
    if user.is_empty() { "<this user>".into() } else { user.to_uppercase() }
}

/// What Sizes says beside every schema's segments.
pub const SCHEMAS_NOTE: &str = "“Databases” are schemas here: each owner's segments together. Oracle's own schemas' tables are left out.";
/// What Sizes says when only this user's own segments could be read.
pub const OWN_SEGMENTS_NOTE: &str = "Only this user's own segments (user_segments): every schema's needs SELECT_CATALOG_ROLE (by a DBA).";

pub fn overview_sql(full_version: bool) -> String {
    format!(
        "SELECT {} AS version, i.instance_name, i.host_name,
  ROUND((SYSDATE - i.startup_time) * 86400) AS uptime, d.name AS db_name, d.database_role AS role, d.open_mode,
  SYS_CONTEXT('USERENV', 'CON_NAME') AS container,
  (SELECT COUNT(*) FROM v$session WHERE type = 'USER') AS sessions,
  (SELECT COUNT(*) FROM v$session WHERE type = 'USER' AND status = 'ACTIVE') AS active,
  (SELECT value FROM v$parameter WHERE name = 'sessions') AS max_sessions,
  (SELECT COUNT(*) FROM v$process) AS processes,
  (SELECT value FROM v$parameter WHERE name = 'processes') AS max_processes,
  (SELECT SUM(CASE name WHEN 'physical reads cache' THEN value END) FROM v$sysstat) AS physical_reads,
  (SELECT SUM(CASE WHEN name IN ('consistent gets from cache', 'db block gets from cache') THEN value END) FROM v$sysstat) AS logical_reads,
  (SELECT SUM(CASE name WHEN 'user commits' THEN value END) FROM v$sysstat) AS commits,
  (SELECT SUM(CASE name WHEN 'user rollbacks' THEN value END) FROM v$sysstat) AS rollbacks
FROM v$instance i CROSS JOIN v$database d",
        if full_version { "i.version_full" } else { "i.version" }
    )
}

/// Client sessions, the busy first; the statement from v$sql.
pub const ACTIVITY_SQL: &str = r#"SELECT s.sid || ',' || s.serial# AS id, s.username AS "user", s.schemaname AS "database", s.machine AS client,
  s.program AS application, s.status AS state, CASE WHEN s.wait_class <> 'Idle' THEN s.event END AS waiting,
  s.last_call_et AS seconds,
  (SELECT q.sql_text FROM v$sql q WHERE q.sql_id = s.sql_id AND q.child_number = s.sql_child_number AND ROWNUM = 1) AS query,
  CASE WHEN s.sid = SYS_CONTEXT('USERENV', 'SID') THEN 1 ELSE 0 END AS own
FROM v$session s WHERE s.type = 'USER'
ORDER BY CASE s.status WHEN 'ACTIVE' THEN 0 ELSE 1 END, s.last_call_et DESC"#;

/// v$sqlstats, the hundred costliest by elapsed time — all of it, or a call's.
pub fn slow_sql(by_mean: bool) -> String {
    let order = if by_mean { "elapsed_time / executions" } else { "elapsed_time" };
    format!(
        r#"SELECT sql_id AS id, executions AS calls, elapsed_time / 1000000 AS total, elapsed_time / 1000000 / executions AS mean,
  rows_processed AS "rows", cpu_time / 1000000 AS cpu, buffer_gets, sql_text AS query
FROM v$sqlstats WHERE executions > 0 ORDER BY {order} DESC FETCH FIRST 100 ROWS ONLY"#
    )
}

/// Who waits on whom: v$session's blocking_session, the object from the
/// row it waits on; an idle blocker's last statement (prev_sql_id).
pub const LOCKS_SQL: &str = r#"SELECT w.sid || ',' || w.serial# AS waiting, w.username AS waiting_user,
  (SELECT q.sql_text FROM v$sql q WHERE q.sql_id = w.sql_id AND ROWNUM = 1) AS waiting_query,
  b.sid || ',' || b.serial# AS blocking, b.username AS blocking_user,
  (SELECT q.sql_text FROM v$sql q WHERE q.sql_id = NVL(b.sql_id, b.prev_sql_id) AND ROWNUM = 1) AS blocking_query,
  w.event || (SELECT ' on ' || o.owner || '.' || o.object_name FROM all_objects o WHERE o.object_id = w.row_wait_obj# AND ROWNUM = 1) AS "lock",
  w.wait_time_micro / 1000000 AS seconds
FROM v$session w JOIN v$session b ON b.sid = w.blocking_session
WHERE w.blocking_session IS NOT NULL
ORDER BY w.wait_time_micro DESC"#;

pub const SCHEMA_SIZES_SQL: &str = r#"SELECT owner AS name, SUM(bytes) AS "bytes", COUNT(*) || ' segments' AS detail
FROM dba_segments GROUP BY owner ORDER BY 2 DESC FETCH FIRST 50 ROWS ONLY"#;

/// Where segments are read from: every schema's, or this user's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segments {
    /// `dba_segments`, Oracle's own schemas left out.
    Every,
    /// `user_segments`, which has no owner.
    Own,
}

/// The biggest tables or indexes.
pub fn segment_sizes_sql(view: Segments, index: bool) -> String {
    let dba = view == Segments::Every;
    let table = if dba { "dba_segments" } else { "user_segments" };
    let owner = if dba { "s.owner" } else { "SYS_CONTEXT('USERENV', 'CURRENT_USER')" };
    let kind = if index { "s.segment_type LIKE 'INDEX%'" } else { "s.segment_type LIKE 'TABLE%'" };
    let mine = if dba {
        " AND s.owner NOT IN (SELECT username FROM dba_users WHERE oracle_maintained = 'Y')"
    } else {
        ""
    };
    let detail = if index {
        format!(
            "'on ' || MIN((SELECT i.table_name FROM {} i WHERE {}i.index_name = s.segment_name))",
            if dba { "dba_indexes" } else { "user_indexes" },
            if dba { "i.owner = s.owner AND " } else { "" }
        )
    } else {
        "MIN(s.segment_type) || ', ' || MIN(s.tablespace_name)".to_string()
    };
    format!(
        r#"SELECT {owner} AS "schema", s.segment_name AS name, SUM(s.bytes) AS "bytes", {detail} AS detail
FROM {table} s WHERE {kind}{mine}
GROUP BY {}s.segment_name ORDER BY 3 DESC FETCH FIRST 50 ROWS ONLY"#,
        if dba { "s.owner, " } else { "" }
    )
}

/// The overview's one row: version, uptime, sessions and processes of their
/// maximum, the buffer cache's hit, the database and its role, transactions.
pub fn overview(result: &QueryResult) -> ServerOverview {
    let rows = ResultRow::rows(result);
    let Some(row) = rows.first() else { return ServerOverview::default() };
    let mut facts = vec![ServerFact::new(
        "Version",
        row.get("version").unwrap_or("—"),
        row.get("host_name").map(|it| format!("on {it}")),
    )];
    if let Some(uptime) = row.double("uptime") {
        facts.push(ServerFact::new(
            "Uptime",
            duration(uptime),
            row.get("instance_name").map(str::to_string),
        ));
    }
    if let (Some(used), Some(max)) = (row.int("sessions"), row.int("max_sessions")) {
        facts.push(ServerFact::new(
            "Sessions",
            format!("{used} / {max}"),
            Some(row.int("active").map_or_else(
                || percent(used as f64 / max.max(1) as f64),
                |it| format!("{it} active"),
            )),
        ));
    }
    if let (Some(used), Some(max)) = (row.int("processes"), row.int("max_processes")) {
        facts.push(ServerFact::new(
            "Processes",
            format!("{used} / {max}"),
            Some(format!("{} used", percent(used as f64 / max.max(1) as f64))),
        ));
    }
    if let (Some(physical), Some(logical)) =
        (row.double("physical_reads"), row.double("logical_reads"))
        && logical > 0.0
    {
        facts.push(ServerFact::new(
            "Buffer cache hit",
            percent(1.0 - physical / logical),
            Some("since the instance started".into()),
        ));
    }
    let database: Vec<&str> = [row.get("db_name"), row.get("container")]
        .into_iter()
        .flatten()
        .filter(|it| !it.is_empty())
        .collect();
    if !database.is_empty() {
        let state: Vec<&str> =
            [row.get("role"), row.get("open_mode")].into_iter().flatten().collect();
        facts.push(ServerFact::new(
            "Database",
            database.join(" / "),
            Some(state.join(", ").to_lowercase()),
        ));
    }
    if let Some(commits) = row.get("commits") {
        facts.push(ServerFact::new(
            "Transactions",
            commits,
            row.get("rollbacks").map(|it| format!("{it} rolled back")),
        ));
    }
    ServerOverview { facts, notes: Vec::new(), measures: Vec::new() }
}

fn not_empty(text: Option<&str>) -> Option<String> {
    text.filter(|it| !it.is_empty()).map(str::to_string)
}

/// INACTIVE is idle; the rest lower-cased as Oracle says them.
pub fn activity(result: &QueryResult) -> Vec<Session> {
    ResultRow::rows(result)
        .iter()
        .map(|row| {
            let status = row.get("state").unwrap_or_default().to_lowercase();
            Session {
                id: row.get("id").unwrap_or_default().to_string(),
                user: row.get("user").map(str::to_string),
                database: row.get("database").map(str::to_string),
                client: row.get("client").map(str::to_string),
                application: not_empty(row.get("application")),
                state: Some(if status == "inactive" { "idle".into() } else { status }),
                statement: not_empty(row.get("query")),
                seconds: row.double("seconds"),
                waiting: not_empty(row.get("waiting")),
                is_own: row.bool("own"),
            }
        })
        .collect()
}

/// The two rankings merged, each statement once, by total time.
pub fn slow_queries(results: &[QueryResult]) -> Vec<SlowQuery> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for result in results {
        for row in ResultRow::rows(result) {
            let Some(id) = row.get("id") else { continue };
            if !seen.insert(id.to_string()) {
                continue;
            }
            let detail: Vec<String> = [
                row.double("cpu").map(|it| format!("CPU {}", duration(it))),
                row.get("buffer_gets").map(|it| format!("{it} buffer gets")),
            ]
            .into_iter()
            .flatten()
            .collect();
            out.push(SlowQuery {
                id: id.to_string(),
                statement: row.get("query").unwrap_or_default().to_string(),
                calls: row.int("calls").unwrap_or(0),
                total: row.double("total").unwrap_or(0.0),
                mean: row.double("mean").unwrap_or(0.0),
                rows: row.int("rows"),
                database: None,
                user: None,
                detail: (!detail.is_empty()).then(|| detail.join(", ")),
            });
        }
    }
    out.sort_by(|a, b| b.total.total_cmp(&a.total));
    out
}
