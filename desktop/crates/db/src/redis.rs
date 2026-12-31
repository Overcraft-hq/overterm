//! A Redis database's keys in the console's place (Swift's `RedisBrowser`):
//! SCANned a page at a time — never KEYS, which stops the server —,
//! filtered on the server by a pattern and a type, each key's type read in
//! the same round trip. The keys are shown as folders, Redis Insight's way
//! (`redis_keys::tree`), or as a list; a key chosen opens its page
//! (`redis_key`) in their place.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, Render, Subscription, Task, Window, div,
    prelude::*, px,
};
use overterm_database::connection::Connection;
use overterm_database::redis::Value;
use overterm_database::redis_keys::{self, Folder, KeyEntry, type_label};
use overterm_database_drivers::Opened;
use overterm_database_redis::RedisDriver;
use overterm_field::{Field, FieldEvent, here};
use overterm_window::{ChromeTheme, push};

use crate::asker::Asker;
use crate::redis_key::{KeyEvent, RedisKey};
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
    /// The key deleted, asked first.
    Delete(String),
}

/// A line of the keys as folders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    Folder { name: String, prefix: String, count: usize, depth: usize, is_open: bool },
    Key { at: usize, depth: usize },
}

/// The folders' lines, those open with what is in them.
pub fn shown(keys: &[Key], open: &HashSet<String>) -> Vec<Shown> {
    let entries: Vec<KeyEntry> =
        keys.iter().map(|it| KeyEntry { name: it.name.clone(), kind: it.kind.clone() }).collect();
    let root = redis_keys::tree(&entries, DELIMITER);
    let place = |name: &str| keys.iter().position(|it| it.name == name).unwrap_or(0);
    fn walk(
        folder: &Folder,
        depth: usize,
        open: &HashSet<String>,
        place: &dyn Fn(&str) -> usize,
        out: &mut Vec<Shown>,
    ) {
        for inner in &folder.folders {
            let is_open = open.contains(&inner.prefix);
            out.push(Shown::Folder {
                name: inner.name.clone(),
                prefix: inner.prefix.clone(),
                count: inner.count,
                depth,
                is_open,
            });
            if is_open {
                walk(inner, depth + 1, open, place, out);
            }
        }
        for key in &folder.keys {
            out.push(Shown::Key { at: place(&key.name), depth });
        }
    }
    let mut out = Vec::new();
    walk(&root, 0, open, &place, &mut out);
    out
}

/// What a key's name is split on into folders.
pub const DELIMITER: &str = ":";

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
    /// As folders (else a list), and which folders are open, by prefix.
    pub folders: bool,
    pub open: HashSet<String>,
    /// A key's page, in the list's place.
    pub key: Option<(Entity<RedisKey>, Subscription)>,
    read_only: bool,
    theme: ChromeTheme,
    scanning: Option<Task<()>>,
    _hears: Vec<Subscription>,
    /// The connection's name, and whether it is production.
    connection: (String, bool),
    asker: Asker,
    /// A new key's form, in the list's place.
    pub creating: Option<NewKey>,
    making: Option<Task<()>>,
}

/// A new key, as its form holds it.
pub struct NewKey {
    pub kind: &'static str,
    pub name: Entity<Field>,
    pub ttl: Entity<Field>,
    pub first: Entity<Field>,
    pub second: Entity<Field>,
    pub error: Option<String>,
}

impl NewKey {
    /// What its value fields are called, by type.
    fn labels(&self) -> (&'static str, Option<&'static str>) {
        match self.kind {
            "hash" => ("First field", Some("Its value")),
            "zset" => ("First member", Some("Its score")),
            "list" => ("First element", None),
            "set" => ("First member", None),
            "stream" => ("First entry: `field value` a line", None),
            "ReJSON-RL" => ("Document", None),
            _ => ("Value", None),
        }
    }

