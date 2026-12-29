//! A bucket's page as an agent reads it (`storage::describe`) against what
//! Swift answered (`Tests/Answers/database/storage-listing`,
//! `DatabaseServerTextAnswerTests`).

use overterm_database_http::storage::{self, Listing, Object};
use serde_json::json;

#[test]
fn a_buckets_page_reads_as_swifts() {
    overterm_answers::load("database", "storage-listing").check(|input| {
        let listing = &input["listing"];
        let page = Listing {
            folders: listing["folders"]
                .as_array()
                .unwrap()
                .iter()
                .map(|it| it.as_str().unwrap().to_owned())
                .collect(),
            objects: listing["objects"]
                .as_array()
                .unwrap()
                .iter()
                .map(|it| Object {
                    key: it["key"].as_str().unwrap().to_owned(),
                    size: it["size"].as_i64().unwrap(),
                    modified: None,
                })
                .collect(),
            next: listing["next"].as_str().map(str::to_owned),
        };
        let bucket = input["bucket"].as_str().unwrap();
        json!(storage::describe(&page, bucket, input["prefix"].as_str().unwrap()))
    });
}
