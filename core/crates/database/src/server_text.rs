//! The Server page's reads as an agent reads them (Swift's `ServerText`):
//! Markdown tables, every statement on one line and cut, its password
//! literals masked. Reads only — nothing here cancels a session — and never a
//! password or its hash (none is read).

use crate::connection::Kind;
use crate::export::{self, Format};
use crate::monitoring::{
    LockWait, MonitorGap, ServerOverview, Session, Sizes, SlowQuery, duration, statement,
};

/// A statement's characters at most, in a row.
pub const STATEMENT_LIMIT: usize = 300;

/// Whether a kind has a Server page (Swift's `.monitoring` feature: its
/// driver's parts aren't empty).
pub fn has_page(kind: Kind) -> bool {
    !matches!(
        kind,
        Kind::Prometheus
            | Kind::Loki
            | Kind::Tempo
            | Kind::KafkaConnect
            | Kind::Ksqldb
            | Kind::S3
            | Kind::Gcs
    )
}

/// Why `tool` reads nothing on `kind`: the kinds it reads, named.
pub fn no_page(kind: Kind, tool: &str) -> String {
    let kinds: Vec<&str> =
        Kind::ALL.iter().filter(|it| has_page(**it)).map(|it| it.title()).collect();
    format!("{} has no server page here — {tool} reads {}.", kind.title(), kinds.join(", "))
}

fn table(columns: &[&str], rows: &[Vec<Option<String>>]) -> String {
    let columns: Vec<String> = columns.iter().map(|it| (*it).to_owned()).collect();
    export::text(Format::Markdown, &columns, rows, "table_name", true, None)
}

/// A part the engine can't give, and the line that turns it on.
pub fn gap(gap: &MonitorGap) -> String {
    match &gap.fix {
        Some(fix) => format!("{}\nTo turn it on: {fix}", gap.reason),
        None => gap.reason.clone(),
    }
}

pub fn overview(overview: &ServerOverview) -> String {
    let rows: Vec<Vec<Option<String>>> = overview
        .facts
        .iter()
        .map(|it| vec![Some(it.title.clone()), Some(it.value.clone()), it.detail.clone()])
        .collect();
    let notes: String = overview.notes.iter().map(|it| format!("\n{it}")).collect();
    table(&["", "value", "detail"], &rows) + &notes
}

pub fn sizes(sizes: &Sizes, limit: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (title, entries) in [
        ("Databases", &sizes.databases),
        ("Biggest tables", &sizes.tables),
        ("Biggest indexes", &sizes.indexes),
    ] {
        if entries.is_empty() {
            continue;
        }
        let rows: Vec<Vec<Option<String>>> = entries
            .iter()
            .take(limit)
            .map(|entry| {
                let name = match &entry.schema {
                    Some(schema) => format!("{schema}.{}", entry.name),
                    None => entry.name.clone(),
                };
                vec![Some(name), Some(entry.size()), entry.detail.clone()]
            })
            .collect();
        parts.push(format!("{title}:\n{}", table(&["name", "size", "detail"], &rows)));
    }
    parts.extend(sizes.notes.iter().cloned());
    parts.join("\n\n")
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// `sessions` of `total`, the idle left out by the caller unless asked.
pub fn activity(sessions: &[Session], total: usize, limit: usize) -> String {
    if sessions.is_empty() {
        return format!(
            "Nothing running: {total} session{}, all idle (“idle”: true lists them).",
            plural(total)
        );
    }
    let rows: Vec<Vec<Option<String>>> = sessions
        .iter()
        .take(limit)
        .map(|session| {
            let own = if session.is_own { " (this connection)" } else { "" };
            vec![
                Some(format!("{}{own}", session.id)),
                session.user.clone(),
                session.database.clone(),
                session.client.clone(),
                session.state.clone(),
                session.seconds.map(duration),
                session.waiting.clone(),
                Some(statement(session.statement.as_deref(), STATEMENT_LIMIT)),
            ]
        })
        .collect();
    let more = if sessions.len() > limit {
        format!("\n… {} more.", sessions.len() - limit)
    } else {
        String::new()
    };
    let columns =
        ["session", "user", "database", "client", "state", "for", "waits on", "statement"];
    format!("{}\n{} of {total} sessions.{more}", table(&columns, &rows), sessions.len())
}

/// Costliest first: by total time, or by mean.
pub fn slow_queries(queries: &[SlowQuery], by_mean: bool, limit: usize) -> String {
    if queries.is_empty() {
        return "No statements recorded yet.".into();
    }
    let mut sorted: Vec<&SlowQuery> = queries.iter().collect();
    // Swift's `sorted` is stable as Rust's is: ties keep the record's order.
    if by_mean {
        sorted.sort_by(|a, b| b.mean.total_cmp(&a.mean));
    } else {
        sorted.sort_by(|a, b| b.total.total_cmp(&a.total));
    }
    // What else the record says (BigQuery's bytes and slots), when it says it.
    let detail = sorted.iter().any(|it| it.detail.is_some());
    let rows: Vec<Vec<Option<String>>> = sorted
        .iter()
        .take(limit)
        .map(|query| {
            let mut row = vec![
                Some(query.calls.to_string()),
                Some(duration(query.total)),
                Some(duration(query.mean)),
                query.rows.map(|it| it.to_string()),
                query.database.clone(),
            ];
            if detail {
                row.push(query.detail.clone());
            }
            row.push(Some(statement(Some(&query.statement), STATEMENT_LIMIT)));
            row
        })
        .collect();
    let mut columns = vec!["calls", "total", "mean", "rows", "database"];
    if detail {
        columns.push("cost");
    }
    columns.push("statement");
    format!(
        "{}\nBy {} time; {} of {}.",
        table(&columns, &rows),
        if by_mean { "mean" } else { "total" },
        limit.min(sorted.len()),
        sorted.len()
    )
}

pub fn locks(waits: &[LockWait]) -> String {
    if waits.is_empty() {
        return "Nobody is waiting on a lock.".into();
    }
    let who = |id: &str, user: &Option<String>| match user {
        Some(user) => format!("{id} ({user})"),
        None => id.to_owned(),
    };
    let rows: Vec<Vec<Option<String>>> = waits
        .iter()
        .map(|wait| {
            vec![
                Some(who(&wait.waiting, &wait.waiting_user)),
                Some(who(&wait.blocking, &wait.blocking_user)),
                wait.lock.clone(),
                wait.seconds.map(duration),
                Some(statement(wait.waiting_statement.as_deref(), STATEMENT_LIMIT)),
                Some(statement(wait.blocking_statement.as_deref(), STATEMENT_LIMIT)),
            ]
        })
        .collect();
    table(
        &["waiting", "blocked by", "lock", "for", "waiting statement", "blocking statement"],
        &rows,
    )
}
