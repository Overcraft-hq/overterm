//! Avro, as Confluent's serializer writes it after the five-byte header
//! (Swift's `KafkaAvro`): the schema the registry holds — its JSON — and the
//! binary encoding read against it; no reader schema, no resolution. Every
//! count, nesting and the schema's own size bounded: a topic's bytes are
//! anybody's. Pure.
//!
//! Written here rather than taken from `apache-avro`: the value has to come
//! out as the Swift app shows it — fields in the schema's order, logical
//! types as its dates and decimals, floats as Swift prints them — and
//! decoding a value is a few hundred lines with every bound in sight.

use std::collections::HashMap;

use serde_json::Value;

use super::json::{DEPTH, Failure, ITEMS, Json, SCHEMA_PARTS, SCHEMA_TEXT, fail};

#[derive(Clone, Debug, PartialEq)]
pub enum Schema {
    Null,
    Boolean,
    Int,
    Long,
    Float,
    Double,
    Bytes,
    String,
    Record {
        name: String,
        fields: Vec<Field>,
    },
    Enumeration {
        name: String,
        symbols: Vec<String>,
    },
    Array(Box<Schema>),
    Map(Box<Schema>),
    Union(Vec<Schema>),
    Fixed {
        name: String,
        size: usize,
    },
    /// A named type, by its full name: records may hold themselves.
    Named(String),
    /// A logical type over its base: date, timestamp-millis, decimal…
    Logical {
        logical: String,
        base: Box<Schema>,
        scale: i64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub schema: Schema,
}

/// A schema and the named types it (and what it references) defines.
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    pub root: Schema,
    pub named: HashMap<String, Schema>,
}

/// The schema's JSON; `references`, the texts of the schemas it names types
/// from (the registry's references), parsed first.
pub fn parse(text: &str, references: &[String]) -> Result<Parsed, Failure> {
    let mut parser = Parser::default();
    for reference in references {
        parser.parse(reference)?;
    }
    let root = parser.parse(text)?;
    Ok(Parsed { root, named: parser.named })
}

#[derive(Default)]
struct Parser {
    named: HashMap<String, Schema>,
    parts: usize,
}

fn full_name(name: &str, namespace: &str) -> String {
    if name.contains('.') || namespace.is_empty() {
        name.to_string()
    } else {
        format!("{namespace}.{name}")
    }
}

/// A JSON number that is a whole one.
fn whole(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| {
        let float = value.as_f64()?;
        #[allow(clippy::cast_possible_truncation)]
        (float.fract() == 0.0 && float.abs() < 9e15).then_some(float as i64)
    })
}

impl Parser {
    fn parse(&mut self, text: &str) -> Result<Schema, Failure> {
        if text.len() > SCHEMA_TEXT {
            return fail("the schema is over 1 MB");
        }
        let Ok(json) = serde_json::from_str::<Value>(text) else {
            return fail("the Avro schema isn't JSON");
        };
        self.schema(&json, "", 0)
    }

    fn count(&mut self) -> Result<(), Failure> {
        self.parts += 1;
        if self.parts > SCHEMA_PARTS {
            return fail("the Avro schema has too many parts");
        }
        Ok(())
    }

