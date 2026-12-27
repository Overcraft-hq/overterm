//! Oracle's console as SQL*Plus reads it: a SQL statement ends at `;`; a
//! PL/SQL block ends at a line holding only `/` (or the end of the text).
//! Strings are `'…'` and `q'[…]'`; names `"…"`; comments `--` and `/* */`.
//! And what a pasted address says, and Oracle's values as text. Swift's
//! `OracleText`, `OracleAddress` and `OracleValueText`.

use std::ops::Range;
use std::sync::LazyLock;

use fancy_regex::Regex as Fancy;
use regex::Regex;

use crate::completion::CatalogTable;
use crate::{sql, units};

const SPACE: &str = r"[\t\n\f\r\p{Z}]";

fn trimmed(units: &[u16], range: Range<usize>) -> Range<usize> {
    let (mut start, mut end) = (range.start, range.end);
    while start < end && units::is_space(units[start]) {
        start += 1;
    }
    while end > start && units::is_space(units[end - 1]) {
        end -= 1;
    }
    start..end
}

fn is_name_character(c: u16) -> bool {
    (0x30..=0x39).contains(&c)
        || (0x41..=0x5A).contains(&c)
        || (0x61..=0x7A).contains(&c)
        || c == 0x5F
        || c == 0x24
        || c == 0x23
        || c > 0x7F
}

pub fn statements(text: &str) -> Vec<Range<usize>> {
    let units = units::of(text);
    let mut ranges = Vec::new();
    let mut start = 0;
    let add = |ranges: &mut Vec<Range<usize>>, start: usize, end: usize| {
        let range = trimmed(&units, start..end.max(start));
        if !range.is_empty() {
            ranges.push(range);
        }
    };
    let mut i = 0;
    while i < units.len() {
        // A line of `/` alone ends whatever is open, block or not.
        if (i == 0 || units[i - 1] == 0x0A)
            && let Some(after) = slash_line(&units, i)
        {
            add(&mut ranges, start, i);
            start = after;
            i = after;
            continue;
        }
        if let Some(end) = skip(&units, i) {
            i = end;
            continue;
        }
        if units[i] == 0x3B && !is_block(&units::text(&units, start, i)) {
            add(&mut ranges, start, i);
            start = i + 1;
        }
        i += 1;
    }
    add(&mut ranges, start, units.len());
    ranges
}

/// Where the line after a `/`-only line at `i` starts.
fn slash_line(units: &[u16], i: usize) -> Option<usize> {
    let line = units::line_range(units, i);
    if line.start != i {
        return None;
    }
    (units::trim_space(&units::text(units, line.start, line.end)) == "/").then_some(line.end)
}

/// The end of a string, a quoted name or a comment starting at `i`.
fn skip(units: &[u16], i: usize) -> Option<usize> {
    let length = units.len();
    let c = units[i];
    let next = |k: usize| units.get(i + k).copied();
    match c {
        0x2D if next(1) == Some(0x2D) => Some(units::find(units, i, &[0x0A]).unwrap_or(length)),
        0x2F if next(1) == Some(0x2A) => {
            Some(units::find(units, i + 2, &[0x2A, 0x2F]).map_or(length, |it| it + 2))
        }
        0x27 | 0x22 => {
            let mut j = i + 1;
            while j < length {
                if units[j] == c {
                    if j + 1 < length && units[j + 1] == c {
                        j += 2;
                        continue;
                    }
                    return Some(j + 1);
                }
                j += 1;
            }
            Some(length)
        }
        0x71 | 0x51 | 0x6E | 0x4E => {
            if i > 0 && is_name_character(units[i - 1]) {
                return None;
            }
            let mut q = i;
            if c == 0x6E || c == 0x4E {
                let after = next(1)?;
                if after != 0x71 && after != 0x51 {
                    return None;
                }
                q = i + 1;
            }
            if q + 2 >= length || units[q + 1] != 0x27 {
                return None;
            }
            let open = units[q + 2];
            let close = match open {
                0x5B => 0x5D,
                0x7B => 0x7D,
                0x28 => 0x29,
                0x3C => 0x3E,
                other => other,
            };
            let mut j = q + 3;
            while j + 1 < length {
                if units[j] == close && units[j + 1] == 0x27 {
                    return Some(j + 2);
                }
                j += 1;
            }
            Some(length)
        }
        _ => None,
    }
}

