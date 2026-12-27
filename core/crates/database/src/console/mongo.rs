//! A MongoDB console's text, as mongosh's user writes it: values in the
//! shell's notation (relaxed JSON, `ObjectId()`, `ISODate()`… and Extended
//! JSON's `$oid` forms), statements a line or a bracketed block, and each
//! statement made into the command the server is sent. No JavaScript runs.
//! Swift's `MongoShellParser`, `MongoExtendedJSON`, `MongoCommand`,
//! `MongoText`, `MongoStatement`, `MongoResult` and `MongoCompletion`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::bson::{self, Decimal128, Document, ObjectId, Value};
use crate::completion::{Candidate, CandidateKind};
use crate::console::kafka::internet_time;
use crate::mongo::base64_decode;
use crate::number::{double, swift_text};
use crate::result::QueryResult;
use crate::units;

/// Why a statement can't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellError(pub String);

impl std::fmt::Display for ShellError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ShellError {}

fn err<T>(message: impl Into<String>) -> Result<T, ShellError> {
    Err(ShellError(message.into()))
}

/// What a statement makes that isn't in its text: a new `_id`, now, a UUID.
pub trait Fresh {
    fn object_id(&mut self) -> ObjectId;
    /// Milliseconds since 1970.
    fn now(&mut self) -> i64;
    fn uuid(&mut self) -> [u8; 16];
}

/// The system's: ids as drivers make them, the clock, random UUIDs.
pub struct SystemFresh;

static PROCESS: LazyLock<[u8; 5]> = LazyLock::new(|| {
    let mut bytes = [0u8; 5];
    let _ = getrandom::fill(&mut bytes);
    bytes
});

static COUNTER: LazyLock<AtomicU32> = LazyLock::new(|| {
    let mut bytes = [0u8; 4];
    let _ = getrandom::fill(&mut bytes);
    AtomicU32::new(u32::from_le_bytes(bytes) & 0xFF_FFFF)
});

impl Fresh for SystemFresh {
    fn object_id(&mut self) -> ObjectId {
        let seconds = jiff::Timestamp::now().as_second() as u32;
        let count = COUNTER.fetch_add(1, Ordering::Relaxed).wrapping_add(1) & 0xFF_FFFF;
        let mut bytes = [0u8; 12];
        bytes[..4].copy_from_slice(&seconds.to_be_bytes());
        bytes[4..9].copy_from_slice(&*PROCESS);
        bytes[9..].copy_from_slice(&count.to_be_bytes()[1..]);
        ObjectId(bytes)
    }

    fn now(&mut self) -> i64 {
        jiff::Timestamp::now().as_millisecond()
    }

    fn uuid(&mut self) -> [u8; 16] {
        let mut bytes = [0u8; 16];
        let _ = getrandom::fill(&mut bytes);
        bytes[6] = (bytes[6] & 0x0F) | 0x40;
        bytes[8] = (bytes[8] & 0x3F) | 0x80;
        bytes
    }
}

// MARK: Characters, as Swift's `Character` says them

fn first(g: &str) -> char {
    g.chars().next().unwrap_or_default()
}

fn is_whitespace(g: &str) -> bool {
    first(g).is_whitespace()
}

