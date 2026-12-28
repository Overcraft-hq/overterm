//! Oracle's types on the wire, by number, and each cell said as text the way
//! Swift's `OracleDriver.text(_:)` says it: NUMBER, dates and intervals
//! through `OracleValueText` (`overterm_database::console::oracle`), RAW as
//! hex, BINARY_FLOAT and BINARY_DOUBLE as Swift prints them, a LOB's start
//! and size, the rest by a sentence.

use overterm_database::byte_count;
use overterm_database::console::oracle as value_text;

use crate::response::{Column, Value};

pub const VARCHAR: u8 = 1;
pub const NUMBER: u8 = 2;
pub const BINARY_INTEGER: u8 = 3;
pub const LONG: u8 = 8;
pub const ROWID: u8 = 11;
pub const DATE: u8 = 12;
pub const RAW: u8 = 23;
pub const LONG_RAW: u8 = 24;
pub const CHAR: u8 = 96;
pub const BINARY_FLOAT: u8 = 100;
pub const BINARY_DOUBLE: u8 = 101;
pub const CURSOR: u8 = 102;
pub const INT_NAMED: u8 = 109;
pub const CLOB: u8 = 112;
pub const BLOB: u8 = 113;
pub const BFILE: u8 = 114;
pub const JSON: u8 = 119;
pub const VECTOR: u8 = 127;
pub const TIMESTAMP: u8 = 180;
pub const TIMESTAMP_TZ: u8 = 181;
pub const INTERVAL_YM: u8 = 182;
pub const INTERVAL_DS: u8 = 183;
pub const UROWID: u8 = 208;
pub const TIMESTAMP_LTZ: u8 = 231;
pub const BOOLEAN: u8 = 252;

/// The national character set form.
pub const CS_NCHAR: u8 = 2;

/// A type as Oracle names it (Swift's `typeName(_:)`): `?` for one it
/// doesn't name.
pub fn type_name(column: &Column) -> String {
    let national = column.csfrm == CS_NCHAR;
    match column.ora_type {
        VARCHAR if national => "NVARCHAR2",
        VARCHAR => "VARCHAR2",
        CHAR if national => "NCHAR",
        CHAR => "CHAR",
        NUMBER | BINARY_INTEGER => "NUMBER",
        BINARY_FLOAT => "BINARY_FLOAT",
        BINARY_DOUBLE => "BINARY_DOUBLE",
        DATE => "DATE",
        TIMESTAMP => "TIMESTAMP",
        TIMESTAMP_TZ => "TIMESTAMP WITH TIME ZONE",
        TIMESTAMP_LTZ => "TIMESTAMP WITH LOCAL TIME ZONE",
        INTERVAL_DS => "INTERVAL DAY TO SECOND",
        INTERVAL_YM => "INTERVAL YEAR TO MONTH",
        RAW => "RAW",
        LONG_RAW => "LONG RAW",
        LONG if national => "?",
        LONG => "LONG",
        CLOB if national => "NCLOB",
        CLOB => "CLOB",
        BLOB => "BLOB",
        BFILE => "BFILE",
        BOOLEAN => "BOOLEAN",
        ROWID | UROWID => "ROWID",
        JSON => "JSON",
        VECTOR => "VECTOR",
        CURSOR => "REF CURSOR",
        INT_NAMED => "OBJECT",
        _ => "?",
    }
    .to_string()
}

/// Whether a column comes as a LOB's locator, read after the rows.
pub fn is_lob(column: &Column) -> bool {
    matches!(column.ora_type, CLOB | BLOB)
}

/// What the cell says until a CLOB's start is read: its kind and size.
pub fn lob_said(column: &Column, size: u64) -> String {
    match lob_kind(column) {
        "BLOB" => format!("(BLOB, {})", byte_count::binary(size as i64)),
        kind => format!("({kind}, {size} characters)"),
    }
}

pub fn lob_kind(column: &Column) -> &'static str {
    match column.ora_type {
        BLOB => "BLOB",
        _ if column.csfrm == CS_NCHAR => "NCLOB",
        _ => "CLOB",
    }
}