    fn schema(&mut self, json: &Value, namespace: &str, depth: usize) -> Result<Schema, Failure> {
        if depth >= DEPTH {
            return fail("the Avro schema nests too deep");
        }
        self.count()?;
        let object = match json {
            Value::String(name) => return self.reference(name, namespace),
            Value::Array(union) => {
                let mut branches = Vec::with_capacity(union.len());
                for branch in union {
                    branches.push(self.schema(branch, namespace, depth + 1)?);
                }
                return Ok(Schema::Union(branches));
            }
            Value::Object(object) => object,
            _ => return fail("an Avro type is neither a name, a list nor an object"),
        };
        let kind = match object.get("type") {
            Some(Value::String(kind)) => kind.as_str(),
            // {"type": {"type": "string"}} and {"type": ["null", …]}: the inner one.
            Some(inner) => return self.schema(inner, namespace, depth + 1),
            None => return fail("an Avro type has no \"type\""),
        };
        let own_namespace = || object.get("namespace").and_then(Value::as_str);
        let base = match kind {
            "record" | "error" => {
                let Some(name) = object.get("name").and_then(Value::as_str) else {
                    return fail("a record has no name");
                };
                let full = full_name(name, own_namespace().unwrap_or(namespace));
                let inner = full.rsplit_once('.').map(|it| it.0.to_string()).unwrap_or_default();
                // Its name first: a field may be the record itself.
                self.named.insert(
                    full.clone(),
                    Schema::Record { name: full.clone(), fields: Vec::new() },
                );
                let Some(Value::Array(fields)) = object.get("fields") else {
                    return fail(format!("record {name} has no fields"));
                };
                let mut out = Vec::with_capacity(fields.len());
                for field in fields {
                    let Value::Object(field) = field else {
                        return fail(format!("record {name} has no fields"));
                    };
                    let (Some(field_name), Some(field_type)) =
                        (field.get("name").and_then(Value::as_str), field.get("type"))
                    else {
                        return fail(format!("a field of {name} has no name or type"));
                    };
                    self.count()?;
                    let schema = self.schema(field_type, &inner, depth + 1)?;
                    out.push(Field { name: field_name.to_string(), schema });
                }
                let record = Schema::Record { name: full.clone(), fields: out };
                self.named.insert(full, record.clone());
                return Ok(record);
            }
            "enum" => {
                let name = object.get("name").and_then(Value::as_str);
                let symbols: Option<Vec<String>> = match object.get("symbols") {
                    Some(Value::Array(list)) => {
                        list.iter().map(|it| it.as_str().map(str::to_owned)).collect()
                    }
                    _ => None,
                };
                let (Some(name), Some(symbols)) = (name, symbols) else {
                    return fail("an enum has no name or symbols");
                };
                self.parts += symbols.len();
                let full = full_name(name, own_namespace().unwrap_or(namespace));
                let made = Schema::Enumeration { name: full.clone(), symbols };
                self.named.insert(full, made.clone());
                return Ok(made);
            }
            "array" => {
                let Some(items) = object.get("items") else {
                    return fail("an array has no items");
                };
                Schema::Array(Box::new(self.schema(items, namespace, depth + 1)?))
            }
            "map" => {
                let Some(values) = object.get("values") else {
                    return fail("a map has no values");
                };
                Schema::Map(Box::new(self.schema(values, namespace, depth + 1)?))
            }
            "fixed" => {
                let name = object.get("name").and_then(Value::as_str);
                let size = whole(object.get("size")).filter(|it| (0..=1 << 20).contains(it));
                let (Some(name), Some(size)) = (name, size) else {
                    return fail("a fixed has no name or size");
                };
                let full = full_name(name, own_namespace().unwrap_or(namespace));
                let made =
                    Schema::Fixed { name: full.clone(), size: usize::try_from(size).unwrap_or(0) };
                self.named.insert(full, made.clone());
                made
            }
            other => self.reference(other, namespace)?,
        };
        if let Some(logical) = object.get("logicalType").and_then(Value::as_str) {
            let scale = whole(object.get("scale")).unwrap_or(0);
            return Ok(Schema::Logical {
                logical: logical.to_string(),
                base: Box::new(base),
                scale,
            });
        }
        Ok(base)
    }

    fn reference(&self, name: &str, namespace: &str) -> Result<Schema, Failure> {
        Ok(match name {
            "null" => Schema::Null,
            "boolean" => Schema::Boolean,
            "int" => Schema::Int,
            "long" => Schema::Long,
            "float" => Schema::Float,
            "double" => Schema::Double,
            "bytes" => Schema::Bytes,
            "string" => Schema::String,
            _ => {
                let full = full_name(name, namespace);
                if self.named.contains_key(&full) {
                    Schema::Named(full)
                } else if self.named.contains_key(name) {
                    Schema::Named(name.to_string())
                } else {
                    return fail(format!("the Avro schema names {name}, which it doesn't define"));
                }
            }
        })
    }
}

