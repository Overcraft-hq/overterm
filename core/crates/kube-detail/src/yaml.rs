//! An object as `kubectl get -o yaml` writes it: keys in order, a list as far in as its key,
//! a text quoted only where YAML would take it for something else, and one of several lines
//! as a block.
//!
//! What the detail shows of an object goes through [`shown`]: an environment's values that
//! look like passwords by their names are masked in it.

pub mod edit;
pub mod file;
mod read;
mod served;

use std::fmt::Write as _;
use std::sync::LazyLock;

use overterm_masking::names::masked;
use regex::Regex;
use serde_json::{Map, Value};

pub use read::read;
pub use served::as_served;

use crate::object::Object;

/// The YAML tab's text.
pub fn shown(object: &Object) -> String {
    write(&masking(object.json()))
}

/// Every container's `env`, at whatever depth. A value that comes from a Secret is only a
/// name there, and stays.
pub(crate) fn masking(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    let value = match value {
                        Value::Array(env) if key == "env" => env.iter().map(variable).collect(),
                        _ => masking(value),
                    };
                    (key.clone(), value)
                })
                .collect(),
        ),
        Value::Array(list) => list.iter().map(masking).collect(),
        _ => value.clone(),
    }
}

fn variable(variable: &Value) -> Value {
    let mut variable = masking(variable);
    if let (Some(name), Some(value)) = (variable["name"].as_str(), variable["value"].as_str()) {
        variable["value"] = masked(name, value).into();
    }
    variable
}

pub fn write(value: &Value) -> String {
    let mut out = String::new();
    match value {
        Value::Object(map) if !map.is_empty() => mapping(map, 0, &mut out),
        Value::Array(list) if !list.is_empty() => sequence(list, 0, &mut out),
        _ => {
            scalar(value, 0, &mut out);
            out.push('\n');
        }
    }
    out
}

fn pad(indent: usize, out: &mut String) {
    let _ = write!(out, "{:indent$}", "");
}

fn mapping(map: &Map<String, Value>, indent: usize, out: &mut String) {
    // Whether a map of the library's is in order is up to all who use it.
    let mut fields: Vec<_> = map.iter().collect();
    fields.sort_unstable_by_key(|it| it.0);
    for (at, (key, value)) in fields.into_iter().enumerate() {
        // The first of an item of a list stands beside its dash.
        if at > 0 || !out.ends_with("- ") {
            pad(indent, out);
        }
        plain_or_quoted(key, out);
        out.push(':');
        match value {
            Value::Object(map) if !map.is_empty() => {
                out.push('\n');
                mapping(map, indent + 2, out);
            }
            Value::Array(list) if !list.is_empty() => {
                out.push('\n');
                sequence(list, indent, out);
            }
            _ => {
                out.push(' ');
                scalar(value, indent + 2, out);
                out.push('\n');
            }
        }
    }
}

fn sequence(list: &[Value], indent: usize, out: &mut String) {
    for (at, item) in list.iter().enumerate() {
        if at > 0 || !out.ends_with("- ") {
            pad(indent, out);
        }
        out.push_str("- ");
        match item {
            Value::Object(map) if !map.is_empty() => mapping(map, indent + 2, out),
            Value::Array(list) if !list.is_empty() => sequence(list, indent + 2, out),
            _ => {
                scalar(item, indent + 2, out);
                out.push('\n');
            }
        }
    }
}

fn scalar(value: &Value, indent: usize, out: &mut String) {
    match value {
        Value::Object(_) => out.push_str("{}"),
        Value::Array(_) => out.push_str("[]"),
        Value::String(text) => string(text, indent, out),
        _ => {
            let _ = write!(out, "{value}");
        }
    }
}

/// A block keeps no space at a line's end and none before the first line; one with a tab or
/// a control in it is quoted too.
fn string(text: &str, indent: usize, out: &mut String) {
    let is_block = text.contains('\n')
        && !text.contains(|it: char| it != '\n' && it.is_control())
        && !text.starts_with([' ', '\n'])
        && !text.ends_with("\n\n")
        && !text.split('\n').any(|line| line.ends_with(' '));
    if !is_block {
        return plain_or_quoted(text, out);
    }
    let body = text.strip_suffix('\n');
    out.push_str(if body.is_some() { "|" } else { "|-" });
    for line in body.unwrap_or(text).split('\n') {
        out.push('\n');
        if !line.is_empty() {
            pad(indent, out);
            out.push_str(line);
        }
    }
}

fn plain_or_quoted(text: &str, out: &mut String) {
    if !needs_quotes(text) {
        return out.push_str(text);
    }
    out.push('"');
    for it in text.chars() {
        match it {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            it if it.is_control() => {
                let _ = write!(out, "\\x{:02X}", it as u32);
            }
            it => out.push(it),
        }
    }
    out.push('"');
}