/// Its first words, upper-cased, comments skipped.
pub fn words(statement: &str, count: usize) -> Vec<String> {
    let units = units::of(statement);
    let mut words = Vec::new();
    let mut i = 0;
    while i < units.len() && words.len() < count {
        let c = units[i];
        if (c == 0x2D || c == 0x2F)
            && let Some(end) = skip(&units, i)
        {
            i = end;
            continue;
        }
        if c == 0x3C && units.get(i + 1) == Some(&0x3C) {
            words.push("<<".to_string());
            i += 2;
            continue;
        }
        if is_name_character(c) && !(0x30..=0x39).contains(&c) {
            let mut j = i;
            while j < units.len() && is_name_character(units[j]) {
                j += 1;
            }
            words.push(units::text(&units, i, j).to_uppercase());
            i = j;
            continue;
        }
        if !units::is_space(c) {
            break;
        }
        i += 1;
    }
    words
}

/// PL/SQL — its `;`s are inside it, and it runs as one.
pub fn is_block(statement: &str) -> bool {
    let mut words = words(statement, 6);
    let Some(first) = words.first().cloned() else { return false };
    if ["BEGIN", "DECLARE", "<<"].contains(&first.as_str()) {
        return true;
    }
    if first != "CREATE" {
        return false;
    }
    words.remove(0);
    if words.len() >= 2 && words[0] == "OR" && words[1] == "REPLACE" {
        words.drain(..2);
    }
    if words
        .first()
        .is_some_and(|it| ["EDITIONABLE", "NONEDITIONABLE", "EDITIONING"].contains(&it.as_str()))
    {
        words.remove(0);
    }
    words.first().is_some_and(|it| {
        ["PROCEDURE", "FUNCTION", "PACKAGE", "TRIGGER", "TYPE", "LIBRARY", "JAVA"]
            .contains(&it.as_str())
    })
}

pub fn verb(statement: &str) -> String {
    let first = words(statement, 1).into_iter().next().unwrap_or_default();
    if first == "<<" { "BEGIN".into() } else { first }
}

static FOR_UPDATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\bFOR{SPACE}+UPDATE\b")).expect("a pattern"));

/// SQL*Plus's words the console takes too: DESC and EXEC.
pub fn only_reads(statement: &str) -> bool {
    if !["SELECT", "WITH", "DESC", "DESCRIBE"].contains(&verb(statement).as_str()) {
        return false;
    }
    // A row locked is a write's first half.
    !FOR_UPDATE.is_match(&stripped(statement).to_uppercase())
}

/// Stricter: no write's word anywhere, nor PL/SQL declared in a WITH.
pub fn agent_reads(statement: &str) -> bool {
    static LONE_CR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\r(?:[^\n]|\z)").expect("a pattern"));
    static WRITES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(INSERT|UPDATE|DELETE|MERGE|DROP|ALTER|CREATE|TRUNCATE|GRANT|REVOKE|CALL|EXECUTE|EXEC|LOCK|COMMIT|ROLLBACK|PURGE|FLASHBACK|RENAME)\b")
            .expect("a pattern")
    });
    static WITH_CODE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"\A{SPACE}*WITH{SPACE}+(FUNCTION|PROCEDURE)\b")).expect("a pattern")
    });
    static INTO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bINTO\b").expect("a pattern"));
    if !only_reads(statement) {
        return false;
    }
    let plain = !LONE_CR.is_match(statement);
    let upper = if plain { stripped(statement) } else { statement.to_string() }.to_uppercase();
    if WRITES.is_match(&upper) {
        return false;
    }
    let verb = verb(statement);
    !(verb == "WITH" && WITH_CODE.is_match(&upper) || verb == "SELECT" && INTO.is_match(&upper))
}

