//! `observability::selector` against what Swift answered
//! (`Tests/Answers/database/observability-selector`,
//! `DatabaseObservabilitySelectorAnswerTests`).

use overterm_database::connection::Kind;
use overterm_database::observability::selector;
use serde_json::json;

#[test]
fn a_values_query_is_swifts() {
    overterm_answers::load("database", "observability-selector").check(|input| {
        let kind = Kind::from_raw(input["kind"].as_str().unwrap()).unwrap();
        let (name, value) = (input["name"].as_str().unwrap(), input["value"].as_str().unwrap());
        json!(selector(kind, name, value))
    });
}
