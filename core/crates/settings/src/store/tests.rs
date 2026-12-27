//! The store's rules over files in memory; `tests/answers.rs` replays
//! Swift's scenarios.

use super::*;

#[derive(Default)]
struct Memory {
    settings: Option<String>,
    confirmed: Option<String>,
}

impl Files for Memory {
    fn settings(&self) -> Option<String> {
        self.settings.clone()
    }
    fn write_settings(&mut self, text: &str) -> bool {
        self.settings = Some(text.to_owned());
        true
    }
    fn confirmed(&self) -> Option<String> {
        self.confirmed.clone()
    }
    fn write_confirmed(&mut self, text: &str) {
        self.confirmed = Some(text.to_owned());
    }
}

fn launched(file: &str) -> Store<Memory> {
    Store::launch(Memory { settings: Some(file.to_owned()), confirmed: None })
}

#[test]
fn an_agents_change_to_a_security_setting_waits() {
    let mut store = launched("{\n  \"notes.agentWrites\": false\n}\n");
    store.files_mut().settings = Some("{\n  \"notes.agentWrites\": true\n}\n".into());
    store.reload();
    assert_eq!(
        store.value("notes.agentWrites"),
        Some(Value::Bool(false)),
        "the value before stays"
    );
    let held = store.held().clone();
    assert_eq!(
        held["notes.agentWrites"].lines()[0].text,
        "notes.agentWrites: now true (was false)"
    );
    store.keep(&held);
    assert_eq!(store.value("notes.agentWrites"), Some(Value::Bool(true)));
    assert!(store.files().confirmed.as_deref().is_some_and(|text| text.contains("true")));
}

#[test]
fn any_other_setting_applies_at_once() {
    let mut store = launched("{\n}\n");
    store.files_mut().settings = Some("{\n  \"appearance.fontSize\": 15\n}\n".into());
    store.reload();
    assert_eq!(store.value("appearance.fontSize"), Some(Value::Int(15)));
    assert!(store.held().is_empty());
}

#[test]
fn the_apps_own_edit_is_written_in_place() {
    let mut store = launched("{\n  // mine\n  \"appearance.fontSize\": 14 // big\n}\n");
    assert!(store.set("appearance.fontSize", Some(Value::Int(16))));
    assert_eq!(store.file_text(), "{\n  // mine\n  \"appearance.fontSize\": 16 // big\n}\n");
}

#[test]
fn a_file_that_doesnt_parse_is_not_overwritten() {
    let mut store = launched("{ \"a\": ");
    assert!(!store.set("appearance.fontSize", Some(Value::Int(16))));
    assert_eq!(store.file_text(), "{ \"a\": ");
    assert!(store.problems()[0].starts_with("settings.json doesn't parse"));
}

#[test]
fn a_garbled_file_never_takes_the_store_down() {
    let texts = [
        "{",
        "}",
        "{\"kubernetes.contexts\": [1]}",
        "{\"kubernetes.contexts\": {\"a\": 1}}",
        "[]",
        "{\"browser.agentHosts\": {}}",
    ];
    for text in texts {
        let mut store = launched("{\n}\n");
        store.files_mut().settings = Some(text.to_owned());
        store.reload();
        let held = store.held().clone();
        store.revert(&held);
        store.keep(&held);
    }
}