pub fn danger(statement: &str) -> Option<String> {
    static VERBS: LazyLock<Fancy> = LazyLock::new(|| {
        Fancy::new(&format!(r"(?i)(?<!FOR{SPACE})\b(DELETE|UPDATE|DROP|TRUNCATE)\b"))
            .expect("a pattern")
    });
    static DYNAMIC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"(?is)EXECUTE{SPACE}+IMMEDIATE{SPACE}+'{SPACE}*(DROP|TRUNCATE)\b"))
            .expect("a pattern")
    });
    if is_block(statement) {
        let body = stripped(statement);
        for part in body.split(';').filter(|it| !it.is_empty()) {
            let Ok(Some(found)) = VERBS.find(part) else { continue };
            if let Some(said) = plain_danger(&part[found.start()..]) {
                return Some(said);
            }
        }
        if DYNAMIC.is_match(statement) {
            return Some("It runs a DROP or TRUNCATE as dynamic SQL.".into());
        }
        return None;
    }
    plain_danger(statement)
}

fn plain_danger(statement: &str) -> Option<String> {
    static WHERE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bWHERE\b").expect("a pattern"));
    let words = words(statement, 4);
    let verb = words.first()?;
    let upper = stripped(statement).to_uppercase();
    match verb.as_str() {
        "DROP" => Some(format!(
            "It drops {}.",
            words.iter().skip(1).take(2).cloned().collect::<Vec<_>>().join(" ").to_lowercase()
        )),
        "TRUNCATE" => Some("It empties the table.".into()),
        "DELETE" | "UPDATE" if !WHERE.is_match(&upper) => Some(format!(
            "It has no WHERE: every row of the table is {}.",
            if verb == "DELETE" { "deleted" } else { "changed" }
        )),
        _ => None,
    }
}

pub fn subject(statement: &str) -> Option<String> {
    let words = words(statement, 2);
    if matches!(words.first().map(String::as_str), Some("DESC" | "DESCRIBE")) {
        return words.get(1).cloned();
    }
    sql::tables(&stripped(statement)).into_iter().next().map(|it| it.name)
}

/// The statement with its strings, quoted names and comments blanked.
pub fn stripped(statement: &str) -> String {
    let units = units::of(statement);
    let mut out = String::new();
    let mut i = 0;
    while i < units.len() {
        if let Some(end) = skip(&units, i) {
            let c = units[i];
            out.push_str(if c == 0x2D || c == 0x2F { " " } else { " '' " });
            i = end;
            continue;
        }
        out.push_str(&units::text(&units, i, i + 1));
        i += 1;
    }
    out
}

/// What the server is sent for a console's statement: SQL without its `;`, a
/// block as written with its last `;`, EXEC as the block SQL*Plus makes of it.
pub fn prepared(statement: &str) -> String {
    let mut text = units::trim_space(statement).to_string();
    let first = words(&text, 1).into_iter().next().unwrap_or_default();
    if first == "EXEC" || first == "EXECUTE" {
        let call: String = text.chars().skip(first.chars().count()).collect();
        let call = units::trim_space(&call);
        let bare = call.strip_suffix(';').unwrap_or(call);
        return format!("BEGIN {bare}; END;");
    }
    if is_block(&text) {
        return if text.ends_with(';') { text } else { format!("{text};") };
    }
    while let Some(rest) = text.strip_suffix(';') {
        text = units::trim_space(rest).to_string();
    }
    text
}

/// `DESC [owner.]name`: the object asked about, as the dictionary spells it.
pub fn described(statement: &str) -> Option<(Option<String>, String)> {
    let words = words(statement, 1);
    let first = words.first().filter(|it| *it == "DESC" || *it == "DESCRIBE")?;
    let text = units::trim_space(statement);
    let rest: String = text.chars().skip(first.chars().count()).collect();
    let mut rest = units::trim_space(&rest).to_string();
    while rest.ends_with(';') {
        rest.pop();
    }
    let parts = split_name(&rest);
    if parts.is_empty() || parts.len() > 2 {
        return None;
    }
    Some(((parts.len() == 2).then(|| parts[0].clone()), parts[parts.len() - 1].clone()))
}

