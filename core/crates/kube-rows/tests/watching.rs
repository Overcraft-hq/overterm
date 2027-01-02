//! A watch's events, wherever its bytes are cut.

mod common;

use std::sync::Arc;

use common::*;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::table::{Columns, Reader};
use overterm_kube_rows::watch::{Decoder, Event, LONGEST_EVENT, What};
use serde_json::{Value, json};

fn decoder(kind: &Kind, namespace: Option<&str>) -> Decoder {
    Decoder::new(Reader::new(kind, namespace), Arc::default())
}

/// One event about `name`, as the server sends it to a watch for Tables.
fn event(what: &str, version: &str, name: &str, columns: bool) -> Value {
    let mut object = table(definitions(&["Name", "Status"]), &[json!([name, "Running"])]);
    object["metadata"]["resourceVersion"] = json!(version);
    if !columns {
        object["columnDefinitions"] = Value::Null;
    }
    json!({"type": what, "object": object})
}

fn bookmark(version: &str, ends: bool) -> Value {
    let annotations = if ends { json!({"k8s.io/initial-events-end": "true"}) } else { json!({}) };
    json!({"type": "BOOKMARK", "object": {"kind": "Table", "metadata": {"resourceVersion": version}, "columnDefinitions": null,
        "rows": [{"cells": [""], "object": {"metadata": {"annotations": annotations}}}]}})
}

fn lines(events: &[Value]) -> Vec<u8> {
    events.iter().flat_map(|event| format!("{event}\n").into_bytes()).collect()
}

fn said(events: &[Event]) -> Vec<String> {
    let one = |event: &Event| {
        let version = event.version.as_deref().unwrap_or("-");
        match &event.what {
            What::Added(row) => format!("+{} {version}", row.id()),
            What::Modified(row) => format!("~{} {version}", row.id()),
            What::Deleted(row) => format!("-{} {version}", row.id()),
            What::Bookmark { ends_first_list } => format!("bookmark {version} {ends_first_list}"),
            What::Failed(status) => format!("failed {}", status.code),
        }
    };
    events.iter().map(one).collect()
}

fn whole_watch() -> (Vec<u8>, Vec<&'static str>) {
    let gone = json!({"type": "ERROR", "object": {"kind": "Status", "code": 410, "reason": "Expired", "message": "too old resource version"}});
    let mut bytes = lines(&[event("ADDED", "1", "a", true), event("MODIFIED", "2", "é🚀", false)]);
    bytes.extend(b"\n \r\n");
    bytes.extend(lines(&[
        event("DELETED", "3", "a", false),
        bookmark("4", false),
        event("PATCHED", "5", "x", false),
        bookmark("6", true),
        gone,
    ]));
    (
        bytes,
        vec![
            "+shop/a 1",
            "~shop/é🚀 2",
            "-shop/a 3",
            "bookmark 4 false",
            "bookmark 6 true",
            "failed 410",
        ],
    )
}

#[test]
fn a_watch_may_be_cut_at_any_byte() {
    let (bytes, wanted) = whole_watch();
    for cut in 0..=bytes.len() {
        let mut decoder = decoder(&Kind::pods(), Some("shop"));
        let mut events = Vec::new();
        for part in [&bytes[..cut], &bytes[cut..]] {
            decoder.take(part, &mut events).expect("whole events");
        }
        assert_eq!(said(&events), wanted, "cut at {cut}");
    }
    let mut chance = Chance(3);
    for _ in 0..500 {
        let mut decoder = decoder(&Kind::pods(), Some("shop"));
        let mut events = Vec::new();
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            let (part, after) = rest.split_at(chance.below(40).min(rest.len()));
            decoder.take(part, &mut events).expect("whole events");
            rest = after;
        }
        assert_eq!(said(&events), wanted);
    }
}

