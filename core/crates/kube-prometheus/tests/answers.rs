//! The same queries as Swift's (docs/rust-answers.md, `kubernetes`), character for character:
//! Swift's are asked of real servers every day, and ours can't be tried against one here.
//!
//! What a chart asks is the same; what its answers are called on the way isn't. So before the
//! two are compared a query is taken apart where it is a union, and its parts and the names
//! of the queries are called as they are here ([`OURS`]). Two things more differ on purpose
//! everywhere, and are taken out in the same way:
//!
//! - A query that is one part here still carries its name, so that one reader reads both.
//!   Swift sends it bare.
//! - What the namespaces use together and each is one query here, and two in Swift, which
//!   wants the first before it knows of which it asks the second.
//!
//! A single query that is meant to be another is in the file's `.differs.jsonl`, with why.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use overterm_answers::{load, text};
use overterm_kube_prometheus::answer::{Answer, Series};
use overterm_kube_prometheus::overview::{self, Overview, Source, Volume};
use overterm_kube_prometheus::page::{By, Counted, Page, Ranking, Subject, Topic};
use overterm_kube_prometheus::profile::{GpuLabels, Outcome, Probe, Profile};
use overterm_kube_prometheus::query::{PART, Resource};
use overterm_kube_prometheus::reads::Reading;
use overterm_kube_prometheus::saved::{self, Of};
use overterm_kube_prometheus::service::Service;
use overterm_kube_prometheus::sizing;
use overterm_kube_prometheus::span::{Range, Span};
use serde_json::{Value, json};

/// The end of every stretch here.
const NOW: i64 = 1_800_000_000;

/// What Swift calls something, and what it is called here.
const OURS: [(&str, &str); 19] = [
    ("cpuPeak", "peaks"),
    ("rss", "resident"),
    ("cpuTop", "cpu-largest"),
    ("memoryTop", "memory-largest"),
    ("fs", "storage"),
    ("oom", "out-of-memory"),
    ("hpa", "scaler"),
    ("hpaMetrics", "scaler-metrics"),
    ("topCPU", "cpu-of-pods"),
    ("topMemory", "memory-of-pods"),
    ("nodeNetwork", "node-network"),
    ("gpu", "gpus"),
    ("volumeUsed", "used"),
    ("volumeCapacity", "capacity"),
    ("volumeAvailable", "free"),
    ("volumeFill", "fills"),
    ("cpu", "usage"),
    ("memory", "usage"),
    ("each.cpu", "each"),
];

/// The same of a union's parts, by the query they are in.
const PARTS: [(&str, &str, &str); 12] = [
    ("network", "rx", "received"),
    ("network", "tx", "sent"),
    ("network", "drops", "dropped"),
    ("node-network", "rx", "received"),
    ("node-network", "tx", "sent"),
    ("storage", "usage", "used"),
    ("gpus", "util", "busy"),
    ("gpus", "temp", "heat"),
    ("cpu", "request", "requests"),
    ("memory", "request", "requests"),
    ("shares", "request", "requests"),
    ("shares", "limit", "limits"),
];

fn ours(name: &str) -> &str {
    OURS.iter().find(|(swift, _)| *swift == name).map_or(name, |(_, ours)| ours)
}

/// A union's parts with their names, as they stand in it; one of `alone` for what is none.
fn parts(query: &str, alone: &str) -> Vec<(String, String)> {
    let mut parts = Vec::new();
    let mut rest = query;
    while let Some(within) = rest.strip_prefix("label_replace(") {
        let Some(end) = closing(within) else { break };
        let end_of_name = "\",\"\",\"\"";
        let Some((part, name)) = within[..end]
            .strip_suffix(end_of_name)
            .and_then(|within| within.rsplit_once(&format!(",\"{PART}\",\"")))
        else {
            break;
        };
        parts.push((name.to_owned(), part.to_owned()));
        match within[end + 1..].strip_prefix(" or ") {
            Some(more) => rest = more,
            None if within[end + 1..].is_empty() => return parts,
            None => break,
        }
    }
    vec![(alone.to_owned(), query.to_owned())]
}