fn is_newline(g: &str) -> bool {
    matches!(first(g), '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

fn is_letter(g: &str) -> bool {
    first(g).is_alphabetic()
}

fn is_number(g: &str) -> bool {
    first(g).is_numeric()
}

fn is_hex_digit(g: &str) -> bool {
    let mut chars = g.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return false };
    c.is_ascii_hexdigit()
        || matches!(c, '\u{FF10}'..='\u{FF19}' | '\u{FF21}'..='\u{FF26}' | '\u{FF41}'..='\u{FF46}')
}

/// Swift's `Int(text, radix:)`: an optional sign, then digits of the radix.
fn swift_radix(text: &str, radix: u32) -> Option<i128> {
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    if digits.is_empty() || !digits.chars().all(|it| it.is_digit(radix)) || digits.len() > 40 {
        return None;
    }
    let n = i128::from_str_radix(digits, radix).ok()?;
    Some(if negative { -n } else { n })
}

fn int64(text: &str) -> Option<i64> {
    swift_radix(text, 10).and_then(|it| i64::try_from(it).ok())
}

fn int32(text: &str) -> Option<i32> {
    swift_radix(text, 10).and_then(|it| i32::try_from(it).ok())
}

// MARK: Values

/// Values: the shell's object literals, read into BSON.
pub struct Parser<'a, 'f> {
    chars: Vec<&'a str>,
    pub at: usize,
    fresh: &'f mut dyn Fresh,
}

impl<'a, 'f> Parser<'a, 'f> {
    pub fn new(text: &'a str, fresh: &'f mut dyn Fresh) -> Parser<'a, 'f> {
        Parser { chars: text.graphemes(true).collect(), at: 0, fresh }
    }

    fn get(&self, at: usize) -> Option<&'a str> {
        self.chars.get(at).copied()
    }

    fn is(&self, at: usize, text: &str) -> bool {
        self.get(at) == Some(text)
    }

    pub fn at_end(&mut self) -> bool {
        let at = self.at;
        self.skip_space();
        let end = self.at >= self.chars.len();
        self.at = at;
        end
    }

    fn fail(&self, message: &str) -> ShellError {
        let near = if self.at < self.chars.len() {
            format!(" near “{}”", self.chars[self.at..self.chars.len().min(self.at + 12)].concat())
        } else {
            " at the end".into()
        };
        ShellError(format!("{message}{near}"))
    }

    pub fn skip_space(&mut self) {
        while let Some(c) = self.get(self.at) {
            if is_whitespace(c) {
                self.at += 1;
            } else if c == "/" && self.is(self.at + 1, "/") {
                while self.get(self.at).is_some_and(|it| !is_newline(it)) {
                    self.at += 1;
                }
            } else if c == "/" && self.is(self.at + 1, "*") {
                self.at += 2;
                while self.at + 1 < self.chars.len()
                    && !(self.chars[self.at] == "*" && self.chars[self.at + 1] == "/")
                {
                    self.at += 1;
                }
                self.at = self.chars.len().min(self.at + 2);
            } else {
                return;
            }
        }
    }

    pub fn peek(&mut self) -> Option<&'a str> {
        self.skip_space();
        self.get(self.at)
    }

    pub fn eat(&mut self, c: &str) -> bool {
        if self.peek() != Some(c) {
            return false;
        }
        self.at += 1;
        true
    }

    pub fn expect(&mut self, c: &str) -> Result<(), ShellError> {
        if self.eat(c) { Ok(()) } else { Err(self.fail(&format!("Expected “{c}”"))) }
    }

    fn is_identifier_start(c: &str) -> bool {
        is_letter(c) || c == "_" || c == "$"
    }

    fn is_identifier_part(c: &str) -> bool {
        is_letter(c) || is_number(c) || c == "_" || c == "$"
    }

    pub fn identifier(&mut self) -> Option<String> {
        self.skip_space();
        if !self.get(self.at).is_some_and(Self::is_identifier_start) {
            return None;
        }
        let start = self.at;
        while self.get(self.at).is_some_and(Self::is_identifier_part) {
            self.at += 1;
        }
        Some(self.chars[start..self.at].concat())
    }

    /// A word that may be a field name: `a`, `$set`, `"a.b"`, `'x'`, `1`.
    fn key(&mut self) -> Result<String, ShellError> {
        let Some(c) = self.peek() else { return Err(self.fail("Expected a field name")) };
        if c == "\"" || c == "'" || c == "`" {
            return self.string_literal();
        }
        if let Some(name) = self.identifier() {
            return Ok(name);
        }
        if is_number(c) {
            let start = self.at;
            while self.get(self.at).is_some_and(|it| is_number(it) || it == ".") {
                self.at += 1;
            }
            return Ok(self.chars[start..self.at].concat());
        }
        Err(self.fail("Expected a field name"))
    }

    pub fn string_literal(&mut self) -> Result<String, ShellError> {
        let quote = match self.peek() {
            Some(q) if q == "\"" || q == "'" || q == "`" => q,
            _ => return Err(self.fail("Expected a string")),
        };
        self.at += 1;
        let mut out = String::new();
        while let Some(c) = self.get(self.at) {
            if c == quote {
                self.at += 1;
                return Ok(out);
            }
            if quote == "`" && c == "$" && self.is(self.at + 1, "{") {
                return Err(
                    self.fail("A template's ${…} runs JavaScript, which the console doesn't")
                );
            }
            if c == "\\" && self.at + 1 < self.chars.len() {
                let e = self.chars[self.at + 1];
                self.at += 2;
                match e {
                    "n" => out.push('\n'),
                    "t" => out.push('\t'),
                    "r" => out.push('\r'),
                    "b" => out.push('\u{8}'),
                    "f" => out.push('\u{c}'),
                    "0" => out.push('\0'),
                    "v" => out.push('\u{b}'),
                    "u" => {
                        if self.is(self.at, "{") {
                            let end = self.chars[self.at..]
                                .iter()
                                .position(|it| *it == "}")
                                .map_or(self.chars.len(), |it| it + self.at);
                            let code = swift_radix(&self.chars[self.at + 1..end].concat(), 16)
                                .and_then(|it| u32::try_from(it).ok())
                                .and_then(char::from_u32);
                            let Some(scalar) = code else {
                                return Err(self.fail("A bad \\u{…} escape"));
                            };
                            out.push(scalar);
                            self.at = end + 1;
                        } else {
                            let code = (self.at + 4 <= self.chars.len())
                                .then(|| {
                                    swift_radix(&self.chars[self.at..self.at + 4].concat(), 16)
                                })
                                .flatten()
                                .and_then(|it| u32::try_from(it).ok());
                            let Some(mut code) = code else {
                                return Err(self.fail("A bad \\u escape"));
                            };
                            self.at += 4;
                            // A surrogate pair, as JSON writes what is past the BMP.
                            if (0xD800..=0xDBFF).contains(&code)
                                && self.at + 6 <= self.chars.len()
                                && self.chars[self.at] == "\\"
                                && self.chars[self.at + 1] == "u"
                                && let Some(low) =
                                    swift_radix(&self.chars[self.at + 2..self.at + 6].concat(), 16)
                                        .and_then(|it| u32::try_from(it).ok())
                                        .filter(|it| (0xDC00..=0xDFFF).contains(it))
                            {
                                code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                self.at += 6;
                            }
                            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        }
                    }
                    "x" => {
                        let code = (self.at + 2 <= self.chars.len())
                            .then(|| swift_radix(&self.chars[self.at..self.at + 2].concat(), 16))
                            .flatten()
                            .and_then(|it| u8::try_from(it).ok());
                        let Some(code) = code else { return Err(self.fail("A bad \\x escape")) };
                        out.push(char::from(code));
                        self.at += 2;
                    }
                    "\n" => {}
                    other => out.push_str(other),
                }
                continue;
            }
            if is_newline(c) && quote != "`" {
                return Err(self.fail("A string that doesn't end on its line"));
            }
            out.push_str(c);
            self.at += 1;
        }
        Err(self.fail("A string that doesn't end"))
    }

    fn number_literal(&mut self) -> Result<Value, ShellError> {
        self.skip_space();
        let start = self.at;
        if self.is(self.at, "-") || self.is(self.at, "+") {
            self.at += 1;
        }
        if self.is(self.at, "0") && (self.is(self.at + 1, "x") || self.is(self.at + 1, "X")) {
            self.at += 2;
            let digits_start = self.at;
            while self.get(self.at).is_some_and(is_hex_digit) {
                self.at += 1;
            }
            let Some(n) = swift_radix(&self.chars[digits_start..self.at].concat(), 16)
                .and_then(|it| i64::try_from(it).ok())
            else {
                return Err(self.fail("A bad hex number"));
            };
            let value = if self.chars[start] == "-" { n.wrapping_neg() } else { n };
            return Ok(i32::try_from(value).map_or(Value::Int64(value), Value::Int32));
        }
        let mut fractional = false;
        while let Some(c) = self.get(self.at) {
            if is_number(c) {
                self.at += 1;
            } else if c == "." || c == "e" || c == "E" {
                fractional = true;
                self.at += 1;
                if (c == "e" || c == "E") && (self.is(self.at, "-") || self.is(self.at, "+")) {
                    self.at += 1;
                }
            } else if c == "_" {
                self.at += 1;
            } else {
                break;
            }
        }
        let text = self.chars[start..self.at].concat().replace('_', "");
        if !fractional && let Some(n) = int64(&text) {
            return Ok(i32::try_from(n).map_or(Value::Int64(n), Value::Int32));
        }
        match double(&text) {
            Some(d) => Ok(Value::Double(d)),
            None => Err(self.fail("A bad number")),
        }
    }

    fn regex_literal(&mut self) -> Result<Value, ShellError> {
        self.at += 1;
        let mut pattern = String::new();
        let mut in_class = false;
        while let Some(c) = self.get(self.at) {
            if c == "\\" && self.at + 1 < self.chars.len() {
                // `\/` is a slash; any other escape is the pattern's own.
                if self.chars[self.at + 1] != "/" {
                    pattern.push_str(c);
                }
                pattern.push_str(self.chars[self.at + 1]);
                self.at += 2;
                continue;
            }
            if c == "[" {
                in_class = true;
            }
            if c == "]" {
                in_class = false;
            }
            if c == "/" && !in_class {
                break;
            }
            if is_newline(c) {
                return Err(self.fail("A regular expression that doesn't end on its line"));
            }
            pattern.push_str(c);
            self.at += 1;
        }
        if self.at >= self.chars.len() {
            return Err(self.fail("A regular expression that doesn't end"));
        }
        self.at += 1;
        let mut options = String::new();
        while let Some(c) = self.get(self.at).filter(|it| is_letter(it)) {
            options.push_str(c);
            self.at += 1;
        }
        Ok(Value::Regex { pattern, options })
    }

    pub fn value(&mut self) -> Result<Value, ShellError> {
        let Some(c) = self.peek() else { return Err(self.fail("Expected a value")) };
        match c {
            "{" => Ok(converted(self.object()?)),
            "[" => Ok(Value::Array(self.array()?)),
            "\"" | "'" | "`" => Ok(Value::String(self.string_literal()?)),
            "/" => self.regex_literal(),
            _ if c == "-" || c == "+" || c == "." || ("0"..="9").contains(&c) => {
                if (c == "-" || c == "+") && self.get(self.at + 1).is_some_and(is_letter) {
                    self.at += 1;
                    let negative = c == "-";
                    if self.identifier().as_deref() != Some("Infinity") {
                        return Err(self.fail("Expected a number"));
                    }
                    return Ok(Value::Double(if negative {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    }));
                }
                self.number_literal()
            }
            _ => {
                let Some(mut name) = self.identifier() else {
                    return Err(self.fail("Expected a value"));
                };
                if name == "new" {
                    let Some(constructor) = self.identifier() else {
                        return Err(self.fail("Expected a name after new"));
                    };
                    name = constructor;
                }
                self.named(&name)
            }
        }
    }

    pub fn object(&mut self) -> Result<Document, ShellError> {
        self.expect("{")?;
        let mut document = Document::default();
        loop {
            if self.eat("}") {
                return Ok(document);
            }
            let name = self.key()?;
            self.expect(":")?;
            let value = self.value()?;
            document.fields.push((name, value));
            if self.eat(",") {
                continue;
            }
            self.expect("}")?;
            return Ok(document);
        }
    }

    fn list(&mut self, open: &str, close: &str) -> Result<Vec<Value>, ShellError> {
        self.expect(open)?;
        let mut items = Vec::new();
        loop {
            if self.eat(close) {
                return Ok(items);
            }
            items.push(self.value()?);
            if self.eat(",") {
                continue;
            }
            self.expect(close)?;
            return Ok(items);
        }
    }

    pub fn array(&mut self) -> Result<Vec<Value>, ShellError> {
        self.list("[", "]")
    }

    /// `(a, b)`: a call's arguments.
    pub fn arguments(&mut self) -> Result<Vec<Value>, ShellError> {
        self.list("(", ")")
    }

    /// A bare name, or a constructor the shell knows.
    fn named(&mut self, name: &str) -> Result<Value, ShellError> {
        let called = self.peek() == Some("(");
        let args = if called { self.arguments()? } else { Vec::new() };
        let text = |index: usize| -> Option<String> {
            match args.get(index)? {
                Value::String(s) => Some(s.clone()),
                Value::Int32(n) => Some(n.to_string()),
                Value::Int64(n) => Some(n.to_string()),
                Value::Double(d) => Some(if *d == d.round() && d.abs() < 9e18 {
                    (*d as i64).to_string()
                } else {
                    swift_text(*d)
                }),
                _ => None,
            }
        };
        match name {
            "true" if !called => Ok(Value::Bool(true)),
            "false" if !called => Ok(Value::Bool(false)),
            "null" if !called => Ok(Value::Null),
            "undefined" if !called => Ok(Value::Undefined),
            "Infinity" if !called => Ok(Value::Double(f64::INFINITY)),
            "NaN" if !called => Ok(Value::Double(f64::NAN)),
            "MinKey" => Ok(Value::MinKey),
            "MaxKey" => Ok(Value::MaxKey),
            "ObjectId" | "ObjectID" => {
                let Some(hex) = text(0) else { return Ok(Value::ObjectId(self.fresh.object_id())) };
                match ObjectId::from_hex(&hex) {
                    Some(id) => Ok(Value::ObjectId(id)),
                    None => err(format!("ObjectId takes 24 hex digits: “{hex}” isn't")),
                }
            }
            "ISODate" | "Date" => {
                let Some(first) = args.first() else { return Ok(Value::Date(self.fresh.now())) };
                if let Value::String(s) = first {
                    return match date(s) {
                        Some(ms) => Ok(Value::Date(ms)),
                        None => err(format!("{name} can't read “{s}” as a time")),
                    };
                }
                match first.int() {
                    Some(ms) => Ok(Value::Date(ms)),
                    None => err(format!("{name} takes a time as text or milliseconds")),
                }
            }
            "NumberLong" | "Long" => match text(0).and_then(|it| int64(&it)) {
                Some(n) => Ok(Value::Int64(n)),
                None => err(format!("{name} takes a whole number")),
            },
            "NumberInt" | "Int32" => match text(0).and_then(|it| int32(&it)) {
                Some(n) => Ok(Value::Int32(n)),
                None => err(format!("{name} takes a 32-bit whole number")),
            },
            "Double" => {
                match (args.len() == 1).then(|| double(&text(0).unwrap_or_default())).flatten() {
                    Some(d) => Ok(Value::Double(d)),
                    None => err("Double takes a number"),
                }
            }
            "NumberDecimal" | "Decimal128" => match text(0).and_then(|it| Decimal128::parse(&it)) {
                Some(d) => Ok(Value::Decimal128(d)),
                None => err(format!("{name} takes a decimal as text: {name}(\"1.50\")")),
            },
            "UUID" => {
                let Some(t) = text(0) else {
                    return Ok(Value::Binary(4, self.fresh.uuid().to_vec()));
                };
                match uuid(&t).or_else(|| uuid(&dashed(&t))) {
                    Some(bytes) => Ok(Value::Binary(4, bytes.to_vec())),
                    None => err(format!("UUID can't read “{t}”")),
                }
            }
            "BinData" => {
                let read = (args.len() == 2)
                    .then(|| {
                        let subtype = args[0].int().filter(|it| (0..=255).contains(it))?;
                        let Value::String(b64) = &args[1] else { return None };
                        Some((subtype as u8, base64_decode(b64)?))
                    })
                    .flatten();
                match read {
                    Some((subtype, data)) => Ok(Value::Binary(subtype, data)),
                    None => err("BinData takes a subtype and base64: BinData(0, \"AQID\")"),
                }
            }
            "Timestamp" => {
                let (mut t, mut i) = (0i64, 0i64);
                if args.len() == 1
                    && let Value::Document(d) = &args[0]
                {
                    t = d.get("t").and_then(Value::int).unwrap_or(0);
                    i = d.get("i").and_then(Value::int).unwrap_or(0);
                } else if args.len() == 2 {
                    t = args[0].int().unwrap_or(0);
                    i = args[1].int().unwrap_or(0);
                }
                Ok(Value::Timestamp(u64::from(t as u32) << 32 | u64::from(i as u32)))
            }
            "RegExp" => match text(0) {
                Some(pattern) => Ok(Value::Regex { pattern, options: text(1).unwrap_or_default() }),
                None => err("RegExp takes a pattern"),
            },
            "Code" => match text(0) {
                Some(code) => Ok(Value::Javascript(code)),
                None => err("Code takes its source as text"),
            },
            _ => err(if called {
                format!(
                    "{name}() isn't something the console knows — it reads values, it doesn't run JavaScript"
                )
            } else {
                format!(
                    "“{name}” isn't a value — variables aren't supported, write the value itself"
                )
            }),
        }
    }
}

