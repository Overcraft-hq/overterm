//! JSON written as Foundation writes it, where a file or a text the Swift app
//! made must come out the same: `JSONSerialization`'s and `JSONEncoder`'s
//! pretty form (two spaces, ` : `), keys sorted as a person sorts them, `/`
//! escaped unless told otherwise.

use serde_json::Value;

use crate::collation::standard_compare;

#[derive(Clone, Copy)]
struct Style {
    pretty: bool,
    escape_slashes: bool,
    /// An empty array or object pretty-printed with an empty line inside, as
    /// `JSONSerialization` does; `JSONEncoder` writes `[]` and `{}`.
    open_empty: bool,
}

/// `JSONSerialization`, `.prettyPrinted` and `.sortedKeys`.
pub fn serialization_pretty(value: &Value) -> String {
    write(value, Style { pretty: true, escape_slashes: true, open_empty: true })
}

/// `JSONSerialization`, `.prettyPrinted`, `.sortedKeys` and `.withoutEscapingSlashes`.
pub fn serialization_pretty_unescaped(value: &Value) -> String {
    write(value, Style { pretty: true, escape_slashes: false, open_empty: true })
}

/// `JSONSerialization`, `.sortedKeys` and `.withoutEscapingSlashes`, compact.
pub fn serialization_compact(value: &Value) -> String {
    write(value, Style { pretty: false, escape_slashes: false, open_empty: false })
}

/// A JSON value as the grid shows it (Swift's `HTTPDriverTransport.text`):
/// strings bare, booleans as words, numbers as written, the rest compact
/// JSON with sorted keys; `None` for null.
pub fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(it) => Some(if *it { "true" } else { "false" }.into()),
        Value::Number(number) => Some(number_text(number)),
        _ => Some(serialization_compact(value)),
    }
}

/// `JSONEncoder`, `.prettyPrinted` and `.sortedKeys`.
pub fn encoder_pretty(value: &Value) -> String {
    write(value, Style { pretty: true, escape_slashes: true, open_empty: false })
}

fn write(value: &Value, style: Style) -> String {
    let mut out = String::new();
    put(&mut out, value, style, 0);
    out
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn put(out: &mut String, value: &Value, style: Style, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(it) => out.push_str(if *it { "true" } else { "false" }),
        Value::Number(number) => out.push_str(&number_text(number)),
        Value::String(text) => quote(out, text, style.escape_slashes),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str(if style.pretty && style.open_empty { "[\n\n" } else { "[" });
                if style.pretty && style.open_empty {
                    indent(out, depth);
                }
                out.push(']');
                return;
            }
            out.push('[');
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                if style.pretty {
                    out.push('\n');
                    indent(out, depth + 1);
                }
                put(out, item, style, depth + 1);
            }
            if style.pretty {
                out.push('\n');
                indent(out, depth);
            }
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str(if style.pretty && style.open_empty { "{\n\n" } else { "{" });
                if style.pretty && style.open_empty {
                    indent(out, depth);
                }
                out.push('}');
                return;
            }
            let mut pairs: Vec<(&String, &Value)> = map.iter().collect();
            pairs.sort_by(|a, b| standard_compare(a.0, b.0));
            out.push('{');
            for (at, (key, item)) in pairs.into_iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                if style.pretty {
                    out.push('\n');
                    indent(out, depth + 1);
                }
                quote(out, key, style.escape_slashes);
                out.push_str(if style.pretty { " : " } else { ":" });
                put(out, item, style, depth + 1);
            }
            if style.pretty {
                out.push('\n');
                indent(out, depth);
            }
            out.push('}');
        }
    }
}

/// A number as Foundation writes it: whole numbers without a point, others
/// at their shortest.
fn number_text(number: &serde_json::Number) -> String {
    if let Some(whole) = number.as_i64() {
        return whole.to_string();
    }
    if let Some(whole) = number.as_u64() {
        return whole.to_string();
    }
    let value = number.as_f64().unwrap_or(0.0);
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    // The shortest digits that read back, in `%g`'s form past 1e16 or under 1e-4.
    let exponent = value.abs().log10().floor() as i32;
    if !(-4..16).contains(&exponent) {
        let written = format!("{value:e}");
        let (mantissa, power) = written.split_once('e').unwrap_or((&written, "0"));
        let power: i32 = power.parse().unwrap_or(0);
        return format!("{mantissa}e{}{:02}", if power < 0 { '-' } else { '+' }, power.abs());
    }
    format!("{value}")
}

/// A JSON string as Foundation writes one.
pub fn quote(out: &mut String, text: &str, escape_slashes: bool) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' if escape_slashes => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}
