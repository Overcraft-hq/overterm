//! YAML read into what `JSONSerialization` would give for the same data
//! (Swift's `YAMLReader`): maps, lists, strings, numbers, booleans and
//! nulls, a plain scalar typed by YAML 1.2's core schema as the editor's
//! grammar types it. Anchors and aliases resolve, `<<` merges a map in,
//! tags are ignored. A text that isn't YAML whole is `None`, not a guess.

use saphyr_parser::{Event, Parser, ScalarStyle};

use crate::import::Json;

/// The first document's value; `None` for a text with none, or not YAML.
pub fn parse(text: &str) -> Option<Json> {
    documents(text)?.into_iter().next()
}

/// Every document of a stream (`---` between them), in order; an empty one
/// is null. `None` when the text isn't YAML whole.
pub fn documents(text: &str) -> Option<Vec<Json>> {
    let mut reader = Reader { parser: Parser::new_from_str(text), anchors: Vec::new() };
    let mut documents = Vec::new();
    loop {
        match reader.next()? {
            Event::StreamEnd => return Some(documents),
            Event::DocumentStart(_) => {
                // Anchors belong to their document.
                reader.anchors.clear();
                let first = reader.next()?;
                if matches!(first, Event::DocumentEnd) {
                    documents.push(Json::Null);
                    continue;
                }
                documents.push(reader.value(first)?);
                if !matches!(reader.next()?, Event::DocumentEnd) {
                    return None;
                }
            }
            _ => {}
        }
    }
}

struct Reader<'a> {
    parser: Parser<'a, saphyr_parser::StrInput<'a>>,
    anchors: Vec<(usize, Json)>,
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<Event<'a>> {
        match self.parser.next_event()? {
            Ok((event, _)) => Some(event),
            Err(_) => None,
        }
    }

    fn keep(&mut self, anchor: usize, value: &Json) {
        if anchor > 0 {
            self.anchors.retain(|(it, _)| *it != anchor);
            self.anchors.push((anchor, value.clone()));
        }
    }

    fn value(&mut self, event: Event<'a>) -> Option<Json> {
        match event {
            Event::Scalar(text, style, anchor, _) => {
                let value = if style == ScalarStyle::Plain {
                    plain(&text)
                } else {
                    Json::String(text.into_owned())
                };
                self.keep(anchor, &value);
                Some(value)
            }
            Event::Alias(anchor) => Some(
                self.anchors
                    .iter()
                    .rev()
                    .find(|(it, _)| *it == anchor)
                    .map_or(Json::Null, |(_, value)| value.clone()),
            ),
            Event::SequenceStart(anchor, _) => {
                let mut items = Vec::new();
                loop {
                    let next = self.next()?;
                    if matches!(next, Event::SequenceEnd) {
                        break;
                    }
                    items.push(self.value(next)?);
                }
                let value = Json::Array(items);
                self.keep(anchor, &value);
                Some(value)
            }
            Event::MappingStart(anchor, _) => {
                let mut map: Vec<(String, Json)> = Vec::new();
                loop {
                    let next = self.next()?;
                    if matches!(next, Event::MappingEnd) {
                        break;
                    }
                    let key = key_string(&self.value(next)?);
                    let event = self.next()?;
                    let item = self.value(event)?;
                    // `<<: *base` merges the aliased map in, its own keys winning.
                    if key == "<<"
                        && let Json::Object(merged) = &item
                    {
                        for (name, value) in merged {
                            if !map.iter().any(|(it, _)| it == name) {
                                map.push((name.clone(), value.clone()));
                            }
                        }
                    } else {
                        match map.iter_mut().find(|(it, _)| *it == key) {
                            Some(slot) => slot.1 = item,
                            None => map.push((key, item)),
                        }
                    }
                }
                let value = Json::Object(map);
                self.keep(anchor, &value);
                Some(value)
            }
            _ => None,
        }
    }
}

