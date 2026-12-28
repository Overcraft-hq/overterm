//! Which databases found the panel's Found Here lists beside its connections,
//! and in what order, as Swift lists them (`Tests/Answers/database/found-listed`).

use std::collections::BTreeSet;

use overterm_answers::{load, texts};
use overterm_database::connection::{Connection, Kind};
use overterm_database::found::{self, FoundDatabase, State};
use overterm_database::origin::Origin;
use serde_json::{Value, json};

fn origin(spec: &Value) -> Option<Origin> {
    spec["origin"].as_str().map(|text| Origin::read(&serde_json::from_str(text).expect("JSON")))
}

/// A connection as a case writes it: name, kind, host, port, tunnel, origin.
fn connection(spec: &Value, kind: Option<Kind>, name: Option<&str>) -> Connection {
    let kind = spec["kind"].as_str().and_then(Kind::from_raw).or(kind).unwrap_or(Kind::Postgres);
    let name = spec["name"].as_str().or(name).unwrap_or_default();
    let mut connection = Connection::new("00000000-0000-0000-0000-000000000001", name, kind);
    connection.host = spec["host"].as_str().unwrap_or("127.0.0.1").to_owned();
    connection.port = spec["port"].as_i64();
    if let Some(tunnel) = spec["ssh"].as_str() {
        connection.ssh_enabled = true;
        connection.ssh_host = tunnel.to_owned();
        connection.ssh_port = spec["sshPort"].as_i64();
    }
    connection.origin = origin(spec);
    connection
}

/// A found database as a case writes it: `state` is a word —
/// `notPublished:5432` with its port.
fn found_database(spec: &Value) -> FoundDatabase {
    let kind = Kind::from_raw(spec["kind"].as_str().unwrap_or("postgres")).expect("a kind");
    let state = match spec["state"].as_str().unwrap_or("running") {
        "stopped" => State::Stopped,
        "paused" => State::Paused,
        "restarting" => State::Restarting,
        "notPublished" => State::NotPublished(None),
        word => match word.strip_prefix("notPublished:") {
            Some(port) => State::NotPublished(port.parse().ok()),
            None => State::Running,
        },
    };
    let name = spec["name"].as_str().expect("a name");
    FoundDatabase {
        id: spec["id"].as_str().expect("an id").to_owned(),
        name: name.to_owned(),
        kind,
        title: kind.title().to_owned(),
        state,
        folders: if spec["folders"].is_array() { texts(spec, "folders") } else { Vec::new() },
        address: spec["address"]
            .is_object()
            .then(|| connection(&spec["address"], Some(kind), Some(name))),
        origin: origin(spec),
    }
}

#[test]
fn listed() {
    load("database", "found-listed").check(|input| {
        let all: Vec<FoundDatabase> =
            input["found"].as_array().expect("found").iter().map(found_database).collect();
        let known: Vec<Connection> = input["known"]
            .as_array()
            .expect("known")
            .iter()
            .map(|it| connection(it, None, None))
            .collect();
        let opened: BTreeSet<String> = texts(input, "opened").into_iter().collect();
        let checkout = input["checkout"].as_str();
        let listed = found::listed(&all, &known, &opened, checkout);
        json!({
            "listed": listed.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(),
            "here": all.iter().map(|it| found::is_here(it, checkout)).collect::<Vec<_>>(),
            "stands": known.iter().map(|connection| {
                all.iter().map(|it| found::stands(connection, it, &all)).collect::<Vec<_>>()
            }).collect::<Vec<_>>(),
            "rows": all.iter().map(|it| json!({"detail": it.detail(), "key": it.key()})).collect::<Vec<_>>(),
        })
    });
}
