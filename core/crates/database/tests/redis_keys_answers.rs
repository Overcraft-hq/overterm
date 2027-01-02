//! `overterm_database::redis_keys` against what Swift answered
//! (`Tests/Answers/database`, `DatabaseRedisKeysAnswerTests`).

use overterm_database::redis_keys::{self, Folder, KeyEntry};
use serde_json::{Value, json};

fn folder(folder: &Folder) -> Value {
    json!({
        "name": folder.name,
        "prefix": folder.prefix,
        "count": folder.count,
        "keys": folder.keys.iter().map(|it| json!([it.name, it.kind])).collect::<Vec<_>>(),
        "folders": folder.folders.iter().map(self::folder).collect::<Vec<_>>(),
    })
}

#[test]
fn the_folders_are_swifts() {
    overterm_answers::load("database", "redis-key-tree").check(|input| {
        let kinds = ["string", "hash", "list"];
        let keys: Vec<KeyEntry> = input["keys"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(at, it)| KeyEntry {
                name: it.as_str().unwrap_or_default().to_owned(),
                kind: kinds[at % 3].to_owned(),
            })
            .collect();
        let delimiter = input["delimiter"].as_str().unwrap_or_default();
        folder(&redis_keys::tree(&keys, delimiter))
    });
}

#[test]
fn the_badges_are_swifts() {
    overterm_answers::load("database", "redis-key-type")
        .check(|input| json!(redis_keys::type_label(input.as_str().unwrap_or_default())));
}
