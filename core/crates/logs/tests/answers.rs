//! A log read and kept as Swift's `LogLine`, `LogFeed`, `LogErrors` and
//! `LogFileLinks` do (`Tests/Answers/logs`).

use std::time::Instant;

use overterm_answers::{load, text, texts};
use overterm_logs::errors::{self, Entry};
use overterm_logs::feed::{self, LogFeed};
use overterm_logs::file_links::{self, LogLinkPlace, Mount};
use overterm_logs::stamp;
use overterm_logs::{Level, LogLine, Stream, inline_level, lines_of, strip_ansi};
use serde_json::{Value, json};

fn line_json(line: &LogLine) -> Value {
    json!({
        "stream": if line.stream == Stream::Stderr { "stderr" } else { "stdout" },
        "timestamp": line.timestamp,
        "level": line.level.map(Level::name),
        "message": line.message,
        "fields": line.fields.iter().map(|(key, value)| json!([key, value])).collect::<Vec<_>>(),
        "source": line.source,
        "container": line.container,
        "plain": line.plain(),
        "bytes": line.bytes(),
    })
}

fn stream(input: &Value) -> Stream {
    if text(input, "stream") == "stderr" { Stream::Stderr } else { Stream::Stdout }
}

#[test]
fn a_line_parsed() {
    let answers = load("logs", "parse");
    answers.check(|input| {
        line_json(&LogLine::parse(
            text(input, "raw"),
            stream(input),
            input["timestamps"].as_bool().expect("timestamps"),
            input["source"].as_str(),
            input["container"].as_str(),
        ))
    });
    answers.survives("raw", 64, |raw| LogLine::parse(raw, Stream::Stdout, true, None, None));
}

#[test]
fn a_chunk_as_lines() {
    let answers = load("logs", "lines-of");
    answers.check(|input| {
        let lines = lines_of(
            text(input, "text"),
            stream(input),
            input["timestamps"].as_bool().expect("timestamps"),
            input["source"].as_str(),
            input["container"].as_str(),
        );
        json!(lines.iter().map(line_json).collect::<Vec<_>>())
    });
    answers.survives("text", 64, |text| lines_of(text, Stream::Stdout, true, None, None));
}

#[test]
fn levels() {
    load("logs", "level-of").check(|input| json!(Level::of(text(input, "word")).map(Level::name)));
    let inline = load("logs", "inline-level");
    inline.check(|input| json!(inline_level(text(input, "line")).map(Level::name)));
    inline.survives("line", 64, inline_level);
    let ansi = load("logs", "strip-ansi");
    ansi.check(|input| json!(strip_ansi(text(input, "text"))));
    ansi.survives("text", 64, strip_ansi);
}

#[test]
fn stamps() {
    let sortable = load("logs", "sortable");
    sortable.check(|input| json!(stamp::sortable(text(input, "stamp"))));
    sortable.survives("stamp", 64, stamp::sortable);
    let seconds = load("logs", "seconds");
    seconds.check(|input| json!(stamp::seconds(text(input, "stamp"))));
    seconds.survives("stamp", 64, stamp::seconds);
}

/// `[timestamp, level, message, source]`
fn line(entry: &Value) -> LogLine {
    LogLine {
        timestamp: entry[0].as_str().map(str::to_owned),
        level: entry[1].as_str().and_then(Level::of),
        message: entry[2].as_str().expect("a message").to_owned(),
        source: entry[3].as_str().map(str::to_owned),
        ..LogLine::default()
    }
}

fn lines(value: &Value) -> Vec<LogLine> {
    value.as_array().expect("lines").iter().map(line).collect()
}

fn messages(lines: &[LogLine]) -> Value {
    json!(lines.iter().map(|line| &line.message).collect::<Vec<_>>())
}

