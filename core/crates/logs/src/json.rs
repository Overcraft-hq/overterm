//! A JSON line read as Foundation's `JSONSerialization` reads it, and its
//! values printed as Swift's `"\(value)"` prints them — what the Swift app
//! showed of a JSON line's fields, so the same line reads the same here.
//!
//! What that means, measured against Foundation on macOS:
//!
//! - one trailing comma is taken, in an object or an array (`[1,]`); a key
//!   said twice keeps its first value;
//! - a string's control characters must be escaped; `\u0000` is taken;
//! - an integer is a 64-bit one (signed, then unsigned), else a decimal
//!   printed as written; a number with a fraction or an exponent is a double
//!   printed as `%.16g`, unless it has more than 17 digits (the integer
//!   part's when it isn't `0`, and every fraction digit), which makes it a
//!   decimal printed plainly — refused when its exponent is outside
//!   −128…127; a double too large is refused;
//! - `true` and `false` print as `1` and `0`, `null` as `<null>`;
//! - an array or an object prints in Foundation's description format: four
//!   spaces a level, an object's keys in order of their canonical
//!   decomposition, a string quoted unless it is ASCII letters and digits.
//!
//! Not followed: a decimal of more than 38 digits (Foundation rounds them
//! its own way).

use icu_normalizer::DecomposingNormalizerBorrowed;

/// A value as Foundation holds it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Str(String),
    /// A number, as its description prints it.
    Number(String),
    Bool(bool),
    Null,
    Array(Vec<Value>),
    /// In the order written; a key said again is left out.
    Object(Vec<(String, Value)>),
}