/// The binary encoding of one datum of `schema`, as JSON. Every byte must be
/// read: what is left over says the schema isn't the writer's.
pub fn decode(bytes: &[u8], schema: &Parsed) -> Result<Json, Failure> {
    let mut reader = Reader { bytes, named: &schema.named, at: 0, items: 0 };
    let value = reader.value(&schema.root, 0)?;
    if reader.at != bytes.len() {
        return fail(format!(
            "{} bytes are left after the value — it wasn't written with this schema",
            bytes.len() - reader.at
        ));
    }
    Ok(value)
}

struct Reader<'a> {
    bytes: &'a [u8],
    named: &'a HashMap<String, Schema>,
    at: usize,
    items: usize,
}

fn utf8(raw: &[u8], what: &str) -> Result<String, Failure> {
    std::str::from_utf8(raw).map(str::to_owned).map_err(|_| Failure(format!("{what} isn't UTF-8")))
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, Failure> {
        let Some(&b) = self.bytes.get(self.at) else { return fail("the value ends early") };
        self.at += 1;
        Ok(b)
    }

    fn take(&mut self, count: i64) -> Result<&[u8], Failure> {
        let left = self.bytes.len() - self.at;
        let Some(count) = usize::try_from(count).ok().filter(|it| *it <= left) else {
            return fail("the value ends early");
        };
        let taken = &self.bytes[self.at..self.at + count];
        self.at += count;
        Ok(taken)
    }

    fn long(&mut self) -> Result<i64, Failure> {
        let mut raw: u64 = 0;
        let mut shift = 0u32;
        loop {
            let b = self.byte()?;
            if shift >= 64 {
                return fail("a number is longer than 10 bytes");
            }
            raw |= u64::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
        }
        Ok(((raw >> 1) ^ 0u64.wrapping_sub(raw & 1)).cast_signed())
    }

    fn count(&mut self) -> Result<(), Failure> {
        self.items += 1;
        if self.items > ITEMS {
            return fail(format!("the value has over {ITEMS} items"));
        }
        Ok(())
    }

    fn value(&mut self, schema: &Schema, depth: usize) -> Result<Json, Failure> {
        if depth >= DEPTH {
            return fail("the value nests too deep");
        }
        Ok(match schema {
            Schema::Null => Json::Null,
            Schema::Boolean => {
                let b = self.byte()?;
                if b > 1 {
                    return fail(format!("a boolean is {b}"));
                }
                Json::Bool(b == 1)
            }
            Schema::Int => {
                let n = self.long()?;
                if i32::try_from(n).is_err() {
                    return fail("an int is out of range");
                }
                Json::Number(n.to_string())
            }
            Schema::Long => Json::Number(self.long()?.to_string()),
            Schema::Float => {
                let raw = self.take(4)?;
                let bits = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
                Json::float(f64::from(f32::from_bits(bits)))
            }
            Schema::Double => {
                let raw = self.take(8)?;
                let mut le = [0u8; 8];
                le.copy_from_slice(raw);
                Json::float(f64::from_bits(u64::from_le_bytes(le)))
            }
            Schema::Bytes => {
                let size = self.long()?;
                Json::bytes(self.take(size)?)
            }
            Schema::String => {
                let size = self.long()?;
                Json::String(utf8(self.take(size)?, "a string")?)
            }
            Schema::Record { fields, .. } => {
                let mut out = Vec::with_capacity(fields.len());
                for field in fields {
                    self.count()?;
                    out.push((field.name.clone(), self.value(&field.schema, depth + 1)?));
                }
                Json::Object(out)
            }
            Schema::Enumeration { name, symbols } => {
                let index = self.long()?;
                match usize::try_from(index).ok().and_then(|it| symbols.get(it)) {
                    Some(symbol) => Json::String(symbol.clone()),
                    None => return fail(format!("enum {name} has no symbol {index}")),
                }
            }
            Schema::Array(items) => {
                let mut out = Vec::new();
                self.blocks(|reader| {
                    out.push(reader.value(items, depth + 1)?);
                    Ok(())
                })?;
                Json::Array(out)
            }
            Schema::Map(values) => {
                let mut out = Vec::new();
                self.blocks(|reader| {
                    let size = reader.long()?;
                    let key = utf8(reader.take(size)?, "a map key")?;
                    out.push((key, reader.value(values, depth + 1)?));
                    Ok(())
                })?;
                Json::Object(out)
            }
            Schema::Union(branches) => {
                let index = self.long()?;
                let Some(branch) = usize::try_from(index).ok().and_then(|it| branches.get(it))
                else {
                    return fail(format!("a union has no branch {index}"));
                };
                self.value(branch, depth + 1)?
            }
            Schema::Fixed { size, .. } => Json::bytes(self.take(*size as i64)?),
            Schema::Named(name) => {
                let named = self.named;
                let Some(resolved) = named.get(name) else {
                    return fail(format!("the schema names {name}, which it doesn't define"));
                };
                self.value(resolved, depth + 1)?
            }
            Schema::Logical { logical, base, scale } => {
                let plain = self.value(base, depth + 1)?;
                logical_value(logical, plain, *scale)
            }
        })
    }

    /// Arrays and maps: blocks of a count (negative: its size follows),
    /// until a count of 0.
    fn blocks(
        &mut self,
        mut item: impl FnMut(&mut Self) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        loop {
            let mut n = self.long()?;
            if n == 0 {
                return Ok(());
            }
            if n < 0 {
                n = if n == i64::MIN { i64::MAX } else { -n };
                self.long()?;
            }
            if n > ITEMS as i64 {
                return fail(format!("a block claims {n} items"));
            }
            for _ in 0..n {
                self.count()?;
                item(self)?;
            }
        }
    }
}

