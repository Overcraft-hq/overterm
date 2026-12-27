//! Elasticsearch's and OpenSearch's Server page (Swift's `SearchOps`): the
//! cluster's health and nodes, `_tasks` as sessions, OpenSearch's Query
//! Insights as slow queries (else why there are none to read: the slow log
//! is the nodes' files), the indices by size. No Locks: a search engine
//! has none a client takes. Pure: the driver asks, these read.

use overterm_database::byte_count;
use overterm_database::console::search;
use overterm_database::monitoring::{
    MonitorGap, ServerFact, ServerOverview, Session, SessionStop, SizeEntry, Sizes, SlowQuery,
    percent,
};
use serde_json::{Map, Value};

/// `node:42` — nothing that could be a path of its own.
pub fn is_task_id(text: &str) -> bool {
    let Some((node, number)) = text.split_once(':') else { return false };
    !node.is_empty()
        && node.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit())
}

/// `indices[a,b]`'s inside, in a task's description.
fn indices(description: &str) -> Option<String> {
    let start = description.find("indices[")? + "indices[".len();
    let end = description[start..].find(']')?;
    Some(description[start..start + end].to_string())
}

/// Whether Query Insights' latency record is off, by the cluster's settings
/// (transient, persistent or the default).
pub fn insights_off(settings: Option<&Value>) -> bool {
    for level in ["transient", "persistent", "defaults"] {
        let Some(value) = settings
            .and_then(|it| it.get(level))
            .and_then(|it| it.get("search.insights.top_queries.latency.enabled"))
        else {
            continue;
        };
        let said = match value {
            Value::String(text) => text.clone(),
            Value::Bool(flag) => if *flag { "1" } else { "0" }.to_string(),
            other => other.to_string(),
        };
        return said != "true" && said != "1";
    }
    true
}

/// `_cancel`'s answer: the node's or the task's failure, when there is one.
pub fn cancel_failure(data: &[u8]) -> Option<String> {
    let object: Value = serde_json::from_slice(data).unwrap_or_default();
    for key in ["node_failures", "task_failures"] {
        let Some(first) = object.get(key).and_then(Value::as_array).and_then(|it| it.first())
        else {
            continue;
        };
        let Some(first) = first.as_object() else { continue };
        let cause = first.get("caused_by").and_then(|it| it.get("reason")).and_then(Value::as_str);
        return Some(
            cause
                .or_else(|| first.get("reason").and_then(Value::as_str))
                .map(str::to_string)
                .or_else(|| search::cell(Some(&Value::Object(first.clone()))))
                .unwrap_or_else(|| "it failed".into()),
        );
    }
    None
}

fn int(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| value.as_f64().map(|it| it as i64))
}

