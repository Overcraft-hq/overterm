//! The clipboard history (issue-tracker#189; Swift's `ClipboardHistory`, `ClipboardHotKeys`,
//! `ClipboardPanel`): Settings ▸ Clipboard, off by default. On, the clipboard's change count
//! is read a few times a second — nothing else is — and a copy that moved it is read, judged
//! (`overterm_clipboard::ClipboardCapture`) and kept in its SQLite file
//! (`overterm_clipboard::store`) on a thread of its own. Its key opens the history over
//! whatever app is in front; Edit ▸ Clipboard History opens it over the window. Off, nothing
//! is watched, no key is taken and nothing is kept. Agents get no tool for it.
//!
//! - **Never Overterm's own secrets**, nor a password manager's copy, nor what looks like a
//!   password or a token unless Settings keeps those — then marked and hidden.
//! - **A pick is pasted where it can be**: through the terminal pane's own paste when Overterm
//!   was in front; anywhere else it is put on the clipboard for the person's own paste —
//!   Overterm posts no key into another app.
//! - **An isolated run touches nothing of the person's** ([`History::isolated`]): its clipboard
//!   is a stand-in in its own folder ([`StandIn`]), its key a recorder ([`RecordedKeys`]).
//! - **What it touches is the platform's** (`overterm_platform::pasteboard`, `hot_key`): the
//!   Mac's and Windows'; Linux has no clipboard to watch for it yet, said in the panel.

mod board;
mod keys;
mod part;
mod picker;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

use futures::StreamExt as _;
use futures::channel::{mpsc as channel, oneshot};
use gpui::{App, AppContext as _, Context, Entity, Global, Task, Window};
use overterm_clipboard::store::{ClipItem, ClipboardStore};
use overterm_clipboard::{
    ClipKind, ClipboardCapture, ClipboardOptions, ClipboardSnapshot, format, marks,
};
use overterm_e2e::Node;
use overterm_platform::Platform;
use overterm_settings::keybindings::System;
use overterm_settings::keys::KeyCombo;
use overterm_window::{Notice, Question, Workspace};

pub use board::{Board, Memory, MemoryBoard, StandIn, SystemBoard};
pub use keys::{KeyState, Keys, RecordedKeys, SystemKeys};
pub use part::{SettingsPart, settings_part};
pub use picker::{Picker, Target, toggle};

/// How often the clipboard is looked at.
pub const EVERY: std::time::Duration = std::time::Duration::from_millis(400);
/// The limits are applied again once a day at a look: an item past its days goes even when
/// nothing new is copied.
const TRIM_EVERY: i64 = 86_400;
/// The items read for the panel.
const SHOWN: i64 = 200;

/// What a pick for another app says: the person pastes it.
pub const COPIED_NOTE: &str = "Copied to the clipboard — paste it where you were.";

/// The history's file, in Overterm's folder.
pub const FILE: &str = overterm_clipboard::store::FILE;

/// What a press of its key does.
type Press = Rc<dyn Fn(&mut App)>;
/// The person's own snippets, as they are now: the panel's second list.
pub type SnippetSource = Rc<dyn Fn(&App) -> Vec<overterm_snippets::Snippet>>;

/// The history's thread: the store is touched only there. A test's runs at once.
enum Store {
    Thread(mpsc::Sender<Job>),
    Inline(Option<ClipboardStore>),
}

type Job = Box<dyn FnOnce(&mut Option<ClipboardStore>) + Send>;

impl Store {
    fn thread() -> Store {
        let (send, jobs) = mpsc::channel::<Job>();
        let started =
            std::thread::Builder::new().name("overterm-clipboard".into()).spawn(move || {
                let mut store = None;
                for job in jobs {
                    job(&mut store);
                }
            });
        match started {
            Ok(_) => Store::Thread(send),
            Err(_) => Store::Inline(None),
        }
    }
}

/// Why a copy was or wasn't kept.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Said {
    Kept,
    Unchanged,
    Skipped(Option<String>),
}

