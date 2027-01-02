//! BigQuery's Server page (Swift's `BigQueryOps`). BigQuery has no server:
//! the page is the project's jobs — running and pending ones from the REST
//! API's `jobs.list` (free), the costliest of the last week and the storage
//! from the region's INFORMATION_SCHEMA (queries, billed as any — read only
//! when their tab opens). Pure: the driver asks, these read.

use std::collections::{HashMap, HashSet};

use overterm_database::byte_count;
use overterm_database::monitoring::{
    MonitorGap, ResultRow, ServerFact, ServerOverview, Session, SessionStop, SlowQuery, duration,
};
use overterm_database::result::QueryResult;
use serde_json::{Map, Value};

/// `` `region-us` ``, `` `region-europe-west1` `` — the connection's location,
/// US when it names none (`true`: assumed, and said).
pub fn region(location: &str) -> (String, bool) {
    let safe: String = location
        .trim_matches(|c| c == ' ' || c == '\t')
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphabetic() || c.is_numeric() || *c == '-')
        .collect();
    if safe.is_empty() { ("`region-us`".into(), true) } else { (format!("`region-{safe}`"), false) }
}

/// A job id: letters, digits, `_`, `-` (Google's rule).
pub fn is_job_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 1024
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// jobs.list's jobs as sessions — the job id, who, the query or what the job
/// does, how long: running since it started, pending since made — longest
/// first; and each job's location, for its cancel. `now` in seconds since 1970.
pub fn jobs(
    answer: &Map<String, Value>,
    now: f64,
    own: &HashSet<String>,
) -> (Vec<Session>, HashMap<String, String>) {
    let mut out = Vec::new();
    let mut locations = HashMap::new();
    let empty = Map::new();
    for job in answer.get("jobs").and_then(Value::as_array).into_iter().flatten() {
        let Some(job) = job.as_object() else { continue };
        let reference = job.get("jobReference").and_then(Value::as_object).unwrap_or(&empty);
        let Some(id) = reference.get("jobId").and_then(Value::as_str) else { continue };
        let location = reference.get("location").and_then(Value::as_str);
        if let Some(location) = location {
            locations.insert(id.to_string(), location.to_string());
        }
        let state = job
            .get("state")
            .and_then(Value::as_str)
            .or_else(|| job.get("status").and_then(|it| it.get("state")).and_then(Value::as_str))
            .unwrap_or_default()
            .to_lowercase();
        let configuration = job.get("configuration").and_then(Value::as_object).unwrap_or(&empty);
        let statistics = job.get("statistics").and_then(Value::as_object).unwrap_or(&empty);
        let millis = |key: &str| match statistics.get(key) {
            Some(Value::String(text)) => text.parse::<f64>().ok(),
            Some(Value::Number(number)) => number.as_f64(),
            _ => None,
        };
        let since = if state == "pending" {
            millis("creationTime")
        } else {
            millis("startTime").or_else(|| millis("creationTime"))
        };
        let kind = configuration.get("jobType").and_then(Value::as_str);
        let statement = match configuration.get("query").and_then(Value::as_object) {
            Some(query) => query.get("query").and_then(Value::as_str).map(str::to_string),
            None => kind.map(str::to_string),
        };
        out.push(Session {
            id: id.to_string(),
            user: job.get("user_email").and_then(Value::as_str).map(str::to_string),
            database: location.map(str::to_string),
            client: None,
            application: kind.map(|it| format!("{} job", it.to_lowercase())),
            state: Some(state),
            statement,
            seconds: since.map(|it| (now - it / 1000.0).max(0.0)),
            waiting: None,
            is_own: own.contains(id),
        });
    }
    out.sort_by(|a, b| b.seconds.unwrap_or(0.0).total_cmp(&a.seconds.unwrap_or(0.0)));
    (out, locations)
}

pub fn overview(
    project: &str,
    location: &str,
    datasets: Option<usize>,
    jobs: &[Session],
    everyone: bool,
) -> ServerOverview {
    let count = |state: &str| jobs.iter().filter(|it| it.state.as_deref() == Some(state)).count();
    let mut facts = vec![
        ServerFact::new("Project", project, None),
        ServerFact::new(
            "Location",
            if location.is_empty() { "US" } else { location },
            location.is_empty().then(|| "assumed — the connection names none".to_string()),
        ),
        ServerFact::new(
            "Running",
            count("running").to_string(),
            Some(if everyone { "jobs, everyone's" } else { "jobs, this account's own" }.into()),
        ),
        ServerFact::new(
            "Pending",
            count("pending").to_string(),
            Some("jobs waiting for slots".into()),
        ),
    ];
    if let Some(datasets) = datasets {
        facts.push(ServerFact::new("Datasets", datasets.to_string(), None));
    }
    let mut notes = vec!["BigQuery has no server: this is the project's jobs. Slow Queries and Sizes read INFORMATION_SCHEMA — queries, billed like any (10 MB at least) — only when their tab opens and on Refresh.".to_string()];
    if !everyone {
        notes.push("Only this account's jobs: everyone's need bigquery.jobs.listAll (BigQuery Resource Viewer on the project).".into());
    }
    ServerOverview { facts, notes, measures: Vec::new() }
}

