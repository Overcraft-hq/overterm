//! The clipboard history's file as Swift's `ClipboardStore` answers it
//! (`Tests/Answers/clipboard/store`): a run of calls on a file of the test's
//! own and what each answered, then the file's and its folder's modes — which
//! a Unix has.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use overterm_answers::load;
use overterm_clipboard::ClipKind;
use overterm_clipboard::store::{ClipItem, ClipboardStore};
use serde_json::{Value, json};

fn item(item: &ClipItem) -> Value {
    json!({
        "id": item.id, "kind": item.kind.name(), "text": item.text, "app": item.app,
        "appName": item.app_name, "pinned": item.pinned, "secret": item.secret,
        "createdAt": item.created_at,
    })
}

fn answer(store: &ClipboardStore, op: &[Value]) -> Value {
    let text = |at: usize| op[at].as_str().expect("text");
    let int = |at: usize| op[at].as_i64().expect("a number");
    let flag = |at: usize| op[at].as_bool().expect("a flag");
    match text(0) {
        "text" => json!(store.insert_text(
            text(1),
            ClipKind::from_name(text(2)).unwrap_or(ClipKind::Text),
            text(3),
            text(4),
            flag(5),
            int(6),
        )),
        "image" => {
            let png = STANDARD.decode(text(1)).expect("base64");
            json!(store.insert_image(&png, text(2), text(3), text(4), flag(5), int(6)))
        }
        "pin" => {
            store.set_pinned(int(1), flag(2));
            Value::Null
        }
        "delete" => {
            store.delete(int(1));
            Value::Null
        }
        "clear" => {
            store.clear_unpinned();
            Value::Null
        }
        "deleteSecrets" => json!(store.delete_secrets()),
        "deleteAll" => {
            store.delete_all();
            Value::Null
        }
        "limits" => {
            store.enforce_limits(int(1), int(2), int(3));
            Value::Null
        }
        "recent" => json!(store.recent(int(1), text(2)).iter().map(item).collect::<Vec<_>>()),
        "image?" => json!(store.image_data(int(1)).map(|it| STANDARD.encode(it))),
        "count" => json!(store.count(flag(1))),
        "last" => json!(store.last_text()),
        other => panic!("no op {other}"),
    }
}

#[test]
fn runs_of_calls() {
    load("clipboard", "store").check(|input| {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("history/clipboard.sqlite");
        let store = ClipboardStore::open(&file);
        let answers: Vec<Value> = input
            .as_array()
            .expect("a run")
            .iter()
            .map(|op| answer(&store, op.as_array().expect("an op")))
            .collect();
        let mode = |path: &std::path::Path| {
            std::fs::metadata(path).ok().map(|it| it.permissions().mode() & 0o777)
        };
        json!({
            "answers": answers, "open": store.is_open(), "mode": mode(&file),
            "folderMode": mode(file.parent().expect("a folder")),
        })
    });
}
