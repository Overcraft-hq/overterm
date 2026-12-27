//! BSON, as MongoDB's wire carries it: values, documents in their order,
//! bytes both ways, and each value said as mongosh writes it. Swift's
//! `BSONValue`, `ObjectID`, `Decimal128`, `BSONDocument`, `BSON` and `BSONText`.

use crate::console::search::base64_encode;
use crate::number::swift_text;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Double(f64),
    String(String),
    Document(Document),
    Array(Vec<Value>),
    Binary(u8, Vec<u8>),
    Undefined,
    ObjectId(ObjectId),
    Bool(bool),
    /// Milliseconds since 1970, UTC.
    Date(i64),
    Null,
    Regex {
        pattern: String,
        options: String,
    },
    Javascript(String),
    Symbol(String),
    Int32(i32),
    /// Seconds (high) and an ordinal (low).
    Timestamp(u64),
    Int64(i64),
    Decimal128(Decimal128),
    MinKey,
    MaxKey,
}

impl Value {
    /// The type's name as `$type` and mongosh name it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Double(_) => "double",
            Value::String(_) => "string",
            Value::Document(_) => "object",
            Value::Array(_) => "array",
            Value::Binary(subtype, _) => {
                if *subtype == 4 {
                    "uuid"
                } else {
                    "binData"
                }
            }
            Value::Undefined => "undefined",
            Value::ObjectId(_) => "objectId",
            Value::Bool(_) => "bool",
            Value::Date(_) => "date",
            Value::Null => "null",
            Value::Regex { .. } => "regex",
            Value::Javascript(_) => "javascript",
            Value::Symbol(_) => "symbol",
            Value::Int32(_) => "int",
            Value::Timestamp(_) => "timestamp",
            Value::Int64(_) => "long",
            Value::Decimal128(_) => "decimal",
            Value::MinKey => "minKey",
            Value::MaxKey => "maxKey",
        }
    }

    /// A number, whatever its width.
    pub fn int(&self) -> Option<i64> {
        match self {
            Value::Int32(n) => Some(i64::from(*n)),
            Value::Int64(n) => Some(*n),
            Value::Double(d) if d.is_finite() && *d == d.round() && d.abs() < 9e15 => {
                Some(*d as i64)
            }
            _ => None,
        }
    }

    pub fn bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Int32(_) | Value::Int64(_) | Value::Double(_) => self.int().map(|it| it != 0),
            _ => None,
        }
    }

    /// The value as the console would take it back.
    pub fn shell(&self) -> String {
        shell(self)
    }

    /// For a cell of the grid: a string as itself, a date as its ISO time,
    /// anything else as `shell`; `None` for a null.
    pub fn cell(&self) -> Option<String> {
        match self {
            Value::Null | Value::Undefined => None,
            Value::String(s) | Value::Symbol(s) => Some(s.clone()),
            Value::Date(ms) => Some(iso(*ms)),
            _ => Some(shell(self)),
        }
    }
}

/// Twelve bytes: a time, a random value, a counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjectId(pub [u8; 12]);

impl ObjectId {
    pub fn from_hex(hex: &str) -> Option<ObjectId> {
        if hex.chars().count() != 24 {
            return None;
        }
        let chars: Vec<char> = hex.chars().collect();
        let mut out = [0u8; 12];
        for (at, pair) in chars.chunks(2).enumerate() {
            let text: String = pair.iter().collect();
            out[at] = u8::from_str_radix(&text, 16).ok()?;
        }
        Some(ObjectId(out))
    }

    pub fn hex(&self) -> String {
        self.0.iter().map(|it| format!("{it:02x}")).collect()
    }
}

/// IEEE 754-2008's decimal128, BID encoded as BSON has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decimal128 {
    pub high: u64,
    pub low: u64,
}

const BIAS: i64 = 6176;

