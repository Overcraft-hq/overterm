//! Working sets as Swift's `WorkingSet` and `WorkingSetStore` answer them
//! (`Tests/Answers/working-sets`).

use std::collections::BTreeMap;
use std::path::Path;

use overterm_answers::{load, text};
use overterm_browser::url::Url;
use overterm_saved_layouts::working_set::{self, Store, WorkingSet};
use serde_json::{Value, json};

#[test]
fn kept_and_followed() {
    load("working-sets", "kept").check(|input| {
        match Url::parse(input.as_str().expect("an address")) {
            Some(url) => json!(working_set::kept(&url)),
            None => json!("no URL"),
        }
    });
    load("working-sets", "followed").check(|input| {
        let moves: BTreeMap<i64, i64> = input["moves"]
            .as_object()
            .expect("moves")
            .iter()
            .map(|(from, to)| (from.parse().expect("a port"), to.as_i64().expect("a port")))
            .collect();
        json!(working_set::followed(text(input, "value"), &moves))
    });
}

fn made(input: &Value) -> WorkingSet {
    let pages: Vec<Url> = input["pages"]
        .as_array()
        .expect("pages")
        .iter()
        .filter_map(|it| Url::parse(it.as_str().expect("an address")))
        .collect();
    let mut set = WorkingSet::new("/repo/shop", &pages, 1_800_000_000);
    let field = |key: &str| input.get(key).and_then(Value::as_str).map(str::to_string);
    set.api_environment = field("api");
    set.database = field("database");
    set.database_name = field("databaseName");
    set.compose_project = field("compose");
    set
}

#[test]
fn made_and_shown() {
    load("working-sets", "made").check(|input| {
        let set = made(input);
        json!({ "pages": set.pages, "isEmpty": set.is_empty(), "lines": set.lines() })
    });
    load("working-sets", "connection").check(|input| {
        let connections: Vec<(String, String)> = input["connections"]
            .as_array()
            .expect("connections")
            .iter()
            .map(|it| {
                (it[0].as_str().expect("an id").into(), it[1].as_str().expect("a name").into())
            })
            .collect();
        let mut set = input["set"].clone();
        set["pages"] = json!([]);
        json!(made(&set).database_connection(&connections))
    });
}

/// Its keys are checkouts' real paths, and Swift's are a Mac's: on Windows `/repo/shop` is
/// another path. What the store does there is `an_unreadable_file_is_set_aside`'s.
#[cfg(unix)]
#[test]
fn the_file() {
    let answers = load("working-sets", "file");
    answers.check(|input| {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("working-sets.json");
        std::fs::write(&file, input.as_str().expect("a file")).expect("written");
        let checkout = Path::new("/repo/shop");
        let mut store = Store::new(&file);
        let read = store.working_set(checkout).map(|set| {
            json!({
                "checkout": set.checkout, "pages": set.pages, "api": set.api_environment,
                "database": set.database, "databaseName": set.database_name,
                "compose": set.compose_project, "saved": set.saved,
            })
        });
        let page = Url::parse("http://localhost:8080/orders/1?t=x").expect("an address");
        let mut set = WorkingSet::new("/repo/shop", &[page], 1_800_000_000);
        set.api_environment = Some("local".into());
        set.database = Some("00000000-0000-0000-0000-00000000000A".into());
        set.database_name = Some("shop/db".into());
        set.compose_project = Some("shop".into());
        store.remember(set, checkout).expect("remembered");
        let written = std::fs::read_to_string(&file).expect("read");
        json!({ "read": read, "written": written })
    });
}

/// Readable by its owner alone from the first byte, over a file that was
/// readable by others, and nothing left beside it.
#[cfg(unix)]
#[test]
fn written_privately_over_a_readable_file() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("sets.json");
    std::fs::write(&file, "old").expect("written");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).expect("set");
    working_set::write_privately(b"new", &file).expect("written");
    assert_eq!(std::fs::read_to_string(&file).expect("read"), "new");
    let mode = std::fs::metadata(&file).expect("there").permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let names: Vec<_> = std::fs::read_dir(folder.path()).expect("listed").flatten().collect();
    assert_eq!(names.len(), 1, "nothing left beside it");
}

/// A file that can't be read is set aside before the new one takes its place.
#[test]
fn an_unreadable_file_is_set_aside() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("working-sets.json");
    std::fs::write(&file, "not json").expect("written");
    let mut store = Store::new(&file);
    assert_eq!(store.working_set(Path::new("/repo/shop")), None);
    store
        .remember(WorkingSet::new("/repo/shop", &[], 0), Path::new("/repo/shop"))
        .expect("remembered");
    let aside = std::fs::read_dir(folder.path())
        .expect("listed")
        .flatten()
        .filter(|it| it.file_name().to_string_lossy().contains(".unreadable-"))
        .count();
    assert_eq!(aside, 1);
}
