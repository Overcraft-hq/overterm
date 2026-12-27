//! A setting's value as settings.json holds it (Swift's `SettingValue`): read
//! from what the file says, and written back as the Swift app writes it, so
//! that the two apps write the same text.

use std::collections::BTreeMap;

use serde_json::Value as Json;

/// One setting's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Double(f64),
    String(String),
    /// Names, in order.
    List(Vec<String>),
    /// Named entries, each a few fields of its own:
    /// `{ "a context": { "class": "production" } }`.
    Entries(BTreeMap<String, BTreeMap<String, Value>>),
    /// Small objects, each a few text fields, inside an entry: a context's
    /// saved charts, `[{ "title": …, "query": … }]`.
    Records(Vec<BTreeMap<String, String>>),
}

impl Value {
    /// From what the file holds; `None` for anything else: null, a list
    /// holding something other than strings or objects of plain values, an
    /// object that isn't one of objects. An entry's field that isn't a plain
    /// value is passed over.
    pub fn from_json(json: &Json) -> Option<Value> {
        match json {
            Json::Object(object) => {
                let mut entries = BTreeMap::new();
                for (name, raw) in object {
                    let Json::Object(fields) = raw else { return None };
                    let mut values = BTreeMap::new();
                    for (field, raw) in fields {
                        match Value::from_json(raw) {
                            Some(Value::Entries(_)) | None => continue,
                            Some(value) => {
                                values.insert(field.clone(), value);
                            }
                        }
                    }
                    entries.insert(name.clone(), values);
                }
                Some(Value::Entries(entries))
            }
            Json::Bool(value) => Some(Value::Bool(*value)),
            Json::Number(number) => {
                // Whole and under 1e15 is a whole number, as Swift reads it: 1e3 too.
                let float = number.as_f64()?;
                match float == float.round() && float.abs() < 1e15 {
                    true => Some(Value::Int(number.as_i64().unwrap_or(float as i64))),
                    false => Some(Value::Double(float)),
                }
            }
            Json::String(text) => Some(Value::String(text.clone())),
            Json::Array(items) => {
                if let Some(strings) = items
                    .iter()
                    .map(|it| it.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
                {
                    return Some(Value::List(strings));
                }
                // Each object's fields as text: a number or a flag said as JSON says
                // it, so that a typo in one is reported, never dropped silently.
                let mut records = Vec::new();
                for item in items {
                    let Json::Object(object) = item else { return None };
                    let mut record = BTreeMap::new();
                    for (field, raw) in object {
                        let text = match raw {
                            Json::String(text) => text.clone(),
                            Json::Number(_) | Json::Bool(_) => Value::from_json(raw)?.json(),
                            _ => return None,
                        };
                        record.insert(field.clone(), text);
                    }
                    records.push(record);
                }
                Some(Value::Records(records))
            }
            Json::Null => None,
        }
    }

    /// As a JSON value written into settings.json: a list on one line, and
    /// entries on one line too, sorted, so that the file can still be edited
    /// in place and the same entries write the same text.
    pub fn json(&self) -> String {
        match self {
            Value::Bool(value) => value.to_string(),
            Value::Int(value) => value.to_string(),
            Value::Double(value) if *value == value.round() && value.abs() < 1e15 => {
                (*value as i64).to_string()
            }
            Value::Double(value) => format_g(*value),
            Value::String(text) => quoted(text),
            Value::List(items) => {
                format!("[{}]", items.iter().map(|it| quoted(it)).collect::<Vec<_>>().join(", "))
            }
            Value::Entries(_) => {
                let members = self.members().unwrap_or_default();
                format!(
                    "{{{}}}",
                    members.into_iter().map(|(_, json)| json).collect::<Vec<_>>().join(", ")
                )
            }
            Value::Records(records) => {
                let written: Vec<String> = records
                    .iter()
                    .map(|record| {
                        let fields: Vec<String> = record
                            .iter()
                            .map(|(field, text)| format!("{}: {}", quoted(field), quoted(text)))
                            .collect();
                        format!("{{{}}}", fields.join(", "))
                    })
                    .collect();
                format!("[{}]", written.join(", "))
            }
        }
    }

    /// A list's items or entries' entries, each what tells it from the
    /// others (the item, the entry's name) and its JSON, for a value a person
    /// wrote over several lines, written back one a line with the comments of
    /// those still there ([`crate::edit::setting`]). `None` for a plain value.
    pub fn members(&self) -> Option<Vec<(String, String)>> {
        match self {
            Value::List(items) => Some(items.iter().map(|it| (it.clone(), quoted(it))).collect()),
            Value::Entries(entries) => Some(
                entries
                    .iter()
                    .map(|(name, fields)| {
                        let fields: Vec<String> = fields
                            .iter()
                            .map(|(field, value)| format!("{}: {}", quoted(field), value.json()))
                            .collect();
                        (name.clone(), format!("{}: {{{}}}", quoted(name), fields.join(", ")))
                    })
                    .collect(),
            ),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[String]> {
        match self {
            Value::List(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_entries(&self) -> Option<&BTreeMap<String, BTreeMap<String, Value>>> {
        match self {
            Value::Entries(entries) => Some(entries),
            _ => None,
        }
    }

    /// Records; an empty list too, which reads as one.
    pub fn as_records(&self) -> Option<Vec<BTreeMap<String, String>>> {
        match self {
            Value::Records(records) => Some(records.clone()),
            Value::List(items) if items.is_empty() => Some(Vec::new()),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        match self {
            Value::Int(value) => Some(*value as f64),
            Value::Double(value) => Some(*value),
            _ => None,
        }
    }
}

/// A string as Foundation's JSONSerialization writes it: `/` escaped too.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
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
    out
}

/// A number as C's `%g` writes it: six significant digits, an exponent where
/// it is very large or small, no trailing zeros.
pub fn format_g(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_owned();
    }
    if value.is_infinite() {
        return if value < 0.0 { "-inf" } else { "inf" }.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    const PRECISION: i32 = 6;
    let scientific = format!("{:.*e}", (PRECISION - 1) as usize, value);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if !(-4..PRECISION).contains(&exponent) {
        let mantissa = trim_zeros(mantissa);
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", exponent.abs())
    } else {
        let decimals = (PRECISION - 1 - exponent).max(0) as usize;
        trim_zeros(&format!("{value:.decimals$}")).to_owned()
    }
}

fn trim_zeros(number: &str) -> &str {
    match number.contains('.') {
        true => number.trim_end_matches('0').trim_end_matches('.'),
        false => number,
    }
}