fn needs_quotes(text: &str) -> bool {
    /// What YAML 1.1 takes for a number: of any base, with `_` in it, and `1:20`.
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^[-+]?(?:0|[1-9][0-9_]*|0[0-7_]+|0x[0-9a-fA-F_]+|0b[01_]+|0o[0-7_]+",
            r"|(?:[0-9][0-9_]*)?\.[0-9_]*(?:[eE][-+]?[0-9]+)?|[0-9][0-9_]*[eE][-+]?[0-9]+",
            r"|[0-9][0-9_]*(?::[0-5]?[0-9])+(?:\.[0-9_]*)?)$"
        ))
        .expect("a pattern of our own")
    });
    const WORDS: [&str; 14] = [
        "true", "false", "yes", "no", "on", "off", "y", "n", "null", "~", ".nan", ".inf", "-.inf",
        "+.inf",
    ];
    let mut signs = text.chars();
    let Some(first) = signs.next() else { return true };
    if first.is_whitespace() || text.ends_with([' ', ':']) {
        return true;
    }
    if "-?:".contains(first) {
        // `-x` is plain; `-` alone, or before a space, isn't.
        if signs.next().is_none_or(|it| it == ' ') {
            return true;
        }
    } else if ",[]{}#&*!|>'\"%@`".contains(first) {
        return true;
    }
    text.contains(": ")
        || text.contains(" #")
        || text.contains(char::is_control)
        || text.contains(['\u{2028}', '\u{2029}'])
        || WORDS.iter().any(|it| it.eq_ignore_ascii_case(text))
        || (text != "." && NUMBER.is_match(text))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn as_kubectl_writes_it() {
        let object = json!({
            "kind": "Pod",
            "apiVersion": "v1",
            "metadata": { "name": "web", "labels": {}, "finalizers": [] },
            "spec": {
                "containers": [
                    { "name": "app", "args": ["-v", "--level=2"], "ports": [{ "port": 80 }] },
                    { "name": "side", "stdin": true },
                ],
                "grid": [[1, 2.5], [null]],
            },
        });
        let text = "\
apiVersion: v1
kind: Pod
metadata:
  finalizers: []
  labels: {}
  name: web
spec:
  containers:
  - args:
    - -v
    - --level=2
    name: app
    ports:
    - port: 80
  - name: side
    stdin: true
  grid:
  - - 1
    - 2.5
  - - null
";
        assert_eq!(write(&object), text);
    }

    #[test]
    fn a_text_reads_back_as_itself() {
        for (text, said) in [
            ("web", "web"),
            ("", "\"\""),
            ("true", "\"true\""),
            ("No", "\"No\""),
            ("1.5", "\"1.5\""),
            ("012", "\"012\""),
            ("1:20", "\"1:20\""),
            ("1.2.3", "1.2.3"),
            ("a: b", "\"a: b\""),
            ("a:b", "a:b"),
            ("a #b", "\"a #b\""),
            ("*", "\"*\""),
            ("-", "\"-\""),
            ("-x", "-x"),
            (" a", "\" a\""),
            ("a\tb", "\"a\\tb\""),
            ("a\u{1b}[2J", "\"a\\x1B[2J\""),
            ("say \"hi\"", "say \"hi\""),
        ] {
            assert_eq!(write(&json!(text)), format!("{said}\n"), "{text:?}");
        }
    }

    #[test]
    fn several_lines_are_a_block() {
        let map = json!({ "a": "one\n\ntwo\n", "b": "one\ntwo", "c": "one \ntwo", "d": "\none" });
        let text = "a: |\n  one\n\n  two\nb: |-\n  one\n  two\nc: \"one \\ntwo\"\nd: \"\\none\"\n";
        assert_eq!(write(&map), text);
    }

    #[test]
    fn a_password_is_masked_at_any_depth() {
        let env = json!([
            { "name": "DB_PASSWORD", "value": "hunter22" },
            { "name": "DB_URL", "value": "postgres://shop:hunter22@db.acme.example/shop" },
            { "name": "LEVEL", "value": "debug" },
            { "name": "API_TOKEN", "valueFrom": { "secretKeyRef": { "name": "api", "key": "token" } } },
        ]);
        let template = json!({ "spec": { "containers": [{ "name": "app", "env": env }] } });
        let object = json!({
            "kind": "CronJob",
            "metadata": { "name": "web" },
            "spec": { "jobTemplate": { "spec": { "template": template } } },
        });
        let text = shown(&Object::of(object).unwrap());
        assert!(!text.contains("hunter22"), "{text}");
        for stays in ["value: debug", "key: token", "db.acme.example/shop"] {
            assert!(text.contains(stays), "{stays}: {text}");
        }
    }
}
