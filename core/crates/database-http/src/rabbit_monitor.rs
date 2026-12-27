//! RabbitMQ's Server page read from the management API's answers (Swift's
//! `RabbitOps`): the overview and the nodes (memory, disk, file descriptors,
//! alarms), the connections with their channels as sessions, the queues by
//! size and rate. Pure: the driver asks, these read.

use std::collections::HashMap;

use overterm_database::byte_count;
use overterm_database::console::rabbit::segment;
use overterm_database::monitoring::{
    ServerFact, ServerOverview, Session, SessionStop, SizeEntry, Sizes, duration,
};
use serde_json::{Map, Value};

fn number(value: Option<&Value>) -> Option<f64> {
    value?.as_f64()
}

fn text<'a>(object: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    object.get(name)?.as_str()
}

/// `<name>_details.rate` of an object.
fn rate(object: Option<&Map<String, Value>>, name: &str) -> Option<f64> {
    number(object?.get(&format!("{name}_details"))?.as_object()?.get("rate"))
}

fn whole(value: Option<f64>) -> i64 {
    value.unwrap_or(0.0) as i64
}

/// The overview and, when this user may read them, the nodes.
pub fn overview(
    overview: &Map<String, Value>,
    nodes: Option<&[Map<String, Value>]>,
) -> ServerOverview {
    let mut facts = Vec::new();
    let mut notes = Vec::new();
    facts.push(ServerFact::new(
        "RabbitMQ",
        text(overview, "rabbitmq_version").unwrap_or("—"),
        text(overview, "erlang_version").map(|it| format!("Erlang {it}")),
    ));
    if let Some(cluster) = text(overview, "cluster_name") {
        facts.push(ServerFact::new(
            "Cluster",
            cluster,
            nodes.map(|it| format!("{} nodes", it.len())),
        ));
    }
    let empty = Map::new();
    let totals = overview.get("object_totals").and_then(Value::as_object).unwrap_or(&empty);
    let count = |key: &str| {
        number(totals.get(key)).map_or_else(|| "—".to_string(), |it| (it as i64).to_string())
    };
    facts.push(ServerFact::new(
        "Connections",
        count("connections"),
        Some(format!("{} channels", count("channels"))),
    ));
    facts.push(ServerFact::new(
        "Queues",
        count("queues"),
        Some(format!("{} consumers", count("consumers"))),
    ));
    let queued = overview.get("queue_totals").and_then(Value::as_object).unwrap_or(&empty);
    if let Some(messages) = number(queued.get("messages")) {
        facts.push(ServerFact::new(
            "Messages",
            (messages as i64).to_string(),
            Some(format!(
                "{} ready, {} unacked",
                whole(number(queued.get("messages_ready"))),
                whole(number(queued.get("messages_unacknowledged")))
            )),
        ));
    }
    let stats = overview.get("message_stats").and_then(Value::as_object);
    if let Some(publish) = rate(stats, "publish") {
        facts.push(ServerFact::new(
            "Published/s",
            format!("{publish:.1}"),
            rate(stats, "deliver_get").map(|it| format!("{it:.1} delivered/s")),
        ));
    }
    match nodes {
        Some(nodes) => {
            for node in nodes {
                let name = text(node, "name").unwrap_or("node");
                let short = name.split('@').rfind(|it| !it.is_empty()).unwrap_or(name);
                if node.get("running").and_then(Value::as_bool) == Some(false) {
                    notes.push(format!("{name} isn't running."));
                    continue;
                }
                if let Some(used) = number(node.get("mem_used")) {
                    facts.push(ServerFact::new(
                        &format!("Memory · {short}"),
                        byte_count::binary(used as i64),
                        number(node.get("mem_limit")).map(|it| {
                            format!("of {} (high watermark)", byte_count::binary(it as i64))
                        }),
                    ));
                }
                if let Some(free) = number(node.get("disk_free")) {
                    facts.push(ServerFact::new(
                        &format!("Disk free · {short}"),
                        byte_count::binary(free as i64),
                        number(node.get("disk_free_limit"))
                            .map(|it| format!("limit {}", byte_count::binary(it as i64))),
                    ));
                }
                if let (Some(used), Some(total)) =
                    (number(node.get("fd_used")), number(node.get("fd_total")))
                {
                    facts.push(ServerFact::new(
                        &format!("File descriptors · {short}"),
                        format!("{} of {}", used as i64, total as i64),
                        None,
                    ));
                }
                if let Some(uptime) = number(node.get("uptime")) {
                    facts.push(ServerFact::new(
                        &format!("Up · {short}"),
                        duration(uptime / 1000.0),
                        None,
                    ));
                }
                if node.get("mem_alarm").and_then(Value::as_bool) == Some(true) {
                    notes.push(format!("Memory alarm on {name}: publishers are blocked until memory falls under the high watermark."));
                }
                if node.get("disk_free_alarm").and_then(Value::as_bool) == Some(true) {
                    notes.push(format!(
                        "Disk alarm on {name}: publishers are blocked until free disk is over its limit."
                    ));
                }
            }
        }
        None => notes.push("The nodes (memory, disk, file descriptors, alarms) are shown to a user tagged monitoring or administrator.".into()),
    }
    notes.push(
        "Other users' connections are listed to a user tagged monitoring or administrator.".into(),
    );
    ServerOverview { facts, notes, measures: Vec::new() }
}

