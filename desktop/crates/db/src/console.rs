//! A connection's console (Swift's `SQLConsole`): its text, kept in a file
//! of the app's beside the connections, and what its last run answered.
//!
//! - ⌘↩ runs the selection's statements, else the one at the caret; ⇧⌘↩ all
//!   of them. They go one after another; one that fails stops the rest.
//! - A statement that destroys is asked about first (always on production,
//!   its name typed), as Settings ▸ Database says; a read-only connection
//!   refuses a write before it is sent, in the driver.
//! - Stop asks the server to stop it where the driver can, and the answer
//!   isn't waited for.
//! - A connection not open yet is opened first; what was asked runs then.
//! - `:name` placeholders are asked for first, each written as a value in
//!   the connection's own SQL; the values are kept for the console's life,
//!   never in a file.
//! - An UPDATE's or a DELETE's rows are counted first, read only and under a
//!   time limit, and the question says how many (`database.countBeforeWrite`);
//!   never inside a transaction the console has open.
//! - What ran goes to the connection's history, masked; a query can be kept
//!   by name, under the connection in the list.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use gpui::{
    AnyWindowHandle, AppContext as _, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent,
    Render, SharedString, Subscription, Task, WeakEntity, Window, div, prelude::*, px,
};
use overterm_database::connection::{Connection, Kind};
use overterm_database::history::Recorded;
use overterm_database::observability::{Payload, Refresh, TimeRange};
use overterm_database::result::QueryResult;
use overterm_database::row_count::{self, Outcome};
use overterm_database::{parameters, transactions};
use overterm_editor::{EditorEvent, EditorPane, Look, Options};
use overterm_field::{Field, FieldEvent, here};
use overterm_window::{ChromeTheme, Confirmation, Workspace, push};

use crate::grid::{self, Grid, GridEvent};
use crate::history::{HistoryEvent, HistoryView, clipboard};
use crate::hub::Databases;
use crate::observe::{Observed, ObservedEvent};
use crate::row::{RowEvent, RowSheet};
use crate::session::{Ran, Session, State};
use crate::statements;

/// What the settings say of running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wishes {
    /// `database.rowLimit`.
    pub row_limit: usize,
    /// `database.confirmDestructive`.
    pub confirm: bool,
    /// `database.countBeforeWrite`.
    pub count: bool,
    /// `database.discover`: Found Here lists Docker's databases.
    pub discover: bool,
}

impl Default for Wishes {
    fn default() -> Self {
        Self { row_limit: 500, confirm: true, count: true, discover: true }
    }
}

/// A name asked for in the console's place: a query kept under it.
pub struct Naming {
    /// What is kept.
    pub text: String,
    pub field: Entity<Field>,
    _hears: Subscription,
}

/// The `:name` values a run waits for.
pub struct Asking {
    pub statements: Vec<String>,
    pub fields: Vec<(String, Entity<Field>)>,
    _hears: Vec<Subscription>,
}

/// Why a count wasn't made inside the console's transaction.
pub const TRANSACTION_OPEN: &str =
    "a transaction is open in the console, and counting inside it could end it";
const AUTOCOMMIT: &str = "autocommit was changed in this session, so a transaction may be open, and counting would commit it";

pub struct Console {
    pub connection: Connection,
    pub session: Entity<Session>,
    pub editor: Entity<EditorPane>,
    pub grid: Option<Entity<Grid>>,
    /// What the last run came to; `true` where it failed.
    pub status: Option<(String, bool)>,
    /// What waits to run: after the connection opens, or the one before.
    pending: VecDeque<String>,
    /// The connection is being opened for what waits.
    opening: bool,
    pub wishes: Wishes,
    window: WeakEntity<Workspace>,
    /// The window it is in, for what it asks.
    handle: AnyWindowHandle,
    theme: ChromeTheme,
    file: Option<PathBuf>,
    _save: Option<Task<()>>,
    _grid: Option<Subscription>,
    _resolving: Option<Task<()>>,
    /// The Server page in the console's place, where its engine has one.
    pub server: Option<Entity<crate::server::Server>>,
    pub shows_server: bool,
    /// The Users page in the console's place, where its engine has users.
    pub users: Option<Entity<crate::users::Users>>,
    pub shows_users: bool,
    /// The console is on screen: its page shows, and it is the one shown.
    pub is_shown: bool,
    /// The row sheet, while it is over the window.
    pub row: Option<(Entity<RowSheet>, Subscription)>,
    /// The history in the console's place.
    pub history: Option<(Entity<HistoryView>, Subscription)>,
    pub shows_history: bool,
    /// A Kafka topic followed in the result's place (TAIL).
    pub tail: Option<crate::tail::Tail>,
    /// What a Prometheus, Loki or Tempo query gave back, drawn in the
    /// result's place.
    pub observed: Option<(Entity<Observed>, Subscription)>,
    /// The window of time those queries look at (Swift's session `range`).
    pub range: TimeRange,
    /// How often a graph is asked again while the console shows (Prometheus).
    pub refresh: Refresh,
    refreshing: Option<Task<()>>,
    /// A storage connection's files, in the whole console's place.
    pub storage: Option<Entity<crate::storage::StorageView>>,
    /// A Redis database's keys in the console's place.
    pub keys: Option<(Entity<crate::redis::RedisKeys>, Subscription)>,
    pub shows_keys: bool,
    /// Redis's Pub/Sub in the console's place.
    pub pubsub: Option<Entity<crate::pubsub::PubSub>>,
    pub shows_pubsub: bool,
    /// Save Query's name, while it is asked.
    pub naming: Option<Naming>,
    /// The `:name` values, while they are asked.
    pub asking: Option<Asking>,
    /// The values given, for the next time they are asked.
    pub values: HashMap<String, String>,
    /// Whether what ran here left a transaction open.
    pub transaction: transactions::State,
    /// Where the last statement failed, as its server said: kept with its
    /// word while the statement stands in the text, gone once it is edited.
    pub error_mark: Option<ErrorMark>,
    /// A write's rows being counted; it runs to its ROLLBACK even when stopped.
    counting: Option<Task<()>>,
    count_stopped: bool,
    hub: WeakEntity<Databases>,
    _hears: Vec<Subscription>,
}

/// What a console asks of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConsoleEvent {
    /// A trace by its id, in a Tempo connection's console.
    OpenTrace(String),
}

impl gpui::EventEmitter<ConsoleEvent> for Console {}

/// A console's file: `<name> — <its id's first 8>.sql`, as Swift names it.
pub fn file_name(connection: &Connection) -> String {
    let safe = connection.name.replace(['/', ':'], "-");
    let id: String = connection.id.chars().take(8).collect();
    format!("{safe} — {id}.sql")
}

/// What a console is made in.
pub struct Around {
    /// Where its text is kept; none: in memory.
    pub folder: Option<PathBuf>,
    pub workspace: WeakEntity<Workspace>,
    pub wishes: Wishes,
    pub theme: ChromeTheme,
    pub hub: WeakEntity<Databases>,
}

impl Console {
    pub fn new(
        connection: Connection,
        session: Entity<Session>,
        around: Around,
        cx_window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Around { folder, workspace: window, wishes, theme, hub } = around;
        let file = folder.map(|it| it.join(file_name(&connection)));
        let help = overterm_database::console::kind::help(connection.kind);
        let text = file
            .as_ref()
            .and_then(|it| std::fs::read_to_string(it).ok())
            .unwrap_or_else(|| help.to_owned());
        let language = if connection.kind.uses_server() || connection.kind.is_file() {
            overterm_syntax::Language::named("sql")
        } else {
            None
        };
        let options = Options {
            name: format!("Console of {}", connection.name).into(),
            placeholder: "A statement; ⌘↩ runs it".into(),
            language,
            knower: crate::completing::knower(session.downgrade(), connection.kind),
            ..Options::default()
        };
        let editor =
            cx.new(|cx| EditorPane::with_text(text, options, Look::default(), cx_window, cx));
        let hears = vec![
            cx.subscribe(&editor, |this, _, event, cx| {
                if let EditorEvent::Changed = event {
                    this.keep(cx);
                    this.move_error_mark(cx);
                }
            }),
            cx.observe(&session, Self::session_changed),
            Self::run_keys(&editor, cx),
        ];
        Self {
            connection,
            session,
            editor,
            grid: None,
            status: None,
            pending: VecDeque::new(),
            opening: false,
            wishes,
            window,
            handle: cx_window.window_handle(),
            theme,
            file,
            _save: None,
            _grid: None,
            _resolving: None,
            row: None,
            server: None,
            shows_server: false,
            users: None,
            shows_users: false,
            is_shown: false,
            history: None,
            shows_history: false,
            keys: None,
            shows_keys: false,
            pubsub: None,
            shows_pubsub: false,
            tail: None,
            observed: None,
            storage: None,
            range: TimeRange::H1,
            refresh: Refresh::Off,
            refreshing: None,
            naming: None,
            asking: None,
            values: HashMap::new(),
            transaction: transactions::State::default(),
            error_mark: None,
            counting: None,
            count_stopped: false,
            hub,
            _hears: hears,
        }
    }