/// A CLOB's start, said with its size when there is more (Swift's text
/// after `readChunks`).
pub fn lob_start(column: &Column, bytes: &[u8], size: u64) -> String {
    let text = lob_text(bytes);
    let count = text.chars().count() as u64;
    if size > count { format!("{text}… ({}, {size} characters)", lob_kind(column)) } else { text }
}

/// A CLOB's bytes: UTF-16 (big-endian) from a database whose character set
/// varies in width, as AL32UTF8 does; else UTF-8 (Swift's `lobText`).
pub fn lob_text(bytes: &[u8]) -> String {
    let utf16 = bytes.len() >= 2
        && bytes.len().is_multiple_of(2)
        && bytes.iter().step_by(2).any(|b| *b == 0);
    if utf16 {
        let units: Vec<u16> =
            bytes.chunks(2).map(|pair| u16::from(pair[0]) << 8 | u16::from(pair[1])).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// A cell as text; `None` is NULL. TIMESTAMP WITH LOCAL TIME ZONE as it
/// came, in UTC — [`text_in_zone`] shows it on the session's clock.
pub fn text(column: &Column, value: &Value) -> Option<String> {
    text_in_zone(column, value, 0)
}

/// A cell as text, TIMESTAMP WITH LOCAL TIME ZONE on a session's clock
/// `zone_minutes` east of UTC: the server sends it in UTC, and SQL*Plus,
/// `TO_CHAR` and a cast show it in the session's time zone.
pub fn text_in_zone(column: &Column, value: &Value, zone_minutes: i64) -> Option<String> {
    let bytes = match value {
        Value::Null => return None,
        Value::Text(text) => return Some(text.clone()),
        Value::Lob { size, .. } => return Some(lob_said(column, *size)),
        Value::Skipped => {
            return Some(
                match column.ora_type {
                    CURSOR => "(cursor)",
                    JSON => "(JSON — JSON_SERIALIZE(… ) shows it)",
                    VECTOR => "(VECTOR — FROM_VECTOR(…) shows it)",
                    _ => "(object — its attributes by name show it)",
                }
                .to_string(),
            );
        }
        Value::Bytes(bytes) => bytes,
    };
    Some(match column.ora_type {
        NUMBER | BINARY_INTEGER => value_text::number(bytes).unwrap_or_else(|| "?".into()),
        TIMESTAMP_LTZ if zone_minutes != 0 => {
            value_text::date_time(&shifted(bytes, zone_minutes)?, false)?
        }
        DATE | TIMESTAMP | TIMESTAMP_LTZ => value_text::date_time(bytes, false)?,
        TIMESTAMP_TZ => value_text::date_time(bytes, true)?,
        INTERVAL_DS => value_text::interval(bytes, false)?,
        INTERVAL_YM => value_text::interval(bytes, true)?,
        RAW | LONG_RAW => value_text::hex(bytes),
        BINARY_FLOAT => float_text(binary_float(bytes)?),
        BINARY_DOUBLE => overterm_database::number::swift_text(binary_double(bytes)?),
        BOOLEAN => if bytes.last() == Some(&1) { "TRUE" } else { "FALSE" }.into(),
        BFILE => "(BFILE)".into(),
        VARCHAR | CHAR | LONG if column.csfrm == CS_NCHAR => {
            if !bytes.len().is_multiple_of(2) {
                return Some(format!("({}, {} bytes)", type_name(column), bytes.len()));
            }
            let units: Vec<u16> =
                bytes.chunks(2).map(|pair| u16::from(pair[0]) << 8 | u16::from(pair[1])).collect();
            String::from_utf16_lossy(&units)
        }
        VARCHAR | CHAR | LONG | ROWID | UROWID => String::from_utf8_lossy(bytes).into_owned(),
        _ => format!("({}, {} bytes)", type_name(column), bytes.len()),
    })
}

/// `+03:00`, `-05:30` (what sign-in sets the session's time zone to) as
/// minutes east of UTC; anything else 0.
pub fn zone_minutes(zone: &str) -> i64 {
    let sign = match zone.chars().next() {
        Some('+') => 1,
        Some('-') => -1,
        _ => return 0,
    };
    let Some((hours, minutes)) = zone[1..].split_once(':') else { return 0 };
    match (hours.parse::<i64>(), minutes.parse::<i64>()) {
        (Ok(hours), Ok(minutes)) => sign * (hours * 60 + minutes),
        _ => 0,
    }
}

/// A DATE or TIMESTAMP's bytes moved `minutes` on — the seconds and the
/// fraction as they were.
fn shifted(bytes: &[u8], minutes: i64) -> Option<Vec<u8>> {
    if bytes.len() < 7 {
        return None;
    }
    let year = (i16::from(bytes[0]) - 100) * 100 + i16::from(bytes[1]) - 100;
    let at = jiff::civil::DateTime::new(
        year,
        i8::try_from(bytes[2]).ok()?,
        i8::try_from(bytes[3]).ok()?,
        i8::try_from(bytes[4]).ok()? - 1,
        i8::try_from(bytes[5]).ok()? - 1,
        0,
        0,
    )
    .ok()?
    .checked_add(jiff::Span::new().minutes(minutes))
    .ok()?;
    let mut out = bytes.to_vec();
    let year = at.year();
    out[0] = u8::try_from(year.div_euclid(100) + 100).ok()?;
    out[1] = u8::try_from(year.rem_euclid(100) + 100).ok()?;
    out[2] = u8::try_from(at.month()).ok()?;
    out[3] = u8::try_from(at.day()).ok()?;
    out[4] = u8::try_from(at.hour() + 1).ok()?;
    out[5] = u8::try_from(at.minute() + 1).ok()?;
    Some(out)
}

/// BINARY_FLOAT's four bytes: the sign bit flipped for a positive number,
/// every bit for a negative one, so they sort as bytes.
pub fn binary_float(bytes: &[u8]) -> Option<f32> {
    let b: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
    let bits = u32::from_be_bytes(b);
    Some(f32::from_bits(if bits & 0x8000_0000 != 0 { bits & 0x7fff_ffff } else { !bits }))
}

pub fn binary_double(bytes: &[u8]) -> Option<f64> {
    let b: [u8; 8] = bytes.get(..8)?.try_into().ok()?;
    let bits = u64::from_be_bytes(b);
    Some(f64::from_bits(if bits & 0x8000_0000_0000_0000 != 0 {
        bits & 0x7fff_ffff_ffff_ffff
    } else {
        !bits
    }))
}

/// A Float as Swift's `"\(Float)"` writes it: its shortest digits, a
/// decimal point always, an exponent past 2^24 or under 1e-4.
pub fn float_text(value: f32) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.into();
    }
    let magnitude = value.abs();
    if magnitude != 0.0 && (magnitude > 16_777_216.0 || magnitude < 1e-4) {
        let written = format!("{value:e}");
        let (mantissa, power) = written.split_once('e').unwrap_or((&written, "0"));
        let power: i32 = power.parse().unwrap_or(0);
        return format!("{mantissa}e{}{:02}", if power < 0 { '-' } else { '+' }, power.abs());
    }
    let text = format!("{value}");
    if text.contains('.') { text } else { format!("{text}.0") }
}

