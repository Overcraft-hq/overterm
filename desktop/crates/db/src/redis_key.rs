//! One Redis key, read as its type asks (Swift's `RedisKeyModel`): its
//! type, its expiry, its length, and its value — a string's or a JSON's
//! text, a collection's rows a page at a time. A hash's, a set's or a sorted
//! set's rows can be found on the server (`HSCAN`/`SSCAN`/`ZSCAN … MATCH`).
//! Its value edited in place as Swift's `RedisSlotView` edits it: a string's
//! or a JSON's text saved (its expiry kept), a collection's value changed,
//! added or removed, its expiry set, the key renamed (never over another).
//! A removal asks first; the key's Delete asks in the console, as any
//! statement that destroys. A read-only connection offers no edit.

use std::sync::Arc;

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};
use overterm_database::redis::{self, Value};
use overterm_database::redis_edit;
use overterm_database::redis_keys::type_label;
use overterm_database_drivers::Opened;
use overterm_database_redis::RedisDriver;
use overterm_field::{Field, FieldEvent, here};
use overterm_window::{ChromeTheme, Confirmation, push};

use crate::asker::Asker;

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
    /// Renamed: the list calls it by its new name.
    Renamed { from: String, to: String },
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
    /// The connection's name, and whether it is production.
    connection: (String, bool),
    asker: Asker,
    /// A string's or a JSON's text, as edited; what was read last.
    pub editor: Option<Entity<Field>>,
    saved_text: String,
    /// A string longer than it is read: shown, not edited.
    too_long: bool,
    /// The fields of what is being changed now.
    pub ttl_field: Option<Entity<Field>>,
    pub rename_field: Option<Entity<Field>>,
    pub selected: Option<(Row, Entity<Field>)>,
    pub adding: Option<(Entity<Field>, Option<Entity<Field>>)>,
    pub at_head: bool,
    editing: Option<Task<()>>,
    edit_hears: Vec<Subscription>,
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
        (theme, connection, asker): (ChromeTheme, (String, bool), Asker),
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
            connection,
            asker,
            editor: None,
            saved_text: String::new(),
            too_long: false,
            ttl_field: None,
            rename_field: None,
            selected: None,
            adding: None,
            at_head: false,
            editing: None,
            edit_hears: Vec::new(),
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
                        this.make_editor(cx);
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
            Brought::Head { ttl, length } => {
                (self.ttl, self.length) = (ttl, length);
                self.too_long = self.kind == "string"
                    && length
                        .is_some_and(|it| usize::try_from(it).unwrap_or(usize::MAX) > TEXT_LIMIT);
            }
            Brought::Text(text) => {
                self.saved_text.clone_from(&text);
                (self.text, self.has_more) = (Some(text), false);
            }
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