    pub fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }

    pub fn text(&self, cx: &gpui::App) -> String {
        self.editor.read(cx).text().to_string()
    }

    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.editor.update(cx, |it, cx| it.set_text(text, window, cx));
    }

    pub fn is_running(&self, cx: &gpui::App) -> bool {
        self.session.read(cx).is_running || self.counting.is_some()
    }

    /// Puts `text` in at the caret on a line of its own, not run.
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.text(cx);
        let caret = self.editor.read(cx).selections(cx).first().map_or(now.len(), |it| it.end);
        let caret =
            (0..=caret.min(now.len())).rev().find(|it| now.is_char_boundary(*it)).unwrap_or(0);
        let before = &now[..caret];
        let lead = if before.is_empty() || before.ends_with('\n') { "" } else { "\n" };
        let new = format!("{before}{lead}{text}\n{}", &now[caret..]);
        let end = caret + lead.len() + text.len();
        self.editor.update(cx, |it, cx| {
            it.set_text(new, window, cx);
            it.select(std::slice::from_ref(&(end..end)), cx);
        });
        self.shows_history = false;
        let shown = self.is_shown;
        self.set_shown(shown, cx);
        window.focus(&self.editor.focus_handle(cx), cx);
    }

    /// The statement at the caret, or the selection: what Save Query keeps.
    pub fn statement(&self, cx: &gpui::App) -> String {
        let text = self.text(cx);
        let selected = self.editor.read(cx).selections(cx).first().cloned().unwrap_or(0..0);
        if !selected.is_empty() {
            return text.get(selected).unwrap_or_default().trim().to_owned();
        }
        statements::to_run(self.connection.kind, &text, selected).join(";\n")
    }

    /// Explain: the plan of the statement at the caret in the result, the
    /// statement itself not run (Analyze runs a read to time it); not kept
    /// in the history.
    pub fn explain(&mut self, analyze: bool, cx: &mut Context<Self>) {
        if self.is_running(cx) || !self.pending.is_empty() {
            return;
        }
        let statement = self.statement(cx);
        let plan = match overterm_database::explain::plan(self.connection.kind, &statement, analyze)
        {
            Ok(plan) => plan,
            Err(why) => {
                self.status = Some((why, true));
                return cx.notify();
            }
        };
        let (console, limit) = (cx.weak_entity(), self.wishes.row_limit);
        let (sent_statement, note) = (plan.statement.clone(), plan.note);
        self.status = Some(("Explaining…".into(), false));
        let sent = self.session.update(cx, |it, cx| {
            it.run(plan.statement, limit, cx, move |ran, cx| {
                let _ = console.update(cx, |it, cx| {
                    it.answered(sent_statement, ran, None, (limit, TimeRange::H1, 0.0), false, cx);
                    if matches!(it.status, Some((_, false))) {
                        let what = if analyze { "Plan, timed" } else { "Plan · nothing ran" };
                        let words = match &note {
                            Some(note) => format!("{what} · {note}"),
                            None => what.to_owned(),
                        };
                        it.status = Some((words, false));
                    }
                    cx.notify();
                });
            })
        });
        if !sent {
            self.status = Some(("The connection isn't open.".into(), true));
        }
        cx.notify();
    }

    /// Save Query: its name asked in the console's place, the subject of
    /// the statement offered.
    pub fn begin_save(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let suggested = overterm_database::console::kind::subject(self.connection.kind, &text)
            .unwrap_or_default();
        let field = cx.new(|cx| {
            let mut field = Field::new("Name", cx);
            field.set_text(&suggested, cx);
            field.select_all(cx);
            field
        });
        let hears =
            here::subscribe(&field, window, cx, |this, field, event: &FieldEvent, window, cx| {
                match event {
                    FieldEvent::Entered(_) => this.finish_save(window, cx),
                    FieldEvent::Escaped => this.cancel_save(window, cx),
                    FieldEvent::Changed => cx.notify(),
                    said => clipboard(field, said, cx),
                }
            });
        let focus = field.focus_handle(cx);
        window.focus(&focus, cx);
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
        self.naming = Some(Naming { text, field, _hears: hears });
        cx.notify();
    }

    /// The saved query the name would replace: the same name, trimmed.
    pub fn replaced(&self, cx: &gpui::App) -> Option<String> {
        let naming = self.naming.as_ref()?;
        let name = naming.field.read(cx).text().trim().to_owned();
        if name.is_empty() {
            return None;
        }
        let hub = self.hub.upgrade()?;
        let kept = &hub.read(cx).kept;
        kept.saved
            .iter()
            .find(|it| it.connection == self.connection.id && it.name == name)
            .map(|it| it.name.clone())
    }

    pub fn finish_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.naming.take() else { return };
        let name = naming.field.read(cx).text().trim().to_owned();
        if name.is_empty() || naming.text.trim().is_empty() {
            self.naming = Some(naming);
            return;
        }
        let id = self.connection.id.clone();
        let _ = self.hub.update(cx, |it, cx| it.save_query(&name, &naming.text, &id, cx));
        self.status = Some((
            format!("Saved as “{name}”, under {} in the list.", self.connection.name),
            false,
        ));
        window.focus(&self.editor.focus_handle(cx), cx);
        cx.notify();
    }

    pub fn cancel_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.naming = None;
        window.focus(&self.editor.focus_handle(cx), cx);
        cx.notify();
    }

    /// A Redis database's keys, or the console again; scanned when first shown.
    pub fn toggle_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shows_keys = !self.shows_keys;
        (self.shows_history, self.shows_server, self.shows_users) = (false, false, false);
        self.shows_pubsub = false;
        if self.shows_keys && self.keys.is_none() {
            let (session, theme) = (self.session.clone(), self.theme);
            let connection = self.connection.clone();
            let asker = crate::asker::Asker { workspace: self.window.clone(), handle: self.handle };
            let view = cx.new(|cx| {
                crate::redis::RedisKeys::new(session, &connection, (theme, asker), window, cx)
            });
            let hears = here::subscribe(
                &view,
                window,
                cx,
                |this, _, event: &crate::redis::KeysEvent, _, cx| match event {
                    crate::redis::KeysEvent::View(key) => {
                        this.shows_keys = false;
                        let line = format!("VIEW {}", overterm_database::redis::quoted(key));
                        this.send(vec![line], cx);
                    }
                    crate::redis::KeysEvent::Delete(key) => this.ask_unlink(key.clone(), cx),
                },
            );
            view.update(cx, |it, cx| it.scan(cx));
            self.keys = Some((view, hears));
        }
        let shown = self.is_shown;
        self.set_shown(shown, cx);
    }

    /// Pub/Sub, or the console again. Left, it stops listening.
    pub fn toggle_pubsub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shows_pubsub = !self.shows_pubsub;
        (self.shows_history, self.shows_server, self.shows_users) = (false, false, false);
        self.shows_keys = false;
        if self.shows_pubsub && self.pubsub.is_none() {
            let (session, theme) = (self.session.clone(), self.theme);
            let connection = self.connection.clone();
            let asker = crate::asker::Asker { workspace: self.window.clone(), handle: self.handle };
            self.pubsub = Some(cx.new(|cx| {
                crate::pubsub::PubSub::new(session, &connection, (theme, asker), window, cx)
            }));
        }
        if !self.shows_pubsub
            && let Some(pubsub) = &self.pubsub
        {
            pubsub.update(cx, |it, cx| it.stop(cx));
        }
        let shown = self.is_shown;
        self.set_shown(shown, cx);
    }

    /// The history, or the console again.
    pub fn toggle_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shows_history = !self.shows_history;
        self.shows_server = false;
        self.shows_users = false;
        self.shows_keys = false;
        self.shows_pubsub = false;
        if self.shows_history && self.history.is_none() {
            let Some(hub) = self.hub.upgrade() else { return };
            let (connection, theme) = (self.connection.clone(), self.theme);
            let view = cx.new(|cx| HistoryView::new(hub, connection, theme, window, cx));
            let hears =
                here::subscribe(&view, window, cx, |this, _, event: &HistoryEvent, window, cx| {
                    match event {
                        HistoryEvent::Insert(text) => this.insert(text, window, cx),
                        HistoryEvent::SaveAs(text) => {
                            this.shows_history = false;
                            this.begin_save(text.clone(), window, cx);
                        }
                    }
                });
            self.history = Some((view, hears));
        }
        let shown = self.is_shown;
        self.set_shown(shown, cx);
    }

    /// The text to its file, a little after the last key.
    fn keep(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.file.clone() else { return };
        let text = self.text(cx);
        self._save = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
            cx.background_spawn(async move {
                if let Some(folder) = file.parent() {
                    let _ = std::fs::create_dir_all(folder);
                }
                let _ = std::fs::write(&file, text);
            })
            .await;
        }));
    }

    /// The connection opened, or failed to: what waits runs, or is let go.
    fn session_changed(&mut self, session: Entity<Session>, cx: &mut Context<Self>) {
        if !self.opening {
            return cx.notify();
        }
        match session.read(cx).state.clone() {
            State::Open => {
                self.opening = false;
                self.next(cx);
            }
            State::Failed(why) => {
                (self.opening, self.status) = (false, Some((why, true)));
                self.pending.clear();
            }
            State::Closed => {
                self.opening = false;
                self.pending.clear();
            }
            State::Opening => {}
        }
        cx.notify();
    }

    /// ⌘↩: the selection's statements, else the one at the caret; their
    /// `:name` values asked first.
    pub fn run(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let kind = self.connection.kind;
        let text = self.text(cx);
        let statements = if all {
            statements::all(kind, &text)
        } else {
            let selected = self.editor.read(cx).selections(cx).first().cloned().unwrap_or(0..0);
            statements::to_run(kind, &text, selected)
        };
        self.run_statements(statements, window, cx);
    }

    /// Runs these, their `:name` values asked first.
    pub fn run_statements(
        &mut self,
        statements: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = self.connection.kind;
        if statements.is_empty() || self.is_running(cx) || !self.pending.is_empty() {
            return;
        }
        let names = parameters::names(&statements, kind);
        if names.is_empty() {
            return self.send(statements, cx);
        }
        self.ask_values(statements, names, window, cx);
    }

    /// A field a name, the last values in them.
    fn ask_values(
        &mut self,
        statements: Vec<String>,
        names: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut fields = Vec::new();
        let mut hears = Vec::new();
        for name in names {
            let value = self.values.get(&name).cloned().unwrap_or_default();
            let field = cx.new(|cx| {
                let mut field = Field::new(format!(":{name}"), cx);
                field.set_text(&value, cx);
                field.select_all(cx);
                field
            });
            hears.push(here::subscribe(
                &field,
                window,
                cx,
                |this, field, event: &FieldEvent, window, cx| match event {
                    FieldEvent::Entered(_) => this.values_given(window, cx),
                    FieldEvent::Escaped => this.values_refused(window, cx),
                    FieldEvent::Changed => {}
                    said => clipboard(field, said, cx),
                },
            ));
            fields.push((name, field));
        }
        if let Some((_, first)) = fields.first() {
            let focus = first.focus_handle(cx);
            window.focus(&focus, cx);
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        self.asking = Some(Asking { statements, fields, _hears: hears });
        cx.notify();
    }

    /// The values typed: kept for next time, written in, sent.
    pub fn values_given(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asking) = self.asking.take() else { return };
        for (name, field) in &asking.fields {
            self.values.insert(name.clone(), field.read(cx).text().to_owned());
        }
        window.focus(&self.editor.focus_handle(cx), cx);
        match parameters::filled(&asking.statements, &self.values, self.connection.kind) {
            Some(filled) => self.send(filled, cx),
            None => {
                self.status = Some(("A value is missing.".into(), true));
                cx.notify();
            }
        }
    }

    pub fn values_refused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.asking = None;
        self.status = Some(("Not run.".into(), false));
        window.focus(&self.editor.focus_handle(cx), cx);
        cx.notify();
    }

    /// Runs these, one after another.
    pub fn send(&mut self, statements: Vec<String>, cx: &mut Context<Self>) {
        if statements.is_empty() || self.is_running(cx) || !self.pending.is_empty() {
            return;
        }
        self.pending = statements.into();
        let state = self.session.read(cx).state.clone();
        match state {
            State::Open => self.next(cx),
            State::Opening => {
                self.opening = true;
                self.status = Some(("Connecting…".into(), false));
            }
            State::Closed | State::Failed(_) => {
                self.opening = true;
                self.status = Some(("Connecting…".into(), false));
                self.session.update(cx, |it, cx| it.open(cx));
            }
        }
        cx.notify();
    }

    /// The next statement: asked first where it destroys, then sent.
    fn next(&mut self, cx: &mut Context<Self>) {
        let Some(statement) = self.pending.pop_front() else { return };
        let kind = self.connection.kind;
        let named = overterm_database::console::kind::typed_name(kind, &statement).is_some();
        if !named
            && self.wishes.count
            && !self.connection.read_only
            && row_count::applies(&statement, kind)
        {
            return self.count(statement, cx);
        }
        let Some(asked) = statements::question(&statement, &self.connection, self.wishes.confirm)
        else {
            return self.go(statement, cx);
        };
        let confirmation = Confirmation {
            title: asked.title.into(),
            scope: Some(asked.scope.into()),
            is_grave: asked.is_grave,
            lines: asked.lines.into_iter().map(SharedString::from).collect(),
            typed: asked.typed.map(SharedString::from),
            button: "Run".into(),
            refusal: Some("Don't Run".into()),
            is_destructive: true,
            ..Confirmation::default()
        };
        self.confirm(confirmation, statement, cx);
    }

    /// Its rows counted, then asked with the number.
    fn count(&mut self, statement: String, cx: &mut Context<Self>) {
        let kind = self.connection.kind;
        let count = match row_count::count(&statement, kind) {
            Err(refusal) => {
                return self.ask_count(statement, Outcome::NotCounted(refusal.words()), cx);
            }
            Ok(count) => count,
        };
        if self.transaction.open {
            return self.ask_count(statement, Outcome::NotCounted(TRANSACTION_OPEN.into()), cx);
        }
        if matches!(kind, Kind::Mysql | Kind::Mariadb) && self.transaction.autocommit_touched {
            return self.ask_count(statement, Outcome::NotCounted(AUTOCOMMIT.into()), cx);
        }
        let Some(opened) = self.session.read(cx).opened() else {
            return self.ask_count(
                statement,
                Outcome::NotCounted("the count didn't run".into()),
                cx,
            );
        };
        let schema =
            count.schema.clone().or_else(|| self.session.read(cx).schemas.first().cloned());
        let sending = row_count::sending(&count, kind);
        self.status = Some(("Counting the rows it changes…".into(), false));
        // Its transaction from start to ROLLBACK in one piece: Stop asks the
        // server to stop the count, and the ROLLBACK is sent all the same.
        let work = cx.background_spawn(async move {
            let driver = &opened.driver;
            let mut answer: Option<Result<QueryResult, String>> = None;
            for line in &sending.before {
                if let Err(error) = driver.execute(line, 1).await {
                    answer = Some(Err(error.to_string()));
                    break;
                }
            }
            if answer.is_none() {
                answer = Some(driver.execute(&sending.count, 1).await.map_err(|it| it.to_string()));
            }
            for line in &sending.after {
                let _ = driver.execute(line, 1).await;
            }
            match answer {
                Some(Ok(result)) => {
                    let Some(rows) = row_count::rows(&result) else {
                        return Outcome::NotCounted("the count gave no number".into());
                    };
                    let mut cascades = Vec::new();
                    let query = row_count::cascade_query(kind, schema.as_deref(), &count.name);
                    if count.deletes
                        && rows > 0
                        && let Some(query) = query
                        && let Ok(tables) = driver.execute(&query, 50).await
                    {
                        cascades = row_count::cascades(&tables);
                    }
                    Outcome::Counted { rows, table: count.table, deletes: count.deletes, cascades }
                }
                Some(Err(error)) => Outcome::NotCounted(format!("the count failed — {error}")),
                None => Outcome::NotCounted("the count didn't run".into()),
            }
        });
        self.counting = Some(cx.spawn(async move |this, cx| {
            let outcome = work.await;
            let _ = this.update(cx, |this, cx| {
                this.counting = None;
                if std::mem::take(&mut this.count_stopped) {
                    return cx.notify();
                }
                this.ask_count(statement, outcome, cx);
            });
        }));
        cx.notify();
    }

    fn ask_count(&mut self, statement: String, outcome: Outcome, cx: &mut Context<Self>) {
        let (asked, destroys) = statements::count_question(&statement, &outcome, &self.connection);
        let confirmation = Confirmation {
            title: asked.title.into(),
            scope: Some(asked.scope.into()),
            is_grave: asked.is_grave,
            lines: asked.lines.into_iter().map(SharedString::from).collect(),
            typed: asked.typed.map(SharedString::from),
            button: "Run".into(),
            refusal: Some("Don't Run".into()),
            is_destructive: destroys,
            ..Confirmation::default()
        };
        self.status = None;
        self.confirm(confirmation, statement, cx);
        cx.notify();
    }

    /// A Redis key deleted (UNLINK) from its page, asked first; on
    /// production its name typed.
    fn ask_unlink(&mut self, key: String, cx: &mut Context<Self>) {
        let statement = format!("UNLINK {}", overterm_database::redis::quoted(&key));
        let production = self.connection.is_production;
        let confirmation = Confirmation {
            title: format!("Delete the key “{key}”?").into(),
            scope: Some(self.connection.name.clone().into()),
            is_grave: production,
            lines: vec![
                statement.clone().into(),
                "Its value is gone for good: Redis keeps no copy.".into(),
            ],
            typed: production.then(|| key.clone().into()),
            button: "Delete".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let console = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            if !yes {
                return;
            }
            let _ = console.update(cx, |it, cx| {
                it.go(statement, cx);
                if let Some((keys, _)) = &it.keys {
                    keys.update(cx, |it, cx| it.forget(&key, cx));
                }
            });
        };
        let (workspace, handle) = (self.window.clone(), self.handle);
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ =
                    workspace.update(cx, |it, cx| it.confirm(confirmation, answered, window, cx));
            });
        });
    }

    /// Asked over the window; a yes runs it, a no lets the rest go.
    fn confirm(&mut self, confirmation: Confirmation, statement: String, cx: &mut Context<Self>) {
        let console = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
            let _ = console.update(cx, |it, cx| {
                if yes {
                    it.go(statement, cx);
                } else {
                    it.pending.clear();
                    it.status = Some(("Not run.".into(), false));
                    cx.notify();
                }
            });
        };
        let (workspace, handle) = (self.window.clone(), self.handle);
        // Outside of what is being done now: the window may be at work.
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ =
                    workspace.update(cx, |it, cx| it.confirm(confirmation, answered, window, cx));
            });
        });
    }

    fn go(&mut self, statement: String, cx: &mut Context<Self>) {
        let console = cx.weak_entity();
        let limit = self.wishes.row_limit;
        self.status = Some(("Running…".into(), false));
        let ran_statement = statement.clone();
        let sent = if self.connection.kind.is_observability() {
            let asked = (limit, self.range, now());
            self.session.update(cx, |it, cx| {
                it.observe(statement, asked, cx, move |ran, payload, cx| {
                    let _ = console.update(cx, |it, cx| {
                        it.answered(ran_statement, ran, payload, asked, true, cx);
                    });
                })
            })
        } else {
            self.session.update(cx, |it, cx| {
                it.run(statement, limit, cx, move |ran, cx| {
                    let _ = console.update(cx, |it, cx| {
                        it.answered(
                            ran_statement,
                            ran,
                            None,
                            (limit, TimeRange::H1, 0.0),
                            true,
                            cx,
                        );
                    });
                })
            })
        };
        if !sent {
            self.pending.clear();
            self.status = Some(("The connection isn't open.".into(), true));
        }
        cx.notify();
    }

    /// What ran, into the history (masked there), and what it says of the
    /// console's transaction.
    fn note(&mut self, statement: &str, ran: &Ran, cx: &mut Context<Self>) {
        let kind = self.connection.kind;
        let (rows, error) = match ran {
            Ran::Answered(result) => {
                let rows = if result.has_rows() {
                    i64::try_from(result.rows.len()).ok()
                } else {
                    result.affected.and_then(|it| i64::try_from(it).ok())
                };
                (rows, None)
            }
            Ran::Failed(error) => (None, Some(error.to_string())),
        };
        if transactions::KINDS.contains(&kind) {
            let ran = [statement.to_owned()];
            self.transaction = match error {
                None => transactions::after(&ran, self.transaction, kind),
                Some(_) => {
                    transactions::after_partial(&[], Some(statement), self.transaction, kind)
                }
            };
        }
        let id = self.connection.id.clone();
        let recorded =
            Recorded { sql: statement, connection: &id, rows, error, ..Recorded::default() };
        let _ = self.hub.update(cx, |it, cx| it.record(recorded, cx));
    }

    /// TAIL checked by the driver: its topic followed in the result's place.
    fn begin_tail(&mut self, statement: &str, cx: &mut Context<Self>) {
        let Ok(overterm_database::console::kafka::Command::Tail { topic, partition, from }) =
            overterm_database::console::kafka::parse(statement)
        else {
            return;
        };
        let Some(opened) = self.session.read(cx).opened() else { return };
        let (workspace, theme, handle) = (self.window.clone(), self.theme, self.handle);
        let console = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = console.update(cx, |it, cx| {
                    let place: fn(&mut Console) -> Option<&mut crate::tail::Tail> =
                        |it| it.tail.as_mut();
                    let args = (topic, partition, from);
                    it.tail = crate::tail::Tail::begin(
                        &opened, args, workspace, theme, window, cx, place,
                    );
                    if it.tail.is_some() {
                        it.grid = None;
                    }
                    cx.notify();
                });
            });
        });
    }

    /// `recorded`: into the history — a refresh isn't.
    fn answered(
        &mut self,
        statement: String,
        ran: Ran,
        payload: Option<Payload>,
        (_, range, now): (usize, TimeRange, f64),
        recorded: bool,
        cx: &mut Context<Self>,
    ) {
        if recorded {
            self.note(&statement, &ran, cx);
        }
        // Another run: a topic followed is let go, lines followed too.
        if let Some(tail) = &mut self.tail {
            tail.stop(cx);
        }
        self.tail = None;
        if !matches!(ran, Ran::Failed(_)) || recorded {
            self.observed = None;
        }
        if let (Ran::Answered(_), Some(payload)) = (&ran, payload) {
            self.show_observed(statement.clone(), payload, (range.window(now), range.step()), cx);
        }
        match ran {
            Ran::Answered(result) => {
                self.error_mark = None;
                self.status = Some((grid::words(&result), false));
                if self.connection.kind == Kind::Kafka {
                    self.begin_tail(&statement, cx);
                }
                if result.has_rows() || !result.columns.is_empty() {
                    let (window, theme) = (self.window.clone(), self.theme);
                    let dialect = parameters::dialect(self.connection.kind);
                    let platform = self.platform(cx);
                    let grid = cx.new(|cx| {
                        let mut grid = Grid::new(result, window, theme, cx);
                        grid.platform = platform;
                        grid.statement = statement;
                        grid.browse_as(dialect, cx);
                        grid
                    });
                    self._grid = Some(cx.subscribe(&grid, Self::grid_said));
                    self.grid = Some(grid.clone());
                    self.resolve(&grid, cx);
                }
                self.next(cx);
            }
            Ran::Failed(error) => {
                self.pending.clear();
                self.error_mark = ErrorMark::of(&error, &statement, &self.text(cx));
                self.status = Some((error.to_string(), true));
            }
        }
        cx.notify();
    }

    /// Text written before the failed statement moves its mark with it; the
    /// statement itself edited, the mark goes.
    fn move_error_mark(&mut self, cx: &mut Context<Self>) {
        if self.error_mark.is_none() {
            return;
        }
        let text = self.text(cx);
        let Some(mark) = &mut self.error_mark else { return };
        match text.find(&mark.statement) {
            Some(at) => mark.at = at,
            None => self.error_mark = None,
        }
        cx.notify();
    }

    /// Go to the Statement's Error: the caret on its word.
    pub fn go_to_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mark) = &self.error_mark else { return };
        let range = mark.range();
        self.editor.update(cx, |it, cx| it.select(&[range], cx));
        window.focus(&self.editor.focus_handle(cx), cx);
    }

    /// What the query gave back, drawn once the window is at hand (its log's
    /// field is made in it).
    fn show_observed(
        &mut self,
        statement: String,
        payload: Payload,
        axis: ((f64, f64), i64),
        cx: &mut Context<Self>,
    ) {
        let Some(opened) = self.session.read(cx).opened() else { return };
        let (theme, handle, console) = (self.theme, self.handle, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = console.update(cx, |it, cx| {
                    let grid = it.grid.clone();
                    let view = cx.new(|cx| {
                        Observed::new(payload, statement, axis, opened, grid, theme, window, cx)
                    });
                    let hears = cx.subscribe(&view, Self::observed_said);
                    it.observed = Some((view, hears));
                    it.restart_refresh(cx);
                    cx.notify();
                });
            });
        });
    }

    fn observed_said(
        &mut self,
        _: Entity<Observed>,
        event: &ObservedEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            ObservedEvent::OpenTrace(id) => {
                if self.connection.kind == Kind::Tempo {
                    self.send(vec![id.clone()], cx);
                } else {
                    // A Loki line's trace: Tempo's console, where there is one.
                    cx.emit(ConsoleEvent::OpenTrace(id.clone()));
                }
            }
            ObservedEvent::Zoom(start, end) => {
                self.range = TimeRange::between(*start, *end);
                self.again(cx);
            }
        }
    }

    /// The window of time picked: what is shown asked again over it.
    pub fn set_range(&mut self, range: TimeRange, cx: &mut Context<Self>) {
        if self.range == range {
            return;
        }
        self.range = range;
        self.again(cx);
    }

    pub fn set_refresh(&mut self, refresh: Refresh, cx: &mut Context<Self>) {
        self.refresh = refresh;
        self.restart_refresh(cx);
        cx.notify();
    }

    /// The window of time, and how often a graph is asked again: buttons
    /// that open their menus, on a Prometheus, Loki or Tempo console.
    fn time_buttons(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let kind = self.connection.kind;
        if !kind.is_observability() {
            return Vec::new();
        }
        let theme = self.theme;
        let zone = jiff::tz::TimeZone::system();
        let mut buttons = vec![
            push(format!("{} ▾", self.range.title(&zone)), false, &theme)
                .debug_selector(|| "time range".into())
                .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                    this.range_menu(event.position(), window, cx);
                }))
                .into_any_element(),
        ];
        if kind == Kind::Prometheus {
            let words = match self.refresh {
                Refresh::Off => "Refresh: Off ▾".to_owned(),
                refresh => format!("{} ▾", refresh.title()),
            };
            buttons.push(
                push(words, false, &theme)
                    .debug_selector(|| "refresh every".into())
                    .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                        this.refresh_menu(event.position(), window, cx);
                    }))
                    .into_any_element(),
            );
        }
        buttons
    }

    /// The windows of time to pick from, the one picked ticked.
    pub fn range_menu(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let console = cx.weak_entity();
        let zone = jiff::tz::TimeZone::system();
        let mut entries: Vec<overterm_window::Entry> = TimeRange::ALL
            .into_iter()
            .map(|range| {
                let console = console.clone();
                overterm_window::MenuItem::new(range.title(&zone), move |_, cx| {
                    let _ = console.update(cx, |it, cx| it.set_range(range, cx));
                })
                .checked(self.range == range)
                .into()
            })
            .collect();
        if self.range.is_custom() {
            let words = self.range.title(&zone);
            entries.push(overterm_window::Entry::Line);
            entries.push(overterm_window::MenuItem::new(words, |_, _| {}).checked(true).into());
        }
        self.open_menu(entries, at, window, cx);
    }

    /// How often a graph is asked again, the one picked ticked.
    pub fn refresh_menu(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let console = cx.weak_entity();
        let entries = Refresh::ALL
            .into_iter()
            .map(|refresh| {
                let console = console.clone();
                overterm_window::MenuItem::new(refresh.title(), move |_, cx| {
                    let _ = console.update(cx, |it, cx| it.set_refresh(refresh, cx));
                })
                .checked(self.refresh == refresh)
                .into()
            })
            .collect();
        self.open_menu(entries, at, window, cx);
    }

    fn open_menu(
        &self,
        entries: Vec<overterm_window::Entry>,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = self.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
    }

    /// The statement shown, run again — into the history, as a person asked.
    fn again(&mut self, cx: &mut Context<Self>) {
        let statement = self.grid.as_ref().map(|it| it.read(cx).statement.clone());
        let statement = statement.filter(|it| !it.trim().is_empty());
        match statement {
            Some(statement) => self.send(vec![statement], cx),
            None => cx.notify(),
        }
    }

    /// Whether the graph shown is asked again now (Swift's `refreshes`):
    /// on screen, Prometheus's, a window up to now, a graph shown.
    pub fn refreshes(&self, cx: &gpui::App) -> bool {
        self.is_shown
            && self.refresh.seconds().is_some()
            && self.connection.kind == Kind::Prometheus
            && !self.range.is_custom()
            && self.observed.as_ref().is_some_and(|(it, _)| it.read(cx).is_series())
    }

    fn restart_refresh(&mut self, cx: &mut Context<Self>) {
        self.refreshing = None;
        let (true, Some(seconds)) = (self.refreshes(cx), self.refresh.seconds()) else { return };
        let every = std::time::Duration::from_secs(seconds.unsigned_abs());
        self.refreshing = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(every).await;
                let going = this.update(cx, |this, cx| {
                    if !this.refreshes(cx) {
                        return false;
                    }
                    if !this.is_running(cx) && this.pending.is_empty() {
                        this.reread(cx);
                    }
                    true
                });
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        }));
    }

    /// The graph asked again, quietly: not into the history.
    fn reread(&mut self, cx: &mut Context<Self>) {
        let Some(statement) = self.grid.as_ref().map(|it| it.read(cx).statement.clone()) else {
            return;
        };
        let console = cx.weak_entity();
        let asked = (self.wishes.row_limit, self.range, now());
        let ran_statement = statement.clone();
        self.session.update(cx, |it, cx| {
            it.observe(statement, asked, cx, move |ran, payload, cx| {
                let _ = console.update(cx, |it, cx| {
                    it.answered(ran_statement, ran, payload, asked, false, cx);
                });
            })
        });
    }

    /// Whether the result's rows can be edited, found off the interface's
    /// thread: its kind's own way, else the SQL way (one table, its key, its
    /// columns from the catalog).
    fn resolve(&mut self, grid: &Entity<Grid>, cx: &mut Context<Self>) {
        let Some(opened) = self.session.read(cx).opened() else { return };
        let (statement, result) = {
            let grid = grid.read(cx);
            (grid.statement.clone(), grid.result.clone())
        };
        let schema = self.session.read(cx).schemas.first().cloned();
        let work = cx.background_spawn(async move {
            crate::edit::editable(&opened, &statement, &result, schema).await
        });
        let grid = grid.downgrade();
        self._resolving = Some(cx.spawn(async move |_, cx| {
            let found = work.await;
            let _ = grid.update(cx, |it, cx| {
                it.editable = Some(found);
                cx.notify();
            });
        }));
    }

    fn grid_said(&mut self, grid: Entity<Grid>, event: &GridEvent, cx: &mut Context<Self>) {
        match event {
            GridEvent::EditRow(row) => self.edit_row(grid, *row, cx),
            GridEvent::Save => self.save(cx),
            GridEvent::Rewrite(statement) => self.rewrite(grid, statement.clone(), cx),
        }
    }

    /// The grid's statement written again (a filter, a sort), run in its
    /// place: a read only, never over rows edited and not saved. Its rows
    /// come only once the server answered — the statement then goes into
    /// the console's text where the old one stood —; refused or failed,
    /// the rows before stay.
    fn rewrite(&mut self, grid: Entity<Grid>, statement: String, cx: &mut Context<Self>) {
        let kind = self.connection.kind;
        let say = |grid: &Entity<Grid>, words: String, cx: &mut Context<Self>| {
            grid.update(cx, |it, cx| {
                it.said = Some(words);
                cx.notify();
            });
        };
        if self.is_running(cx) {
            return say(&grid, "A statement is running: Stop it, or wait.".into(), cx);
        }
        let only_reads = overterm_database::console::kind::only_reads(kind, &statement);
        if !only_reads || overterm_database::console::kind::danger(kind, &statement).is_some() {
            let words = overterm_database::browse::BrowseRefusal::Writes.message();
            return say(&grid, words, cx);
        }
        if !grid.read(cx).edits.is_empty() {
            return say(
                &grid,
                "Rows are edited and not saved: save or discard them first.".into(),
                cx,
            );
        }
        // `:name`s keep the values the run had.
        let Some(sent) = parameters::filled(std::slice::from_ref(&statement), &self.values, kind)
            .and_then(|it| it.into_iter().next())
        else {
            return say(
                &grid,
                "A :name in it has no value yet: run it from the console.".into(),
                cx,
            );
        };
        let limit = grid.read(cx).limit.unwrap_or(self.wishes.row_limit);
        let old = grid.read(cx).statement.clone();
        let console = cx.weak_entity();
        let ran = sent.clone();
        let started = self.session.update(cx, |it, cx| {
            it.run(sent, limit, cx, move |answer, cx| {
                let _ = console.update(cx, |it, cx| {
                    it.note(&ran, &answer, cx);
                    match answer {
                        Ran::Failed(error) => say(&grid, error.to_string(), cx),
                        Ran::Answered(result) => {
                            it.status = Some((grid::words(&result), false));
                            it.replace_grid(&grid, statement.clone(), result, Some(limit), cx);
                            it.put_back(&old, &statement, cx);
                        }
                    }
                    cx.notify();
                });
            })
        });
        if !started {
            self.status = Some(("The connection isn't open.".into(), true));
        } else {
            self.status = Some(("Running…".into(), false));
        }
        cx.notify();
    }

    /// A grid in the old one's place with these rows: its sort's arrow, the
    /// header's column, the search and the record kept.
    fn replace_grid(
        &mut self,
        old: &Entity<Grid>,
        statement: String,
        result: QueryResult,
        limit: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let (window, theme) = (self.window.clone(), self.theme);
        let dialect = parameters::dialect(self.connection.kind);
        let platform = self.platform(cx);
        let (sort, record, search) = {
            let old = old.read(cx);
            (old.listing.sort, old.shows_record, old.search.read(cx).text().to_owned())
        };
        let grid = cx.new(|cx| {
            let mut grid = Grid::new(result, window, theme, cx);
            grid.platform = platform;
            grid.statement = statement;
            grid.limit = limit;
            grid.shows_record = record;
            grid.browse_as(dialect, cx);
            if grid.browse.is_some() {
                grid.header_sort =
                    sort.as_ref().and_then(|it| grid.result.columns.get(it.column).cloned());
                grid.listing.sort = sort;
            }
            grid.search.update(cx, |it, cx| it.set_text(&search, cx));
            grid.searched(cx);
            grid
        });
        self._grid = Some(cx.subscribe(&grid, Self::grid_said));
        self.grid = Some(grid.clone());
        self.resolve(&grid, cx);
    }

    /// The rewritten statement into the console's text where the old one
    /// stands, nearest the caret; changed by hand, it is left alone.
    fn put_back(&mut self, old: &str, new: &str, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let kind = self.connection.kind;
        let caret = self.editor.read(cx).selections(cx).first().map_or(0, |it| it.start);
        let caret = text.get(..caret).map_or(0, |it| it.encode_utf16().count());
        let ranges = overterm_database::console::kind::statements(kind, &text);
        let Some(found) =
            overterm_database::inspection::place(&[old.to_owned()], &text, &ranges, caret)
        else {
            return;
        };
        // UTF-16 to the text's bytes.
        let byte = |units: usize| {
            let mut seen = 0;
            for (at, c) in text.char_indices() {
                if seen >= units {
                    return at;
                }
                seen += c.len_utf16();
            }
            text.len()
        };
        let (start, end) = (byte(found.start), byte(found.end));
        let replaced = format!("{}{}{}", &text[..start], new.trim(), &text[end..]);
        let handle = self.handle;
        let editor = self.editor.clone();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                editor.update(cx, |it, cx| it.set_text(replaced, window, cx));
            });
        });
    }

    /// A cut read run again for another row limit's worth — a read only,
    /// never over rows edited and not saved.
    pub fn load_more(&mut self, cx: &mut Context<Self>) {
        let Some(grid) = self.grid.clone() else { return };
        let kind = self.connection.kind;
        let (statement, truncated, limit, edited) = {
            let grid = grid.read(cx);
            (grid.statement.clone(), grid.result.truncated, grid.limit, !grid.edits.is_empty())
        };
        if !truncated
            || edited
            || self.is_running(cx)
            || !overterm_database::console::kind::only_reads(kind, &statement)
        {
            return;
        }
        let limit = overterm_database::inspection::next_limit(limit, self.wishes.row_limit);
        let Some(sent) = parameters::filled(std::slice::from_ref(&statement), &self.values, kind)
            .and_then(|it| it.into_iter().next())
        else {
            return;
        };
        let console = cx.weak_entity();
        self.status = Some(("Running…".into(), false));
        self.session.update(cx, |it, cx| {
            it.run(sent, limit, cx, move |answer, cx| {
                let _ = console.update(cx, |it, cx| {
                    match answer {
                        Ran::Failed(error) => it.status = Some((error.to_string(), true)),
                        Ran::Answered(result) => {
                            it.status = Some((grid::words(&result), false));
                            it.replace_grid(&grid, statement, result, Some(limit), cx);
                        }
                    }
                    cx.notify();
                });
            })
        });
        cx.notify();
    }

    /// The row's values in a sheet over the window.
    pub fn edit_row(&mut self, grid: Entity<Grid>, row: usize, cx: &mut Context<Self>) {
        if let Some(why) = grid.read(cx).refusal() {
            grid.update(cx, |it, cx| {
                it.said = Some(why);
                cx.notify();
            });
            return;
        }
        let theme = self.theme;
        let sheet = cx.new(|cx| RowSheet::new(grid, row, theme, cx));
        let (workspace, handle) = (self.window.clone(), self.handle);
        let hears = cx.subscribe(&sheet, move |this, _, event, cx| match event {
            RowEvent::Closed => {
                this.row = None;
                let workspace = workspace.clone();
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, cx| {
                        let _ = workspace.update(cx, |it, cx| it.hide_sheet(window, cx));
                    });
                });
                cx.notify();
            }
        });
        let (view, workspace) = (sheet.clone(), self.window.clone());
        cx.defer(move |cx| {
            let first = view.focus_handle(cx);
            let _ = handle.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| it.show_sheet(view, first, window, cx));
            });
        });
        self.row = Some((sheet, hears));
    }

    /// What was changed, asked with every statement shown, then applied
    /// together and the rows read again. A read-only connection saves
    /// nothing and isn't asked.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        let Some(grid) = self.grid.clone() else { return };
        if grid.read(cx).edits.is_empty() || self.is_running(cx) {
            return;
        }
        if self.connection.read_only {
            self.status = Some(("This connection is read-only: nothing is saved.".into(), true));
            return cx.notify();
        }
        let Some(opened) = self.session.read(cx).opened() else { return };
        let (edits, rows, editable, statement) = {
            let grid = grid.read(cx);
            let Some(Ok(editable)) = grid.editable.clone() else { return };
            (grid.edits.clone(), grid.result.rows.clone(), editable, grid.statement.clone())
        };
        let made = cx.background_spawn(async move {
            crate::edit::confirmation(&opened, &edits, &rows, &editable).await
        });
        let (connection, workspace, handle) =
            (self.connection.clone(), self.window.clone(), self.handle);
        self._resolving = Some(cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| match made {
                Err(why) => {
                    this.status = Some((why, true));
                    cx.notify();
                }
                Ok((statements, asked)) => {
                    let confirmation = crate::edit::asked(&connection, asked);
                    let console = cx.weak_entity();
                    let answered = move |yes: bool, _: &mut Window, cx: &mut gpui::App| {
                        if yes {
                            let _ = console
                                .update(cx, |it, cx| it.apply_saved(statements, statement, cx));
                        }
                    };
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| {
                            let _ = workspace.update(cx, |it, cx| {
                                it.confirm(confirmation, answered, window, cx)
                            });
                        });
                    });
                }
            });
        }));
    }

    fn apply_saved(
        &mut self,
        statements: Vec<overterm_database::editing::EditStatement>,
        statement: String,
        cx: &mut Context<Self>,
    ) {
        let Some(opened) = self.session.read(cx).opened() else { return };
        self.status = Some(("Saving…".into(), false));
        let work = cx.background_spawn(async move {
            let editing = opened.driver.editing().ok_or("Its rows aren't edited here.")?;
            editing.apply(statements).await.map_err(|it| it.to_string())
        });
        self._resolving = Some(cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => {
                        if let Some(grid) = &this.grid {
                            grid.update(cx, |it, cx| it.discard(cx));
                        }
                        this.status = Some(("Saved.".into(), false));
                        this.send(vec![statement], cx);
                    }
                    Err(why) => this.status = Some((why.to_string(), true)),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The app's platform, which a secret is copied by.
    fn platform(&self, cx: &gpui::App) -> Option<overterm_platform::Platform> {
        self.hub.upgrade().and_then(|it| it.read(cx).platform())
    }

    /// On screen or not: the Server page reads only while it is.
    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        // A bucket's files, read once it is first shown.
        if is_shown && self.connection.kind.is_storage() && self.storage.is_none() {
            let (session, theme) = (self.session.clone(), self.theme);
            let asker =
                crate::storage::Asker { workspace: self.window.clone(), handle: self.handle };
            let hub = self.hub.upgrade();
            let home = hub.as_ref().and_then(|it| it.read(cx).home());
            let platform = hub.and_then(|it| it.read(cx).platform());
            let downloads = home.map_or_else(std::env::temp_dir, |it| it.join("Downloads"));
            self.storage = Some(cx.new(|cx| {
                crate::storage::StorageView::new(session, theme, asker, downloads, platform, cx)
            }));
        }
        let was = self.is_shown;
        self.is_shown = is_shown;
        if was != is_shown {
            self.restart_refresh(cx);
        }
        let reads = is_shown && self.shows_server;
        if let Some(server) = &self.server {
            server.update(cx, |it, cx| it.set_shown(reads, cx));
        }
        let reads = is_shown && self.shows_users;
        if let Some(users) = &self.users {
            users.update(cx, |it, cx| it.set_shown(reads, cx));
        }
        cx.notify();
    }

    /// The Server page, or the console again.
    pub fn toggle_server(&mut self, cx: &mut Context<Self>) {
        self.shows_server = !self.shows_server;
        self.shows_users = false;
        self.shows_history = false;
        self.shows_keys = false;
        self.shows_pubsub = false;
        if self.shows_server && self.server.is_none() {
            let (session, theme) = (self.session.clone(), self.theme);
            let (workspace, handle) = (self.window.clone(), self.handle);
            self.server = Some(
                cx.new(|cx| crate::server::Server::new(session, workspace, handle, theme, cx)),
            );
        }
        let shown = self.is_shown;
        self.set_shown(shown, cx);
    }

    /// The Users page, or the console again.
    pub fn toggle_users(&mut self, cx: &mut Context<Self>) {
        self.shows_users = !self.shows_users;
        self.shows_server = false;
        self.shows_history = false;
        self.shows_keys = false;
        self.shows_pubsub = false;
        if self.shows_users && self.users.is_none() {
            let (session, theme) = (self.session.clone(), self.theme);
            let (workspace, handle) = (self.window.clone(), self.handle);
            self.users =
                Some(cx.new(|cx| crate::users::Users::new(session, workspace, handle, theme, cx)));
        }
        let shown = self.is_shown;
        self.set_shown(shown, cx);
    }

    /// Whether its engine has users to list, as its driver says.
    pub fn has_users(&self, cx: &gpui::App) -> bool {
        let opened = self.session.read(cx).opened();
        opened.is_some_and(|it| it.driver.user_management().is_some())
    }

    /// Whether its engine has a Server page, as its driver says.
    pub fn has_server(&self, cx: &gpui::App) -> bool {
        let opened = self.session.read(cx).opened();
        opened.is_some_and(|it| it.driver.monitoring().is_some_and(|it| !it.parts().is_empty()))
    }

    /// Stop: what waits is let go, and the server asked to stop what runs.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.pending.clear();
        self.opening = false;
        // A count runs on to its ROLLBACK, and nothing is sent before it
        // ends; what it found is let go.
        if self.counting.is_some() {
            self.count_stopped = true;
        }
        let asked = self.session.update(cx, |it, cx| it.stop(cx));
        self.status = Some((
            if asked { "Stopped — the server was asked to stop it." } else { "Stopped." }.into(),
            false,
        ));
        cx.notify();
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        if let Some((history, _)) = &self.history {
            history.update(cx, |it, cx| it.apply(theme, cx));
        }
        if let Some((keys, _)) = &self.keys {
            keys.update(cx, |it, cx| it.apply(theme, cx));
        }
        if let Some(pubsub) = &self.pubsub {
            pubsub.update(cx, |it, cx| it.apply(theme, cx));
        }
        if let Some((observed, _)) = &self.observed {
            observed.update(cx, |it, cx| it.apply(theme, cx));
        }
        if let Some(storage) = &self.storage {
            storage.update(cx, |it, cx| it.apply(theme, cx));
        }
        if let Some(grid) = &self.grid {
            grid.update(cx, |it, cx| {
                it.theme = *theme;
                cx.notify();
            });
        }
        cx.notify();
    }

    /// ⌘↩ and ⌘. in the text, before the editor's own bindings: ⌘↩ is the
    /// editor's Insert Line Below, which would take it first.
    fn run_keys(editor: &Entity<EditorPane>, cx: &mut Context<Self>) -> Subscription {
        let (console, focus) = (cx.weak_entity(), editor.focus_handle(cx));
        cx.intercept_keystrokes(move |event, window, cx| {
            if !focus.contains_focused(window, cx) || window.has_pending_keystrokes() {
                return;
            }
            let keys = &event.keystroke;
            let secondary = keys.modifiers.secondary(cx);
            let taken = console.update(cx, |it, cx| match keys.key.as_str() {
                "enter" if secondary => {
                    it.run(keys.modifiers.shift, window, cx);
                    true
                }
                "." if secondary && it.is_running(cx) => {
                    it.stop(cx);
                    true
                }
                _ => false,
            });
            if matches!(taken, Ok(true)) {
                cx.stop_propagation();
            }
        })
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.key == "enter" && keys.modifiers.secondary(cx) {
            self.run(keys.modifiers.shift, window, cx);
            cx.stop_propagation();
        } else if keys.key == "." && keys.modifiers.secondary(cx) && self.is_running(cx) {
            self.stop(cx);
            cx.stop_propagation();
        }
    }
}