/// Foundation's `UUID(uuidString:)`: 8-4-4-4-12 hex digits.
pub fn uuid(text: &str) -> Option<[u8; 16]> {
    let parts: Vec<&str> = text.split('-').collect();
    if parts.len() != 5
        || parts.iter().zip([8, 4, 4, 4, 12]).any(|(part, length)| part.len() != length)
    {
        return None;
    }
    let hex: String = parts.concat();
    if !hex.bytes().all(|it| it.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 16];
    for (at, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn dashed(hex: &str) -> String {
    let chars: Vec<&str> = hex.graphemes(true).collect();
    if chars.len() != 32 {
        return hex.into();
    }
    let mut out: Vec<&str> = chars;
    for at in [8, 13, 18, 23] {
        out.insert(at, "-");
    }
    out.concat()
}

fn is_blank(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// ISODate's text: a date, a time with or without its fraction and zone
/// (none is UTC), or a space for the T.
pub fn date(text: &str) -> Option<i64> {
    let mut s = text.trim_matches(is_blank).replace(' ', "T");
    if s.graphemes(true).count() == 10 {
        s.push_str("T00:00:00Z");
    }
    if let Some(t) = s.find('T') {
        let time = &s[t + 1..];
        if !time.contains('Z') && !time.contains('+') && !time.contains('-') {
            s.push('Z');
        }
    }
    internet_time(&s)
}

// MARK: Extended JSON

/// Extended JSON's wrappers read as the values they stand for.
pub fn converted(document: Document) -> Value {
    wrapped(&document).unwrap_or(Value::Document(document))
}

fn string(value: &Value) -> Option<&str> {
    if let Value::String(s) = value { Some(s) } else { None }
}

fn document_of(value: &Value) -> Option<&Document> {
    if let Value::Document(d) = value { Some(d) } else { None }
}

fn array_of(value: &Value) -> Option<&Vec<Value>> {
    if let Value::Array(a) = value { Some(a) } else { None }
}

fn timestamp(t: i64, i: i64) -> Value {
    Value::Timestamp(u64::from(t as u32) << 32 | u64::from(i as u32))
}

fn wrapped(d: &Document) -> Option<Value> {
    let (key, value) = d.fields.first()?;
    if !key.starts_with('$') {
        return None;
    }
    if d.fields.len() == 2
        && key == "$binary"
        && let Some(b64) = string(value)
        && let Some(kind) = d.get("$type").and_then(string)
        && let Some(data) = base64_decode(b64)
        && let Some(subtype) = swift_radix(kind, 16).and_then(|it| u8::try_from(it).ok())
    {
        return Some(Value::Binary(subtype, data));
    }
    if d.fields.len() != 1 {
        return None;
    }
    match key.as_str() {
        "$oid" => string(value).and_then(ObjectId::from_hex).map(Value::ObjectId),
        "$date" => {
            if let Some(s) = string(value) {
                return date(s).map(Value::Date);
            }
            if let Some(inner) = document_of(value)
                && let Some(n) = inner.get("$numberLong").and_then(string).and_then(int64)
            {
                return Some(Value::Date(n));
            }
            value.int().map(Value::Date)
        }
        "$numberLong" => string(value).and_then(int64).map(Value::Int64),
        "$numberInt" => string(value).and_then(int32).map(Value::Int32),
        "$numberDouble" => match string(value)? {
            "Infinity" => Some(Value::Double(f64::INFINITY)),
            "-Infinity" => Some(Value::Double(f64::NEG_INFINITY)),
            "NaN" => Some(Value::Double(f64::NAN)),
            other => double(other).map(Value::Double),
        },
        "$numberDecimal" => string(value).and_then(Decimal128::parse).map(Value::Decimal128),
        "$binary" => {
            let inner = document_of(value)?;
            let data = base64_decode(inner.get("base64").and_then(string)?)?;
            let subtype = swift_radix(inner.get("subType").and_then(string).unwrap_or("0"), 16)
                .and_then(|it| u8::try_from(it).ok())
                .unwrap_or(0);
            Some(Value::Binary(subtype, data))
        }
        "$uuid" => string(value).and_then(uuid).map(|it| Value::Binary(4, it.to_vec())),
        "$regularExpression" => {
            let inner = document_of(value)?;
            let pattern = inner.get("pattern").and_then(string)?;
            Some(Value::Regex {
                pattern: pattern.into(),
                options: inner.get("options").and_then(string).unwrap_or_default().into(),
            })
        }
        "$timestamp" => {
            let inner = document_of(value)?;
            Some(timestamp(
                inner.get("t").and_then(Value::int)?,
                inner.get("i").and_then(Value::int)?,
            ))
        }
        "$minKey" => Some(Value::MinKey),
        "$maxKey" => Some(Value::MaxKey),
        "$undefined" => Some(Value::Undefined),
        "$symbol" => string(value).map(|it| Value::Symbol(it.into())),
        "$code" => string(value).map(|it| Value::Javascript(it.into())),
        _ => None,
    }
}

// MARK: Statements

/// How a command's answer is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Command,
    Cursor,
    FindOne,
    Count,
    Distinct,
    Write,
    FindAndModify,
    ShowDatabases,
    ShowCollections,
    CollectionNames,
    Use(String),
}

/// One statement, read: what goes to the server, and how its answer is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    /// `None`: the console's database.
    pub database: Option<String>,
    pub collection: Option<String>,
    pub method: String,
    pub body: Document,
    pub action: Action,
    /// find's own `.limit(n)`.
    pub limit: Option<i64>,
}

fn command(method: &str, body: Document, action: Action) -> Command {
    Command { database: None, collection: None, method: method.into(), body, action, limit: None }
}

fn doc(fields: Vec<(&str, Value)>) -> Document {
    Document::new(fields.into_iter().map(|(key, value)| (key.to_string(), value)).collect())
}

/// Commands that never change data or the server.
pub const READ_COMMANDS: [&str; 32] = [
    "find",
    "aggregate",
    "count",
    "distinct",
    "listCollections",
    "listIndexes",
    "listDatabases",
    "collStats",
    "dbStats",
    "serverStatus",
    "buildInfo",
    "hello",
    "isMaster",
    "ismaster",
    "ping",
    "connectionStatus",
    "hostInfo",
    "explain",
    "getParameter",
    "listCommands",
    "dataSize",
    "replSetGetStatus",
    "usersInfo",
    "rolesInfo",
    "getMore",
    "currentOp",
    "top",
    "whatsmyuri",
    "getLog",
    "features",
    "getCmdLineOpts",
    "dbHash",
];

impl Command {
    /// The command's name — the body's first key.
    pub fn name(&self) -> &str {
        self.body.fields.first().map_or("", |it| it.0.as_str())
    }

    /// Whether it only reads. An aggregate ending in `$out` or `$merge` writes.
    pub fn only_reads(&self) -> bool {
        if matches!(
            self.action,
            Action::Use(_)
                | Action::ShowDatabases
                | Action::ShowCollections
                | Action::CollectionNames
        ) {
            return true;
        }
        if !READ_COMMANDS.contains(&self.name()) {
            return false;
        }
        !(self.name() == "aggregate" && writes_stage(self.body.get("pipeline")))
    }

    /// Why it should be asked about first.
    pub fn danger(&self) -> Option<String> {
        let place = self.collection.as_ref().map(|it| format!(" in {it}")).unwrap_or_default();
        let empty = |value: Option<&Value>| match value {
            None => true,
            Some(value) => document_of(value).is_some_and(Document::is_empty),
        };
        let method = &self.method;
        match self.name() {
            "delete" => {
                let deletes = self.body.get("deletes").and_then(array_of).cloned().unwrap_or_default();
                let all = deletes.iter().any(|it| document_of(it).is_some_and(|d| empty(d.get("q"))));
                let many = deletes.iter().any(|it| document_of(it).and_then(|d| d.get("limit")).and_then(Value::int) == Some(0));
                if all && many {
                    return Some(format!("{method}({{}}) deletes every document{place}."));
                }
                many.then(|| format!("{method} deletes every document{place} its filter matches."))
            }
            "update" => {
                let updates = self.body.get("updates").and_then(array_of).cloned().unwrap_or_default();
                updates
                    .iter()
                    .any(|it| document_of(it).is_some_and(|d| empty(d.get("q")) && d.get("multi").and_then(Value::bool) == Some(true)))
                    .then(|| format!("{method}({{}}, …) changes every document{place}."))
            }
            "drop" => Some(format!(
                "drop deletes the collection {}, its documents and its indexes.",
                self.body.get("drop").and_then(string).map(String::from).or_else(|| self.collection.clone()).unwrap_or_default()
            )),
            "dropDatabase" => Some(format!(
                "dropDatabase deletes the database{} and every collection in it.",
                self.database.as_ref().map(|it| format!(" {it}")).unwrap_or_default()
            )),
            "dropIndexes" => Some(format!("dropIndex removes an index{place}; queries that used it get slower.")),
            "renameCollection" => Some("renameCollection moves a collection — anything that reads it by name stops finding it.".into()),
            "dropUser" | "dropAllUsersFromDatabase" | "dropRole" | "dropAllRolesFromDatabase" => Some(format!("{} removes access for good.", self.name())),
            "shutdown" => Some("shutdown stops the server.".into()),
            "aggregate" => {
                let stages = self.body.get("pipeline").and_then(array_of)?;
                for stage in stages {
                    if let Some(out) = document_of(stage).and_then(|it| it.get("$out")) {
                        let target = string(out)
                            .or_else(|| document_of(out).and_then(|it| it.get("coll")).and_then(string))
                            .unwrap_or("its collection");
                        return Some(format!("$out replaces {target} with the pipeline's result."));
                    }
                    if document_of(stage).and_then(|it| it.get("$merge")).is_some() {
                        return Some("$merge writes the pipeline's result into another collection.".into());
                    }
                }
                None
            }
            _ => None,
        }
    }
}

pub fn writes_stage(pipeline: Option<&Value>) -> bool {
    let Some(stages) = pipeline.and_then(array_of) else { return false };
    stages.iter().any(|stage| {
        document_of(stage)
            .and_then(|it| it.fields.first())
            .is_some_and(|it| it.0 == "$out" || it.0 == "$merge")
    })
}

/// Each statement: a line, or a bracketed block over several, `;` ending
/// one early; a line starting with `.` goes on with the one above.
pub fn statements(text: &str) -> Vec<Range<usize>> {
    let u = units::of(text);
    let n = u.len();
    let mut found = Vec::new();
    let mut i = 0usize;
    let mut depth = 0i64;
    let mut start: Option<usize> = None;
    let mut last: isize = -1;
    const SLASH: u16 = b'/' as u16;
    const STAR: u16 = b'*' as u16;
    const NEWLINE: u16 = b'\n' as u16;
    const SEMICOLON: u16 = b';' as u16;
    const DOT: u16 = b'.' as u16;
    const BACKTICK: u16 = b'`' as u16;
    let is_quote = |c: u16| c == b'"' as u16 || c == b'\'' as u16 || c == BACKTICK;
    let is_open = |c: u16| c == b'(' as u16 || c == b'[' as u16 || c == b'{' as u16;
    let is_close = |c: u16| c == b')' as u16 || c == b']' as u16 || c == b'}' as u16;
    let before_regex = |c: u16| "(,=:[!&|?{};".encode_utf16().any(|it| it == c);
    let is_space = |c: u16| c == 0x20 || c == 0x09 || c == 0x0D || c == NEWLINE;
    let close =
        |found: &mut Vec<Range<usize>>, start: &mut Option<usize>, depth: &mut i64, last: isize| {
            if let Some(s) = *start
                && last >= s as isize
            {
                found.push(s..(last + 1) as usize);
            }
            *start = None;
            *depth = 0;
        };
    while i < n {
        let c = u[i];
        if start.is_none() {
            if is_space(c) || c == SEMICOLON {
                i += 1;
                continue;
            }
            if c == SLASH && i + 1 < n && u[i + 1] == SLASH {
                while i < n && u[i] != NEWLINE {
                    i += 1;
                }
                continue;
            }
            if c == SLASH && i + 1 < n && u[i + 1] == STAR {
                i += 2;
                while i + 1 < n && !(u[i] == STAR && u[i + 1] == SLASH) {
                    i += 1;
                }
                i = n.min(i + 2);
                continue;
            }
            start = Some(i);
            last = i as isize - 1;
        }
        if is_quote(c) {
            let mut j = i + 1;
            while j < n && u[j] != c {
                if u[j] == 0x5C {
                    j += 1;
                } else if u[j] == NEWLINE && c != BACKTICK {
                    break;
                }
                j += 1;
            }
            i = j.min(n - 1);
            last = i as isize;
            i += 1;
            continue;
        }
        if c == SLASH && i + 1 < n && u[i + 1] == SLASH {
            while i < n && u[i] != NEWLINE {
                i += 1;
            }
            continue;
        }
        if c == SLASH && i + 1 < n && u[i + 1] == STAR {
            i += 2;
            while i + 1 < n && !(u[i] == STAR && u[i + 1] == SLASH) {
                i += 1;
            }
            i = n.min(i + 2);
            continue;
        }
        if c == SLASH && (last < start.unwrap_or(0) as isize || before_regex(u[last as usize])) {
            let mut j = i + 1;
            let mut in_class = false;
            while j < n && u[j] != NEWLINE {
                if u[j] == 0x5C {
                    j += 2;
                    continue;
                }
                if u[j] == b'[' as u16 {
                    in_class = true;
                } else if u[j] == b']' as u16 {
                    in_class = false;
                } else if u[j] == SLASH && !in_class {
                    break;
                }
                j += 1;
            }
            i = j.min(n - 1);
            last = i as isize;
            i += 1;
            continue;
        }
        if is_open(c) {
            depth += 1;
        }
        if is_close(c) {
            depth = (depth - 1).max(0);
        }
        if c == SEMICOLON && depth == 0 {
            close(&mut found, &mut start, &mut depth, last);
            i += 1;
            continue;
        }
        if c == NEWLINE && depth == 0 {
            let mut j = i + 1;
            while j < n && (u[j] == 0x20 || u[j] == 0x09 || u[j] == 0x0D) {
                j += 1;
            }
            if !(j < n && u[j] == DOT) {
                close(&mut found, &mut start, &mut depth, last);
            }
            i += 1;
            continue;
        }
        if !is_space(c) {
            last = i as isize;
        }
        i += 1;
    }
    close(&mut found, &mut start, &mut depth, last);
    found
}

pub fn statement_at(caret: usize, text: &str) -> Option<Range<usize>> {
    statements(text).into_iter().find(|it| it.start <= caret && caret <= it.end)
}

static BARE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\A[A-Za-z_$][A-Za-z0-9_$]*\z")
        .expect("a pattern")
});

