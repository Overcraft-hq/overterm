//! Times as a cluster says them: `2026-11-01T00:00:00Z`, and ages as `kubectl`
//! rounds them (`45s`, `5m30s`, `2d3h`).
//!
//! A moment is milliseconds since 1970, UTC; an age is seconds.

/// An RFC 3339 time as milliseconds since 1970; `None` for anything else.
pub fn parse(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    let number = |from: usize, to: usize| -> Option<i64> {
        let digits = bytes.get(from..to)?;
        digits
            .iter()
            .try_fold(0, |sum, b| b.is_ascii_digit().then(|| sum * 10 + i64::from(b - b'0')))
    };
    let is = |at: usize, wanted: &[u8]| bytes.get(at).is_some_and(|b| wanted.contains(b));
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(is(4, b"-") && is(7, b"-") && is(10, b"Tt ") && is(13, b":") && is(16, b":")) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if !(1..=days).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut at = 19;
    let mut millis = 0;
    if is(at, b".") {
        let digits = bytes[at + 1..].iter().take_while(|b| b.is_ascii_digit()).count();
        for place in 0..3 {
            millis = millis * 10
                + if place < digits { i64::from(bytes[at + 1 + place] - b'0') } else { 0 };
        }
        at += 1 + digits;
        if digits == 0 {
            return None;
        }
    }
    let offset = if is(at, b"Zz") && bytes.len() == at + 1 {
        0
    } else if is(at, b"+-") && is(at + 3, b":") && bytes.len() == at + 6 {
        let (hours, minutes) = (number(at + 1, at + 3)?, number(at + 4, at + 6)?);
        if hours > 23 || minutes > 59 {
            return None;
        }
        (hours * 60 + minutes) * if bytes[at] == b'-' { -1 } else { 1 }
    } else {
        return None;
    };
    // The days since 1970, in years that begin in March.
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    Some((((days * 24 + hour) * 60 + minute - offset) * 60 + second) * 1_000 + millis)
}

/// `kubectl`'s duration in seconds: `45s`, `5m30s`, `3h12m`, `2d3h`, `3y12d`.
/// `None` for anything else (`<unknown>`, `5`, nothing).
pub fn duration(text: &str) -> Option<i64> {
    let mut total = 0i64;
    let mut number: Option<i64> = None;
    for byte in text.trim().bytes() {
        let unit = match byte {
            b'0'..=b'9' => {
                number =
                    Some(number.unwrap_or(0).checked_mul(10)?.checked_add(i64::from(byte - b'0'))?);
                continue;
            }
            b's' => 1,
            b'm' => 60,
            b'h' => 3_600,
            b'd' => 86_400,
            b'y' => 365 * 86_400,
            _ => return None,
        };
        total = total.checked_add(number.take()?.checked_mul(unit)?)?;
    }
    (number.is_none() && !text.trim().is_empty()).then_some(total)
}

/// Seconds as `kubectl` says an age: to the second while it is short, coarser
/// as it grows.
pub fn said(seconds: i64) -> String {
    let (minutes, hours) = (seconds / 60, seconds / 3_600);
    let days = hours / 24;
    let two = |whole: i64, unit: char, rest: i64, smaller: char| match rest {
        0 => format!("{whole}{unit}"),
        _ => format!("{whole}{unit}{rest}{smaller}"),
    };
    match seconds {
        ..-1 => "<invalid>".into(),
        -1 => "0s".into(),
        0..120 => format!("{seconds}s"),
        _ if minutes < 10 => two(minutes, 'm', seconds % 60, 's'),
        _ if minutes < 180 => format!("{minutes}m"),
        _ if hours < 8 => two(hours, 'h', minutes % 60, 'm'),
        _ if hours < 48 => format!("{hours}h"),
        _ if days < 8 => two(days, 'd', hours % 24, 'h'),
        _ if days < 365 * 2 => format!("{days}d"),
        _ if days < 365 * 8 => two(days / 365, 'y', days % 365, 'd'),
        _ => format!("{}y", days / 365),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_to_the_millisecond_and_nothing_else_is() {
        for (text, millis) in [
            ("1970-01-01T00:00:00Z", 0),
            ("2026-11-03T10:00:00Z", 1_793_700_000_000),
            ("2026-11-03T12:30:00.1239+02:30", 1_793_700_000_123),
            ("2024-02-29T00:00:00Z", 1_709_164_800_000),
            ("1969-12-31T23:59:59Z", -1_000),
            ("0000-01-01T00:00:00Z", -62_167_219_200_000),
            ("9999-12-31T23:59:59Z", 253_402_300_799_000),
        ] {
            assert_eq!(parse(text), Some(millis), "{text}");
        }
        for text in [
            "",
            "5m",
            "2026-11-03",
            "2026-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-11-03T24:00:00Z",
        ]
        .into_iter()
        .chain([
            "2026-11-03T10:00:00",
            "2026-11-03T10:00:00.Z",
            "2026-11-03T10:00:00Zz",
            "2026-11-03T10:00:00+2",
            "2026-11-03T1é:00:00Z",
        ]) {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn ages_are_as_kubectl_says_them() {
        const HOUR: i64 = 3_600;
        const DAY: i64 = 86_400;
        for (seconds, words) in [
            (0, "0s"),
            (59, "59s"),
            (119, "119s"),
            (120, "2m"),
            (125, "2m5s"),
            (600, "10m"),
            (179 * 60, "179m"),
            (3 * HOUR, "3h"),
            (3 * HOUR + 12 * 60, "3h12m"),
            (8 * HOUR, "8h"),
            (47 * HOUR, "47h"),
            (48 * HOUR, "2d"),
            (51 * HOUR, "2d3h"),
            (8 * DAY, "8d"),
            (400 * DAY, "400d"),
            (730 * DAY, "2y"),
            (742 * DAY, "2y12d"),
            (3_000 * DAY, "8y"),
            (-1, "0s"),
            (-5, "<invalid>"),
        ] {
            assert_eq!(said(seconds), words, "{seconds}");
        }
    }

    #[test]
    fn a_duration_is_read_back() {
        assert_eq!(duration("2d3h"), Some(51 * 3_600));
        assert_eq!(duration("5m30s"), Some(330));
        assert_eq!(duration("3y12d"), Some((3 * 365 + 12) * 86_400));
        assert_eq!(duration(" 0s "), Some(0));
        for text in [
            "<unknown>",
            "5",
            "",
            " ",
            "s",
            "5m3",
            "9999999999999999999y",
            "9223372036854775807d",
            "٣s",
        ] {
            assert_eq!(duration(text), None, "{text}");
        }
    }
}
