//! Elasticsearch's and OpenSearch's hits edited, against what Swift's
//! `SearchEdits` answered (`Tests/Answers/database/edit-search`,
//! `DatabaseSearchEditingAnswerTests`).

mod edits;

use overterm_database::console::search::Request;
use overterm_database::editing::shape;
use overterm_database::result::QueryResult;
use overterm_database_http::search_edit;
use serde_json::json;

fn result(input: &serde_json::Value) -> QueryResult {
    QueryResult {
        columns: edits::strings(&input["columns"]),
        types: edits::strings(&input["types"]),
        ..QueryResult::default()
    }
}

#[test]
fn hits_edited() {
    overterm_answers::load("database", "edit-search").check(|input| {
        if let Some(request) = input.get("editable") {
            let request = Request::parse(request.as_str().unwrap()).unwrap();
            return edits::editable(&search_edit::editable(&request, &result(input)));
        }
        if input.get("statements").is_some() {
            let request = Request::parse(input["request"].as_str().unwrap()).unwrap();
            let editable = search_edit::editable(&request, &result(input)).unwrap();
            let rows = edits::rows(&input["rows"]);
            let edits = edits::edits(&input["edits"], &rows);
            return shape::statements(&search_edit::statements(&edits, &rows, &editable));
        }
        if let Some(text) = input.get("value") {
            return match search_edit::value(text.as_str().unwrap(), input["type"].as_str().unwrap())
            {
                Ok(value) => json!({"json": search_edit::json_text(&value)}),
                Err(why) => json!({"refused": why.message()}),
            };
        }
        json!(search_edit::segment(input["segment"].as_str().unwrap()))
    });
}
