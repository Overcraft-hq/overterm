//! What an importer makes (Swift's `APIImport`): a collection's folders and
//! requests, its environments, and what couldn't come across as it was;
//! with the JSON a body is written again as, the way the Swift app's
//! `JSONSerialization` writes it.

use std::cmp::Ordering;

use crate::bru::BruFile;

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub file: BruFile,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub name: String,
    pub folders: Vec<Folder>,
    pub requests: Vec<Request>,
    /// folder.bru beyond its name: headers, auth, scripts.
    pub settings: Option<BruFile>,
}

impl Folder {
    pub fn new(name: impl Into<String>) -> Folder {
        Folder { name: name.into(), folders: Vec::new(), requests: Vec::new(), settings: None }
    }

    pub fn all_requests(&self) -> Vec<&Request> {
        let mut all: Vec<&Request> = self.requests.iter().collect();
        for folder in &self.folders {
            all.extend(folder.all_requests());
        }
        all
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Environment {
    pub name: String,
    pub file: BruFile,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApiImport {
    pub name: String,
    pub root: Folder,
    /// collection.bru: what every request shares.
    pub collection_file: Option<BruFile>,
    pub environments: Vec<Environment>,
    /// What couldn't come across as it was, said once after the import.
    pub notes: Vec<String>,
}

/// Foundation's `CharacterSet.whitespaces`: spaces and the tab, no line ends.
pub(crate) fn is_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

/// `trimmingCharacters(in: .whitespaces)`.
pub(crate) fn trim_spaces(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `removingPercentEncoding`: `None` for a `%` without two hex digits or
/// bytes that aren't UTF-8.
pub fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = bytes.get(at + 1..at + 3)?;
            let value = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
            out.push(value);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

// MARK: JSON

/// A JSON value as `JSONSerialization` reads one: an object's first key
/// kept, an integer's digits kept, a number that overflows refused.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// Written without a fraction or exponent: its digits.
    Integer(String),
    Float(f64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.bytes.get(self.at).is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, word: &[u8]) -> bool {
        if self.bytes[self.at..].starts_with(word) {
            self.at += word.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > 512 {
            return None;
        }
        self.space();
        match *self.bytes.get(self.at)? {
            b'{' => {
                self.at += 1;
                let mut entries: Vec<(String, Json)> = Vec::new();
                self.space();
                if self.eat(b"}") {
                    return Some(Json::Object(entries));
                }
                loop {
                    self.space();
                    if self.bytes.get(self.at) != Some(&b'"') {
                        return None;
                    }
                    let key = self.string()?;
                    self.space();
                    if !self.eat(b":") {
                        return None;
                    }
                    let value = self.value(depth + 1)?;
                    if !entries.iter().any(|(existing, _)| *existing == key) {
                        entries.push((key, value));
                    }
                    self.space();
                    if self.eat(b",") {
                        continue;
                    }
                    if self.eat(b"}") {
                        return Some(Json::Object(entries));
                    }
                    return None;
                }
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                self.space();
                if self.eat(b"]") {
                    return Some(Json::Array(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.space();
                    if self.eat(b",") {
                        continue;
                    }
                    if self.eat(b"]") {
                        return Some(Json::Array(items));
                    }
                    return None;
                }
            }
            b'"' => self.string().map(Json::String),
            b't' => self.eat(b"true").then_some(Json::Bool(true)),
            b'f' => self.eat(b"false").then_some(Json::Bool(false)),
            b'n' => self.eat(b"null").then_some(Json::Null),
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        let digits = |reader: &mut Self| {
            let from = reader.at;
            while reader.bytes.get(reader.at).is_some_and(u8::is_ascii_digit) {
                reader.at += 1;
            }
            reader.at - from
        };
        self.eat(b"-");
        let whole = self.at;
        let count = digits(self);
        if count == 0 || (count > 1 && self.bytes[whole] == b'0') {
            return None;
        }
        let mut float = false;
        if self.eat(b".") {
            float = true;
            if digits(self) == 0 {
                return None;
            }
        }
        if self.bytes.get(self.at).is_some_and(|b| matches!(b, b'e' | b'E')) {
            float = true;
            self.at += 1;
            if !self.eat(b"+") {
                self.eat(b"-");
            }
            if digits(self) == 0 {
                return None;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).ok()?;
        if float {
            let value: f64 = text.parse().ok()?;
            value.is_finite().then_some(Json::Float(value))
        } else if text.trim_start_matches('-').bytes().all(|b| b == b'0') {
            Some(Json::Integer("0".into()))
        } else {
            Some(Json::Integer(text.into()))
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let hex = std::str::from_utf8(self.bytes.get(self.at..self.at + 4)?).ok()?;
        self.at += 4;
        u32::from_str_radix(hex, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let rest = std::str::from_utf8(&self.bytes[self.at..]).ok()?;
            let c = rest.chars().next()?;
            self.at += c.len_utf8();
            match c {
                '"' => return Some(out),
                '\\' => {
                    let escape = *self.bytes.get(self.at)?;
                    self.at += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let first = self.hex4()?;
                            let scalar = if (0xD800..0xDC00).contains(&first) {
                                if !self.eat(b"\\u") {
                                    return None;
                                }
                                let second = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&second) {
                                    return None;
                                }
                                0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
                            } else {
                                first
                            };
                            out.push(char::from_u32(scalar)?);
                        }
                        _ => return None,
                    }
                }
                c if (c as u32) < 0x20 => return None,
                c => out.push(c),
            }
        }
    }
}

/// The text as JSON, an object or an array at the top as
/// `JSONSerialization` wants one; `None` where it would refuse it.
pub fn parse_json(text: &str) -> Option<Json> {
    parse_json_fragment(text).filter(|it| matches!(it, Json::Object(_) | Json::Array(_)))
}

/// The text as JSON of any kind at the top (`.fragmentsAllowed`).
pub fn parse_json_fragment(text: &str) -> Option<Json> {
    let mut reader = Reader { bytes: text.as_bytes(), at: 0 };
    let value = reader.value(0)?;
    reader.space();
    (reader.at == reader.bytes.len()).then_some(value)
}

/// `JSONSerialization`'s objects compared as `NSObject`s are: numbers by
/// value (a boolean as 1 or 0), objects whatever their keys' order.
pub fn json_equal(a: &Json, b: &Json) -> bool {
    let number = |value: &Json| match value {
        Json::Integer(digits) => digits.parse::<f64>().ok(),
        Json::Float(it) => Some(*it),
        Json::Bool(it) => Some(if *it { 1.0 } else { 0.0 }),
        _ => None,
    };
    match (a, b) {
        (Json::Null, Json::Null) => true,
        (Json::String(x), Json::String(y)) => x == y,
        (Json::Integer(x), Json::Integer(y)) if x == y => true,
        (Json::Array(x), Json::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| json_equal(x, y))
        }
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, value)| b.get(key).is_some_and(|other| json_equal(value, other)))
        }
        _ => matches!((number(a), number(b)), (Some(x), Some(y)) if x == y),
    }
}

/// `printf`'s `%.17g`, as `JSONSerialization` writes a double.
fn g17(value: f64) -> String {
    gn(value, 17)
}

/// `printf`'s `%.<precision>g`.
pub fn gn(value: f64, precision: usize) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let precision = precision.max(1);
    let scientific = format!("{value:.*e}", precision - 1);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let sign = if negative { "-" } else { "" };
    if exponent < -4 || exponent >= precision as i32 {
        let rest = digits[1..].trim_end_matches('0');
        let point = if rest.is_empty() { String::new() } else { format!(".{rest}") };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        return format!("{sign}{}{point}e{exponent_sign}{:02}", &digits[..1], exponent.abs());
    }
    if exponent >= 0 {
        let split = exponent as usize + 1;
        let fraction = digits[split..].trim_end_matches('0');
        if fraction.is_empty() {
            format!("{sign}{}", &digits[..split])
        } else {
            format!("{sign}{}.{fraction}", &digits[..split])
        }
    } else {
        let zeros = "0".repeat((-exponent - 1) as usize);
        format!("{sign}0.{zeros}{}", digits.trim_end_matches('0'))
    }
}

fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Primary weights for ASCII as the Unicode collation orders it: spaces,
/// punctuation and symbols, then digits, then letters.
const PUNCTUATION: &str = "\t\n\u{0B}\u{0C}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// A character's place, its accent and whether it is a capital, folded as
/// the collation folds Latin letters.
fn weigh(c: char) -> (u32, u32, u32) {
    if let Some(at) = PUNCTUATION.find(c) {
        return (at as u32 + 1, 0, 0);
    }
    if c.is_ascii_digit() {
        return (100 + c as u32 - '0' as u32, 0, 0);
    }
    if c.is_ascii_alphabetic() {
        return (
            200 + c.to_ascii_lowercase() as u32 - 'a' as u32,
            0,
            c.is_ascii_uppercase() as u32,
        );
    }
    const FOLDED: &[(&str, char)] = &[
        ("àáâãäåāăą", 'a'),
        ("çćĉċč", 'c'),
        ("ďđ", 'd'),
        ("èéêëēĕėęě", 'e'),
        ("ĝğġģ", 'g'),
        ("ĥħ", 'h'),
        ("ìíîïĩīĭįı", 'i'),
        ("ĵ", 'j'),
        ("ķ", 'k'),
        ("ĺļľŀł", 'l'),
        ("ñńņňŉ", 'n'),
        ("òóôõöøōŏő", 'o'),
        ("ŕŗř", 'r'),
        ("śŝşš", 's'),
        ("ţťŧ", 't'),
        ("ùúûüũūŭůűų", 'u'),
        ("ŵ", 'w'),
        ("ýÿŷ", 'y'),
        ("źżž", 'z'),
    ];
    let lower: char = c.to_lowercase().next().unwrap_or(c);
    for (letters, base) in FOLDED {
        if let Some(place) = letters.chars().position(|it| it == lower) {
            let (weight, _, _) = weigh(*base);
            return (weight, place as u32 + 1, (lower != c) as u32);
        }
    }
    (1000 + c as u32, 0, 0)
}

/// A string's collation elements; a run of digits one element by its value.
fn elements(text: &str) -> Vec<(u32, String, u32, u32, usize)> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        if chars[at].is_ascii_digit() {
            let start = at;
            while at < chars.len() && chars[at].is_ascii_digit() {
                at += 1;
            }
            let run: String = chars[start..at].iter().collect();
            let value = run.trim_start_matches('0');
            let value = if value.is_empty() { "0" } else { value };
            out.push((100, format!("{:0>40}", value), 0, 0, run.len() - value.len()));
        } else {
            let (primary, accent, capital) = weigh(chars[at]);
            out.push((primary, String::new(), accent, capital, 0));
            at += 1;
        }
    }
    out
}

