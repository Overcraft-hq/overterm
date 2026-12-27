//! InfluxDB's Server page, by version (Swift's `InfluxOps`). 1.x: `SHOW
//! DIAGNOSTICS`, `SHOW STATS` (shards' disk bytes), `SHOW QUERIES`; 2.x:
//! `/health`, `/metrics`' headline numbers, the buckets with their retention
//! and disk; 3.x: its health — it lists no queries or storage over HTTP.
//! Pure: the driver asks, these read.

use std::collections::{BTreeMap, HashMap};

use overterm_database::byte_count;
use overterm_database::console::influx::Series;
use overterm_database::monitoring::{
    ServerFact, ServerOverview, Session, SessionStop, SizeEntry, Sizes, duration, statement,
};
use serde_json::{Map, Value};

/// A series' first row by column; a null left out.
pub fn fields(series: &Series) -> HashMap<String, String> {
    let Some(row) = series.values.first() else { return HashMap::new() };
    series
        .columns
        .iter()
        .zip(row)
        .filter_map(|(column, value)| Some((column.clone(), value.clone()?)))
        .collect()
}

/// Go's duration text: `1h2m3.5s`, `150ms`, `12µs`; `None` for what isn't one.
pub fn go_duration(text: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut number = String::new();
    let mut unit = String::new();
    let mut any = false;
    let mut flush = |number: &mut String, unit: &mut String| -> bool {
        if number.is_empty() {
            return unit.is_empty();
        }
        let Ok(value) = number.parse::<f64>() else { return false };
        let scale = match unit.as_str() {
            "h" => 3600.0,
            "m" => 60.0,
            "s" => 1.0,
            "ms" => 0.001,
            "us" | "µs" | "μs" => 0.000_001,
            "ns" => 0.000_000_001,
            _ => return false,
        };
        total += value * scale;
        any = true;
        number.clear();
        unit.clear();
        true
    };
    for c in text.trim_matches(|c| c == ' ' || c == '\t').chars() {
        if c.is_numeric() || c == '.' {
            if !unit.is_empty() && !flush(&mut number, &mut unit) {
                return None;
            }
            number.push(c);
        } else {
            unit.push(c);
        }
    }
    if !flush(&mut number, &mut unit) || !any {
        return None;
    }
    Some(total)
}

fn named<'a>(series: &'a [Series], name: &str) -> impl Iterator<Item = &'a Series> {
    series.iter().filter(move |it| it.name == name)
}

fn first_fields(series: &[Series], name: &str) -> HashMap<String, String> {
    named(series, name).next().map(fields).unwrap_or_default()
}

pub fn overview1(diagnostics: &[Series], stats: &[Series]) -> ServerOverview {
    let mut facts = Vec::new();
    let build = first_fields(diagnostics, "build");
    let system = first_fields(diagnostics, "system");
    facts.push(ServerFact::new(
        "InfluxDB",
        build.get("Version").map_or("1.x", String::as_str),
        build.get("Commit").map(|it| format!("commit {}", it.chars().take(8).collect::<String>())),
    ));
    if let Some(uptime) = system.get("uptime") {
        facts.push(ServerFact::new(
            "Up",
            go_duration(uptime).map_or_else(|| uptime.clone(), duration),
            None,
        ));
    }
    let databases: Vec<&Series> = named(stats, "database").collect();
    if !databases.is_empty() {
        let series: i64 = databases
            .iter()
            .filter_map(|it| fields(it).get("numSeries").and_then(|it| it.parse::<i64>().ok()))
            .sum();
        facts.push(ServerFact::new(
            "Databases",
            databases.len().to_string(),
            Some(format!("{series} series")),
        ));
    }
    let runtime = first_fields(stats, "runtime");
    if let Some(heap) = runtime.get("HeapInUse").and_then(|it| it.parse::<i64>().ok()) {
        facts.push(ServerFact::new(
            "Heap in use",
            byte_count::binary(heap),
            runtime.get("NumGoroutine").map(|it| format!("{it} goroutines")),
        ));
    }
    let queries = first_fields(stats, "queryExecutor");
    if let Some(active) = queries.get("queriesActive") {
        facts.push(ServerFact::new(
            "Queries running",
            active.clone(),
            queries.get("queriesExecuted").map(|it| format!("{it} run since start")),
        ));
    }
    let http = first_fields(stats, "httpd");
    if let Some(written) = http.get("pointsWrittenOK") {
        facts.push(ServerFact::new(
            "Points written",
            written.clone(),
            http.get("writeReq").map(|it| format!("in {it} writes")),
        ));
    }
    let disk: i64 = named(stats, "shard")
        .filter_map(|it| fields(it).get("diskBytes").and_then(|it| it.parse::<i64>().ok()))
        .sum();
    if disk > 0 {
        facts.push(ServerFact::new("Shards on disk", byte_count::binary(disk), None));
    }
    ServerOverview { facts, notes: Vec::new(), measures: Vec::new() }
}

