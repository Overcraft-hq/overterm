//! The API client's agent tools, as far as they are pure: their
//! definitions against the bridge's list (`Tests/Answers/bridge/tools.jsonl`),
//! what an agent is told against Swift's `APIMCP`
//! (`Tests/Answers/api/agent-*.jsonl`, `APIAgentToolsAnswerTests`), a
//! response kept in the history against `APIHistoryEntry`
//! (`history-comparable.jsonl`), and the arguments as read.

use std::path::PathBuf;
use std::time::Duration;

use overterm_answers::{load, text, texts};
use overterm_api::import::parse_json_fragment;
use overterm_api::plan::Plan;
use overterm_api::protobuf::Value;
use overterm_api::request::{AuthMode, BodyMode};
use overterm_api_script::agent::{self, definitions};
use overterm_api_script::execution::RunResult;
use overterm_api_script::grpc::Outcome;
use overterm_api_script::history::{self, Entry as HistoryEntry};
use overterm_api_script::runner::{Entry, State};
use overterm_api_script::{Level, ScriptResponse, TestResult};
use serde_json::{Map, Value as Json, json};

#[test]
fn every_tool_is_the_one_that_swift_has() {
    let ours: Vec<_> = definitions().iter().map(|it| it.described()).collect();
    let swift = load("bridge", "tools");
    let theirs: Vec<_> = swift
        .cases()
        .iter()
        .map(|it| &it.answer)
        .filter(|it| it["name"].as_str().is_some_and(|name| name.starts_with("api_")))
        .collect();
    assert_eq!(theirs.len(), 6);
    for tool in &theirs {
        let own = ours.iter().find(|own| own["name"] == tool["name"]);
        assert_eq!(own, Some(*tool));
    }
    assert_eq!(ours.len(), theirs.len(), "and no other");
}

#[test]
fn secrets_taken_out() {
    load("api", "agent-redact").check(|input| {
        let secrets = texts(input, "secrets");
        let secrets: Vec<&str> = secrets.iter().map(String::as_str).collect();
        json!(agent::redact(text(input, "text"), &secrets))
    });
}

#[test]
fn headers_and_urls_masked() {
    load("api", "agent-masking").check(|input| match text(input, "piece") {
        "header" => json!(agent::masked_header(text(input, "name"), text(input, "value"))),
        _ => json!(agent::masked_url(text(input, "url"))),
    });
}

