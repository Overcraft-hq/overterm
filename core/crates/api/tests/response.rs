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

#[test]
fn a_body_is_what_its_type_or_its_bytes_say() {
    use response::{BodyKind, body_kind, media_type};
    assert_eq!(media_type("Image/PNG; charset=binary"), "image/png");
    assert_eq!(body_kind("image/png", b"\x89PNG...."), BodyKind::Image);
    assert_eq!(body_kind("application/pdf", b"%PDF-1.4"), BodyKind::Pdf);
    assert_eq!(body_kind("image/svg+xml", b"<svg/>"), BodyKind::Text);
    assert_eq!(body_kind("application/problem+json", b"{}"), BodyKind::Text);
    // No type: by the first marks, else whether it reads as text.
    assert_eq!(body_kind("", b"%PDF-1.7"), BodyKind::Pdf);
    assert_eq!(body_kind("", b"RIFF\0\0\0\0WEBPVP8 "), BodyKind::Image);
    assert_eq!(body_kind("application/octet-stream", &[0x00, 0x9F, 0x92, 0x96]), BodyKind::Binary);
    assert_eq!(body_kind("application/octet-stream", "héllo".as_bytes()), BodyKind::Text);
    assert_eq!(body_kind("image/png", b""), BodyKind::Text);
    // A character cut at the 8 KB mark is forgiven; one inside isn't.
    let mut long = vec![b'a'; 8191];
    long.extend_from_slice("é".as_bytes());
    assert!(response::looks_like_text(&long));
    assert!(!response::looks_like_text(&[b'a', 0xC3, b'b']));
}

#[test]
fn a_body_is_offered_a_name_to_be_saved_as() {
    use response::{disposition_file_name, suggested_file_name};
    assert_eq!(
        disposition_file_name("attachment; filename=\"../etc/report.pdf\""),
        Some("report.pdf".into())
    );
    assert_eq!(disposition_file_name("attachment; filename=.."), None);
    assert_eq!(disposition_file_name("inline"), None);
    let named = suggested_file_name(
        Some("attachment; filename=\"a.csv\""),
        Some("http://x/b.json"),
        "",
        b"{}",
    );
    assert_eq!(named, "a.csv");
    assert_eq!(suggested_file_name(None, Some("http://x/e2e/b.json?x=1"), "", b"{}"), "b.json");
    assert_eq!(
        suggested_file_name(None, Some("http://x/echo"), "application/json", b"{\"a\":1}"),
        "response.json"
    );
    assert_eq!(
        suggested_file_name(None, Some("http://x/e2e/picture"), "image/png", b"\x89PNG"),
        "response.png"
    );
    assert_eq!(
        suggested_file_name(None, None, "application/octet-stream", &[0, 1]),
        "response.bin"
    );
    assert_eq!(suggested_file_name(None, None, "", b"hello"), "response.txt");
}