/// A field's box, as the page draws its fields.
fn field_box(field: &Entity<Field>, theme: &ChromeTheme) -> gpui::Div {
    div()
        .flex_1()
        .min_w(px(100.0))
        .px(px(6.0))
        .py(px(3.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(theme.border)
        .child(field.clone())
}

/// What the add form's first field is called, by type.
fn add_label(kind: &str) -> &'static str {
    match kind {
        "hash" => "Field",
        "list" => "Element",
        "stream" => "Entry",
        _ => "Member",
    }
}

impl RedisKey {
    /// Whether it may be changed here.
    pub fn edits(&self) -> bool {
        !self.read_only
    }

    /// A string's or a JSON's text in a field to edit, once read.
    fn make_editor(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        let Some(text) = self.text.clone() else { return };
        if self.read_only || self.too_long {
            return;
        }
        let field = cx.new(|cx| {
            let mut field = Field::area("Its value", 6, 30, cx);
            field.set_text(&text, cx);
            field
        });
        self.edit_hears.push(cx.subscribe(
            &field,
            |_, field, event: &FieldEvent, cx| match event {
                FieldEvent::Changed => cx.notify(),
                said => crate::history::clipboard(&field, said, cx),
            },
        ));
        self.editor = Some(field);
    }

    fn field(
        &mut self,
        placeholder: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        entered: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Entity<Field> {
        let field = cx.new(|cx| {
            let mut field = Field::new(placeholder.to_owned(), cx);
            field.set_text(text, cx);
            field.select_all(cx);
            field
        });
        self.edit_hears.push(here::subscribe(
            &field,
            window,
            cx,
            move |this, field, event, _, cx| match event {
                FieldEvent::Entered(_) => entered(this, cx),
                FieldEvent::Escaped => this.leave_edits(cx),
                FieldEvent::Changed => cx.notify(),
                said => crate::history::clipboard(field, said, cx),
            },
        ));
        let focus = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&focus, cx);
        field
    }

    /// Whatever field is open, closed.
    pub fn leave_edits(&mut self, cx: &mut Context<Self>) {
        (self.ttl_field, self.rename_field, self.selected, self.adding) = (None, None, None, None);
        cx.notify();
    }

    /// Commands run in one pipeline on the key's database; the first error
    /// is the edit's, else `then`.
    fn run(
        &mut self,
        commands: Vec<Vec<String>>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            self.error = Some("This connection only reads.".into());
            return cx.notify();
        }
        let (opened, db) = (self.opened.clone(), self.db);
        let work = cx.background_spawn(async move {
            let driver = driver(&opened)?;
            let replies = driver.pipeline(commands, Some(db)).await.map_err(|it| it.to_string())?;
            for reply in replies {
                if let Value::Error(message) = reply {
                    return Err(message);
                }
            }
            Ok(())
        });
        self.editing = Some(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.editing = None;
                match answer {
                    Ok(()) => {
                        this.error = None;
                        then(this, cx);
                    }
                    Err(why) => this.error = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The text as edited, saved.
    pub fn save_text(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        let text = editor.read(cx).text().to_owned();
        match redis_edit::save_text(&self.kind, &self.name, &text) {
            Err(why) => {
                self.error = Some(why);
                cx.notify();
            }
            Ok(command) => self.run(
                vec![command],
                move |this, _| {
                    this.length = i64::try_from(text.len()).ok();
                    this.saved_text.clone_from(&text);
                    this.text = Some(text);
                },
                cx,
            ),
        }
    }

    /// The text as it was read last, back in the field.
    pub fn revert_text(&mut self, cx: &mut Context<Self>) {
        let saved = self.saved_text.clone();
        if let Some(editor) = &self.editor {
            editor.update(cx, |it, cx| it.set_text(&saved, cx));
        }
        cx.notify();
    }

    fn is_edited(&self, cx: &gpui::App) -> bool {
        self.editor.as_ref().is_some_and(|it| it.read(cx).text() != self.saved_text)
    }

    pub fn begin_ttl(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_edits(cx);
        let now = self.ttl.filter(|it| *it >= 0).map(|it| it.to_string()).unwrap_or_default();
        self.ttl_field = Some(self.field("Seconds", &now, window, cx, |this, cx| {
            let typed = this.ttl_field.as_ref().map(|it| it.read(cx).text().trim().to_owned());
            if let Some(seconds) = typed.and_then(|it| it.parse::<i64>().ok()).filter(|it| *it > 0)
            {
                this.set_ttl(seconds, cx);
            }
        }));
        cx.notify();
    }

    /// Its expiry in `seconds`; -1 none.
    pub fn set_ttl(&mut self, seconds: i64, cx: &mut Context<Self>) {
        let command = redis_edit::ttl(&self.name, seconds);
        self.run(
            vec![command],
            move |this, _| {
                this.ttl = Some(if seconds < 0 { -1 } else { seconds });
                this.ttl_field = None;
            },
            cx,
        );
    }

    pub fn begin_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_edits(cx);
        let name = self.name.clone();
        self.rename_field = Some(self.field("New name", &name, window, cx, |this, cx| {
            let typed = this.rename_field.as_ref().map(|it| it.read(cx).text().to_owned());
            if let Some(name) = typed {
                this.rename(name, cx);
            }
        }));
        cx.notify();
    }

    /// RENAMENX: never over a key that is there.
    pub fn rename(&mut self, to: String, cx: &mut Context<Self>) {
        if self.read_only || to.is_empty() || to == self.name {
            return;
        }
        let (opened, db, from) = (self.opened.clone(), self.db, self.name.clone());
        let asked = (from.clone(), to.clone());
        let work = cx.background_spawn(async move {
            let driver = driver(&opened)?;
            let words = vec!["RENAMENX".to_owned(), asked.0, asked.1];
            driver.command(words, Some(db)).await.map_err(|it| it.to_string())
        });
        self.editing = Some(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.editing = None;
                match answer {
                    Ok(Value::Error(message)) | Err(message) => this.error = Some(message),
                    Ok(Value::Integer(0)) => {
                        this.error = Some(format!("There is already a key “{to}”."));
                    }
                    Ok(_) => {
                        this.error = None;
                        this.rename_field = None;
                        this.name.clone_from(&to);
                        cx.emit(KeyEvent::Renamed { from, to });
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// A row chosen: its value in a field to change, its Delete beside it.
    pub fn select(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        self.leave_edits(cx);
        let value = if self.kind == "set" {
            row.cells.first().cloned().unwrap_or_default()
        } else {
            row.cells.last().cloned().unwrap_or_default()
        };
        let field = self.field("Its value", &value, window, cx, |this, cx| this.save_row(cx));
        self.selected = Some((row, field));
        cx.notify();
    }

    /// The chosen row's value, as edited, saved.
    pub fn save_row(&mut self, cx: &mut Context<Self>) {
        let Some((row, field)) = &self.selected else { return };
        let (row, value) = (row.clone(), field.read(cx).text().to_owned());
        let first = row.cells.first().cloned().unwrap_or_default();
        match redis_edit::update(&self.kind, &self.name, &first, &value) {
            Err(why) => {
                self.error = Some(why);
                cx.notify();
            }
            Ok(commands) => self.run(
                commands,
                move |this, _| {
                    if let Some(kept) = this.rows.iter_mut().find(|it| **it == row) {
                        if this.kind == "set" {
                            *kept = Row { id: value.clone(), cells: vec![value] };
                        } else if let Some(last) = kept.cells.last_mut() {
                            *last = value;
                        }
                    }
                    this.selected = None;
                },
                cx,
            ),
        }
    }

    /// A row removed, asked first; on production the key's name typed.
    pub fn remove(&mut self, row: Row, cx: &mut Context<Self>) {
        let first = row.cells.first().cloned().unwrap_or_default();
        let mark = format!("__overterm_removed_{}__", uuid_like());
        let Some(commands) = redis_edit::remove(&self.kind, &self.name, &first, &mark) else {
            return;
        };
        let (connection, production) = self.connection.clone();
        let confirmation = Confirmation {
            title: redis_edit::removal_title(&self.kind, &first).into(),
            scope: Some(if production {
                format!("Production · {connection}").into()
            } else {
                connection.clone().into()
            }),
            is_grave: production,
            lines: vec![format!("From {}. This can't be undone.", self.name).into()],
            typed: production.then(|| self.name.clone().into()),
            button: "Delete".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        self.asker.clone().ask(
            confirmation,
            move |this: &mut Self, cx| {
                let is_list = this.kind == "list";
                this.run(
                    commands,
                    move |this, cx| {
                        this.selected = None;
                        if is_list {
                            this.reload(cx);
                        } else {
                            this.rows.retain(|it| *it != row);
                            this.length = this.length.map(|it| (it - 1).max(0));
                        }
                    },
                    cx,
                );
            },
            cx,
        );
    }

    /// The add form: a field and, for a hash or a sorted set, its value or score.
    pub fn begin_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_edits(cx);
        let kind = self.kind.clone();
        let first_label = match kind.as_str() {
            "stream" => "field value — a pair a line",
            other => add_label(other),
        };
        let first = self.field(first_label, "", window, cx, |this, cx| this.add(cx));
        let second = match kind.as_str() {
            "hash" => Some(self.field("Value", "", window, cx, |this, cx| this.add(cx))),
            "zset" => Some(self.field("Score", "", window, cx, |this, cx| this.add(cx))),
            _ => None,
        };
        let focus = gpui::Focusable::focus_handle(first.read(cx), cx);
        window.focus(&focus, cx);
        self.adding = Some((first, second));
        cx.notify();
    }

    /// What the add form holds, added; the key read again.
    pub fn add(&mut self, cx: &mut Context<Self>) {
        let Some((first, second)) = &self.adding else { return };
        let first = first.read(cx).text().to_owned();
        let values = match (&second, self.kind.as_str()) {
            (Some(second), _) => vec![first, second.read(cx).text().to_owned()],
            (None, "stream") => {
                let values = redis_edit::stream_values(&first);
                if values.is_empty() {
                    self.error = Some("An entry needs a `field value` line.".into());
                    return cx.notify();
                }
                values
            }
            (None, _) => vec![first],
        };
        match redis_edit::add(&self.kind, &self.name, &values, self.at_head) {
            Err(why) => {
                self.error = Some(why);
                cx.notify();
            }
            Ok(command) => self.run(
                vec![command],
                |this, cx| {
                    this.adding = None;
                    this.reload(cx);
                },
                cx,
            ),
        }
    }

    fn edits_view(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let theme = self.theme;
        let mut out = Vec::new();
        let row = |title: String, field: &Entity<Field>| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(div().text_color(theme.text3).child(title))
                .child(field_box(field, &theme))
        };
        if let Some(field) = &self.rename_field {
            out.push(
                row("Rename to".into(), field)
                    .child(
                        push("Rename", false, &theme)
                            .debug_selector(|| "rename the key".into())
                            .on_click(cx.listener(|this, _, _, cx| {
                                let typed = this
                                    .rename_field
                                    .as_ref()
                                    .map(|it| it.read(cx).text().to_owned());
                                if let Some(name) = typed {
                                    this.rename(name, cx);
                                }
                            })),
                    )
                    .child(
                        push("Cancel", false, &theme)
                            .on_click(cx.listener(|this, _, _, cx| this.leave_edits(cx))),
                    )
                    .into_any_element(),
            );
        }
        if let Some(field) = &self.ttl_field {
            out.push(
                row("Time to live, seconds".into(), field)
                    .child(
                        push("Set", false, &theme)
                            .debug_selector(|| "set the ttl".into())
                            .on_click(cx.listener(|this, _, _, cx| {
                                let typed = this
                                    .ttl_field
                                    .as_ref()
                                    .map(|it| it.read(cx).text().trim().to_owned());
                                if let Some(seconds) =
                                    typed.and_then(|it| it.parse::<i64>().ok()).filter(|it| *it > 0)
                                {
                                    this.set_ttl(seconds, cx);
                                }
                            })),
                    )
                    .child(
                        push("No Expiry", false, &theme)
                            .debug_selector(|| "no expiry".into())
                            .on_click(cx.listener(|this, _, _, cx| this.set_ttl(-1, cx))),
                    )
                    .child(
                        push("Cancel", false, &theme)
                            .on_click(cx.listener(|this, _, _, cx| this.leave_edits(cx))),
                    )
                    .into_any_element(),
            );
        }
        if let Some((first, second)) = &self.adding {
            let mut line = row(format!("New {}", add_label(&self.kind).to_lowercase()), first);
            if let Some(second) = second {
                line = line.child(field_box(second, &theme));
            }
            if self.kind == "list" {
                let at_head = self.at_head;
                line = line
                    .child(push("To the tail", !at_head, &theme).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.at_head = false;
                            cx.notify();
                        },
                    )))
                    .child(push("To the head", at_head, &theme).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.at_head = true;
                            cx.notify();
                        },
                    )));
            }
            out.push(
                line.child(
                    push("Add", false, &theme)
                        .debug_selector(|| "add the value".into())
                        .on_click(cx.listener(|this, _, _, cx| this.add(cx))),
                )
                .child(
                    push("Cancel", false, &theme)
                        .on_click(cx.listener(|this, _, _, cx| this.leave_edits(cx))),
                )
                .into_any_element(),
            );
        }
        if let Some((chosen, field)) = &self.selected {
            let first = chosen.cells.first().cloned().unwrap_or_default();
            let title = match self.kind.as_str() {
                "hash" => format!("Field “{first}”"),
                "list" => format!("Element {first}"),
                "zset" => format!("Score of “{first}”"),
                "stream" => format!("Entry {first}"),
                _ => "Member".to_owned(),
            };
            let mut line = row(title, field);
            if self.kind != "stream" {
                line = line.child(
                    push("Save", false, &theme)
                        .debug_selector(|| "save the value".into())
                        .on_click(cx.listener(|this, _, _, cx| this.save_row(cx))),
                );
            }
            let removed = chosen.clone();
            out.push(
                line.child(
                    push("Delete…", false, &theme)
                        .debug_selector(|| "delete the value".into())
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.remove(removed.clone(), cx)),
                        ),
                )
                .child(
                    push("Cancel", false, &theme)
                        .on_click(cx.listener(|this, _, _, cx| this.leave_edits(cx))),
                )
                .into_any_element(),
            );
        }
        out
    }
}

