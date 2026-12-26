//! Dates written as Moment.js writes them, which is how Obsidian's daily
//! notes and templates name them: <https://momentjs.com/docs/#/displaying/>.
//! In English, as Obsidian is in English.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, ZonedDateTime};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] =
    ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// Moment's tokens, the longer before those they begin with.
const TOKENS: &[&str] = &[
    "Hmmss", "hmmss", "Hmm", "hmm", "Mo", "MMMM", "MMM", "MM", "M", "Do", "DDDo", "DDDD", "DDD",
    "DD", "D", "dddd", "ddd", "dd", "do", "d", "wo", "ww", "w", "Wo", "WW", "W", "Qo", "Q", "YYYY",
    "YY", "gggg", "gg", "GGGG", "GG", "e", "E", "a", "A", "hh", "h", "HH", "H", "kk", "k", "mm",
    "m", "ss", "s", "SSS", "SS", "S", "x", "X", "ZZ", "Z", "LTS", "LT", "LLLL", "LLL", "LL", "L",
];

/// A part of a format.
enum Piece<'a> {
    Token(&'static str),
    /// Said as it is.
    Text(&'a str),
}

fn pieces(format: &str) -> impl Iterator<Item = Piece<'_>> {
    let mut rest = format;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        if let Some(literal) = rest.strip_prefix('[')
            && let Some(close) = literal.find(']')
        {
            rest = &literal[close + 1..];
            return Some(Piece::Text(&literal[..close]));
        }
        if let Some(token) = TOKENS.iter().find(|token| rest.starts_with(**token)) {
            rest = &rest[token.len()..];
            return Some(Piece::Token(token));
        }
        let (text, after) = rest.split_at(first.len_utf8());
        rest = after;
        Some(Piece::Text(text))
    })
}

/// `at` as `format` says it; what is in `[brackets]`, and what is no token,
/// as it is.
pub fn moment(at: &ZonedDateTime, format: &str) -> String {
    let mut out = String::with_capacity(format.len() + 8);
    for piece in pieces(format) {
        match piece {
            Piece::Token(token) => out.push_str(&said(at, token)),
            Piece::Text(text) => out.push_str(text),
        }
    }
    out
}

/// A day in a list: `today`, `Mar 7`, or `Mar 7, 2025` of another year.
pub fn short(date: Date, today: Date) -> String {
    if date == today {
        return "today".to_owned();
    }
    let month = &MONTHS[usize::from(date.month().unsigned_abs()) - 1][..3];
    let year =
        if date.year() == today.year() { String::new() } else { format!(", {}", date.year()) };
    format!("{month} {}{year}", date.day())
}

/// The day `format` calls `name`, letter for letter; None when it calls none
/// so. Of a format that names a week, a month or a year, its first day.
pub fn day(name: &str, format: &str) -> Option<Date> {
    let read = read(name, format)?;
    let year = i16::try_from(read.year?).ok()?;
    let first = Date::new(year, 1, 1).ok()?;
    let is_called = |date: &Date| {
        let at = date.at(0, 0, 0, 0).to_zoned_datetime(TimeZone::UTC);
        at.is_ok_and(|at| moment(&at, format) == name)
    };
    if let Some(week) = read.week {
        // The first week begins up to six days before the year, or in it.
        let near = |days: i64| first.checked_add(Span::new().days(days)).ok();
        let week = i64::from(week) * 7;
        return (week - 13..=week).filter_map(near).find(is_called);
    }
    let date = match read.of_year {
        Some(day) => first.checked_add(Span::new().days(i64::from(day) - 1)).ok()?,
        None => {
            let part = |number: Option<u32>| i8::try_from(number.unwrap_or(1)).ok();
            Date::new(year, part(read.month)?, part(read.day)?).ok()?
        }
    };
    Some(date).filter(is_called)
}

/// The numbers in a day's name, of which some may be wrong.
#[derive(Default)]
struct Read {
    year: Option<u32>,
    month: Option<u32>,
    day: Option<u32>,
    of_year: Option<u32>,
    week: Option<u32>,
}

