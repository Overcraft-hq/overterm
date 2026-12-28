//! A page's network log as the engine's events build it, and what an agent
//! and Copy as cURL read of it, against what Swift answered
//! (`Tests/Answers/browser`, `BrowserNetworkAnswerTests`).

use overterm_answers::load;
use overterm_browser::agent_hosts;
use overterm_browser::network::{
    self, Event, Filter, Header, Kind, NetworkLog, Request, agent_detail, agent_list, curl,
};
use overterm_browser::url::Url;
use serde_json::{Value, json};

fn headers(value: &Value) -> Vec<Header> {
    let all = value.as_array().cloned().unwrap_or_default();
    all.iter().map(|it| Header::new(it[0].as_str().unwrap(), it[1].as_str().unwrap())).collect()
}

fn event(it: &Value) -> Event {
    let at = it["at"].as_f64().unwrap();
    let load_id = it["load"].as_u64().unwrap();
    let text = |name: &str| it[name].as_str().map(ToOwned::to_owned);
    match it["event"].as_str().unwrap() {
        "sent" => {
            let body = text("body").map(String::into_bytes);
            let size = it["size"].as_i64().unwrap_or(body.as_ref().map_or(0, |it| it.len() as i64));
            Event::Sent {
                load_id,
                url: text("url").unwrap(),
                method: text("method").unwrap_or_else(|| "GET".into()),
                kind: Kind::from_name(it["kind"].as_str().unwrap_or("fetch")),
                main_frame: it["main"].as_bool().unwrap_or(false),
                headers: headers(&it["headers"]),
                body,
                body_size: size,
                from_cache: it["cache"].as_bool().unwrap_or(false),
                at,
            }
        }
        "redirected" => Event::Redirected {
            load_id,
            status: it["status"].as_i64().unwrap(),
            headers: headers(&it["headers"]),
            to: text("to").unwrap(),
            method: text("method").unwrap_or_else(|| "GET".into()),
            new_headers: headers(&it["new"]),
            at,
        },
        "responded" => Event::Responded {
            load_id,
            status: it["status"].as_i64(),
            headers: headers(&it["headers"]),
            mime_type: text("mime"),
            from_cache: it["cache"].as_bool().unwrap_or(false),
            at,
        },
        _ => Event::Completed {
            load_id,
            error: text("error"),
            status: it["status"].as_i64(),
            headers: headers(&it["headers"]),
            mime_type: text("mime"),
            at,
        },
    }
}

/// The Swift test's runs of events, as it gives them.
fn runs() -> Vec<Vec<Value>> {
    let token = "Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl";
    vec![
        vec![],
        vec![
            json!({"event": "sent", "load": 1, "url": "http://localhost:3000/", "kind": "document", "main": true, "at": 1000.0}),
            json!({"event": "responded", "load": 1, "status": 200, "mime": "text/html", "headers": [["Content-Type", "text/html"]], "at": 1000.05}),
            json!({"event": "completed", "load": 1, "at": 1000.1}),
            json!({"event": "sent", "load": 2, "url": "http://localhost:3000/api/login?token=abc123&page=2", "method": "post", "kind": "fetch",
                "headers": [["Authorization", token], ["Content-Type", "application/json"]],
                "body": "{\"password\":\"hunter2\"}", "at": 1000.2}),
            json!({"event": "responded", "load": 2, "status": 401, "headers": [["Set-Cookie", "sid=zzz"], ["X-Request-Id", "r1"]], "at": 1000.3}),
            json!({"event": "completed", "load": 2, "at": 1001.75}),
            json!({"event": "sent", "load": 3, "url": "https://cdn.test/a.js", "kind": "script", "cache": true, "at": 1000.4}),
            json!({"event": "completed", "load": 3, "error": "The Internet connection appears to be offline.", "at": 1000.5}),
            json!({"event": "sent", "load": 4, "url": "http://localhost:3000/old", "kind": "xhr", "body": "a=1", "at": 1000.6}),
            json!({"event": "redirected", "load": 4, "status": 307, "to": "http://localhost:3000/new", "method": "POST", "new": [["X-Again", "1"]], "at": 1000.7}),
            json!({"event": "sent", "load": 5, "url": "http://localhost:3000/stream", "kind": "fetch", "size": -1, "at": 1000.8}),
            json!({"event": "completed", "load": 9, "at": 1000.9}),
        ],
        vec![
            json!({"event": "sent", "load": 1, "url": "http://a.test/", "kind": "document", "main": true, "at": 10.0}),
            json!({"event": "completed", "load": 1, "status": 500, "at": 10.5}),
            json!({"event": "sent", "load": 2, "url": "http://b.test/", "kind": "document", "main": true, "at": 11.0}),
            json!({"event": "sent", "load": 3, "url": "http://b.test/x", "kind": "image", "at": 11.1}),
            json!({"event": "redirected", "load": 3, "status": 302, "to": "http://b.test/y", "at": 11.2}),
            json!({"event": "responded", "load": 3, "status": 200, "cache": true, "at": 11.3}),
        ],
    ]
}