fn logical_value(logical: &str, plain: Json, scale: i64) -> Json {
    match (logical, &plain) {
        ("date", Json::Number(days)) => match days.parse::<i64>() {
            Ok(days) => Json::String(date(days)),
            Err(_) => plain,
        },
        ("timestamp-millis" | "local-timestamp-millis", Json::Number(ms)) => {
            match ms.parse::<i64>() {
                Ok(ms) => Json::String(stamp(ms, 3)),
                Err(_) => plain,
            }
        }
        ("timestamp-micros" | "local-timestamp-micros", Json::Number(us)) => {
            match us.parse::<i64>() {
                // To the millisecond, rounded, as Foundation's dates hold them.
                #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
                Ok(us) => Json::String(stamp((us as f64 / 1000.0).round() as i64, 6)),
                Err(_) => plain,
            }
        }
        ("decimal", Json::String(encoded)) => {
            use base64::Engine as _;
            match base64::engine::general_purpose::STANDARD.decode(encoded) {
                Ok(raw) if raw.len() <= 64 => Json::Number(decimal(&raw, scale)),
                _ => plain,
            }
        }
        _ => plain,
    }
}

/// The first day of the Gregorian calendar, in days since 1970: before it,
/// dates are Julian — as Foundation's `DateFormatter` (ICU's calendar) writes them.
const GREGORIAN_START: i64 = -141_427;

