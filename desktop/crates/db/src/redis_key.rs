//! One Redis key, read as its type asks (Swift's `RedisKeyModel`): its
//! type, its expiry, its length, and its value — a string's or a JSON's
//! text, a collection's rows a page at a time. A hash's, a set's or a sorted
//! set's rows can be found on the server (`HSCAN`/`SSCAN`/`ZSCAN … MATCH`).
//! Delete asks first, in the console, as any statement that destroys.

use std::sync::Arc;

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};
use overterm_database::redis::{self, Value};
use overterm_database::redis_keys::type_label;
use overterm_database_drivers::Opened;
use overterm_database_redis::RedisDriver;
use overterm_field::{Field, FieldEvent, here};
use overterm_window::{ChromeTheme, push};

/// Rows a page brings.
pub const PAGE: usize = 200;
/// A string read at most: past it, its start.
pub const TEXT_LIMIT: usize = 512 * 1024;
/// SCAN steps a page takes at most.
const STEPS: usize = 100;

/// What the page asks of its console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyEvent {
    /// Back to the keys.
    Back,
    /// UNLINK it, asked first.
    Delete(String),
    /// Read in the console (`VIEW`).
    Console(String),
}

/// A row of a collection: a hash's field and value, a list's index and
/// value, a set's member, a sorted set's member and score, a stream's id
/// and fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub cells: Vec<String>,
}

/// What a page's command reads: a type's, from where the last ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    /// A string or a JSON, whole.
    Text(Vec<String>),
    /// SCAN over the members, from a cursor.
    Scan(Vec<String>),
    /// A range by place: a list's, a sorted set's.
    Range(Vec<String>),
    /// A stream, newest first.
    Stream(Vec<String>),
}

/// A filter as SCAN's MATCH: a pattern as it is, a word anywhere.
pub fn pattern(filter: &str) -> String {
    let filter = filter.trim();
    match filter {
        "" => "*".into(),
        it if it.contains(['*', '?']) => it.into(),
        it => format!("*{it}*"),
    }
}

/// The length's command for a type (Swift's `lengthCommand`).
pub fn length_command(kind: &str, key: &str) -> Option<Vec<String>> {
    let verb = match kind {
        "string" => "STRLEN",
        "hash" => "HLEN",
        "list" => "LLEN",
        "set" => "SCARD",
        "zset" => "ZCARD",
        "stream" => "XLEN",
        _ => return None,
    };
    Some(vec![verb.into(), key.into()])
}

/// The next page's command: `rows` read so far, the scan's `cursor`, the
/// filter, whether the string is longer than it is read, the last stream id.
pub fn next_read(
    kind: &str,
    key: &str,
    (rows, cursor, filter): (usize, &str, &str),
    too_long: bool,
    last: Option<&str>,
) -> Option<Read> {
    let words = |words: &[&str]| words.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
    let (start, end) = (rows.to_string(), (rows + PAGE - 1).to_string());
    Some(match kind {
        "string" if too_long => {
            Read::Text(words(&["GETRANGE", key, "0", &(TEXT_LIMIT - 1).to_string()]))
        }
        "string" => Read::Text(words(&["GET", key])),
        "ReJSON-RL" => Read::Text(words(&["JSON.GET", key])),
        "hash" | "set" => {
            let verb = if kind == "hash" { "HSCAN" } else { "SSCAN" };
            Read::Scan(words(&[verb, key, cursor, "MATCH", &pattern(filter), "COUNT", "500"]))
        }
        "zset" if !filter.trim().is_empty() => {
            Read::Scan(words(&["ZSCAN", key, cursor, "MATCH", &pattern(filter), "COUNT", "500"]))
        }
        "zset" => Read::Range(words(&["ZRANGE", key, &start, &end, "WITHSCORES"])),
        "list" => Read::Range(words(&["LRANGE", key, &start, &end])),
        "stream" => {
            let end = last.map_or("+".to_owned(), |it| format!("({it}"));
            Read::Stream(words(&["XREVRANGE", key, &end, "-", "COUNT", &PAGE.to_string()]))
        }
        _ => return None,
    })
}

