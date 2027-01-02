//! What a brief says of a pod, a Deployment and the nodes, from the objects themselves.

use overterm_command_line::quote::quoted;
use overterm_kube_detail::rollout::Rollout;
use overterm_kube_metrics::quantity;
use overterm_kube_rows::health::Pod;
use overterm_kube_rows::table::Table;
use overterm_masking::arguments::mask_arguments;
use overterm_masking::names::masked;
use serde_json::Value;

use super::trouble::{Trouble, exit, is_unmade, statuses};
use crate::logs::Line;
use crate::rollout::REVISION;
use crate::text::{count, cut, each, plural, said, short, whole};

const VARIABLES: usize = 40;
const NODES: usize = 20;
const PODS: usize = 10;
const MESSAGE: usize = 600;
/// So many containers' logs, the one in trouble first, and so much of each.
const LOGS: usize = 2;
const LOG: usize = 8 << 10;

pub(super) fn words(list: &Value) -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    list.filter_map(Value::as_str).map(Into::into).collect()
}

fn text(value: &Value) -> &str {
    said(value).unwrap_or("?")
}

/// A number or a text, as it stands.
fn plain(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

/// `Ready False (Reason): message`.
fn condition(of: &Value, most: usize) -> String {
    let mut line = format!("{} {}", text(&of["type"]), text(&of["status"]));
    if let Some(reason) = said(&of["reason"]) {
        line = format!("{line} ({reason})");
    }
    if let Some(message) = said(&of["message"]) {
        line = format!("{line}: {}", short(message, most));
    }
    line
}

/// What is always told of a pod. `place` is its context, in words, and that context's name.
pub(super) fn pod(
    pod: &Value,
    trouble: &Trouble,
    (place, context): (&str, &str),
    owners: &[String],
) -> String {
    let (id, spec, status) = (&pod["metadata"], &pod["spec"], &pod["status"]);
    let (namespace, name) = (said(&id["namespace"]).unwrap_or("default"), text(&id["name"]));
    let mut lines = vec![format!("Kubernetes pod {namespace}/{name}, in {place}.")];
    let phase = said(&status["phase"]).unwrap_or("unknown");
    let mut state = format!("Status: phase {phase}, {}", trouble.reason());
    if let Some(container) = trouble.container() {
        state = format!("{state} (container {container})");
    }
    if let Some(reason) = said(&status["reason"]) {
        state = format!("{state}, pod reason {reason}");
    }
    if let Some(class) = said(&status["qosClass"]) {
        state = format!("{state}, QoS {class}");
    }
    lines.push(state + ".");
    if let Some(message) = said(&status["message"]) {
        lines.push(format!("Pod message: {}", short(message, MESSAGE)));
    }
    let placed = [
        ("node", &spec["nodeName"]),
        ("IP", &status["podIP"]),
        ("started", &status["startTime"]),
        ("restartPolicy", &spec["restartPolicy"]),
        ("service account", &spec["serviceAccountName"]),
    ];
    let placed = placed.iter().filter_map(|(what, of)| Some(format!("{what} {}", said(of)?)));
    let placed: Vec<_> = placed.collect();
    if !placed.is_empty() {
        lines.push(format!("Placed: {}.", placed.join(", ")));
    }
    if !owners.is_empty() {
        lines.push(format!("Owned by: {}.", owners.join(" ← ")));
    }
    let untrue = each(&status["conditions"]).filter(|it| it["status"] != "True");
    let untrue: Vec<_> = untrue.map(|it| condition(it, 300)).collect();
    if !untrue.is_empty() {
        lines.push(format!("Conditions not True: {}", untrue.join("; ")));
    }
    for (key, role) in [("initContainers", "Init container"), ("containers", "Container")] {
        for one in each(&spec[key]) {
            let status = statuses(pod).find(|it| it["name"] == one["name"]);
            lines.extend(container(one, status, role));
        }
    }
    let (context, namespace, name) = (quoted(context), quoted(namespace), quoted(name));
    lines.push(format!(
        "Read it with: kubectl --context {context} -n {namespace} describe pod {name}"
    ));
    lines.join("\n")
}

pub(super) fn container(container: &Value, status: Option<&Value>, role: &str) -> Vec<String> {
    let image = text(&container["image"]);
    let mut lines = vec![format!("{role} {} (image {image}):", text(&container["name"]))];
    if let Some(status) = status {
        let state = &status["state"];
        let (waits, runs, ended) = (&state["waiting"], &state["running"], &state["terminated"]);
        if waits.is_object() {
            let why = said(&waits["message"]).map(|it| format!(": {}", short(it, 400)));
            let reason = text(&waits["reason"]);
            lines.push(format!("  State: waiting — {reason}{}", why.unwrap_or_default()));
        } else if runs.is_object() {
            let since = said(&runs["startedAt"]).map(|it| format!(" since {it}"));
            let ready = if status["ready"] == false { ", not ready" } else { "" };
            lines.push(format!("  State: running{}{ready}", since.unwrap_or_default()));
        } else if ended.is_object() {
            lines.push(format!("  State: {}", end(ended)));
        }
        let restarts = count(&status["restartCount"]);
        if restarts > 0 {
            lines.push(format!("  Restarts: {restarts}"));
        }
        let last = &status["lastState"]["terminated"];
        if last.is_object() {
            lines.push(format!("  Last terminated: {}", end(last)));
        }
        if let Some(id) = said(&status["imageID"]).filter(|it| *it != image) {
            lines.push(format!("  Image ID: {id}"));
        }
    }
    let resources = ["requests", "limits"].into_iter().filter_map(|key| {
        let mut all: Vec<_> = container["resources"][key].as_object()?.iter().collect();
        all.sort_by_key(|it| it.0);
        let all = all.into_iter().map(|(of, it)| format!("{of} {}", plain(it).unwrap_or_default()));
        let all: Vec<_> = all.collect();
        (!all.is_empty()).then(|| format!("{key} {}", all.join(", ")))
    });
    let resources: Vec<_> = resources.collect();
    if !resources.is_empty() {
        lines.push(format!("  Resources: {}", resources.join("; ")));
    }
    for (key, title) in [
        ("livenessProbe", "Liveness"),
        ("readinessProbe", "Readiness"),
        ("startupProbe", "Startup"),
    ] {
        if container[key].is_object() {
            lines.push(format!("  {title} probe: {}", probe(&container[key])));
        }
    }
    let command = [words(&container["command"]), words(&container["args"])].concat();
    if !command.is_empty() {
        lines.push(format!("  Command: {}", mask_arguments(&command).join(" ")));
    }
    let environment = environment(container);
    if !environment.is_empty() {
        lines.push(format!("  Env: {}", environment.join("; ")));
    }
    lines
}

/// `terminated — Error, exit 1, finished 2026-11-05T10:00:00Z. Exit 1: a general error …`.
fn end(ended: &Value) -> String {
    let (reason, code) = (said(&ended["reason"]), whole(&ended["exitCode"]));
    let mut line = format!("terminated — {}", reason.unwrap_or("?"));
    if let Some(code) = code {
        line = format!("{line}, exit {code}");
    }
    if let Some(signal) = whole(&ended["signal"]).filter(|it| *it > 0) {
        line = format!("{line}, signal {signal}");
    }
    for (key, word) in [("startedAt", "started"), ("finishedAt", "finished")] {
        if let Some(at) = said(&ended[key]) {
            line = format!("{line}, {word} {at}");
        }
    }
    if let Some((code, means)) = code.and_then(|it| Some((it, exit(it, reason)?))) {
        line = format!("{line}. Exit {code}: {means}");
    }
    if let Some(message) = said(&ended["message"]) {
        line = format!("{line}. Message: {}", short(message, 400));
    }
    line
}

/// `HTTP GET :8080/healthz, every 10s, timeout 1s, 3 failures`.
fn probe(probe: &Value) -> String {
    let port = |of: &Value| plain(&of["port"]).unwrap_or_else(|| "?".into());
    let (http, tcp, grpc) = (&probe["httpGet"], &probe["tcpSocket"], &probe["grpc"]);
    let command = &probe["exec"]["command"];
    let mut line = if http.is_object() {
        format!("HTTP GET :{}{}", port(http), said(&http["path"]).unwrap_or("/"))
    } else if tcp.is_object() {
        format!("TCP :{}", port(tcp))
    } else if command.is_array() {
        format!("exec {}", mask_arguments(&words(command)).join(" "))
    } else if grpc.is_object() {
        format!("gRPC :{}", port(grpc))
    } else {
        "?".into()
    };
    let of = |key: &str, or| whole(&probe[key]).unwrap_or(or);
    let after = of("initialDelaySeconds", 0);
    if after > 0 {
        line = format!("{line}, after {after}s");
    }
    format!(
        "{line}, every {}s, timeout {}s, {} failures",
        of("periodSeconds", 10),
        of("timeoutSeconds", 1),
        of("failureThreshold", 3)
    )
}

/// A plain value masked by its name; what comes from elsewhere, by where it comes from.
fn environment(container: &Value) -> Vec<String> {
    let all: Vec<_> = each(&container["env"]).collect();
    let mut lines: Vec<_> = all.iter().take(VARIABLES).filter_map(|it| variable(it)).collect();
    if all.len() > VARIABLES {
        lines.push(format!("… {} more", all.len() - VARIABLES));
    }
    for source in each(&container["envFrom"]) {
        let prefix = said(&source["prefix"]).map(|it| format!(" (prefix {it})"));
        let prefix = prefix.unwrap_or_default();
        let (secret, map) = (&source["secretRef"], &source["configMapRef"]);
        if secret.is_object() {
            let name = text(&secret["name"]);
            lines.push(format!("every key of Secret {name}{prefix} (not read)"));
        } else if map.is_object() {
            lines.push(format!("every key of ConfigMap {}{prefix}", text(&map["name"])));
        }
    }
    lines
}

fn variable(variable: &Value) -> Option<String> {
    let (name, from) = (said(&variable["name"])?, &variable["valueFrom"]);
    if let Some(value) = variable["value"].as_str() {
        return Some(format!("{name}={}", masked(name, value)));
    }
    if !from.is_object() {
        return Some(format!("{name}="));
    }
    let of = |key: &str| Some(&from[key]).filter(|it| it.is_object());
    Some(if let Some(secret) = of("secretKeyRef") {
        let (secret, key) = (text(&secret["name"]), text(&secret["key"]));
        format!("{name} from Secret {secret}, key {key} (not read)")
    } else if let Some(map) = of("configMapKeyRef") {
        format!("{name} from ConfigMap {}, key {}", text(&map["name"]), text(&map["key"]))
    } else if let Some(field) = of("fieldRef") {
        format!("{name} from field {}", text(&field["fieldPath"]))
    } else if let Some(resource) = of("resourceFieldRef") {
        format!("{name} from {}", said(&resource["resource"]).unwrap_or("a resource"))
    } else {
        format!("{name} from elsewhere")
    })
}

/// The containers whose last lines tell the most, the one in trouble first, and whether it
/// is what ran before that is to be read: one that was started again wrote its last words
/// there.
pub(super) fn logs_of<'a>(pod: &'a Value, trouble: &Trouble) -> Vec<(&'a str, bool)> {
    let (mut first, mut others) = (Vec::new(), Vec::new());
    for status in statuses(pod) {
        let Some(name) = said(&status["name"]) else { continue };
        let (state, is_it) = (&status["state"], trouble.container() == Some(name));
        let has_restarted = count(&status["restartCount"]) > 0;
        if !has_restarted && state["waiting"]["reason"].as_str().is_some_and(is_unmade) {
            continue;
        }
        let has_failed = count(&state["terminated"]["exitCode"]) != 0;
        if has_restarted || has_failed || (is_it && state["running"].is_object()) {
            if is_it { &mut first } else { &mut others }.push((name, has_restarted));
        }
    }
    first.append(&mut others);
    first.truncate(LOGS);
    first
}