fn values(input: &Json, key: &str) -> Vec<Value> {
    input[key]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|it| Value::from_json(&parse_json_fragment(&it.to_string()).unwrap()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn grpc_reports() {
    load("api", "agent-grpc-report").check(|input| {
        let lines = |key: &str| texts(input, key);
        let outcome = Outcome {
            method: text(input, "method").into(),
            kind: input["kind"].as_str().unwrap_or_default().into(),
            sent: values(input, "sent"),
            received: values(input, "received"),
            status: input["status"].as_i64(),
            status_message: input["statusMessage"].as_str().unwrap_or_default().into(),
            headers: if input.get("headers").is_some() { lines("headers") } else { Vec::new() },
            trailers: if input.get("trailers").is_some() { lines("trailers") } else { Vec::new() },
            duration: Duration::from_secs_f64(input["duration"].as_f64().unwrap_or(0.0)),
        };
        let limit = input["limit"].as_u64().unwrap_or(20_000) as usize;
        json!(agent::grpc_report(&outcome, input["error"].as_str(), text(input, "address"), limit))
    });
}

fn response(status: u16, headers: &[(&str, &str)], body: &str) -> ScriptResponse {
    ScriptResponse {
        status,
        headers: headers.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect(),
        body: body.as_bytes().to_vec(),
        duration: 12.0,
        ..ScriptResponse::default()
    }
}

#[test]
fn history_compared() {
    load("api", "history-comparable").check(|input| {
        let mut result =
            RunResult { error: input["error"].as_str().map(str::to_owned), ..RunResult::default() };
        if let Some(status) = input["status"].as_u64() {
            let headers: Vec<(String, String)> = input["headers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|it| (it[0].as_str().unwrap().into(), it[1].as_str().unwrap().into()))
                .collect();
            let headers: Vec<(&str, &str)> =
                headers.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
            result.response =
                Some(response(status as u16, &headers, input["body"].as_str().unwrap_or("")));
        }
        let entry = HistoryEntry::new(&result, jiff::Timestamp::UNIX_EPOCH);
        json!({"comparable": entry.comparable(), "cut": entry.cut, "statusText": entry.status_text})
    });
}

#[test]
fn a_history_entrys_menu_line() {
    load("api", "history-title").check(|input| {
        let tests = input["tests"]
            .as_array()
            .map(|tests| {
                tests
                    .iter()
                    .enumerate()
                    .map(|(at, passed)| TestResult {
                        name: format!("test {at}"),
                        passed: passed.as_bool().unwrap(),
                        error: None,
                        milliseconds: 0.0,
                        is_assertion: false,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut result = RunResult {
            error: input["error"].as_str().map(str::to_owned),
            tests,
            ..RunResult::default()
        };
        if let Some(status) = input["status"].as_u64() {
            let mut answered = response(status as u16, &[], "");
            answered.duration = input["duration"].as_f64().unwrap();
            result.response = Some(answered);
        }
        let entry = HistoryEntry::new(&result, jiff::Timestamp::UNIX_EPOCH);
        json!(entry.title(|_| "<time>".into()))
    });
}

#[test]
fn a_history_keeps_twenty_and_cuts_a_long_body() {
    let long = "é".repeat(history::BODY_LIMIT + 5);
    let result = RunResult { response: Some(response(200, &[], &long)), ..RunResult::default() };
    let entry = HistoryEntry::new(&result, jiff::Timestamp::UNIX_EPOCH);
    assert!(entry.cut);
    assert_eq!(entry.body.chars().count(), history::BODY_LIMIT);
    assert!(entry.comparable().ends_with("\n… cut at 200000 characters"));
    let mut list = Vec::new();
    for _ in 0..25 {
        list = history::adding(entry.clone(), &list);
    }
    assert_eq!(list.len(), history::PER_REQUEST);
}

fn arguments(value: Json) -> Map<String, Json> {
    value.as_object().unwrap().clone()
}

#[test]
fn arguments_are_read_as_swift_reads_them() {
    assert_eq!(agent::limit(&arguments(json!({}))), 20_000);
    assert_eq!(agent::limit(&arguments(json!({"max_body_chars": 5}))), 1000);
    assert_eq!(agent::limit(&arguments(json!({"max_body_chars": 9_000_000}))), 200_000);
    assert_eq!(agent::limit(&arguments(json!({"max_body_chars": "big"}))), 20_000);
    let given = arguments(json!({"request": "", "environment": "staging"}));
    assert_eq!(agent::text(&given, "request"), None);
    assert_eq!(agent::text(&given, "environment"), Some("staging"));
    assert_eq!(
        agent::names(&arguments(json!({"ignore": "id, user.id  createdAt"})), "ignore"),
        Some(vec!["id".into(), "user.id".into(), "createdAt".into()])
    );
    assert_eq!(
        agent::names(&arguments(json!({"ignore": ["id", 3, "*"]})), "ignore"),
        Some(vec!["id".into(), "*".into()])
    );
    assert_eq!(agent::names(&arguments(json!({})), "ignore"), None);
}

#[test]
fn a_one_off_request_is_made_as_swift_makes_it() {
    assert!(agent::one_off_request(&arguments(json!({"method": "POST"}))).is_none());
    let file = agent::one_off_request(&arguments(json!({
        "url": "{{baseUrl}}/users", "method": "post",
        "headers": {"X-B": "2", "A": 1}, "body": {"name": "Ada"},
    })))
    .unwrap();
    assert_eq!(file.method(), "POST");
    assert_eq!(file.url(), "{{baseUrl}}/users");
    assert_eq!(file.auth_mode(), AuthMode::None);
    let headers: Vec<_> = file.pairs("headers").into_iter().map(|it| (it.key, it.value)).collect();
    assert_eq!(headers, [("A".into(), "1".into()), ("X-B".into(), "2".into())]);
    assert_eq!(file.body_mode(), BodyMode::Json);
    assert_eq!(file.body(BodyMode::Json).as_deref(), Some("{\n  \"name\": \"Ada\"\n}"));

    let text =
        agent::one_off_request(&arguments(json!({"url": "http://x", "body": "plain words"})))
            .unwrap();
    assert_eq!(text.method(), "GET");
    assert_eq!(text.body_mode(), BodyMode::Text);
}

#[test]
fn a_result_and_a_run_as_an_agent_reads_them() {
    let result = RunResult {
        plan: Some(Plan {
            method: "GET".into(),
            url: "https://x.test/p?token=t&page=1".into(),
            unresolved: vec!["missing".into()],
            ..Plan::default()
        }),
        response: Some(response(
            201,
            &[("Authorization", "Bearer t"), ("X-A", "1")],
            r#"{"id": 7, "long": "abcdefghijklmnopqrstuvwxyz"}"#,
        )),
        tests: vec![
            TestResult {
                name: "ok".into(),
                passed: true,
                error: None,
                milliseconds: 0.0,
                is_assertion: false,
            },
            TestResult {
                name: "id".into(),
                passed: false,
                error: Some("expected 8".into()),
                milliseconds: 0.0,
                is_assertion: true,
            },
        ],
        logs: vec![(Level::Warn, "slow".into())],
        ..RunResult::default()
    };
    let report = agent::report(&result, 1000);
    assert_eq!(
        report,
        "GET https://x.test/p?token=••••••&page=1\nUndefined variables: missing\n201 Created — 12 ms, 47 bytes\nAuthorization: ••••••\nX-A: 1\n\n{\n  \"id\": 7,\n  \"long\": \"abcdefghijklmnopqrstuvwxyz\"\n}\n\nTests: 1/2 passed\n✓ ok\n✗ id — expected 8\n\nConsole:\n[warn] slow"
    );
    assert!(agent::report(&result, 10).contains("{\n  \"id\": \n… (47 bytes in all)"));

    let entry = |name: &str, state: State, result: Option<RunResult>| Entry {
        path: PathBuf::from(name),
        name: name.into(),
        method: "GET".into(),
        folder: String::new(),
        state,
        result,
        iteration: 1,
    };
    let refused = RunResult { error: Some("Couldn't connect".into()), ..RunResult::default() };
    let summary = agent::summary(
        &[
            entry("Users", State::Done, Some(result.clone())),
            entry("Down", State::Done, Some(refused)),
            entry("Later", State::Skipped, None),
        ],
        "Shop",
    );
    assert_eq!(
        summary,
        "Ran Shop: 2 of 3 requests, 0 passed, 2 failed.\n✗ GET Users — 201, tests 1/2\n    ✗ id — expected 8\n✗ GET Down — Couldn't connect\n· Later — not run"
    );
    assert!(agent::run_busy("Smoke").starts_with("A run of “Smoke” is going on"));
}

#[test]
fn a_unified_diff_by_line() {
    load("api", "line-diff").check(|input| {
        let context = input["context"].as_u64().expect("context") as usize;
        let diff = overterm_api_script::line_diff::unified(
            text(input, "before"),
            text(input, "after"),
            "old",
            "new",
            context,
        );
        json!({"text": diff.text, "added": diff.added, "removed": diff.removed})
    });
}

#[test]
fn two_responses_compared() {
    let entry = |status: u16, body: &str, at: i64| {
        let result = RunResult {
            response: Some(response(status, &[("X-A", "1")], body)),
            ..RunResult::default()
        };
        HistoryEntry::new(&result, jiff::Timestamp::from_second(at).unwrap())
    };
    let time = |at: jiff::Timestamp| format!("t{}", at.as_second());
    let older = entry(200, "plain", 10);
    let newer = entry(404, "plain", 20);
    let diff = history::difference(&older, &newer, time);
    assert_eq!(
        diff.text,
        "--- response at t10\n+++ response at t20\n@@ -1,4 +1,4 @@\n-200 OK\n+404 Not Found\n X-A: 1\n \n plain\n\\ No newline at end of file\n"
    );
    assert_eq!((diff.added, diff.removed), (1, 1));
    assert_eq!(history::difference(&older, &older.clone(), time), Default::default());
}