impl Decimal128 {
    /// "1.50", "-0.001", "1E+3", "NaN", "Infinity"; `None` when it isn't one
    /// or needs more than 34 digits.
    pub fn parse(text: &str) -> Option<Decimal128> {
        let mut s: &str = text.trim_matches(|c| {
            matches!(
                c,
                '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                    ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
            )
        });
        let mut negative = false;
        if let Some(first) = s.chars().next()
            && (first == '-' || first == '+')
        {
            negative = first == '-';
            s = &s[1..];
        }
        let lower = s.to_lowercase();
        if lower == "nan" {
            return Some(Decimal128 { high: 0x7C00_0000_0000_0000, low: 0 });
        }
        if lower == "inf" || lower == "infinity" {
            return Some(Decimal128 {
                high: if negative { 0xF800_0000_0000_0000 } else { 0x7800_0000_0000_0000 },
                low: 0,
            });
        }
        let mut digits = String::new();
        let mut exponent: i64 = 0;
        let mut seen_point = false;
        let mut rest = s;
        for (at, c) in s.char_indices() {
            if c.is_numeric() {
                digits.push(c);
                if seen_point {
                    exponent -= 1;
                }
            } else if c == '.' {
                if seen_point {
                    return None;
                }
                seen_point = true;
            } else {
                rest = &s[at..];
                break;
            }
            rest = &s[at + c.len_utf8()..];
        }
        if !rest.is_empty() {
            let after = rest.strip_prefix(['e', 'E'])?;
            exponent += after.parse::<i64>().ok()?;
        }
        if digits.is_empty() || !digits.is_ascii() {
            return None;
        }
        let trimmed = digits.trim_start_matches('0');
        let digits = if trimmed.is_empty() { "0" } else { trimmed };
        if digits.len() > 34 || exponent + BIAS < 0 || exponent + BIAS > 12287 {
            return None;
        }
        let coefficient: u128 =
            digits.bytes().fold(0u128, |sum, it| sum * 10 + u128::from(it - b'0'));
        let mut high = (coefficient >> 64) as u64;
        let low = coefficient as u64;
        high |= ((exponent + BIAS) as u64) << 49;
        if negative {
            high |= 1 << 63;
        }
        Some(Decimal128 { high, low })
    }

    pub fn text(&self) -> String {
        let sign = if self.high >> 63 == 1 { "-" } else { "" };
        let combination = (self.high >> 58) & 0x1F;
        if combination == 0x1F {
            return "NaN".into();
        }
        if combination == 0x1E {
            return format!("{sign}Infinity");
        }
        if (self.high >> 61) & 0x3 == 0x3 {
            let exponent = ((self.high >> 47) & 0x3FFF) as i64 - BIAS;
            return format!(
                "{sign}{}",
                if exponent == 0 {
                    "0".into()
                } else {
                    format!("0E{}{exponent}", if exponent >= 0 { "+" } else { "" })
                }
            );
        }
        let exponent = ((self.high >> 49) & 0x3FFF) as i64 - BIAS;
        let coefficient = (u128::from(self.high & 0x1_FFFF_FFFF_FFFF) << 64) | u128::from(self.low);
        let digits = coefficient.to_string();
        let count = digits.len() as i64;
        let adjusted = exponent + count - 1;
        if exponent <= 0 && adjusted >= -6 {
            if exponent == 0 {
                return format!("{sign}{digits}");
            }
            let places = (-exponent) as usize;
            if digits.len() > places {
                let point = digits.len() - places;
                return format!("{sign}{}.{}", &digits[..point], &digits[point..]);
            }
            return format!("{sign}0.{}{digits}", "0".repeat(places - digits.len()));
        }
        let mut out = digits[..1].to_string();
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        format!("{sign}{out}E{}{adjusted}", if adjusted >= 0 { "+" } else { "" })
    }
}

/// A document: its fields in the order they were written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub fields: Vec<(String, Value)>,
}

impl Document {
    pub fn new(fields: Vec<(String, Value)>) -> Document {
        Document { fields }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.fields.iter().find(|it| it.0 == key).map(|it| &it.1)
    }