    /// The values it is made with, as `redis_edit::create` takes them.
    fn values(&self, cx: &gpui::App) -> Vec<String> {
        let first = self.first.read(cx).text().to_owned();
        match self.kind {
            "hash" | "zset" => vec![first, self.second.read(cx).text().to_owned()],
            "stream" => overterm_database::redis_edit::stream_values(&first),
            _ => vec![first],
        }
    }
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
        (theme, asker): (ChromeTheme, Asker),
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
            folders: true,
            open: HashSet::new(),
            key: None,
            read_only: connection.read_only,
            theme,
            scanning: None,
            _hears: hears,
            connection: (connection.name.clone(), connection.is_production),
            asker,
            creating: None,
            making: None,
        }
    }

    /// A new key's form, in the list's place.
    pub fn begin_new_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let made = |placeholder: &str, cx: &mut Context<Self>| {
            let placeholder = placeholder.to_owned();
            cx.new(|cx| Field::new(placeholder, cx))
        };
        let form = NewKey {
            kind: "string",
            name: made("user:1", cx),
            ttl: made("Seconds — empty: no expiry", cx),
            first: cx.new(|cx| Field::area("Value", 3, 12, cx)),
            second: made("", cx),
            error: None,
        };
        for field in [&form.name, &form.ttl, &form.first, &form.second] {
            let hears =
                here::subscribe(field, window, cx, |this, field, event, window, cx| match event {
                    FieldEvent::Entered(false) => this.make_key(window, cx),
                    FieldEvent::Escaped => {
                        this.creating = None;
                        cx.notify();
                    }
                    FieldEvent::Changed => cx.notify(),
                    said => crate::history::clipboard(field, said, cx),
                });
            self._hears.push(hears);
        }
        let focus = gpui::Focusable::focus_handle(form.name.read(cx), cx);
        window.focus(&focus, cx);
        self.creating = Some(form);
        cx.notify();
    }

    pub fn set_new_kind(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.creating {
            form.kind = kind;
            if kind == "ReJSON-RL" && form.first.read(cx).text().is_empty() {
                form.first.update(cx, |it, cx| it.set_text("{}", cx));
            }
        }
        cx.notify();
    }

    /// The form's key made — refused when one of that name is there — then
    /// listed and opened.
    pub fn make_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.creating else { return };
        let name = form.name.read(cx).text().to_owned();
        let kind = form.kind;
        let ttl = form.ttl.read(cx).text().trim().parse::<i64>().ok();
        let commands = overterm_database::redis_edit::create(&name, kind, &form.values(cx), ttl);
        let commands = match commands {
            Ok(commands) => commands,
            Err(why) => return self.refuse_new(why, cx),
        };
        let Some(opened) = self.session.read(cx).opened() else {
            return self.refuse_new("The connection isn't open.".into(), cx);
        };
        let (db, asked) = (self.db, name.clone());
        let work = cx.background_spawn(async move {
            let driver = opened
                .driver
                .as_any()
                .and_then(|it| it.downcast_ref::<RedisDriver>())
                .ok_or_else(|| "This connection's keys aren't read here.".to_owned())?;
            let exists = driver
                .command(vec!["EXISTS".into(), asked.clone()], Some(db))
                .await
                .map_err(|it| it.to_string())?;
            if matches!(exists, Value::Integer(n) if n > 0) {
                return Err(format!("There is already a key “{asked}”."));
            }
            let replies = driver.pipeline(commands, Some(db)).await.map_err(|it| it.to_string())?;
            match replies.into_iter().find_map(|it| match it {
                Value::Error(message) => Some(message),
                _ => None,
            }) {
                Some(message) => Err(message),
                None => Ok(()),
            }
        });
        self.making = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.making = None;
                match answer {
                    Err(why) => this.refuse_new(why, cx),
                    Ok(()) => {
                        this.creating = None;
                        if !this.keys.iter().any(|it| it.name == name) {
                            this.keys.push(Key { name: name.clone(), kind: kind.to_owned() });
                            this.total = this.total.map(|it| it + 1);
                        }
                        if let Some(at) = this.keys.iter().position(|it| it.name == name) {
                            this.open_key(at, window, cx);
                        }
                    }
                }
            });
        }));
        cx.notify();
    }

    fn refuse_new(&mut self, why: String, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.creating {
            form.error = Some(why);
        }
        cx.notify();
    }

    fn new_key_view(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let theme = self.theme;
        let form = self.creating.as_ref()?;
        let boxed = |field: &Entity<Field>| {
            div()
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border)
                .child(field.clone())
        };
        let label = |text: &str| div().text_color(theme.text3).child(text.to_owned());
        let kinds = overterm_database::redis_edit::CREATABLE.into_iter().map(|kind| {
            push(type_label(kind), form.kind == kind, &theme)
                .debug_selector(move || format!("new key of {kind}"))
                .on_click(cx.listener(move |this, _, _, cx| this.set_new_kind(kind, cx)))
        });
        let (first, second) = form.labels();
        Some(
            div()
                .size_full()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(10.0))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(format!("New Key in db{}", self.db)),
                )
                .child(label("Type"))
                .child(div().flex().flex_wrap().gap(px(6.0)).children(kinds))
                .child(label("Name"))
                .child(boxed(&form.name))
                .child(label("TTL"))
                .child(boxed(&form.ttl))
                .child(label(first))
                .child(boxed(&form.first))
                .children(second.map(label))
                .children(second.map(|_| boxed(&form.second)))
                .children(
                    form.error.clone().map(|it| div().text_color(theme.orange_text).child(it)),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(div().flex_1())
                        .child(push("Cancel", false, &theme).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.creating = None;
                                cx.notify();
                            },
                        )))
                        .child(
                            push("Add Key", true, &theme)
                                .debug_selector(|| "add the key".into())
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.make_key(window, cx)),
                                ),
                        ),
                )
                .into_any_element(),
        )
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
        if let Some((key, _)) = &self.key {
            key.update(cx, |it, cx| it.apply(theme, cx));
        }
        cx.notify();
    }

    /// A key's page, in the list's place.
    pub fn open_key(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.keys.get(at).cloned() else { return };
        let Some(opened) = self.session.read(cx).opened() else {
            self.error = Some("The connection isn't open.".into());
            return cx.notify();
        };
        let (db, read_only, theme) = (self.db, self.read_only, self.theme);
        let asking = (theme, self.connection.clone(), self.asker.clone());
        let page = cx
            .new(|cx| RedisKey::new(key.name, key.kind, db, opened, read_only, asking, window, cx));
        let hears = cx.subscribe(&page, |this, _, event: &KeyEvent, cx| match event {
            KeyEvent::Back => {
                this.key = None;
                cx.notify();
            }
            KeyEvent::Delete(name) => cx.emit(KeysEvent::Delete(name.clone())),
            KeyEvent::Console(name) => cx.emit(KeysEvent::View(name.clone())),
            KeyEvent::Renamed { from, to } => {
                if let Some(key) = this.keys.iter_mut().find(|it| it.name == *from) {
                    key.name.clone_from(to);
                }
                cx.notify();
            }
        });
        self.key = Some((page, hears));
        cx.notify();
    }

    /// A key deleted: its page closed, it left out of the list.
    pub fn forget(&mut self, name: &str, cx: &mut Context<Self>) {
        self.keys.retain(|it| it.name != name);
        self.total = self.total.map(|it| it.saturating_sub(1));
        self.key = None;
        cx.notify();
    }

    /// Whether a key may be made or changed here.
    pub fn writes(&self) -> bool {
        !self.read_only
    }

    /// The key's page closed, the keys in its place.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.key = None;
        cx.notify();
    }

    pub fn toggle_folder(&mut self, prefix: String, cx: &mut Context<Self>) {
        if !self.open.remove(&prefix) {
            self.open.insert(prefix);
        }
        cx.notify();
    }
}

