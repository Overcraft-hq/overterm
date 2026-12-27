//! gh's JSON decoded as Swift's `JSONDecoder` decodes it: a field that must
//! be there is refused when missing, null or of another type; an optional one
//! may be missing or null, never of another type; a whole number is an
//! integer, or a float with nothing after the point.

use std::fmt;

use serde_json::{Map, Value};

/// Why gh's answer couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError(pub String);

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "gh's answer couldn't be read: {}", self.0)
    }
}

impl std::error::Error for DecodeError {}

pub(crate) type Decoded<T> = Result<T, DecodeError>;

pub(crate) fn wrong(what: &str) -> DecodeError {
    DecodeError(what.to_owned())
}

pub(crate) fn parse(bytes: &[u8]) -> Decoded<Value> {
    serde_json::from_slice(bytes).map_err(|error| DecodeError(error.to_string()))
}

pub(crate) fn object<'a>(value: &'a Value, what: &str) -> Decoded<&'a Map<String, Value>> {
    value.as_object().ok_or_else(|| wrong(what))
}

pub(crate) fn array<'a>(value: &'a Value, what: &str) -> Decoded<&'a Vec<Value>> {
    value.as_array().ok_or_else(|| wrong(what))
}

/// The field, unless it is missing or null.
pub(crate) fn present<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|it| !it.is_null())
}

pub(crate) fn string(object: &Map<String, Value>, key: &str) -> Decoded<String> {
    optional_string(object, key)?.ok_or_else(|| wrong(key))
}

pub(crate) fn optional_string(object: &Map<String, Value>, key: &str) -> Decoded<Option<String>> {
    match present(object, key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(wrong(key)),
    }
}

pub(crate) fn int(object: &Map<String, Value>, key: &str) -> Decoded<i64> {
    optional_int(object, key)?.ok_or_else(|| wrong(key))
}

pub(crate) fn optional_int(object: &Map<String, Value>, key: &str) -> Decoded<Option<i64>> {
    match present(object, key) {
        None => Ok(None),
        Some(Value::Number(number)) => {
            if let Some(whole) = number.as_i64() {
                return Ok(Some(whole));
            }
            match number.as_f64() {
                Some(float)
                    if number.as_u64().is_none()
                        && float.fract() == 0.0
                        && float >= i64::MIN as f64
                        && float < i64::MAX as f64 =>
                {
                    Ok(Some(float as i64))
                }
                _ => Err(wrong(key)),
            }
        }
        Some(_) => Err(wrong(key)),
    }
}

pub(crate) fn optional_bool(object: &Map<String, Value>, key: &str) -> Decoded<Option<bool>> {
    match present(object, key) {
        None => Ok(None),
        Some(Value::Bool(it)) => Ok(Some(*it)),
        Some(_) => Err(wrong(key)),
    }
}

/// `{"login": …}`, where it may be missing or null.
pub(crate) fn optional_login(object: &Map<String, Value>, key: &str) -> Decoded<Option<String>> {
    match present(object, key) {
        None => Ok(None),
        Some(value) => string(self::object(value, key)?, "login").map(Some),
    }
}

/// Each element of an optional array, decoded by `each`.
pub(crate) fn optional_list<T>(
    object: &Map<String, Value>,
    key: &str,
    each: impl Fn(&Value) -> Decoded<T>,
) -> Decoded<Option<Vec<T>>> {
    match present(object, key) {
        None => Ok(None),
        Some(value) => array(value, key)?.iter().map(each).collect::<Decoded<Vec<T>>>().map(Some),
    }
}

/// An address as `URL(string:)` keeps one: none for an empty text.
pub(crate) fn address(text: Option<String>) -> Option<String> {
    text.filter(|it| !it.is_empty())
}

/// A date as `ISO8601DateFormatter`, untouched, reads it:
/// `2026-09-20T10:00:00Z` (or `z`), or with `+03:00` or `+0300`, nothing
/// after the seconds;
/// whole seconds since 1970.
pub fn date(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    let digits = |from: usize, count: usize| -> Option<i64> {
        let part = bytes.get(from..from + count)?;
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| part.iter().fold(0_i64, |sum, digit| sum * 10 + i64::from(digit - b'0')))
    };
    if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let (year, month, day) = (digits(0, 4)?, digits(5, 2)?, digits(8, 2)?);
    let (hour, minute, second) = (digits(11, 2)?, digits(14, 2)?, digits(17, 2)?);
    let offset = match &bytes[19..] {
        b"Z" | b"z" => 0,
        [sign @ (b'+' | b'-'), _, _, rest @ ..] if matches!(rest, [b':', _, _] | [_, _]) => {
            let minutes_at = if rest.len() == 3 { 23 } else { 22 };
            let (hours, minutes) = (digits(20, 2)?, digits(minutes_at, 2)?);
            if hours > 23 || minutes > 59 {
                return None;
            }
            let seconds = hours * 3600 + minutes * 60;
            if *sign == b'+' { seconds } else { -seconds }
        }
        _ => return None,
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if day < 1 || day > days_in_month || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

/// Days since 1970-01-01 of a date in the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let of_year = (153 * month_index + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}
