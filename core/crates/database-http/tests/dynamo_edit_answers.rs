//! DynamoDB's items edited, against what Swift's `DynamoEdits` answered
//! (`Tests/Answers/database/edit-dynamo`, `DatabaseDynamoEditingAnswerTests`).

mod edits;

use overterm_database::editing::shape;
use overterm_database::result::QueryResult;
use overterm_database_http::dynamo_edit;
use serde_json::{Value, json};

fn orders() -> serde_json::Map<String, Value> {
    json!({
        "KeySchema": [{"AttributeName": "sk", "KeyType": "RANGE"}, {"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}, {"AttributeName": "sk", "AttributeType": "N"}],
    })
    .as_object()
    .unwrap()
    .clone()
}

#[test]
fn items_edited() {
    let columns: Vec<String> = ["pk", "sk", "name", "n", "ok", "tags", "nums", "m", "l", "blob"]
        .map(String::from)
        .to_vec();
    let types: Vec<String> =
        ["S", "", "S", "N", "BOOL", "SS", "NS", "M", "L", "B"].map(String::from).to_vec();
    let read = QueryResult { columns, types, ..QueryResult::default() };
    let editable = dynamo_edit::editable("or\"ders", &orders(), &read).unwrap();
    overterm_answers::load("database", "edit-dynamo").check(|input| {
        if let Some(statement) = input.get("reads-index") {
            return json!(dynamo_edit::reads_index(statement.as_str().unwrap()));
        }
        if input.get("editable").is_some() {
            let result = QueryResult {
                columns: edits::strings(&input["columns"]),
                types: edits::strings(&input["types"]),
                ..QueryResult::default()
            };
            let description = input["description"].as_object().unwrap();
            return edits::editable(&dynamo_edit::editable("orders", description, &result));
        }
        if input.get("statements").is_some() {
            let rows = edits::rows(&input["rows"]);
            let edits = edits::edits(&input["edits"], &rows);
            return shape::statements(&dynamo_edit::statements(&edits, &rows, &editable));
        }
        match dynamo_edit::literal(
            input["literal"].as_str().unwrap(),
            input["type"].as_str().unwrap(),
        ) {
            Ok(text) => json!(text),
            Err(why) => json!({"refused": why.message()}),
        }
    });
}