/// A SCAN's reply: its next cursor and its rows (pairs but for a set).
pub fn scanned(kind: &str, reply: &Value) -> Option<(String, Vec<Row>)> {
    let Value::Array(Some(parts)) = reply else { return None };
    let [cursor, Value::Array(Some(items))] = parts.as_slice() else { return None };
    let cursor = cursor.text().unwrap_or_else(|| "0".into());
    let text = |value: &Value| value.text().unwrap_or_default();
    let rows = match kind {
        "set" => items.iter().map(|it| Row { id: text(it), cells: vec![text(it)] }).collect(),
        _ => items
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[key, value]| Row { id: text(key), cells: vec![text(key), text(value)] })
            .collect(),
    };
    Some((cursor, rows))
}

/// A range's reply from place `start`: a list's elements by index, a
/// sorted set's members with their scores.
pub fn ranged(kind: &str, start: usize, reply: &Value) -> Option<Vec<Row>> {
    let Value::Array(Some(items)) = reply else { return None };
    let text = |value: &Value| value.text().unwrap_or_default();
    Some(match kind {
        "list" => items
            .iter()
            .enumerate()
            .map(|(at, it)| {
                let index = (start + at).to_string();
                Row { id: index.clone(), cells: vec![index, text(it)] }
            })
            .collect(),
        _ => items
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[key, value]| Row { id: text(key), cells: vec![text(key), text(value)] })
            .collect(),
    })
}

/// The columns a type's rows have.
pub fn columns(kind: &str) -> &'static [&'static str] {
    match kind {
        "hash" => &["Field", "Value"],
        "list" => &["Index", "Value"],
        "set" => &["Member"],
        "zset" => &["Member", "Score"],
        "stream" => &["ID", "Fields"],
        _ => &[],
    }
}

/// JSON laid out, if it is JSON; else as it came.
pub fn pretty(text: &str) -> String {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|it| serde_json::to_string_pretty(&it).ok())
        .unwrap_or_else(|| text.to_owned())
}

pub struct RedisKey {
    pub name: String,
    pub kind: String,
    db: i64,
    opened: Arc<Opened>,
    /// Seconds; `-1` no expiry, `None` not read.
    pub ttl: Option<i64>,
    pub length: Option<i64>,
    pub text: Option<String>,
    pub rows: Vec<Row>,
    cursor: String,
    pub has_more: bool,
    pub error: Option<String>,
    pub filter: Entity<Field>,
    read_only: bool,
    theme: ChromeTheme,
    /// Which read is the latest: an older one's answer is let go.
    ticket: u64,
    reading: Option<Task<()>>,
    _hears: Vec<Subscription>,
}

impl EventEmitter<KeyEvent> for RedisKey {}

fn driver(opened: &Opened) -> Result<&RedisDriver, String> {
    opened
        .driver
        .as_any()
        .and_then(|it| it.downcast_ref::<RedisDriver>())
        .ok_or_else(|| "This connection's keys aren't read here.".to_owned())
}

/// What a read brought.
enum Brought {
    Head { ttl: Option<i64>, length: Option<i64> },
    Text(String),
    Rows { rows: Vec<Row>, cursor: String, more: bool },
}