/// The newest of a container's lines that there is room for, `mask`ed first. `None` of none.
pub(super) fn log(
    (lines, is_cut): &(Vec<Line>, bool),
    (container, is_previous): (&str, bool),
    bytes: usize,
    mask: impl Fn(&str) -> String,
) -> Option<String> {
    let (mut kept, mut size) = (Vec::new(), 0);
    for (_, line) in lines.iter().rev() {
        let line = mask(line);
        if size + line.len() < LOG {
            size += line.len() + 1;
            kept.push(line);
            continue;
        }
        // The newest alone is what it ended with: there is always some of it.
        if kept.is_empty() {
            kept.push(format!("{} … (line cut)", cut(&line, LOG - 64)));
        }
        break;
    }
    if kept.is_empty() {
        return None;
    }
    let which = if is_previous { "its previous (terminated) instance's" } else { "its log's" };
    let count = plural(kept.len(), "line");
    let mut text =
        format!("Container {container}: {which} last {count} (newest last, secrets taken out):\n");
    if kept.len() < lines.len() {
        text += "… earlier lines left out\n";
    }
    kept.reverse();
    text += &kept.join("\n");
    if *is_cut {
        let read = bytes >> 10;
        text = format!("{text}\n… the read stopped at {read} KB: newer lines may be past it");
    }
    Some(text)
}