fn log(events: &[Value], preserve: bool) -> NetworkLog {
    let mut log = NetworkLog::default();
    for it in events {
        log.apply(event(it), preserve);
    }
    log
}

fn said(request: &Request) -> Value {
    json!({
        "id": request.id, "load": request.load_id, "url": request.url, "method": request.method,
        "kind": request.kind.name(), "status": request.status, "error": request.error,
        "cache": request.from_cache, "failed": request.is_failed(), "finished": request.is_finished(),
        "redirected": request.redirected_to, "size": request.body_size,
        "body": request.body.as_ref().map(|it| String::from_utf8_lossy(it).into_owned()),
    })
}

#[test]
fn logs() {
    let runs = runs();
    load("browser", "network-log").check(|input| {
        let run = &runs[input["run"].as_u64().unwrap() as usize];
        let log = log(run, input["preserve"].as_bool().unwrap());
        let requests: Vec<Value> = log.requests().iter().map(said).collect();
        json!({"requests": requests, "failed": log.failed_count(), "dropped": log.dropped()})
    });
}

/// Whole on this machine, else without its query: the Swift test's.
fn shown(address: &str) -> String {
    match Url::parse(address) {
        Some(url) if url.host().as_deref() == Some("localhost") => address.to_owned(),
        Some(url) => agent_hosts::shown(&url),
        None => address.to_owned(),
    }
}

#[test]
fn agent_text() {
    let log = log(&runs()[1], false);
    load("browser", "network-text").check(|input| {
        if input.get("empty").is_some() {
            let empty = NetworkLog::default();
            return json!(agent_list(&empty, "about:blank", &Filter::default(), 100, &shown));
        }
        if let Some(id) = input["detail"].as_u64() {
            let request = log.requests().iter().find(|it| it.id == id as usize).unwrap();
            return json!({
                "detail": agent_detail(request, &shown, true),
                "noBody": agent_detail(request, &shown, false),
                "curl": curl(request, false),
                "curlWith": curl(request, true),
            });
        }
        let filter = Filter {
            text: input["filter"].as_str().unwrap().to_owned(),
            failed_only: input["failedOnly"].as_bool().unwrap(),
        };
        let limit = input["limit"].as_u64().unwrap() as usize;
        json!(agent_list(&log, "http://localhost:3000/", &filter, limit, &shown))
    });
}

#[test]
fn masked_urls() {
    load("browser", "network-masked-url")
        .check(|input| json!(network::masked_url(input.as_str().unwrap())));
}

#[test]
fn headers_masked() {
    load("browser", "network-header").check(|input| {
        let name = input["name"].as_str().unwrap();
        let header = Header::new(name, input["value"].as_str().unwrap());
        json!({"value": network::masked(&header).value, "credential": network::is_credential_header(name)})
    });
}

#[test]
fn agent_bodies() {
    load("browser", "network-agent-body").check(|input| {
        json!(network::agent_body(input["text"].as_str().unwrap(), input["type"].as_str()))
    });
}

#[test]
fn agent_requests() {
    let log = log(&runs()[1], false);
    load("browser", "network-agent-request").check(|input| {
        if let Some(id) = input["request"].as_u64() {
            let request = log.requests().iter().find(|it| it.id == id as usize).unwrap();
            return json!({
                "without": network::agent_request(request, &shown, None),
                "with": network::agent_request(request, &shown, Some("BODY")),
                "key": network::body_key(&request.url),
            });
        }
        if let Some(host) = input["declined"].as_str() {
            return json!(network::body_declined(host));
        }
        let production = input["question"].as_bool().unwrap();
        let question = network::body_question(
            &log.requests()[1],
            "localhost:3000",
            "http://localhost:3000/",
            production,
        );
        json!({
            "title": question.title, "scope": question.scope, "detail": question.detail,
            "button": question.button, "cancel": question.cancel, "production": question.production,
        })
    });
}
