//! `overterm_database::storage_copy` against what Swift answered
//! (`Tests/Answers/database/storage-copy`, `DatabaseStorageCopyAnswerTests`).

use overterm_database::storage_copy;
use serde_json::{Value, json};

#[test]
fn a_files_new_keys_are_swifts() {
    overterm_answers::load("database", "storage-copy").check(|input| {
        if let Some(key) = input["key"].as_str() {
            return json!({
                "folder": storage_copy::folder(key),
                "name": storage_copy::name(key),
                "copyName": storage_copy::copy_name(key),
            });
        }
        if let Some(key) = input["renamed"].as_str() {
            return json!(storage_copy::renamed(key, input["to"].as_str().unwrap()));
        }
        if let Some(target) = input["moved"].as_str() {
            return json!(storage_copy::moved(target));
        }
        let lifetimes: Vec<Value> = storage_copy::LINK_LIFETIMES
            .iter()
            .map(|(title, seconds)| json!([title, *seconds as i64]))
            .collect();
        json!(lifetimes)
    });
}