/// A physical ROWID in Oracle's base 64; `None` when every part is zero.
pub fn rowid_text(rba: u32, partition: u16, block: u32, slot: u16) -> Option<String> {
    if rba == 0 && partition == 0 && block == 0 && slot == 0 {
        return None;
    }
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(18);
    for (value, size) in [
        (u64::from(rba), 6),
        (u64::from(partition), 3),
        (u64::from(block), 6),
        (u64::from(slot), 3),
    ] {
        for i in (0..size).rev() {
            out.push(ALPHABET[((value >> (6 * i)) & 0x3f) as usize] as char);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(ora_type: u8, csfrm: u8) -> Column {
        Column {
            name: "C".into(),
            ora_type,
            csfrm,
            precision: 0,
            scale: 0,
            buffer_size: 22,
            size: 22,
            nullable: true,
        }
    }

    fn said(ora_type: u8, bytes: &[u8]) -> Option<String> {
        text(&column(ora_type, 1), &Value::Bytes(bytes.to_vec()))
    }

    #[test]
    fn values_as_swift_says_them() {
        assert_eq!(said(NUMBER, &[0xc1, 0x02]), Some("1".into()));
        assert_eq!(said(RAW, &[0xde, 0xad]), Some("DEAD".into()));
        assert_eq!(said(VARCHAR, b"hello"), Some("hello".into()));
        assert_eq!(said(BOOLEAN, &[1, 1]), Some("TRUE".into()));
        assert_eq!(said(BOOLEAN, &[0]), Some("FALSE".into()));
        assert_eq!(said(DATE, &[120, 124, 1, 15, 1, 1, 1]), Some("2024-01-15".into()));
        // 1.5 as BINARY_DOUBLE and BINARY_FLOAT, and -2.
        let mut double = 1.5f64.to_bits().to_be_bytes();
        double[0] |= 0x80;
        assert_eq!(said(BINARY_DOUBLE, &double), Some("1.5".into()));
        let negative = (!(-2.0f32).to_bits()).to_be_bytes();
        assert_eq!(said(BINARY_FLOAT, &negative), Some("-2.0".into()));
        let national = text(&column(VARCHAR, 2), &Value::Bytes(vec![0, b'h', 0x01, 0x30]));
        assert_eq!(national, Some("hİ".into()));
        assert_eq!(text(&column(VARCHAR, 1), &Value::Null), None);
        assert_eq!(
            said(TIMESTAMP_LTZ, &[120, 124, 1, 15, 11, 31, 1]),
            Some("2024-01-15 10:30:00".into())
        );
    }

    /// A real Oracle 23ai sent `TIMESTAMP '2024-01-02 03:04:05 +00:00'`,
    /// stored as LOCAL TIME ZONE, in UTC to a session at +03:00, whose
    /// `TO_CHAR` said 06:04:05: the cell says what the session's clock says.
    #[test]
    fn local_time_zone_on_the_sessions_clock() {
        let ltz = column(TIMESTAMP_LTZ, 1);
        let utc = Value::Bytes(vec![120, 124, 1, 2, 4, 5, 6]);
        assert_eq!(text_in_zone(&ltz, &utc, 180), Some("2024-01-02 06:04:05".into()));
        assert_eq!(text_in_zone(&ltz, &utc, 0), Some("2024-01-02 03:04:05".into()));
        // Back over midnight and the year, with a fraction kept.
        let new_year = Value::Bytes(vec![120, 125, 1, 1, 1, 31, 1, 0x1d, 0xcd, 0x65, 0x00]);
        assert_eq!(text_in_zone(&ltz, &new_year, -330), Some("2024-12-31 19:00:00.5".into()));
        // A plain TIMESTAMP is never moved.
        assert_eq!(
            text_in_zone(&column(TIMESTAMP, 1), &utc, 180),
            Some("2024-01-02 03:04:05".into())
        );
        assert_eq!(zone_minutes("+03:00"), 180);
        assert_eq!(zone_minutes("-05:30"), -330);
        assert_eq!(zone_minutes("UTC"), 0);
    }

    /// What Swift prints for a Float (asked on macOS).
    #[test]
    fn floats_as_swift_prints_them() {
        for (value, swift) in [
            (1.5f32, "1.5"),
            (100.0, "100.0"),
            (16_777_216.0, "16777216.0"),
            (16_777_218.0, "1.6777218e+07"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (0.1, "0.1"),
            (-3.25, "-3.25"),
        ] {
            assert_eq!(float_text(value), swift, "{value}");
        }
    }

    #[test]
    fn lobs_said_and_started() {
        assert_eq!(lob_said(&column(BLOB, 0), 2048), "(BLOB, 2 KB)");
        assert_eq!(lob_said(&column(CLOB, 2), 10), "(NCLOB, 10 characters)");
        assert_eq!(lob_start(&column(CLOB, 1), b"abc", 3), "abc");
        assert_eq!(
            lob_start(&column(CLOB, 1), &[0, b'a', 0, b'b'], 900),
            "ab… (CLOB, 900 characters)"
        );
    }

    #[test]
    fn rowids_in_base_64() {
        assert_eq!(rowid_text(0, 0, 0, 0), None);
        assert_eq!(rowid_text(73_728, 4, 135, 0).as_deref(), Some("AAASAAAAEAAAACHAAA"));
    }

    #[test]
    fn type_names() {
        assert_eq!(type_name(&column(VARCHAR, 2)), "NVARCHAR2");
        assert_eq!(type_name(&column(TIMESTAMP_TZ, 0)), "TIMESTAMP WITH TIME ZONE");
        assert_eq!(type_name(&column(LONG, 2)), "?");
    }
}
