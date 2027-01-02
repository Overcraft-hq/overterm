//! The engine's answers read as Swift reads them (`Tests/Answers/docker`).

use std::collections::HashSet;

use overterm_answers::{load, text};
use overterm_docker::bytes;
use overterm_docker::frames::{LineSplitter, LogChunk, LogDemuxer};
use overterm_docker::image_reference::ImageReference;
use overterm_docker::models::{
    ContainerSummary, EngineInfo, Event, ImageSummary, NetworkSummary, Port, VolumeSummary,
};
use overterm_docker::platform::{Emulation, Platform};
use overterm_docker::stats::{PublishedPort, StatsSample, Usage, UsageReadings};
use serde_json::{Value, json};

fn bytes_of(value: &Value) -> Vec<u8> {
    value.as_array().expect("bytes").iter().map(|it| it.as_u64().expect("a byte") as u8).collect()
}

fn chunk(chunk: &LogChunk) -> Value {
    json!({"stream": chunk.stream as u8, "text": chunk.text})
}

fn optional<'a>(input: &'a Value, field: &str) -> Option<&'a str> {
    input[field].as_str()
}

#[test]
fn log_frames() {
    load("docker", "log-frames").check(|input| {
        let mut demuxer = LogDemuxer::new(input["framed"].as_bool().expect("framed"));
        let fed: Vec<Value> = input["pieces"]
            .as_array()
            .expect("pieces")
            .iter()
            .map(|piece| {
                json!(demuxer.feed(&bytes_of(piece)).iter().map(chunk).collect::<Vec<_>>())
            })
            .collect();
        json!({"fed": fed, "flushed": demuxer.flush().iter().map(chunk).collect::<Vec<_>>()})
    });
}

#[test]
fn json_lines() {
    let answers = load("docker", "json-lines");
    answers.check(|input| {
        let mut splitter = LineSplitter::new();
        let fed: Vec<Value> = overterm_answers::texts(input, "pieces")
            .iter()
            .map(|piece| json!(splitter.feed(piece.as_bytes())))
            .collect();
        json!({"fed": fed, "finished": splitter.finish()})
    });
}

#[test]
fn image_reference() {
    let answers = load("docker", "image-reference");
    answers.check(|input| {
        let Some(reference) = ImageReference::parse(text(input, "name")) else { return Value::Null };
        json!({
            "domain": reference.domain, "path": reference.path, "tag": reference.tag, "digest": reference.digest,
            "repository": reference.repository(), "key": reference.key(), "familiar": reference.familiar(),
        })
    });
    answers.survives("name", 256, ImageReference::parse);
    load("docker", "image-digested").check(|input| {
        let text = text(input, "text");
        json!({
            "digested": ImageReference::digested(text).map(|(repository, digest)| json!({"repository": repository, "digest": digest})),
            "isDigest": ImageReference::is_digest(text),
        })
    });
}

fn usage(usage: Option<Usage>) -> Value {
    let Some(usage) = usage else { return Value::Null };
    json!({
        "cpuPercent": format!("{:.6}", usage.cpu_percent), "memoryBytes": usage.memory_bytes, "memoryLimit": usage.memory_limit,
        "networkIn": usage.network_in, "networkOut": usage.network_out, "diskRead": usage.disk_read, "diskWrite": usage.disk_write,
        "processes": usage.processes, "memoryPercent": format!("{:.6}", usage.memory_percent()), "cpuLabel": usage.cpu_label(),
        "memoryLabel": usage.memory_label(), "nearMemoryLimit": usage.near_memory_limit(),
    })
}

fn sample(text: &str) -> Option<StatsSample> {
    StatsSample::parse(text.as_bytes())
}

#[test]
fn stats() {
    let answers = load("docker", "usage");
    answers.check(|input| usage(sample(text(input, "sample")).map(|it| Usage::of(&it))));
    answers.survives("sample", 256, |text| sample(text).map(|it| Usage::of(&it).cpu_label()));
    load("docker", "usage-sum").check(|input| {
        let usages: Vec<Usage> = overterm_answers::texts(input, "samples")
            .iter()
            .filter_map(|text| sample(text))
            .map(|it| Usage::of(&it))
            .collect();
        usage(Usage::sum(&usages))
    });
    load("docker", "usage-readings").check(|input| {
        let mut readings = UsageReadings::new();
        let answers: Vec<Value> = input["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .map(|step| {
                if let Some(keep) = step["keep"].as_array() {
                    let keep: HashSet<String> =
                        keep.iter().map(|it| it.as_str().expect("an id").to_owned()).collect();
                    readings.keep(&keep);
                    return Value::Null;
                }
                let id = text(step, "id");
                let usage_now = sample(text(step, "sample")).and_then(|it| readings.add(&it, id));
                json!({"usage": usage(usage_now), "has": readings.has(id)})
            })
            .collect();
        json!(answers)
    });
}