impl Render for RedisKeys {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        if let Some((key, _)) = &self.key {
            return div().size_full().child(key.clone());
        }
        if let Some(form) = self.new_key_view(cx) {
            return div().size_full().child(form);
        }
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
            .when(!self.read_only, |it| {
                it.child(
                    push("New Key…", false, &theme).debug_selector(|| "new key".into()).on_click(
                        cx.listener(|this, _, window, cx| this.begin_new_key(window, cx)),
                    ),
                )
            })
            .child(
                push(if self.folders { "List" } else { "Folders" }, false, &theme)
                    .debug_selector(|| "keys as folders".into())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.folders = !this.folders;
                        cx.notify();
                    })),
            )
            .child(
                push("Refresh", false, &theme)
                    .debug_selector(|| "scan the keys".into())
                    .on_click(cx.listener(|this, _, _, cx| this.scan(cx))),
            );
        let count = match self.total {
            Some(total) => format!("{} keys shown · {total} in db{}", self.keys.len(), self.db),
            None => format!("{} keys shown · db{}", self.keys.len(), self.db),
        };
        let lines = match self.folders {
            true => shown(&self.keys, &self.open),
            false => (0..self.keys.len()).map(|at| Shown::Key { at, depth: 0 }).collect(),
        };
        let rows: Vec<gpui::AnyElement> = lines
            .into_iter()
            .filter_map(|line| match line {
                Shown::Folder { name, prefix, count, depth, is_open } => {
                    let selector = format!("folder {prefix}");
                    #[expect(clippy::cast_precision_loss, reason = "a folder's depth")]
                    let indent = px(depth as f32 * 14.0);
                    Some(
                        div()
                            .id(gpui::SharedString::from(selector.clone()))
                            .debug_selector(move || selector.clone())
                            .flex()
                            .gap(px(6.0))
                            .pl(indent + px(6.0))
                            .pr(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .hover(|it| it.bg(theme.row_hovered))
                            .cursor_pointer()
                            .child(div().text_color(theme.text3).child(if is_open {
                                "▾"
                            } else {
                                "▸"
                            }))
                            .child(div().flex_1().min_w_0().child(format!("{name}{DELIMITER}*")))
                            .child(div().text_color(theme.text3).child(count.to_string()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_folder(prefix.clone(), cx);
                            }))
                            .into_any_element(),
                    )
                }
                Shown::Key { at, depth } => {
                    let key = self.keys.get(at)?;
                    #[expect(clippy::cast_precision_loss, reason = "a key's depth")]
                    let indent = px(depth as f32 * 14.0);
                    Some(
                        div()
                            .id(("key", at))
                            .debug_selector(move || format!("key {at}"))
                            .flex()
                            .gap(px(8.0))
                            .pl(indent + px(6.0))
                            .pr(px(6.0))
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
                            .child(div().text_color(theme.text3).child(type_label(&key.kind)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_key(at, window, cx);
                            }))
                            .into_any_element(),
                    )
                }
            })
            .collect();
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
            .child(
                div()
                    .text_color(theme.text3)
                    .child("SCANned a page at a time, never KEYS. A key chosen opens its page."),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_open_show_what_is_in_them() {
        let keys: Vec<Key> = ["user:1:a", "user:1:b", "user:2", "session"]
            .iter()
            .map(|it| Key { name: (*it).into(), kind: "string".into() })
            .collect();
        let closed = shown(&keys, &HashSet::new());
        assert_eq!(closed.len(), 2, "the user folder and session");
        let open = HashSet::from(["user:".to_owned(), "user:1:".to_owned()]);
        let lines = shown(&keys, &open);
        let keys_at: Vec<(usize, usize)> = lines
            .iter()
            .filter_map(|it| match it {
                Shown::Key { at, depth } => Some((*at, *depth)),
                Shown::Folder { .. } => None,
            })
            .collect();
        assert_eq!(keys_at, [(0, 2), (1, 2), (2, 1), (3, 0)]);
    }
}