/// Cores and bytes.
type Wanted = (Option<f64>, Option<f64>);

/// Why a pod isn't placed: what the scheduler says, and what it asks for against what each
/// node has.
pub(super) fn scheduling(pod: &Value, nodes: &Result<Vec<Value>, String>) -> String {
    let spec = &pod["spec"];
    let mut lines = vec!["Scheduling:".to_owned()];
    let placed = each(&pod["status"]["conditions"]).find(|it| it["type"] == "PodScheduled");
    if let Some(not) = placed.filter(|it| it["status"] != "True") {
        let why = said(&not["message"]).map(|it| format!(": {}", short(it, MESSAGE)));
        let reason = said(&not["reason"]).unwrap_or("not scheduled");
        lines.push(format!("  The scheduler: {reason}{}", why.unwrap_or_default()));
    } else if let Some(node) = said(&spec["nodeName"]) {
        lines.push(format!("  Scheduled on {node}: its containers haven't started."));
    }
    let wanted = (requested(pod, "cpu"), requested(pod, "memory"));
    lines.push(format!(
        "  It requests: cpu {}, memory {}.",
        wanted.0.map_or("none".into(), cores),
        wanted.1.map_or("none".into(), bytes)
    ));
    if let Some(picks) = spec["nodeSelector"].as_object().filter(|it| !it.is_empty()) {
        let picks =
            picks.iter().map(|(key, it)| format!("{key}={}", plain(it).unwrap_or_default()));
        let mut picks: Vec<_> = picks.collect();
        picks.sort();
        lines.push(format!("  Node selector: {}", picks.join(", ")));
    }
    if !spec["affinity"].is_null() {
        lines.push("  It has affinity rules (see the template).".into());
    }
    let tolerations = each(&spec["tolerations"]).map(|it| {
        let mut words = vec![said(&it["key"]).unwrap_or("*")];
        words.extend(["operator", "value", "effect"].into_iter().filter_map(|key| said(&it[key])));
        words.join(" ")
    });
    let tolerations: Vec<_> = tolerations.collect();
    if !tolerations.is_empty() {
        lines.push(format!("  Tolerations: {}", tolerations.join("; ")));
    }
    match nodes {
        Err(why) => lines.push(format!("  The nodes couldn't be read: {why}")),
        Ok(nodes) => {
            lines.push(
                "  Nodes (allocatable — what other pods already request isn't counted here):"
                    .into(),
            );
            lines.extend(nodes.iter().take(NODES).map(|it| format!("    {}", node(it, wanted))));
            if nodes.len() > NODES {
                lines.push(format!("    … {} more", nodes.len() - NODES));
            }
            if nodes.is_empty() {
                lines.push("    none".into());
            }
        }
    }
    lines.join("\n")
}

