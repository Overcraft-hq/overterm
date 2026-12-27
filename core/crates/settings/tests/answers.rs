//! Reading and editing against what Swift's `SettingsJSON` answered
//! (`Tests/Answers/settings`, `SettingsAnswerTests`).

use overterm_answers::text;
use overterm_settings::{edit, read};
use serde_json::{Value, json};

/// A number as Foundation writes it: a whole one without its point.
fn as_swift(value: Value) -> Value {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(float) if number.is_f64() && float.fract() == 0.0 && float.abs() < 9.0e15 => {
                json!(float as i64)
            }
            _ => Value::Number(number),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(as_swift).collect()),
        Value::Object(object) => {
            Value::Object(object.into_iter().map(|(key, value)| (key, as_swift(value))).collect())
        }
        other => other,
    }
}

#[test]
fn a_file_is_read_as_json5() {
    overterm_answers::load("settings", "read").check(|input| {
        let file = text(input, "text");
        json!({
            "object": read::object(file).map_or_else(|_| json!({"error": true}), |it| as_swift(Value::Object(it))),
            "array": read::array(file).map_or_else(|_| json!({"error": true}), |it| as_swift(Value::Array(it))),
        })
    });
}

#[test]
fn a_value_is_changed_on_its_line() {
    overterm_answers::load("settings", "edit-in-place").check(|input| {
        let members: Option<Vec<(String, String)>> = input.get("members").map(|members| {
            members
                .as_array()
                .expect("a list")
                .iter()
                .map(|pair| {
                    let pair = pair.as_array().expect("a pair");
                    (
                        pair[0].as_str().expect("a name").to_owned(),
                        pair[1].as_str().expect("json").to_owned(),
                    )
                })
                .collect()
        });
        let json = input.get("json").and_then(Value::as_str);
        json!(edit::setting(text(input, "text"), text(input, "key"), json, members.as_deref()))
    });
}

#[test]
fn a_garbled_file_is_still_read_and_edited() {
    let read_cases = overterm_answers::load("settings", "read");
    read_cases
        .survives("text", 128, |text| (read::object(text).is_ok(), read::array(text).is_ok()));
    let edits = overterm_answers::load("settings", "edit-in-place");
    edits.survives("text", 128, |text| edit::setting(text, "a", Some("1"), None));
    edits.survives("text", 128, |text| edit::setting(text, "kubernetes.agentWrites", None, None));
    let members = [("a".to_owned(), "\"a\"".to_owned())];
    edits.survives("text", 128, |text| {
        edit::setting(text, "kubernetes.contexts", Some("{}"), Some(&members))
    });
}