/// Overterm's clipboard history: one for the app.
pub struct History {
    options: ClipboardOptions,
    active: bool,
    board: Box<dyn Board>,
    keys: Box<dyn Keys>,
    key_state: KeyState,
    store: Store,
    file: PathBuf,
    items: Vec<ClipItem>,
    query: String,
    /// Why the last copy wasn't kept, or that a pick was only copied.
    note: Option<String>,
    stored: usize,
    exists: bool,
    last_change: i64,
    /// The change count after a pick was put back on the clipboard: not a new copy.
    own_change: Option<i64>,
    last_trim: Option<i64>,
    offered_secrets: bool,
    said_taken: Option<String>,
    /// Whether it looks on a timer (a test calls [`poll`](Self::poll) itself).
    polls: bool,
    polling: Option<Task<()>>,
    pressing: Option<Task<()>>,
    reloads: u64,
    /// What a press of its key does: the app's.
    on_press: Option<Press>,
    /// The person's snippets, where the app has them.
    snippets: Option<SnippetSource>,
}

struct Shared(Entity<History>);

impl Global for Shared {}

/// The app's history, where it was started.
pub fn history(cx: &App) -> Option<Entity<History>> {
    cx.try_global::<Shared>().map(|it| it.0.clone())
}

impl History {
    /// The app's one: the system's clipboard and keys, or, in an isolated run, its stand-ins.
    pub fn start(platform: &Platform, cx: &mut App) -> Entity<History> {
        if let Some(shared) = cx.try_global::<Shared>() {
            return shared.0.clone();
        }
        let support = platform.folders().path(overterm_platform::Folder::Support).to_owned();
        let file = support.join(FILE);
        let (board, keys): (Box<dyn Board>, Box<dyn Keys>) =
            match (platform.pasteboard(), platform.hot_keys()) {
                (Some(board), Some(keys)) if !platform.is_isolated() => {
                    (Box::new(SystemBoard(board)), Box::new(SystemKeys::new(keys)))
                }
                (None, Some(keys)) if !platform.is_isolated() => {
                    (Box::new(Unwatched), Box::new(SystemKeys::new(keys)))
                }
                _ if platform.is_isolated() => {
                    let stand_in = StandIn::new(&support);
                    (Box::new(stand_in.clone()), Box::new(RecordedKeys::new(Some(stand_in))))
                }
                _ => (Box::new(Unwatched), Box::new(RecordedKeys::default())),
            };
        let history = cx.new(|cx| {
            let mut history = History::new(file, board, keys, Store::thread(), true, cx);
            history.on_press(picker::from_key);
            history
        });
        cx.set_global(Shared(history.clone()));
        history
    }

