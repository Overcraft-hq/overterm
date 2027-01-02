//! What the API tools decide and tell, pure: the gate, a collection
//! described, a request found inside it (never outside), a baseline's
//! comparison.

use overterm_api::collection::Collection;
use overterm_api_script::agent::{self, Decision};
use overterm_api_script::history::{self, Baseline, Entry};

fn entry(status: u16, body: &str, second: i64) -> Entry {
    Entry {
        sent: jiff::Timestamp::from_second(second).unwrap(),
        environment_name: None,
        method: Some("GET".into()),
        status: Some(status),
        status_text: "OK".into(),
        duration: Some(1.0),
        size: Some(body.len()),
        error: None,
        passed: 0,
        tests: 0,
        headers: vec![
            ("Content-Type".into(), "application/json".into()),
            ("Date".into(), "x".into()),
        ],
        body: body.into(),
        cut: false,
    }
}

#[test]
fn a_read_goes_a_write_is_asked_production_refused() {
    assert_eq!(agent::decide("api_send", Some("GET"), false, false), Decision::Go);
    assert_eq!(agent::decide("api_send", Some("post"), false, false), Decision::Ask);
    assert_eq!(agent::decide("api_run", None, false, false), Decision::Ask);
    assert_eq!(agent::decide("api_send", Some("GET"), true, false), Decision::Refuse);
    assert_eq!(agent::decide("api_send", Some("GET"), true, true), Decision::Ask);
    assert!(agent::refusal("Prod").starts_with("“Prod” is a production environment"));
}

#[test]
fn a_collection_described_and_its_requests_found_inside_it_only() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("api");
    std::fs::create_dir_all(root.join("users")).unwrap();
    std::fs::create_dir_all(root.join("environments")).unwrap();
    std::fs::write(root.join("bruno.json"), r#"{"version":"1","name":"Shop","type":"collection"}"#)
        .unwrap();
    std::fs::write(root.join("environments/Prod.bru"), "vars {\n}\n").unwrap();
    std::fs::write(
        root.join("users/List.bru"),
        "meta {\n  name: List users\n}\n\nget {\n  url: x\n}\n",
    )
    .unwrap();
    std::fs::write(folder.path().join("outside.bru"), "get {\n  url: x\n}\n").unwrap();
    let collection = Collection::load(&root).unwrap();
    let text = agent::describe(&[(&collection, None, vec!["Prod".into()])]);
    assert!(text.contains("Environments: Prod (production) — none picked"), "{text}");
    assert!(text.contains("users/\n  GET List users — users/List.bru"), "{text}");
    let all = [collection.clone()];
    assert_eq!(agent::find("users/List.bru", &all), Some(root.join("users/List.bru")));
    assert_eq!(agent::find("users/List", &all), Some(root.join("users/List.bru")));
    assert_eq!(agent::find("list users", &all), Some(root.join("users/List.bru")));
    assert_eq!(agent::find("../outside.bru", &all), None, "never outside the collection");
    assert_eq!(agent::find_folder("users", &collection).map(|it| it.name), Some("users".into()));
    assert!(agent::describe(&[]).starts_with("This checkout has no Bruno collection"));
}

#[test]
fn a_baseline_ignores_the_fields_named() {
    assert_eq!(history::fields("id, user.id\n*.at id"), ["id", "user.id", "*.at"]);
    assert!(history::matches(&["user", "id"], &["data".into(), "user".into(), "id".into()]));
    assert!(!history::matches(&["user", "id"], &["id".into()]));
    let before = entry(200, r#"{"id": 1, "name": "Ada", "user": {"id": 7}}"#, 0);
    let after = entry(200, r#"{"name": "Ada", "id": 2, "user": {"id": 8}}"#, 60);
    let kept = Baseline::new(before.clone(), vec!["id".into()], Vec::new());
    assert!(kept.difference(&after, |_| "t".into()).text.is_empty(), "ids aside, the same");
    assert_eq!(kept.note(), "Ignoring id · headers compared: Content-Type");
    let time = |_: jiff::Timestamp| "12:00".to_owned();
    let (said, keeping) = history::compare(&after, Some(&kept), None, None, None, false, time);
    assert!(
        said.starts_with("200 OK, compared with the baseline kept at 12:00 — Ignoring id"),
        "{said}"
    );
    assert!(said.ends_with("The same status, headers and body."), "{said}");
    assert!(keeping.is_none());
    // Nothing to compare with: it becomes the baseline.
    let (said, keeping) = history::compare(&after, None, None, None, None, false, time);
    assert!(said.contains("this response is now the request's baseline"), "{said}");
    assert_eq!(keeping.map(|it| it.entry), Some(after.clone()));
    // Against the previous one, the difference said.
    let (said, _) = history::compare(&after, None, Some(&before), None, None, false, time);
    assert!(said.contains("Different: +"), "{said}");
}