/// The order `JSONSerialization`'s `.sortedKeys` writes keys in: numbers by
/// value, letters before their capitals, accents after the plain letter.
pub fn key_order(a: &str, b: &str) -> Ordering {
    let (left, right) = (elements(a), elements(b));
    let primary = |items: &[(u32, String, u32, u32, usize)]| {
        items.iter().map(|it| (it.0, it.1.clone())).collect::<Vec<_>>()
    };
    primary(&left)
        .cmp(&primary(&right))
        .then_with(|| left.iter().map(|it| it.2).cmp(right.iter().map(|it| it.2)))
        .then_with(|| left.iter().map(|it| it.3).cmp(right.iter().map(|it| it.3)))
        .then_with(|| left.iter().map(|it| it.4).cmp(right.iter().map(|it| it.4)))
        .then_with(|| a.cmp(b))
}

fn write_json(out: &mut String, value: &Json, indent: usize) {
    write_json_ordered(out, value, indent, true);
}

fn write_json_ordered(out: &mut String, value: &Json, indent: usize, sort: bool) {
    let pad = "  ".repeat(indent);
    let inner = "  ".repeat(indent + 1);
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(it) => out.push_str(if *it { "true" } else { "false" }),
        Json::Integer(digits) => out.push_str(digits),
        Json::Float(it) => out.push_str(&g17(*it)),
        Json::String(text) => write_string(out, text),
        Json::Array(items) => {
            out.push_str("[\n");
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push_str(",\n");
                }
                out.push_str(&inner);
                write_json_ordered(out, item, indent + 1, sort);
            }
            out.push('\n');
            out.push_str(&pad);
            out.push(']');
        }
        Json::Object(entries) => {
            let mut sorted: Vec<&(String, Json)> = entries.iter().collect();
            if sort {
                sorted.sort_by(|a, b| key_order(&a.0, &b.0));
            }
            out.push_str("{\n");
            for (at, (key, item)) in sorted.into_iter().enumerate() {
                if at > 0 {
                    out.push_str(",\n");
                }
                out.push_str(&inner);
                write_string(out, key);
                out.push_str(" : ");
                write_json_ordered(out, item, indent + 1, sort);
            }
            out.push('\n');
            out.push_str(&pad);
            out.push('}');
        }
    }
}

