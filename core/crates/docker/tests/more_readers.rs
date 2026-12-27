//! More of the Docker page's readers against Swift's answers
//! (`Tests/Answers/docker`, written by `DockerMoreReadersAnswerTests`): a
//! registry's digests and where a tag stands, Apple's `container`, and an
//! agent's brief.

use std::collections::BTreeSet;

use overterm_answers::{load, text, texts};
use overterm_docker::apple::{self, Service};
use overterm_docker::brief;
use overterm_docker::image_updates::{
    Check, Entry, ProjectUpdates, RegistryDigest, UpdateFailure, UpdateState,
};
use overterm_docker::models::ContainerSummary;
use overterm_logs::{LogLine, Stream};
use serde_json::{Value, json};

/// A time as Swift writes a `Date`'s seconds: whole ones without a fraction.
fn when(time: Option<f64>) -> Value {
    match time {
        None => Value::Null,
        #[allow(clippy::cast_possible_truncation)]
        Some(it) if it.fract() == 0.0 => json!(it as i64),
        Some(it) => json!(it),
    }
}

fn digest(digest: Option<RegistryDigest>) -> Value {
    digest.map_or(
        Value::Null,
        |it| json!({"digest": it.digest, "mediaType": it.media_type, "manifests": it.manifests}),
    )
}

#[test]
fn registry_digests_and_where_a_tag_stands() {
    let digests = load("docker", "registry-digest");
    digests.check(|input| digest(RegistryDigest::parse(text(input, "output"))));
    digests.survives("output", 64, RegistryDigest::parse);

    let index = text(&digests.cases()[0].input, "output").to_owned();
    let remote = RegistryDigest::parse(&index).unwrap();
    load("docker", "update-state").check(|input| {
        let local: Option<BTreeSet<String>> =
            input["local"].as_array().map(|_| texts(input, "local").into_iter().collect());
        let check = match input["check"].as_str() {
            Some("remote") => Some(Check { remote: Some(remote.clone()), ..Check::default() }),
            Some("failure") => Some(Check {
                failure: Some("Docker Hub has no such tag.".to_owned()),
                absent: input["absent"].as_bool().unwrap(),
                ..Check::default()
            }),
            Some("empty") => Some(Check::default()),
            _ => None,
        };
        let state = UpdateState::of(
            local.as_ref(),
            check.as_ref(),
            input["checking"].as_bool().unwrap(),
            input["known"].as_bool().unwrap(),
        );
        json!(match state {
            UpdateState::Local => "local".to_owned(),
            UpdateState::Unchecked => "unchecked".to_owned(),
            UpdateState::Checking => "checking".to_owned(),
            UpdateState::Current => "current".to_owned(),
            UpdateState::Available => "available".to_owned(),
            UpdateState::Differs => "differs".to_owned(),
            UpdateState::NotInRegistry(why) => format!("notInRegistry: {why}"),
            UpdateState::Failed(why) => format!("failed: {why}"),
        })
    });

    let failures = load("docker", "update-failure");
    failures.check(|input| {
        let (stderr, reference) = (text(input, "stderr"), text(input, "reference"));
        let failure = UpdateFailure::of(stderr, reference, text(input, "registry"));
        let kind = match failure {
            UpdateFailure::NoBuildx => "noBuildx",
            UpdateFailure::Absent(_) => "absent",
            UpdateFailure::Unreachable(_) => "unreachable",
            UpdateFailure::Reason(_) => "reason",
            UpdateFailure::Cancelled => "cancelled",
        };
        json!({"kind": kind, "words": failure.words(), "scrubbed": UpdateFailure::scrub(stderr, reference)})
    });
    failures.survives("stderr", 64, |it| UpdateFailure::of(it, "nginx:1.27", "docker.io"));

    load("docker", "project-updates").check(|input| {
        let entries = |field: &str| -> Vec<Entry> {
            input[field]
                .as_array()
                .unwrap()
                .iter()
                .map(|it| Entry {
                    service: it[0].as_str().unwrap().to_owned(),
                    reference: it[1].as_str().unwrap().to_owned(),
                    reason: it[2].as_str().map(str::to_owned),
                })
                .collect()
        };
        let summary = ProjectUpdates {
            available: entries("available"),
            current: entries("current"),
            failed: entries("failed"),
            differs: entries("differs"),
            recreate: texts(input, "recreate"),
            checked_at: input["checked"].as_bool().unwrap().then_some(0.0),
        };
        json!(summary.line(|_| "5 min ago".to_owned()))
    });
}