    fn new(
        file: PathBuf,
        board: Box<dyn Board>,
        keys: Box<dyn Keys>,
        store: Store,
        polls: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            options: ClipboardOptions::default(),
            active: false,
            board,
            keys,
            key_state: KeyState::Off,
            store,
            file,
            items: Vec::new(),
            query: String::new(),
            note: None,
            stored: 0,
            exists: false,
            last_change: 0,
            own_change: None,
            last_trim: None,
            offered_secrets: false,
            said_taken: None,
            polls,
            polling: None,
            pressing: None,
            reloads: 0,
            on_press: None,
            snippets: None,
        };
        this.refresh_count(cx);
        this
    }

    /// A test's: its board and keys, its store at once, no timer.
    #[cfg(test)]
    pub(crate) fn for_test(
        file: PathBuf,
        board: Box<dyn Board>,
        keys: Box<dyn Keys>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(file, board, keys, Store::Inline(None), false, cx)
    }

    /// What a press of its key does from now on.
    pub fn on_press(&mut self, press: impl Fn(&mut App) + 'static) {
        self.on_press = Some(Rc::new(press));
    }

    /// Where the panel's Snippets list comes from.
    pub fn set_snippets(&mut self, snippets: SnippetSource) {
        self.snippets = Some(snippets);
    }

    /// The person's snippets that the panel's filter matches.
    pub fn snippets(&self, cx: &App) -> Vec<overterm_snippets::Snippet> {
        let all = self.snippets.as_ref().map(|it| it(cx)).unwrap_or_default();
        overterm_snippets::matching(&all, &self.query)
    }

    /// Whether its file is there: Delete History… has something to delete.
    pub fn has_file(&self) -> bool {
        self.exists
    }

    /// An image item's picture, read on the history's thread.
    pub fn image_data(
        &mut self,
        id: i64,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Option<Vec<u8>>> {
        let (answer, answered) = oneshot::channel();
        self.on_store(
            move |store| store.as_ref().and_then(|it| it.image_data(id)),
            move |_, png, _| {
                let _ = answer.send(png);
            },
            cx,
        );
        answered
    }

    /// Settings ▸ Clipboard's Delete History…: asked first, then the file and what it kept.
    pub fn ask_to_delete_history(&mut self, cx: &mut Context<Self>) {
        let asks = Question {
            title: "Delete the clipboard history?".into(),
            words: "Everything it kept — pinned items too — is deleted with its file. There is no undo.".into(),
            answers: vec!["Delete History".into(), "Cancel".into()],
        };
        self.ask(asks, Self::delete_history, cx);
    }

    /// A snippet's command, filled in, pasted where `target` says.
    pub fn paste_text(&mut self, text: String, target: Target, cx: &mut Context<Self>) {
        self.put_text(&text, false);
        self.hand(Some(text), target, cx);
    }

    pub fn is_on(&self) -> bool {
        self.active
    }

    pub fn options(&self) -> &ClipboardOptions {
        &self.options
    }

    pub fn items(&self) -> &[ClipItem] {
        &self.items
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub fn key_state(&self) -> &KeyState {
        &self.key_state
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// How many items are kept, on or off.
    pub fn stored(&self) -> usize {
        self.stored
    }

    // On and off.

    /// The settings as they are now: started, stopped, the key taken again, the limits
    /// applied — and a question when something kept may go.
    pub fn apply(&mut self, new: ClipboardOptions, cx: &mut Context<Self>) {
        let old = self.options.clone();
        if new == old && new.enabled == self.active {
            return;
        }
        self.options = new.clone();
        if new.enabled {
            let starting = !self.active;
            if starting {
                self.begin(cx);
            }
            if starting || new.hot_key != old.hot_key {
                self.register_key(cx);
            }
            let limits = new.max_items != old.max_items || new.retention_days != old.retention_days;
            if !starting && limits {
                self.trim(cx);
            }
            if !starting && old.record_secrets && !new.record_secrets {
                self.offer_to_delete_secrets(cx);
            }
        } else if self.active {
            self.end(cx);
            self.offer_to_delete_history(cx);
        }
        cx.notify();
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        self.active = true;
        let file = self.file.clone();
        self.on_store(
            move |store| {
                if store.is_none() {
                    *store = Some(ClipboardStore::open(file));
                }
            },
            |this, (), cx| this.refresh_count(cx),
            cx,
        );
        // What is on the clipboard already is not a copy made now.
        self.last_change = self.board.change_count();
        if self.polls {
            self.polling = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(EVERY).await;
                    if this.update(cx, |it, cx| it.poll(cx)).is_err() {
                        return;
                    }
                }
            }));
        }
        self.trim(cx);
        // Secrets kept while they were kept — before a relaunch, or by a settings.json changed
        // while Overterm wasn't running — are offered for deletion, once a launch.
        if !self.options.record_secrets && !self.offered_secrets {
            self.offered_secrets = true;
            self.offer_to_delete_secrets(cx);
        }
    }

    fn end(&mut self, cx: &mut Context<Self>) {
        self.active = false;
        self.polling = None;
        self.pressing = None;
        self.keys.unregister();
        self.key_state = KeyState::Off;
        self.items.clear();
        self.note = None;
        self.reloads += 1;
        if self.said_taken.is_some() {
            overterm_window::set_notice(None, cx);
        }
        self.on_store(|store| *store = None, |this, (), cx| this.refresh_count(cx), cx);
    }

    fn register_key(&mut self, cx: &mut Context<Self>) {
        self.keys.unregister();
        self.pressing = None;
        let combo = self.options.hot_key.as_deref().and_then(KeyCombo::parse);
        let Some(combo) = combo else {
            self.key_state = KeyState::Unusable;
            return;
        };
        let (send, mut presses) = channel::unbounded::<()>();
        let pressed: overterm_platform::hot_key::Pressed = Arc::new(move || {
            let _ = send.unbounded_send(());
        });
        self.key_state = self.keys.register(&combo, pressed);
        if self.key_state == KeyState::Registered {
            self.pressing = Some(cx.spawn(async move |this, cx| {
                while presses.next().await.is_some() {
                    let press = this.update(cx, |it, _| it.on_press.clone()).ok().flatten();
                    if let Some(press) = press {
                        cx.update(|cx| press(cx));
                    }
                }
            }));
        }
        if matches!(self.key_state, KeyState::Taken(_)) {
            self.say_taken_once(&combo, cx);
        }
    }

    /// The key asked for again when it wasn't taken: the other app may have let it go.
    pub fn retry_key(&mut self, cx: &mut Context<Self>) {
        if self.active && matches!(self.key_state, KeyState::Taken(_) | KeyState::Unusable) {
            self.register_key(cx);
            cx.notify();
        }
    }

    /// "⌥Space is taken by another app".
    pub fn taken_title(combo: &KeyCombo) -> String {
        format!("{} is taken by another app", combo.display_on(System::current()))
    }

    /// The key another app holds, said once a launch as a notice in every window's strip.
    fn say_taken_once(&mut self, combo: &KeyCombo, cx: &mut Context<Self>) {
        let text = combo.text();
        if self.said_taken.as_deref() == Some(text.as_str()) {
            return;
        }
        self.said_taken = Some(text);
        let says = "Clipboard history is on, but its key does nothing: another app already has it — Raycast, Alfred and Signalbox take it by default. Pick another key in Settings ▸ Clipboard, or free it in that app.";
        let press: overterm_window::Press = Rc::new(|window: &mut Window, cx: &mut App| {
            overterm_window::set_notice(None, cx);
            overterm_settings_page::open_at("clipboard.hotkey", window, cx);
        });
        let dismiss: overterm_window::Press =
            Rc::new(|_, cx| overterm_window::set_notice(None, cx));
        let notice = Notice {
            id: "clipboard.key",
            words: Self::taken_title(combo).into(),
            says: says.into(),
            press,
            dismiss: Some(dismiss),
        };
        overterm_window::set_notice(Some(notice), cx);
    }

    // Watching.

    /// One look at the clipboard: its change count, and only when that moved, its contents
    /// read here and judged and kept on the history's thread.
    pub fn poll(&mut self, cx: &mut Context<Self>) {
        if !self.active {
            return;
        }
        let now = now();
        if trim_due(self.last_trim, now) {
            self.trim(cx);
        }
        let count = self.board.change_count();
        if count == self.last_change {
            return;
        }
        self.last_change = count;
        if Some(count) == self.own_change {
            return;
        }
        let copy = read(&*self.board, &self.options);
        // Changed while it was read: not one copy. The next look reads the new one.
        if self.board.change_count() != count {
            self.last_change = -1;
            return;
        }
        let options = self.options.clone();
        self.on_store(
            move |store| {
                let decided = ClipboardCapture::decide(&copy, &options);
                keep(decided, &copy, &options, store.as_ref(), now)
            },
            |this, said, cx| {
                match said {
                    Said::Kept => this.note = None,
                    Said::Skipped(Some(note)) => this.note = Some(note),
                    Said::Skipped(None) | Said::Unchanged => {}
                }
                this.reload(cx);
                this.refresh_count(cx);
            },
            cx,
        );
    }

    // Reading.

    pub fn set_query(&mut self, query: &str, cx: &mut Context<Self>) {
        if self.query != query {
            query.clone_into(&mut self.query);
            self.reload(cx);
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if !self.active {
            return;
        }
        self.reloads += 1;
        let (token, query) = (self.reloads, self.query.clone());
        self.on_store(
            move |store| store.as_ref().map(|it| it.recent(SHOWN, &query)).unwrap_or_default(),
            move |this, items, cx| {
                if token == this.reloads {
                    this.items = items;
                    cx.notify();
                }
            },
            cx,
        );
    }

    /// How many are kept — read from the file while the history is off too, so what was kept
    /// stays to be seen and deleted.
    pub fn refresh_count(&mut self, cx: &mut Context<Self>) {
        let file = self.file.clone();
        self.on_store(
            move |store| match store {
                Some(store) => (store.count(false), true),
                None if file.exists() => (ClipboardStore::open(&file).count(false), true),
                None => (0, false),
            },
            |this, (count, exists), cx| {
                (this.stored, this.exists) = (count, exists);
                cx.notify();
            },
            cx,
        );
    }

    // An item's verbs.

    pub fn toggle_pin(&mut self, item: &ClipItem, cx: &mut Context<Self>) {
        let (id, pinned) = (item.id, !item.pinned);
        self.change(move |store| store.set_pinned(id, pinned), cx);
    }

    pub fn delete(&mut self, item: &ClipItem, cx: &mut Context<Self>) {
        let id = item.id;
        self.change(move |store| store.delete(id), cx);
    }

    /// What isn't pinned, asked first.
    pub fn clear_unpinned(&mut self, cx: &mut Context<Self>) {
        let asks = Question {
            title: "Clear the clipboard history?".into(),
            words: "Every item that isn't pinned is deleted. Pinned ones stay.".into(),
            answers: vec!["Clear History".into(), "Cancel".into()],
        };
        self.ask(asks, |this, cx| this.change(ClipboardStore::clear_unpinned, cx), cx);
    }

    fn change(
        &mut self,
        body: impl FnOnce(&ClipboardStore) + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.on_store(
            move |store| {
                if let Some(store) = store {
                    body(store);
                }
            },
            |this, (), cx| {
                this.reload(cx);
                this.refresh_count(cx);
            },
            cx,
        );
    }

    /// The limits applied now: when it starts, when they change, and once a day at a look.
    pub fn trim(&mut self, cx: &mut Context<Self>) {
        let now = now();
        self.last_trim = Some(now);
        let (max, days) = (self.options.max_items, self.options.retention_days);
        self.change(move |store| store.enforce_limits(max, days, now), cx);
    }

    // Questions.

    /// Turned off: what was kept is offered for deletion, pinned items too.
    fn offer_to_delete_history(&mut self, cx: &mut Context<Self>) {
        if !self.file.exists() {
            return;
        }
        let asks = Question {
            title: "Delete the clipboard history?".into(),
            words: "Overterm has stopped watching the clipboard. What it kept — pinned items too — stays in its file in Overterm's folder until you delete it.".into(),
            answers: vec!["Delete History".into(), "Keep It".into()],
        };
        self.ask(asks, Self::delete_history, cx);
    }

    /// Copies that look secret no longer kept: those kept are offered for deletion.
    fn offer_to_delete_secrets(&mut self, cx: &mut Context<Self>) {
        self.on_store(
            |store| store.as_ref().map_or(0, |it| it.count(true)),
            |this, count, cx| {
                if count == 0 {
                    return;
                }
                let title = if count == 1 {
                    "Delete the copy kept that looks like a password or a token?".to_owned()
                } else {
                    format!("Delete the {count} copies kept that look like passwords or tokens?")
                };
                let asks = Question {
                    title: title.into(),
                    words: "From now on such copies aren't kept. Those kept already — pinned ones too — stay in the history until deleted.".into(),
                    answers: vec!["Delete Them".into(), "Keep Them".into()],
                };
                this.ask(
                    asks,
                    |this, cx| {
                        this.change(
                            |store| {
                                store.delete_secrets();
                            },
                            cx,
                        );
                    },
                    cx,
                );
            },
            cx,
        );
    }

    /// The file and its journal gone; a fresh one is made if the history is on.
    pub fn delete_history(&mut self, cx: &mut Context<Self>) {
        let (file, reopen) = (self.file.clone(), self.active);
        self.items.clear();
        self.on_store(
            move |store| {
                *store = None;
                for suffix in ["", "-journal", "-wal", "-shm"] {
                    let mut path = file.clone().into_os_string();
                    path.push(suffix);
                    let _ = std::fs::remove_file(path);
                }
                if reopen {
                    *store = Some(ClipboardStore::open(file));
                }
            },
            |this, (), cx| {
                this.reload(cx);
                this.refresh_count(cx);
            },
            cx,
        );
    }

    /// Asked in the corner of the window in front, or of the last one: the first answer is
    /// the yes. With no window, nothing is done.
    fn ask(
        &mut self,
        asks: Question,
        then: impl FnOnce(&mut History, &mut Context<History>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
            let Some(front) = front.or_else(|| overterm_window::windows(cx).pop()) else { return };
            let _ = front.update(cx, |workspace, window, cx| {
                workspace.ask_corner(
                    asks,
                    move |_, answer, _, cx| {
                        if answer == Some(0) {
                            let _ = this.update(cx, |it, cx| then(it, cx));
                        }
                    },
                    window,
                    cx,
                );
            });
        });
    }

    // Pasting.

    /// An item put back on the clipboard (a secret one with Overterm's marks), then pasted where
    /// `target` says. `done` once it is.
    pub fn pick(&mut self, item: &ClipItem, target: Target, cx: &mut Context<Self>) {
        let (text, secret) = (item.text.clone(), item.secret);
        if item.kind != ClipKind::Image {
            self.put_text(&text, secret);
            return self.hand(Some(text), target, cx);
        }
        let id = item.id;
        self.on_store(
            move |store| store.as_ref().and_then(|it| it.image_data(id)),
            move |this, png, cx| {
                if let Some(png) = png {
                    this.own_change = Some(this.board.write_png(&png));
                    this.last_change = this.own_change.unwrap_or_default();
                    this.hand(None, target, cx);
                }
            },
            cx,
        );
    }

    /// Only onto the clipboard: the panel's Copy.
    pub fn copy(&mut self, item: &ClipItem, cx: &mut Context<Self>) {
        self.pick(item, Target::Copy, cx);
    }

    fn put_text(&mut self, text: &str, secret: bool) {
        let written: &[&str] = if secret { &marks::ON_A_SECRET } else { &[] };
        let count = self.board.write_text(text, written);
        self.own_change = Some(count);
        self.last_change = count;
    }

    fn hand(&mut self, text: Option<String>, target: Target, cx: &mut Context<Self>) {
        match target {
            Target::Terminal(pane) => {
                let Some(text) = text else {
                    // A picture isn't typed: it is on the clipboard for a paste.
                    self.note = Some(COPIED_NOTE.into());
                    return cx.notify();
                };
                let _ = pane.update(cx, |it, cx| it.paste_text(&text, cx));
            }
            Target::App(app) => {
                self.board.record_paste(&app);
                self.note = Some(COPIED_NOTE.into());
            }
            Target::Copy => {}
        }
        cx.notify();
    }

    /// What it says of itself to a scenario.
    pub fn nodes(&self) -> Vec<Node> {
        let state = if self.active { "on" } else { "off" };
        let key = self.options.hot_key.clone().unwrap_or_default();
        let key = format!("{key} {} ({})", self.key_state.word(), self.keys.kind());
        let mut nodes = vec![
            Node::new("state").id("clipboard.state").text(state),
            Node::new("key").id("clipboard.key").text(&key),
            Node::new("board").id("clipboard.board").text(self.board.kind()),
            Node::new("count").id("clipboard.stored").text(&self.stored.to_string()),
        ];
        if let Some(note) = &self.note {
            nodes.push(Node::new("note").id("clipboard.note").text(note));
        }
        for item in &self.items {
            let mut row =
                Node::new("row").id(&format!("clipboard.row.{}", item.id)).text(&said(item));
            if item.pinned {
                row = row.state("pinned");
            }
            if item.secret {
                row = row.state("secret");
            }
            nodes.push(row.child(Node::new("kind").text(item.kind.name())));
        }
        nodes
    }

    // The thread.

    /// `work` on the history's thread with its store, then `done` with its answer here.
    fn on_store<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut Option<ClipboardStore>) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        match &mut self.store {
            Store::Inline(store) => {
                let value = work(store);
                done(self, value, cx);
            }
            Store::Thread(jobs) => {
                let (answer, answered) = oneshot::channel();
                let job: Job = Box::new(move |store| {
                    let _ = answer.send(work(store));
                });
                if jobs.send(job).is_err() {
                    return;
                }
                cx.spawn(async move |this, cx| {
                    if let Ok(value) = answered.await {
                        let _ = this.update(cx, |it, cx| done(it, value, cx));
                    }
                })
                .detach();
            }
        }
    }
}

