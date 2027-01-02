//! JSON5 as Foundation reads it; the shared answers (`tests/answers.rs`)
//! hold the rest against Swift's own.

use serde_json::json;

use super::*;

#[test]
fn comments_and_trailing_commas_are_read() {
    let text = "{\n  // mine\n  \"a\": [1, 2,], /* block */ \"b\": 'x',\n  c: 0x10,\n}\n";
    assert_eq!(Value::Object(object(text).expect("read")), json!({"a": [1, 2], "b": "x", "c": 16}));
}

#[test]
fn nothing_but_comments_is_nothing() {
    assert_eq!(object(" // a\n/* b */\n").expect("read"), Map::new());
    assert_eq!(array("").expect("read"), Vec::<Value>::new());
}

#[test]
fn the_first_of_a_name_given_twice_stays() {
    assert_eq!(Value::Object(object("{\"a\": 1, \"a\": 2}").expect("read")), json!({"a": 1}));
}

#[test]
fn what_is_not_json5_says_where() {
    assert!(object("{\"a\": 1 \"b\": 2}").expect_err("no comma").message.contains("line 1"));
    assert!(object("{\n\"a\": ").is_err());
    assert!(object("[]").is_err());
    assert!(array("{}").is_err());
    assert!(object("/* never closed").is_err());
}

#[test]
fn numbers_are_whole_where_they_can_be() {
    assert_eq!(value("-12").expect("read"), Some(json!(-12)));
    assert_eq!(value("1.5e3").expect("read"), Some(json!(1500.0)));
    assert_eq!(value(".5").expect("read"), Some(json!(0.5)));
    assert_eq!(value("+3").expect("read"), Some(json!(3)));
}

#[test]
fn a_deep_file_is_refused_not_overflowed() {
    assert!(value(&"[".repeat(100_000)).is_err());
}