    pub fn keys(&self) -> Vec<&str> {
        self.fields.iter().map(|it| it.0.as_str()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// Sets it in its place, adds it at the end, or takes it out (`None`).
    pub fn set(&mut self, key: &str, value: Option<Value>) {
        match (self.fields.iter().position(|it| it.0 == key), value) {
            (Some(at), Some(value)) => self.fields[at].1 = value,
            (Some(at), None) => {
                self.fields.remove(at);
            }
            (None, Some(value)) => self.fields.push((key.to_string(), value)),
            (None, None) => {}
        }
    }

    pub fn encoded(&self) -> Vec<u8> {
        let mut out = Vec::new();
        write_document(self, &mut out);
        out
    }

    pub fn decode(data: &[u8]) -> Result<Document, DecodeError> {
        Reader { bytes: data, at: 0 }.document()
    }
}

/// Why bytes aren't BSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError(pub String);

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DecodeError {}

fn write_document(document: &Document, out: &mut Vec<u8>) {
    let start = out.len();
    out.extend_from_slice(&[0, 0, 0, 0]);
    for (key, value) in &document.fields {
        write_value(key, value, out);
    }
    out.push(0);
    let length = (out.len() - start) as u32;
    out[start..start + 4].copy_from_slice(&length.to_le_bytes());
}

/// A key or a regex can't hold a NUL: it would end it.
fn cstring(text: &str, out: &mut Vec<u8>) {
    out.extend(text.bytes().filter(|it| *it != 0));
    out.push(0);
}

fn string(text: &str, out: &mut Vec<u8>) {
    out.extend_from_slice(&((text.len() + 1) as u32).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
    out.push(0);
}

fn write_value(key: &str, value: &Value, out: &mut Vec<u8>) {
    let head = |kind: u8, out: &mut Vec<u8>| {
        out.push(kind);
        cstring(key, out);
    };
    match value {
        Value::Double(d) => {
            head(0x01, out);
            out.extend_from_slice(&d.to_bits().to_le_bytes());
        }
        Value::String(s) => {
            head(0x02, out);
            string(s, out);
        }
        Value::Document(d) => {
            head(0x03, out);
            write_document(d, out);
        }
        Value::Array(items) => {
            head(0x04, out);
            let document = Document::new(
                items.iter().enumerate().map(|(at, it)| (at.to_string(), it.clone())).collect(),
            );
            write_document(&document, out);
        }
        Value::Binary(subtype, data) => {
            head(0x05, out);
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.push(*subtype);
            out.extend_from_slice(data);
        }
        Value::Undefined => head(0x06, out),
        Value::ObjectId(id) => {
            head(0x07, out);
            out.extend_from_slice(&id.0);
        }
        Value::Bool(b) => {
            head(0x08, out);
            out.push(u8::from(*b));
        }
        Value::Date(ms) => {
            head(0x09, out);
            out.extend_from_slice(&ms.to_le_bytes());
        }
        Value::Null => head(0x0A, out),
        Value::Regex { pattern, options } => {
            head(0x0B, out);
            cstring(pattern, out);
            // Its flags in alphabetical order, as the spec asks.
            let mut flags: Vec<char> = options.chars().collect();
            flags.sort();
            cstring(&flags.into_iter().collect::<String>(), out);
        }
        Value::Javascript(code) => {
            head(0x0D, out);
            string(code, out);
        }
        Value::Symbol(s) => {
            head(0x0E, out);
            string(s, out);
        }
        Value::Int32(n) => {
            head(0x10, out);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Timestamp(t) => {
            head(0x11, out);
            out.extend_from_slice(&t.to_le_bytes());
        }
        Value::Int64(n) => {
            head(0x12, out);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Decimal128(d) => {
            head(0x13, out);
            out.extend_from_slice(&d.low.to_le_bytes());
            out.extend_from_slice(&d.high.to_le_bytes());
        }
        Value::MinKey => head(0xFF, out),
        Value::MaxKey => head(0x7F, out),
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

fn early() -> DecodeError {
    DecodeError("BSON ends early".into())
}

impl Reader<'_> {
    fn take(&mut self, count: i64) -> Result<&[u8], DecodeError> {
        let count = usize::try_from(count).map_err(|_| early())?;
        if self.at + count > self.bytes.len() {
            return Err(early());
        }
        let slice = &self.bytes[self.at..self.at + count];
        self.at += count;
        Ok(slice)
    }

    fn u64(&mut self) -> Result<u64, DecodeError> {
        let slice = self.take(8)?;
        Ok(u64::from_le_bytes(slice.try_into().map_err(|_| early())?))
    }

    fn i32(&mut self) -> Result<i32, DecodeError> {
        let slice = self.take(4)?;
        Ok(i32::from_le_bytes(slice.try_into().map_err(|_| early())?))
    }

    fn byte(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    fn cstring(&mut self) -> Result<String, DecodeError> {
        let end = self.bytes[self.at.min(self.bytes.len())..]
            .iter()
            .position(|it| *it == 0)
            .ok_or(DecodeError("a name with no end".into()))?
            + self.at;
        let text = String::from_utf8_lossy(&self.bytes[self.at..end]).into_owned();
        self.at = end + 1;
        Ok(text)
    }

    fn string(&mut self) -> Result<String, DecodeError> {
        let length = self.i32()?;
        if length < 1 {
            return Err(DecodeError(format!("a string of length {length}")));
        }
        let slice = self.take(i64::from(length))?;
        Ok(String::from_utf8_lossy(&slice[..slice.len() - 1]).into_owned())
    }

    fn document(&mut self) -> Result<Document, DecodeError> {
        let start = self.at;
        let length = self.i32()?;
        if length < 5 || start + length as usize > self.bytes.len() {
            return Err(DecodeError(format!("a document of length {length}")));
        }
        let end = start + length as usize - 1;
        let mut document = Document::default();
        while self.at < end {
            let kind = self.byte()?;
            let key = self.cstring()?;
            let value = self.value(kind)?;
            document.fields.push((key, value));
        }
        if self.at != end || self.bytes[end] != 0 {
            return Err(DecodeError("a document that doesn't end where it says".into()));
        }
        self.at = end + 1;
        Ok(document)
    }

    fn object_id(&mut self) -> Result<ObjectId, DecodeError> {
        let slice = self.take(12)?;
        Ok(ObjectId(slice.try_into().map_err(|_| early())?))
    }

    fn value(&mut self, kind: u8) -> Result<Value, DecodeError> {
        Ok(match kind {
            0x01 => Value::Double(f64::from_bits(self.u64()?)),
            0x02 => Value::String(self.string()?),
            0x03 => Value::Document(self.document()?),
            0x04 => Value::Array(self.document()?.fields.into_iter().map(|it| it.1).collect()),
            0x05 => {
                let length = self.i32()?;
                let subtype = self.byte()?;
                let mut data = self.take(i64::from(length))?.to_vec();
                // The old binary subtype carries its length twice.
                if subtype == 0x02 && data.len() >= 4 {
                    data.drain(..4);
                }
                Value::Binary(subtype, data)
            }
            0x06 => Value::Undefined,
            0x07 => Value::ObjectId(self.object_id()?),
            0x08 => Value::Bool(self.byte()? != 0),
            0x09 => Value::Date(self.u64()? as i64),
            0x0A => Value::Null,
            0x0B => Value::Regex { pattern: self.cstring()?, options: self.cstring()? },
            0x0C => {
                let name = self.string()?;
                let id = self.object_id()?;
                Value::String(format!("DBPointer({name}, {})", id.hex()))
            }
            0x0D => Value::Javascript(self.string()?),
            0x0E => Value::Symbol(self.string()?),
            0x0F => {
                self.i32()?;
                let code = self.string()?;
                self.document()?;
                Value::Javascript(code)
            }
            0x10 => Value::Int32(self.i32()?),
            0x11 => Value::Timestamp(self.u64()?),
            0x12 => Value::Int64(self.u64()? as i64),
            0x13 => {
                let low = self.u64()?;
                Value::Decimal128(Decimal128 { high: self.u64()?, low })
            }
            0xFF => Value::MinKey,
            0x7F => Value::MaxKey,
            _ => return Err(DecodeError(format!("an unknown BSON type 0x{kind:02x}"))),
        })
    }
}

// MARK: Said as mongosh says it

/// Milliseconds since 1970 as ISO 8601, to the millisecond, in UTC.
pub fn iso(ms: i64) -> String {
    let seconds = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    match jiff::Timestamp::from_second(seconds) {
        Ok(time) => format!(
            "{}.{millis:03}Z",
            time.to_zoned_datetime(jiff::tz::TimeZone::UTC).strftime("%Y-%m-%dT%H:%M:%S")
        ),
        Err(_) => ms.to_string(),
    }
}

pub fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn number(d: f64) -> String {
    if d.is_nan() {
        return "NaN".into();
    }
    if d.is_infinite() {
        return if d > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    swift_text(d)
}

pub fn shell(value: &Value) -> String {
    match value {
        Value::Double(d) => number(*d),
        Value::String(s) | Value::Symbol(s) => quoted(s),
        Value::Document(d) => {
            if d.is_empty() {
                return "{}".into();
            }
            format!(
                "{{ {} }}",
                d.fields
                    .iter()
                    .map(|(key, value)| format!("{}: {}", quoted(key), shell(value)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
        Value::Array(items) => {
            format!("[{}]", items.iter().map(shell).collect::<Vec<_>>().join(", "))
        }
        Value::Binary(subtype, data) => {
            if *subtype == 4 && data.len() == 16 {
                format!("UUID(\"{}\")", uuid(data))
            } else {
                format!("BinData({subtype}, \"{}\")", base64_encode(data))
            }
        }
        Value::Undefined => "undefined".into(),
        Value::ObjectId(id) => format!("ObjectId(\"{}\")", id.hex()),
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Date(ms) => format!("ISODate(\"{}\")", iso(*ms)),
        Value::Null => "null".into(),
        Value::Regex { pattern, options } => format!("/{}/{options}", pattern.replace('/', "\\/")),
        Value::Javascript(code) => format!("Code({})", quoted(code)),
        Value::Int32(n) => n.to_string(),
        Value::Timestamp(t) => format!("Timestamp({{ t: {}, i: {} }})", t >> 32, t & 0xFFFF_FFFF),
        Value::Int64(n) => format!("NumberLong(\"{n}\")"),
        Value::Decimal128(d) => format!("NumberDecimal(\"{}\")", d.text()),
        Value::MinKey => "MinKey()".into(),
        Value::MaxKey => "MaxKey()".into(),
    }
}

pub fn uuid(data: &[u8]) -> String {
    let hex: String = data.iter().map(|it| format!("{it:02x}")).collect();
    [0..8, 8..12, 12..16, 16..20, 20..32]
        .iter()
        .map(|range| hex.get(range.clone()).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("-")
}
