//! What a response is shown as, an event stream read, and the client's TLS
//! trust, against Swift's `APIResponse`, `APIEventParser` and
//! `APIClient.Options`/`TrustLedger` (`Tests/Answers/api`, `APIResponseAnswerTests`).

use std::collections::BTreeSet;

use overterm_answers::{load, text, texts};
use overterm_api::response::{self, EventParser, Header, Options, TrustLedger};
use serde_json::{Value, json};

/// A number as JSONSerialization writes it: a whole one without its fraction.
fn number(value: f64) -> Value {
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}

#[test]
fn responses_shown() {
    load("api", "response").check(|input| {
        if let Some(body) = input["body"].as_str() {
            let (shown, raw, is_json) = response::format(body.as_bytes());
            return json!([shown, raw, is_json]);
        }
        if let Some(status) = input["status"].as_u64() {
            return json!(response::status_text(u16::try_from(status).unwrap_or_default()));
        }
        if let Some(milliseconds) = input["duration"].as_f64() {
            return json!(response::format_duration(milliseconds));
        }
        let headers = [
            Header { name: "Content-Type".into(), value: "Application/JSON".into() },
            Header { name: "content-type".into(), value: "second".into() },
        ];
        let content_type =
            response::header(&headers, "Content-Type").unwrap_or_default().to_lowercase();
        json!([response::header(&headers, text(input, "header")), content_type])
    });
}

#[test]
fn event_streams_read() {
    load("api", "event-stream").check(|input| {
        if let Some(kind) = input["isEventStream"].as_str() {
            return json!(response::is_event_stream(kind));
        }
        json!(
            EventParser::events(text(input, "stream"))
                .iter()
                .map(|it| json!({ "id": it.id, "name": it.name, "data": it.data, "eventID": it.event_id, "at": number(it.at) }))
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn trust() {
    let mut ledger = TrustLedger::default();
    let answers = load("api", "trust");
    let mut revoked = Vec::new();
    for case in answers.cases().iter().filter(|it| it.input.get("verifyTLS").is_some()) {
        let options = Options {
            verify_tls: case.input["verifyTLS"].as_bool().unwrap_or(true),
            unverified_hosts: texts(&case.input, "hosts").into_iter().collect::<BTreeSet<_>>(),
            ..Options::default()
        };
        revoked.push(ledger.revokes(&options));
    }
    let steps = std::cell::RefCell::new(revoked.into_iter());
    answers.check(|input| {
        if let Some(host) = input["trusts"].as_str() {
            let options =
                Options { unverified_hosts: ["a.test".to_owned()].into(), ..Options::default() };
            let open = Options { verify_tls: false, ..Options::default() };
            return json!([options.trusts(host), open.trusts(host)]);
        }
        json!({ "revokes": steps.borrow_mut().next().unwrap_or_default() })
    });
}