fn read(name: &str, format: &str) -> Option<Read> {
    let mut read = Read::default();
    let mut rest = name;
    for piece in pieces(format) {
        let token = match piece {
            Piece::Token(token) => token,
            Piece::Text(text) => {
                rest = rest.strip_prefix(text)?;
                continue;
            }
        };
        let most = match token {
            "YYYY" | "GGGG" | "gggg" => 4,
            "DDDD" | "DDD" | "DDDo" => 3,
            _ => 2,
        };
        let digits = rest.bytes().take(most).take_while(u8::is_ascii_digit).count();
        let mut number = rest[..digits].parse().ok();
        let mut end = digits;
        let field = match token {
            "YYYY" | "GGGG" | "gggg" => &mut read.year,
            "YY" | "GG" | "gg" => {
                number = number.map(|year: u32| year + 2000);
                &mut read.year
            }
            "M" | "MM" | "Mo" => &mut read.month,
            "MMM" | "MMMM" => {
                let length = |name: &str| if token == "MMM" { 3 } else { name.len() };
                let is_it = |month: &&str| rest.starts_with(&month[..length(month)]);
                let at = MONTHS.iter().position(is_it)?;
                end = length(MONTHS[at]);
                number = u32::try_from(at + 1).ok();
                &mut read.month
            }
            "D" | "DD" | "Do" => &mut read.day,
            "DDD" | "DDDD" | "DDDo" => &mut read.of_year,
            "w" | "ww" | "wo" | "W" | "WW" | "Wo" => &mut read.week,
            // What follows from the date is only gone past: the name is
            // compared whole.
            "dddd" | "ddd" | "dd" => {
                let whole = DAYS.iter().find(|day| rest.starts_with(&day[..2]))?;
                rest = rest.get(if token == "dddd" { whole.len() } else { token.len() }..)?;
                continue;
            }
            "d" | "e" | "E" | "Q" => {
                rest = rest.get(1..)?;
                continue;
            }
            "do" | "Qo" => {
                rest = rest.get(3..)?;
                continue;
            }
            "L" | "LL" | "LLL" | "LLLL" => return self::read(name, &spelled_out(format)),
            // The time: midnight's.
            _ => {
                let midnight = Date::constant(2000, 1, 1).at(0, 0, 0, 0);
                let midnight = midnight.to_zoned_datetime(TimeZone::UTC).ok()?;
                rest = rest.strip_prefix(&*said(&midnight, token))?;
                continue;
            }
        };
        *field = Some(number?);
        rest = &rest[end..];
        if token.ends_with('o') {
            rest = rest.get(2..)?;
        }
    }
    rest.is_empty().then_some(read)
}

/// `format` with what is short for more said in whole.
fn spelled_out(format: &str) -> String {
    let whole = pieces(format).map(|piece| match piece {
        Piece::Text(text) => format!("[{text}]"),
        Piece::Token(token) => long_form(token).unwrap_or(token).to_owned(),
    });
    whole.collect()
}

fn long_form(token: &str) -> Option<&'static str> {
    Some(match token {
        "LT" => "h:mm A",
        "LTS" => "h:mm:ss A",
        "L" => "MM/DD/YYYY",
        "LL" => "MMMM D, YYYY",
        "LLL" => "MMMM D, YYYY h:mm A",
        "LLLL" => "dddd, MMMM D, YYYY h:mm A",
        _ => return None,
    })
}

