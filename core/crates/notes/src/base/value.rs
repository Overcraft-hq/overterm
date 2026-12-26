//! What a property, a file's field, a literal or a function gives.

use std::cmp::Ordering;

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{Span, ZonedDateTime};

use crate::names::{self, Order};
use crate::sort::{Place, Real};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    Date {
        at: ZonedDateTime,
        /// Without one it is a whole day, and shown so.
        has_time: bool,
    },
    Duration(Duration),
    List(Vec<Value>),
    /// Names in their order.
    Map(Vec<(String, Value)>),
    Link {
        /// The file it means; None for a note not written yet.
        path: Option<String>,
        /// As it is written.
        target: String,
        shown: Option<String>,
    },
    /// By its path in the vault.
    File(String),
    Regex {
        pattern: String,
        flags: String,
    },
}

/// Months are apart from seconds: how long one is, the calendar says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Duration {
    pub months: i64,
    pub seconds: f64,
}

pub(super) const DAY: f64 = 86_400.0;

impl Duration {
    /// To compare with another; a month is a twelfth of a year.
    pub(super) fn length(self) -> f64 {
        self.months as f64 * 2_629_746.0 + self.seconds
    }

    /// `1 day`, `2h`, `1M 4h`: a number and its unit, one or more.
    pub fn parse(text: &str) -> Option<Self> {
        let mut rest = text.trim_matches(|char: char| char.is_whitespace() || char == ',');
        if rest.is_empty() {
            return None;
        }
        let mut whole = Self { months: 0, seconds: 0.0 };
        while !rest.is_empty() {
            let unsigned = rest.strip_prefix(['-', '+']).unwrap_or(rest);
            let sign = if rest.starts_with('-') { -1.0 } else { 1.0 };
            let digits = unsigned.find(|char: char| !char.is_ascii_digit() && char != '.')?;
            // Past a thousand millennia is no note's date.
            let amount: f64 = unsigned[..digits].parse().ok().filter(|it| *it <= 1e6)?;
            let unit = unsigned[digits..].trim_start();
            let end = unit.find(|char: char| !char.is_alphabetic()).unwrap_or(unit.len());
            let (months, seconds) = match &unit[..end] {
                // `M` is months, `m` minutes; the words in any case.
                "M" => (1, 0.0),
                "m" => (0, 60.0),
                unit => match &*unit.to_lowercase() {
                    "y" | "year" | "years" => (12, 0.0),
                    "month" | "months" => (1, 0.0),
                    "w" | "week" | "weeks" => (0, 7.0 * DAY),
                    "d" | "day" | "days" => (0, DAY),
                    "h" | "hour" | "hours" => (0, 3_600.0),
                    "minute" | "minutes" => (0, 60.0),
                    "s" | "second" | "seconds" => (0, 1.0),
                    _ => return None,
                },
            };
            if months != 0 {
                (amount.fract() == 0.0).then_some(())?;
                whole.months += (sign * amount) as i64 * months;
            }
            whole.seconds += sign * amount * seconds;
            rest = unit[end..].trim_start_matches(|char: char| char.is_whitespace() || char == ',');
        }
        Some(whole)
    }

    fn shown(self) -> String {
        let mut parts = Vec::new();
        match self.months {
            0 => {}
            months if months % 12 == 0 => parts.push(format!("{}y", months / 12)),
            months => parts.push(format!("{months}M")),
        }
        let sign = if self.seconds < 0.0 { "-" } else { "" };
        let mut rest = self.seconds.abs();
        for (unit, size) in [("d", DAY), ("h", 3_600.0), ("m", 60.0)] {
            if rest >= size {
                parts.push(format!("{sign}{}{unit}", (rest / size).trunc()));
                rest %= size;
            }
        }
        if rest > 0.0 || parts.is_empty() {
            parts.push(format!("{sign}{}s", number_text(rest)));
        }
        parts.join(" ")
    }
}

