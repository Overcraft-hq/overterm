//! The values lines have, read as Ghostty reads them.

use std::fmt;

/// Why a line of the configuration has no effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Ghostty has no such key either.
    UnknownKey,
    /// Ghostty would refuse it too, or passes over it.
    BadValue(String),
    /// Ghostty does it and Overterm doesn't, or not yet.
    NotSupported(String),
    /// A file could not be read.
    File(String),
}

impl Reason {
    pub(crate) fn bad(why: impl Into<String>) -> Self {
        Self::BadValue(why.into())
    }

    pub(crate) fn unsupported(why: impl Into<String>) -> Self {
        Self::NotSupported(why.into())
    }
}

/// A sentence without its full stop.
impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKey => f.write_str("Ghostty has no such setting"),
            Self::BadValue(why) | Self::NotSupported(why) | Self::File(why) => f.write_str(why),
        }
    }
}

/// A `+`, a `-`, and digits that `_` may part. `any_base` takes `0x`, `0o` and
/// `0b` too.
pub fn integer(text: &str, any_base: bool) -> Option<i128> {
    let (negative, digits) = match text.as_bytes().first()? {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let base = if any_base {
        match digits.get(..2).map(str::to_ascii_lowercase).as_deref() {
            Some("0x") => 16,
            Some("0o") => 8,
            Some("0b") => 2,
            _ => 10,
        }
    } else {
        10
    };
    let digits = if base == 10 { digits } else { &digits[2..] };
    if digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') {
        return None;
    }
    let mut value: i128 = 0;
    for digit in digits.chars().filter(|char| *char != '_') {
        value = value.checked_mul(base.into())?.checked_add(digit.to_digit(base)?.into())?;
    }
    Some(if negative { -value } else { value })
}

pub fn number(text: &str) -> Option<f64> {
    text.parse().ok().filter(|number: &f64| number.is_finite())
}

pub fn boolean(text: &str) -> Option<bool> {
    match text {
        "1" | "t" | "T" | "true" => Some(true),
        "0" | "f" | "F" | "false" => Some(false),
        _ => None,
    }
}

/// A value's own quotes, which are not part of it. There are no escapes.
pub fn unquoted(text: &str) -> &str {
    text.strip_prefix('"').and_then(|text| text.strip_suffix('"')).unwrap_or(text)
}

pub fn trim(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

/// The bytes of a string with Zig's escapes in it: `\n \r \t \\ \' \"`, `\xNN`
/// one byte, `\u{…}` a character. A backslash before anything else is wrong.
pub fn escaped(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        bytes.extend(&rest.as_bytes()[..at]);
        rest = &rest[at + 1..];
        let kind = rest.chars().next()?;
        rest = &rest[kind.len_utf8()..];
        match kind {
            'n' => bytes.push(b'\n'),
            'r' => bytes.push(b'\r'),
            't' => bytes.push(b'\t'),
            '\\' | '\'' | '"' => bytes.push(kind as u8),
            'x' => {
                let digits = rest.get(..2).filter(|digits| hexadecimal(digits))?;
                bytes.push(u8::from_str_radix(digits, 16).ok()?);
                rest = &rest[2..];
            }
            'u' => {
                let (digits, after) = rest.strip_prefix('{')?.split_once('}')?;
                let code =
                    u32::from_str_radix(Some(digits).filter(|d| hexadecimal(d))?, 16).ok()?;
                bytes.extend(char::from_u32(code)?.encode_utf8(&mut [0; 4]).as_bytes());
                rest = after;
            }
            _ => return None,
        }
    }
    bytes.extend(rest.as_bytes());
    Some(bytes)
}

fn hexadecimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_are_zigs() {
        assert_eq!(integer("1_000", true), Some(1000));
        assert_eq!(integer("0xff", true), Some(255));
        assert_eq!(integer("0B11", true), Some(3));
        assert_eq!(integer("-0o17", true), Some(-15));
        assert_eq!(integer("+7", false), Some(7));
        for wrong in ["", "-", "_1", "1_", "0x", "0xg", "1.5", " 1", "é1", "0é"] {
            assert_eq!(integer(wrong, true), None, "{wrong}");
        }
        assert_eq!(integer("0x10", false), None);
        assert_eq!(integer(&"9".repeat(60), true), None);
    }

    #[test]
    fn a_value_loses_one_pair_of_quotes() {
        assert_eq!(unquoted("\"a b\""), "a b");
        assert_eq!(unquoted("\"\"x\"\""), "\"x\"");
        for same in ["\"", "\"a", "a\"", "a"] {
            assert_eq!(unquoted(same), same);
        }
    }

    #[test]
    fn escapes_are_zigs() {
        assert_eq!(escaped(r"\x15"), Some(vec![0x15]));
        assert_eq!(escaped(r"a\n\\\'é\xff"), Some(b"a\n\\'\xc3\xa9\xff".to_vec()));
        assert_eq!(escaped(r"\u{1f600}"), Some("😀".as_bytes().to_vec()));
        for wrong in [r"\", r"\q", r"\x1", r"\xé", r"\u{}", r"\u{d800}", r"\u41", r"\u{+41}"] {
            assert_eq!(escaped(wrong), None, "{wrong}");
        }
    }
}