/// Where there is no clipboard to watch: Linux, for now.
struct Unwatched;

impl Board for Unwatched {
    fn change_count(&self) -> i64 {
        0
    }
    fn types(&self) -> std::collections::BTreeSet<String> {
        std::collections::BTreeSet::new()
    }
    fn text(&self) -> Option<String> {
        None
    }
    fn png(&self) -> Option<Vec<u8>> {
        None
    }
    fn front_app(&self) -> (String, String) {
        (String::new(), String::new())
    }
    fn write_text(&mut self, _: &str, _: &[&str]) -> i64 {
        0
    }
    fn write_png(&mut self, _: &[u8]) -> i64 {
        0
    }
    fn kind(&self) -> &'static str {
        "none"
    }
}

/// An item as its row says it: a secret one hidden, a picture by its summary.
pub fn said(item: &ClipItem) -> String {
    if item.secret {
        return format::HIDDEN.to_owned();
    }
    format::line(&item.text, 120)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |it| it.as_secs().cast_signed())
}

/// Whether a day has passed since the limits were last applied.
fn trim_due(last: Option<i64>, now: i64) -> bool {
    last.is_none_or(|last| now - last >= TRIM_EVERY || now < last)
}

/// The board's kinds, and its text or picture only when they may be kept: an excluded app's
/// copy and a marked one are never read.
fn read(board: &dyn Board, options: &ClipboardOptions) -> ClipboardSnapshot {
    let (app, app_name) = board.front_app();
    let mut copy = ClipboardSnapshot { types: board.types(), app, app_name, ..Default::default() };
    if copy.types.contains(marks::OVERTERM_SECRET) {
        return copy;
    }
    if !copy.app.is_empty() && options.excluded_apps.contains(&copy.app) {
        return copy;
    }
    if marks::is_private(&copy.types) && !options.record_secrets {
        return copy;
    }
    copy.text = board.text().filter(|it| !it.is_empty());
    if copy.text.is_none() {
        copy.image = board.png();
    }
    copy
}