/// One sample of Prometheus' text: its name, labels and value.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub name: String,
    pub labels: BTreeMap<String, String>,
    pub value: f64,
}

/// Prometheus' text format, as far as InfluxDB's `/metrics` needs.
pub fn metrics(text: &str) -> Vec<Sample> {
    text.split(|c| {
        matches!(c, '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    })
    .filter(|line| !line.is_empty() && !line.starts_with('#'))
    .filter_map(|line| {
        let space = line.rfind(' ')?;
        let head = &line[..space];
        let value: f64 = line[space + 1..].trim_matches(|c| c == ' ' || c == '\t').parse().ok()?;
        let (Some(brace), true) = (head.find('{'), head.ends_with('}')) else {
            return Some(Sample { name: head.to_string(), labels: BTreeMap::new(), value });
        };
        let inside = &head[brace + 1..head.len() - 1];
        let mut labels = BTreeMap::new();
        // `a="x",b="y"` — values don't hold `",` in what is read here.
        for pair in inside.split("\",") {
            let parts: Vec<&str> = pair.splitn(2, '=').filter(|it| !it.is_empty()).collect();
            if parts.len() != 2 {
                continue;
            }
            labels.insert(
                parts[0].trim_matches(|c| c == ',' || c == ' ').to_string(),
                parts[1].trim_matches('"').to_string(),
            );
        }
        Some(Sample { name: head[..brace].to_string(), labels, value })
    })
    .collect()
}

pub fn overview2(health: &Map<String, Value>, metrics: &[Sample]) -> ServerOverview {
    let sum = |name: &str| {
        let found: Vec<f64> =
            metrics.iter().filter(|it| it.name == name).map(|it| it.value).collect();
        (!found.is_empty()).then(|| found.iter().sum::<f64>())
    };
    let text = |name: &str| health.get(name).and_then(Value::as_str);
    let mut facts = vec![ServerFact::new(
        "InfluxDB",
        text("version").unwrap_or("2.x"),
        text("status").map(|it| format!("health {it}")),
    )];
    if let Some(uptime) = sum("influxdb_uptime_seconds") {
        facts.push(ServerFact::new("Up", duration(uptime), None));
    }
    if let Some(buckets) = sum("influxdb_buckets_total") {
        facts.push(ServerFact::new(
            "Buckets",
            (buckets as i64).to_string(),
            sum("influxdb_organizations_total").map(|it| format!("{} organizations", it as i64)),
        ));
    }
    if let Some(users) = sum("influxdb_users_total") {
        facts.push(ServerFact::new(
            "Users",
            (users as i64).to_string(),
            sum("influxdb_tokens_total").map(|it| format!("{} tokens", it as i64)),
        ));
    }
    if let Some(disk) = sum("storage_shard_disk_size") {
        facts.push(ServerFact::new("Shards on disk", byte_count::binary(disk as i64), None));
    }
    if let Some(memory) = sum("go_memstats_alloc_bytes") {
        facts.push(ServerFact::new(
            "Memory",
            byte_count::binary(memory as i64),
            Some("Go heap allocated".into()),
        ));
    }
    if let Some(running) = sum("qc_executing_active") {
        facts.push(ServerFact::new(
            "Queries running",
            (running as i64).to_string(),
            sum("qc_queueing_active").map(|it| format!("{} queued", it as i64)),
        ));
    }
    let mut notes = Vec::new();
    if let Some(message) = text("message")
        && text("status") != Some("pass")
    {
        notes.push(message.to_string());
    }
    ServerOverview { facts, notes, measures: Vec::new() }
}

/// `SHOW QUERIES`' rows — qid, query, database, duration, status — as
/// sessions; its own read marked.
pub fn queries(series: &[Series]) -> Vec<Session> {
    series
        .iter()
        .flat_map(|it| {
            it.values.iter().filter_map(|row| {
                let fields: HashMap<&str, &str> = it
                    .columns
                    .iter()
                    .zip(row)
                    .filter_map(|(column, value)| Some((column.as_str(), value.as_deref()?)))
                    .collect();
                let id = fields.get("qid")?;
                let query = fields.get("query").copied();
                Some(Session {
                    id: id.to_string(),
                    database: fields
                        .get("database")
                        .filter(|it| !it.is_empty())
                        .map(|it| it.to_string()),
                    state: Some(fields.get("status").copied().unwrap_or("running").to_string()),
                    statement: query.map(str::to_string),
                    seconds: fields.get("duration").and_then(|it| go_duration(it)),
                    is_own: query.is_some_and(|it| {
                        it.trim_matches(|c| c == ' ' || c == '\t').to_uppercase() == "SHOW QUERIES"
                    }),
                    ..Session::default()
                })
            })
        })
        .collect()
}

/// `SHOW STATS FOR 'shard'`: disk bytes by database, and by retention policy.
pub fn shard_sizes(series: &[Series]) -> Sizes {
    let mut databases: HashMap<String, i64> = HashMap::new();
    let mut policies: HashMap<(String, String), (i64, i64)> = HashMap::new();
    for shard in named(series, "shard") {
        let bytes =
            fields(shard).get("diskBytes").and_then(|it| it.parse::<i64>().ok()).unwrap_or(0);
        let database = shard.tags.get("database").cloned().unwrap_or_else(|| "?".into());
        let policy = shard.tags.get("retentionPolicy").cloned().unwrap_or_else(|| "?".into());
        *databases.entry(database.clone()).or_default() += bytes;
        let sum = policies.entry((database, policy)).or_default();
        sum.0 += bytes;
        sum.1 += 1;
    }
    let mut sizes = Sizes {
        databases: databases
            .into_iter()
            .map(|(name, bytes)| SizeEntry { name, bytes, ..SizeEntry::default() })
            .collect(),
        tables: policies
            .into_iter()
            .map(|((database, policy), (bytes, shards))| SizeEntry {
                name: policy,
                schema: Some(database),
                bytes,
                detail: Some(format!(
                    "retention policy · {shards} shard{}",
                    if shards == 1 { "" } else { "s" }
                )),
                unit: None,
            })
            .collect(),
        ..Sizes::default()
    };
    // Biggest first; equal ones by name, where Swift leaves a dictionary's order.
    sizes.databases.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    sizes.tables.sort_by(|a, b| {
        b.bytes.cmp(&a.bytes).then_with(|| (&a.schema, &a.name).cmp(&(&b.schema, &b.name)))
    });
    sizes
}

/// Buckets with their retention, and their shards' bytes from `/metrics`.
pub fn bucket_sizes(buckets: &[Map<String, Value>], metrics: Option<&[Sample]>) -> Sizes {
    let mut bytes: HashMap<&str, i64> = HashMap::new();
    for sample in
        metrics.unwrap_or_default().iter().filter(|it| it.name == "storage_shard_disk_size")
    {
        if let Some(bucket) = sample.labels.get("bucket") {
            *bytes.entry(bucket).or_default() += sample.value as i64;
        }
    }
    let mut databases: Vec<SizeEntry> = buckets
        .iter()
        .filter_map(|bucket| {
            let name = bucket.get("name")?.as_str()?;
            let every = bucket
                .get("retentionRules")
                .and_then(Value::as_array)
                .and_then(|it| it.first())
                .and_then(|it| it.get("everySeconds"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let retention = if every > 0.0 {
                format!("retention {}", duration(every))
            } else {
                "kept forever".into()
            };
            let system = if bucket.get("type").and_then(Value::as_str) == Some("system") {
                " · InfluxDB's own"
            } else {
                ""
            };
            let id = bucket.get("id").and_then(Value::as_str).unwrap_or_default();
            Some(SizeEntry {
                name: name.to_string(),
                schema: None,
                bytes: bytes.get(id).copied().unwrap_or(0),
                detail: Some(format!("{retention}{system}")),
                unit: None,
            })
        })
        .collect();
    databases.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    let mut sizes = Sizes { databases, ..Sizes::default() };
    if metrics.is_none() {
        sizes.notes.push("No bytes: /metrics didn't answer.".into());
    }
    sizes
}

/// KILL QUERY: 1.x's only stop.
pub fn session_stops(session: &Session) -> Vec<SessionStop> {
    let said: Vec<String> =
        [session.database.clone(), Some(statement(session.statement.as_deref(), 400))]
            .into_iter()
            .flatten()
            .collect();
    vec![SessionStop {
        terminate: false,
        menu: "Kill Query…".into(),
        title: format!("Kill query {}?", session.id),
        command: format!("KILL QUERY {}", session.id),
        effect: format!("{}\n\nThe query stops; whoever asked gets an error.", said.join("\n")),
        button: "Kill".into(),
    }]
}
