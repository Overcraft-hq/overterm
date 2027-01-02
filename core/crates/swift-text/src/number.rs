//! A value read as a number the way Swift's `Double(String)` reads one, since
//! that decides what the Swift app treats as a number: a sign, decimal digits
//! with a point and an exponent, a hexadecimal `0x…p…` (a lowercase `x`),
//! `inf`, `infinity` and `nan` in any case, never a space or a `_`.

/// The number `text` is, or `None` where Swift's `Double` refuses it.
pub fn double(text: &str) -> Option<f64> {
    let (negative, body) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let magnitude = if let Some(hex) = body.strip_prefix("0x") {
        hexadecimal(hex)?
    } else {
        decimal(body).or_else(|| named(body))?
    };
    Some(if negative { -magnitude } else { magnitude })
}

fn decimal(body: &str) -> Option<f64> {
    let bytes = body.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - start
    };
    let mut count = digits(&mut i);
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        count += digits(&mut i);
    }
    if count == 0 {
        return None;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return None;
        }
    }
    if i != bytes.len() {
        return None;
    }
    body.parse().ok()
}

fn named(body: &str) -> Option<f64> {
    let lower = body.to_ascii_lowercase();
    if lower == "inf" || lower == "infinity" {
        return Some(f64::INFINITY);
    }
    let rest = lower.strip_prefix("snan").or_else(|| lower.strip_prefix("nan"))?;
    let payload = match rest {
        "" => true,
        _ => rest.strip_prefix('(').and_then(|it| it.strip_suffix(')')).is_some_and(|inner| {
            inner.is_empty()
                || inner.bytes().all(|b| b.is_ascii_digit())
                || body.contains("0x")
                    && inner.strip_prefix("0x").is_some_and(|hex| {
                        !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit())
                    })
        }),
    };
    payload.then_some(f64::NAN)
}

fn hexadecimal(hex: &str) -> Option<f64> {
    let (mantissa, exponent) = match hex.find(['p', 'P']) {
        Some(at) => (&hex[..at], Some(&hex[at + 1..])),
        None => (hex, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty() && fraction.is_empty()
        || !(whole.bytes().chain(fraction.bytes())).all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let mut value = 0f64;
    for b in whole.bytes() {
        value = value * 16.0 + f64::from(hex_digit(b));
    }
    let mut scale = 1.0 / 16.0;
    for b in fraction.bytes() {
        value += f64::from(hex_digit(b)) * scale;
        scale /= 16.0;
    }
    if let Some(exponent) = exponent {
        let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let power: i32 =
            exponent.parse().unwrap_or(if exponent.starts_with('-') { i32::MIN } else { i32::MAX });
        value *= 2f64.powi(power);
    }
    Some(value)
}

fn hex_digit(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => b - b'A' + 10,
    }
}

/// A double as Swift's `String(Double)` writes it: its shortest digits, a
/// decimal point always, and an exponent (`1e+16`, `1e-05`) past 2^53 or
/// under 1e-4.
pub fn swift_text(value: f64) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.into();
    }
    let magnitude = value.abs();
    if magnitude != 0.0 && (magnitude > 9_007_199_254_740_992.0 || magnitude < 1e-4) {
        let written = format!("{value:e}");
        let (mantissa, power) = written.split_once('e').unwrap_or((&written, "0"));
        let power: i32 = power.parse().unwrap_or(0);
        return format!("{mantissa}e{}{:02}", if power < 0 { '-' } else { '+' }, power.abs());
    }
    let text = format!("{value}");
    if text.contains('.') { text } else { format!("{text}.0") }
}

#[cfg(test)]
mod tests {
    use super::double;

    /// What Swift's `Double(String)` said to each, asked on macOS.
    #[test]
    fn what_swift_reads_as_a_number() {
        let read = [
            ("+5", Some(5.0)),
            ("0x1p3", Some(8.0)),
            ("0x10", Some(16.0)),
            ("1.", Some(1.0)),
            (".5", Some(0.5)),
            ("1e400", Some(f64::INFINITY)),
            ("1.5e+3", Some(1500.0)),
            ("0x.8", Some(0.5)),
            ("0x1P3", Some(8.0)),
            ("0x1.8", Some(1.5)),
            ("-0x10", Some(-16.0)),
            ("+0x1p-1", Some(0.5)),
            ("0x1e3", Some(483.0)),
            ("1.e5", Some(100_000.0)),
            ("+.5", Some(0.5)),
            ("00012", Some(12.0)),
            ("1e-400", Some(0.0)),
        ];
        for (text, number) in read {
            assert_eq!(double(text), number, "{text}");
        }
        for text in ["inf", "-Infinity", "InF", "infinity"] {
            assert!(double(text).is_some_and(f64::is_infinite), "{text}");
        }
        for text in ["nan", "NaN(12)", "nan(0x1)", "nan()", "NAN", "snan", "-nan"] {
            assert!(double(text).is_some_and(f64::is_nan), "{text}");
        }
        for text in [
            " 5",
            "5 ",
            "1e",
            "1_000",
            "١",
            "0X1P-2",
            "",
            "-",
            "0x",
            "0X10",
            "0X1p3",
            "0x1p",
            "0xg",
            "0x_1",
            "nan(abc_1)",
            "nan(a-b)",
            "infin",
            "1e+",
            ".e5",
            "++5",
            "0b1",
            "1,5",
            "nan(",
        ] {
            assert_eq!(double(text), None, "{text:?}");
        }
    }
}