#[derive(Default)]
struct Counts {
    channels: i64,
    consumers: i64,
    unacked: i64,
}

/// Connections as sessions: who, from where, its vhost, its state (running,
/// blocked by an alarm, flow), how long since it opened, its channels'
/// consumers and unacknowledged messages. `now` in seconds since 1970.
pub fn activity(
    connections: &[Map<String, Value>],
    channels: &[Map<String, Value>],
    now: f64,
) -> Vec<Session> {
    let mut per_connection: HashMap<&str, Counts> = HashMap::new();
    for channel in channels {
        let Some(name) = channel
            .get("connection_details")
            .and_then(Value::as_object)
            .and_then(|it| text(it, "name"))
        else {
            continue;
        };
        let counts = per_connection.entry(name).or_default();
        counts.channels += 1;
        counts.consumers += whole(number(channel.get("consumer_count")));
        counts.unacked += whole(number(channel.get("messages_unacknowledged")));
    }
    connections
        .iter()
        .filter_map(|connection| {
            let name = text(connection, "name")?;
            let empty = Map::new();
            let properties =
                connection.get("client_properties").and_then(Value::as_object).unwrap_or(&empty);
            let application =
                text(properties, "connection_name").map(str::to_string).or_else(|| {
                    let named: Vec<&str> = ["product", "version"]
                        .iter()
                        .filter_map(|it| text(properties, it))
                        .collect();
                    Some(named.join(" ")).filter(|it| !it.is_empty())
                });
            let state = text(connection, "state");
            let counts = per_connection.get(name);
            let channels = number(connection.get("channels"))
                .unwrap_or(counts.map_or(0, |it| it.channels) as f64);
            let mut doing = vec![format!("{} channels", channels as i64)];
            if let Some(counts) = counts {
                if counts.consumers > 0 {
                    doing.push(format!("{} consumers", counts.consumers));
                }
                if counts.unacked > 0 {
                    doing.push(format!("{} unacked", counts.unacked));
                }
            }
            if let Some(received) = rate(Some(connection), "recv_oct").filter(|it| *it > 0.0) {
                doing.push(format!("in {}/s", byte_count::binary(received as i64)));
            }
            if let Some(sent) = rate(Some(connection), "send_oct").filter(|it| *it > 0.0) {
                doing.push(format!("out {}/s", byte_count::binary(sent as i64)));
            }
            if let Some(protocol) = text(connection, "protocol") {
                doing.push(protocol.to_string());
            }
            let client = text(connection, "peer_host").map(|host| {
                match number(connection.get("peer_port")) {
                    Some(port) => format!("{host}:{}", port as i64),
                    None => host.to_string(),
                }
            });
            let since =
                number(connection.get("connected_at")).map(|it| (now - it / 1000.0).max(0.0));
            let waiting = match state {
                Some("blocked" | "blocking") => Some("a resource alarm (memory or disk)".into()),
                Some("flow") => Some("flow control".into()),
                _ => None,
            };
            Some(Session {
                id: name.to_string(),
                user: text(connection, "user").map(str::to_string),
                database: text(connection, "vhost").map(str::to_string),
                client,
                application,
                state: state.map(str::to_string),
                statement: Some(doing.join(" · ")),
                seconds: since,
                waiting,
                is_own: false,
            })
        })
        .collect()
}