fn node(node: &Value, (cpu, memory): Wanted) -> String {
    let (spec, status) = (&node["spec"], &node["status"]);
    let ready = each(&status["conditions"]).find(|it| it["type"] == "Ready");
    let is_ready = ready.is_some_and(|it| it["status"] == "True");
    let ready = if is_ready { "Ready" } else { "NotReady" };
    let mut line = format!("{}: {ready}", text(&node["metadata"]["name"]));
    if spec["unschedulable"] == true {
        line += ", cordoned (unschedulable)";
    }
    let has = &status["allocatable"];
    let of = |key: &str| has[key].as_str().and_then(quantity::read);
    let (own_cpu, own_memory) = (of("cpu"), of("memory"));
    line = format!(
        "{line}; allocatable cpu {}, memory {}, pods {}",
        own_cpu.map_or("?".into(), cores),
        own_memory.map_or("?".into(), bytes),
        plain(&has["pods"]).unwrap_or_else(|| "?".into())
    );
    let is_short = |wanted: Option<f64>, has| wanted.zip(has).is_some_and(|(it, has)| it > has);
    let short = [("cpu", is_short(cpu, own_cpu)), ("memory", is_short(memory, own_memory))];
    let short: Vec<_> = short.iter().filter(|it| it.1).map(|it| it.0).collect();
    if !short.is_empty() {
        let short = short.join(" and ");
        line = format!("{line} — too little {short} for its requests even empty");
    }
    let taints = each(&spec["taints"]).map(|it| {
        let value = said(&it["value"]).map(|it| format!("={it}")).unwrap_or_default();
        format!("{}{value}:{}", text(&it["key"]), text(&it["effect"]))
    });
    let taints: Vec<_> = taints.collect();
    if !taints.is_empty() {
        line = format!("{line}; taints {}", taints.join(", "));
    }
    line
}