/// Written as the importers write JSON again: indented by two, keys
/// sorted, `"key": value`.
pub fn pretty_json(value: &Json) -> String {
    serialized(value).replace("\" : ", "\": ")
}

/// `JSONSerialization`'s own `.prettyPrinted, .sortedKeys`: `"key" : value`.
pub fn serialized(value: &Json) -> String {
    if !is_valid(value) {
        // JSONSerialization refuses a NaN or an infinity (from YAML).
        return String::new();
    }
    let mut out = String::new();
    write_json(&mut out, value, 0);
    out
}

fn is_valid(value: &Json) -> bool {
    match value {
        Json::Float(it) => it.is_finite(),
        Json::Array(items) => items.iter().all(is_valid),
        Json::Object(entries) => entries.iter().all(|(_, it)| is_valid(it)),
        _ => true,
    }
}

/// `JSONSerialization`'s `.prettyPrinted` without `.sortedKeys`: the keys
/// in the order they came, `"key" : value`.
pub fn pretty_unsorted(value: &Json) -> String {
    if !is_valid(value) {
        return String::new();
    }
    let mut out = String::new();
    write_json_ordered(&mut out, value, 0, false);
    out
}

/// The text indented when it is JSON, else as it was.
pub fn pretty_if_json(text: &str) -> String {
    match parse_json(text) {
        Some(value) => pretty_json(&value),
        None => text.to_owned(),
    }
}