fn said(at: &ZonedDateTime, token: &str) -> String {
    let date = at.date();
    let day = usize::from(date.weekday().to_sunday_zero_offset().unsigned_abs());
    let hour = i32::from(at.hour());
    let short_hour = (hour + 11) % 12 + 1;
    let month = i32::from(date.month());
    let quarter = (month + 2) / 3;
    let of_year = i32::from(date.day_of_year());
    let iso = date.iso_week_date();
    let half = if hour < 12 { ["am", "AM"] } else { ["pm", "PM"] };
    let two = |number: i32| format!("{number:02}");
    let again = |format: &str| moment(at, format);
    if let Some(format) = long_form(token) {
        return again(format);
    }
    match token {
        "M" => month.to_string(),
        "Mo" => ordinal(month),
        "MM" => two(month),
        "MMM" => MONTHS[month as usize - 1][..3].to_owned(),
        "MMMM" => MONTHS[month as usize - 1].to_owned(),
        "Q" => quarter.to_string(),
        "Qo" => ordinal(quarter),
        "D" => date.day().to_string(),
        "Do" => ordinal(date.day().into()),
        "DD" => two(date.day().into()),
        "DDD" => of_year.to_string(),
        "DDDo" => ordinal(of_year),
        "DDDD" => format!("{of_year:03}"),
        "d" | "e" => day.to_string(),
        "do" => ordinal(day as i32),
        "dd" => DAYS[day][..2].to_owned(),
        "ddd" => DAYS[day][..3].to_owned(),
        "dddd" => DAYS[day].to_owned(),
        "E" => iso.weekday().to_monday_one_offset().to_string(),
        "w" => week(date).1.to_string(),
        "wo" => ordinal(week(date).1),
        "ww" => two(week(date).1),
        "gg" => two(week(date).0 % 100),
        "gggg" => format!("{:04}", week(date).0),
        "W" => iso.week().to_string(),
        "Wo" => ordinal(iso.week().into()),
        "WW" => two(iso.week().into()),
        "GG" => two(i32::from(iso.year()) % 100),
        "GGGG" => format!("{:04}", iso.year()),
        "YY" => two(i32::from(date.year()) % 100),
        "YYYY" => format!("{:04}", date.year()),
        "a" => half[0].to_owned(),
        "A" => half[1].to_owned(),
        "H" => hour.to_string(),
        "HH" => two(hour),
        "h" => short_hour.to_string(),
        "hh" => two(short_hour),
        "k" => (if hour == 0 { 24 } else { hour }).to_string(),
        "kk" => two(if hour == 0 { 24 } else { hour }),
        "m" => at.minute().to_string(),
        "mm" => two(at.minute().into()),
        "s" => at.second().to_string(),
        "ss" => two(at.second().into()),
        "S" | "SS" | "SSS" => format!("{:03}", at.millisecond())[..token.len()].to_owned(),
        "x" => at.timestamp().as_millisecond().to_string(),
        "X" => at.timestamp().as_second().to_string(),
        "Z" | "ZZ" => offset(at, if token == "Z" { ":" } else { "" }),
        "Hmm" => again("Hmm".split_at(1).0) + &again("mm"),
        "Hmmss" => again("H") + &again("mm") + &again("ss"),
        "hmm" => again("h") + &again("mm"),
        "hmmss" => again("h") + &again("mm") + &again("ss"),
        other => other.to_owned(),
    }
}