/// What a pod asks for: its containers' together, or what the greediest of those that run
/// before them does, whichever is more.
fn requested(pod: &Value, what: &str) -> Option<f64> {
    let of = |key: &str| -> Vec<f64> {
        let read = |it: &Value| quantity::read(it["resources"]["requests"][what].as_str()?);
        each(&pod["spec"][key]).filter_map(read).collect()
    };
    let (all, before) = (of("containers"), of("initContainers"));
    let all = (!all.is_empty()).then(|| all.iter().sum());
    before.into_iter().chain(all).reduce(f64::max)
}

fn cores(cores: f64) -> String {
    match cores < 1.0 || cores.fract() != 0.0 {
        true => format!("{}m", (cores * 1_000.0).round()),
        false => cores.to_string(),
    }
}

fn bytes(bytes: f64) -> String {
    let gigas = bytes / f64::from(1 << 30);
    match () {
        () if gigas < 1.0 => format!("{}Mi", (bytes / f64::from(1 << 20)).round()),
        () if gigas.fract() == 0.0 => format!("{gigas}Gi"),
        () => format!("{gigas:.1}Gi"),
    }
}

/// What is always told of a Deployment.
pub(super) fn deployment(
    deployment: &Value,
    trouble: &Trouble,
    (place, context): (&str, &str),
    (current, previous): (Option<&Value>, Option<&Value>),
) -> String {
    let (id, spec, status) = (&deployment["metadata"], &deployment["spec"], &deployment["status"]);
    let (namespace, name) = (said(&id["namespace"]).unwrap_or("default"), text(&id["name"]));
    let mut lines = vec![
        format!("Kubernetes Deployment {namespace}/{name}, in {place}."),
        format!("Trouble: {}.", trouble.reason()),
    ];
    if let Some(rollout) = Rollout::of(deployment, "Deployment") {
        lines.push(format!("Rollout: {}.", rollout.words));
    }
    let of = |key: &str| count(&status[key]);
    lines.push(format!(
        "Replicas: {} wanted, {} updated, {} ready, {} available, {} unavailable.",
        whole(&spec["replicas"]).unwrap_or(1),
        of("updatedReplicas"),
        of("readyReplicas"),
        of("availableReplicas"),
        of("unavailableReplicas")
    ));
    let (strategy, rolling) = (&spec["strategy"], &spec["strategy"]["rollingUpdate"]);
    let mut how = said(&strategy["type"]).unwrap_or("RollingUpdate").to_owned();
    if rolling.is_object() {
        let of = |key: &str| plain(&rolling[key]).unwrap_or_else(|| "25%".into());
        let (surge, unavailable) = (of("maxSurge"), of("maxUnavailable"));
        how = format!("{how} (maxSurge {surge}, maxUnavailable {unavailable})");
    }
    let deadline = whole(&spec["progressDeadlineSeconds"]).unwrap_or(600);
    lines.push(format!("Strategy: {how}; progressDeadlineSeconds {deadline}."));
    if let Some(revision) = said(&id["annotations"][REVISION]) {
        lines.push(format!("Revision: {revision}."));
    }
    for it in each(&status["conditions"]) {
        let at = said(&it["lastUpdateTime"]).or_else(|| said(&it["lastTransitionTime"]));
        let at = at.map(|it| format!(" — {it}")).unwrap_or_default();
        lines.push(format!("Condition {}{at}", condition(it, 400)));
    }
    for (which, set) in [("Current", current), ("Previous", previous)] {
        if let Some(set) = set {
            lines.push(format!("{which} ReplicaSet: {}", replica_set(set)));
        }
    }
    let (context, namespace, name) = (quoted(context), quoted(namespace), quoted(name));
    lines.push(format!(
        "Read it with: kubectl --context {context} -n {namespace} rollout status deploy/{name}"
    ));
    lines.join("\n")
}