/// A collection's first documents, as the console writes it.
pub fn find(collection: &str, database: &str, limit: i64) -> String {
    let db = format!("db.getSiblingDB({})", bson::quoted(database));
    let reached = if BARE.is_match(collection) {
        format!("{db}.{collection}")
    } else {
        format!("{db}.getCollection({})", bson::quoted(collection))
    };
    format!("{reached}.find({{}}).limit({limit})")
}

pub fn verb(statement: &str) -> String {
    if let Ok(command) = read(statement, &mut SystemFresh) {
        return command.method;
    }
    let trimmed = units::trim_space(statement);
    if let Some(open) = trimmed.find('(')
        && let Some(dot) = trimmed[..open].rfind('.')
    {
        return trimmed[dot + 1..open].into();
    }
    trimmed.split(' ').find(|it| !it.is_empty()).unwrap_or_default().into()
}

/// A statement that can't be read writes, as far as anyone can tell.
pub fn only_reads(statement: &str) -> bool {
    read(statement, &mut SystemFresh).is_ok_and(|it| it.only_reads())
}

pub fn danger(statement: &str) -> Option<String> {
    read(statement, &mut SystemFresh).ok()?.danger()
}

pub fn subject(statement: &str) -> Option<String> {
    let command = read(statement, &mut SystemFresh).ok()?;
    if let Some(collection) = command.collection {
        return Some(collection);
    }
    command
        .body
        .fields
        .first()
        .and_then(|it| string(&it.1))
        .filter(|it| !it.is_empty())
        .map(String::from)
}