impl Render for Console {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let running = self.is_running(cx);
        let run = push(if running { "Stop" } else { "Run" }, !running, &theme)
            .debug_selector(|| "run".into())
            .on_click(cx.listener(move |this, _, window, cx| match running {
                true => this.stop(cx),
                false => this.run(false, window, cx),
            }));
        let more = self.grid.as_ref().and_then(|grid| {
            let grid = grid.read(cx);
            let reads =
                overterm_database::console::kind::only_reads(self.connection.kind, &grid.statement);
            (grid.result.truncated && reads && !running).then(|| {
                let step = self.wishes.row_limit;
                push(format!("Load {step} More"), false, &theme)
                    .debug_selector(|| "load more".into())
                    .on_click(cx.listener(|this, _, _, cx| this.load_more(cx)))
            })
        });
        let status = self.status.clone().map(|(words, failed)| {
            let color = if failed { theme.orange_text } else { theme.text3 };
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(8.0))
                .child(div().min_w_0().text_color(color).child(words))
                .children(more)
        });
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(6.0))
            .child(
                div().font_weight(gpui::FontWeight::SEMIBOLD).child(self.connection.name.clone()),
            )
            .children(
                self.connection.read_only.then(|| div().text_color(theme.text3).child("read-only")),
            )
            .children(self.connection.is_production.then(|| {
                div()
                    .text_color(theme.orange_text)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("PRODUCTION")
            }))
            .child(div().flex_1())
            .children(self.time_buttons(cx))
            .children(self.connection.kind.is_redis().then(|| {
                let words = if self.shows_keys { "Console" } else { "Keys" };
                push(words, false, &theme)
                    .debug_selector(|| "redis keys".into())
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_keys(window, cx)))
            }))
            .children(self.connection.kind.is_redis().then(|| {
                let words = if self.shows_pubsub { "Console" } else { "Pub/Sub" };
                push(words, false, &theme)
                    .debug_selector(|| "redis pubsub".into())
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_pubsub(window, cx)))
            }))
            .child({
                let words = if self.shows_history { "Console" } else { "History" };
                push(words, false, &theme)
                    .debug_selector(|| "history".into())
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_history(window, cx)))
            })
            .children(
                overterm_database::explain::plan(self.connection.kind, "SELECT 1", false)
                    .is_ok()
                    .then(|| {
                        push("Explain", false, &theme)
                            .debug_selector(|| "explain".into())
                            .on_click(cx.listener(|this, _, _, cx| this.explain(false, cx)))
                    }),
            )
            .children(
                overterm_database::explain::plan(self.connection.kind, "SELECT 1", true)
                    .is_ok()
                    .then(|| {
                        push("Explain Analyze", false, &theme)
                            .debug_selector(|| "explain analyze".into())
                            .on_click(cx.listener(|this, _, _, cx| this.explain(true, cx)))
                    }),
            )
            .child(
                push("Save Query…", false, &theme).debug_selector(|| "save query".into()).on_click(
                    cx.listener(|this, _, window, cx| {
                        let text = this.statement(cx);
                        this.begin_save(text, window, cx);
                    }),
                ),
            )
            .children(self.has_users(cx).then(|| {
                let words = if self.shows_users { "Console" } else { "Users" };
                push(words, false, &theme)
                    .debug_selector(|| "users page".into())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_users(cx)))
            }))
            .children(self.has_server(cx).then(|| {
                let words = if self.shows_server { "Console" } else { "Server" };
                push(words, false, &theme)
                    .debug_selector(|| "server page".into())
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_server(cx)))
            }))
            .child(run);
        let changes = self.grid.as_ref().map(|grid| {
            let grid = grid.read(cx);
            (grid.edits.count(), grid.said.clone())
        });
        let edits = changes.and_then(|(count, said)| {
            let said = said.map(|it| div().text_color(theme.text3).child(it));
            if count == 0 {
                return said.map(|it| div().flex().flex_none().px(px(10.0)).py(px(4.0)).child(it));
            }
            let words = format!("{count} change{} not saved", if count == 1 { "" } else { "s" });
            let discard = push("Discard", false, &theme).on_click(cx.listener(|this, _, _, cx| {
                if let Some(grid) = &this.grid {
                    grid.update(cx, |it, cx| it.discard(cx));
                }
            }));
            let save = push("Save", true, &theme)
                .debug_selector(|| "save the rows".into())
                .on_click(cx.listener(|this, _, _, cx| this.save(cx)));
            Some(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .child(div().flex_1().child(words))
                    .children(said)
                    .child(discard)
                    .child(save),
            )
        });
        let result = match (&self.tail, &self.grid) {
            (Some(tail), _) => {
                let following = tail.is_following();
                let stop = following.then(|| {
                    push("Stop", false, &theme).debug_selector(|| "stop the tail".into()).on_click(
                        cx.listener(|this, _, _, cx| {
                            if let Some(tail) = &mut this.tail {
                                tail.stop(cx);
                            }
                            cx.notify();
                        }),
                    )
                });
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(8.0))
                            .px(px(10.0))
                            .py(px(4.0))
                            .child(div().flex_1().text_color(theme.text3).child(tail.said.clone()))
                            .children(
                                tail.note
                                    .clone()
                                    .map(|it| div().text_color(theme.orange_text).child(it)),
                            )
                            .children(stop),
                    )
                    .child(div().flex_1().min_h_0().child(tail.pane.clone()))
            }
            (None, _) if self.observed.is_some() => {
                let observed = self.observed.as_ref().map(|(it, _)| it.clone());
                div().flex_1().min_h_0().children(observed)
            }
            (None, Some(grid)) => div().flex_1().min_h_0().child(grid.clone()),
            (None, None) => div().flex_1(),
        };
        let field_box = |field: Entity<Field>| {
            div()
                .flex_1()
                .min_w(px(120.0))
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(theme.border)
                .child(field)
        };
        let naming = self.naming.as_ref().map(|naming| {
            let replaced = self.replaced(cx);
            let empty = naming.text.trim().is_empty();
            let shown = if empty {
                "Put the caret in a query first.".to_owned()
            } else {
                naming.text.lines().take(4).collect::<Vec<_>>().join("\n")
            };
            let button = if replaced.is_some() { "Replace" } else { "Save" };
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(4.0))
                .px(px(10.0))
                .py(px(6.0))
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Save Query"))
                        .child(field_box(naming.field.clone()))
                        .child(push("Cancel", false, &theme).on_click(
                            cx.listener(|this, _, window, cx| this.cancel_save(window, cx)),
                        ))
                        .child(
                            push(button, true, &theme)
                                .debug_selector(|| "keep the query".into())
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.finish_save(window, cx)),
                                ),
                        ),
                )
                .child(div().text_color(theme.text3).child(shown))
                .children(replaced.map(|name| {
                    div()
                        .text_color(theme.orange_text)
                        .child(format!("Replaces the one saved as “{name}”."))
                }))
                .child(
                    div()
                        .text_color(theme.text3)
                        .child(format!("Under {} in the list", self.connection.name)),
                )
        });
        let asking = self.asking.as_ref().map(|asking| {
            div()
                .flex()
                .flex_wrap()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(6.0))
                .border_b_1()
                .border_color(theme.border)
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Values"))
                .children(asking.fields.iter().map(|(name, field)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(div().text_color(theme.text3).child(format!(":{name}")))
                        .child(field_box(field.clone()))
                }))
                .child(div().text_color(theme.text3).child("NULL, a number, else a string"))
                .child(
                    push("Cancel", false, &theme).on_click(
                        cx.listener(|this, _, window, cx| this.values_refused(window, cx)),
                    ),
                )
                .child(
                    push("Run", true, &theme)
                        .debug_selector(|| "run with the values".into())
                        .on_click(cx.listener(|this, _, window, cx| this.values_given(window, cx))),
                )
        });
        if let Some(storage) = &self.storage {
            return div()
                .id("console")
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(10.0))
                        .py(px(6.0))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(self.connection.name.clone()),
                        )
                        .child(div().text_color(theme.text3).child("read only here")),
                )
                .child(div().flex_1().min_h_0().child(storage.clone()));
        }
        if let (true, Some(pubsub)) = (self.shows_pubsub, &self.pubsub) {
            return div()
                .id("console")
                .size_full()
                .flex()
                .flex_col()
                .child(bar)
                .child(div().flex_1().min_h_0().child(pubsub.clone()));
        }
        if let (true, Some((keys, _))) = (self.shows_keys, &self.keys) {
            return div()
                .id("console")
                .size_full()
                .flex()
                .flex_col()
                .child(bar)
                .child(div().flex_1().min_h_0().child(keys.clone()));
        }
        if let (true, Some((history, _))) = (self.shows_history, &self.history) {
            return div()
                .id("console")
                .size_full()
                .flex()
                .flex_col()
                .child(bar)
                .child(div().flex_1().min_h_0().child(history.clone()));
        }
        if let (true, Some(users)) = (self.shows_users, &self.users) {
            return div()
                .id("console")
                .size_full()
                .flex()
                .flex_col()
                .child(bar)
                .child(div().flex_1().min_h_0().child(users.clone()));
        }
        if let (true, Some(server)) = (self.shows_server, &self.server) {
            return div()
                .id("console")
                .size_full()
                .flex()
                .flex_col()
                .child(bar)
                .child(div().flex_1().min_h_0().child(server.clone()));
        }
        div()
            .id("console")
            .capture_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .children(naming)
            .children(asking)
            .child(div().h(px(220.0)).flex_none().child(self.editor.clone()))
            .children(self.error_mark.as_ref().map(|mark| {
                let (line, column) = mark.place(&self.text(cx));
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(3.0))
                    .text_color(theme.orange_text)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(format!("Line {line}, column {column}: {}", mark.words)),
                    )
                    .child(
                        push("Go to Error", false, &theme)
                            .debug_selector(|| "go to error".into())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.go_to_error(window, cx)),
                            ),
                    )
            }))
            .child(div().h(px(1.0)).flex_none().bg(theme.border))
            .children(status.map(|it| div().flex().flex_none().px(px(10.0)).py(px(4.0)).child(it)))
            .children(edits)
            .child(result)
    }
}