/// A mark no element holds: the time and a counter, unique in this process.
fn uuid_like() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |it| it.as_nanos());
    format!("{now:x}_{}", NEXT.fetch_add(1, Ordering::Relaxed))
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
        let bar = div()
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
            .when(self.edits(), |it| {
                it.child(
                    push("Set TTL…", false, &theme)
                        .debug_selector(|| "edit the ttl".into())
                        .on_click(cx.listener(|this, _, window, cx| this.begin_ttl(window, cx))),
                )
                .child(
                    push("Rename…", false, &theme)
                        .debug_selector(|| "begin renaming the key".into())
                        .on_click(cx.listener(|this, _, window, cx| this.begin_rename(window, cx))),
                )
            })
            .child(
                push("Refresh", false, &theme)
                    .debug_selector(|| "read the key again".into())
                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
            )
            .child(
                push("Read in Console", false, &theme).on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(KeyEvent::Console(name.clone()))),
                ),
            )
            .children(delete);
        let finds = matches!(self.kind.as_str(), "hash" | "set" | "zset");
        let adds = self.edits() && !columns(&self.kind).is_empty();
        let filter = (finds || adds).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .when(finds, |it| {
                    it.child(
                        div()
                            .w(px(260.0))
                            .px(px(6.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(theme.border)
                            .child(self.filter.clone()),
                    )
                })
                .when(adds, |it| {
                    it.child(
                        push(format!("Add {}…", add_label(&self.kind)), false, &theme)
                            .debug_selector(|| "begin adding a value".into())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.begin_add(window, cx)),
                            ),
                    )
                })
        });
        let edits = self.edits_view(cx);
        let said = if self.is_reading() {
            Some(("Reading…".to_owned(), false))
        } else {
            self.error.clone().map(|it| (it, true))
        };
        let body = match (&self.text, &self.editor) {
            (Some(_), Some(editor)) => {
                let edited = self.is_edited(cx);
                div()
                    .id("key text")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("key editor")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(6.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(theme.border)
                            .font_family("monospace")
                            .child(editor.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(div().flex_1())
                            .when(edited, |it| {
                                it.child(
                                    push("Revert", false, &theme)
                                        .debug_selector(|| "revert the value".into())
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.revert_text(cx)),
                                        ),
                                )
                            })
                            .child(
                                push("Save", edited, &theme)
                                    .debug_selector(|| "save the text".into())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.is_edited(cx) {
                                            this.save_text(cx);
                                        }
                                    })),
                            ),
                    )
            }
            (Some(text), None) => div()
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
            (None, _) => {
                let heads = columns(&self.kind).iter().map(|it| {
                    div().flex_1().min_w_0().text_color(theme.text3).child(SharedString::from(*it))
                });
                let rows = self.rows.iter().enumerate().map(|(at, row)| {
                    let chosen = self.selected.as_ref().is_some_and(|(it, _)| it == row);
                    let picked = row.clone();
                    div()
                        .id(("member", at))
                        .debug_selector(move || format!("member {at}"))
                        .flex()
                        .gap(px(8.0))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .when(chosen, |it| it.bg(theme.row_selected))
                        .hover(|it| it.bg(theme.row_hovered))
                        .when(self.edits(), |it| {
                            it.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                                this.select(picked.clone(), window, cx);
                            }))
                        })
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
            // An id of their own: their Delete… and Cancel aren't the bar's.
            .child(div().id("key edits").flex().flex_col().gap(px(6.0)).children(edits))
            .when(self.too_long, |it| {
                it.child(
                    div()
                        .text_color(theme.text3)
                        .child("The value's first 512 KB — too long to edit here."),
                )
            })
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
