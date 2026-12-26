//! What the tests share.

use std::ops::Range;

use overterm_notes::parser::Note;
use overterm_notes::yaml::Value;
use serde_json::{Value as Json, json};

/// The cases of a file in `tests/data`.
#[allow(dead_code, reason = "not every test reads cases")]
pub fn cases(file: &str) -> Vec<Json> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(file);
    let text = std::fs::read_to_string(&path).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// `actual` has everything `expected` says: of an object the fields named, of
/// a list all of it.
#[allow(dead_code, reason = "not every test reads cases")]
pub fn assert_holds(expected: &Json, actual: &Json, place: &str) {
    match (expected, actual) {
        (Json::Object(expected), Json::Object(actual)) => {
            for (key, value) in expected {
                let actual = actual.get(key).unwrap_or(&Json::Null);
                assert_holds(value, actual, &format!("{place}, {key}"));
            }
        }
        (Json::Array(some), Json::Array(all)) => {
            assert_eq!(some.len(), all.len(), "{place}: {expected} and {actual}");
            for (at, (expected, actual)) in some.iter().zip(all).enumerate() {
                assert_holds(expected, actual, &format!("{place} {at}"));
            }
        }
        (Json::Number(expected), Json::Number(actual)) => {
            assert_eq!(expected.as_f64(), actual.as_f64(), "{place}");
        }
        _ => assert_eq!(expected, actual, "{place}"),
    }
}

#[allow(dead_code, reason = "not every test reads cases")]
pub fn value_json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(value) => json!(value),
        Value::Integer(number) => json!(number),
        Value::Number(number) => json!(number),
        Value::Text(text) => json!(text),
        Value::List(items) => items.iter().map(value_json).collect(),
        Value::Map(pairs) => {
            pairs.iter().map(|(key, value)| (key.clone(), value_json(value))).collect()
        }
    }
}

#[allow(dead_code, reason = "not every test reads cases")]
pub fn note_json(text: &str, note: &Note) -> Json {
    let says = |range: &Range<usize>| text.get(range.clone()).expect("a place in the text");
    let links = note.links.iter().map(|link| {
        json!({
            "target": link.target, "heading": link.heading, "block": link.block,
            "alias": link.alias, "is_embed": link.is_embed, "is_markdown": link.is_markdown,
            "is_property": link.is_property, "line": link.line, "context": *link.context,
            "says": says(&link.range), "target_says": says(&link.target_range),
        })
    });
    let tags =
        note.tags.iter().map(|tag| json!({"name": tag.name, "says": tag.range.as_ref().map(says)}));
    let headings = note.headings.iter().map(|heading| {
        json!({
            "level": heading.level, "text": heading.text, "line": heading.line,
            "says": says(&heading.range),
        })
    });
    let tasks = note.tasks.iter().map(|task| {
        json!({
            "text": task.text, "status": task.status, "is_done": task.is_done(),
            "line": task.line, "says": says(&task.status_range),
        })
    });
    let blocks = note.blocks.iter().map(|block| json!({"id": block.id, "line": block.line}));
    json!({
        "front_matter": note.front_matter.as_ref().map(|it| says(&it.range)),
        "properties": value_json(&Value::Map(note.properties.clone())),
        "links": links.collect::<Json>(), "tags": tags.collect::<Json>(),
        "all_tags": note.all_tags(), "aliases": note.aliases, "title": note.title(),
        "headings": headings.collect::<Json>(), "tasks": tasks.collect::<Json>(),
        "blocks": blocks.collect::<Json>(),
    })
}