#[test]
fn merged_and_trimmed() {
    load("logs", "merged")
        .check(|input| messages(&feed::merged(&lines(&input["a"]), &lines(&input["b"]))));
    load("logs", "trimmed").check(|input| {
        let keep = input["keep"].as_u64().expect("keep") as usize;
        let keep_each = input["keepEach"].as_u64().expect("keepEach") as usize;
        feed::trimmed(&lines(&input["lines"]), keep, keep_each)
            .map_or(Value::Null, |kept| messages(&kept))
    });
}

/// Swift's `made`: `line <n>` at `n` nanoseconds past ten, or `size` b's.
fn made(number: u64, source: Option<&str>, size: Option<usize>) -> LogLine {
    LogLine {
        timestamp: Some(format!("2026-12-25T10:00:00.{number:09}Z")),
        message: size.map_or_else(|| format!("line {number}"), |size| "b".repeat(size)),
        source: source.map(str::to_owned),
        ..LogLine::default()
    }
}

fn state(feed: &LogFeed) -> Value {
    let shown: Vec<String> = feed
        .lines()
        .iter()
        .map(|line| {
            let count = line.message.chars().count();
            if count > 40 {
                format!("{}×{count}", line.message.chars().next().unwrap_or(' '))
            } else {
                line.message.clone()
            }
        })
        .collect();
    let pairs: Vec<Value> =
        feed.ids().iter().zip(&shown).map(|(id, message)| json!([id, message])).collect();
    let mut sources = serde_json::Map::new();
    for line in feed.lines() {
        let key = line.source.clone().unwrap_or_default();
        let count = sources.get(&key).and_then(Value::as_u64).unwrap_or(0);
        sources.insert(key, json!(count + 1));
    }
    json!({
        "count": feed.lines().len(),
        "head": pairs.iter().take(12).collect::<Vec<_>>(),
        "tail": pairs[pairs.len().saturating_sub(12)..].to_vec(),
        "bytes": feed.lines().iter().map(LogLine::bytes).sum::<usize>(),
        "idsSum": feed.ids().iter().sum::<u64>(),
        "sources": sources,
        "revision": feed.revision(),
        "prepended": feed.prepended(),
    })
}

#[test]
fn a_feed_after_its_operations() {
    load("logs", "feed").check(|input| {
        let mut feed = LogFeed::new();
        let now = Instant::now();
        for operation in input["operations"].as_array().expect("operations") {
            let added = match operation.get("make") {
                Some(spec) => {
                    let from = spec["from"].as_u64().expect("from");
                    let count = spec["count"].as_u64().expect("count");
                    (from..from + count)
                        .map(|n| {
                            made(
                                n,
                                spec["source"].as_str(),
                                spec["size"].as_u64().map(|size| size as usize),
                            )
                        })
                        .collect()
                }
                None => operation.get("lines").map(lines).unwrap_or_default(),
            };
            match text(operation, "op") {
                "append" => feed.append(added),
                "merge" => feed.merge(added),
                "prepend" => feed.prepend(added, now),
                "insertOlder" => feed.insert_older(added, now),
                "clear" => feed.clear(),
                other => panic!("no such operation: {other}"),
            }
        }
        state(&feed)
    });
}

fn pin_json(pin: Option<errors::Pin>) -> Value {
    pin.map_or(
        Value::Null,
        |pin| json!({"title": pin.title, "lines": pin.lines, "marked": pin.marked}),
    )
}

#[test]
fn errors_and_pins() {
    load("logs", "errors-recent").check(|input| {
        let limit = input["limit"].as_u64().expect("limit") as usize;
        let found = errors::recent(&lines(&input["lines"]), limit);
        json!(
            found
                .iter()
                .map(|entry| json!({"index": entry.index, "message": entry.line.message, "label": entry.label()}))
                .collect::<Vec<_>>()
        )
    });
    load("logs", "pin").check(|input| {
        let entry = Entry {
            index: input["entryIndex"].as_u64().expect("an index") as usize,
            line: line(&input["entry"]),
        };
        let around = input["around"].as_u64().expect("around") as usize;
        pin_json(errors::pin(&entry, &lines(&input["lines"]), around))
    });
    let times = load("logs", "time-of-day");
    times.check(|input| json!(errors::time_of_day(text(input, "stamp"))));
    times.survives("stamp", 64, errors::time_of_day);
    let pins = load("logs", "pin-text");
    pins.check(|input| pin_json(errors::pin_text(text(input, "text"))));
    pins.survives("text", 64, errors::pin_text);
}