struct Call {
    name: String,
    args: Vec<Value>,
}

/// A statement read into a command.
pub fn read(text: &str, fresh: &mut dyn Fresh) -> Result<Command, ShellError> {
    let trimmed = units::trim_space(text).trim_matches(';');
    let words: Vec<String> = {
        let mut words = Vec::new();
        let mut current = String::new();
        for g in trimmed.graphemes(true) {
            if is_whitespace(g) {
                if !current.is_empty() {
                    words.push(std::mem::take(&mut current));
                }
            } else {
                current.push_str(g);
            }
        }
        if !current.is_empty() {
            words.push(current);
        }
        words
    };
    if let Some(first) = words.first().map(String::as_str)
        && (first == "show" || first == "use")
    {
        if words.len() != 2 {
            return err(format!(
                "{first} takes one word: {}",
                if first == "use" { "use shop" } else { "show dbs" }
            ));
        }
        if first == "use" {
            return Ok(command("use", Document::default(), Action::Use(words[1].clone())));
        }
        return match words[1].as_str() {
            "dbs" | "databases" => Ok(Command {
                database: Some("admin".into()),
                ..command(
                    "show dbs",
                    doc(vec![("listDatabases", Value::Int32(1)), ("nameOnly", Value::Bool(false))]),
                    Action::ShowDatabases,
                )
            }),
            "collections" | "tables" => Ok(command(
                "show collections",
                doc(vec![("listCollections", Value::Int32(1)), ("nameOnly", Value::Bool(false))]),
                Action::ShowCollections,
            )),
            "users" => Ok(command(
                "show users",
                doc(vec![("usersInfo", Value::Int32(1))]),
                Action::Command,
            )),
            "roles" => Ok(command(
                "show roles",
                doc(vec![("rolesInfo", Value::Int32(1))]),
                Action::Command,
            )),
            other => err(format!(
                "show {other} isn't one the console knows: show dbs, show collections, show users, show roles"
            )),
        };
    }
    let mut parser = Parser::new(trimmed, fresh);
    if parser.identifier().as_deref() != Some("db") {
        return err(
            "A statement starts with db., show or use — db.orders.find({ status: \"open\" })",
        );
    }
    let mut database: Option<String> = None;
    let mut path: Vec<String> = Vec::new();
    let mut calls: Vec<Call> = Vec::new();
    loop {
        if parser.eat("[") {
            if !calls.is_empty() {
                return err("[…] after a call isn't supported");
            }
            path.push(parser.string_literal()?);
            parser.expect("]")?;
            continue;
        }
        if !parser.eat(".") {
            break;
        }
        let Some(name) = parser.identifier() else { return err("Expected a name after “.”") };
        if parser.peek() == Some("(") {
            let args = parser.arguments()?;
            if calls.is_empty() && path.is_empty() && (name == "getSiblingDB" || name == "getDB") {
                match (args.len(), args.first().and_then(string)) {
                    (1, Some(db)) => database = Some(db.into()),
                    _ => return err(format!("{name} takes a database's name")),
                }
                continue;
            }
            if calls.is_empty() && path.is_empty() && name == "getCollection" {
                match (args.len(), args.first().and_then(string)) {
                    (1, Some(collection)) => path.push(collection.into()),
                    _ => return err("getCollection takes a name"),
                }
                continue;
            }
            calls.push(Call { name, args });
        } else {
            if !calls.is_empty() {
                return err(format!("{name} after a call isn't supported — only calls chain"));
            }
            path.push(name);
        }
    }
    if !parser.at_end() {
        return err("Only one statement at a time — something follows it");
    }
    if calls.is_empty() {
        return err(format!("Nothing is called — db.{}.find() reads a collection", path.join(".")));
    }
    let mut command = if path.is_empty() {
        if calls.len() != 1 {
            return err(format!("{}() takes nothing after it", calls[0].name));
        }
        database_method(&calls[0])?
    } else {
        let method = calls.remove(0);
        collection_method(&path.join("."), &method, &calls, parser.fresh)?
    };
    if command.database.is_none() {
        command.database = database;
    }
    Ok(command)
}

fn document_arg(
    args: &[Value],
    index: usize,
    what: &str,
    required: bool,
) -> Result<Option<Document>, ShellError> {
    let Some(value) = args.get(index) else {
        return if required { err(what) } else { Ok(None) };
    };
    match value {
        Value::Undefined | Value::Null => Ok(None),
        Value::Document(d) => Ok(Some(d.clone())),
        _ => err(what),
    }
}

