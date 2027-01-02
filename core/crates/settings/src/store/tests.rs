//! The store's rules over files in memory; `tests/answers.rs` replays
//! Swift's scenarios.

use super::*;

#[derive(Default)]
struct Memory {
    settings: Option<String>,
    confirmed: Option<String>,
    history: Vec<Event>,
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
    fn add_history(&mut self, events: &[Event]) {
        self.history.extend_from_slice(events);
    }
}

fn launched(file: &str) -> Store<Memory> {
    Store::launch(Memory { settings: Some(file.to_owned()), ..Memory::default() })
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

#[test]
fn every_change_to_a_security_setting_goes_into_the_history() {
    let mut store = launched("{\n  \"notes.agentWrites\": false\n}\n");
    // Another setting, or the same value: nothing.
    store.set_by("appearance.fontSize", Some(Value::Int(15)), Writer::SETTINGS_PAGE);
    store.set_by("notes.agentWrites", Some(Value::Bool(false)), Writer::SETTINGS_PAGE);
    assert!(store.files().history.is_empty());
    // The page's own change, by who.
    store.set_by("notes.agentWrites", Some(Value::Bool(true)), Writer::SETTINGS_PAGE);
    let said = |store: &Store<Memory>| {
        let all = store.files().history.iter();
        all.map(|it| (it.kind, it.via.clone(), it.from.clone(), it.to.clone())).collect::<Vec<_>>()
    };
    let page = Some("the Settings page".to_owned());
    let changed = (history::Kind::Changed, page, "false".to_owned(), "true".to_owned());
    assert_eq!(said(&store), std::slice::from_ref(&changed));
    // An outside edit, kept: no change until then.
    store.files_mut().settings = Some("{\n  \"notes.agentWrites\": false\n}\n".into());
    store.reload();
    assert_eq!(store.files().history.len(), 1, "held, not yet said");
    let held = store.held().clone();
    store.keep(&held);
    let kept = (history::Kind::Kept, None, "true".to_owned(), "false".to_owned());
    assert_eq!(said(&store), [changed.clone(), kept.clone()]);
    // Another, reverted: the file written back, its own event alone.
    store.files_mut().settings = Some("{\n  \"notes.agentWrites\": true\n}\n".into());
    store.reload();
    let held = store.held().clone();
    store.revert(&held);
    let reverted = (history::Kind::Reverted, None, "true".to_owned(), "false".to_owned());
    assert_eq!(said(&store), [changed, kept, reverted]);
    // The JSON view's Save of a change of its own.
    assert!(store.save("{\n  \"notes.agentWrites\": true\n}\n"));
    let last = store.files().history.last().unwrap();
    assert_eq!(last.via.as_deref(), Some("settings.json on the Settings page"));
    assert_eq!(store.history_added(), 4);
}

/// Several on one line: the switch that is turned off is off, and the others stay, also one
/// that Overterm doesn't know and one it can't use.
#[test]
fn a_change_holds_however_the_file_is_laid_out() {
    let file = "{\"acme.unknown\": 1, \"editor.tabSize\": 3, \"notes.agentWrites\": true, \
                \"appearance.fontSize\": \"big\"} // mine";
    let mut store = launched(file);
    assert!(store.set("notes.agentWrites", Some(Value::Bool(false))));
    assert_eq!(store.value("notes.agentWrites"), Some(Value::Bool(false)));
    assert!(store.reset(&["editor.tabSize"]));
    assert!(!store.is_set("editor.tabSize"));
    let text = store.files().settings.clone().unwrap();
    assert!(!text.contains("agentWrites") && !text.contains("tabSize"), "{text}");
    for stays in ["acme.unknown", "\"big\"", "// mine"] {
        assert!(text.contains(stays), "{text}");
    }
    let again = launched(&text);
    assert_eq!(again.value("notes.agentWrites"), Some(Value::Bool(false)));
}

/// What was refused isn't left in the file, and never taken for the person's.
#[test]
fn a_revert_leaves_nothing_of_the_change() {
    for outside in [
        "{ \"editor.tabSize\": 3, \"notes.agentWrites\": true }",
        "{\n  \"notes.agentWrites\": true, \"editor.tabSize\": 3\n}\n",
        "{\n  \"notes.agentWrites\": true,\n  \"editor.tabSize\": 3,\n  \"notes.agentWrites\": true\n}\n",
    ] {
        let mut store = launched("{ \"editor.tabSize\": 3 }");
        store.files_mut().settings = Some(outside.into());
        store.reload();
        let held = store.held().clone();
        assert!(!held.is_empty(), "{outside}");
        store.revert(&held);
        assert!(store.held().is_empty(), "{outside}");
        assert_eq!(store.value("notes.agentWrites"), Some(Value::Bool(false)), "{outside}");
        assert_eq!(store.value("editor.tabSize"), Some(Value::Int(3)), "{outside}");
        let text = store.files().settings.clone().unwrap();
        assert!(!text.contains("agentWrites"), "{text}");
        assert_eq!(store.files().history.last().unwrap().kind, history::Kind::Reverted);
    }
}