fn keep(
    capture: ClipboardCapture,
    copy: &ClipboardSnapshot,
    options: &ClipboardOptions,
    store: Option<&ClipboardStore>,
    now: i64,
) -> Said {
    let Some(store) = store else { return Said::Unchanged };
    match capture {
        ClipboardCapture::Skip { note } => return Said::Skipped(note),
        ClipboardCapture::Text { text, kind, secret } => {
            // The same text copied twice in a row is one item.
            if store.last_text().as_deref() == Some(text.as_str()) {
                return Said::Unchanged;
            }
            store.insert_text(&text, kind, &copy.app, &copy.app_name, secret, now);
        }
        ClipboardCapture::Image { data, secret } => {
            let summary = image_summary(&data);
            store.insert_image(&data, &summary, &copy.app, &copy.app_name, secret, now);
        }
    }
    store.enforce_limits(options.max_items, options.retention_days, now);
    Said::Kept
}

/// "Image · 1440×900 · 312 KB": the size from the PNG's header.
pub fn image_summary(png: &[u8]) -> String {
    let size = png
        .get(16..24)
        .filter(|_| png.starts_with(b"\x89PNG\r\n\x1a\n") && png.get(12..16) == Some(b"IHDR"))
        .map(|it| {
            let wide = u32::from_be_bytes([it[0], it[1], it[2], it[3]]);
            let high = u32::from_be_bytes([it[4], it[5], it[6], it[7]]);
            format!("{wide}×{high} · ")
        })
        .unwrap_or_default();
    format!("Image · {size}{}", format::bytes(png.len() as i64))
}