fn database_method(call: &Call) -> Result<Command, ShellError> {
    let args = &call.args;
    let name = call.name.as_str();
    Ok(match name {
        "runCommand" | "adminCommand" => {
            let usage = format!("{name} takes a command: db.{name}({{ ping: 1 }})");
            let body = if let Some(first) = args.first().and_then(string) {
                doc(vec![(first, Value::Int32(1))])
            } else {
                document_arg(args, 0, &usage, true)?.unwrap_or_default()
            };
            if body.is_empty() {
                return err(usage);
            }
            let cursor = body.get("cursor").is_some()
                || ["find", "listCollections", "listIndexes"].contains(&body.fields[0].0.as_str());
            Command {
                database: (name == "adminCommand").then(|| "admin".into()),
                ..command(name, body, if cursor { Action::Cursor } else { Action::Command })
            }
        }
        "getCollectionNames" => command(
            "getCollectionNames",
            doc(vec![("listCollections", Value::Int32(1)), ("nameOnly", Value::Bool(true))]),
            Action::CollectionNames,
        ),
        "getCollectionInfos" => {
            let mut body = doc(vec![("listCollections", Value::Int32(1))]);
            if let Some(filter) = document_arg(args, 0, "getCollectionInfos takes a filter", false)?
            {
                body.set("filter", Some(Value::Document(filter)));
            }
            command("getCollectionInfos", body, Action::Cursor)
        }
        "createCollection" => {
            let Some(collection) = args.first().and_then(string) else {
                return err("createCollection takes a name");
            };
            let mut body = doc(vec![("create", Value::String(collection.into()))]);
            for (key, value) in
                document_arg(args, 1, "createCollection's options are a document", false)?
                    .map(|it| it.fields)
                    .unwrap_or_default()
            {
                body.set(&key, Some(value));
            }
            Command {
                collection: Some(collection.into()),
                ..command("createCollection", body, Action::Command)
            }
        }
        "dropDatabase" => {
            command("dropDatabase", doc(vec![("dropDatabase", Value::Int32(1))]), Action::Command)
        }
        "stats" => command("stats", doc(vec![("dbStats", Value::Int32(1))]), Action::Command),
        "serverStatus" => Command {
            database: Some("admin".into()),
            ..command("serverStatus", doc(vec![("serverStatus", Value::Int32(1))]), Action::Command)
        },
        "hello" | "isMaster" => {
            command(name, doc(vec![("hello", Value::Int32(1))]), Action::Command)
        }
        "version" | "buildInfo" => {
            command(name, doc(vec![("buildInfo", Value::Int32(1))]), Action::Command)
        }
        "getUsers" => {
            command("getUsers", doc(vec![("usersInfo", Value::Int32(1))]), Action::Command)
        }
        _ => {
            return err(format!(
                "db.{name}() isn't one the console knows — runCommand, adminCommand, getCollectionNames, createCollection, dropDatabase, stats do"
            ));
        }
    })
}

fn starts_dollar(value: &Value) -> Option<bool> {
    document_of(value)?.fields.first().map(|it| it.0.starts_with('$'))
}

