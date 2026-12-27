//! How the engine is found and spoken to, as Swift does it
//! (`Tests/Answers/docker`): endpoints, `ssh://` hosts, runtimes, paths.

use std::collections::BTreeMap;

use overterm_answers::{load, text};
use overterm_docker::endpoint::{Address, DEFAULT_HOST, Endpoint, SshTarget};
use overterm_docker::engine::{older, pretty_json, versioned_path};
use overterm_docker::runtime::{Action, Runtime, Status};
use serde_json::{Value, json};

fn address(address: &Address) -> Value {
    match address {
        Address::Unix(path) => json!({"unix": path}),
        Address::Tcp { host, port } => json!({"tcp": {"host": host, "port": port}}),
        Address::Ssh(target) => json!({"ssh": target.url()}),
        Address::Pipe(path) => json!({"pipe": path}),
        Address::Unsupported(host) => json!({"unsupported": host}),
    }
}

fn endpoint(endpoint: &Endpoint) -> Value {
    let runtime = Runtime::of(endpoint, None);
    json!({
        "address": address(&endpoint.address), "context": endpoint.context, "source": endpoint.source, "host": endpoint.host(),
        "identity": endpoint.identity(), "remoteHost": endpoint.remote_host(), "environment": endpoint.environment(),
        "runtime": runtime.key(), "scope": endpoint.confirmation_scope(runtime),
    })
}

fn map(value: &Value) -> BTreeMap<String, String> {
    value
        .as_object()
        .map(|it| {
            it.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or("").to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn addresses() {
    let answers = load("docker", "endpoint-address");
    answers.check(|input| {
        endpoint(&Endpoint {
            address: Endpoint::address_of(text(input, "host")),
            context: None,
            source: "DOCKER_HOST".to_owned(),
        })
    });
    answers.survives("host", 256, Endpoint::address_of);
}

#[test]
fn resolving() {
    let records: BTreeMap<&str, &str> = [
        ("desktop-linux", "unix:///Users/x/.docker/run/docker.sock"),
        ("orbstack", "unix:///Users/x/.orbstack/run/docker.sock"),
        ("remote", "ssh://ci@build.example"),
    ]
    .into_iter()
    .collect();
    load("docker", "endpoint-resolve").check(|input| {
        endpoint(&Endpoint::resolve(
            &map(&input["environment"]),
            input["currentContext"].as_str(),
            DEFAULT_HOST,
            |context| records.get(context).map(|it| (*it).to_owned()),
        ))
    });
    load("docker", "endpoint-meta-folder")
        .check(|input| json!(Endpoint::meta_folder(text(input, "context"))));
}

#[test]
fn ssh_targets() {
    let answers = load("docker", "ssh-target");
    answers.check(|input| {
        let Some(target) = SshTarget::parse(text(input, "url")) else { return Value::Null };
        json!({
            "user": target.user, "host": target.host, "port": target.port, "socket": target.socket, "url": target.url(),
            "destination": target.destination(),
            "commands": target.commands().iter().map(|(title, command)| json!([title, command])).collect::<Vec<_>>(),
        })
    });
    answers.survives("url", 256, SshTarget::parse);
    load("docker", "ssh-refusal").check(|input| json!(SshTarget::refusal(text(input, "stderr"))));
}

#[test]
fn runtimes() {
    load("docker", "runtime").check(|input| {
        let context = input["context"].as_str();
        let endpoint = Endpoint {
            address: Endpoint::address_of(text(input, "host")),
            context: context.map(str::to_owned),
            source: "test".to_owned(),
        };
        let runtime = Runtime::of(&endpoint, input["operatingSystem"].as_str());
        json!({
            "runtime": runtime.key(), "name": runtime.name(),
            "commands": ([Action::Start, Action::Stop, Action::Restart].map(|it| runtime.command(it, context))),
            "extras": runtime.extras(context).iter().map(|(title, command)| json!([title, command])).collect::<Vec<_>>(),
            "configFile": runtime.config_file(context).map(|it| format!("/home/someone/{it}")),
            "statusCommand": runtime.status_command(context).map(|(tool, arguments)| {
                let mut words = vec![tool.to_owned()];
                words.extend(arguments);
                words
            }),
            "colimaProfile": Runtime::colima_profile(context),
        })
    });
    let runtimes = [
        Runtime::DockerDesktop,
        Runtime::OrbStack,
        Runtime::Colima,
        Runtime::RancherDesktop,
        Runtime::Podman,
        Runtime::Engine,
    ];
    let answers = load("docker", "runtime-status");
    answers.check(|input| {
        let runtime =
            runtimes.iter().find(|it| it.key() == text(input, "runtime")).expect("a runtime");
        json!(match runtime.status(text(input, "output")) {
            Status::Running => "running",
            Status::Starting => "starting",
            Status::Stopped => "stopped",
            Status::Paused => "paused",
            Status::Unknown => "unknown",
        })
    });
    answers.survives("output", 128, |output| runtimes.map(|it| it.status(output)));
}

#[test]
fn paths() {
    load("docker", "engine-path").check(|input| {
        json!(versioned_path(
            input["version"].as_str().unwrap_or("1.47"),
            text(input, "path"),
            &map(&input["query"])
        ))
    });
    load("docker", "engine-older").check(|input| json!(older(text(input, "a"), text(input, "b"))));
    let answers = load("docker", "pretty-json");
    answers.check(|input| json!(pretty_json(text(input, "json").as_bytes()).ok()));
    answers.survives("json", 128, |text| pretty_json(text.as_bytes()));
}