impl Json {
    /// An object's value for `key`.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(entries) => {
                entries.iter().find(|(it, _)| it == key).map(|(_, value)| value)
            }
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(it) => Some(*it),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn is_object(&self) -> bool {
        matches!(self, Json::Object(_))
    }

    /// Swift's `as? [[String: Any]]`: an array of objects, or nothing when
    /// any item isn't one.
    pub fn objects(&self) -> Option<&[Json]> {
        self.as_array().filter(|items| items.iter().all(Json::is_object))
    }

    /// Swift's `as? [String]`: an array of strings, or nothing.
    pub fn strings(&self) -> Option<Vec<&str>> {
        self.as_array()?.iter().map(Json::as_str).collect()
    }

    /// A value as the importers say one in a field: a string as it is, a
    /// number as written, a boolean as Foundation's `1`/`0`, none empty,
    /// and anything else as compact JSON.
    pub fn field_text(&self) -> String {
        match self {
            Json::String(text) => text.clone(),
            Json::Integer(digits) => digits.clone(),
            Json::Float(value) => value.to_string(),
            Json::Bool(it) => if *it { "1" } else { "0" }.into(),
            Json::Null => String::new(),
            other => compact_json(other),
        }
    }
}

impl Json {
    /// On one line, keys as they came.
    pub fn compact(&self) -> String {
        compact_json(self)
    }
}

/// `value` on one line, keys as they came.
pub fn compact_json(value: &Json) -> String {
    let mut out = String::new();
    write_compact(&mut out, value);
    out
}

fn write_compact(out: &mut String, value: &Json) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(it) => out.push_str(if *it { "true" } else { "false" }),
        Json::Integer(digits) => out.push_str(digits),
        Json::Float(it) => out.push_str(&g17(*it)),
        Json::String(text) => write_string(out, text),
        Json::Array(items) => {
            out.push('[');
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                write_compact(out, item);
            }
            out.push(']');
        }
        Json::Object(entries) => {
            out.push('{');
            for (at, (key, item)) in entries.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                write_string(out, key);
                out.push(':');
                write_compact(out, item);
            }
            out.push('}');
        }
    }
}

/// A document whose top is an object, as the importers read one: JSON,
/// else YAML.
pub fn parse_document(text: &str) -> Option<Json> {
    match parse_json(text) {
        Some(json) => Some(json).filter(Json::is_object),
        None => crate::yaml::parse(text).filter(Json::is_object),
    }
}
