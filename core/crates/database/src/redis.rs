//! Redis as the database client reads it, without a server: RESP's values, a
//! command line as redis-cli splits it, which commands only read and which
//! destroy, a console's commands, a reply as the grid's rows, and completion.
//! Swift's `RedisValue`, `RedisProtocol`, `RedisCommandLine`, `RedisText`,
//! `RedisResult` and `RedisCompletion`.

use std::fmt;
use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::completion::{Candidate, CandidateKind};
use crate::result::{DatabaseError, QueryResult};
use crate::units;

/// One RESP value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Simple(String),
    Error(String),
    Integer(i64),
    /// `None`: RESP's null bulk string.
    Bulk(Option<Vec<u8>>),
    /// `None`: RESP's null array.
    Array(Option<Vec<Value>>),
}

impl Value {
    /// What redis-cli would print for it, on one line.
    pub fn text(&self) -> Option<String> {
        match self {
            Value::Simple(it) | Value::Error(it) => Some(it.clone()),
            Value::Integer(n) => Some(n.to_string()),
            Value::Bulk(data) => data.as_deref().map(bytes_text),
            Value::Array(items) => items.as_ref().map(|items| {
                format!(
                    "[{}]",
                    items
                        .iter()
                        .map(|it| it.text().unwrap_or_else(|| "nil".into()))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }),
        }
    }
}

/// Bytes as text: UTF-8, else redis-cli's escapes (`\xff`).
pub fn bytes_text(data: &[u8]) -> String {
    match std::str::from_utf8(data) {
        Ok(text) => text.to_string(),
        Err(_) => data
            .iter()
            .map(|&byte| {
                if (0x20..=0x7E).contains(&byte) && byte != 0x5C {
                    char::from(byte).to_string()
                } else {
                    format!("\\x{byte:02x}")
                }
            })
            .collect(),
    }
}

/// What a reply or a line couldn't be read as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Malformed(pub String);

impl fmt::Display for Malformed {
    /// As Swift prints its error: `malformed("…")`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "malformed({:?})", self.0)
    }
}

impl std::error::Error for Malformed {}

