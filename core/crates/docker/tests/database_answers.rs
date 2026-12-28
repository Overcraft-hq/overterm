//! A database container as Swift meets it (`Tests/Answers/docker/database-*`):
//! its own client, the connection guessed from it or why there is none, and a
//! saved connection's container found again.

use std::collections::BTreeSet;

use overterm_answers::{load, text, texts};
use overterm_database::connection::{Connection, Kind};
use overterm_database::origin::Origin;
use overterm_docker::database::client::{self, ClientKind};
use overterm_docker::database::guess::{self, Guess};
use overterm_docker::database::origin::{container_of, gone};
use overterm_docker::database::refusal::{Step, started_port};
use overterm_docker::endpoint::Endpoint;
use overterm_docker::models::{ContainerDetail, ContainerSummary};
use serde_json::{Value, json};

fn kind_port(found: Option<(Kind, i64)>) -> Value {
    found.map_or(Value::Null, |(kind, port)| json!([kind.raw(), port]))
}

#[test]
fn an_image_read() {
    load("docker", "database-image").check(|input| {
        let image = text(input, "image");
        json!({
            "components": client::components(image),
            "words": client::words(image),
            "client": client::kind_of_image(image).map(ClientKind::raw),
            "kind": kind_port(guess::kind_of_image(image)),
            "major": guess::major_tag(image),
        })
    });
}

#[test]
fn spoken() {
    load("docker", "database-spoken").check(|_| json!(guess::spoken()));
}

#[test]
fn the_client_run() {
    let container: ContainerSummary = serde_json::from_value(json!({
        "Id": "c0ffee", "Names": ["/shop db-1"], "Image": "postgres:16", "Created": 100,
        "State": "running", "Status": "Up 2 minutes",
    }))
    .expect("a row");
    load("docker", "database-client").check(|input| {
        let kind = ClientKind::from_raw(text(input, "kind")).expect("a kind");
        let names: BTreeSet<String> = texts(input, "env").into_iter().collect();
        let (setup, words) = client::invocation(kind, &names);
        json!({
            "program": kind.program(),
            "setup": setup,
            "words": words,
            "arguments": client::arguments(kind, &names),
            "command": client::command(kind, &container, &names, None),
            "database": kind_port(kind.database()),
        })
    });
}

#[test]
fn the_port_it_was_started_on() {
    load("docker", "database-started-port").check(|input| {
        let kind = Kind::from_raw(text(input, "kind")).expect("a kind");
        json!(started_port(kind, &texts(input, "command")))
    });
}

fn connection(connection: &Connection) -> Value {
    json!({
        "name": connection.name, "kind": connection.kind.raw(), "host": connection.host,
        "port": connection.port, "user": connection.user, "database": connection.database,
        "sslMode": connection.ssl_mode.raw(), "location": connection.location,
        "project": connection.project, "authSource": connection.auth_source,
        "provider": connection.provider.raw(), "pathStyle": connection.path_style,
        "sshEnabled": connection.ssh_enabled, "sshHost": connection.ssh_host,
        "sshUser": connection.ssh_user, "sshPort": connection.ssh_port,
        "origin": connection.origin.as_ref().map(Origin::written),
    })
}

fn env(list: &[String]) -> Vec<(String, String)> {
    list.iter()
        .map(|entry| match entry.split_once('=') {
            Some((name, value)) => (name.to_owned(), value.to_owned()),
            None => (entry.clone(), String::new()),
        })
        .collect()
}

#[test]
fn a_connection_guessed() {
    load("docker", "database-guess").check(|input| {
        let container: ContainerSummary =
            serde_json::from_value(input["container"].clone()).expect("a row");
        let detail: Option<ContainerDetail> = (!input["detail"].is_null())
            .then(|| serde_json::from_value(input["detail"].clone()).expect("an inspect"));
        let endpoint = input["engine"].as_str().map(|host| Endpoint {
            address: Endpoint::address_of(host),
            context: None,
            source: "docker.endpoint".into(),
        });
        let reference = input["reference"].as_str();
        let client = client::kind_of(&container, reference, detail.as_ref());
        let mut answer = json!({
            "client": client.map(ClientKind::raw),
            "kind": kind_port(guess::kind_of(&container, reference, detail.as_ref())),
            "builtUnnamed": client::is_built_unnamed(&container, reference),
            "imageWords": client::image_words(&container, reference),
            "connectionName": guess::connection_name(&container),
            "composeFolder": guess::compose_folder(&container),
        });
        let found = guess::find(
            &container,
            &env(&texts(input, "env")),
            endpoint.as_ref(),
            reference,
            detail.as_ref(),
        );
        match found {
            Ok(Guess { connection: made, password, note }) => {
                answer["guess"] =
                    json!({"connection": connection(&made), "password": password, "note": note});
            }
            Err(refusal) => {
                let steps = refusal.steps(&container, client);
                let place = endpoint.as_ref().and_then(Endpoint::remote_host).unwrap_or("this Mac");
                answer["refusal"] = json!({
                    "said": refusal.said(&container, client, "this Mac", true),
                    "away": refusal.said(&container, None, place, false),
                    "steps": steps.iter().map(Step::title).collect::<Vec<_>>(),
                    "copied": steps.iter().filter_map(|it| match it {
                        Step::CopyPorts(line) => Some(line.clone()),
                        _ => None,
                    }).collect::<Vec<_>>(),
                });
            }
        }
        answer
    });
}

#[test]
fn an_origin_found_again() {
    load("docker", "database-origin").check(|input| {
        let origin = Origin::read(&serde_json::from_str(text(input, "origin")).expect("JSON"));
        let among: Vec<ContainerSummary> =
            serde_json::from_value(input["containers"].clone()).expect("rows");
        json!({
            "found": container_of(&origin, &among).map(|it| it.id.clone()),
            "gone": gone(&origin, &among, None),
        })
    });
}
