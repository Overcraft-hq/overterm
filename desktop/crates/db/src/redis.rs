//! A Redis database's keys in the console's place (Swift's `RedisBrowser`):
//! SCANned a page at a time — never KEYS, which stops the server —,
//! filtered on the server by a pattern and a type, each key's type read in
//! the same round trip. A key chosen is read in the console (`VIEW`): its
//! type, its expiry and its values as rows.

use std::sync::Arc;

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, Render, Subscription, Task, Window, div,
    prelude::*, px,
};
use overterm_database::connection::Connection;
use overterm_database::redis::Value;
use overterm_database_drivers::Opened;
use overterm_database_redis::RedisDriver;
use overterm_field::{Field, FieldEvent, here};
use overterm_window::{ChromeTheme, push};

use crate::session::Session;

/// Keys a page brings at most.
pub const PAGE: usize = 500;
/// SCAN steps a page takes at most: a sparse match walks many empty ones.
const STEPS: usize = 200;
/// The types offered to filter by; `None`: every type.
pub const TYPES: [Option<&str>; 7] =
    [None, Some("string"), Some("hash"), Some("list"), Some("set"), Some("zset"), Some("stream")];

/// What the keys ask of their console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeysEvent {
    /// The key read in the console.
    View(String),
}

/// One key and its type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub name: String,
    pub kind: String,
}

pub struct RedisKeys {
    session: Entity<Session>,
    /// The database browsed: the connection's.
    pub db: i64,
    pub pattern: Entity<Field>,
    pub kind: Option<&'static str>,
    pub keys: Vec<Key>,
    /// Where the next page starts; "0" once the scan has gone round.
    pub cursor: String,
    pub scanned: bool,
    pub error: Option<String>,
    /// DBSIZE: how many keys the database has, matched or not.
    pub total: Option<i64>,
    theme: ChromeTheme,
    scanning: Option<Task<()>>,
    _hears: Vec<Subscription>,
}

impl EventEmitter<KeysEvent> for RedisKeys {}

/// One page: SCAN until a page of keys is found or the scan went round, the
/// keys' types and the database's size in one pipeline.
async fn page(
    opened: Arc<Opened>,
    db: i64,
    from: String,
    pattern: String,
    kind: Option<&'static str>,
) -> Result<(Vec<Key>, String, Option<i64>), String> {
    let driver = opened
        .driver
        .as_any()
        .and_then(|it| it.downcast_ref::<RedisDriver>())
        .ok_or("This connection's keys aren't listed here.")?;
    let mut found: Vec<String> = Vec::new();
    let mut next = from;
    let mut steps = 0;
    loop {
        let (keys, cursor) =
            driver.scan(db, &next, &pattern, 1000, kind).await.map_err(|it| it.to_string())?;
        found.extend(keys);
        next = cursor;
        steps += 1;
        if next == "0" || found.len() >= PAGE || steps >= STEPS {
            break;
        }
    }
    let mut commands: Vec<Vec<String>> =
        found.iter().map(|it| vec!["TYPE".to_owned(), it.clone()]).collect();
    commands.push(vec!["DBSIZE".into()]);
    let mut replies = driver.pipeline(commands, Some(db)).await.map_err(|it| it.to_string())?;
    let size = match replies.pop() {
        Some(Value::Integer(it)) => Some(it),
        _ => None,
    };
    let keys = found
        .into_iter()
        .zip(replies)
        .map(|(name, kind)| Key { name, kind: kind.text().unwrap_or_else(|| "none".into()) })
        .collect();
    Ok((keys, next, size))
}