/// A collection's method, and what is chained after it.
fn collection_method(
    collection: &str,
    call: &Call,
    chain: &[Call],
    fresh: &mut dyn Fresh,
) -> Result<Command, ShellError> {
    let args = &call.args;
    let method = call.name.as_str();
    let name = Value::String(collection.into());
    let on = |method: &str, body: Document, action: Action| Command {
        collection: Some(collection.into()),
        ..command(method, body, action)
    };
    let only = || -> Result<(), ShellError> {
        for link in chain {
            if !["toArray", "pretty", "itcount"].contains(&link.name.as_str()) {
                return err(format!(".{}() can't follow {method}()", link.name));
            }
        }
        Ok(())
    };
    let options = |index: usize, what: &str| -> Result<Vec<(String, Value)>, ShellError> {
        Ok(document_arg(args, index, what, false)?.map(|it| it.fields).unwrap_or_default())
    };
    match method {
        "find" | "findOne" => {
            let mut body = doc(vec![("find", name.clone())]);
            if let Some(filter) = document_arg(
                args,
                0,
                "find's filter is a document: find({ status: \"open\" })",
                false,
            )? {
                body.set("filter", Some(Value::Document(filter)));
            }
            if let Some(projection) = document_arg(
                args,
                1,
                "find's projection is a document: find({}, { name: 1 })",
                false,
            )? {
                body.set("projection", Some(Value::Document(projection)));
            }
            for (key, value) in options(2, "find's options are a document")? {
                body.set(&key, Some(value));
            }
            let mut limit: Option<i64> = None;
            let mut counted = false;
            for link in chain {
                let value = link.args.first();
                match link.name.as_str() {
                    "sort" | "projection" | "hint" | "collation" | "max" | "min" => {
                        let Some(value) = value else {
                            return err(format!(".{}() takes a value", link.name));
                        };
                        body.set(&link.name, Some(value.clone()));
                    }
                    "skip" | "maxTimeMS" | "batchSize" => {
                        let Some(n) = value.and_then(Value::int).filter(|it| *it >= 0) else {
                            return err(format!(".{}() takes a number", link.name));
                        };
                        if link.name != "batchSize" {
                            body.set(&link.name, Some(Value::Int64(n)));
                        }
                    }
                    "limit" => {
                        let Some(n) = value.and_then(Value::int) else {
                            return err(".limit() takes a number");
                        };
                        if n != 0 {
                            limit = Some(n.abs());
                        }
                    }
                    "comment" => {
                        if let Some(value) = value {
                            body.set("comment", Some(value.clone()));
                        }
                    }
                    "count" | "size" => counted = true,
                    "toArray" | "pretty" | "itcount" | "allowDiskUse" | "noCursorTimeout" => {
                        if link.name == "allowDiskUse" {
                            body.set("allowDiskUse", Some(Value::Bool(true)));
                        }
                    }
                    other => {
                        return err(format!(
                            ".{other}() isn't supported after find() — sort, limit, skip, projection, hint, count are"
                        ));
                    }
                }
            }
            if let Some(n) = body.get("limit").and_then(Value::int)
                && n != 0
                && limit.is_none()
            {
                limit = Some(n.abs());
            }
            body.set("limit", None);
            if counted {
                let mut count = doc(vec![("count", name)]);
                if let Some(filter) = body.get("filter") {
                    count.set("query", Some(filter.clone()));
                }
                if method == "find"
                    && let Some(skip) = body.get("skip")
                {
                    count.set("skip", Some(skip.clone()));
                }
                if let Some(limit) = limit {
                    count.set("limit", Some(Value::Int64(limit)));
                }
                return Ok(on("count", count, Action::Command));
            }
            if method == "findOne" {
                body.set("singleBatch", Some(Value::Bool(true)));
                return Ok(Command { limit: Some(1), ..on("findOne", body, Action::FindOne) });
            }
            Ok(Command { limit, ..on("find", body, Action::Cursor) })
        }
        "aggregate" => {
            only()?;
            let stages: Vec<Value> = if let Some(array) = args.first().and_then(array_of) {
                array.clone()
            } else if args.len() == 2 && starts_dollar(&args[1]) == Some(false) {
                vec![args[0].clone()]
            } else {
                args.iter().filter(|it| document_of(it).is_some()).cloned().collect()
            };
            if !stages.iter().all(|it| starts_dollar(it) == Some(true)) {
                return err(
                    "aggregate takes stages: aggregate([{ $match: { … } }, { $group: { … } }])",
                );
            }
            let mut body = doc(vec![
                ("aggregate", name),
                ("pipeline", Value::Array(stages)),
                ("cursor", Value::Document(Document::default())),
            ]);
            if args.first().and_then(array_of).is_some() {
                for (key, value) in options(1, "aggregate's options are a document")? {
                    if key != "cursor" {
                        body.set(&key, Some(value));
                    }
                }
            }
            Ok(on("aggregate", body, Action::Cursor))
        }
        "countDocuments" => {
            only()?;
            let filter = document_arg(args, 0, "countDocuments' filter is a document", false)?
                .unwrap_or_default();
            let mut stages = vec![Value::Document(doc(vec![("$match", Value::Document(filter))]))];
            let options = document_arg(args, 1, "countDocuments' options are a document", false)?;
            if let Some(skip) = options.as_ref().and_then(|it| it.get("skip")) {
                stages.push(Value::Document(doc(vec![("$skip", skip.clone())])));
            }
            if let Some(limit) = options.as_ref().and_then(|it| it.get("limit")) {
                stages.push(Value::Document(doc(vec![("$limit", limit.clone())])));
            }
            stages.push(Value::Document(doc(vec![(
                "$group",
                Value::Document(doc(vec![
                    ("_id", Value::Int32(1)),
                    ("n", Value::Document(doc(vec![("$sum", Value::Int32(1))]))),
                ])),
            )])));
            Ok(on(
                "countDocuments",
                doc(vec![
                    ("aggregate", name),
                    ("pipeline", Value::Array(stages)),
                    ("cursor", Value::Document(Document::default())),
                ]),
                Action::Count,
            ))
        }
        "estimatedDocumentCount" | "count" => {
            only()?;
            let mut body = doc(vec![("count", name)]);
            if method == "count"
                && let Some(filter) = document_arg(args, 0, "count's filter is a document", false)?
            {
                body.set("query", Some(Value::Document(filter)));
            }
            Ok(on(method, body, Action::Command))
        }
        "distinct" => {
            only()?;
            let Some(key) = args.first().and_then(string) else {
                return err("distinct takes a field's name: distinct(\"status\")");
            };
            let mut body = doc(vec![("distinct", name), ("key", Value::String(key.into()))]);
            if let Some(query) = document_arg(args, 1, "distinct's filter is a document", false)? {
                body.set("query", Some(Value::Document(query)));
            }
            Ok(on("distinct", body, Action::Distinct))
        }
        "insertOne" | "insertMany" | "insert" => {
            only()?;
            let mut documents: Vec<Document> = if method == "insertMany"
                || (method == "insert" && args.first().and_then(array_of).is_some())
            {
                let Some(items) = args.first().and_then(array_of).filter(|it| !it.is_empty())
                else {
                    return err("insertMany takes documents: insertMany([{ … }, { … }])");
                };
                let mut documents = Vec::new();
                for item in items {
                    let Some(d) = document_of(item) else {
                        return err("insertMany takes documents, and one isn't");
                    };
                    documents.push(d.clone());
                }
                documents
            } else {
                match document_arg(
                    args,
                    0,
                    &format!("{method} takes a document: insertOne({{ name: \"Ada\" }})"),
                    true,
                )? {
                    Some(d) => vec![d],
                    None => return err(format!("{method} takes a document")),
                }
            };
            // The ids are made here, as drivers make them: then they can be said.
            for document in &mut documents {
                if document.get("_id").is_none() {
                    document.fields.insert(0, ("_id".into(), Value::ObjectId(fresh.object_id())));
                }
            }
            let mut body = doc(vec![
                ("insert", name),
                ("documents", Value::Array(documents.into_iter().map(Value::Document).collect())),
            ]);
            if let Some(ordered) =
                document_arg(args, 1, &format!("{method}'s options are a document"), false)?
                    .and_then(|it| it.get("ordered").cloned())
            {
                body.set("ordered", Some(ordered));
            }
            Ok(on(method, body, Action::Write))
        }
        "updateOne" | "updateMany" | "replaceOne" => {
            only()?;
            let filter = document_arg(args, 0, &format!("{method} takes a filter first"), true)?;
            let (Some(filter), true) = (filter, args.len() >= 2) else {
                return err(format!(
                    "{method} takes a filter and {}: {method}({{ _id: 1 }}, {{ $set: {{ a: 1 }} }})",
                    if method == "replaceOne" { "a document" } else { "an update" }
                ));
            };
            let update = &args[1];
            if method == "replaceOne" {
                if !document_of(update)
                    .is_some_and(|d| !d.keys().iter().any(|it| it.starts_with('$')))
                {
                    return err(
                        "replaceOne takes a whole document, without $ operators — updateOne takes those",
                    );
                }
            } else if let Some(d) = document_of(update) {
                if !d.keys().first().is_some_and(|it| it.starts_with('$')) {
                    return err(format!(
                        "{method}'s update needs operators — {{ $set: {{ … }} }}; replaceOne replaces a whole document"
                    ));
                }
            } else if array_of(update).is_none() {
                return err(format!("{method}'s update is a document or a pipeline"));
            }
            let mut statement = doc(vec![
                ("q", Value::Document(filter)),
                ("u", update.clone()),
                ("multi", Value::Bool(method == "updateMany")),
            ]);
            for (key, value) in options(2, &format!("{method}'s options are a document"))? {
                if ["upsert", "arrayFilters", "collation", "hint"].contains(&key.as_str()) {
                    statement.set(&key, Some(value));
                }
            }
            Ok(on(
                method,
                doc(vec![
                    ("update", name),
                    ("updates", Value::Array(vec![Value::Document(statement)])),
                ]),
                Action::Write,
            ))
        }
        "deleteOne" | "deleteMany" | "remove" => {
            only()?;
            let Some(filter) = document_arg(
                args,
                0,
                &format!("{method} takes a filter — {{}} for every document"),
                true,
            )?
            else {
                return err(format!("{method} takes a filter"));
            };
            let mut statement = doc(vec![
                ("q", Value::Document(filter)),
                ("limit", Value::Int32(if method == "deleteOne" { 1 } else { 0 })),
            ]);
            for (key, value) in options(1, &format!("{method}'s options are a document"))? {
                if ["collation", "hint"].contains(&key.as_str()) {
                    statement.set(&key, Some(value));
                }
            }
            Ok(on(
                method,
                doc(vec![
                    ("delete", name),
                    ("deletes", Value::Array(vec![Value::Document(statement)])),
                ]),
                Action::Write,
            ))
        }
        "findOneAndUpdate" | "findOneAndReplace" | "findOneAndDelete" => {
            only()?;
            let filter = document_arg(args, 0, &format!("{method} takes a filter first"), true)?
                .unwrap_or_default();
            let mut body = doc(vec![("findAndModify", name), ("query", Value::Document(filter))]);
            let options_index = if method == "findOneAndDelete" { 1 } else { 2 };
            if method == "findOneAndDelete" {
                body.set("remove", Some(Value::Bool(true)));
            } else {
                if args.len() < 2 {
                    return err(format!(
                        "{method} takes a filter and {}",
                        if method == "findOneAndUpdate" { "an update" } else { "a document" }
                    ));
                }
                body.set("update", Some(args[1].clone()));
            }
            for (key, value) in
                options(options_index, &format!("{method}'s options are a document"))?
            {
                match key.as_str() {
                    "returnDocument" => {
                        body.set("new", Some(Value::Bool(string(&value) == Some("after"))))
                    }
                    "returnNewDocument" => body.set("new", Some(value)),
                    "projection" => body.set("fields", Some(value)),
                    "sort" | "upsert" | "arrayFilters" | "collation" | "hint" => {
                        body.set(&key, Some(value))
                    }
                    _ => {}
                }
            }
            Ok(on(method, body, Action::FindAndModify))
        }
        "drop" => {
            only()?;
            Ok(on("drop", doc(vec![("drop", name)]), Action::Command))
        }
        "createIndex" => {
            only()?;
            let Some(keys) = document_arg(
                args,
                0,
                "createIndex takes its keys: createIndex({ email: 1 })",
                true,
            )?
            else {
                return err("createIndex takes its keys");
            };
            let mut index = doc(vec![
                ("key", Value::Document(keys.clone())),
                ("name", Value::String(index_name(&keys))),
            ]);
            for (key, value) in options(1, "createIndex's options are a document")? {
                index.set(&key, Some(value));
            }
            Ok(on(
                "createIndex",
                doc(vec![
                    ("createIndexes", name),
                    ("indexes", Value::Array(vec![Value::Document(index)])),
                ]),
                Action::Command,
            ))
        }
        "dropIndex" => {
            only()?;
            let Some(index) =
                args.first().filter(|it| string(it).is_some() || document_of(it).is_some())
            else {
                return err("dropIndex takes an index's name or its keys");
            };
            Ok(on(
                "dropIndex",
                doc(vec![("dropIndexes", name), ("index", index.clone())]),
                Action::Command,
            ))
        }
        "getIndexes" => {
            only()?;
            Ok(on("getIndexes", doc(vec![("listIndexes", name)]), Action::Cursor))
        }
        "stats" => {
            only()?;
            Ok(on("stats", doc(vec![("collStats", name)]), Action::Command))
        }
        _ => err(format!(
            "{method}() isn't one the console knows — find, findOne, aggregate, countDocuments, distinct, insertOne/Many, updateOne/Many, replaceOne, deleteOne/Many, drop, createIndex, getIndexes do"
        )),
    }
}

/// An index's name as the server would make it: `email_1_age_-1`.
pub fn index_name(keys: &Document) -> String {
    keys.fields
        .iter()
        .map(|(key, value)| {
            let direction = string(value)
                .map(String::from)
                .or_else(|| value.int().map(|it| it.to_string()))
                .unwrap_or_else(|| value.shell());
            format!("{key}_{direction}")
        })
        .collect::<Vec<_>>()
        .join("_")
}

// MARK: Results

