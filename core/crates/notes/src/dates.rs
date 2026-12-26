//! Dates written as Moment.js writes them, which is how Obsidian's daily
//! notes and templates name them: <https://momentjs.com/docs/#/displaying/>.
//! In English, as Obsidian is in English.

use jiff::ZonedDateTime;
use jiff::civil::Date;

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

/// `at` as `format` says it; what is in `[brackets]`, and what is no token,
/// as it is.
pub fn moment(at: &ZonedDateTime, format: &str) -> String {
    let mut out = String::with_capacity(format.len() + 8);
    let mut rest = format;
    while let Some(first) = rest.chars().next() {
        if let Some(literal) = rest.strip_prefix('[')
            && let Some(close) = literal.find(']')
        {
            out.push_str(&literal[..close]);
            rest = &literal[close + 1..];
        } else if let Some(token) = TOKENS.iter().find(|token| rest.starts_with(**token)) {
            out.push_str(&said(at, token));
            rest = &rest[token.len()..];
        } else {
            out.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    out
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
        "LT" => again("h:mm A"),
        "LTS" => again("h:mm:ss A"),
        "L" => again("MM/DD/YYYY"),
        "LL" => again("MMMM D, YYYY"),
        "LLL" => again("MMMM D, YYYY h:mm A"),
        "LLLL" => again("dddd, MMMM D, YYYY h:mm A"),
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
