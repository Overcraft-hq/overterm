//! Bruno's scripts, tests and assertions run, against Swift's
//! `APIScriptRuntime` (`Tests/Answers/api/script`, `APIScriptAnswerTests`).

use std::collections::BTreeMap;

use overterm_answers::{load, text};
use overterm_api::bru::Pair;
use overterm_api_script::{Input, Outcome, Phase, ScriptRequest, ScriptResponse, run, run_limited};
use serde_json::{Value, json};

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

fn input() -> Input {
    Input {
        request_name: "Get user".into(),
        collection_name: "Shop".into(),
        environment_name: Some("Local".into()),
        variables: map(&[("baseUrl", "http://localhost:3000"), ("token", "t0k"), ("id", "7")]),
        runtime: map(&[("count", "2"), ("user", r#"{"id":7}"#)]),
        runtime_json: map(&[("count", "2"), ("user", r#"{"id":7}"#)]),
        environment: map(&[("baseUrl", "http://localhost:3000"), ("token", "t0k")]),
        request_vars: map(&[("id", "7")]),
        folder_vars: map(&[("scope", "folder")]),
        collection_vars: map(&[("who", "collection")]),
        process_env: map(&[("HOME_URL", "http://p.test")]),
        request: ScriptRequest {
            url: "http://localhost:3000/users/7".into(),
            method: "POST".into(),
            headers: map(&[("Content-Type", "application/json"), ("X-Old", "1")]),
            body: Some(r#"{"name":"Ada"}"#.into()),
            timeout: Some(5000.0),
            body_cleared: false,
        },
        response: Some(ScriptResponse {
            status: 201,
            headers: vec![
                ("Content-Type".into(), "application/json".into()),
                ("X-Trace".into(), "abc".into()),
            ],
            body: br#"{"id":7,"name":"Ada","tags":["a","b"],"nested":{"ok":true},"n":1.5}"#
                .to_vec(),
            duration: 42.4,
            url: Some("http://localhost:3000/users/7".into()),
            ..ScriptResponse::default()
        }),
    }
}

/// A number as JSONSerialization writes it: a whole one without its fraction.
fn number(value: f64) -> Value {
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}

fn outcome(it: &Outcome) -> Value {
    json!({
        "runtime": it.runtime, "runtimeJSON": it.runtime_json, "deleted": it.deleted, "environment": it.environment,
        "tests": it.tests.iter().map(|test| json!({
            "name": test.name, "passed": test.passed, "error": test.error, "isAssertion": test.is_assertion,
        })).collect::<Vec<_>>(),
        "logs": it.logs.iter().map(|(level, text)| json!([level.raw(), text])).collect::<Vec<_>>(),
        "nextRequest": it.next_request, "skip": it.skip, "stop": it.stop,
        "request": it.request.as_ref().map(|request| json!({
            "url": request.url, "method": request.method, "headers": request.headers, "body": request.body,
            "timeout": request.timeout.map(number), "bodyCleared": request.body_cleared,
        })),
        "responseBody": it.response_body, "failure": it.failure,
    })
}

fn pairs(lines: &Value) -> Vec<Pair> {
    lines
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|it| {
                    let mut pair = Pair::new(
                        it[0].as_str().unwrap_or_default(),
                        it[1].as_str().unwrap_or_default(),
                    );
                    pair.enabled = it[2].as_bool().unwrap_or(true);
                    pair
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A test's error the JavaScript engine words itself — calling what isn't a
/// function, reading a property of undefined — is said differently by
/// JavaScriptCore and Boa; what Overterm's prelude says is compared as it is.
fn engine_words(mut answer: Value) -> Value {
    const ENGINE: [&str; 6] = [
        "is not a function",
        "not a callable function",
        "is not an object",
        "cannot convert",
        "is not defined",
        "Can't find variable",
    ];
    if let Some(tests) = answer.get_mut("tests").and_then(Value::as_array_mut) {
        for test in tests {
            let words = test["error"].as_str().unwrap_or_default();
            if ENGINE.iter().any(|it| words.contains(it)) {
                test["error"] = json!("<the engine's words>");
            }
        }
    }
    answer
}

#[test]
fn scripts_run() {
    load("api", "script").check_normalized(engine_words, |input_case| {
        let phase = match text(input_case, "phase") {
            "pre" => Phase::PreRequest(text(input_case, "script").into()),
            "post" => Phase::PostResponse(text(input_case, "script").into()),
            "tests" => Phase::Tests(text(input_case, "script").into()),
            "assertions" => Phase::Assertions(pairs(&input_case["lines"])),
            _ => Phase::Capture(pairs(&input_case["lines"])),
        };
        outcome(&run(&phase, &input()))
    });
}

#[test]
fn a_loop_that_never_ends_is_stopped() {
    let ran = run_limited(&Phase::PreRequest("while (true) {}".into()), &input(), 100_000);
    assert_eq!(
        ran.failure.as_deref(),
        Some("The script ran longer than its time limit and was stopped.")
    );
}