/// `a."b c"` → ["A", "b c"].
pub fn split_name(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut was_quoted) = (false, false);
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
            was_quoted = true;
        } else if c == '.' && !quoted {
            parts.push(if was_quoted {
                std::mem::take(&mut current)
            } else {
                std::mem::take(&mut current).to_uppercase()
            });
            was_quoted = false;
        } else if !c.is_whitespace() || quoted {
            current.push(c);
        }
    }
    if !current.is_empty() {
        parts.push(if was_quoted { current } else { current.to_uppercase() });
    }
    parts
}

/// A name as SQL writes it: bare when the dictionary's spelling is what an
/// unquoted name becomes, else quoted.
pub fn quoted(name: &str) -> String {
    static PLAIN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A[A-Z][A-Z0-9_$#]*\z").expect("a pattern"));
    if PLAIN.is_match(name) { name.into() } else { format!("\"{}\"", name.replace('"', "\"\"")) }
}

/// The panel's Select Top.
pub fn browse(table: &CatalogTable, limit: usize) -> String {
    format!(
        "SELECT * FROM {}.{} FETCH FIRST {limit} ROWS ONLY;",
        quoted(&table.schema),
        quoted(&table.name)
    )
}

/// A column's type as DESC says it: VARCHAR2(100 CHAR), NUMBER(10,2)…
pub fn type_name(
    kind: &str,
    length: Option<i64>,
    precision: Option<i64>,
    scale: Option<i64>,
    char_length: Option<i64>,
    char_used: Option<&str>,
) -> String {
    match kind {
        "VARCHAR2" | "NVARCHAR2" | "CHAR" | "NCHAR" => {
            let national = kind.starts_with('N');
            let n = if national || char_used == Some("C") { char_length } else { length }
                .or(length)
                .unwrap_or(0);
            format!("{kind}({n}{})", if char_used == Some("C") && !national { " CHAR" } else { "" })
        }
        "RAW" => format!("RAW({})", length.unwrap_or(0)),
        "NUMBER" => match precision {
            None => if scale == Some(0) { "INTEGER" } else { "NUMBER" }.into(),
            Some(precision) => match scale {
                Some(0) | None => format!("NUMBER({precision})"),
                Some(scale) => format!("NUMBER({precision},{scale})"),
            },
        },
        "FLOAT" => precision.map_or("FLOAT".into(), |it| format!("FLOAT({it})")),
        _ => kind.into(),
    }
}

// MARK: Addresses

/// What a pasted Easy Connect string or URL says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub host: String,
    pub port: Option<i64>,
    /// A service name, or a SID (`sid` true).
    pub service: String,
    pub sid: bool,
    pub tls: bool,
    pub user: Option<String>,
    pub password: Option<String>,
}