/// Documents a row each, their top-level fields as columns (`_id` first).
pub fn rows(documents: &[Document], limit: usize) -> QueryResult {
    let mut columns: Vec<String> = Vec::new();
    let mut types: BTreeMap<String, String> = BTreeMap::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let shown = &documents[..documents.len().min(limit)];
    for document in shown {
        for (key, _) in &document.fields {
            if seen.insert(key.clone()) {
                if key == "_id" {
                    columns.insert(0, key.clone());
                } else {
                    columns.push(key.clone());
                }
            }
        }
        for (key, value) in &document.fields {
            let kind = value.type_name();
            match types.get(key).map(String::as_str) {
                None | Some("null") => {
                    types.insert(key.clone(), kind.into());
                }
                Some(known) if known != kind && kind != "null" && known != "mixed" => {
                    types.insert(key.clone(), "mixed".into());
                }
                _ => {}
            }
        }
    }
    QueryResult {
        types: columns.iter().map(|it| types.get(it).cloned().unwrap_or_default()).collect(),
        rows: shown
            .iter()
            .map(|document| {
                columns.iter().map(|it| document.get(it).and_then(Value::cell)).collect()
            })
            .collect(),
        columns,
        truncated: documents.len() > limit,
        ..QueryResult::default()
    }
}

/// One document as `field | value` rows: a command's answer.
pub fn fields(document: &Document) -> QueryResult {
    QueryResult {
        columns: vec!["field".into(), "value".into()],
        types: vec![String::new(), String::new()],
        rows: document
            .fields
            .iter()
            .map(|(key, value)| vec![Some(key.clone()), value.cell()])
            .collect(),
        ..QueryResult::default()
    }
}

/// Values a row each: distinct's.
pub fn values(values: &[Value], limit: usize) -> QueryResult {
    QueryResult {
        columns: vec!["value".into()],
        types: vec![values.first().map_or("", Value::type_name).into()],
        rows: values.iter().take(limit).map(|it| vec![it.cell()]).collect(),
        truncated: values.len() > limit,
        ..QueryResult::default()
    }
}

/// A write's answer: what it did, said.
pub fn write(reply: &Document, command: &Command) -> QueryResult {
    let mut result = QueryResult::default();
    let n = reply.get("n").and_then(Value::int).unwrap_or(0);
    match command.name() {
        "insert" => {
            result.affected = Some(n.max(0) as u64);
            result.message = Some(format!("{n} inserted"));
            let ids: Vec<Value> = command
                .body
                .get("documents")
                .and_then(array_of)
                .map(|it| {
                    it.iter()
                        .filter_map(|d| document_of(d).and_then(|d| d.get("_id")).cloned())
                        .collect()
                })
                .unwrap_or_default();
            if !ids.is_empty() {
                result.columns = vec!["_id".into()];
                result.types = vec![ids[0].type_name().into()];
                result.rows =
                    ids.iter().take(n.max(0) as usize).map(|it| vec![it.cell()]).collect();
            }
        }
        "update" => {
            let modified = reply.get("nModified").and_then(Value::int).unwrap_or(0);
            let upserted = reply.get("upserted").and_then(array_of).cloned().unwrap_or_default();
            result.affected = Some((modified + upserted.len() as i64).max(0) as u64);
            let mut said = format!("{} matched, {modified} modified", n - upserted.len() as i64);
            if !upserted.is_empty() {
                said.push_str(&format!(", {} upserted", upserted.len()));
            }
            result.message = Some(said);
            if !upserted.is_empty() {
                let ids: Vec<Value> = upserted
                    .iter()
                    .filter_map(|it| document_of(it).and_then(|d| d.get("_id")).cloned())
                    .collect();
                result.columns = vec!["upserted _id".into()];
                result.types = vec![ids.first().map_or("", Value::type_name).into()];
                result.rows = ids.iter().map(|it| vec![it.cell()]).collect();
            }
        }
        "delete" => {
            result.affected = Some(n.max(0) as u64);
            result.message = Some(format!("{n} deleted"));
        }
        _ => result.message = Some("Done".into()),
    }
    if let Some(errors) = reply.get("writeErrors").and_then(array_of).filter(|it| !it.is_empty()) {
        let first = document_of(&errors[0])
            .and_then(|it| it.get("errmsg"))
            .and_then(string)
            .unwrap_or("a write failed");
        result.message = Some(format!(
            "{} — {} failed: {first}",
            result.message.clone().unwrap_or_default(),
            errors.len()
        ));
    }
    result
}

// MARK: Completion

pub const COLLECTION_METHODS: [(&str, &str); 20] = [
    ("find", "({ filter }, { projection }).sort({ … }).limit(n)"),
    ("findOne", "({ filter })"),
    ("aggregate", "([{ $match: … }, …])"),
    ("countDocuments", "({ filter })"),
    ("estimatedDocumentCount", "()"),
    ("distinct", "(\"field\", { filter })"),
    ("insertOne", "({ … })"),
    ("insertMany", "([{ … }, …])"),
    ("updateOne", "({ filter }, { $set: { … } })"),
    ("updateMany", "({ filter }, { $set: { … } })"),
    ("replaceOne", "({ filter }, { … })"),
    ("deleteOne", "({ filter })"),
    ("deleteMany", "({ filter })"),
    ("findOneAndUpdate", "({ filter }, { $set: … }, { returnDocument: \"after\" })"),
    ("findOneAndDelete", "({ filter })"),
    ("createIndex", "({ field: 1 }, { unique: true })"),
    ("getIndexes", "()"),
    ("dropIndex", "(\"name\")"),
    ("stats", "()"),
    ("drop", "()"),
];

pub const DATABASE_METHODS: [(&str, &str); 8] = [
    ("runCommand", "({ ping: 1 })"),
    ("adminCommand", "({ … })"),
    ("getCollection", "(\"name\")"),
    ("getSiblingDB", "(\"name\")"),
    ("getCollectionNames", "()"),
    ("createCollection", "(\"name\")"),
    ("stats", "()"),
    ("dropDatabase", "()"),
];

// `String.range(of:options: .regularExpression)`'s `$` is the very end.
const LINE_END: &str = r"\z";

static AFTER_COLLECTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"\bdb\.([A-Za-z0-9_$]+)\.([A-Za-z]*){LINE_END}")).expect("a pattern")
});
static AFTER_DB: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\bdb\.([A-Za-z0-9_$]*){LINE_END}")).expect("a pattern"));

/// A collection after `db.`, a method after `db.<collection>.`, and a
/// statement's start.
pub fn complete(before: &str, collections: &[String]) -> Option<(String, Vec<Candidate>)> {
    let line = before.split('\n').next_back().unwrap_or_default();
    if let Some(found) = AFTER_COLLECTION.captures(line) {
        let typed = found[2].to_string();
        let candidates: Vec<Candidate> = COLLECTION_METHODS
            .iter()
            .filter(|it| it.0.starts_with(&typed) && it.0 != typed)
            .map(|it| Candidate::new(it.0, format!("{}(", it.0), CandidateKind::Keyword, it.1))
            .collect();
        return (!candidates.is_empty()).then_some((typed, candidates));
    }
    if let Some(found) = AFTER_DB.captures(line) {
        let typed = found[1].to_string();
        let mut names: Vec<&String> =
            collections.iter().filter(|it| it.starts_with(&typed) && **it != typed).collect();
        names.sort();
        let mut all: Vec<Candidate> = names
            .into_iter()
            .take(200)
            .map(|name| {
                let insert = if BARE.is_match(name) {
                    format!("{name}.")
                } else {
                    format!("getCollection({}).", bson::quoted(name))
                };
                Candidate::new(name.clone(), insert, CandidateKind::Table, "collection")
            })
            .collect();
        all.extend(
            DATABASE_METHODS
                .iter()
                .filter(|it| it.0.starts_with(&typed) && it.0 != typed)
                .map(|it| Candidate::new(it.0, format!("{}(", it.0), CandidateKind::Keyword, it.1)),
        );
        return (!all.is_empty()).then_some((typed, all));
    }
    let trimmed = line.trim_matches(is_blank);
    if trimmed.is_empty() || trimmed.contains(' ') || trimmed.contains('.') {
        return None;
    }
    let starts: Vec<Candidate> = ["db.", "show dbs", "show collections", "use "]
        .iter()
        .filter(|it| it.starts_with(trimmed) && **it != trimmed)
        .map(|it| Candidate::new(*it, *it, CandidateKind::Keyword, ""))
        .collect();
    (!starts.is_empty()).then(|| (trimmed.to_string(), starts))
}