#[derive(Default)]
struct Vhost {
    bytes: i64,
    messages: i64,
    queues: i64,
}

/// The queues, biggest first (by bytes, then their words), the 200 biggest
/// at most; each vhost's sum; their rates beside them.
pub fn sizes(queues: &[Map<String, Value>]) -> Sizes {
    let mut sizes = Sizes::default();
    let mut vhosts: HashMap<String, Vhost> = HashMap::new();
    for queue in queues {
        let Some(name) = text(queue, "name") else { continue };
        let vhost = text(queue, "vhost").unwrap_or("/");
        let bytes = whole(number(queue.get("message_bytes")));
        let messages = whole(number(queue.get("messages")));
        let sum = vhosts.entry(vhost.to_string()).or_default();
        sum.bytes += bytes;
        sum.messages += messages;
        sum.queues += 1;
        let mut detail = vec![format!(
            "{messages} messages ({} ready, {} unacked)",
            whole(number(queue.get("messages_ready"))),
            whole(number(queue.get("messages_unacknowledged")))
        )];
        let stats = queue.get("message_stats").and_then(Value::as_object);
        if let Some(publish) = rate(stats, "publish") {
            detail.push(format!("in {publish:.1}/s"));
        }
        if let Some(deliver) = rate(stats, "deliver_get") {
            detail.push(format!("out {deliver:.1}/s"));
        }
        detail.push(format!("{} consumers", whole(number(queue.get("consumers")))));
        if let Some(kind) = text(queue, "type") {
            detail.push(kind.to_string());
        }
        if let Some(state) = text(queue, "state").filter(|it| *it != "running") {
            detail.push(state.to_string());
        }
        sizes.tables.push(SizeEntry {
            name: name.to_string(),
            schema: Some(vhost.to_string()),
            bytes,
            detail: Some(detail.join(" · ")),
            unit: None,
        });
    }
    sizes.tables.sort_by(|a, b| (b.bytes, &b.detail).cmp(&(a.bytes, &a.detail)));
    if sizes.tables.len() > 200 {
        sizes.notes.push(format!("The 200 biggest of {} queues.", sizes.tables.len()));
        sizes.tables.truncate(200);
    }
    sizes.databases = vhosts
        .into_iter()
        .map(|(name, sum)| SizeEntry {
            name,
            schema: None,
            bytes: sum.bytes,
            detail: Some(format!("vhost · {} queues · {} messages", sum.queues, sum.messages)),
            unit: None,
        })
        .collect();
    sizes.databases.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    sizes
        .notes
        .push("Bytes are the messages' bodies in the queues, as RabbitMQ counts them.".into());
    sizes
}

/// A connection is closed, never a statement cancelled.
pub fn session_stops(session: &Session) -> Vec<SessionStop> {
    let effect: Vec<String> = [
        session.application.clone(),
        session.database.as_ref().map(|it| format!("vhost {it}")),
        session.statement.clone(),
    ]
    .into_iter()
    .flatten()
    .collect();
    vec![SessionStop {
        terminate: true,
        menu: "Close Connection…".into(),
        title: format!(
            "Close {} connection from {}?",
            session.user.as_deref().unwrap_or("its"),
            session.client.as_deref().unwrap_or(&session.id)
        ),
        command: format!("DELETE /api/connections/{}", segment(&session.id)),
        effect: format!(
            "{}\n\nIts channels close with it; messages it hadn't acknowledged go back to their queues. A client that reconnects comes back.",
            effect.join(" · ")
        ),
        button: "Close".into(),
    }]
}