impl Value {
    /// `2025-01-02`, `2025-01-02T10:30`, `2025-01-02 10:30:00`: what Obsidian
    /// takes for a date, or a date and time.
    pub fn date(text: &str, zone: &TimeZone) -> Option<Self> {
        let text = text.trim();
        let day: Date = text.get(..10).filter(|day| day.as_bytes()[4] == b'-')?.parse().ok()?;
        let (time, has_time) = match text[10..].strip_prefix(['T', ' ']) {
            Some(time) if time.len() >= 5 && time.as_bytes()[2] == b':' => {
                (time.parse::<Time>().ok()?, true)
            }
            None if text.len() == 10 => (Time::midnight(), false),
            _ => return None,
        };
        let at = DateTime::from_parts(day, time).to_zoned_datetime(zone.clone()).ok()?;
        Some(Self::Date { at, has_time })
    }

    pub fn is_true(&self) -> bool {
        match self {
            Self::Bool(is_true) => *is_true,
            Self::Number(number) => *number != 0.0 && !number.is_nan(),
            _ => !self.is_empty(),
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::Null => true,
            Self::Text(text) => text.is_empty(),
            Self::List(items) => items.is_empty(),
            Self::Map(pairs) => pairs.is_empty(),
            _ => false,
        }
    }

    /// What `isType` calls it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "boolean",
            Self::Number(_) => "number",
            Self::Text(_) => "string",
            Self::Date { .. } => "date",
            Self::Duration(_) => "duration",
            Self::List(_) => "list",
            Self::Map(_) => "object",
            Self::Link { .. } => "link",
            Self::File(_) => "file",
            Self::Regex { .. } => "regexp",
        }
    }

    /// As a cell shows it.
    pub fn shown(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(is_true) => is_true.to_string(),
            Self::Number(number) => number_text(*number),
            Self::Text(text) => text.clone(),
            Self::Date { at, has_time } => {
                at.strftime(if *has_time { "%Y-%m-%d %H:%M" } else { "%Y-%m-%d" }).to_string()
            }
            Self::Duration(duration) => duration.shown(),
            Self::List(items) => items.iter().map(Self::shown).collect::<Vec<_>>().join(", "),
            Self::Map(pairs) => {
                let pairs = pairs.iter().map(|(name, value)| format!("{name}: {}", value.shown()));
                pairs.collect::<Vec<_>>().join(", ")
            }
            Self::Link { shown: Some(shown), .. } if !shown.is_empty() => shown.clone(),
            Self::Link { path: Some(path), .. } => names::stem(path).to_owned(),
            Self::Link { target, .. } => target.clone(),
            Self::File(path) => names::name(path).to_owned(),
            Self::Regex { pattern, flags } => format!("/{pattern}/{flags}"),
        }
    }

    /// A date, one written as text too.
    pub(super) fn day(&self, zone: &TimeZone) -> Option<(ZonedDateTime, bool)> {
        match self {
            Self::Date { at, has_time } => Some((at.clone(), *has_time)),
            Self::Text(text) => match Self::date(text, zone)? {
                Self::Date { at, has_time } => Some((at, has_time)),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn duration(&self) -> Option<Duration> {
        match self {
            Self::Duration(duration) => Some(*duration),
            Self::Text(text) => Duration::parse(text),
            _ => None,
        }
    }

    /// `==`: links by the file they mean, a date and its text alike, a number
    /// and its text alike.
    pub fn equals(&self, other: &Self) -> bool {
        let same = |one: &str, other: &str| names::key(one) == names::key(other);
        match (self, other) {
            (Self::Null, Self::Null) => true,
            (Self::Null, _) | (_, Self::Null) => false,
            (
                Self::Link { path: one, target: written, .. },
                Self::Link { path: other, target, .. },
            ) => match (one, other) {
                (Some(one), Some(other)) => one == other,
                (None, None) => same(written, target),
                _ => false,
            },
            (Self::Link { path, .. }, Self::File(file))
            | (Self::File(file), Self::Link { path, .. }) => path.as_deref() == Some(file),
            (Self::Link { path, target, .. }, Self::Text(text))
            | (Self::Text(text), Self::Link { path, target, .. }) => {
                same(target, text)
                    || path.as_deref().is_some_and(|path| same(names::stem(path), text))
            }
            (Self::Number(number), Self::Text(text)) | (Self::Text(text), Self::Number(number)) => {
                number_of(text) == Some(*number)
            }
            (Self::List(one), Self::List(other)) => {
                one.len() == other.len()
                    && one.iter().zip(other).all(|(one, other)| one.equals(other))
            }
            (Self::Date { .. }, _) | (_, Self::Date { .. }) => {
                self.compared(other).is_some_and(Ordering::is_eq)
            }
            _ => self == other,
        }
    }

    /// `<`'s order; None when the two have none.
    pub fn compared(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Number(one), Self::Number(other)) => one.partial_cmp(other),
            (Self::Number(one), Self::Text(other)) => one.partial_cmp(&number_of(other)?),
            (Self::Text(one), Self::Number(other)) => number_of(one)?.partial_cmp(other),
            (Self::Bool(one), Self::Bool(other)) => Some(one.cmp(other)),
            (Self::Duration(one), Self::Duration(other)) => {
                one.length().partial_cmp(&other.length())
            }
            (Self::Date { at, .. }, _) | (_, Self::Date { at, .. }) => {
                let (one, has_time) = self.day(at.time_zone())?;
                let (other, also) = other.day(at.time_zone())?;
                // Beside a whole day only the day counts.
                Some(if has_time && also {
                    one.timestamp().cmp(&other.timestamp())
                } else {
                    one.date().cmp(&other.date())
                })
            }
            (Self::Text(one), Self::Text(other)) => Some(one.cmp(other)),
            (Self::Link { .. } | Self::File(_), _) => Some(self.shown().cmp(&other.shown())),
            _ => None,
        }
    }

    /// Its place in a sorted column.
    pub(crate) fn place(&self) -> Place {
        match self {
            value if value.is_empty() => Place::Nothing,
            Self::Bool(is_true) => Place::Number(Real(f64::from(u8::from(*is_true)))),
            Self::Number(number) => Place::Number(Real(*number)),
            Self::Duration(duration) => Place::Duration(Real(duration.length())),
            Self::Date { at, .. } => Place::Date(at.timestamp()),
            other => Place::Words(Order::of(&other.shown())),
        }
    }
}