/// A command as RESP sends it: an array of bulk strings.
pub fn encode(arguments: &[String]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", arguments.len()).into_bytes();
    for argument in arguments {
        out.extend_from_slice(format!("${}\r\n", argument.len()).as_bytes());
        out.extend_from_slice(argument.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// One value from the front of `bytes`, and how many bytes it took — `None`
/// while it hasn't all arrived.
pub fn decode(bytes: &[u8]) -> Result<Option<(Value, usize)>, Malformed> {
    decode_from(bytes, 0)
}

fn decode_from(bytes: &[u8], start: usize) -> Result<Option<(Value, usize)>, Malformed> {
    if start >= bytes.len() {
        return Ok(None);
    }
    let line = |index: usize| -> Option<(String, usize)> {
        let mut i = index;
        while i + 1 < bytes.len() {
            if bytes[i] == 0x0D && bytes[i + 1] == 0x0A {
                return Some((String::from_utf8_lossy(&bytes[index..i]).into_owned(), i + 2));
            }
            i += 1;
        }
        None
    };
    let kind = bytes[start];
    let Some((header, next)) = line(start + 1) else { return Ok(None) };
    let number =
        |what: &str| header.parse::<i64>().map_err(|_| Malformed(format!("{what} {header}")));
    Ok(match kind {
        b'+' => Some((Value::Simple(header.clone()), next - start)),
        b'-' => Some((Value::Error(header.clone()), next - start)),
        b':' => Some((Value::Integer(number("integer")?), next - start)),
        b'$' => {
            let length = number("bulk length")?;
            if length < 0 {
                return Ok(Some((Value::Bulk(None), next - start)));
            }
            let length = usize::try_from(length).unwrap_or(usize::MAX);
            if next.saturating_add(length).saturating_add(2) > bytes.len() {
                return Ok(None);
            }
            Some((
                Value::Bulk(Some(bytes[next..next + length].to_vec())),
                next + length + 2 - start,
            ))
        }
        b'*' => {
            let count = number("array length")?;
            if count < 0 {
                return Ok(Some((Value::Array(None), next - start)));
            }
            let mut items = Vec::new();
            let mut at = next;
            for _ in 0..count {
                let Some((item, used)) = decode_from(bytes, at)? else { return Ok(None) };
                items.push(item);
                at += used;
            }
            Some((Value::Array(Some(items)), at - start))
        }
        _ => return Err(Malformed(format!("type byte {kind}"))),
    })
}

fn first_char(grapheme: &str) -> char {
    grapheme.chars().next().unwrap_or(' ')
}

/// Swift's `Character.hexDigitValue`: ASCII's and the fullwidth forms.
fn hex_value(grapheme: &str) -> Option<u8> {
    let mut chars = grapheme.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let value = match c {
        '0'..='9' => c as u32 - '0' as u32,
        'a'..='f' => c as u32 - 'a' as u32 + 10,
        'A'..='F' => c as u32 - 'A' as u32 + 10,
        '\u{FF10}'..='\u{FF19}' => c as u32 - 0xFF10,
        '\u{FF21}'..='\u{FF26}' => c as u32 - 0xFF21 + 10,
        '\u{FF41}'..='\u{FF46}' => c as u32 - 0xFF41 + 10,
        _ => return None,
    };
    u8::try_from(value).ok()
}

/// A command line as redis-cli splits it: words, "double quotes" with `\n`
/// `\t` `\"` `\\` `\xHH`, 'single quotes' with `\'` only.
pub fn words(line: &str) -> Result<Vec<String>, Malformed> {
    let chars: Vec<&str> = line.graphemes(true).collect();
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == "\"" || c == "'" {
            let quote = c;
            in_word = true;
            i += 1;
            let mut closed = false;
            while i < chars.len() {
                let d = chars[i];
                if d == quote {
                    closed = true;
                    i += 1;
                    break;
                }
                if d == "\\" && i + 1 < chars.len() {
                    let e = chars[i + 1];
                    if quote == "'" {
                        if e == "'" {
                            current.push('\'');
                            i += 2;
                            continue;
                        }
                    } else {
                        match e {
                            "n" => current.push('\n'),
                            "r" => current.push('\r'),
                            "t" => current.push('\t'),
                            "x" if i + 3 < chars.len() => {
                                if let (Some(high), Some(low)) =
                                    (hex_value(chars[i + 2]), hex_value(chars[i + 3]))
                                {
                                    current.push(char::from((high << 4) | low));
                                    i += 4;
                                    continue;
                                }
                                current.push_str(e);
                            }
                            _ => current.push_str(e),
                        }
                        i += 2;
                        continue;
                    }
                }
                current.push_str(d);
                i += 1;
            }
            if !closed {
                return Err(Malformed("unbalanced quotes".into()));
            }
            // A closing quote must end the word, as redis-cli has it.
            if i < chars.len() && !first_char(chars[i]).is_whitespace() {
                return Err(Malformed("closing quote must be followed by a space".into()));
            }
            continue;
        }
        if first_char(c).is_whitespace() {
            if in_word {
                words.push(std::mem::take(&mut current));
                in_word = false;
            }
        } else {
            current.push_str(c);
            in_word = true;
        }
        i += 1;
    }
    if in_word {
        words.push(current);
    }
    Ok(words)
}

/// A key as a command line writes it: bare when it can be.
pub fn quoted(key: &str) -> String {
    let plain = !key.is_empty()
        && key.chars().all(|c| !c.is_whitespace() && c != '"' && c != '\'' && c != '\\');
    if plain {
        return key.to_string();
    }
    format!("\"{}\"", key.replace('\\', "\\\\").replace('"', "\\\""))
}

// MARK: A console's text

fn is_line_end(unit: u16) -> bool {
    matches!(unit, 0x0A | 0x0D | 0x85 | 0x2028 | 0x2029)
}

/// Foundation's `lineRange(for:)` at `at`: the line's start, and its end past
/// its line end (`\r\n` one).
fn line_range(units: &[u16], at: usize) -> Range<usize> {
    let mut start = at.min(units.len());
    if start > 0 && start < units.len() && units[start] == 0x0A && units[start - 1] == 0x0D {
        start -= 1;
    }
    while start > 0 && !is_line_end(units[start - 1]) {
        start -= 1;
    }
    let mut end = at.min(units.len());
    while end < units.len() && !is_line_end(units[end]) {
        end += 1;
    }
    if end < units.len() {
        end += if units[end] == 0x0D && end + 1 < units.len() && units[end + 1] == 0x0A {
            2
        } else {
            1
        };
    }
    start..end
}

/// Foundation's `whitespaces`: Unicode's spaces and the tab.
fn trim_blanks(text: &str) -> &str {
    text.trim_matches(|c| {
        matches!(
            c,
            '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
    })
}

/// Each command: a line with something on it, `#` lines skipped. UTF-16
/// ranges, without the line's end.
pub fn statements(text: &str) -> Vec<Range<usize>> {
    let units = units::of(text);
    let mut found = Vec::new();
    let mut start = 0;
    while start < units.len() {
        let mut end = start;
        while end < units.len() && !is_line_end(units[end]) {
            end += 1;
        }
        let line = units::text(&units, start, end);
        let trimmed = trim_blanks(&line);
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            found.push(start..end);
        }
        start = if end < units.len()
            && units[end] == 0x0D
            && end + 1 < units.len()
            && units[end + 1] == 0x0A
        {
            end + 2
        } else {
            end + 1
        };
    }
    found
}

/// The command on the caret's line, if it has one.
pub fn statement_at(caret: usize, text: &str) -> Option<Range<usize>> {
    let units = units::of(text);
    if caret > units.len() {
        return None;
    }
    let line = line_range(&units, caret.min(units.len().saturating_sub(1)));
    let mut end = line.end;
    while end > line.start && is_line_end(units[end - 1]) {
        end -= 1;
    }
    let content = units::text(&units, line.start, end);
    let content = trim_blanks(&content);
    if content.is_empty() || content.starts_with('#') { None } else { Some(line.start..end) }
}

/// Commands that are named with their subcommand.
pub const WITH_SUBCOMMAND: [&str; 11] = [
    "CONFIG", "CLIENT", "OBJECT", "MEMORY", "SCRIPT", "FUNCTION", "CLUSTER", "XINFO", "COMMAND",
    "ACL", "PUBSUB",
];

/// Commands that only read: everything else is refused on a read-only connection.
pub const READS: &[&str] = &[
    "GET",
    "MGET",
    "GETRANGE",
    "STRLEN",
    "EXISTS",
    "TYPE",
    "TTL",
    "PTTL",
    "EXPIRETIME",
    "KEYS",
    "SCAN",
    "RANDOMKEY",
    "DBSIZE",
    "HGET",
    "HMGET",
    "HGETALL",
    "HKEYS",
    "HVALS",
    "HLEN",
    "HEXISTS",
    "HSTRLEN",
    "HSCAN",
    "HRANDFIELD",
    "LRANGE",
    "LLEN",
    "LINDEX",
    "LPOS",
    "SMEMBERS",
    "SCARD",
    "SISMEMBER",
    "SMISMEMBER",
    "SRANDMEMBER",
    "SSCAN",
    "SINTER",
    "SUNION",
    "SDIFF",
    "ZRANGE",
    "ZREVRANGE",
    "ZRANGEBYSCORE",
    "ZREVRANGEBYSCORE",
    "ZRANGEBYLEX",
    "ZSCORE",
    "ZMSCORE",
    "ZCARD",
    "ZCOUNT",
    "ZRANK",
    "ZREVRANK",
    "ZSCAN",
    "ZRANDMEMBER",
    "ZLEXCOUNT",
    "XRANGE",
    "XREVRANGE",
    "XLEN",
    "XREAD",
    "XPENDING",
    "XINFO STREAM",
    "XINFO GROUPS",
    "XINFO CONSUMERS",
    "BITCOUNT",
    "GETBIT",
    "BITPOS",
    "PFCOUNT",
    "GEOPOS",
    "GEODIST",
    "GEOSEARCH",
    "GEOHASH",
    "INFO",
    "PING",
    "ECHO",
    "TIME",
    "LASTSAVE",
    "SELECT",
    "ROLE",
    "DUMP",
    "CONFIG GET",
    "CLIENT LIST",
    "CLIENT INFO",
    "CLIENT GETNAME",
    "OBJECT ENCODING",
    "OBJECT IDLETIME",
    "OBJECT FREQ",
    "MEMORY USAGE",
    "MEMORY STATS",
    "COMMAND COUNT",
    "COMMAND INFO",
    "COMMAND DOCS",
    "SLOWLOG",
    "PUBSUB CHANNELS",
    "JSON.GET",
    "JSON.TYPE",
    "JSON.MGET",
    "JSON.STRLEN",
    "JSON.ARRLEN",
    "JSON.OBJKEYS",
    // Overterm's own: a key's value, whatever its type.
    "VIEW",
];

/// A command's words, or its spaces' pieces where it isn't a line redis-cli reads.
fn loose_words(command: &str) -> Vec<String> {
    words(command).unwrap_or_else(|_| space_separated(command))
}

fn space_separated(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for grapheme in text.graphemes(true) {
        if grapheme == " " {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
        } else {
            word.push_str(grapheme);
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// The command's name, upper case — with its subcommand for those that have
/// them (CONFIG GET, CLIENT LIST).
pub fn verb(command: &str) -> String {
    let words = loose_words(command);
    let Some(first) = words.first().map(|it| it.to_uppercase()) else { return String::new() };
    if WITH_SUBCOMMAND.contains(&first.as_str()) && words.len() > 1 {
        return format!("{first} {}", words[1].to_uppercase());
    }
    first
}

pub fn only_reads(command: &str) -> bool {
    READS.contains(&verb(command).as_str())
}

/// Why a command should be asked about first; `None` when it needn't be.
pub fn danger(command: &str) -> Option<String> {
    let verb = verb(command);
    let words = words(command).unwrap_or_default();
    Some(match verb.as_str() {
        "FLUSHALL" => "FLUSHALL deletes every key in every database on this server.".into(),
        "FLUSHDB" => "FLUSHDB deletes every key in this database.".into(),
        "DEL" | "UNLINK" => {
            let keys = words.len() as i64 - 1;
            format!(
                "{verb} deletes {} for good.",
                if keys == 1 { "the key".to_string() } else { format!("{keys} keys") }
            )
        }
        "KEYS" => "KEYS walks every key and blocks the server while it does — SCAN doesn't.".into(),
        "SHUTDOWN" => "SHUTDOWN stops the server.".into(),
        "SWAPDB" => "SWAPDB swaps two whole databases.".into(),
        "CONFIG SET" | "CONFIG REWRITE" | "CONFIG RESETSTAT" => {
            format!("{verb} changes the server's configuration.")
        }
        "SCRIPT FLUSH" | "FUNCTION FLUSH" => format!("{verb} removes every script on the server."),
        "REPLICAOF" | "SLAVEOF" => format!("{verb} makes this server another's replica."),
        "DEBUG" | "MIGRATE" | "CLUSTER RESET" | "CLUSTER FAILOVER" => {
            format!("{verb} changes the server itself.")
        }
        _ => return None,
    })
}

/// What a command is about, for a tab's name: its key.
pub fn subject(command: &str) -> Option<String> {
    let words = words(command).unwrap_or_default();
    let first = words.first().map(|it| it.to_uppercase()).unwrap_or_default();
    let skip = if WITH_SUBCOMMAND.contains(&first.as_str()) { 2 } else { 1 };
    words.get(skip).cloned()
}

// MARK: A reply as rows

/// Replies that are field, value, field, value…
pub const PAIRS: [&str; 3] = ["HGETALL", "CONFIG GET", "HRANDFIELD"];

fn pairs(items: &[Value]) -> Vec<Vec<Option<String>>> {
    (0..items.len().saturating_sub(1))
        .step_by(2)
        .map(|at| vec![items[at].text(), items[at + 1].text()])
        .collect()
}

/// A reply as the grid shows it.
pub fn result(
    command: &[String],
    reply: &Value,
    limit: usize,
) -> Result<QueryResult, DatabaseError> {
    let verb = verb(&command.iter().map(|it| quoted(it)).collect::<Vec<_>>().join(" "));
    let upper: Vec<String> = command.iter().map(|it| it.to_uppercase()).collect();
    let has = |word: &str| upper.iter().any(|it| it == word);
    Ok(match reply {
        Value::Error(message) => return Err(DatabaseError::failed(message.clone())),
        Value::Simple(text) => QueryResult::said(text.clone()),
        Value::Integer(n) => {
            let mut result = QueryResult::table(&["value"], vec![vec![Some(n.to_string())]], limit);
            result.types = vec!["integer".into()];
            result
        }
        Value::Bulk(data) => {
            // INFO's sections, as a table of what it says.
            if verb == "INFO"
                && let Some(data) = data
            {
                return Ok(QueryResult::table(&["key", "value"], info(&bytes_text(data)), limit));
            }
            QueryResult::table(&["value"], vec![vec![data.as_deref().map(bytes_text)]], limit)
        }
        Value::Array(None) => QueryResult::table(&["value"], vec![vec![None]], limit),
        Value::Array(Some(items)) => {
            if PAIRS.contains(&verb.as_str()) || (verb == "HRANDFIELD" && has("WITHVALUES")) {
                return Ok(QueryResult::table(&["field", "value"], pairs(items), limit));
            }
            if verb.starts_with('Z') && has("WITHSCORES") {
                return Ok(QueryResult::table(&["member", "score"], pairs(items), limit));
            }
            if ["SCAN", "HSCAN", "SSCAN", "ZSCAN"].contains(&verb.as_str())
                && items.len() == 2
                && let Value::Array(Some(found)) = &items[1]
            {
                let mut result = match verb.as_str() {
                    "HSCAN" => QueryResult::table(&["field", "value"], pairs(found), limit),
                    "ZSCAN" => QueryResult::table(&["member", "score"], pairs(found), limit),
                    _ => QueryResult::table(
                        &["value"],
                        found.iter().map(|it| vec![it.text()]).collect(),
                        limit,
                    ),
                };
                let cursor = items[0].text();
                result.message = Some(format!(
                    "Cursor {}{}",
                    cursor.clone().unwrap_or_else(|| "0".into()),
                    if cursor.as_deref() == Some("0") {
                        " — the whole scan"
                    } else {
                        " — SCAN again from it for more"
                    }
                ));
                return Ok(result);
            }
            if ["XRANGE", "XREVRANGE"].contains(&verb.as_str()) {
                return Ok(QueryResult::table(
                    &["id", "fields"],
                    items.iter().map(stream_entry).collect(),
                    limit,
                ));
            }
            QueryResult::table(
                &["#", "value"],
                items
                    .iter()
                    .enumerate()
                    .map(|(at, it)| vec![Some((at + 1).to_string()), it.text()])
                    .collect(),
                limit,
            )
        }
    })
}

/// A stream entry: its id, and its fields as `field=value` pairs.
pub fn stream_entry(value: &Value) -> Vec<Option<String>> {
    if let Value::Array(Some(parts)) = value
        && parts.len() == 2
        && let Value::Array(Some(fields)) = &parts[1]
    {
        let pairs: Vec<String> = (0..fields.len().saturating_sub(1))
            .step_by(2)
            .map(|at| {
                format!(
                    "{}={}",
                    fields[at].text().unwrap_or_default(),
                    fields[at + 1].text().unwrap_or_default()
                )
            })
            .collect();
        return vec![parts[0].text(), Some(pairs.join(", "))];
    }
    vec![value.text(), None]
}

fn is_newline_grapheme(grapheme: &str) -> bool {
    grapheme.chars().next().is_some_and(|c| {
        matches!(c, '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    })
}

/// Lines split at every line end, empty ones left out.
fn lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for grapheme in text.graphemes(true) {
        if is_newline_grapheme(grapheme) {
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
        } else {
            line.push_str(grapheme);
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// INFO's `key:value` lines (its `# Section` headers left out).
pub fn info(text: &str) -> Vec<Vec<Option<String>>> {
    lines(text)
        .iter()
        .filter_map(|line| {
            let line = trim_blanks(line);
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (key, value) = line.split_once(':')?;
            Some(vec![Some(key.to_string()), Some(value.to_string())])
        })
        .collect()
}

/// INFO keyspace's `db0:keys=3,expires=0,…`: each database's number and keys.
pub fn keyspace(text: &str) -> Vec<(i64, i64)> {
    info(text)
        .into_iter()
        .filter_map(|row| {
            let name = row[0].as_deref()?;
            let db: i64 = name.strip_prefix("db")?.parse().ok()?;
            let fields = row[1].as_deref()?;
            let keys = fields
                .split(',')
                .find(|it| it.starts_with("keys="))
                .and_then(|it| it[5..].parse().ok())
                .unwrap_or(0);
            Some((db, keys))
        })
        .collect()
}

// MARK: Completion

/// Commands, and how each is written.
pub const COMMANDS: &[(&str, &str)] = &[
    ("GET", "key"),
    ("SET", "key value [EX seconds] [NX|XX] [KEEPTTL]"),
    ("MGET", "key [key …]"),
    ("MSET", "key value [key value …]"),
    ("INCR", "key"),
    ("INCRBY", "key increment"),
    ("DECR", "key"),
    ("APPEND", "key value"),
    ("GETRANGE", "key start end"),
    ("STRLEN", "key"),
    ("GETDEL", "key"),
    ("GETEX", "key [EX seconds|PERSIST]"),
    ("SETEX", "key seconds value"),
    ("SETNX", "key value"),
    ("DEL", "key [key …]"),
    ("UNLINK", "key [key …]"),
    ("EXISTS", "key [key …]"),
    ("TYPE", "key"),
    ("RENAME", "key newkey"),
    ("RENAMENX", "key newkey"),
    ("EXPIRE", "key seconds"),
    ("PEXPIRE", "key milliseconds"),
    ("PERSIST", "key"),
    ("TTL", "key"),
    ("PTTL", "key"),
    ("SCAN", "cursor [MATCH pattern] [COUNT count] [TYPE type]"),
    ("KEYS", "pattern"),
    ("RANDOMKEY", ""),
    ("DBSIZE", ""),
    ("SELECT", "index"),
    ("COPY", "source destination [DB index] [REPLACE]"),
    ("DUMP", "key"),
    ("HGET", "key field"),
    ("HSET", "key field value [field value …]"),
    ("HGETALL", "key"),
    ("HDEL", "key field [field …]"),
    ("HKEYS", "key"),
    ("HVALS", "key"),
    ("HLEN", "key"),
    ("HEXISTS", "key field"),
    ("HINCRBY", "key field increment"),
    ("HMGET", "key field [field …]"),
    ("HSCAN", "key cursor [MATCH pattern] [COUNT count]"),
    ("HRANDFIELD", "key [count [WITHVALUES]]"),
    ("LPUSH", "key element [element …]"),
    ("RPUSH", "key element [element …]"),
    ("LPOP", "key [count]"),
    ("RPOP", "key [count]"),
    ("LRANGE", "key start stop"),
    ("LLEN", "key"),
    ("LINDEX", "key index"),
    ("LSET", "key index element"),
    ("LREM", "key count element"),
    ("LTRIM", "key start stop"),
    ("LPOS", "key element"),
    ("LMOVE", "source destination LEFT|RIGHT LEFT|RIGHT"),
    ("SADD", "key member [member …]"),
    ("SREM", "key member [member …]"),
    ("SMEMBERS", "key"),
    ("SCARD", "key"),
    ("SISMEMBER", "key member"),
    ("SSCAN", "key cursor [MATCH pattern] [COUNT count]"),
    ("SINTER", "key [key …]"),
    ("SUNION", "key [key …]"),
    ("SDIFF", "key [key …]"),
    ("SRANDMEMBER", "key [count]"),
    ("SPOP", "key [count]"),
    ("ZADD", "key score member [score member …]"),
    ("ZREM", "key member [member …]"),
    ("ZRANGE", "key start stop [BYSCORE|BYLEX] [REV] [WITHSCORES]"),
    ("ZREVRANGE", "key start stop [WITHSCORES]"),
    ("ZRANGEBYSCORE", "key min max [WITHSCORES]"),
    ("ZSCORE", "key member"),
    ("ZINCRBY", "key increment member"),
    ("ZCARD", "key"),
    ("ZCOUNT", "key min max"),
    ("ZRANK", "key member"),
    ("ZSCAN", "key cursor [MATCH pattern] [COUNT count]"),
    ("ZPOPMIN", "key [count]"),
    ("ZPOPMAX", "key [count]"),
    ("XADD", "key * field value [field value …]"),
    ("XRANGE", "key start end [COUNT count]"),
    ("XREVRANGE", "key end start [COUNT count]"),
    ("XLEN", "key"),
    ("XDEL", "key id [id …]"),
    ("XTRIM", "key MAXLEN count"),
    ("XREAD", "[COUNT count] STREAMS key id"),
    ("XINFO", "STREAM|GROUPS|CONSUMERS key"),
    ("XGROUP", "CREATE key group id"),
    ("XPENDING", "key group"),
    ("JSON.GET", "key [path]"),
    ("JSON.SET", "key path value"),
    ("JSON.DEL", "key [path]"),
    ("JSON.TYPE", "key [path]"),
    ("PFADD", "key element [element …]"),
    ("PFCOUNT", "key [key …]"),
    ("GEOADD", "key longitude latitude member"),
    ("GEOSEARCH", "key FROMLONLAT lon lat BYRADIUS radius m"),
    ("SETBIT", "key offset value"),
    ("GETBIT", "key offset"),
    ("BITCOUNT", "key"),
    ("PUBLISH", "channel message"),
    ("PUBSUB", "CHANNELS [pattern]"),
    ("OBJECT", "ENCODING|IDLETIME|FREQ key"),
    ("MEMORY", "USAGE key"),
    ("INFO", "[section]"),
    ("CONFIG", "GET parameter"),
    ("CLIENT", "LIST|INFO|KILL"),
    ("SLOWLOG", "GET [count]"),
    ("PING", ""),
    ("ECHO", "message"),
    ("TIME", ""),
    ("ROLE", ""),
    ("FLUSHDB", "[ASYNC]"),
    ("EVAL", "script numkeys [key …] [arg …]"),
    ("VIEW", "key — Overterm's: a key's value, whatever its type"),
];

/// Commands whose first argument isn't a key.
pub const KEYLESS: [&str; 24] = [
    "SCAN",
    "KEYS",
    "SELECT",
    "INFO",
    "CONFIG",
    "CLIENT",
    "SLOWLOG",
    "PING",
    "ECHO",
    "TIME",
    "ROLE",
    "FLUSHDB",
    "FLUSHALL",
    "PUBLISH",
    "PUBSUB",
    "OBJECT",
    "MEMORY",
    "EVAL",
    "XREAD",
    "XINFO",
    "XGROUP",
    "MSET",
    "DBSIZE",
    "RANDOMKEY",
];

/// What completion found: what was typed of the word, and what is offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub typed: String,
    pub candidates: Vec<Candidate>,
}

/// The candidates for a line's text up to the caret: a command's name at its
/// start, a key where the command takes one.
pub fn complete(before: &str, keys: &[String]) -> Option<Completion> {
    let graphemes: Vec<&str> = before.graphemes(true).collect();
    let start = graphemes.iter().rposition(|g| *g == "\n").map_or(0, |at| at + 1);
    let line: String = graphemes[start..].concat();
    if trim_blanks(&line).starts_with('#') || line.contains('"') || line.contains('\'') {
        return None;
    }
    let words = space_separated(&line);
    let typing = line.graphemes(true).next_back().is_some_and(|g| !first_char(g).is_whitespace());
    let typed = if typing { words.last().cloned().unwrap_or_default() } else { String::new() };
    let position = if typing { words.len() - 1 } else { words.len() };
    let commands = COMMANDS.iter();
    if position == 0 {
        let upper = typed.to_uppercase();
        let found: Vec<Candidate> = commands
            .filter(|it| it.0.starts_with(&upper) && it.0 != upper)
            .map(|it| Candidate::new(it.0, format!("{} ", it.0), CandidateKind::Keyword, it.1))
            .collect();
        return (!found.is_empty()).then_some(Completion { typed, candidates: found });
    }
    let command = words.first()?.to_uppercase();
    if position != 1
        || KEYLESS.contains(&command.as_str())
        || !commands.clone().any(|it| it.0 == command)
    {
        return None;
    }
    let mut found: Vec<&String> =
        keys.iter().filter(|it| it.starts_with(&typed) && **it != typed).collect();
    found.sort();
    found.truncate(200);
    if found.is_empty() {
        return None;
    }
    Some(Completion {
        typed,
        candidates: found
            .into_iter()
            .map(|it| Candidate::new(it, quoted(it), CandidateKind::Table, "key"))
            .collect(),
    })
}