pub fn parse_address(text: &str) -> Option<Address> {
    static HOST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A[A-Za-z0-9._:\-]+\z").expect("a pattern"));
    let mut text = units::trim_space(text).to_string();
    if text.is_empty() || text.contains('(') {
        return None;
    }
    let (mut user, mut password) = (None, None);
    for prefix in ["jdbc:oracle:thin:", "jdbc:oracle:"] {
        if text.to_lowercase().starts_with(prefix) {
            text = text.chars().skip(prefix.chars().count()).collect();
        }
    }
    // `user/password@` or `user@` in front; the last `@`.
    if let Some(at) = text.rfind('@') {
        let login = text[..at].to_string();
        text = text[at + 1..].to_string();
        if !login.is_empty() {
            match login.find('/') {
                Some(slash) => {
                    user = Some(login[..slash].to_string());
                    password = Some(login[slash + 1..].to_string());
                }
                None => user = Some(login),
            }
        }
    }
    let mut tls = false;
    if let Some(scheme) = text.find("://") {
        tls = text[..scheme].to_lowercase() == "tcps";
        text = text[scheme + 3..].to_string();
    }
    if let Some(rest) = text.strip_prefix("//") {
        text = rest.to_string();
    }
    if let Some(query) = text.find('?') {
        text.truncate(query);
    }
    let slash = text.find('/');
    let place = text[..slash.unwrap_or(text.len())].to_string();
    let mut service = slash.map_or(String::new(), |it| text[it + 1..].to_string());
    if let Some(colon) = service.find(':') {
        service.truncate(colon);
    }
    if let Some(instance) = service.find('/') {
        service.truncate(instance);
    }
    let mut port = None;
    let mut sid = false;
    let host;
    if let Some(inner) = place.strip_prefix('[')
        && let Some(close) = inner.find(']')
    {
        host = inner[..close].to_string();
        port = inner[close + 1..].strip_prefix(':').and_then(|it| it.parse().ok());
    } else {
        let parts: Vec<&str> = place.split(':').collect();
        host = parts[0].to_string();
        if parts.len() > 1 {
            port = parts[1].parse().ok();
        }
        if parts.len() == 3 && slash.is_none() && !parts[2].is_empty() {
            service = parts[2].to_string();
            sid = true;
        }
    }
    if host.is_empty() || !HOST.is_match(&host) {
        return None;
    }
    Some(Address { host, port, service, sid, tls, user, password })
}

// MARK: Values

/// NUMBER's bytes, exactly as written.
pub fn number(bytes: &[u8]) -> Option<String> {
    let first = *bytes.first()?;
    let positive = first & 0x80 != 0;
    if bytes.len() == 1 {
        return Some(
            if first == 0x80 {
                "0"
            } else if positive {
                "Infinity"
            } else {
                "-Infinity"
            }
            .into(),
        );
    }
    if positive && first == 0xFF && bytes.len() == 2 && bytes[1] == 101 {
        return Some("Infinity".into());
    }
    let exponent_byte = if positive { first } else { !first };
    let exponent = i64::from(exponent_byte) - 193;
    let mut mantissa: Vec<u8> = bytes[1..].to_vec();
    if !positive && mantissa.last() == Some(&102) {
        mantissa.pop();
    }
    let mut digits: Vec<u8> = Vec::new();
    let mut point = exponent * 2 + 2;
    for (index, byte) in mantissa.iter().enumerate() {
        let value = if positive { i64::from(*byte) - 1 } else { 101 - i64::from(*byte) };
        if !(0..=99).contains(&value) {
            return None;
        }
        let (tens, ones) = ((value / 10) as u8, (value % 10) as u8);
        if index == 0 && tens == 0 {
            point -= 1;
        } else {
            digits.push(tens);
        }
        digits.push(ones);
    }
    while digits.last() == Some(&0) && digits.len() as i64 > point.max(1) {
        digits.pop();
    }
    while digits.len() > 1 && digits.first() == Some(&0) && point > 1 {
        digits.remove(0);
        point -= 1;
    }
    let text: String = digits.iter().map(|it| it.to_string()).collect();
    let mut out = if point <= 0 {
        format!("0.{}{text}", "0".repeat((-point) as usize))
    } else if point >= digits.len() as i64 {
        format!("{text}{}", "0".repeat((point - digits.len() as i64) as usize))
    } else {
        format!("{}.{}", &text[..point as usize], &text[point as usize..])
    };
    if out.contains('.') {
        while out.ends_with('0') {
            out.pop();
        }
        if out.ends_with('.') {
            out.pop();
        }
    }
    Some(format!("{}{out}", if positive || out == "0" { "" } else { "-" }))
}

fn pad(value: i64, width: usize) -> String {
    format!("{value:0width$}")
}

fn fraction(nanos: i64) -> String {
    if nanos <= 0 {
        return String::new();
    }
    let digits = pad(nanos, 9);
    format!(".{}", digits.trim_end_matches('0'))
}