/// `at` and that much more, or less. A day is the calendar's, also when the
/// clocks change on it. None past the calendar's ends.
pub(super) fn moved(at: &ZonedDateTime, by: Duration, sign: f64) -> Option<ZonedDateTime> {
    if !by.seconds.is_finite() || by.seconds.abs() > 1e12 || by.months.abs() > 1 << 30 {
        return None;
    }
    let sign = sign as i64;
    let days = (by.seconds / DAY).trunc();
    let rest = ((by.seconds - days * DAY) * 1000.0).round() as i64;
    let days =
        Span::new().try_months(sign * by.months).and_then(|span| span.try_days(sign * days as i64));
    let moved = at.checked_add(days.ok()?).ok()?;
    moved.checked_add(Span::new().try_milliseconds(sign * rest).ok()?).ok()
}

/// A number written as words; `inf` and `nan` are words.
pub(super) fn number_of(text: &str) -> Option<f64> {
    text.trim().parse().ok().filter(|number: &f64| number.is_finite())
}

/// Ten digits of a number at most, and no `.0`.
pub(super) fn number_text(number: f64) -> String {
    if !number.is_finite() {
        return if number.is_nan() { "NaN".to_owned() } else { "∞".to_owned() };
    }
    if number == number.round() && number.abs() < 1e15 {
        return format!("{}", number as i64);
    }
    let size = number.abs().log10().floor();
    if !(-5.0..10.0).contains(&size) {
        return format!("{number}");
    }
    let text = format!("{number:.*}", (9.0 - size) as usize);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}