/// The object `text` is, or `None` when Foundation refuses it or it is
/// anything but an object.
pub(crate) fn object(text: &str) -> Option<Vec<(String, Value)>> {
    let mut reader = Reader { bytes: text.as_bytes(), text, at: 0, depth: 0 };
    reader.space();
    let value = reader.value()?;
    reader.space();
    if reader.at != reader.bytes.len() {
        return None;
    }
    match value {
        Value::Object(fields) => Some(fields),
        _ => None,
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    text: &'a str,
    at: usize,
    depth: usize,
}

/// Deeper than this is refused rather than read on the stack.
const MAX_DEPTH: usize = 512;

impl Reader<'_> {
    fn space(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.at) {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn value(&mut self) -> Option<Value> {
        match self.peek()? {
            b'{' => self.nested(Self::object_body),
            b'[' => self.nested(Self::array_body),
            b'"' => self.string().map(Value::Str),
            b't' => self.word("true", Value::Bool(true)),
            b'f' => self.word("false", Value::Bool(false)),
            b'n' => self.word("null", Value::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn nested(&mut self, body: fn(&mut Self) -> Option<Value>) -> Option<Value> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let value = body(self);
        self.depth -= 1;
        value
    }

    fn word(&mut self, word: &str, value: Value) -> Option<Value> {
        if self.bytes[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            Some(value)
        } else {
            None
        }
    }

    fn object_body(&mut self) -> Option<Value> {
        self.at += 1;
        let mut fields: Vec<(String, Value)> = Vec::new();
        self.space();
        if self.peek()? == b'}' {
            self.at += 1;
            return Some(Value::Object(fields));
        }
        loop {
            self.space();
            if self.peek()? != b'"' {
                return None;
            }
            let key = self.string()?;
            self.space();
            if self.peek()? != b':' {
                return None;
            }
            self.at += 1;
            self.space();
            let value = self.value()?;
            if !fields.iter().any(|(name, _)| *name == key) {
                fields.push((key, value));
            }
            self.space();
            match self.peek()? {
                b',' => {
                    self.at += 1;
                    self.space();
                    if self.peek()? == b'}' {
                        self.at += 1;
                        return Some(Value::Object(fields));
                    }
                }
                b'}' => {
                    self.at += 1;
                    return Some(Value::Object(fields));
                }
                _ => return None,
            }
        }
    }

    fn array_body(&mut self) -> Option<Value> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();
        if self.peek()? == b']' {
            self.at += 1;
            return Some(Value::Array(items));
        }
        loop {
            self.space();
            items.push(self.value()?);
            self.space();
            match self.peek()? {
                b',' => {
                    self.at += 1;
                    self.space();
                    if self.peek()? == b']' {
                        self.at += 1;
                        return Some(Value::Array(items));
                    }
                }
                b']' => {
                    self.at += 1;
                    return Some(Value::Array(items));
                }
                _ => return None,
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + 4)?;
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.at += 4;
        u32::from_str_radix(digits, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let start = self.at;
            while let Some(&b) = self.bytes.get(self.at) {
                if b == b'"' || b == b'\\' || b < 0x20 {
                    break;
                }
                self.at += 1;
            }
            out.push_str(&self.text[start..self.at]);
            match self.peek()? {
                b'"' => {
                    self.at += 1;
                    return Some(out);
                }
                b'\\' => {
                    self.at += 1;
                    let escape = self.peek()?;
                    self.at += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let unit = self.hex4()?;
                            let scalar = if (0xD800..0xDC00).contains(&unit) {
                                if !self.bytes[self.at..].starts_with(b"\\u") {
                                    return None;
                                }
                                self.at += 2;
                                let low = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&low) {
                                    return None;
                                }
                                0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00)
                            } else {
                                unit
                            };
                            out.push(char::from_u32(scalar)?);
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while let Some(b'0'..=b'9') = self.peek() {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Option<Value> {
        let start = self.at;
        let negative = self.peek() == Some(b'-');
        if negative {
            self.at += 1;
        }
        let integer_start = self.at;
        match self.peek()? {
            b'0' => {
                self.at += 1;
                if let Some(b'0'..=b'9') = self.peek() {
                    return None;
                }
            }
            b'1'..=b'9' => {
                self.digits();
            }
            _ => return None,
        }
        let integer = &self.text[integer_start..self.at];
        let mut fraction = "";
        if self.peek() == Some(b'.') {
            self.at += 1;
            let from = self.at;
            if self.digits() == 0 {
                return None;
            }
            fraction = &self.text[from..self.at];
        }
        let mut exponent: Option<&str> = None;
        if let Some(b'e' | b'E') = self.peek() {
            self.at += 1;
            let from = self.at;
            if let Some(b'+' | b'-') = self.peek() {
                self.at += 1;
            }
            if self.digits() == 0 {
                return None;
            }
            exponent = Some(&self.text[from..self.at]);
        }
        let literal = &self.text[start..self.at];
        if fraction.is_empty() && exponent.is_none() {
            let description = literal
                .parse::<i64>()
                .map(|n| n.to_string())
                .or_else(|_| literal.parse::<u64>().map(|n| n.to_string()))
                .unwrap_or_else(|_| literal.to_owned());
            return Some(Value::Number(description));
        }
        let counted = if integer == "0" { 0 } else { integer.len() } + fraction.len();
        if counted > 17 {
            let written: i64 = match exponent {
                Some(text) => text.parse().ok()?,
                None => 0,
            };
            let power = written.checked_sub(i64::try_from(fraction.len()).ok()?)?;
            if !(-128..=127).contains(&power) {
                return None;
            }
            return Some(Value::Number(decimal(negative, &format!("{integer}{fraction}"), power)));
        }
        let double: f64 = literal.parse().ok()?;
        if !double.is_finite() {
            return None;
        }
        Some(Value::Number(g16(double)))
    }
}

/// `digits` × 10^`power`, written plainly, as `NSDecimalNumber` says it.
fn decimal(negative: bool, digits: &str, power: i64) -> String {
    let mut digits = digits.trim_start_matches('0').to_owned();
    if digits.is_empty() {
        return "0".to_owned();
    }
    let mut power = power;
    while power < 0 && digits.ends_with('0') {
        digits.pop();
        power += 1;
    }
    let sign = if negative { "-" } else { "" };
    if power >= 0 {
        let zeros = "0".repeat(usize::try_from(power).unwrap_or(0));
        return format!("{sign}{digits}{zeros}");
    }
    let places = usize::try_from(-power).unwrap_or(0);
    if places >= digits.len() {
        format!("{sign}0.{}{digits}", "0".repeat(places - digits.len()))
    } else {
        let (whole, part) = digits.split_at(digits.len() - places);
        format!("{sign}{whole}.{part}")
    }
}

/// C's `%.16g`, as `NSNumber` describes a double.
pub(crate) fn g16(value: f64) -> String {
    const PRECISION: i32 = 16;
    let scientific = format!("{:.*e}", (PRECISION - 1) as usize, value);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if !(-4..PRECISION).contains(&exponent) {
        let mantissa = trim_fraction(mantissa);
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", exponent.unsigned_abs())
    } else {
        let places = usize::try_from(PRECISION - 1 - exponent).unwrap_or(0);
        trim_fraction(&format!("{value:.places$}")).to_owned()
    }
}

fn trim_fraction(text: &str) -> &str {
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { text }
}

impl Value {
    /// `"\(value)"` in Swift: a string as it is, anything else described.
    pub(crate) fn described(&self) -> String {
        match self {
            Value::Str(text) => text.clone(),
            Value::Array(_) | Value::Object(_) => {
                let mut out = String::new();
                self.collection(0, &mut out);
                out
            }
            scalar => scalar.scalar(),
        }
    }

    fn scalar(&self) -> String {
        match self {
            Value::Str(text) => text.clone(),
            Value::Number(text) => text.clone(),
            Value::Bool(true) => "1".to_owned(),
            Value::Bool(false) => "0".to_owned(),
            Value::Null => "<null>".to_owned(),
            Value::Array(_) | Value::Object(_) => String::new(),
        }
    }

    /// Inside a collection: a collection by its own description, anything
    /// else's description quoted.
    fn element(&self, level: usize, out: &mut String) {
        match self {
            Value::Array(_) | Value::Object(_) => self.collection(level, out),
            scalar => out.push_str(&quoted(&scalar.scalar())),
        }
    }

    fn collection(&self, level: usize, out: &mut String) {
        let indent = "    ".repeat(level);
        let inner = "    ".repeat(level + 1);
        match self {
            Value::Array(items) => {
                out.push_str(&indent);
                out.push_str("(\n");
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push_str(",\n");
                    }
                    out.push_str(&inner);
                    item.element(level + 1, out);
                }
                if !items.is_empty() {
                    out.push('\n');
                }
                out.push_str(&indent);
                out.push(')');
            }
            Value::Object(fields) => {
                let nfd = DecomposingNormalizerBorrowed::new_nfd();
                let mut sorted: Vec<(Vec<u16>, &String, &Value)> = fields
                    .iter()
                    .map(|(key, value)| (nfd.normalize(key).encode_utf16().collect(), key, value))
                    .collect();
                sorted.sort_by(|a, b| a.0.cmp(&b.0));
                out.push_str(&indent);
                out.push_str("{\n");
                for (_, key, value) in sorted {
                    out.push_str(&inner);
                    out.push_str(&quoted(key));
                    out.push_str(" = ");
                    value.element(level + 1, out);
                    out.push_str(";\n");
                }
                out.push_str(&indent);
                out.push('}');
            }
            _ => {}
        }
    }
}

/// A string as Foundation's description writes it in a collection: bare when
/// it is ASCII letters and digits, else quoted, escaped, anything past ASCII
/// as `\Uxxxx` a UTF-16 unit, a NUL left out.
fn quoted(text: &str) -> String {
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for unit in text.encode_utf16() {
        match unit {
            0 => {}
            0x22 => out.push_str("\\\""),
            0x5C => out.push_str("\\\\"),
            0x0A => out.push_str("\\n"),
            0x09 => out.push_str("\\t"),
            0x07 => out.push_str("\\a"),
            0x08 => out.push_str("\\b"),
            0x0C => out.push_str("\\f"),
            0x0B => out.push_str("\\v"),
            unit if unit < 0x80 => out.push(char::from(unit as u8)),
            unit => out.push_str(&format!("\\U{unit:04x}")),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_print_as_percent_16g() {
        for (value, printed) in [
            (1.5, "1.5"),
            (0.1, "0.1"),
            (1.0, "1"),
            (1e20, "1e+20"),
            (-0.0, "-0"),
            (1e-7, "1e-07"),
            (0.000001, "1e-06"),
            (0.30000000000000004, "0.3"),
            (1e16, "1e+16"),
            (1e15, "1000000000000000"),
            (5e-324, "4.940656458412465e-324"),
            (1.7976931348623157e308, "1.797693134862316e+308"),
            (0.12345678901234567, "0.1234567890123457"),
        ] {
            assert_eq!(g16(value), printed, "{value}");
        }
    }

    #[test]
    fn foundations_leniencies() {
        assert!(object(r#"{"a":1,}"#).is_some());
        assert!(object(r#"{"a":[1,]}"#).is_some());
        assert!(object(r#"{,}"#).is_none());
        assert!(object(r#"{"a":[,1]}"#).is_none());
        assert_eq!(
            object(r#"{"a":1,"a":2}"#).unwrap(),
            vec![("a".to_owned(), Value::Number("1".to_owned()))]
        );
        assert!(object("{\"a\":\"\t\"}").is_none());
        assert!(object(r#"{"a":"\ud800"}"#).is_none());
        assert!(object(r#"{"a":1E400}"#).is_none());
    }
}
