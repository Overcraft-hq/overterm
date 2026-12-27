//! A decoded value as JSON (Swift's `KafkaJSON`), its keys in the schema's
//! order, written compactly as the Swift app writes it; what every decoder
//! of a record's bytes stops at, and the limits they keep. Pure.

use base64::Engine as _;

/// A value read against its schema.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// As it is written: an integer's digits, a float's shortest form.
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// Compact: no spaces, keys in their order.
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Json::Number(value) => out.push_str(value),
            Json::String(value) => quote(value, out),
            Json::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Json::Object(pairs) => {
                out.push('{');
                for (i, (key, value)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    quote(key, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }

    /// A float as JSON has it: NaN and the infinities as strings, a whole
    /// number under 10¹⁵ as its digits, anything else as Swift prints a
    /// `Double`.
    pub fn float(value: f64) -> Json {
        if !value.is_finite() {
            let said = if value.is_nan() {
                "NaN"
            } else if value > 0.0 {
                "Infinity"
            } else {
                "-Infinity"
            };
            return Json::String(said.into());
        }
        if value == value.round() && value.abs() < 1e15 {
            // Whole and well within i64: exact.
            #[allow(clippy::cast_possible_truncation)]
            return Json::Number((value as i64).to_string());
        }
        Json::Number(swift_double(value))
    }

    /// Bytes as base64, padded.
    pub fn bytes(bytes: &[u8]) -> Json {
        Json::String(base64::engine::general_purpose::STANDARD.encode(bytes))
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
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A finite `Double` as Swift's `description` writes it: the shortest digits
/// that read back the same; fixed (`.0` when whole) from 10⁻⁴ up to 2⁵³,
/// else `1.5e+16`, `1e-05` — the exponent signed, two digits at least.
pub fn swift_double(value: f64) -> String {
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if exponent >= -4 && value.abs() <= 9_007_199_254_740_992.0 {
        let fixed = format!("{value}");
        return if fixed.contains('.') { fixed } else { format!("{fixed}.0") };
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}e{sign}{:02}", exponent.unsigned_abs())
}

/// What a decoder over untrusted bytes stops at, said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure(pub String);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Failure {}

pub(crate) fn fail<T>(message: impl Into<String>) -> Result<T, Failure> {
    Err(Failure(message.into()))
}

/// Nested records, arrays, maps, messages.
pub const DEPTH: usize = 64;
/// Items across a whole value (array elements, map entries, fields).
pub const ITEMS: usize = 100_000;
/// A schema's text.
pub const SCHEMA_TEXT: usize = 1 << 20;
/// Named types, fields, symbols across a schema.
pub const SCHEMA_PARTS: usize = 20_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_as_swift_prints_them() {
        // Swift 6.4's `print` of each, recorded.
        let cases = [
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (9_007_199_254_740_992.0, "9007199254740992.0"),
            (9_007_199_254_740_994.0, "9.007199254740994e+15"),
            (18_014_398_509_481_984.0, "1.8014398509481984e+16"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (0.1, "0.1"),
            (1.5, "1.5"),
            (123_456.789, "123456.789"),
            (1e-7, "1e-07"),
            (-2.5e-5, "-2.5e-05"),
            (1e300, "1e+300"),
            (5e-324, "5e-324"),
            (f64::from(0.1f32), "0.10000000149011612"),
            (1.797_693_134_862_315_7e308, "1.7976931348623157e+308"),
            (12_345_678_901_234_567_890.0, "1.2345678901234567e+19"),
            (0.000123, "0.000123"),
        ];
        for (value, swift) in cases {
            assert_eq!(swift_double(value), swift, "{value}");
        }
        assert_eq!(Json::float(2.5).text(), "2.5");
        assert_eq!(Json::float(-0.0).text(), "0");
        assert_eq!(Json::float(42.0).text(), "42");
        assert_eq!(Json::float(f64::NAN).text(), "\"NaN\"");
        assert_eq!(Json::float(f64::NEG_INFINITY).text(), "\"-Infinity\"");
    }

    #[test]
    fn text_escapes_as_swift_does() {
        let value = Json::Object(vec![
            ("a\"b".into(), Json::String("x\\y\n\r\t\u{1}é".into())),
            ("n".into(), Json::Array(vec![Json::Null, Json::Bool(true), Json::Number("3".into())])),
        ]);
        assert_eq!(value.text(), r#"{"a\"b":"x\\y\n\r\t\u0001é","n":[null,true,3]}"#);
        assert_eq!(Json::bytes(&[0, 1, 2, 255]).text(), "\"AAEC/w==\"");
    }
}