/// 1st, 2nd, 3rd, 4th, 11th.
fn ordinal(number: i32) -> String {
    let ending = match (number % 100, number % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{number}{ending}")
}

/// The year and week in English: weeks start on Sunday, the first holds
/// January 1.
fn week(date: Date) -> (i32, i32) {
    let day = i32::from(date.weekday().to_sunday_zero_offset());
    let first = date.first_of_year();
    let before = i32::from(first.weekday().to_sunday_zero_offset());
    // The week that holds the next January 1 is the next year's.
    if i32::from(date.day_of_year()) - day + 6 > i32::from(date.days_in_year()) {
        return (i32::from(date.year()) + 1, 1);
    }
    (i32::from(date.year()), (i32::from(date.day_of_year()) - 1 + before) / 7 + 1)
}

fn offset(at: &ZonedDateTime, between: &str) -> String {
    let minutes = at.offset().seconds() / 60;
    let sign = if minutes < 0 { '-' } else { '+' };
    format!("{sign}{:02}{between}{:02}", minutes.abs() / 60, minutes.abs() % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> ZonedDateTime {
        text.parse().unwrap()
    }

    #[test]
    fn a_date_is_written_as_moment_writes_it() {
        let march = at("2026-03-07T09:05:03.042+03:00[Europe/Istanbul]");
        for (format, said) in [
            ("YYYY-MM-DD", "2026-03-07"),
            ("dddd, MMMM Do YYYY", "Saturday, March 7th 2026"),
            ("[Week] W, ddd D MMM YY", "Week 10, Sat 7 Mar 26"),
            ("YYYY/MM-MMMM/YYYY-MM-DD", "2026/03-March/2026-03-07"),
            ("HH:mm:ss h:mm a A k", "09:05:03 9:05 am AM 9"),
            ("H.m.s SSS Hmm", "9.5.3 042 905"),
            ("Z ZZ X", "+03:00 +0300 1772863503"),
            ("DDD DDDD DDDo Q Qo d dd do e E", "66 066 66th 1 1st 6 Sa 6th 6 6"),
            ("gggg-[W]ww GGGG-[W]WW", "2026-W10 2026-W10"),
            ("LT | LTS | L | LL", "9:05 AM | 9:05:03 AM | 03/07/2026 | March 7, 2026"),
            ("[it's] YYYY, [no end", "it's 2026, [no 6n6"),
        ] {
            assert_eq!(moment(&march, format), said, "{format}");
        }
    }

    #[test]
    fn a_days_name_is_read_back() {
        let formats = [
            "YYYY-MM-DD",
            "YYYY/MM-MMMM/YYYY-MM-DD-dddd",
            "D MMM YYYY",
            "MMMM Do, YYYY",
            "[Day] DDDD, YY",
            "ddd M.D.YYYY",
            "GGGG-[W]WW-E",
            "gggg/ww dd",
            "YYYY-MM-DD HH:mm",
            "LL",
            "Qo, DDDo [of] YYYY",
        ];
        for format in formats {
            for text in ["2026-03-07", "2025-12-31", "2027-01-01", "2024-02-29", "2026-10-11"] {
                let date: Date = text.parse().unwrap();
                let at = date.at(0, 0, 0, 0).to_zoned_datetime(TimeZone::UTC).unwrap();
                let name = moment(&at, format);
                assert_eq!(day(&name, format), Some(date), "{format}: {name}");
            }
        }
    }

    #[test]
    fn only_a_days_own_name_is_its() {
        for (name, format) in [
            ("2026-3-7", "YYYY-MM-DD"),
            ("2026-03-07 more", "YYYY-MM-DD"),
            ("2026-02-30", "YYYY-MM-DD"),
            ("2026-13-01", "YYYY-MM-DD"),
            ("Sunday 2026-03-07", "dddd YYYY-MM-DD"),
            ("2026-W54", "GGGG-[W]WW"),
            ("03-07", "MM-DD"),
            ("çay", "ddd"),
            ("Mo", "dddd YYYY"),
            ("", "YYYY"),
            ("notes", ""),
        ] {
            assert_eq!(day(name, format), None, "{name} {format}");
        }
        let first = |name, format| day(name, format).unwrap().to_string();
        assert_eq!(first("2026-W10", "GGGG-[W]WW"), "2026-03-02");
        assert_eq!(first("2026 March", "YYYY MMMM"), "2026-03-01");
    }

    #[test]
    fn weeks_at_a_years_ends() {
        for (day, said) in [
            ("2025-12-31T00:00+00:00[UTC]", "2026 1 2026 1"),
            ("2026-01-01T00:00+00:00[UTC]", "2026 1 2026 1"),
            ("2023-01-01T13:00+00:00[UTC]", "2023 1 2022 52"),
            ("2022-12-31T12:00+00:00[UTC]", "2022 53 2022 52"),
            ("2021-01-03T12:00+00:00[UTC]", "2021 2 2020 53"),
        ] {
            assert_eq!(moment(&at(day), "gggg w GGGG W"), said, "{day}");
        }
        assert_eq!(
            ordinal(11) + &ordinal(22) + &ordinal(103) + &ordinal(112),
            "11th22nd103rd112th"
        );
    }
}
