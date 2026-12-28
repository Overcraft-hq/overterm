//! The snapshot as an agent reads it, and the names that say a field holds a
//! secret, against what Swift answered (`Tests/Answers/browser`,
//! `BrowserSnapshotAnswerTests`).

use overterm_answers::load;
use overterm_browser::agent::{self, describe, is_secret_field};
use serde_json::{Map, Value, json};

#[test]
fn secret_fields() {
    load("browser", "secret-field").check(|input| json!(is_secret_field(input.as_str().unwrap())));
}

#[test]
fn snapshot_text() {
    load("browser", "snapshot-text").check(|input| json!(describe(input.as_object().unwrap())));
}

#[test]
fn a_scripts_arguments_come_before_it_as_constants() {
    let mut arguments = Map::new();
    arguments.insert("ref".into(), json!("e3"));
    arguments.insert("text".into(), json!("a\u{2028}b\"</script>"));
    arguments.insert("submit".into(), Value::Bool(true));
    let script = agent::script(agent::TYPE, &arguments);
    // In whatever order the map keeps them: GPUI's build keeps insertion order.
    let (head, _) = script.split_once("const __ot = ").unwrap();
    let mut lines: Vec<&str> = head.lines().collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        ["const ref = \"e3\";", "const submit = true;", "const text = \"a\\u2028b\\\"</script>\";"]
    );
    assert!(script.ends_with("return 'ok';"));
}

#[test]
fn keys() {
    load("browser", "agent-key").check(|input| match agent::key(input.as_str().unwrap()) {
        None => Value::Null,
        Some(key) => json!({
            "key": key.key, "code": key.code, "keyCode": key.key_code, "control": key.control,
            "shift": key.shift, "alt": key.alt, "meta": key.meta, "printable": key.is_printable(),
        }),
    });
}

#[test]
fn wait_timeouts() {
    load("browser", "agent-wait-timeout").check(|input| {
        let given = input.get("timeout").filter(|it| !it.is_null());
        agent::json_number(agent::wait_timeout(given))
    });
}

#[test]
fn scroll_arguments() {
    load("browser", "agent-scroll-arguments").check(|input| {
        match agent::scroll_arguments(input.as_object().unwrap()) {
            Ok(arguments) => json!({"arguments": arguments}),
            Err(error) => json!({"error": error}),
        }
    });
}

#[test]
fn scroll_places() {
    load("browser", "agent-scroll-place").check(|input| {
        let number = |name: &str| input[name].as_f64().unwrap();
        let place = agent::ScrollPlace {
            x: number("x"),
            y: number("y"),
            max_x: number("maxX"),
            max_y: number("maxY"),
        };
        json!(place.described())
    });
}