/// The last seven days' finished queries, grouped by their text with
/// literals taken out, costliest by slot time; a script's children only.
pub fn slow_sql(region: &str) -> String {
    format!(
        "SELECT COALESCE(query_info.query_hashes.normalized_literals, TO_HEX(MD5(query))) AS id, ANY_VALUE(query) AS query,
  ANY_VALUE(user_email) AS user, COUNT(*) AS calls,
  SUM(TIMESTAMP_DIFF(end_time, start_time, MILLISECOND)) / 1000 AS total,
  AVG(TIMESTAMP_DIFF(end_time, start_time, MILLISECOND)) / 1000 AS mean,
  SUM(total_slot_ms) / 1000 AS slot_seconds, SUM(total_bytes_processed) AS bytes, SUM(total_bytes_billed) AS billed
FROM {region}.INFORMATION_SCHEMA.JOBS_BY_PROJECT
WHERE creation_time > TIMESTAMP_SUB(CURRENT_TIMESTAMP(), INTERVAL 7 DAY) AND job_type = 'QUERY' AND state = 'DONE'
  AND statement_type != 'SCRIPT' AND end_time IS NOT NULL
GROUP BY id ORDER BY SUM(total_slot_ms) DESC LIMIT 200"
    )
}

/// Why the jobs' record couldn't be read, and what would let it be.
pub fn jobs_gap(message: &str, region: &str, assumed: bool) -> MonitorGap {
    if message.to_lowercase().contains("access denied") || message.contains("permission") {
        return MonitorGap {
            reason: format!(
                "{region}.INFORMATION_SCHEMA.JOBS_BY_PROJECT is the project's record of its jobs; this account may not read it: {message}"
            ),
            fix: Some(
                "roles/bigquery.resourceViewer on the project (bigquery.jobs.listAll)".into(),
            ),
        };
    }
    MonitorGap {
        reason: format!("{region}.INFORMATION_SCHEMA.JOBS_BY_PROJECT couldn't be read: {message}"),
        fix: assumed.then(|| {
            "the connection's Location (US, EU, us-central1…) — where its jobs run".into()
        }),
    }
}

pub fn dataset_sizes_sql(region: &str) -> String {
    format!(
        "SELECT table_schema AS name, SUM(total_logical_bytes) AS bytes, CONCAT(CAST(COUNT(*) AS STRING), ' tables') AS detail
FROM {region}.INFORMATION_SCHEMA.TABLE_STORAGE WHERE NOT deleted GROUP BY table_schema ORDER BY bytes DESC"
    )
}

pub fn table_sizes_sql(region: &str) -> String {
    format!(
        "SELECT table_schema AS schema, table_name AS name, total_logical_bytes AS bytes,
  CONCAT('rows ', CAST(total_rows AS STRING), ', ', CAST(ROUND(total_physical_bytes / 1048576) AS STRING), ' MiB physical') AS detail
FROM {region}.INFORMATION_SCHEMA.TABLE_STORAGE WHERE NOT deleted ORDER BY total_logical_bytes DESC LIMIT 50"
    )
}

/// What Sizes says beside its lists.
pub fn sizes_note(region: &str, assumed: bool) -> String {
    format!(
        "Logical bytes, from {region}.INFORMATION_SCHEMA.TABLE_STORAGE{}. Datasets are “databases” here; BigQuery has no indexes.",
        if assumed { " (the connection names no location: US assumed)" } else { "" }
    )
}

/// Why Sizes couldn't be read, and what would let it be.
pub fn sizes_gap(message: &str, region: &str, assumed: bool) -> MonitorGap {
    MonitorGap {
        reason: format!("{region}.INFORMATION_SCHEMA.TABLE_STORAGE couldn't be read: {message}"),
        fix: Some(
            if assumed {
                "the connection's Location (US, EU, us-central1…) — where its datasets are"
            } else {
                "bigquery.tables.list on the project (BigQuery Metadata Viewer)"
            }
            .into(),
        ),
    }
}

pub fn slow_queries(result: &QueryResult) -> Vec<SlowQuery> {
    ResultRow::rows(result)
        .iter()
        .filter_map(|row| {
            let id = row.get("id")?;
            let detail: Vec<String> = [
                row.int("bytes").map(|it| format!("{} processed", byte_count::binary(it))),
                row.double("slot_seconds").map(|it| format!("{} of slots", duration(it))),
            ]
            .into_iter()
            .flatten()
            .collect();
            Some(SlowQuery {
                id: id.to_string(),
                statement: row.get("query").unwrap_or_default().to_string(),
                calls: row.int("calls").unwrap_or(0),
                total: row.double("total").unwrap_or(0.0),
                mean: row.double("mean").unwrap_or(0.0),
                rows: None,
                database: None,
                user: row.get("user").map(str::to_string),
                detail: (!detail.is_empty()).then(|| detail.join(", ")),
            })
        })
        .collect()
}

/// `jobs.cancel` alone: there is no session to end.
pub fn session_stops(session: &Session) -> Vec<SessionStop> {
    if !is_job_id(&session.id) {
        return Vec::new();
    }
    vec![SessionStop {
        terminate: false,
        menu: "Cancel Job…".into(),
        title: format!("Cancel job {}?", session.id),
        command: format!("POST …/jobs/{}/cancel (jobs.cancel)", session.id),
        effect: format!(
            "{}\n\nBigQuery stops it as soon as it can; a job may still finish first. A cancelled query's bytes already processed are billed; a script's statements that finished stay done.",
            SessionStop::said(session)
        ),
        button: "Cancel Job".into(),
    }]
}