#[test]
fn pins_past_the_most_drop_the_oldest() {
    let mut pins = Vec::new();
    for number in 0..5 {
        pins = errors::adding(errors::pin_text(&format!("line {number}")).expect("a pin"), &pins);
    }
    assert_eq!(pins.len(), errors::MAX_PINS);
    assert_eq!(pins.last().expect("a pin").lines, ["line 4"]);
    assert_eq!(pins[0].lines, ["line 2"]);
}

fn mounts(value: &Value) -> Vec<Mount> {
    value
        .as_array()
        .expect("mounts")
        .iter()
        .map(|pair| {
            Mount::new(
                pair[0].as_str().expect("a destination"),
                pair[1].as_str().expect("a source"),
            )
        })
        .collect()
}

/// A UTF-16 offset as a byte offset (past the end, as many bytes past it).
fn byte_offset(line: &str, units: usize) -> usize {
    let mut counted = 0;
    for (at, c) in line.char_indices() {
        if counted >= units {
            return at;
        }
        counted += c.len_utf16();
    }
    line.len() + units.saturating_sub(counted)
}

#[test]
fn paths_in_a_line() {
    let tokens = load("logs", "file-tokens");
    tokens.check(|input| json!(file_links::tokens(text(input, "line"))));
    tokens.survives("line", 64, file_links::tokens);
    load("logs", "file-token-at").check(|input| {
        let line = text(input, "line");
        let offset = byte_offset(line, input["offset"].as_u64().expect("an offset") as usize);
        json!(file_links::token_at(offset, line))
    });
    load("logs", "file-mapped")
        .check(|input| json!(file_links::mapped(text(input, "path"), &mounts(&input["mounts"]))));
    load("logs", "file-candidates").check(|input| {
        let place = &input["place"];
        let place = LogLinkPlace::new(
            place["checkout"].as_str(),
            true,
            mounts(&place["mounts"]),
            text(place, "home"),
        );
        json!(file_links::candidates(text(input, "path"), &place))
    });
    load("logs", "file-allowed").check(|input| {
        let mut place =
            LogLinkPlace::new(input["checkout"].as_str(), true, Vec::new(), "/Users/me");
        place.mounts = mounts(&input["mounts"]);
        json!(file_links::allowed(text(input, "file"), &place))
    });
    let normalized = load("logs", "file-normalized");
    normalized.check(|input| json!(file_links::normalized(text(input, "path"))));
    normalized.survives("path", 64, file_links::normalized);
    load("logs", "file-matching-tail").check(|input| {
        let parts = texts(input, "parts");
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        json!(file_links::matching_tail(text(input, "path"), &parts))
    });
    load("logs", "link-place").check(|input| {
        let place = LogLinkPlace::new(
            input["checkout"].as_str(),
            input["known"].as_bool().expect("known"),
            mounts(&input["mounts"]),
            text(input, "home"),
        );
        json!({
            "checkout": place.checkout,
            "known": place.checkout_known,
            "mounts": place.mounts.iter().map(|mount| json!([mount.destination, mount.source])).collect::<Vec<_>>(),
            "empty": place.is_empty(),
        })
    });
    let splits = load("logs", "file-link-split");
    splits.check(|input| match file_links::split(text(input, "text")) {
        Some((path, line)) => json!([path, line]),
        None => json!([null, null]),
    });
    splits.survives("text", 64, file_links::split);
}