/// Seconds since 1970.
fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |it| it.as_secs_f64())
}

/// Where a statement failed in the console's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorMark {
    /// The statement as it was sent, and where it starts in the text (bytes).
    pub statement: String,
    pub at: usize,
    /// Its word, in bytes of the statement.
    pub word: std::ops::Range<usize>,
    /// The server's words.
    pub words: String,
}

impl ErrorMark {
    /// From a failure whose server said where: `None` when it didn't, or the
    /// statement isn't in the text as it was sent.
    fn of(
        error: &overterm_database::result::DatabaseError,
        statement: &str,
        text: &str,
    ) -> Option<ErrorMark> {
        let overterm_database::result::DatabaseError::Failed(words, Some(place)) = error else {
            return None;
        };
        let byte = |utf16: usize| {
            let mut units = 0;
            for (at, ch) in statement.char_indices() {
                if units >= utf16 {
                    return at;
                }
                units += ch.len_utf16();
            }
            statement.len()
        };
        let word = byte(place.start)..byte(place.end);
        Some(ErrorMark {
            statement: statement.to_owned(),
            at: text.find(statement)?,
            word,
            words: words.clone(),
        })
    }

    /// Its word in the text, in bytes.
    pub fn range(&self) -> std::ops::Range<usize> {
        self.at + self.word.start..self.at + self.word.end
    }

