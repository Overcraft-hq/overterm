//! Redis's Server page (Swift's `RedisOps`, `RedisInfo`, `RedisClients`,
//! `RedisSlowEntry`): INFO's fields, CLIENT LIST's clients as sessions, the
//! slow log grouped by its command line — a password the line carries
//! masked. Pure: the driver asks, these read.

use std::collections::HashMap;

use overterm_database::byte_count;
use overterm_database::monitoring::{
    MeasureUnit, ServerFact, ServerMeasure, ServerOverview, Session, SessionStop, SlowQuery,
    percent,
};
use overterm_database::redis::{self, Value};

/// INFO, read: its fields, and what the page says from them.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub fields: HashMap<String, String>,
}

impl Info {
    pub fn parse(text: &str) -> Info {
        let mut fields = HashMap::new();
        for row in redis::info(text) {
            if let (Some(Some(key)), Some(Some(value))) = (row.first(), row.get(1)) {
                fields.insert(key.clone(), value.clone());
            }
        }
        Info { fields }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key)?.parse().ok()
    }

    pub fn version(&self) -> Option<&str> {
        self.get("redis_version").or_else(|| self.get("valkey_version"))
    }

    /// Each database's number, keys and keys with an expiry, in order.
    pub fn keyspace(&self) -> Vec<(i64, i64, i64)> {
        let mut found: Vec<(i64, i64, i64)> = self
            .fields
            .iter()
            .filter_map(|(key, value)| {
                let db: i64 = key.strip_prefix("db")?.parse().ok()?;
                let field = |name: &str| {
                    value
                        .split(',')
                        .find(|it| it.starts_with(&format!("{name}=")))
                        .and_then(|it| it[name.len() + 1..].parse().ok())
                        .unwrap_or(0)
                };
                Some((db, field("keys"), field("expires")))
            })
            .collect();
        found.sort_by_key(|it| it.0);
        found
    }

    pub fn total_keys(&self) -> i64 {
        self.keyspace().iter().map(|it| it.1).sum()
    }

    /// Hits over lookups; `None` before there was one.
    pub fn hit_ratio(&self) -> Option<f64> {
        let hits = self.number("keyspace_hits")?;
        let misses = self.number("keyspace_misses")?;
        (hits + misses > 0.0).then_some(hits / (hits + misses))
    }

    pub fn uptime(&self) -> Option<String> {
        self.number("uptime_in_seconds").map(|it| crate::duration(it as i64))
    }
}

/// CLIENT LIST's lines: `id=3 addr=… name=… db=0 cmd=client|list …`.
pub fn clients(text: &str) -> Vec<HashMap<String, String>> {
    text.split(|c| {
        matches!(c, '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    })
    .filter(|line| !line.is_empty())
    .map(|line| {
        line.split(' ')
            .filter(|it| !it.is_empty())
            .filter_map(|pair| {
                let (key, value) = pair.split_once('=')?;
                Some((key.to_string(), value.to_string()))
            })
            .collect()
    })
    .collect()
}

/// One entry of SLOWLOG GET.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlowEntry {
    pub id: i64,
    /// Seconds since 1970.
    pub time: i64,
    pub micros: i64,
    /// Its arguments quoted as redis-cli would, on one line.
    pub command: String,
    pub client: String,
}

/// SLOWLOG GET's reply; an entry not of its shape left out.
pub fn slow_entries(value: &Value) -> Vec<SlowEntry> {
    let Value::Array(Some(items)) = value else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let Value::Array(Some(parts)) = item else { return None };
            if parts.len() < 4 {
                return None;
            }
            let (
                Value::Integer(id),
                Value::Integer(time),
                Value::Integer(micros),
                Value::Array(Some(args)),
            ) = (&parts[0], &parts[1], &parts[2], &parts[3])
            else {
                return None;
            };
            let command = args
                .iter()
                .map(|it| redis::quoted(&it.text().unwrap_or_default()))
                .collect::<Vec<_>>()
                .join(" ");
            Some(SlowEntry {
                id: *id,
                time: *time,
                micros: *micros,
                command,
                client: parts.get(4).and_then(Value::text).unwrap_or_default(),
            })
        })
        .collect()
}