fn plural(count: i64, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

pub fn overview(
    product: &str,
    health: &Map<String, Value>,
    nodes: &Map<String, Value>,
) -> ServerOverview {
    let mut facts = vec![ServerFact::new(
        "Version",
        product,
        health.get("cluster_name").and_then(Value::as_str).map(str::to_string),
    )];
    if let Some(status) = health.get("status").and_then(Value::as_str) {
        facts.push(ServerFact::new(
            "Health",
            status,
            int(health.get("number_of_pending_tasks")).map(|it| plural(it, "pending task")),
        ));
    }
    if let Some(count) = int(health.get("number_of_nodes")) {
        facts.push(ServerFact::new(
            "Nodes",
            count.to_string(),
            int(health.get("number_of_data_nodes")).map(|it| format!("{it} data")),
        ));
    }
    if let Some(active) = int(health.get("active_shards")) {
        let unassigned = int(health.get("unassigned_shards")).unwrap_or(0);
        let moving = int(health.get("relocating_shards")).unwrap_or(0)
            + int(health.get("initializing_shards")).unwrap_or(0);
        let detail: Vec<String> = [
            Some(format!("{} primary", int(health.get("active_primary_shards")).unwrap_or(0))),
            (unassigned > 0).then(|| format!("{unassigned} unassigned")),
            (moving > 0).then(|| format!("{moving} moving")),
        ]
        .into_iter()
        .flatten()
        .collect();
        facts.push(ServerFact::new("Shards", format!("{active} active"), Some(detail.join(" · "))));
    }
    let all: Vec<&Value> = nodes
        .get("nodes")
        .and_then(Value::as_object)
        .map(|it| it.values().filter(|node| node.is_object()).collect())
        .unwrap_or_default();
    if !all.is_empty() {
        let many = all.len() > 1;
        let heaps: Vec<(i64, i64)> = all
            .iter()
            .filter_map(|node| {
                let memory = node.get("jvm")?.get("mem")?.as_object()?;
                let used = int(memory.get("heap_used_in_bytes"))?;
                let max = int(memory.get("heap_max_in_bytes")).filter(|it| *it > 0)?;
                Some((used, max))
            })
            .collect();
        let worst = heaps.iter().copied().reduce(|worst, it| {
            if it.0 as f64 / it.1 as f64 > worst.0 as f64 / worst.1 as f64 { it } else { worst }
        });
        if let Some((used, max)) = worst {
            facts.push(ServerFact::new(
                "Heap",
                percent(used as f64 / max as f64),
                Some(format!(
                    "{} of {}{}",
                    byte_count::binary(used),
                    byte_count::binary(max),
                    if many { " — the fullest node" } else { "" }
                )),
            ));
        }
        let busiest = all
            .iter()
            .filter_map(|node| {
                int(node.get("os").and_then(|it| it.get("cpu")).and_then(|it| it.get("percent")))
            })
            .max();
        if let Some(busiest) = busiest {
            facts.push(ServerFact::new(
                "CPU",
                format!("{busiest}%"),
                many.then(|| "the busiest node".to_string()),
            ));
        }
        let disks: Vec<&Value> = all
            .iter()
            .filter_map(|node| node.get("fs").and_then(|it| it.get("total")))
            .filter(|it| it.is_object())
            .collect();
        let total: i64 = disks.iter().filter_map(|it| int(it.get("total_in_bytes"))).sum();
        let free: i64 = disks.iter().filter_map(|it| int(it.get("available_in_bytes"))).sum();
        if total > 0 {
            facts.push(ServerFact::new(
                "Disk used",
                percent((total - free) as f64 / total as f64),
                Some(format!("{} free", byte_count::binary(free))),
            ));
        }
    }
    ServerOverview { facts, notes: Vec::new(), measures: Vec::new() }
}

/// hot_threads' headline: each busy thread's share, on its node — five at most.
pub fn hot_threads(text: &str) -> Vec<String> {
    text.split('\n')
        .filter(|it| !it.is_empty())
        .map(|it| it.trim_matches(|c| c == ' ' || c == '\t'))
        .filter(|it| it.contains("cpu usage by thread"))
        .take(5)
        .map(|it| format!("Hot thread: {it}"))
        .collect()
}

fn number_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::Number(number)) => match number.as_i64() {
            Some(n) => n.to_string(),
            None => number.as_f64().map(|it| it.to_string()).unwrap_or_default(),
        },
        _ => String::new(),
    }
}

