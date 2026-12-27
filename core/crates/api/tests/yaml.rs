//! YAML read as Swift's `YAMLReader` reads it, and an OpenAPI document in
//! YAML made into requests (`Tests/Answers/api`, `APIYAMLAnswerTests`).

use overterm_answers::{load, text};
use overterm_api::import::{Json, parse_document};
use overterm_api::{openapi, yaml};
use serde_json::{Map, Value, json};

/// Swift's `description` of a double.
fn swift_double(value: f64) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.into();
    }
    let text = value.to_string();
    if text.contains('.') { text } else { format!("{text}.0") }
}

fn plain(value: &Json) -> Value {
    match value {
        Json::Null => Value::Null,
        Json::Bool(it) => json!(it),
        Json::Integer(digits) => serde_json::from_str(digits).unwrap_or(Value::Null),
        Json::Float(it) => json!({ "double": swift_double(*it) }),
        Json::String(text) => json!(text),
        Json::Array(items) => items.iter().map(plain).collect(),
        Json::Object(entries) => entries
            .iter()
            .map(|(key, value)| (key.clone(), plain(value)))
            .collect::<Map<_, _>>()
            .into(),
    }
}

#[test]
fn yaml_read() {
    load("api", "yaml").check(|input| {
        let text = text(input, "text");
        json!({
            "parse": yaml::parse(text).map_or(json!("nil"), |it| plain(&it)),
            "documents": yaml::documents(text).map_or(json!("nil"), |it| it.iter().map(plain).collect()),
        })
    });
}

#[test]
fn an_openapi_document_in_yaml() {
    load("api", "yaml-openapi").check(|input| {
        let document = parse_document(text(input, "text")).expect("a document");
        let imported = openapi::make(&document, None);
        json!({
            "name": imported.name, "requests": imported.root.all_requests().iter().map(|it| it.file.text()).collect::<Vec<_>>(),
            "collection": imported.collection_file.as_ref().map(|it| it.text()),
            "environments": imported.environments.iter().map(|it| json!([it.name, it.file.text()])).collect::<Vec<_>>(),
            "notes": imported.notes,
        })
    });
}
