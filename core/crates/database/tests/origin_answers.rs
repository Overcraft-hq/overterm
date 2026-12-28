//! Where a saved connection came from, read, said and written as Swift does
//! it (`Tests/Answers/database/origin-*`).

use overterm_answers::{load, text};
use overterm_database::connection::{Connection, Kind};
use overterm_database::origin::{Origin, Place, Pod, PodOwner};
use serde_json::{Value, json};

fn place(place: Option<&Place>) -> Value {
    match place {
        Some(Place::Compose { project, service, folder }) => {
            json!({"compose": [project, service, folder]})
        }
        Some(Place::Container { name }) => json!({"container": name}),
        Some(Place::Pod(pod)) => json!({"pod": {
            "context": pod.context, "namespace": pod.namespace, "owner": pod.owner.raw(),
            "name": pod.name, "pod": pod.pod, "port": pod.port,
        }}),
        None => Value::Null,
    }
}

fn described(origin: &Origin) -> Value {
    json!({
        "place": place(origin.place()),
        "engine": origin.engine(),
        "said": origin.said(),
        "formNote": origin.form_note(),
        "stack": origin.stack().map(|(folder, service)| json!([folder, service])),
        "isPod": origin.is_pod(),
        "written": origin.written(),
    })
}

fn read(text: &str) -> Origin {
    Origin::read(&serde_json::from_str::<Value>(text).expect("JSON"))
}

#[test]
fn an_origin_read() {
    load("database", "origin-read").check(|input| described(&read(text(input, "origin"))));
}

#[test]
fn an_origin_made() {
    let pod = |context: &str, namespace: &str, owner, name: &str, pod: Option<&str>, port| {
        Place::Pod(Pod {
            context: context.into(),
            namespace: namespace.into(),
            owner,
            name: name.into(),
            pod: pod.map(str::to_owned),
            port,
        })
    };
    let compose = |folder: &str| Place::Compose {
        project: "shop".into(),
        service: "db".into(),
        folder: folder.into(),
    };
    load("database", "origin-made").check(|input| {
        let origin = match text(input, "made") {
            "compose" => Origin::new(compose("/repo/shop"), None),
            "compose, no folder" => Origin::new(compose(""), None),
            "compose, remote" => {
                Origin::new(compose("/srv/shop"), Some("build.example.com".into()))
            }
            "container" => Origin::new(Place::Container { name: "pg".into() }, None),
            "container, remote" => {
                Origin::new(Place::Container { name: "pg".into() }, Some("10.0.0.5".into()))
            }
            "pod" => Origin::new(pod("dev", "shop", PodOwner::Deployment, "db", None, 5432), None),
            "pod of a set" => Origin::new(
                pod("dev", "shop", PodOwner::Statefulset, "db", Some("db-0"), 5432),
                None,
            ),
            "pod by its service" => {
                Origin::new(pod("prod/eu", "a b", PodOwner::Service, "pg", None, 15432), None)
            }
            "pod alone" => {
                Origin::new(pod("kind-fake", "default", PodOwner::Pod, "redis-0", None, 6379), None)
            }
            other => panic!("no case {other}"),
        };
        described(&origin)
    });
}

#[test]
fn two_origins_compared() {
    load("database", "origin-same").check(|input| {
        let one = input["first"].as_str().map(read);
        let other = input["second"].as_str().map(read);
        let mut connection =
            Connection::new("0F8B1E3A-6C2D-4B5E-9A7F-1D2C3B4A5E6F", "x", Kind::Postgres);
        connection.origin = one.clone();
        json!({
            "same": one.map(|it| it.is_same(other.as_ref())),
            "elsewhere": connection.is_from_elsewhere(other.as_ref()),
        })
    });
}