/// Where the parenthesis closes that was open before `text`.
fn closing(text: &str) -> Option<usize> {
    let (mut depth, mut in_quotes, mut is_escaped) = (0, false, false);
    for (at, c) in text.char_indices() {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' if in_quotes => is_escaped = true,
            '"' => in_quotes = !in_quotes,
            _ if in_quotes => {}
            '(' => depth += 1,
            ')' if depth == 0 => return Some(at),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The queries of a page, by name, each in its parts.
fn told_apart(queries: &Value) -> Value {
    let Some(queries) = queries.as_object() else { return queries.clone() };
    let each = queries.iter().map(|(id, query)| {
        let id = match id.as_str() {
            "cpu" | "memory" => id,
            id => ours(id),
        };
        let query = query.as_str().expect("a query is a text");
        let parts: Vec<_> = parts(query, "usage")
            .into_iter()
            .map(|(name, text)| {
                let renamed = PARTS.iter().find(|(of, swift, _)| *of == id && *swift == name);
                (renamed.map_or(name, |(_, _, ours)| (*ours).to_owned()), text)
            })
            .collect();
        (id.to_owned(), json!(parts))
    });
    Value::Object(each.collect())
}

/// What each server holds, by its name in the other files.
fn profiles() -> BTreeMap<String, Profile> {
    let of = |input: &Value| {
        let (named, number) = (
            |field: &str| input[field].as_str().map(str::to_owned),
            |value: &Value| value.as_u64().map(|number| number as usize),
        );
        let counted = |value: &Value| {
            let counts = value.as_object()?.iter();
            Some(counts.filter_map(|(name, count)| Some((name.clone(), number(count)?))).collect())
        };
        let gpus = input["gpus"].as_object().map(|gpus| {
            let is_apart = gpus["prefix"] == "exported_";
            let one = |apart, plain| if is_apart { apart } else { plain };
            GpuLabels {
                pod: one("exported_pod", "pod"),
                namespace: one("exported_namespace", "namespace"),
                container: one("exported_container", "container"),
                names_pods: gpus["names_pods"] == true,
                node: ["Hostname", "node"].into_iter().find(|label| gpus["node"] == *label),
                has_instances: gpus["mig"] == true,
            }
        });
        Profile {
            metrics: counted(&input["metrics"]),
            cadvisor_path: named("path"),
            cadvisor_job: named("job"),
            is_cadvisor_twice: input["twice"] == true,
            states_job: named("states_job"),
            node_label: ["node", "instance"].into_iter().find(|it| input["node_label"] == *it),
            scrape: input["scrape"].as_i64(),
            gpus,
            namespaces: counted(&input["namespaces"]).unwrap_or_default(),
            ..Profile::default()
        }
    };
    let answers = load("kubernetes", "prometheus-profile");
    let profiles = answers.cases().iter();
    profiles.map(|case| (text(&case.input, "name").to_owned(), of(&case.input))).collect()
}

/// The stretch of a case, which ends at [`NOW`].
fn span(input: &Value) -> Span {
    let number = |field: &str| input[field].as_i64().expect("a number");
    Span { start: NOW - number("length"), end: NOW, step: number("step") }
}

fn names(value: &Value) -> Vec<String> {
    let names = value.as_array().into_iter().flatten();
    names.map(|name| name.as_str().expect("a name").to_owned()).collect()
}

fn subject(of: &Value) -> Subject {
    let name = text(of, "name").to_owned();
    let namespace = || text(of, "namespace").to_owned();
    match text(of, "kind") {
        "Pod" => Subject::Pod {
            namespace: namespace(),
            name,
            has_cpu_limit: of["cpu_limit"] == true,
            is_on_nodes_network: of["nodes_network"] == true,
        },
        "Node" => Subject::Node(name),
        "Namespace" => Subject::Namespace(name),
        "HorizontalPodAutoscaler" => Subject::Scaler { namespace: namespace(), name },
        kind => Subject::Workload {
            namespace: namespace(),
            kind: kind.into(),
            name,
            scaler: of["scaler"].as_str().map(str::to_owned),
        },
    }
}

fn source(source: Option<Source>) -> Value {
    json!(source.map(|source| match source {
        Source::Rules => "rules",
        Source::NodeExporter => "nodeExporter",
        Source::Containers => "raw",
    }))
}

/// Every chart but a person's own, as Swift calls them.
const TOPICS: [(Topic, &str); 23] = [
    (Topic::Cpu, "cpu"),
    (Topic::CpuPeaks, "cpuPeak"),
    (Topic::Memory, "memory"),
    (Topic::ResidentMemory, "rss"),
    (Topic::Throttling, "throttling"),
    (Topic::Network, "network"),
    (Topic::Storage, "fs"),
    (Topic::Restarts, "restarts"),
    (Topic::OutOfMemory, "oom"),
    (Topic::Replicas, "replicas"),
    (Topic::Revisions, "revisions"),
    (Topic::Scaler, "hpa"),
    (Topic::ScalerMetrics, "hpaMetrics"),
    (Topic::Pods, "nodePods"),
    (Topic::Conditions, "conditions"),
    (Topic::CpuOfPods, "topCPU"),
    (Topic::MemoryOfPods, "topMemory"),
    (Topic::Phases, "phases"),
    (Topic::Quota, "quota"),
    (Topic::Idle, "idle"),
    (Topic::Disks, "disks"),
    (Topic::NodeNetwork, "nodeNetwork"),
    (Topic::Gpus, "gpu"),
];

#[test]
fn a_server_is_known_by_the_same() {
    let profiles = profiles();
    load("kubernetes", "prometheus-profile").check(|input| {
        let profile = &profiles[text(input, "name")];
        json!({
            "containers": profile.containers(""),
            "pins": profile.cadvisor_pins(),
            "states": profile.states(""),
            "version": profile.states_version(),
            "no_states": profile.has_no_states(),
            "rule": profile.cpu_rule(),
            "container_rules": profile.has_container_rules(),
            "node_rules": profile.has_node_rules(),
            "node_exporter": profile.has_node_exporter(),
            "knows_nodes": profile.knows_nodes(),
            "gpus": profile.has_gpus(),
            "throttling": profile.has_throttling(),
            "scrape": profile.scrape(),
            "node_label": profile.label_of_node(),
        })
    });
}

#[test]
fn it_is_found_out_by_the_same_questions() {
    // Two jobs say what cAdvisor does, as one of the questions says back.
    let asked = |job: &str| {
        let mut probe = Probe::new();
        let mut asked = BTreeMap::new();
        for name in ["what", "twice", "scrape", "oldest", "gpus"] {
            let query = probe.query().expect(name);
            asked.insert(name, query);
            let of = |label: &str, value: &str| Series {
                labels: [(label.to_owned(), value.to_owned())].into(),
                points: vec![(0, 1.0)],
            };
            let series = match name {
                "what" => ["DCGM_FI_DEV_FB_USED", "prometheus_tsdb_lowest_timestamp_seconds"]
                    .map(|metric| of("__name__", metric))
                    .into(),
                "twice" => {
                    let mut series = of("job", job);
                    series.labels.insert(PART.into(), "cadvisor".into());
                    vec![series]
                }
                _ => vec![of("x", "")],
            };
            let answer = Answer { series, ..Answer::default() };
            let is_over = matches!(probe.heard(Ok(&answer)), Some(Outcome::Profile { .. }));
            assert_eq!(is_over, name == "gpus", "{name}");
        }
        asked
    };
    load("kubernetes", "prometheus-probe").check(|input| {
        let job = input["job"].as_str().unwrap_or("kubelet");
        json!(asked(job)[text(input, "asks")])
    });
}

#[test]
fn a_page_asks_the_same() {
    let profiles = profiles();
    let topics: BTreeSet<_> = TOPICS.iter().map(|(topic, _)| *topic).collect();
    load("kubernetes", "prometheus-page").check_normalized(
        |mut answer| {
            answer["queries"] = told_apart(&answer["queries"]);
            answer
        },
        |input| {
            let subject = subject(&input["of"]);
            let page = Page { subject: &subject, topics: &topics, span: span(input), saved: &[] };
            let mut ranking = Ranking::default();
            for (topic, name) in [(Topic::Cpu, "cpu"), (Topic::Memory, "memory")] {
                ranking.names.insert(topic, names(&input["largest"][name]));
            }
            let plan = page.plan(&profiles[text(input, "profile")], Some(&ranking));
            let mut refused: Vec<_> = TOPICS
                .iter()
                .filter(|(topic, _)| plan.refused.contains_key(topic))
                .map(|(_, name)| *name)
                .collect();
            refused.sort_unstable();
            let queries: BTreeMap<_, _> =
                plan.queries.iter().map(|query| (query.id.clone(), query.text.clone())).collect();
            assert_eq!(queries.len(), plan.queries.len(), "each has a name of its own");
            let instant: Vec<_> =
                plan.queries.iter().filter(|query| query.is_instant).map(|it| &*it.id).collect();
            let by = plan.by.map(|by| match by {
                By::Rule => "rule",
                By::Owner => "owner",
                By::Name => "name",
            });
            json!({
                "queries": queries,
                "instant": instant,
                "refused": refused,
                "from": source(plan.source),
                "by": by,
            })
        },
    );
}

#[test]
fn the_largest_are_found_by_the_same() {
    let profiles = profiles();
    let topics = [Topic::Cpu, Topic::Memory].into();
    load("kubernetes", "prometheus-ranking").check(|input| {
        let subject = subject(&input["of"]);
        let profile = &profiles[text(input, "profile")];
        let page = Page { subject: &subject, topics: &topics, span: span(input), saved: &[] };
        let number = |field: &str| input["counted"][field].as_u64().map(|number| number as usize);
        let counted =
            number("pods").zip(number("series")).map(|(pods, series)| Counted { pods, series });
        // Swift says what it would ask of a count that allows it, for nobody has counted yet.
        let is_counted = !input["counted"].is_null();
        let assumed = (!is_counted).then(|| Counted { pods: 1, series: all_series(profile) });
        let ranked = page.ranking(profile, counted.or(assumed));
        let queries = ranked.map(|ranked| {
            let queries = ranked.queries.into_iter();
            queries.map(|query| (query.id.into_owned(), query.text)).collect::<BTreeMap<_, _>>()
        });
        let count = (!is_counted).then(|| {
            page.count(profile).or_else(|| page.count_namespace(profile).map(|(_, query)| query))
        });
        let skipped = queries.as_ref().map(|queries| match queries.contains_key("memory") {
            true => vec![],
            false => vec!["memory"],
        });
        json!({ "queries": queries, "count": count.flatten(), "skipped": skipped })
    });
}

/// As many as Swift takes a workload to have before they are counted.
fn all_series(profile: &Profile) -> usize {
    profile.count("container_cpu_usage_seconds_total").unwrap_or(0)
}

/// What an [`Overview`] asks, in its parts, by the name of the number.
fn of_overview(overview: &Overview) -> Value {
    let of = |(resource, query): &(Resource, String)| {
        let name = match resource {
            Resource::Cpu => "cpu",
            Resource::Memory => "memory",
        };
        (name.to_owned(), json!(parts(query, "")))
    };
    Value::Object(overview.queries.iter().map(of).collect())
}

/// What Swift asks for a cluster: a list of names and queries, as it sends them.
fn of_cluster(asked: &Value) -> Value {
    let mut all: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    for one in asked.as_array().expect("a list") {
        let (Some(measure), Some(query)) = (one[0].as_str(), one[1].as_str()) else {
            panic!("not a name and a query: {one}");
        };
        let resource = if measure.contains("cpu") { "cpu" } else { "memory" };
        for (name, text) in parts(query, measure) {
            let name = match name.strip_prefix("each.").unwrap_or(&name) {
                "cpu" | "memory" => "usage".to_owned(),
                name => name.trim_start_matches(resource).to_lowercase(),
            };
            all.entry(resource).or_default().push((name, text));
        }
    }
    json!(all)
}

#[test]
fn a_cluster_is_asked_the_same() {
    let profiles = profiles();
    let answers = load("kubernetes", "prometheus-cluster");
    let normalized = |mut answer: Value| {
        if answer["asked"].is_array() {
            answer["asked"] = of_cluster(&answer["asked"]);
        }
        answer
    };
    answers.check_normalized(normalized, |input| {
        let profile = &profiles[text(input, "profile")];
        let span = span(input);
        let mut answer = json!({});
        let overview = match text(input, "chart") {
            "cluster" => profile.cluster(&span),
            "nodes" => profile.nodes(&span),
            _ => {
                let (picked, largest) = (names(&input["picked"]), names(&input["largest"]));
                let ranking = profile.largest_namespaces(&span, &picked).map(|(query, _)| query);
                answer["ranking"] = json!(ranking);
                profile.namespaces(&span, &picked, &largest)
            }
        };
        answer["asked"] = of_overview(&overview);
        // Swift calls both what they use.
        if let Some(parts) = answer["asked"].get_mut("cpu").and_then(Value::as_array_mut) {
            for part in parts.iter_mut().filter(|part| part[0] == "total" || part[0] == "each") {
                part[0] = json!("usage");
            }
        }
        answer["refused"] = json!(overview.refused.is_some());
        answer["from"] = source(overview.source);
        answer
    });
}

#[test]
fn a_volume_is_asked_the_same() {
    let normalized = |answer: Value| {
        let mut all = Vec::new();
        for one in answer.as_array().expect("a list") {
            let (Some(name), Some(query)) = (one[0].as_str(), one[1].as_str()) else {
                panic!("not a name and a query: {one}");
            };
            all.extend(parts(query, ours(name)));
        }
        json!(all)
    };
    load("kubernetes", "prometheus-volumes").check_normalized(normalized, |input| {
        if let Some(claim) = input["claim"].as_str() {
            let volume = Volume { namespace: text(input, "namespace"), claim };
            let inodes = volume.inodes();
            return json!([["", volume.filled()], ["", volume.fills()], ["inodes", inodes]]);
        }
        let namespaces = names(&input["namespaces"]);
        json!([["", overview::volumes(&namespaces).expect("they are few")]])
    });
}

#[test]
fn what_pods_ask_for_is_asked_the_same() {
    let profiles = profiles();
    let normalized = |answer: Value| {
        let query = answer.as_str().expect("a query");
        told_apart(&json!({ "shares": query }))
    };
    load("kubernetes", "prometheus-shares").check_normalized(normalized, |input| {
        json!(profiles[text(input, "profile")].shares(text(input, "namespace")))
    });
}

#[test]
fn a_persons_own_is_filled_in_the_same() {
    let answers = load("kubernetes", "prometheus-saved");
    let of = |query: &str, input: &Value| {
        let of = Of {
            namespace: text(input, "namespace"),
            kind: text(input, "kind"),
            name: text(input, "name"),
            window: input["window"].as_i64().expect("a number"),
        };
        saved::fill(query, &of).ok()
    };
    answers.check(|input| json!(of(text(input, "query"), input)));
    let any = &answers.cases()[0].input;
    answers.survives("query", 64, |query| of(query, any));
}

#[test]
fn a_stretch_is_the_same() {
    load("kubernetes", "prometheus-span").check(|input| {
        let number = |field: &str| input[field].as_i64().expect("a number");
        let scrape = number("scrape");
        let (span, again) = match input["range"].as_str() {
            Some(range) => {
                let range = match range {
                    "live" => Range::Live,
                    "hour" => Range::Hour,
                    "sixHours" => Range::SixHours,
                    "day" => Range::Day,
                    "week" => Range::Week,
                    other => panic!("no such range: {other}"),
                };
                (range.span(scrape, number("now")), Some(range.again(scrape)))
            }
            None => {
                let start = number("start");
                let span = Span::picked(start, start + number("length"), scrape);
                (span.expect("a minute or more"), None)
            }
        };
        let points = span.points();
        json!({
            "start": span.start,
            "end": span.end,
            "step": span.step,
            "points": points,
            "again": again,
        })
    });
}

#[test]
fn a_service_is_the_same() {
    load("kubernetes", "prometheus-service").check(|input| {
        let setting = input.as_str().expect("a setting");
        json!(Service::of_setting(setting).map(|service| json!({
            "service": service.to_string(),
            "paths": service.paths(),
            "accepts": service.accepts(),
        })))
    });
}

#[test]
fn it_is_asked_at_the_same_paths() {
    let service = Service::of_setting("monitoring/prometheus:9090").unwrap();
    load("kubernetes", "prometheus-path").check(|input| {
        let query = text(input, "query");
        let ask = match input["length"].is_null() {
            true => service.instant(query, input["at"].as_i64()),
            false => service.range(query, &span(input)),
        };
        json!(ask.path)
    });
}

/// What Swift calls what is read for a request, and what it is called here.
const SIZED: [(&str, &str); 8] = [
    ("cpu50", "cpu-p50"),
    ("cpu95", "cpu-p95"),
    ("cpuMax", "cpu-max"),
    ("memory95", "memory-p95"),
    ("memoryMax", "memory-max"),
    ("oom", "out-of-memory"),
    ("cpuRequest", "cpu-asked"),
    ("memoryRequest", "memory-asked"),
];

/// A server that keeps only so much.
fn keeping(input: &Value) -> Profile {
    let profile = input["profile"].as_str().map(|name| profiles().remove(name).expect("a server"));
    let kept_from = input["kept"].as_i64().map(|kept| NOW - kept);
    Profile { kept_from, ..profile.unwrap_or_default() }
}

/// The queries of a plan as Swift calls them.
fn sized(plan: &overterm_kube_prometheus::page::Plan) -> BTreeMap<&'static str, String> {
    let name = |id: &str| SIZED.iter().find(|(_, ours)| *ours == id).expect("a name").0;
    plan.queries.iter().map(|query| (name(&query.id), query.text.clone())).collect()
}

#[test]
fn seven_days_are_asked_for_the_same() {
    load("kubernetes", "prometheus-sizing").check(|input| {
        let (profile, subject) = (keeping(input), subject(&input["of"]));
        let span = sizing::span(&profile, NOW);
        let mut whose = Ranking::default();
        if input["pods"].is_array() {
            whose.names.insert(Topic::Pods, names(&input["pods"]));
        }
        let plan = sizing::plan(&subject, &profile, span, &whose);
        let whose = sizing::whose(&subject, &profile, span);
        // It is said beside the numbers too.
        let is_of_an_hour = whose.as_ref().is_some_and(|(_, note)| note.is_some());
        let pods = whose.filter(|_| input["pods"].is_null()).map(|(query, _)| query);
        let is_too_short = span.length() == 0;
        json!({
            "window": span.length(),
            "queries": sized(&plan),
            "pods": pods,
            "refused": !plan.refused.is_empty(),
            "from": source(plan.source),
            "by": plan.by.filter(|_| !is_too_short).map(|by| match by {
                By::Rule => "rule",
                By::Owner => "owner",
                By::Name => "name",
            }),
            "is_of_an_hour": is_of_an_hour,
        })
    });
}

#[test]
fn seven_days_of_a_namespace_are_asked_for_the_same() {
    // Where nobody can say whose the pods are nothing more is asked, in Swift neither.
    let without_owners = |mut answer: Value| {
        if answer["owners"].is_null() {
            answer = json!({ "owners": null });
        }
        answer
    };
    let answers = load("kubernetes", "prometheus-sizing-namespace");
    answers.check_normalized(without_owners, |input| {
        let profile = keeping(input);
        let subject = Subject::Namespace(text(input, "namespace").into());
        let span = sizing::span(&profile, NOW);
        let count = input["pods"].as_u64().expect("a number");
        let mut whose = Ranking::default();
        whose.names.insert(Topic::Pods, (0..count).map(|at| format!("p-{at}")).collect());
        let owners = sizing::whose(&subject, &profile, span).map(|(query, _)| query);
        let plan = sizing::plan(&subject, &profile, span, &whose);
        assert!(owners.is_some() || !plan.refused.is_empty());
        json!({ "owners": owners, "refused": !plan.refused.is_empty(), "queries": sized(&plan) })
    });
}

#[test]
fn as_much_is_read_as_there_is() {
    load("kubernetes", "sizing-window").check(|input| {
        let span = sizing::span(&keeping(input), NOW);
        let is_some = span.length() > 0;
        json!(is_some.then(|| json!({ "window": span.length(), "said": sizing::said(&span) })))
    });
}

/// What was read, by Swift's names of it. `labels`: what stands before the number in a row.
fn reading(answers: &Value, labels: &[&str]) -> Reading {
    let mut reading = Reading::default();
    for (name, rows) in answers.as_object().expect("answers") {
        let (_, id) = SIZED.iter().find(|(swift, _)| swift == name).expect("a name");
        let line = |row: &Value| Series {
            labels: labels.iter().enumerate().map(label_of(row)).collect(),
            points: vec![(NOW * 1_000, row[labels.len()].as_f64().expect("a number"))],
        };
        let rows = rows.as_array().expect("rows").iter().map(line).collect();
        reading.answers.insert((*id).into(), Arc::new(rows));
    }
    reading
}

fn label_of(row: &Value) -> impl Fn((usize, &&str)) -> (String, String) + '_ {
    |(at, label)| ((*label).to_owned(), row[at].as_str().expect("a label").to_owned())
}