    /// `line L, column C` of its word, from 1.
    pub fn place(&self, text: &str) -> (usize, usize) {
        let before = &text[..self.range().start.min(text.len())];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().map_or(0, |it| it.chars().count()) + 1;
        (line, column)
    }
}

#[cfg(test)]
mod error_mark_tests {
    use overterm_database::result::DatabaseError;

    use super::ErrorMark;

    #[test]
    fn a_mark_is_where_its_server_said_in_the_text() {
        let error = DatabaseError::Failed("no such column: nope".into(), Some(7..11));
        let text = "SELECT 1;\nSELECT nope FROM t;";
        let mark = ErrorMark::of(&error, "SELECT nope FROM t", text).unwrap();
        assert_eq!(&text[mark.range()], "nope");
        assert_eq!(mark.place(text), (2, 8));
        let unplaced = DatabaseError::Failed("syntax".into(), None);
        assert!(ErrorMark::of(&unplaced, "SELECT nope FROM t", text).is_none());
        assert!(ErrorMark::of(&error, "SELECT gone", text).is_none());
    }

    #[test]
    fn utf16_places_are_read_as_bytes() {
        let error = DatabaseError::Failed("no such column".into(), Some(12..16));
        let statement = "SELECT 'é', nope";
        let mark = ErrorMark::of(&error, statement, statement).unwrap();
        assert_eq!(&statement[mark.range()], "nope");
    }
}
