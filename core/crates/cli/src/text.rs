//! What `overterm` prints (Swift's `CLIText`): the usage, the tool list with
//! each tool's hints, a tool's help from its own schema, a call's answer, and
//! JSON as Foundation pretty-prints it, keys sorted.

use base64::Engine as _;
use serde_json::{Map, Value};

pub const USAGE: &str = r#"overterm — this pane's Overterm tools, from a shell or a script

Usage:
  overterm tools [--json]                      the tools this pane has, with their hints
  overterm help <tool>                         a tool's description and arguments
  overterm call <tool> [key=value …]           call a tool; prints its text
  overterm call <tool> --json '{"key": …}'     the arguments as one JSON object
  overterm call <tool> --json - < args.json    …read from standard input
  overterm call <tool> … --json                print the answer as JSON

  key=value is typed as the tool's schema says (a number, true/false,
  a,b,c for a list); key:=<json> passes JSON as it is.

Shortcuts:
  overterm note search <words…>                notes_search
  overterm note read <note>                    notes_read
  overterm browser open <url>                  browser_navigate
  overterm browser snapshot                    browser_snapshot

It runs in Overterm's panes only, through the pane's own bridge and
token, so every call is the pane's: the same settings, the same asks
before a write, the same refusals.

Exit status: 0 done; 1 the tool refused, failed or was declined (its
sentence on standard error); 2 a wrong call, or not in an Overterm
pane; 3 Overterm didn't answer."#;

fn string<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// A tool's hints, as `tools` and `help` say them.
pub fn hints(tool: &Value) -> String {
    let annotations = tool.get("annotations").and_then(Value::as_object);
    let flag = |key: &str, otherwise: bool| {
        annotations.and_then(|it| it.get(key)).and_then(Value::as_bool).unwrap_or(otherwise)
    };
    let mut words = if flag("readOnlyHint", false) {
        "read-only"
    } else if flag("destructiveHint", true) {
        "destructive"
    } else {
        "writes"
    }
    .to_owned();
    if flag("openWorldHint", true) {
        words.push_str(", outside");
    }
    words
}