#[test]
fn each_container_has_its_highest_pods_figures() {
    load("kubernetes", "sizing-figures").check_normalized(as_floats, |input| {
        let figures = sizing::figures(&reading(input, &["container"]));
        let one = |of: &sizing::Figures| {
            json!({
                "container": of.container, "cpu50": of.cpu_p50, "cpu95": of.cpu_p95, "cpuMax": of.cpu_max,
                "memory95": of.memory_p95, "memoryMax": of.memory_max, "oom": of.ran_out,
            })
        };
        json!(figures.iter().map(one).collect::<Vec<_>>())
    });
}

/// `1` and `1.0` are one number.
fn as_floats(value: Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64()),
        Value::Array(all) => all.into_iter().map(as_floats).collect(),
        Value::Object(all) => {
            Value::Object(all.into_iter().map(|(name, value)| (name, as_floats(value))).collect())
        }
        value => value,
    }
}

#[test]
fn a_cluster_is_read_in_the_same_steps() {
    load("kubernetes", "prometheus-span-of-cluster").check(|input| {
        let range = Range::ALL.into_iter().find(|range| range.to_string() == text(input, "range"));
        let range = range.expect("a range");
        let span = range.span_of_cluster(input["now"].as_i64().expect("a number"));
        json!({
            "start": span.start, "end": span.end, "step": span.step,
            "again": range.again_of_cluster(), "step_of_nodes": span.in_cells().step,
        })
    });
}
