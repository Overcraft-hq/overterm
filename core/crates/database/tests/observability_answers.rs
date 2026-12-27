//! `overterm_database::observability` against what Swift answered
//! (`Tests/Answers/database`, `DatabaseObservabilityAnswerTests`).

use std::collections::BTreeMap;

use jiff::tz::{Offset, TimeZone};
use overterm_answers::text;
use overterm_database::connection::Kind;
use overterm_database::number::swift_text;
use overterm_database::observability::{
    self as obs, LogLevel, MetricSeries, Payload, Refresh, TimeRange,
};
use overterm_database::result::QueryResult;
use serde_json::{Value, json};

fn result(r: &QueryResult) -> Value {
    json!({"columns": r.columns, "rows": r.rows, "truncated": r.truncated})
}

fn series(list: &[MetricSeries]) -> Value {
    json!(
        list.iter()
            .map(|it| json!({
                "labels": it.labels,
                "points": it.points.iter().map(|p| json!([swift_text(p.time), swift_text(p.value)])).collect::<Vec<_>>(),
                "id": it.id(),
            }))
            .collect::<Vec<_>>()
    )
}

fn labels(input: &Value) -> BTreeMap<String, String> {
    input["labels"]
        .as_object()
        .map(|it| {
            it.iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn data(input: &Value) -> &[u8] {
    text(input, "data").as_bytes()
}

fn number(input: &Value, field: &str) -> f64 {
    obs_double(text(input, field))
}

/// A time as a Swift `Date` holds it: from 2001, so 59.9 comes back 59.89999997615814.
fn date(seconds: f64) -> f64 {
    (seconds - 978_307_200.0) + 978_307_200.0
}

fn obs_double(text: &str) -> f64 {
    match text {
        "nan" => f64::NAN,
        "inf" => f64::INFINITY,
        "-inf" => f64::NEG_INFINITY,
        _ => text.parse().unwrap_or(0.0),
    }
}

fn kind(input: &Value) -> Kind {
    Kind::from_raw(text(input, "kind")).expect("a kind")
}

#[test]
fn ranges() {
    let zone = TimeZone::system();
    overterm_answers::load("database", "observability-ranges").check(|input| {
        let range = TimeRange::ALL.into_iter().find(|it| it.raw_value() == text(input, "range")).expect("a range");
        json!({"id": range.id(), "seconds": swift_text(range.seconds()), "title": range.title(&zone), "phrase": range.phrase(&zone), "step": range.step()})
    });
    let zone = TimeZone::fixed(Offset::from_seconds(10800).expect("an offset"));
    overterm_answers::load("database", "observability-custom").check(|input| {
        let range = TimeRange::between(date(number(input, "start")), date(number(input, "end")));
        let TimeRange::Custom { start, end } = range else { return Value::Null };
        json!({
            "from": swift_text(start), "to": swift_text(end), "id": range.id(), "seconds": swift_text(range.seconds()),
            "step": range.step(), "span": obs::span(start, end, &zone),
        })
    });
    overterm_answers::load("database", "observability-refresh").check(|input| {
        let refresh =
            Refresh::ALL.into_iter().find(|it| it.id() == text(input, "id")).expect("a refresh");
        json!({"seconds": refresh.seconds(), "title": refresh.title()})
    });
}

#[test]
fn levels_and_trace_ids() {
    overterm_answers::load("database", "observability-levels").check(|input| {
        json!(LogLevel::of(text(input, "line"), &labels(input)).map(LogLevel::name))
    });
    overterm_answers::load("database", "observability-trace-ids")
        .check(|input| json!(obs::trace_id(text(input, "line"), &labels(input))));
}

#[test]
fn parsing() {
    let proms = overterm_answers::load("database", "observability-prometheus");
    proms.check(|input| match obs::prometheus(data(input)) {
        Ok(found) => json!({"series": series(&found), "rows": result(&obs::result(&Payload::Series(found.clone()), 1))}),
        Err(error) => json!({"error": error}),
    });
    proms.survives("data", 32, |it| obs::prometheus(it.as_bytes()));
    let lokis = overterm_answers::load("database", "observability-loki");
    lokis.check(|input| match obs::loki(data(input)) {
        Ok(payload) => {
            let mut answer = json!({"rows": result(&obs::result(&payload, 3))});
            if let Payload::Logs(lines) = &payload {
                answer["lines"] = json!(
                    lines
                        .iter()
                        .map(|it| json!({
                            "nanos": it.nanos.to_string(), "labels": it.labels, "line": it.line, "index": it.index,
                            "level": it.level().map(LogLevel::name), "trace": it.trace_id(),
                        }))
                        .collect::<Vec<_>>()
                );
            }
            answer
        }
        Err(error) => json!({"error": error}),
    });
    lokis.survives("data", 32, |it| obs::loki(it.as_bytes()));
    overterm_answers::load("database", "observability-names")
        .check(|input| json!(obs::names(data(input)).ok()));
}

#[test]
fn tempo() {
    overterm_answers::load("database", "observability-tempo-search").check(|input| {
        let found = obs::tempo_search(data(input)).unwrap_or_default();
        json!({
            "traces": found.iter().map(|it| json!({"id": it.id, "service": it.service, "name": it.name, "start": swift_text(it.start), "ms": swift_text(it.duration_ms)})).collect::<Vec<_>>(),
            "rows": result(&obs::result(&Payload::Traces(found.clone()), 10)),
        })
    });
    overterm_answers::load("database", "observability-tempo-tags")
        .check(|input| json!(obs::tempo_tags(data(input)).unwrap_or_default()));
    overterm_answers::load("database", "observability-tempo-values")
        .check(|input| json!(obs::tempo_values(data(input)).unwrap_or_default()));
    let traces = overterm_answers::load("database", "observability-tempo-trace");
    traces.check(|input| match obs::tempo_trace(data(input), "abc", &mut || "made".into()) {
        Ok(trace) => json!({
            "spans": trace.spans.iter().map(|it| json!({
                "id": it.id, "parent": it.parent, "service": it.service, "name": it.name, "kind": it.kind, "start": it.start_nanos.to_string(),
                "end": it.end_nanos.to_string(), "failed": it.failed, "attributes": it.attributes.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "services": trace.services(), "duration": swift_text(trace.duration_ms()), "rows": result(&obs::result(&Payload::Trace(trace.clone()), 10)),
        }),
        Err(error) => json!({"error": error}),
    });
    traces.survives("data", 32, |it| obs::tempo_trace(it.as_bytes(), "abc", &mut || "made".into()));
    overterm_answers::load("database", "observability-hex-ids")
        .check(|input| json!(obs::hex_id(text(input, "text"))));
}

#[test]
fn targets_alerts_and_numbers() {
    overterm_answers::load("database", "observability-targets")
        .check(|input| obs::targets(data(input)).map(|it| result(&it)).unwrap_or(Value::Null));
    overterm_answers::load("database", "observability-alerts")
        .check(|input| obs::alerts(data(input)).map(|it| result(&it)).unwrap_or(Value::Null));
    overterm_answers::load("database", "observability-numbers")
        .check(|input| json!(obs::format(number(input, "value"))));
    overterm_answers::load("database", "observability-durations")
        .check(|input| json!(obs::milliseconds(number(input, "ms"))));
    overterm_answers::load("database", "observability-timestamps")
        .check(|input| json!(obs::timestamp(date(number(input, "seconds")))));
}

#[test]
fn console_text() {
    overterm_answers::load("database", "observability-statements").check(|input| {
        json!(
            obs::statements(text(input, "text"))
                .iter()
                .map(|it| json!([it.start, it.end - it.start]))
                .collect::<Vec<_>>()
        )
    });
    overterm_answers::load("database", "observability-subjects").check(|input| {
        let query = text(input, "query");
        json!({"clean": obs::clean(query), "subject": obs::subject(query, kind(input))})
    });
    overterm_answers::load("database", "observability-completion").check(|input| {
        let names: Vec<String> = input["names"].as_array().map(|it| it.iter().filter_map(|n| n.as_str().map(String::from)).collect()).unwrap_or_default();
        match obs::complete(text(input, "before"), kind(input), &names) {
            Some((typed, candidates)) => json!({
                "typed": typed,
                "candidates": candidates.iter().map(|it| json!([it.label, it.insert, it.kind.name(), it.detail])).collect::<Vec<_>>(),
            }),
            None => Value::Null,
        }
    });
}