/// A plain scalar by YAML 1.2's core schema: null, a boolean, an integer
/// (decimal, `0o`, `0x`), a float (`.inf`, `.nan` too), else a string.
fn plain(text: &str) -> Json {
    let text = crate::import::trim_spaces(text);
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Json::Null,
        "true" | "True" | "TRUE" => return Json::Bool(true),
        "false" | "False" | "FALSE" => return Json::Bool(false),
        _ => {}
    }
    let digits = |it: &str, radix: u32| !it.is_empty() && it.chars().all(|c| c.is_digit(radix));
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    if digits(unsigned, 10) {
        return match text.parse::<i64>() {
            Ok(value) => Json::Integer(value.to_string()),
            Err(_) => Json::String(text.into()),
        };
    }
    if let Some(hex) = text.strip_prefix("0x").filter(|it| digits(it, 16)) {
        return i64::from_str_radix(hex, 16)
            .map_or_else(|_| Json::String(text.into()), |it| Json::Integer(it.to_string()));
    }
    if let Some(octal) = text.strip_prefix("0o").filter(|it| digits(it, 8)) {
        return i64::from_str_radix(octal, 8)
            .map_or_else(|_| Json::String(text.into()), |it| Json::Integer(it.to_string()));
    }
    match text {
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => {
            return Json::Float(f64::INFINITY);
        }
        "-.inf" | "-.Inf" | "-.INF" => return Json::Float(f64::NEG_INFINITY),
        ".nan" | ".NaN" | ".NAN" => return Json::Float(f64::NAN),
        _ => {}
    }
    if is_float(unsigned) {
        return text.parse::<f64>().map_or_else(|_| Json::String(text.into()), Json::Float);
    }
    Json::String(text.into())
}

/// `(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?`
fn is_float(text: &str) -> bool {
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    };
    let numeric = |it: &str| !it.is_empty() && it.bytes().all(|b| b.is_ascii_digit());
    let mantissa_ok = match mantissa.split_once('.') {
        Some(("", fraction)) => numeric(fraction),
        Some((whole, fraction)) => numeric(whole) && (fraction.is_empty() || numeric(fraction)),
        None => numeric(mantissa),
    };
    let exponent_ok = exponent.is_none_or(|it| numeric(it.strip_prefix(['-', '+']).unwrap_or(it)));
    mantissa_ok && exponent_ok
}

/// A key as Swift says one: a string as it is, a number as `NSNumber`
/// says it (a boolean as 1 or 0), null as `null`, a list as Swift's
/// `description` writes it.
fn key_string(key: &Json) -> String {
    match key {
        Json::String(text) => text.clone(),
        Json::Integer(digits) => digits.clone(),
        Json::Bool(flag) => if *flag { "1" } else { "0" }.into(),
        Json::Float(value) => number_text(*value),
        Json::Null => "null".into(),
        other => description(other),
    }
}

/// `NSNumber.stringValue` of a double: a whole one without its fraction.
fn number_text(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        value.to_string()
    }
}

/// Swift's `description` of what JSONSerialization would hold.
fn description(value: &Json) -> String {
    match value {
        Json::String(text) => format!("{text:?}"),
        Json::Integer(digits) => digits.clone(),
        Json::Bool(flag) => flag.to_string(),
        Json::Float(value) => {
            let text = value.to_string();
            if text.contains('.') || !value.is_finite() { text } else { format!("{text}.0") }
        }
        Json::Null => "<null>".into(),
        Json::Array(items) => {
            format!("[{}]", items.iter().map(description).collect::<Vec<_>>().join(", "))
        }
        Json::Object(entries) => {
            let inner: Vec<String> = entries
                .iter()
                .map(|(key, value)| format!("{key:?}: {}", description(value)))
                .collect();
            if inner.is_empty() { "[:]".into() } else { format!("[{}]", inner.join(", ")) }
        }
    }
}