/// A day since 1970 as year, month, day — Julian before 1582-10-15.
fn civil(days: i64) -> (i64, i64, i64) {
    if days < GREGORIAN_START {
        let c = days + 2_440_588 + 32_082;
        let d = (4 * c + 3).div_euclid(1461);
        let e = c - (1461 * d).div_euclid(4);
        let m = (5 * e + 2).div_euclid(153);
        let day = e - (153 * m + 2).div_euclid(5) + 1;
        let month = m + 3 - 12 * m.div_euclid(10);
        return (d - 4800 + m.div_euclid(10), month, day);
    }
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

fn ymd(days: i64) -> String {
    let (year, month, day) = civil(days);
    // `yyyy` is the year of its era.
    let year = if year <= 0 { 1 - year } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

/// `date`: `yyyy-MM-dd` in UTC.
fn date(days: i64) -> String {
    ymd(days)
}

/// A time in milliseconds as `yyyy-MM-dd'T'HH:mm:ss.SSS'Z'`, the fraction
/// `digits` long (past three, zeros).
fn stamp(ms: i64, digits: usize) -> String {
    let days = ms.div_euclid(86_400_000);
    let of_day = ms.rem_euclid(86_400_000);
    let (h, m, s, f) =
        (of_day / 3_600_000, of_day / 60_000 % 60, of_day / 1000 % 60, of_day % 1000);
    format!("{}T{h:02}:{m:02}:{s:02}.{f:03}{}Z", ymd(days), "0".repeat(digits - 3))
}

/// A decimal's two's-complement big-endian unscaled value, with its scale.
pub fn decimal(raw: &[u8], scale: i64) -> String {
    if raw.is_empty() {
        return "0".into();
    }
    let negative = raw[0] & 0x80 != 0;
    let mut number = raw.to_vec();
    if negative {
        // Two's complement: invert and add one.
        for b in &mut number {
            *b = !*b;
        }
        for b in number.iter_mut().rev() {
            let (sum, carry) = b.overflowing_add(1);
            *b = sum;
            if !carry {
                break;
            }
        }
    }
    // Base-256 digits divided by ten, one decimal digit at a time.
    let mut digits: Vec<u8> = Vec::new();
    while number.iter().any(|it| *it != 0) {
        let mut remainder = 0u32;
        for b in &mut number {
            let current = remainder << 8 | u32::from(*b);
            *b = u8::try_from(current / 10).unwrap_or(0);
            remainder = current % 10;
        }
        digits.push(u8::try_from(remainder).unwrap_or(0));
    }
    let mut text: String = if digits.is_empty() {
        "0".into()
    } else {
        digits.iter().rev().map(|d| char::from(b'0' + d)).collect()
    };
    let scale = usize::try_from(scale.clamp(0, 1000)).unwrap_or(0);
    if scale > 0 {
        if text.len() <= scale {
            text = "0".repeat(scale - text.len() + 1) + &text;
        }
        text.insert(text.len() - scale, '.');
    }
    if negative { format!("-{text}") } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_as_foundation_writes_them() {
        // Swift 6.4's `DateFormatter` (en_US_POSIX, UTC), recorded.
        for (ms, swift) in [
            (1_700_000_000_123, "2023-11-14T22:13:20.123Z"),
            (-1, "1969-12-31T23:59:59.999Z"),
            (-1001, "1969-12-31T23:59:58.999Z"),
            (0, "1970-01-01T00:00:00.000Z"),
            (253_402_300_799_999, "9999-12-31T23:59:59.999Z"),
            (-62_135_596_800_000, "0001-01-03T00:00:00.000Z"),
            (1_111_111_111_111, "2005-03-18T01:58:31.111Z"),
        ] {
            assert_eq!(stamp(ms, 3), swift, "{ms}");
        }
        for (us, swift) in [
            (1_700_000_000_123_456i64, "2023-11-14T22:13:20.123000Z"),
            (1_700_000_000_999_999, "2023-11-14T22:13:21.000000Z"),
            (-1, "1970-01-01T00:00:00.000000Z"),
            (1, "1970-01-01T00:00:00.000000Z"),
        ] {
            assert_eq!(
                logical_value("timestamp-micros", Json::Number(us.to_string()), 0),
                Json::String(swift.into())
            );
        }
        for (days, swift) in [
            (0, "1970-01-01"),
            (19_000, "2022-01-08"),
            (-1, "1969-12-31"),
            (-719_162, "0001-01-03"),
            (-719_163, "0001-01-02"),
            (2_932_896, "9999-12-31"),
            (2_932_897, "10000-01-01"),
            (-800_000, "0222-09-08"),
            (GREGORIAN_START, "1582-10-15"),
            (GREGORIAN_START - 1, "1582-10-04"),
        ] {
            assert_eq!(date(days), swift, "{days}");
        }
    }
}
