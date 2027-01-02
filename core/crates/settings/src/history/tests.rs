use std::collections::BTreeMap;

use super::*;

const DATE: &str = "2026-12-31T10:00:00Z";

fn names(all: &[&str]) -> Value {
    Value::List(all.iter().map(|it| (*it).to_owned()).collect())
}

#[test]
fn a_switch_is_said_by_its_json() {
    let on = Value::Bool(true);
    let event = Event::make(
        "notes.agentWrites",
        Kind::Changed,
        Some(Writer::SETTINGS_PAGE),
        None,
        Some(&on),
        DATE.into(),
    );
    assert_eq!((event.from.as_str(), event.to.as_str()), ("false", "true"));
    assert!(event.changes.is_empty());
    assert_eq!(event.said(), "Changed in the Settings page");
    assert_eq!(
        event.line(),
        r#"{"changes":[],"date":"2026-12-31T10:00:00Z","from":"false","key":"notes.agentWrites","kind":"changed","to":"true","via":"the Settings page"}"#
    );
    assert_eq!(Event::parse(&event.line()), Some(event));
}

#[test]
fn a_list_is_said_by_what_it_adds_and_removes() {
    let event = Event::make(
        "kubernetes.agentWrites",
        Kind::Kept,
        None,
        Some(&names(&["dev"])),
        Some(&names(&["dev", "acme-prod", "stage"])),
        DATE.into(),
    );
    assert_eq!((event.from.as_str(), event.to.as_str()), ("1 name", "3 names"));
    assert_eq!(event.changes, [r#"adds "acme-prod""#, r#"adds "stage""#]);
    assert_eq!(event.said(), "Kept an edit made outside Overterm");
    assert!(!event.line().contains("via"), "none for a kept one");
}

#[test]
fn many_changes_are_counted_after_the_first_nineteen() {
    let many: Vec<String> = (0..30).map(|it| format!("host{it}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let event = Event::make(
        "browser.agentHosts",
        Kind::Reverted,
        None,
        Some(&names(&many)),
        Some(&names(&[])),
        DATE.into(),
    );
    assert_eq!(event.changes.len(), MAX_CHANGES);
    assert_eq!(event.changes.last().unwrap(), "…and 11 more");
}

#[test]
fn a_secret_field_is_masked_and_a_token_too() {
    let mut fields = BTreeMap::new();
    fields.insert("password".to_owned(), Value::String("hunter2".into()));
    fields.insert("class".to_owned(), Value::String("production".into()));
    let mut entries = BTreeMap::new();
    entries.insert("prod".to_owned(), fields);
    let masked = masked(&Value::Entries(entries));
    let Value::Entries(entries) = masked else { panic!() };
    assert_eq!(entries["prod"]["password"], Value::String("••••••".into()));
    assert_eq!(entries["prod"]["class"], Value::String("production".into()));
    let said = safe(r#""postgres:\/\/me:hunter2@db\/x""#);
    assert!(!said.contains("hunter2"), "{said}");
    assert!(said.contains("postgres://me:"), "{said}");
    let long = "a".repeat(300);
    assert_eq!(safe(&long).chars().count(), MAX_LENGTH + 1);
}

#[test]
fn the_file_is_read_newest_first_and_a_bad_line_counted() {
    let first = Event::make("docker.agentAccess", Kind::Kept, None, None, None, DATE.into());
    let second = Event::make("docker.domains", Kind::Changed, None, None, None, DATE.into());
    let text = appended("", std::slice::from_ref(&first), LIMIT);
    let text = appended(&format!("{text}not json\n"), std::slice::from_ref(&second), LIMIT);
    let reading = read(Ok(Some(&text)));
    assert_eq!(reading.events, [second, first]);
    assert_eq!(reading.unreadable, 1);
    assert_eq!(
        reading.problem.as_deref(),
        Some("1 line of settings-history.jsonl couldn't be read, so it isn't listed.")
    );
    assert_eq!(read(Ok(None)), Reading::default());
    assert!(read(Err(())).problem.unwrap().contains("couldn't be read"));
}

#[test]
fn the_newest_lines_are_kept() {
    let event = Event::make("docker.agentAccess", Kind::Kept, None, None, None, DATE.into());
    let text = appended("one\ntwo\nthree\n", std::slice::from_ref(&event), 2);
    assert_eq!(text, format!("three\n{}\n", event.line()));
}