/// `web-7d9f, revision 3: 1 wanted, 0 ready, 0 available`.
fn replica_set(set: &Value) -> String {
    let id = &set["metadata"];
    let revision = said(&id["annotations"][REVISION]).map(|it| format!(", revision {it}"));
    format!(
        "{}{}: {} wanted, {} ready, {} available",
        text(&id["name"]),
        revision.unwrap_or_default(),
        count(&set["spec"]["replicas"]),
        count(&set["status"]["readyReplicas"]),
        count(&set["status"]["availableReplicas"])
    )
}

/// Pods as their rows say them, and the first of them that is in trouble. `None` of none.
pub(super) fn pods(table: &Table, of: &str) -> Option<(String, Option<String>)> {
    let mut rows: Vec<_> = table.rows.iter().collect();
    rows.sort_by(|a, b| a.id().cmp(&b.id()));
    let pods = rows.iter().filter_map(|it| Some((it.name(), Pod::of(it, &table.columns)?)));
    let pods: Vec<_> = pods.collect();
    if pods.is_empty() {
        return None;
    }
    let mut lines = vec![format!("Pods of {of}:")];
    for (name, pod) in pods.iter().take(PODS) {
        let mut line = match pod.failure() {
            Some(failure) => format!("{name}: {failure}"),
            None => format!("{name}: {}", pod.status),
        };
        if let Some((ready, all)) = pod.ready {
            line = format!("{line}, {ready}/{all} ready");
        }
        if let Some(restarts) = pod.restarts.filter(|it| *it > 0) {
            line = format!("{line}, {restarts} restarts");
        }
        lines.push(line);
    }
    if pods.len() > PODS {
        lines.push(format!("… {} more", pods.len() - PODS));
    }
    let bad = pods.iter().find(|(_, pod)| pod.is_failing() || pod.status == "Pending");
    Some((lines.join("\n"), bad.map(|it| it.0.to_string())))
}
