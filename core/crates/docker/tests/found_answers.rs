//! The Database panel's Found Here as Swift finds it among a container list
//! (`Tests/Answers/docker/database-found`).

use overterm_answers::load;
use overterm_database::connection::Connection;
use overterm_database::found::FoundDatabase;
use overterm_database::origin::Origin;
use overterm_docker::database::discovery::found;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::models::ContainerSummary;
use serde_json::{Value, json};

fn connection(connection: &Connection) -> Value {
    json!({
        "id": connection.id, "name": connection.name, "kind": connection.kind.raw(),
        "host": connection.host, "port": connection.port, "user": connection.user,
        "database": connection.database, "sslMode": connection.ssl_mode.raw(),
        "location": connection.location, "project": connection.project,
        "authSource": connection.auth_source, "provider": connection.provider.raw(),
        "pathStyle": connection.path_style, "sshEnabled": connection.ssh_enabled,
        "sshHost": connection.ssh_host, "sshUser": connection.ssh_user,
        "sshPort": connection.ssh_port,
        "origin": connection.origin.as_ref().map(Origin::written),
    })
}

fn described(one: &FoundDatabase) -> Value {
    json!({
        "id": one.id, "name": one.name, "kind": one.kind.raw(), "title": one.title,
        "state": one.state.word(), "folders": one.folders,
        "address": one.address.as_ref().map(connection),
        "origin": one.origin.as_ref().map(Origin::written),
        "detail": one.detail(), "key": one.key(), "help": one.help(),
    })
}

#[test]
fn found_among_containers() {
    load("docker", "database-found").check(|input| {
        let containers: Vec<ContainerSummary> =
            serde_json::from_value(input["containers"].clone()).expect("rows");
        let endpoint = input["engine"].as_str().map(|host| Endpoint {
            address: Endpoint::address_of(host),
            context: None,
            source: "docker.endpoint".into(),
        });
        Value::Array(found(&containers, endpoint.as_ref()).iter().map(described).collect())
    });
}