/// One line a tool: its name, its hints, its description's first sentence.
pub fn tools(tools: &[Value]) -> String {
    if tools.is_empty() {
        return "This pane has no tools now: Settings gives agents none.".to_owned();
    }
    let rows: Vec<(String, String, String)> = tools
        .iter()
        .map(|tool| {
            (
                string(tool, "name").unwrap_or("?").to_owned(),
                format!("[{}]", hints(tool)),
                summary(string(tool, "description").unwrap_or("")),
            )
        })
        .collect();
    let name_width = rows.iter().map(|row| row.0.chars().count()).max().unwrap_or(0).min(28);
    let hint_width = rows.iter().map(|row| row.1.chars().count()).max().unwrap_or(0);
    rows.iter()
        .map(|(name, hint, text)| {
            format!("{}  {}  {text}", pad(name, name_width), pad(hint, hint_width))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A description's first sentence, cut to a line.
pub fn summary(text: &str) -> String {
    let line = text.split('\n').find(|it| !it.is_empty()).unwrap_or("");
    let sentence = match line.find(". ") {
        Some(end) => format!("{}.", &line[..end]),
        None => line.to_owned(),
    };
    if sentence.chars().count() > 100 {
        format!("{}…", sentence.chars().take(99).collect::<String>())
    } else {
        sentence
    }
}

fn pad(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count >= width { text.to_owned() } else { format!("{text}{}", " ".repeat(width - count)) }
}

/// `help <tool>`: everything its schema says.
pub fn help(tool: &Value) -> String {
    let name = string(tool, "name").unwrap_or("?");
    let mut lines = vec![format!("{name}  [{}]", hints(tool)), String::new()];
    if let Some(description) = string(tool, "description") {
        lines.push(description.to_owned());
    }
    let empty = Map::new();
    let schema = tool.get("inputSchema").and_then(Value::as_object).unwrap_or(&empty);
    let properties = schema.get("properties").and_then(Value::as_object).unwrap_or(&empty);
    let required: Vec<&str> = match schema.get("required").and_then(Value::as_array) {
        Some(items) if items.iter().all(Value::is_string) => {
            items.iter().filter_map(Value::as_str).collect()
        }
        _ => Vec::new(),
    };
    lines.push(String::new());
    if properties.is_empty() {
        lines.push("No arguments.".to_owned());
        lines.push(String::new());
        lines.push(format!("  overterm call {name}"));
        return lines.join("\n");
    }
    lines.push("Arguments:".to_owned());
    // Required first, then by name.
    let mut keys: Vec<&String> = properties.keys().collect();
    keys.sort_by_key(|key| (!required.contains(&key.as_str()), key.as_str()));
    for key in &keys {
        let property = properties.get(*key).unwrap_or(&Value::Null);
        let mut kind = type_name(property);
        if required.contains(&key.as_str()) {
            kind.push_str(", required");
        }
        let mut line = format!("  {key} ({kind})");
        if let Some(description) = string(property, "description").filter(|it| !it.is_empty()) {
            line.push_str(&format!(" — {description}"));
        }
        if let Some(choices) =
            property.get("enum").and_then(Value::as_array).filter(|it| !it.is_empty())
        {
            let said: Vec<String> = choices.iter().map(described).collect();
            line.push_str(&format!(" One of: {}.", said.join(", ")));
        }
        lines.push(line);
    }
    let example: Vec<String> = keys
        .iter()
        .filter(|key| required.contains(&key.as_str()))
        .map(|key| format!("{key}=…"))
        .collect();
    lines.push(String::new());
    lines.push(format!(
        "  overterm call {name}{}",
        if example.is_empty() { String::new() } else { format!(" {}", example.join(" ")) }
    ));
    lines.join("\n")
}

/// A value as Swift's string interpolation says it: a string as it is.
fn described(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(flag) => if *flag { "1" } else { "0" }.to_owned(),
        other => other.to_string(),
    }
}

fn type_name(property: &Value) -> String {
    let types: Vec<&str> = match property.get("type") {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(many)) if many.iter().all(Value::is_string) => {
            many.iter().filter_map(Value::as_str).collect()
        }
        _ => vec!["any"],
    };
    let mut words = types.join(" or ");
    if types.contains(&"array")
        && let Some(item) = property.get("items").and_then(|it| string(it, "type"))
    {
        words.push_str(&format!(" of {item}"));
    }
    words
}

/// A call's answer as text: each part's text, an image said and not printed,
/// anything else as JSON; and whether it is the tool's own refusal.
pub fn result(result: &Map<String, Value>) -> (String, bool) {
    let is_error = result.get("isError").and_then(Value::as_bool).unwrap_or(false);
    let mut parts = Vec::new();
    let content: Vec<&Value> = match result.get("content").and_then(Value::as_array) {
        Some(items) if items.iter().all(Value::is_object) => items.iter().collect(),
        _ => Vec::new(),
    };
    for item in content {
        match string(item, "type") {
            Some("text") => parts.push(string(item, "text").unwrap_or("").to_owned()),
            Some("image") => {
                let bytes = string(item, "data")
                    .and_then(|it| base64::engine::general_purpose::STANDARD.decode(it).ok())
                    .map_or(0, |it| it.len());
                parts.push(format!(
                    "[an image, {}, {bytes} bytes: --json gives its data]",
                    string(item, "mimeType").unwrap_or("?")
                ));
            }
            _ => parts.push(json(item)),
        }
    }
    if parts.is_empty()
        && let Some(structured) = result.get("structuredContent")
    {
        parts.push(json(structured));
    }
    (parts.join("\n"), is_error)
}

/// JSON as Foundation writes it pretty-printed, keys sorted, slashes as they are.
pub fn json(value: &Value) -> String {
    let mut out = String::new();
    write(value, 0, &mut out);
    out
}

fn write(value: &Value, depth: usize, out: &mut String) {
    let indent = |depth: usize| "  ".repeat(depth);
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => out.push_str(&number_text(number)),
        Value::String(text) => quote(text, out),
        Value::Array(items) => {
            out.push_str("[\n");
            for (index, item) in items.iter().enumerate() {
                out.push_str(&indent(depth + 1));
                write(item, depth + 1, out);
                if index + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            if items.is_empty() {
                out.push('\n');
            }
            out.push_str(&indent(depth));
            out.push(']');
        }
        Value::Object(object) => {
            out.push_str("{\n");
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort();
            for (index, key) in keys.iter().enumerate() {
                out.push_str(&indent(depth + 1));
                quote(key, out);
                out.push_str(" : ");
                write(&object[*key], depth + 1, out);
                if index + 1 < keys.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            if keys.is_empty() {
                out.push('\n');
            }
            out.push_str(&indent(depth));
            out.push('}');
        }
    }
}

/// A number as Foundation writes it: whole ones without a point.
fn number_text(number: &serde_json::Number) -> String {
    match (number.as_i64(), number.as_u64(), number.as_f64()) {
        (Some(integer), _, _) => integer.to_string(),
        (_, Some(integer), _) => integer.to_string(),
        (_, _, Some(float)) if float.fract() == 0.0 && float.abs() < 1e17 => format!("{float:.0}"),
        (_, _, Some(float)) => float.to_string(),
        _ => number.to_string(),
    }
}

fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}