/// `_tasks`' running tasks, whichever way grouped, longest first. The
/// listing's own task is this connection's.
pub fn tasks(answer: &Value) -> Vec<Session> {
    let mut found: Vec<(String, &Map<String, Value>)> = Vec::new();
    match (answer.get("tasks"), answer.get("nodes")) {
        (Some(Value::Array(list)), _) => {
            for task in list.iter().filter_map(Value::as_object) {
                let node = task.get("node").and_then(Value::as_str).unwrap_or_default();
                found.push((format!("{node}:{}", number_text(task.get("id"))), task));
            }
        }
        (Some(Value::Object(by_id)), _) => {
            for (id, task) in by_id {
                if let Some(task) = task.as_object() {
                    found.push((id.clone(), task));
                }
            }
        }
        (_, Some(Value::Object(nodes))) => {
            for node in nodes.values() {
                for (id, task) in node.get("tasks").and_then(Value::as_object).into_iter().flatten()
                {
                    if let Some(task) = task.as_object() {
                        found.push((id.clone(), task));
                    }
                }
            }
        }
        _ => {}
    }
    let mut sessions: Vec<Session> = found
        .into_iter()
        .map(|(id, task)| {
            let action = task.get("action").and_then(Value::as_str).unwrap_or_default();
            let description = task.get("description").and_then(Value::as_str).unwrap_or_default();
            let index = indices(description);
            let state = if task.get("cancelled").and_then(Value::as_bool) == Some(true) {
                "cancelling"
            } else if task.get("cancellable").and_then(Value::as_bool) == Some(false) {
                "running (can't cancel)"
            } else {
                "running"
            };
            let statement: Vec<&str> =
                [action, description].into_iter().filter(|it| !it.is_empty()).collect();
            Session {
                id,
                user: None,
                database: index,
                client: task.get("node").and_then(Value::as_str).map(str::to_string),
                application: task
                    .get("headers")
                    .and_then(|it| it.get("X-Opaque-Id"))
                    .and_then(Value::as_str)
                    .map(str::to_string),
                state: Some(state.into()),
                statement: Some(statement.join(" ")),
                seconds: task
                    .get("running_time_in_nanos")
                    .and_then(Value::as_f64)
                    .map(|it| it / 1e9),
                waiting: None,
                is_own: action.starts_with("cluster:monitor/tasks/lists"),
            }
        })
        .collect();
    sessions.sort_by(|a, b| b.seconds.unwrap_or(0.0).total_cmp(&a.seconds.unwrap_or(0.0)));
    sessions
}

