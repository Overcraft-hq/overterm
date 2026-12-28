//! `d` on a database pod, as Swift reads it (`Tests/Answers/kubernetes`,
//! `KubernetesDatabaseAnswerTests`).

use std::collections::BTreeMap;

use overterm_database::connection::Kind as DatabaseKind;
use overterm_database::guess::Guess;
use overterm_database::origin::PodOwner;
use overterm_kube_detail::database::{self, Read, Source, Target};
use serde_json::{Map, Value, json};

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn said(source: &Source) -> Value {
    match source {
        Source::Literal(text) => json!({ "literal": text }),
        Source::Secret { name, key } => json!({ "secret": [name, key] }),
        Source::SecretIfHeld { name, key } => json!({ "secret-if-held": [name, key] }),
        Source::Elsewhere => json!("elsewhere"),
    }
}

fn source(value: &Value) -> Source {
    let pair = |it: &Value| (text(&it[0]), text(&it[1]));
    if let Some(text) = value["literal"].as_str() {
        return Source::Literal(text.into());
    }
    if value["secret"].is_array() {
        let (name, key) = pair(&value["secret"]);
        return Source::Secret { name, key };
    }
    if value["secret-if-held"].is_array() {
        let (name, key) = pair(&value["secret-if-held"]);
        return Source::SecretIfHeld { name, key };
    }
    Source::Elsewhere
}

fn sources(list: &[Source]) -> Value {
    Value::Array(list.iter().map(said).collect())
}

fn said_target(target: &Target) -> Value {
    let wants: Vec<_> = target
        .wants()
        .iter()
        .map(|it| {
            json!({
                "secret": it.secret, "keys": it.keys, "if-held": it.if_held, "all": it.all(), "said": it.said(),
            })
        })
        .collect();
    json!({
        "kind": target.kind.raw(),
        "container": target.container,
        "image": target.image,
        "port": target.port,
        "user": sources(&target.user),
        "database": sources(&target.database),
        "password": sources(&target.password),
        "root-password": sources(&target.root_password),
        "default-user": target.default_user,
        "default-database": target.default_database,
        "secret-keys": wants,
        "password-in-secret": target.is_password_in_secret(),
    })
}

fn read(value: &Value) -> Read {
    let values = value["values"].as_object().into_iter().flatten();
    let read = value["read"].as_array().into_iter().flatten();
    Read {
        values: values.map(|(key, it)| (key.clone(), text(it))).collect(),
        read: read.map(text).collect(),
    }
}

fn said_guess(guess: &Guess) -> Value {
    let connection = &guess.connection;
    json!({
        "name": connection.name,
        "kind": connection.kind.raw(),
        "host": connection.host,
        "port": connection.port,
        "user": connection.user,
        "database": connection.database,
        "ssl-mode": connection.ssl_mode.raw(),
        "auth-source": connection.auth_source,
        "password": guess.password,
    })
}

#[test]
fn a_database_pod_is_read_as_swift_reads_it() {
    overterm_answers::load("kubernetes", "database-detect")
        .check(|pod| database::detect(pod).map_or(Value::Null, |it| said_target(&it)));
}

#[test]
fn a_containers_env_is_merged_as_swift_merges_it() {
    overterm_answers::load("kubernetes", "database-env").check(|container| {
        let empty = Map::new();
        let env = database::env(container.as_object().unwrap_or(&empty));
        Value::Object(env.iter().map(|(name, it)| (name.clone(), said(it))).collect())
    });
}

fn kind(raw: &str) -> DatabaseKind {
    DatabaseKind::from_raw(raw).expect("a kind")
}

#[test]
fn the_forwards_port_is_swifts() {
    overterm_answers::load("kubernetes", "database-port").check(|input| {
        let declared: Vec<i64> =
            input["declared"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        let inside = input["inside"].as_i64().unwrap_or_default();
        json!(database::port(kind(input["kind"].as_str().unwrap_or_default()), inside, &declared))
    });
}

#[test]
fn a_field_is_resolved_as_swift_resolves_it() {
    overterm_answers::load("kubernetes", "database-resolve").check(|input| {
        let list: Vec<_> = input["sources"].as_array().into_iter().flatten().map(source).collect();
        let literal = input["literal"].as_bool().unwrap_or_default();
        let (given, value) = database::resolve(&list, &read(&input["read"]), literal);
        json!({ "given": given, "value": value })
    });
}

#[test]
fn the_connection_is_swifts() {
    overterm_answers::load("kubernetes", "database-connection").check(|input| {
        let target = database::detect(&input["pod"]).expect("a database pod");
        let guess = database::connection(
            &target,
            "db-0",
            "kind-fake",
            "shop",
            15_432,
            &read(&input["read"]),
        );
        said_guess(&guess)
    });
}

#[test]
fn what_is_taken_of_a_secret_is_swifts() {
    overterm_answers::load("kubernetes", "database-take").check(|input| {
        let bytes = |it: &Value| -> Vec<u8> {
            it.as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .filter_map(|it| u8::try_from(it).ok())
                .collect()
        };
        let values = input["values"].as_object().into_iter().flatten();
        let values: BTreeMap<String, Vec<u8>> =
            values.map(|(key, it)| (key.clone(), bytes(it))).collect();
        let keys: Vec<String> = input["keys"].as_array().into_iter().flatten().map(text).collect();
        json!(database::take(&values, &keys))
    });
}

#[test]
fn what_keeps_a_pod_is_swifts() {
    overterm_answers::load("kubernetes", "database-controller").check(|pod| {
        let said = |(owner, name): (PodOwner, String)| json!([owner.raw(), name]);
        database::controller(pod).map_or(Value::Null, said)
    });
}

#[test]
fn a_template_is_read_as_a_pod() {
    overterm_answers::load("kubernetes", "database-pod-like")
        .check(|object| database::pod_like(object).clone());
}

#[test]
fn a_statefulsets_members_are_swifts() {
    overterm_answers::load("kubernetes", "database-member")
        .check(|input| json!(database::is_member(&text(&input["pod"]), &text(&input["set"]))));
}