impl RedisKeys {
    pub fn new(
        session: Entity<Session>,
        connection: &Connection,
        theme: ChromeTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pattern = cx.new(|cx| Field::new("Pattern, as SCAN's MATCH: user:*", cx));
        let hears =
            vec![here::subscribe(&pattern, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Entered(_) => this.scan(cx),
                said => crate::history::clipboard(field, said, cx),
            })];
        Self {
            session,
            db: overterm_database_redis::database(&connection.database),
            pattern,
            kind: None,
            keys: Vec::new(),
            cursor: "0".into(),
            scanned: false,
            error: None,
            total: None,
            theme,
            scanning: None,
            _hears: hears,
        }
    }

    pub fn has_more(&self) -> bool {
        self.scanned && self.cursor != "0"
    }

    pub fn is_scanning(&self) -> bool {
        self.scanning.is_some()
    }

    /// From the start: a new pattern or type, or Refresh.
    pub fn scan(&mut self, cx: &mut Context<Self>) {
        self.keys.clear();
        self.cursor = "0".into();
        self.scanned = false;
        self.scanning = None;
        self.more(cx);
    }

    /// The next page; where a page failed, it is asked for again from there.
    pub fn more(&mut self, cx: &mut Context<Self>) {
        if self.scanning.is_some() || (self.scanned && self.cursor == "0") {
            return;
        }
        let Some(opened) = self.session.read(cx).opened() else {
            self.error = Some("The connection isn't open.".into());
            return cx.notify();
        };
        let pattern = self.pattern.read(cx).text().trim().to_owned();
        let work =
            cx.background_spawn(page(opened, self.db, self.cursor.clone(), pattern, self.kind));
        self.scanning = Some(cx.spawn(async move |this, cx| {
            let found = work.await;
            let _ = this.update(cx, |this, cx| {
                this.scanning = None;
                this.scanned = true;
                match found {
                    Ok((keys, cursor, total)) => {
                        // SCAN may say a key twice.
                        for key in keys {
                            if !this.keys.iter().any(|it| it.name == key.name) {
                                this.keys.push(key);
                            }
                        }
                        (this.cursor, this.total, this.error) = (cursor, total, None);
                    }
                    // Where it stood is kept: Retry goes on from there.
                    Err(why) => this.error = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn set_kind(&mut self, kind: Option<&'static str>, cx: &mut Context<Self>) {
        self.kind = kind;
        self.scan(cx);
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        cx.notify();
    }
}

impl Render for RedisKeys {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let types = TYPES.into_iter().map(|kind| {
            push(kind.unwrap_or("All"), kind == self.kind, &theme)
                .debug_selector(move || format!("keys of {}", kind.unwrap_or("all")))
                .on_click(cx.listener(move |this, _, _, cx| this.set_kind(kind, cx)))
        });
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .w(px(220.0))
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(theme.border)
                    .child(self.pattern.clone()),
            )
            .children(types)
            .child(div().flex_1())
            .child(
                push("Refresh", false, &theme)
                    .debug_selector(|| "scan the keys".into())
                    .on_click(cx.listener(|this, _, _, cx| this.scan(cx))),
            );
        let count = match self.total {
            Some(total) => format!("{} keys shown · {total} in db{}", self.keys.len(), self.db),
            None => format!("{} keys shown · db{}", self.keys.len(), self.db),
        };
        let rows = self.keys.iter().enumerate().map(|(at, key)| {
            let name = key.name.clone();
            div()
                .id(("key", at))
                .debug_selector(move || format!("key {at}"))
                .flex()
                .gap(px(8.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .hover(|it| it.bg(theme.row_hovered))
                .cursor_pointer()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(key.name.clone()),
                )
                .child(div().text_color(theme.text3).child(key.kind.clone()))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(KeysEvent::View(name.clone()))))
        });
        let said = if self.is_scanning() {
            Some(("Scanning…".to_owned(), false))
        } else if let Some(error) = &self.error {
            Some((error.clone(), true))
        } else if self.scanned && self.keys.is_empty() {
            Some(("No keys match.".to_owned(), false))
        } else {
            None
        };
        let more = (self.has_more() && !self.is_scanning()).then(|| {
            let words = if self.error.is_some() { "Retry" } else { "More" };
            push(words, false, &theme)
                .debug_selector(|| "more keys".into())
                .on_click(cx.listener(|this, _, _, cx| this.more(cx)))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .child(bar)
            .child(div().text_color(theme.text3).child(count))
            .children(said.map(|(words, failed)| {
                div().text_color(if failed { theme.orange_text } else { theme.text3 }).child(words)
            }))
            .child(
                div()
                    .id("keys")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(rows)
                    .children(more),
            )
            .child(div().text_color(theme.text3).child(
                "SCANned a page at a time, never KEYS. A key chosen is read in the console.",
            ))
    }
}