pub fn overview(info: &Info, max_clients: Option<i64>) -> ServerOverview {
    let mut facts = vec![ServerFact::new(
        if info.get("valkey_version").is_some() { "Valkey" } else { "Redis" },
        info.version().unwrap_or("—"),
        info.get("redis_mode").map(str::to_string),
    )];
    if let Some(uptime) = info.uptime() {
        facts.push(ServerFact::new("Up", uptime, None));
    }
    if let Some(clients) = info.get("connected_clients") {
        facts.push(ServerFact::new(
            "Clients",
            clients,
            max_clients.map(|it| format!("of {it} (maxclients)")),
        ));
    }
    if let Some(used) = info.get("used_memory_human") {
        let max =
            info.number("maxmemory").filter(|it| *it > 0.0).map(|it| byte_count::binary(it as i64));
        facts.push(ServerFact::new(
            "Memory",
            used,
            Some(max.map_or_else(|| "no maxmemory".into(), |it| format!("of {it} (maxmemory)"))),
        ));
    }
    if let Some(ratio) = info.hit_ratio() {
        facts.push(ServerFact::new(
            "Hit rate",
            percent(ratio),
            Some("keyspace hits of lookups".into()),
        ));
    }
    let databases = info.keyspace().len();
    facts.push(ServerFact::new(
        "Keys",
        info.total_keys().to_string(),
        Some(format!("in {databases} database{}", if databases == 1 { "" } else { "s" })),
    ));
    if let Some(ops) = info.get("instantaneous_ops_per_sec") {
        facts.push(ServerFact::new("Commands/s", ops, None));
    }
    if let Some(role) = info.get("role") {
        facts.push(ServerFact::new(
            "Role",
            role,
            info.get("connected_slaves").map(|it| format!("{it} replicas")),
        ));
    }
    if let Some(evicted) = info.get("evicted_keys").filter(|it| *it != "0") {
        facts.push(ServerFact::new("Evicted keys", evicted, None));
    }
    if let Some(blocked) = info.get("blocked_clients").filter(|it| *it != "0") {
        facts.push(ServerFact::new("Blocked clients", blocked, None));
    }
    let measure = |name: &str, value: f64, unit, limit, cumulative| ServerMeasure {
        name: name.into(),
        value,
        unit,
        limit,
        cumulative,
    };
    let mut measures = Vec::new();
    if let Some(clients) = info.number("connected_clients") {
        measures.push(measure(
            "Clients",
            clients,
            MeasureUnit::Count,
            max_clients.map(|it| it as f64),
            false,
        ));
    }
    if let Some(commands) = info.number("total_commands_processed") {
        measures.push(measure("Commands/s", commands, MeasureUnit::Count, None, true));
    }
    if let Some(ratio) = info.hit_ratio() {
        measures.push(measure("Hit rate", ratio, MeasureUnit::Ratio, None, false));
    }
    if let Some(blocked) = info.number("blocked_clients") {
        measures.push(measure("Blocked clients", blocked, MeasureUnit::Count, None, false));
    }
    ServerOverview { facts, notes: Vec::new(), measures }
}

/// CLIENT LIST's clients as sessions: `cmd` the last command, `idle` how
/// long since, a blocked one (flag `b`) waiting on its keys.
pub fn activity(clients: &[HashMap<String, String>], own: Option<&str>) -> Vec<Session> {
    clients
        .iter()
        .filter_map(|client| {
            let get = |name: &str| client.get(name).map(String::as_str);
            let id = get("id")?;
            let flags = get("flags").unwrap_or_default();
            let idle = get("idle").and_then(|it| it.parse::<f64>().ok()).unwrap_or(0.0);
            let count = |name: &str| get(name).unwrap_or("0").parse::<i64>().unwrap_or(0);
            let state = if flags.contains('b') {
                "blocked"
            } else if flags.contains('P') || count("psub") + count("sub") > 0 {
                "subscribed"
            } else if flags.contains('S') {
                "replica"
            } else if get("cmd") == Some("monitor") || flags.contains('O') {
                "monitor"
            } else if idle > 0.0 {
                "idle"
            } else {
                "active"
            };
            let command =
                get("cmd").filter(|it| *it != "NULL").map(|it| it.replace('|', " ").to_uppercase());
            Some(Session {
                id: id.to_string(),
                user: get("user").map(str::to_string),
                database: get("db").map(|it| format!("db{it}")),
                client: get("addr").map(str::to_string),
                application: get("name").filter(|it| !it.is_empty()).map(str::to_string),
                state: Some(state.into()),
                statement: command,
                seconds: Some(idle),
                waiting: flags.contains('b').then(|| "keys (a blocking command)".into()),
                is_own: Some(id) == own,
            })
        })
        .collect()
}

/// The slow log's entries, the same command line together: how often, in
/// all, and on average, in the order each first came.
pub fn slow_queries(entries: &[SlowEntry]) -> Vec<SlowQuery> {
    let mut groups: HashMap<String, (i64, i64)> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for entry in entries {
        let line = masked(&entry.command);
        let group = groups.entry(line.clone()).or_insert_with(|| {
            order.push(line);
            (0, 0)
        });
        group.0 += 1;
        group.1 += entry.micros;
    }
    order
        .into_iter()
        .map(|line| {
            let (calls, micros) = groups.get(&line).copied().unwrap_or((1, 0));
            let total = micros as f64 / 1_000_000.0;
            SlowQuery {
                id: line.clone(),
                statement: line,
                calls,
                total,
                mean: total / calls.max(1) as f64,
                ..SlowQuery::default()
            }
        })
        .collect()
}

/// AUTH's, HELLO's, MIGRATE's and ACL SETUSER's secrets: `>pass`, `#hash`,
/// the word after AUTH.
pub fn masked(line: &str) -> String {
    let Ok(words) = redis::words(line) else { return line.to_string() };
    let Some(first) = words.first().map(|it| it.to_uppercase()) else { return line.to_string() };
    match first.as_str() {
        "AUTH" => "AUTH ••••".into(),
        "HELLO" | "MIGRATE" => format!("{first} …"),
        "ACL" | "CONFIG" => words
            .iter()
            .map(|word| match word.chars().next() {
                Some(mark @ ('>' | '<' | '#' | '!')) => format!("{mark}••••"),
                _ => redis::quoted(word),
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => line.to_string(),
    }
}

/// A client is disconnected, never a command cancelled.
pub fn session_stops(session: &Session) -> Vec<SessionStop> {
    let said: Vec<&str> = [&session.client, &session.application, &session.user]
        .into_iter()
        .filter_map(|it| it.as_deref())
        .collect();
    vec![SessionStop {
        terminate: true,
        menu: "Kill Client…".into(),
        title: format!("Disconnect client {}?", session.id),
        command: format!("CLIENT KILL ID {}", session.id),
        effect: format!(
            "{}\n\nIts connection is closed; a client that reconnects comes back.",
            said.join(" · ")
        ),
        button: "Kill".into(),
    }]
}