#[test]
fn a_watch_that_goes_on_uses_the_lists_columns() {
    let kept = Arc::new(Columns::new(
        read(&Kind::pods(), None, &table(definitions(&["Status", "Name"]), &[]))
            .columns
            .iter()
            .cloned()
            .collect(),
    ));
    let mut decoder = Decoder::new(Reader::new(&Kind::pods(), Some("shop")), kept);
    let mut events = Vec::new();
    decoder
        .take(&lines(&[event("MODIFIED", "2", "Running", false)]), &mut events)
        .expect("an event");
    let What::Modified(row) = &events[0].what else { panic!() };
    assert_eq!(
        (row.name(), row.cell(0).text),
        ("Running", "Running"),
        "by the columns it was given"
    );
    decoder
        .take(
            &lines(&[event("ADDED", "3", "b", true), event("ADDED", "4", "c", false)]),
            &mut events,
        )
        .expect("events");
    assert_eq!(said(&events)[1..], ["+shop/b 3", "+shop/c 4"], "by its own, from then on");
    assert_eq!(decoder.columns().find("name"), Some(0));
}

#[test]
fn what_came_before_a_broken_line_is_not_lost() {
    for broken in [
        "{}",
        "[]",
        "5",
        "hunter22",
        r#"{"type":"ADDED"}"#,
        r#"{"object":{}}"#,
        r#"{"type":"ADDED","object":{"data":"hunter22"}}"#,
    ] {
        let mut decoder = decoder(&Kind::pods(), Some("shop"));
        let mut events = Vec::new();
        let mut bytes = lines(&[event("ADDED", "1", "a", true)]);
        bytes.extend(format!("{broken}\n").bytes());
        bytes.extend(lines(&[event("ADDED", "2", "b", false)]));
        let refused = decoder.take(&bytes, &mut events).expect_err(broken);
        assert!(!refused.to_string().contains("hunter22"));
        assert_eq!(
            said(&events),
            ["+shop/a 1"],
            "{broken}: a change was missed, so nothing after it is told"
        );
        assert!(decoder.take(&lines(&[event("ADDED", "3", "c", false)]), &mut events).is_err());
        assert_eq!(events.len(), 1);
    }
}

#[test]
fn a_last_event_may_lack_its_newline_and_half_of_one_is_none() {
    let whole = event("ADDED", "1", "a", true).to_string();
    for (last, wanted) in [(&*whole, 1), (&whole[..whole.len() - 1], 0), ("", 0)] {
        let mut decoder = decoder(&Kind::pods(), Some("shop"));
        let mut events = Vec::new();
        decoder.take(last.as_bytes(), &mut events).expect("nothing whole");
        assert!(events.is_empty());
        decoder.finish(&mut events);
        assert_eq!(events.len(), wanted, "{last}");
    }
}

#[test]
fn an_event_without_end_is_not_held() {
    let mut decoder = decoder(&Kind::pods(), None);
    let part = vec![b'x'; 1024 * 1024];
    let mut events = Vec::new();
    let parts = (0..).take_while(|_| decoder.take(&part, &mut events).is_ok()).count();
    assert_eq!(parts * part.len(), LONGEST_EVENT);
    assert!(decoder.take(b"\n", &mut events).is_err() && events.is_empty());
}

#[test]
fn a_flux_sources_events_lose_their_credentials_too() {
    let object = table(
        definitions(&["Name", "URL"]),
        &[json!(["a", "https://user:ghp_fake@git.acme.example/shop"])],
    );
    let mut decoder = decoder(&git_repositories(), Some("flux-system"));
    let mut events = Vec::new();
    decoder
        .take(&lines(&[json!({"object": object, "type": "MODIFIED"})]), &mut events)
        .expect("an event");
    assert!(!format!("{events:?}").contains("ghp_"), "{events:?}");
    assert_eq!(said(&events), ["~flux-system/a 42"]);
}

#[test]
fn hostile_events_are_read_or_refused() {
    let (good, _) = whole_watch();
    let mut chance = Chance(11);
    let mut told = 0;
    for _ in 0..20_000 {
        let mut bytes = good.clone();
        for _ in 0..1 + chance.below(3) {
            let at = chance.below(bytes.len());
            bytes[at] = if chance.below(2) == 0 {
                *chance.one(b"{}[]\",:\\\n0 \xff")
            } else {
                chance.next() as u8
            };
        }
        let mut decoder = decoder(&Kind::pods(), Some("shop"));
        let mut events = Vec::new();
        for part in bytes.chunks(1 + chance.below(2_000)) {
            if decoder.take(part, &mut events).is_err() {
                break;
            }
        }
        decoder.finish(&mut events);
        told += events.len();
    }
    assert!(told > 20_000, "{told}");
}