#[test]
fn published_ports() {
    let answers = load("docker", "published-ports");
    answers.check(|input| {
        let ports: Vec<Port> = serde_json::from_str(text(input, "ports")).unwrap_or_default();
        let ports = PublishedPort::of(&ports, optional(input, "remoteHost"));
        json!(
            ports
                .iter()
                .map(|port| json!({
                    "hostPort": port.host_port, "containerPort": port.container_port, "proto": port.proto, "hostIP": port.host_ip,
                    "address": port.address(), "url": port.url(), "label": port.label(), "spoken": port.spoken(),
                }))
                .collect::<Vec<_>>()
        )
    });
    answers.survives("ports", 256, |text| {
        let ports: Vec<Port> = serde_json::from_str(text).unwrap_or_default();
        PublishedPort::of(&ports, None)
    });
}

#[test]
fn sizes() {
    load("docker", "bytes").check(|input| {
        json!(bytes::string(
            input["count"].as_i64().expect("a count"),
            input["memory"].as_bool().expect("memory")
        ))
    });
}

fn platform(platform: Option<Platform>) -> Value {
    let Some(platform) = platform else { return Value::Null };
    json!({
        "os": platform.os, "architecture": platform.architecture, "variant": platform.variant,
        "description": platform.to_string(), "short": platform.short(),
    })
}

/// `linux/arm/v7` back into its parts.
fn described(text: Option<&str>) -> Option<Platform> {
    let parts: Vec<&str> = text?.split('/').collect();
    Some(Platform::new(parts[1], parts.get(2).copied(), parts[0]))
}

#[test]
fn platforms() {
    load("docker", "platform-image").check(|input| {
        platform(Platform::of_image(
            optional(input, "os"),
            optional(input, "architecture"),
            optional(input, "variant"),
        ))
    });
    load("docker", "platform-engine").check(|input| {
        platform(Platform::of_engine(optional(input, "machine"), optional(input, "os")))
    });
}

fn summary(text: &str) -> Option<ContainerSummary> {
    serde_json::from_str(text).ok()
}

#[test]
fn container_rows() {
    let answers = load("docker", "container-rows");
    answers.check(|input| {
        let Some(row) = summary(text(input, "container")) else { return Value::Null };
        let state = row.container_state();
        json!({
            "name": row.name(), "shortID": row.short_id(), "state": state.name(), "isUp": state.is_up(), "hasStats": state.has_stats(),
            "health": row.health_status(), "exitCode": row.exit_code(), "composeProject": row.compose_project(),
            "composeService": row.compose_service(), "composeWorkingDir": row.compose_working_dir(), "isOneOff": row.is_one_off(),
            "isHelper": row.is_helper(), "imageMovedOn": row.image_moved_on(), "networkNames": row.network_names(),
            "listsImageByID": row.lists_image_by_id(),
            "nameToPull": Platform::name_to_pull(&row, None),
            "nameToPullWithReference": Platform::name_to_pull(&row, Some("nginx:1.27")),
        })
    });
    answers.survives("container", 256, |text| {
        summary(text).map(|row| (row.name(), row.exit_code(), row.health_status()))
    });
}

#[test]
fn emulation() {
    load("docker", "emulation").check(|input| {
        let (image, engine) = (described(optional(input, "image")), described(optional(input, "engine")));
        let Some(emulation) = Emulation::new(image.as_ref(), engine.as_ref()) else { return Value::Null };
        let row = summary(text(input, "container")).expect("a container");
        let built = input["built"].as_bool();
        json!({
            "title": emulation.title(), "summary": emulation.summary(), "advice": emulation.advice(&row, built),
            "imageAdvice": emulation.image_advice(), "verbTitle": emulation.verb_title(&row, built),
            "imageVerbTitle": emulation.image_verb_title(), "help": emulation.help(), "isService": Emulation::is_service(&row),
        })
    });
}

#[test]
fn other_rows() {
    load("docker", "image-rows").check(|input| {
        let Ok(row) = serde_json::from_str::<ImageSummary>(text(input, "image")) else {
            return Value::Null;
        };
        json!({"shortID": row.short_id(), "tags": row.tags(), "isDangling": row.is_dangling()})
    });
    load("docker", "volume-rows").check(|input| {
        let Ok(row) = serde_json::from_str::<VolumeSummary>(text(input, "volume")) else { return Value::Null };
        json!({"composeProject": row.compose_project(), "isAnonymous": row.is_anonymous(), "shortName": row.short_name()})
    });
    load("docker", "network-rows").check(|input| {
        let Ok(row) = serde_json::from_str::<NetworkSummary>(text(input, "network")) else {
            return Value::Null;
        };
        json!({"subnet": row.subnet(), "isBuiltIn": row.is_built_in()})
    });
    let events = load("docker", "events");
    events.check(|input| {
        let Ok(event) = serde_json::from_str::<Event>(text(input, "event")) else { return Value::Null };
        json!({"verb": event.verb(), "listed": event.is_listed(), "typeRead": Event::TYPES.contains(&event.kind.as_str())})
    });
    events.survives("event", 128, |text| {
        serde_json::from_str::<Event>(text).map(|event| event.verb())
    });
    load("docker", "engine-info").check(|input| {
        let info = serde_json::from_str::<EngineInfo>(text(input, "info")).ok();
        json!({
            "containerdStore": info.as_ref().map(EngineInfo::containerd_store),
            "platform": platform(info.and_then(|info| info.platform())),
        })
    });
}