/// DATE (7 bytes), TIMESTAMP (11), TIMESTAMP WITH TIME ZONE (13).
pub fn date_time(bytes: &[u8], with_zone: bool) -> Option<String> {
    if bytes.len() < 7 {
        return None;
    }
    let mut year = (i64::from(bytes[0]) - 100) * 100 + i64::from(bytes[1]) - 100;
    let mut month = i64::from(bytes[2]);
    let mut day = i64::from(bytes[3]);
    let mut hour = i64::from(bytes[4]) - 1;
    let mut minute = i64::from(bytes[5]) - 1;
    let second = i64::from(bytes[6]) - 1;
    let nanos = if bytes.len() >= 11 {
        bytes[7..11].iter().fold(0i64, |sum, it| (sum << 8) | i64::from(*it))
    } else {
        0
    };
    let mut zone = String::new();
    if with_zone && bytes.len() >= 13 {
        if bytes[11] & 0x80 != 0 {
            zone = " UTC".into();
        } else {
            let offset = (i64::from(bytes[11]) - 20) * 60 + i64::from(bytes[12]) - 60;
            // The bytes are UTC: moved to the zone's own clock.
            if offset != 0
                && let (Ok(y), Ok(m), Ok(d), Ok(h), Ok(n)) = (
                    i16::try_from(year),
                    i8::try_from(month),
                    i8::try_from(day),
                    i8::try_from(hour),
                    i8::try_from(minute),
                )
                && let Ok(utc) = jiff::civil::DateTime::new(y, m, d, h, n, 0, 0)
                && let Ok(local) = utc.checked_add(jiff::Span::new().minutes(offset))
            {
                (year, month, day, hour, minute) = (
                    i64::from(local.year()),
                    i64::from(local.month()),
                    i64::from(local.day()),
                    i64::from(local.hour()),
                    i64::from(local.minute()),
                );
            }
            let sign = if offset < 0 { "-" } else { "+" };
            zone = format!(" {sign}{}:{}", pad(offset.abs() / 60, 2), pad(offset.abs() % 60, 2));
        }
    }
    let mut text = format!(
        "{}{}-{}-{}",
        if year < 0 { "-" } else { "" },
        pad(year.abs(), 4),
        pad(month, 2),
        pad(day, 2)
    );
    if bytes.len() > 7 || hour != 0 || minute != 0 || second != 0 {
        text.push_str(&format!(
            " {}:{}:{}{}",
            pad(hour, 2),
            pad(minute, 2),
            pad(second, 2),
            fraction(nanos)
        ));
    }
    Some(text + &zone)
}

/// INTERVAL DAY TO SECOND (11 bytes) and YEAR TO MONTH (5), as Oracle writes them.
pub fn interval(bytes: &[u8], year_to_month: bool) -> Option<String> {
    let int32 =
        |slice: &[u8]| slice.iter().fold(0i64, |sum, it| (sum << 8) | i64::from(*it)) - 0x8000_0000;
    if year_to_month {
        if bytes.len() < 5 {
            return None;
        }
        let years = int32(&bytes[0..4]);
        let months = i64::from(bytes[4]) - 60;
        let negative = years < 0 || months < 0;
        return Some(format!(
            "{}{}-{}",
            if negative { "-" } else { "+" },
            years.abs(),
            pad(months.abs(), 2)
        ));
    }
    if bytes.len() < 11 {
        return None;
    }
    let days = int32(&bytes[0..4]);
    let (hours, minutes, seconds) =
        (i64::from(bytes[4]) - 60, i64::from(bytes[5]) - 60, i64::from(bytes[6]) - 60);
    let nanos = int32(&bytes[7..11]);
    let negative = days < 0 || hours < 0 || minutes < 0 || seconds < 0 || nanos < 0;
    Some(format!(
        "{}{} {}:{}:{}{}",
        if negative { "-" } else { "+" },
        days.abs(),
        pad(hours.abs(), 2),
        pad(minutes.abs(), 2),
        pad(seconds.abs(), 2),
        fraction(nanos.abs())
    ))
}

/// RAW and a BLOB's start: upper-case hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|it| format!("{it:02X}")).collect()
}