/// OpenSearch Query Insights' top queries by latency.
pub fn top_queries(data: &[u8]) -> Vec<SlowQuery> {
    let object: Value = serde_json::from_slice(data).unwrap_or_default();
    object
        .get("top_queries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|it| it.is_object())
        .enumerate()
        .map(|(index, entry)| {
            let measurement = entry.get("measurements").and_then(|it| it.get("latency"));
            let number = measurement
                .and_then(|it| it.get("number"))
                .or_else(|| entry.get("latency"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let count = int(measurement.and_then(|it| it.get("count"))).unwrap_or(1).max(1);
            let averaged =
                measurement.and_then(|it| it.get("aggregationType")).and_then(Value::as_str)
                    == Some("AVERAGE");
            let total = (if averaged { number * count as f64 } else { number }) / 1000.0;
            let indices: Vec<&str> = entry
                .get("indices")
                .and_then(Value::as_array)
                .map(|it| it.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let indices = indices.join(",");
            let source = search::cell(entry.get("source")).unwrap_or_default();
            SlowQuery {
                id: entry
                    .get("id")
                    .and_then(Value::as_str)
                    .map_or_else(|| index.to_string(), str::to_string),
                statement: format!("{indices} {source}")
                    .trim_matches(|c| c == ' ' || c == '\t')
                    .to_string(),
                calls: count,
                total,
                mean: total / count as f64,
                rows: None,
                database: (!indices.is_empty()).then_some(indices),
                user: None,
                detail: None,
            }
        })
        .collect()
}

/// What turns OpenSearch's Query Insights latency record on.
pub fn insights_gap() -> MonitorGap {
    MonitorGap {
        reason: "OpenSearch's Query Insights is installed but keeps no top queries: its latency record is off. Turn it on:".into(),
        fix: Some(r#"PUT /_cluster/settings {"persistent": {"search.insights.top_queries.latency.enabled": true}}"#.into()),
    }
}

/// Why there is no slow query to list: the slow log is the nodes' files —
/// and each index's thresholds now, with the line that sets them.
pub fn slowlog_gap(settings: &Map<String, Value>, title: &str, opensearch: bool) -> MonitorGap {
    let mut indices: Vec<&String> = settings.keys().collect();
    indices.sort();
    let mut set = Vec::new();
    for index in indices.into_iter().filter(|it| !search::is_hidden(it)) {
        let Some(flat) =
            settings.get(index).and_then(|it| it.get("settings")).and_then(Value::as_object)
        else {
            continue;
        };
        let mut keys: Vec<&String> = flat.keys().collect();
        keys.sort();
        let thresholds: Vec<String> = keys
            .into_iter()
            .filter_map(|key| {
                let value = flat.get(key)?.as_str().filter(|it| *it != "-1")?;
                Some(format!("{} {value}", key.replace("index.search.slowlog.threshold.", "")))
            })
            .collect();
        if !thresholds.is_empty() {
            set.push(format!("{index}: {}", thresholds.join(", ")));
        }
    }
    let now = if set.is_empty() {
        "No index has a threshold set.".to_string()
    } else {
        format!(
            "Thresholds set: {}{}.",
            set.iter().take(10).cloned().collect::<Vec<_>>().join("; "),
            if set.len() > 10 { "; …" } else { "" }
        )
    };
    let insights = if opensearch {
        " OpenSearch's Query Insights plugin, where installed, keeps the slowest searches readable — it isn't here."
    } else {
        ""
    };
    MonitorGap {
        reason: format!("{title} writes its search slow log to each node's log files, which its API doesn't read back.{insights} {now} Set a threshold per index:"),
        fix: Some(r#"PUT /<index>/_settings {"index.search.slowlog.threshold.query.warn": "1s", "index.search.slowlog.threshold.query.info": "500ms"}"#.into()),
    }
}

/// `_cat/indices`' rows, the hidden ones left out, the 50 largest listed.
pub fn sizes(rows: &[Map<String, Value>]) -> Sizes {
    let number = |value: Option<&Value>| {
        match value {
            Some(Value::String(text)) => text.parse::<i64>().ok(),
            Some(Value::Number(number)) => {
                number.as_i64().or_else(|| number.as_f64().map(|it| it as i64))
            }
            _ => None,
        }
        .unwrap_or(0)
    };
    let text = |row: &Map<String, Value>, key: &str| {
        row.get(key).and_then(Value::as_str).map(str::to_string)
    };
    let visible: Vec<&Map<String, Value>> = rows
        .iter()
        .filter(|row| !search::is_hidden(row.get("index").and_then(Value::as_str).unwrap_or(".")))
        .collect();
    let tables = visible
        .iter()
        .take(50)
        .filter_map(|row| {
            let name = text(row, "index")?;
            let docs = number(row.get("docs.count"));
            let shards = format!(
                "{} pri/{} rep",
                text(row, "pri").unwrap_or_else(|| "?".into()),
                text(row, "rep").unwrap_or_else(|| "?".into())
            );
            let closed = text(row, "status").as_deref() == Some("close");
            Some(SizeEntry {
                name,
                schema: None,
                bytes: number(row.get("store.size")),
                detail: Some(if closed {
                    "closed".into()
                } else {
                    format!(
                        "{} · {} · {shards}",
                        plural(docs, "doc"),
                        text(row, "health").unwrap_or_default()
                    )
                }),
                unit: None,
            })
        })
        .collect();
    let total: i64 = visible.iter().map(|row| number(row.get("store.size"))).sum();
    Sizes {
        tables,
        notes: vec![format!(
            "{} indices, {} in all, replicas included{}.",
            visible.len(),
            byte_count::binary(total),
            if visible.len() > 50 { " — the 50 largest listed" } else { "" }
        )],
        ..Sizes::default()
    }
}

/// A task is cancelled where it is cancellable; the node ends it.
pub fn session_stops(session: &Session) -> Vec<SessionStop> {
    vec![SessionStop {
        terminate: false,
        menu: "Cancel Task…".into(),
        title: format!("Cancel task {}?", session.id),
        command: format!("POST /_tasks/{}/_cancel", session.id),
        effect: format!(
            "{}\n\nThe task stops where it can; what it already wrote stays.",
            SessionStop::said(session)
        ),
        button: "Cancel Task".into(),
    }]
}
