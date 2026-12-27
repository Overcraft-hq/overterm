//! The same numbers as Swift's (docs/rust-answers.md, `kubernetes`): what a container should
//! ask for, when a volume is full, how hot a node was.

use std::collections::BTreeMap;
use std::sync::Arc;

use overterm_answers::{load, text};
use overterm_chart::Point;
use overterm_kube_charts::sizing::{self, Order, Suggestion};
use overterm_kube_charts::strip::Strip;
use overterm_kube_charts::volume;
use overterm_kube_charts::{page, text};
use overterm_kube_metrics::objects::{Container, Share};
use overterm_kube_metrics::quantity;
use overterm_kube_prometheus::answer::Series;
use overterm_kube_prometheus::query::Resource;
use overterm_kube_prometheus::reads::Reading;
use overterm_kube_prometheus::sizing::{Figures, cpu_request, memory_request, rows};
use overterm_kube_prometheus::span::Span;
use serde_json::{Value, json};

/// In milliseconds.
const NOW: i64 = 1_800_000_000_000;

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
fn the_same_is_suggested() {
    load("kubernetes", "sizing-suggestion").check_normalized(as_floats, |input| {
        let (p95, most) = (input["cpu95"].as_f64(), input["memoryMax"].as_f64());
        let figures = Figures { cpu_p95: p95, memory_max: most, ..Figures::default() };
        let suggestion = Suggestion::of(&figures);
        let memory = suggestion.memory.map(sizing::memory_quantity);
        json!({
            "cpu": suggestion.cpu.map(sizing::cpu_quantity), "memory": memory, "limit": memory,
            "cores": p95.map(cpu_request), "bytes": most.map(memory_request),
        })
    });
}

#[test]
fn a_manifest_says_the_same() {
    load("kubernetes", "sizing-manifest").check(|input| {
        let number = |value: &Value| value.as_str().and_then(quantity::read);
        let one = |of: &Value| Suggestion {
            container: text(of, "name").into(),
            cpu: number(&of["cpu"]),
            memory: number(&of["memory"]),
        };
        let suggested: Vec<_> = input["suggested"].as_array().unwrap().iter().map(one).collect();
        let may = Share { cpu: input["limit"].as_f64(), memory: None };
        let app = Container { name: "app".into(), may, ..Container::default() };
        let span = Span { start: 0, end: input["window"].as_i64().unwrap(), step: 300 };
        json!(sizing::manifest(&suggested, &[app], &span))
    });
}

#[test]
fn a_namespaces_rows_are_the_same() {
    load("kubernetes", "sizing-rows").check(|input| {
        let line = |labels: &[(&str, &Value)], value: f64| Series {
            labels: labels
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.as_str().unwrap().to_owned()))
                .collect(),
            points: vec![(NOW, value)],
        };
        let mut reading = Reading::default();
        let small = |owner: &Value| json!(owner[1].as_str().unwrap().to_lowercase());
        let owners = input["owners"].as_array().unwrap().iter().map(|owner| {
            let kind = small(owner);
            line(&[("pod", &owner[0]), ("workload_type", &kind), ("workload", &owner[2])], 1.0)
        });
        reading.answers.insert("whose".into(), Arc::new(owners.collect()));
        for (swift, id) in [
            ("cpu95", "cpu-p95"),
            ("memoryMax", "memory-max"),
            ("cpuRequest", "cpu-asked"),
            ("memoryRequest", "memory-asked"),
        ] {
            let all = input["answers"][swift].as_array().into_iter().flatten();
            let of = |row: &Value| {
                line(&[("pod", &row[0]), ("container", &row[1])], row[2].as_f64().unwrap())
            };
            reading.answers.insert(id.into(), Arc::new(all.map(of).collect()));
        }
        let mut rows = rows(&reading);
        Order::Memory.sort(&mut rows);
        let by_memory = sizing::csv(&rows);
        Order::Cpu.sort(&mut rows);
        json!({
            "cpu": sizing::csv(&rows), "memory": by_memory,
            "said": rows.iter().map(sizing::name).collect::<Vec<_>>(),
            "total": sizing::too_much(&rows),
        })
    });
}

#[test]
fn a_volume_is_full_at_the_same_time() {
    load("kubernetes", "volume-forecast").check_normalized(as_floats, |input| {
        let number = |name: &str| input[name].as_f64();
        if input.get("capacity").is_none() {
            let chip = volume::forecast(number("available"), number("rate"));
            return json!(chip.map(|it| json!({ "said": it.text, "is_alert": it.is_alert })));
        }
        let [value, rate, capacity, ahead] =
            ["value", "rate", "capacity", "ahead"].map(|name| number(name).unwrap());
        let end = NOW + ahead as i64 * 1_000;
        let to = volume::projection((NOW, value), rate, capacity, end);
        json!(to.map(|(at, value)| json!([(at - NOW) / 1_000, value])))
    });
}

#[test]
fn a_row_of_cells_is_the_same() {
    let points = |points: &Value| -> Vec<Point> {
        let point = |point: &Value| {
            (NOW + (point[0].as_f64().unwrap() * 1e3) as i64, point[1].as_f64().unwrap())
        };
        points.as_array().unwrap().iter().map(point).collect()
    };
    load("kubernetes", "heat-strip").check_normalized(as_floats, |input| {
        let whole = input["whole"].as_f64();
        let strip = match input["runs"].as_array() {
            Some(runs) => Strip::sampled(&runs.iter().map(points).collect::<Vec<_>>(), whole),
            None => {
                let start = NOW - input["length"].as_i64().unwrap() * 1_000;
                Strip::over(&points(&input["points"]), whole, start, NOW)
            }
        };
        let said = |strip: Strip| {
            let cells = strip.cells.iter().enumerate();
            let cells =
                cells.filter_map(|(at, part)| Some(json!([at, (part.as_ref()? * 1e5).round()])));
            json!({ "cells": cells.collect::<Vec<_>>(), "end": (strip.end - NOW) / 1_000 })
        };
        json!(strip.map(said))
    });
}

#[test]
fn what_is_used_is_the_same_part_of_what_is_asked_for() {
    load("kubernetes", "usage-shares").check(|input| {
        let of = |resource| {
            let [used, asks, may] = ["used", "request", "limit"].map(|name| input[name].as_f64());
            let chips = page::shares(resource, used, asks, may);
            json!(chips.iter().map(|chip| json!([chip.text, chip.is_alert])).collect::<Vec<_>>())
        };
        json!({ "cpu": of(Resource::Cpu), "memory": of(Resource::Memory) })
    });
}

#[test]
fn lines_are_told_apart_by_the_same_labels() {
    load("kubernetes", "series-names").check(|input| {
        let lines: Vec<BTreeMap<String, String>> = serde_json::from_value(input.clone()).unwrap();
        json!(page::names(&lines.iter().collect::<Vec<_>>()))
    });
}

#[test]
fn an_agent_is_told_the_same_figures() {
    load("kubernetes", "line-figures").check_normalized(as_floats, |input| {
        let values = input.as_array().unwrap().iter().enumerate();
        let points: Vec<Point> =
            values.map(|(at, value)| (at as i64 * 1_000, value.as_f64().unwrap())).collect();
        let at = |(at, value): Point| json!([at / 1_000, value]);
        json!(text::figures(&points).map(|it| json!({
            "min": at(it.min), "p50": it.p50, "p95": it.p95, "max": at(it.max), "last": at(it.last),
        })))
    });
}