#[test]
fn apples_container() {
    let containers = load("docker", "apple-containers");
    containers.check(|input| {
        json!(apple::containers(text(input, "output").as_bytes())
            .iter()
            .map(|c| json!({
                "id": c.id, "image": c.image, "state": c.state.word(), "isUp": c.state.is_up(),
                "command": c.command, "environment": c.environment, "workingDirectory": c.working_directory,
                "ports": c.ports.iter().map(|p| json!({
                    "hostAddress": p.host_address, "hostPort": p.host_port, "containerPort": p.container_port,
                    "proto": p.proto, "count": p.count, "label": p.label(), "url": p.url(),
                })).collect::<Vec<_>>(),
                "networks": c.networks.iter().map(|n| json!({"name": n.name, "hostname": n.hostname, "address": n.address})).collect::<Vec<_>>(),
                "mounts": c.mounts.iter().map(|m| json!([m.source, m.destination])).collect::<Vec<_>>(),
                "labels": c.labels, "platform": c.platform, "cpus": c.cpus, "memoryBytes": c.memory_bytes,
                "created": when(c.created), "started": when(c.started), "address": c.address(),
            }))
            .collect::<Vec<_>>())
    });
    containers.survives("output", 64, |it| apple::containers(it.as_bytes()));
    let images = load("docker", "apple-images");
    images.check(|input| {
        json!(apple::images(text(input, "output").as_bytes())
            .iter()
            .map(|i| json!({
                "id": i.id(), "digestID": i.digest_id, "reference": i.reference, "digest": i.digest, "size": i.size,
                "platforms": i.platforms, "created": when(i.created), "shortName": i.short_name(),
            }))
            .collect::<Vec<_>>())
    });
    images.survives("output", 64, |it| apple::images(it.as_bytes()));
    let volumes = load("docker", "apple-volumes");
    volumes.check(|input| {
        json!(
            apple::volumes(text(input, "output").as_bytes())
                .iter()
                .map(|v| json!({
                    "name": v.name, "driver": v.driver, "format": v.format, "source": v.source,
                    "sizeBytes": v.size_bytes, "labels": v.labels, "created": when(v.created),
                }))
                .collect::<Vec<_>>()
        )
    });
    volumes.survives("output", 64, |it| apple::volumes(it.as_bytes()));
    let services = load("docker", "apple-service");
    services.check(|input| match apple::service(text(input, "output").as_bytes()) {
        Service::Running { version } => json!({"running": version}),
        Service::Stopped => json!("stopped"),
        Service::Unreadable(words) => json!({"unreadable": words}),
    });
    services.survives("output", 64, |it| apple::service(it.as_bytes()));
    load("docker", "apple-short-reference")
        .check(|input| json!(apple::short_reference(text(input, "reference"))));
    load("docker", "apple-commands").check(|input| {
        use apple::commands as c;
        let (id, reference, tool) = (text(input, "id"), text(input, "reference"), text(input, "tool"));
        json!({
            "status": c::status(), "list": c::list(), "images": c::images(), "volumes": c::volumes(),
            "start": c::start(id), "stop": c::stop(id), "kill": c::kill(id), "delete": c::delete(id),
            "deleteImage": c::delete_image(reference), "deleteVolume": c::delete_volume(id), "prune": c::prune(),
            "pruneImages": c::prune_images(), "pruneVolumes": c::prune_volumes(), "shell": c::shell(tool, id),
            "followLogs": c::follow_logs(tool, id), "run": c::run(tool, reference), "pull": c::pull(tool, reference),
            "startService": c::start_service(tool), "stopService": c::stop_service(tool),
        })
    });
}

fn pairs(input: &Value) -> Vec<(String, String)> {
    input["env"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| (it[0].as_str().unwrap().to_owned(), it[1].as_str().unwrap().to_owned()))
        .collect()
}

#[test]
fn an_agents_brief() {
    load("docker", "brief-exit").check(|input| {
        json!(brief::exit_meaning(
            input["code"].as_i64().unwrap(),
            input["outOfMemory"].as_bool().unwrap()
        ))
    });
    load("docker", "brief-names").check(|input| {
        let container: ContainerSummary = serde_json::from_str(text(input, "container")).unwrap();
        json!(brief::names(&container, input["image"].as_str()))
    });
    load("docker", "brief-duration")
        .check(|input| json!(brief::duration(input["nanoseconds"].as_i64().unwrap())));
    load("docker", "brief-cut").check(|input| {
        json!(brief::cut(
            text(input, "text"),
            usize::try_from(input["bytes"].as_i64().unwrap()).unwrap()
        ))
    });
    load("docker", "brief-logs").check(|input| {
        let lines: Vec<LogLine> = texts(input, "lines")
            .iter()
            .map(|it| LogLine::parse(it, Stream::Stdout, false, None, None))
            .collect();
        let keeping = texts(input, "keeping");
        let keeping: Vec<&str> = keeping.iter().map(String::as_str).collect();
        brief::logs(&lines, &pairs(input), &keeping)
            .map_or(Value::Null, |(count, text)| json!({"count": count, "text": text}))
    });
    let services = load("docker", "brief-service");
    services.check(|input| {
        json!(brief::service(
            text(input, "name"),
            text(input, "config").as_bytes(),
            &pairs(input),
            &["postgres"]
        ))
    });
    services.survives("config", 64, |it| brief::service("db", it.as_bytes(), &[], &[]));
}
