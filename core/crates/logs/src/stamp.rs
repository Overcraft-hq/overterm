//! A line's timestamp, as text that sorts and as a Unix second.

use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

/// Whether a character is a number as Swift's `Character.isNumber` reads
/// one: by its first scalar.
pub(crate) fn is_number(grapheme: &str) -> bool {
    grapheme.chars().next().is_some_and(char::is_numeric)
}

/// A timestamp that sorts as text: Docker (and Go's RFC 3339 nano) trims a
/// fraction's trailing zeros (`.12Z` is later than `.115Z`), so it is padded
/// to nine digits — and cut to nine. What has no `THH:mm:ss` is as written.
pub fn sortable(stamp: &str) -> String {
    let graphemes: Vec<(usize, &str)> = stamp.grapheme_indices(true).collect();
    let Some(t) = graphemes.iter().position(|(_, g)| *g == "T") else {
        return stamp.to_owned();
    };
    // The fraction starts after `THH:mm:ss`; a whole second has none.
    let end = t + 9;
    if end > graphemes.len() {
        return stamp.to_owned();
    }
    let offset = |index: usize| graphemes.get(index).map_or(stamp.len(), |(at, _)| *at);
    let mut rest = end;
    let mut digits = String::new();
    if graphemes.get(rest).is_some_and(|(_, g)| *g == ".") {
        rest += 1;
        while let Some((_, g)) = graphemes.get(rest).filter(|(_, g)| is_number(g)) {
            digits.push_str(g);
            rest += 1;
        }
    }
    // NSString's padding: to nine UTF-16 units, cut or filled with zeros.
    let mut padded = String::new();
    let mut units = 0;
    for c in digits.chars() {
        if units + c.len_utf16() > 9 {
            break;
        }
        units += c.len_utf16();
        padded.push(c);
    }
    padded.extend(std::iter::repeat_n('0', 9usize.saturating_sub(units)));
    format!("{}.{padded}{}", &stamp[..offset(end)], &stamp[offset(rest)..])
}

/// `2026-10-27T10:00:00.123456789Z` → its Unix second; `None` for what
/// isn't one.
///
/// Read as Foundation's `ISO8601DateFormatter` reads the shapes logs write:
/// a fraction anywhere dropped first, then the date and time (a day past the
/// month's end rolls into the next, as Foundation's does), then `Z`, `z`,
/// `UTC`, `GMT` or an offset `±HH`, `±HHMM`, `±HH:MM`; what follows the zone
/// is not read. Not followed: Foundation's stranger leniencies (a five-digit
/// year, a two-digit one), and its Julian calendar before 1582.
pub fn seconds(stamp: &str) -> Option<i64> {
    static FRACTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.\d+").expect("a pattern"));
    static SHAPE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^([0-9]{1,4})-([0-9]{1,2})-([0-9]{1,2})T([0-9]{1,2}):([0-9]{1,2}):([0-9]{1,2}) *(?:(Z|z|UTC|GMT)|([+-])([0-9]{2})(?::?([0-9]{2}))?)",
        )
        .expect("a pattern")
    });
    let whole = FRACTION.replace_all(stamp, "");
    let found = SHAPE.captures(&whole)?;
    let number = |index: usize| -> Option<i64> { found.get(index)?.as_str().parse().ok() };
    let (year, month, day) = (number(1)?, number(2)?, number(3)?);
    let (hour, minute, second) = (number(4)?, number(5)?, number(6)?);
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let offset = match found.get(8) {
        None => 0,
        Some(sign) => {
            let hours = number(9)?;
            let minutes = number(10).filter(|minutes| *minutes <= 59).unwrap_or(0);
            let magnitude = hours * 3600 + minutes * 60;
            if sign.as_str() == "-" { -magnitude } else { magnitude }
        }
    };
    let days = days_from_civil(year, month, 1) + day - 1;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

/// Days since 1970-01-01 of a day of the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let of_year = (153 * month_index + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fraction_sorts_padded() {
        assert!(sortable("2026-10-27T10:00:00.12Z") > sortable("2026-10-27T10:00:00.115Z"));
        assert_eq!(sortable("2026-10-27T10:00:00Z"), "2026-10-27T10:00:00.000000000Z");
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2026-02-30T10:00:00Z"), seconds("2026-03-02T10:00:00Z"));
    }
}