impl RedisKey {
    #[expect(clippy::too_many_arguments, reason = "what a key is read with")]
    pub fn new(
        name: String,
        kind: String,
        db: i64,
        opened: Arc<Opened>,
        read_only: bool,
        theme: ChromeTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Find members: a word, or a pattern", cx));
        let hears =
            vec![here::subscribe(&filter, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Entered(_) => this.reload(cx),
                said => crate::history::clipboard(field, said, cx),
            })];
        let mut key = Self {
            name,
            kind,
            db,
            opened,
            ttl: None,
            length: None,
            text: None,
            rows: Vec::new(),
            cursor: "0".into(),
            has_more: false,
            error: None,
            filter,
            read_only,
            theme,
            ticket: 0,
            reading: None,
            _hears: hears,
        };
        key.reload(cx);
        key
    }

    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        cx.notify();
    }

    /// From the start: its TTL and length, then its first page.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.ticket += 1;
        (self.rows, self.cursor, self.text, self.error) = (Vec::new(), "0".into(), None, None);
        let (opened, name, kind, db, ticket) =
            (self.opened.clone(), self.name.clone(), self.kind.clone(), self.db, self.ticket);
        let filter = self.filter.read(cx).text().to_owned();
        let work = cx.background_spawn(async move {
            let driver = driver(&opened)?;
            let mut commands = vec![vec!["TTL".to_owned(), name.clone()]];
            commands.extend(length_command(&kind, &name));
            let replies = driver.pipeline(commands, Some(db)).await.map_err(|it| it.to_string())?;
            let number = |at: usize| match replies.get(at) {
                Some(Value::Integer(it)) => Some(*it),
                _ => None,
            };
            let (ttl, length) = (number(0), number(1));
            let too_long = kind == "string"
                && length.is_some_and(|it| usize::try_from(it).unwrap_or(usize::MAX) > TEXT_LIMIT);
            let page =
                read_page(driver, &name, &kind, db, (0, "0", &filter), too_long, None).await?;
            Ok::<_, String>((Brought::Head { ttl, length }, page))
        });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.ticket != ticket {
                    return;
                }
                this.reading = None;
                match answer {
                    Ok((head, page)) => {
                        this.take(head);
                        this.take(page);
                    }
                    Err(why) => this.error = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The next page, from where the last ended.
    pub fn more(&mut self, cx: &mut Context<Self>) {
        if !self.has_more || self.reading.is_some() {
            return;
        }
        let (opened, name, kind, db, ticket) =
            (self.opened.clone(), self.name.clone(), self.kind.clone(), self.db, self.ticket);
        let (count, cursor) = (self.rows.len(), self.cursor.clone());
        let last = self.rows.last().map(|it| it.id.clone());
        let filter = self.filter.read(cx).text().to_owned();
        let work = cx.background_spawn(async move {
            let driver = driver(&opened)?;
            read_page(driver, &name, &kind, db, (count, &cursor, &filter), false, last.as_deref())
                .await
        });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.ticket != ticket {
                    return;
                }
                this.reading = None;
                match answer {
                    Ok(page) => this.take(page),
                    Err(why) => this.error = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn take(&mut self, brought: Brought) {
        match brought {
            Brought::Head { ttl, length } => (self.ttl, self.length) = (ttl, length),
            Brought::Text(text) => (self.text, self.has_more) = (Some(text), false),
            Brought::Rows { rows, cursor, more } => {
                // SCAN may say a member twice.
                for row in rows {
                    if !self.rows.iter().any(|it| it.id == row.id) {
                        self.rows.push(row);
                    }
                }
                (self.cursor, self.has_more) = (cursor, more);
            }
        }
    }
}

/// One page of a key, as its type reads.
async fn read_page(
    driver: &RedisDriver,
    name: &str,
    kind: &str,
    db: i64,
    (count, cursor, filter): (usize, &str, &str),
    too_long: bool,
    last: Option<&str>,
) -> Result<Brought, String> {
    let ask = |words: Vec<String>| driver.command(words, Some(db));
    let failed = |reply: &Value| match reply {
        Value::Error(message) => Err(message.clone()),
        _ => Ok(()),
    };
    match next_read(kind, name, (count, cursor, filter), too_long, last) {
        None => Ok(Brought::Rows { rows: Vec::new(), cursor: "0".into(), more: false }),
        Some(Read::Text(words)) => {
            let is_json = words[0] == "JSON.GET";
            let reply = ask(words).await.map_err(|it| it.to_string())?;
            failed(&reply)?;
            let text = reply.text().unwrap_or_default();
            Ok(Brought::Text(if is_json { pretty(&text) } else { text }))
        }
        Some(Read::Scan(_)) => {
            let (mut cursor, mut rows, mut steps) = (cursor.to_owned(), Vec::new(), 0);
            while let Some(Read::Scan(words)) =
                next_read(kind, name, (count, &cursor, filter), false, None)
            {
                let reply = ask(words).await.map_err(|it| it.to_string())?;
                failed(&reply)?;
                let Some((next, found)) = scanned(kind, &reply) else { break };
                rows.extend(found);
                cursor = next;
                steps += 1;
                if cursor == "0" || rows.len() >= PAGE || steps >= STEPS {
                    break;
                }
            }
            let more = cursor != "0";
            Ok(Brought::Rows { rows, cursor, more })
        }
        Some(Read::Range(words)) => {
            let reply = ask(words).await.map_err(|it| it.to_string())?;
            failed(&reply)?;
            let rows = ranged(kind, count, &reply)
                .ok_or_else(|| format!("Couldn't read the {}.", type_label(kind).to_lowercase()))?;
            let more = rows.len() == PAGE;
            Ok(Brought::Rows { rows, cursor: "0".into(), more })
        }
        Some(Read::Stream(words)) => {
            let reply = ask(words).await.map_err(|it| it.to_string())?;
            failed(&reply)?;
            let Value::Array(Some(items)) = &reply else {
                return Err("Couldn't read the stream.".into());
            };
            let rows: Vec<Row> = items
                .iter()
                .map(|item| {
                    let entry = redis::stream_entry(item);
                    let cell = |at: usize| entry.get(at).cloned().flatten().unwrap_or_default();
                    Row { id: cell(0), cells: vec![cell(0), cell(1)] }
                })
                .collect();
            let more = rows.len() == PAGE;
            Ok(Brought::Rows { rows, cursor: "0".into(), more })
        }
    }
}

impl Render for RedisKey {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let ttl = match self.ttl {
            Some(seconds) if seconds < 0 => "No expiry".to_owned(),
            Some(seconds) => format!("TTL {}", overterm_database_redis::duration(seconds)),
            None => String::new(),
        };
        let length = self.length.map(|it| match self.kind.as_str() {
            "string" => format!("{it} bytes"),
            _ => format!("{it} items"),
        });
        let name = self.name.clone();
        let delete = (!self.read_only).then(|| {
            push("Delete…", false, &theme)
                .debug_selector(|| "delete the key".into())
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(KeyEvent::Delete(name.clone()))))
        });
        let name = self.name.clone();
        let bar =
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    push("← Keys", false, &theme)
                        .debug_selector(|| "back to the keys".into())
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(KeyEvent::Back))),
                )
                .child(
                    div()
                        .px(px(5.0))
                        .rounded(px(3.0))
                        .bg(theme.row_selected)
                        .text_color(theme.accent_text)
                        .child(type_label(&self.kind)),
                )
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(self.name.clone()))
                .child(div().text_color(theme.text3).child(ttl))
                .children(length.map(|it| div().text_color(theme.text3).child(it)))
                .child(div().flex_1())
                .child(
                    push("Refresh", false, &theme)
                        .debug_selector(|| "read the key again".into())
                        .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                )
                .child(push("Read in Console", false, &theme).on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(KeyEvent::Console(name.clone()))),
                ))
                .children(delete);
        let finds = matches!(self.kind.as_str(), "hash" | "set" | "zset");
        let filter = finds.then(|| {
            div()
                .w(px(260.0))
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border)
                .child(self.filter.clone())
        });
        let said = if self.is_reading() {
            Some(("Reading…".to_owned(), false))
        } else {
            self.error.clone().map(|it| (it, true))
        };
        let body = match &self.text {
            Some(text) => div()
                .id("key text")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border)
                .font_family("monospace")
                .child(text.clone()),
            None => {
                let heads = columns(&self.kind).iter().map(|it| {
                    div().flex_1().min_w_0().text_color(theme.text3).child(SharedString::from(*it))
                });
                let rows = self.rows.iter().enumerate().map(|(at, row)| {
                    div()
                        .id(("member", at))
                        .flex()
                        .gap(px(8.0))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .hover(|it| it.bg(theme.row_hovered))
                        .children(row.cells.iter().map(|cell| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .font_family("monospace")
                                .child(cell.clone())
                        }))
                });
                let more = (self.has_more && !self.is_reading()).then(|| {
                    push("More", false, &theme)
                        .debug_selector(|| "more members".into())
                        .on_click(cx.listener(|this, _, _, cx| this.more(cx)))
                });
                let empty = (self.rows.is_empty() && !self.is_reading() && self.error.is_none())
                    .then(|| div().text_color(theme.text3).child("Nothing here."));
                div()
                    .id("members")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(div().flex().gap(px(8.0)).px(px(6.0)).children(heads))
                    .children(rows)
                    .children(empty)
                    .children(more)
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .child(bar)
            .children(filter)
            .children(said.map(|(words, failed)| {
                div().text_color(if failed { theme.orange_text } else { theme.text3 }).child(words)
            }))
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bulk(text: &str) -> Value {
        Value::Bulk(Some(text.as_bytes().to_vec()))
    }

    #[test]
    fn each_type_reads_its_own_way() {
        let read =
            |kind, rows, cursor, filter| next_read(kind, "k", (rows, cursor, filter), false, None);
        assert_eq!(read("string", 0, "0", ""), Some(Read::Text(vec!["GET".into(), "k".into()])));
        let Some(Read::Text(start)) = next_read("string", "k", (0, "0", ""), true, None) else {
            panic!()
        };
        assert_eq!(start[0], "GETRANGE", "a long string's start only");
        let Some(Read::Scan(scan)) = read("hash", 0, "17", "user") else { panic!() };
        assert_eq!(scan.join(" "), "HSCAN k 17 MATCH *user* COUNT 500");
        let Some(Read::Range(range)) = read("zset", 200, "0", "") else { panic!() };
        assert_eq!(range.join(" "), "ZRANGE k 200 399 WITHSCORES");
        let Some(Read::Scan(found)) = read("zset", 0, "0", "a?c") else { panic!() };
        assert_eq!(found.join(" "), "ZSCAN k 0 MATCH a?c COUNT 500", "a pattern as it is");
        let Some(Read::Stream(stream)) = next_read("stream", "k", (2, "0", ""), false, Some("5-0"))
        else {
            panic!()
        };
        assert_eq!(stream.join(" "), "XREVRANGE k (5-0 - COUNT 200", "older than the last");
        assert_eq!(read("vectorset", 0, "0", ""), None);
        assert_eq!(length_command("list", "k"), Some(vec!["LLEN".into(), "k".into()]));
    }

    #[test]
    fn replies_are_rows() {
        let scan = Value::Array(Some(vec![
            bulk("9"),
            Value::Array(Some(vec![bulk("name"), bulk("Ada"), bulk("age"), bulk("36")])),
        ]));
        let (cursor, rows) = scanned("hash", &scan).unwrap();
        assert_eq!(cursor, "9");
        assert_eq!(rows[1].cells, ["age", "36"]);
        let set = Value::Array(Some(vec![bulk("0"), Value::Array(Some(vec![bulk("x")]))]));
        assert_eq!(scanned("set", &set).unwrap().1[0].cells, ["x"]);
        let list = Value::Array(Some(vec![bulk("a"), bulk("b")]));
        let rows = ranged("list", 200, &list).unwrap();
        assert_eq!(rows[1].cells, ["201", "b"]);
        assert_eq!(pretty(r#"{"b":1}"#), "{\n  \"b\": 1\n}");
        assert_eq!(pretty("plain"), "plain");
    }
}
