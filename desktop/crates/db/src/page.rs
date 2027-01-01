//! One window's page: the connections in their groups, what is open of each,
//! and what the person does to them.
//!
//! - **It reads only while it is on screen.** Hidden, it opens nothing and
//!   reads no catalog; what is open stays open, for a console that runs.
//! - **Every change that can't be undone asks first** (Delete, a Disconnect
//!   over an open transaction).

use std::collections::{HashMap, HashSet};

use gpui::{
    AppContext as _, Context, Entity, FocusHandle, Focusable as _, Pixels, Point, Subscription,
    WeakEntity, Window, prelude::*,
};
use overterm_database::connection::{Connection, Kind};
use overterm_database::history::{self, SavedQuery};
use overterm_field::{Field, FieldEvent, here};
use overterm_resource_list::{Cell, Column, Listing, Lists, Look};
use overterm_window::{ChromeTheme, Confirmation, Entry, MenuItem, Workspace};

use crate::console::Console;
use crate::hub::Databases;
use crate::session::Session;
use crate::sheet::{ConnectionSheet, SheetEvent};
use crate::tree::{self, Line, Node, Seen};

/// What a menu's line does to the page.
type Does = dyn Fn(&mut DatabasePage, &mut Window, &mut Context<DatabasePage>);

/// The list's one column: the tree's names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Col;

pub struct DatabasePage {
    pub hub: Entity<Databases>,
    pub window: WeakEntity<Workspace>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub filter: Entity<Field>,
    pub is_shown: bool,
    pub listing: Listing<Node, Col>,
    pub lines: Vec<Line>,
    /// What the person opened of the tree.
    pub open: HashSet<Node>,
    /// The groups folded away, by their titles.
    pub folded: HashSet<String>,
    /// What the last thing done came to, until the next.
    pub said: Option<String>,
    /// The form, while it is over the window.
    pub sheet: Option<(Entity<ConnectionSheet>, Subscription)>,
    /// A saved query's new name, while it is asked: its id, the field.
    pub renaming: Option<(String, Entity<Field>, Subscription)>,
    /// The consoles open, one a connection, and the one shown.
    pub consoles: Vec<Entity<Console>>,
    pub console: Option<usize>,
    sessions: HashMap<String, Subscription>,
    _hears: Vec<Subscription>,
    /// The folder of the tab in front, and its checkout as `checkouts::key`
    /// spells it: Found Here lists its stacks' databases first.
    front: Option<std::path::PathBuf>,
    pub checkout: Option<String>,
    looking: Option<gpui::Task<()>>,
}

impl DatabasePage {
    pub fn new(
        hub: Entity<Databases>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter", cx));
        let own = cx.entity_id();
        cx.on_release(move |this, cx| this.hub.update(cx, |it, cx| it.show(own, false, cx)))
            .detach();
        let _hears = vec![
            cx.observe(&hub, |this, _, cx| this.make(cx)),
            here::subscribe(&filter, window, cx, Self::filter_said),
        ];
        let mut listing = Listing::new(vec![Column::new(Col, "Connections", 320.0).unsorted()]);
        listing.has_folds = true;
        let mut page = Self {
            hub,
            window: workspace,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            filter,
            is_shown: false,
            listing,
            lines: Vec::new(),
            open: HashSet::new(),
            folded: HashSet::new(),
            said: None,
            sheet: None,
            renaming: None,
            consoles: Vec::new(),
            console: None,
            sessions: HashMap::new(),
            _hears,
            front: None,
            checkout: None,
            looking: None,
        };
        page.make(cx);
        page
    }

    /// The tab in front is in `directory`: its checkout, found off the
    /// interface's thread, orders Found Here.
    pub fn look_at_folder(
        &mut self,
        directory: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.front == directory {
            return;
        }
        self.front.clone_from(&directory);
        let home = self.hub.read(cx).home();
        let read = cx.background_spawn(async move {
            let directory = directory?;
            let checkout = overterm_platform::checkout_of(&directory, home.as_deref());
            // A folder in no checkout is no place to look: it may be a disk.
            checkout.join(".git").symlink_metadata().ok()?;
            Some(overterm_database::checkouts::key(&checkout.to_string_lossy()))
        });
        self.looking = Some(cx.spawn(async move |this, cx| {
            let checkout = read.await;
            let _ = this.update(cx, |this, cx| {
                this.looking = None;
                if this.checkout != checkout {
                    this.checkout = checkout;
                    this.make(cx);
                }
            });
        }));
    }

    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        let own = cx.entity_id();
        self.hub.update(cx, |it, cx| it.show(own, is_shown, cx));
        if is_shown {
            // What was opened while it was hidden is read now.
            self.read_open(cx);
        }
        self.tell_consoles(cx);
        self.make(cx);
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let colors = overterm_field::FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.3),
        };
        self.filter.update(cx, |it, cx| {
            it.colors = colors;
            cx.notify();
        });
        for console in &self.consoles {
            console.update(cx, |it, cx| it.apply(theme, cx));
        }
        cx.notify();
    }

    fn filter_said(
        &mut self,
        _: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => self.make(cx),
            FieldEvent::Escaped | FieldEvent::Entered(_) => window.focus(&self.focus, cx),
            FieldEvent::Copied(_) | FieldEvent::Pasted => {}
        }
    }

    /// The lines again, from what the hub and the sessions hold now.
    pub fn make(&mut self, cx: &mut Context<Self>) {
        let hub = self.hub.read(cx);
        let connections = hub.connections();
        let opened = std::collections::BTreeSet::new();
        let checkout = self.checkout.as_deref();
        let found = overterm_database::found::listed(&hub.found, &connections, &opened, checkout);
        let mut saved: HashMap<String, Vec<SavedQuery>> = HashMap::new();
        for connection in &connections {
            let queries = history::saved_of(&hub.kept.saved, &connection.id);
            if !queries.is_empty() {
                saved.insert(connection.id.clone(), queries.into_iter().cloned().collect());
            }
        }
        let mut entities: Vec<(String, Entity<Session>)> = Vec::new();
        for connection in &connections {
            if let Some(session) = hub.session_of(&connection.id) {
                entities.push((connection.id.clone(), session.clone()));
            }
        }
        // Each session that is there is heard of; one gone is let go.
        self.sessions.retain(|id, _| entities.iter().any(|(it, _)| it == id));
        for (id, session) in &entities {
            if !self.sessions.contains_key(id) {
                let hears = cx.observe(session, |this, _, cx| this.make(cx));
                self.sessions.insert(id.clone(), hears);
            }
        }
        let filter = self.filter.read(cx).text().to_owned();
        let read: Vec<(String, &Session)> =
            entities.iter().map(|(id, it)| (id.clone(), it.read(cx))).collect();
        let seen: HashMap<String, Seen<'_>> = read
            .iter()
            .map(|(id, it)| {
                let seen = Seen {
                    state: &it.state,
                    schemas: &it.schemas,
                    tables: &it.tables,
                    gaps: &it.gaps,
                    reading: &it.reading,
                    values: &it.values,
                };
                (id.clone(), seen)
            })
            .collect();
        let mut lines = tree::found_lines(&found, &self.folded, &filter);
        lines.extend(tree::lines(&connections, &seen, &saved, &self.open, &self.folded, &filter));
        let nodes: HashSet<Node> = lines.iter().map(|it| it.node.clone()).collect();
        self.listing.chosen.keep(|it| nodes.contains(it));
        self.lines = lines;
        cx.notify();
    }

    pub fn chosen(&self) -> Option<&Node> {
        self.listing.chosen.lead()
    }

    pub fn connection(&self, id: &str, cx: &gpui::App) -> Option<Connection> {
        self.hub.read(cx).connection(id)
    }

    fn session(&mut self, connection: &Connection, cx: &mut Context<Self>) -> Entity<Session> {
        let session = self.hub.update(cx, |it, cx| it.session(connection, cx));
        if !self.sessions.contains_key(&connection.id) {
            let hears = cx.observe(&session, |this, _, cx| this.make(cx));
            self.sessions.insert(connection.id.clone(), hears);
        }
        session
    }

    /// Opens the node, or closes it: a connection is connected first, a
    /// schema's tables are read.
    pub fn toggle(&mut self, node: &Node, cx: &mut Context<Self>) {
        match node {
            Node::Group(title) => {
                if !self.folded.remove(title) {
                    self.folded.insert(title.clone());
                }
            }
            Node::Connection(id) => {
                if self.open.remove(node) {
                    return self.make(cx);
                }
                self.open.insert(node.clone());
                if let Some(connection) = self.connection(id, cx) {
                    self.connect(&connection, cx);
                }
            }
            Node::Schema(id, schema) => {
                if self.open.remove(node) {
                    return self.make(cx);
                }
                self.open.insert(node.clone());
                if let Some(session) = self.hub.read(cx).session_of(id).cloned() {
                    session.update(cx, |it, cx| it.read_tables(schema, cx));
                }
            }
            Node::Saved(_) => {
                if !self.open.remove(node) {
                    self.open.insert(node.clone());
                }
            }
            Node::Table(id, _, name) => {
                // An observability name opens to its labels or values.
                let session = self.hub.read(cx).session_of(id).cloned();
                let observes = session
                    .as_ref()
                    .is_some_and(|it| it.read(cx).connection.kind.is_observability());
                if !observes {
                    return;
                }
                if self.open.remove(node) {
                    return self.make(cx);
                }
                self.open.insert(node.clone());
                if let Some(session) = session {
                    session.update(cx, |it, cx| it.read_values(name, cx));
                }
            }
            Node::Said(..) | Node::Query(..) | Node::Found(_) | Node::Value(..) => {}
        }
        self.make(cx);
    }

    /// The connection's console, made where it has none, and shown; `text` in
    /// it and run.
    pub fn console_of(
        &mut self,
        connection: &Connection,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Console>> {
        if !self.is_shown {
            return None;
        }
        let found = self.consoles.iter().position(|it| it.read(cx).connection.id == connection.id);
        let at = match found {
            Some(at) => at,
            None => {
                let session = self.session(connection, cx);
                let (folder, wishes) = {
                    let hub = self.hub.read(cx);
                    (hub.consoles.clone(), hub.wishes)
                };
                let around = crate::console::Around {
                    folder,
                    workspace: self.window.clone(),
                    wishes,
                    theme: self.theme,
                    hub: self.hub.downgrade(),
                };
                let made = connection.clone();
                let console = cx.new(|cx| Console::new(made, session, around, window, cx));
                here::subscribe(&console, window, cx, |this, from, event, window, cx| {
                    let crate::console::ConsoleEvent::OpenTrace(id) = event;
                    this.open_trace(id, from, window, cx);
                })
                .detach();
                self.consoles.push(console);
                self.consoles.len() - 1
            }
        };
        self.console = Some(at);
        self.tell_consoles(cx);
        let console = self.consoles[at].clone();
        if let Some(text) = text {
            console.update(cx, |it, cx| {
                it.set_text(&text, window, cx);
                it.run(true, window, cx);
            });
        }
        window.focus(&console.read(cx).focus_handle(cx), cx);
        cx.notify();
        Some(console)
    }

    /// A trace a log line names, in the first Tempo connection's console.
    pub fn open_trace(
        &mut self,
        id: &str,
        from: &Entity<Console>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tempo = {
            let store = self.hub.read(cx).store();
            store.connections().iter().find(|it| it.kind == Kind::Tempo).cloned()
        };
        match tempo {
            Some(tempo) => {
                self.console_of(&tempo, Some(id.to_owned()), window, cx);
            }
            None => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(id.to_owned()));
                let said = "No Tempo connection here to open it in — the trace's id is copied.";
                from.update(cx, |it, cx| {
                    it.status = Some((said.into(), false));
                    cx.notify();
                });
            }
        }
    }

    /// Which console is on screen: the shown one, while the page is.
    pub fn tell_consoles(&mut self, cx: &mut Context<Self>) {
        for (at, console) in self.consoles.iter().enumerate() {
            let shown = self.is_shown && self.console == Some(at);
            if console.read(cx).is_shown != shown {
                console.update(cx, |it, cx| it.set_shown(shown, cx));
            }
        }
    }

    /// What a value's click asks: a metric summed by the label, a Loki
    /// stream or Tempo's traces with the value.
    fn value_query(kind: Kind, name: &str, value: &str) -> String {
        match kind {
            Kind::Prometheus => format!("sum by ({value}) ({name})"),
            _ => overterm_database::observability::selector(kind, name, value),
        }
    }

    /// A label's or a tag's value, queried in its connection's console.
    pub fn query_value(&mut self, node: &Node, window: &mut Window, cx: &mut Context<Self>) {
        let Node::Value(id, name, value) = node else { return };
        let Some(connection) = self.connection(id, cx) else { return };
        let text = Self::value_query(connection.kind, name, value);
        self.console_of(&connection, Some(text), window, cx);
    }

    /// A table's rows, in its connection's console.
    pub fn show_rows(&mut self, node: &Node, window: &mut Window, cx: &mut Context<Self>) {
        let Node::Table(id, schema, name) = node else { return };
        let Some(connection) = self.connection(id, cx) else { return };
        let session = self.hub.read(cx).session_of(id).cloned();
        let table = session.and_then(|it| {
            let tables = it.read(cx).tables.get(schema).cloned().unwrap_or_default();
            tables.into_iter().find(|it| it.name == *name)
        });
        let Some(table) = table else { return };
        if let Some(text) = crate::statements::rows(&table, &connection) {
            self.console_of(&connection, Some(text), window, cx);
        }
    }

    /// Closes the console; its text stays in its file. A transaction open in
    /// it is asked about first, and rolled back on a yes.
    pub fn close_console(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(console) = self.consoles.get(at).cloned() else { return };
        if !console.read(cx).transaction.open {
            return self.close_console_now(at, cx);
        }
        let name = console.read(cx).connection.name.clone();
        let asks = Confirmation {
            title: format!("Close the “{name}” console?").into(),
            scope: Some(name.into()),
            lines: vec!["A transaction is open in it: closing rolls it back.".into()],
            button: "Roll Back and Close".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        self.ask(
            asks,
            move |it, _, cx| {
                console.update(cx, |it, cx| it.send(vec!["ROLLBACK".into()], cx));
                if let Some(at) = it.consoles.iter().position(|it| *it == console) {
                    it.close_console_now(at, cx);
                }
            },
            window,
            cx,
        );
    }

    fn close_console_now(&mut self, at: usize, cx: &mut Context<Self>) {
        if at >= self.consoles.len() {
            return;
        }
        self.consoles.remove(at);
        self.console = match self.consoles.len() {
            0 => None,
            count => Some(at.min(count - 1)),
        };
        self.tell_consoles(cx);
        cx.notify();
    }

    /// Connects, if it isn't: only while the page shows.
    pub fn connect(&mut self, connection: &Connection, cx: &mut Context<Self>) {
        if !self.is_shown {
            return;
        }
        let session = self.session(connection, cx);
        session.update(cx, |it, cx| it.open(cx));
        self.make(cx);
    }

    /// Reads what is open and wasn't read: the page was hidden.
    fn read_open(&mut self, cx: &mut Context<Self>) {
        let open: Vec<Node> = self.open.iter().cloned().collect();
        for node in open {
            if let Node::Schema(id, schema) = &node
                && let Some(session) = self.hub.read(cx).session_of(id).cloned()
            {
                session.update(cx, |it, cx| it.read_tables(schema, cx));
            }
        }
    }

    pub fn disconnect(&mut self, id: &str, cx: &mut Context<Self>) {
        self.open.retain(|it| it.connection() != Some(id));
        self.hub.update(cx, |it, cx| it.disconnect(id, cx));
        self.make(cx);
    }

    pub fn refresh(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(session) = self.hub.read(cx).session_of(id).cloned() {
            session.update(cx, |it, cx| it.refresh(cx));
        }
    }

    /// A connection found elsewhere: the saved one that is the same,
    /// connected, else the form filled in — its password in the form's field,
    /// for Save to put in the keychain.
    pub fn open_found(
        &mut self,
        found: overterm_database::guess::Guess,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saved = self.hub.read(cx).store().saved_like(&found.connection).cloned();
        if let Some(saved) = saved {
            self.listing.chosen.one(Node::Connection(saved.id.clone()));
            self.connect(&saved, cx);
            return self.make(cx);
        }
        let (hub, theme) = (self.hub.clone(), self.theme);
        let sheet = cx.new(|cx| ConnectionSheet::found(hub, found, theme, cx));
        self.show_form(sheet, window, cx);
    }

    /// A Found Here row: its container's inspect, then the form filled in
    /// (or the saved connection that is the same one) — else why not.
    pub fn press_found(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.hub.update(cx, |it, cx| it.open_found(id, cx));
        self.said = Some("Reading the container…".into());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            let _ = this.update_in(cx, |it, window, cx| {
                it.said = None;
                match answer {
                    Ok(guess) => it.open_found(guess, window, cx),
                    Err(why) => it.said = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// New Connection from URL…: the clipboard's URL read into the form, its
    /// password in the form's field (Save puts it in the keychain, never the
    /// file), what of it wasn't read said there.
    pub fn paste_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|it| it.text()).unwrap_or_default();
        self.paste_url_text(&text, window, cx);
    }

    /// A URL read into the form, as [`DatabasePage::paste_url`] reads the clipboard's.
    pub fn paste_url_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = crate::sheet::new_id();
        let Some(read) = overterm_database::connection_url::read(text, &id) else {
            self.said = Some("The clipboard holds no connection URL (postgres://, mysql://, redis://, mongodb://…).".into());
            return cx.notify();
        };
        let note = read.note();
        let guess = overterm_database::guess::Guess {
            connection: read.connection,
            password: read.password,
            note,
        };
        let (hub, theme) = (self.hub.clone(), self.theme);
        let sheet = cx.new(|cx| ConnectionSheet::found(hub, guess, theme, cx));
        self.show_form(sheet, window, cx);
    }

    /// The form over the window: a new connection, or this one.
    pub fn edit(
        &mut self,
        connection: Option<Connection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (hub, theme) = (self.hub.clone(), self.theme);
        let sheet = cx.new(|cx| ConnectionSheet::new(hub, connection, theme, cx));
        self.show_form(sheet, window, cx);
    }

    fn show_form(
        &mut self,
        sheet: Entity<ConnectionSheet>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hears =
            here::subscribe(&sheet, window, cx, |this, _, event: &SheetEvent, window, cx| {
                match event {
                    SheetEvent::Closed => this.close_sheet(window, cx),
                    SheetEvent::Saved(connection) => {
                        this.said = Some(format!("Saved “{}”.", connection.name));
                        this.listing.chosen.one(Node::Connection(connection.id.clone()));
                        this.close_sheet(window, cx);
                    }
                    SheetEvent::Said(field, said) => {
                        if let FieldEvent::Copied(text) = said {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                        } else if let FieldEvent::Pasted = said
                            && let Some(text) = cx.read_from_clipboard().and_then(|it| it.text())
                        {
                            field.update(cx, |it, cx| it.insert(&text, cx));
                        }
                    }
                }
            });
        let first = sheet.focus_handle(cx);
        let view = sheet.clone();
        let read = sheet.downgrade();
        let _ = self.window.update(cx, |it, cx| {
            it.show_sheet(view, first, window, cx);
            it.describe_sheet(move |cx| {
                read.upgrade()
                    .map(|it| crate::described::sheet_nodes(it.read(cx), cx))
                    .unwrap_or_default()
            });
        });
        self.sheet = Some((sheet, hears));
    }

    fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet = None;
        let _ = self.window.update(cx, |it, cx| it.hide_sheet(window, cx));
        window.focus(&self.focus, cx);
        self.make(cx);
    }

    /// Asked over the window; `then` on a yes.
    pub fn ask(
        &mut self,
        asks: Confirmation,
        then: impl FnOnce(&mut DatabasePage, &mut Window, &mut Context<DatabasePage>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = page.update(cx, |it, cx| then(it, window, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    pub fn ask_delete(
        &mut self,
        connection: Connection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asks = Confirmation {
            title: format!("Delete “{}”?", connection.name).into(),
            scope: Some(connection.name.clone().into()),
            lines: vec![
                "Its saved password or key goes from the keychain too. Its console file stays."
                    .into(),
            ],
            button: "Delete".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let id = connection.id.clone();
        self.ask(
            asks,
            move |it, _, cx| {
                it.open.retain(|node| node.connection() != Some(&id));
                match it.hub.update(cx, |hub, cx| hub.delete(&id, cx)) {
                    Ok(()) => it.said = Some(format!("Deleted “{}”.", connection.name)),
                    Err(error) => it.said = Some(error.to_string()),
                }
                it.make(cx);
            },
            window,
            cx,
        );
    }

    /// A copy with every secret of the one copied (Swift's `duplicate`).
    pub fn duplicate(&mut self, connection: &Connection, cx: &mut Context<Self>) {
        let mut copy = connection.clone();
        copy.id = crate::sheet::new_id();
        copy.name.push_str(" copy");
        let done = self.hub.update(cx, |it, cx| {
            let typed = {
                let store = it.store();
                overterm_database::store::SecretKind::ALL
                    .into_iter()
                    .filter_map(|kind| {
                        let secret = store.secret(kind, &connection.id).ok().flatten()?;
                        let text = secret.expose_text()?.to_owned();
                        Some((kind, Some(zeroize::Zeroizing::new(text))))
                    })
                    .collect()
            };
            it.save(copy.clone(), typed, cx)
        });
        self.said = Some(match done {
            Ok(()) => format!("Made “{}”.", copy.name),
            Err(error) => error.to_string(),
        });
        self.make(cx);
    }

    /// A saved query, as the hub keeps it.
    pub fn query(&self, id: &str, cx: &gpui::App) -> Option<SavedQuery> {
        self.hub.read(cx).kept.saved.iter().find(|it| it.id == id).cloned()
    }

    /// A saved query into its connection's console at the caret, not run;
    /// `run`: run, its values asked first.
    pub fn use_query(
        &mut self,
        node: &Node,
        run: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Node::Query(id, query) = node else { return };
        let (Some(connection), Some(query)) = (self.connection(id, cx), self.query(query, cx))
        else {
            return;
        };
        let Some(console) = self.console_of(&connection, None, window, cx) else { return };
        console.update(cx, |it, cx| {
            it.insert(&query.text, window, cx);
            if run {
                let statements = crate::statements::all(connection.kind, &query.text);
                it.run_statements(statements, window, cx);
            }
        });
    }

    /// Rename…: its name asked above the list.
    pub fn begin_rename(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(saved) = self.query(query, cx) else { return };
        let field = cx.new(|cx| {
            let mut field = Field::new("Name", cx);
            field.set_text(&saved.name, cx);
            field.select_all(cx);
            field
        });
        let hears =
            here::subscribe(&field, window, cx, |this, field, event: &FieldEvent, window, cx| {
                match event {
                    FieldEvent::Entered(_) => this.renamed(window, cx),
                    FieldEvent::Escaped => {
                        this.renaming = None;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }
                    FieldEvent::Changed => {}
                    said => crate::history::clipboard(field, said, cx),
                }
            });
        let focus = field.focus_handle(cx);
        window.focus(&focus, cx);
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
        self.renaming = Some((saved.id, field, hears));
        cx.notify();
    }

    pub fn renamed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, field, _)) = self.renaming.take() else { return };
        let name = field.read(cx).text().trim().to_owned();
        window.focus(&self.focus, cx);
        if !name.is_empty() {
            self.hub.update(cx, |it, cx| it.rename_query(&id, &name, cx));
        }
        cx.notify();
    }

    pub fn ask_delete_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(saved) = self.query(query, cx) else { return };
        let connection =
            self.connection(&saved.connection, cx).map(|it| it.name).unwrap_or_default();
        let asks = Confirmation {
            title: format!("Delete the saved query “{}”?", saved.name).into(),
            scope: Some(connection.into()),
            lines: vec![saved.text.clone().into()],
            button: "Delete".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let id = saved.id.clone();
        self.ask(
            asks,
            move |it, _, cx| {
                it.hub.update(cx, |hub, cx| hub.remove_query(&id, cx));
                it.said = Some(format!("Deleted “{}”.", saved.name));
                it.make(cx);
            },
            window,
            cx,
        );
    }

    /// A saved query's verbs: into the console, run, copied, renamed, deleted.
    fn query_verbs(&self, node: &Node, cx: &Context<Self>) -> Vec<Entry> {
        let Node::Query(_, query) = node else { return Vec::new() };
        let Some(saved) = self.query(query, cx) else { return Vec::new() };
        let page = cx.weak_entity();
        let item = |label: &str, does: Box<Does>| {
            let page = page.clone();
            let does: std::rc::Rc<Does> = does.into();
            Entry::Item(MenuItem::new(label.to_owned(), move |window, cx| {
                let does = does.clone();
                let _ = page.update(cx, |it, cx| does(it, window, cx));
            }))
        };
        let (one, two) = (node.clone(), node.clone());
        let (text, three, four) = (saved.text.clone(), saved.id.clone(), saved.id.clone());
        vec![
            item(
                "Insert into Console",
                Box::new(move |it, window, cx| it.use_query(&one, false, window, cx)),
            ),
            item("Run", Box::new(move |it, window, cx| it.use_query(&two, true, window, cx))),
            item(
                "Copy Query",
                Box::new(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                }),
            ),
            Entry::Line,
            item("Rename…", Box::new(move |it, window, cx| it.begin_rename(&three, window, cx))),
            item("Delete…", Box::new(move |it, window, cx| it.ask_delete_query(&four, window, cx))),
        ]
    }

    /// What can be done to the node, for the menu.
    pub fn verbs(&self, node: &Node, cx: &Context<Self>) -> Vec<Entry> {
        let page = cx.weak_entity();
        let item = |label: &str, does: Box<Does>| {
            let page = page.clone();
            let does: std::rc::Rc<Does> = does.into();
            Entry::Item(MenuItem::new(label.to_owned(), move |window, cx| {
                let does = does.clone();
                let _ = page.update(cx, |it, cx| does(it, window, cx));
            }))
        };
        let new = item("New Connection…", Box::new(|it, window, cx| it.edit(None, window, cx)));
        let from_url =
            item("New Connection from URL…", Box::new(|it, window, cx| it.paste_url(window, cx)));
        if let Node::Query(..) = node {
            return self.query_verbs(node, cx);
        }
        if let Node::Found(id) = node {
            let id = id.clone();
            let open = item(
                "New Connection…",
                Box::new(move |it, window, cx| it.press_found(&id, window, cx)),
            );
            return vec![open, Entry::Line, new, from_url];
        }
        let Some(id) = node.connection() else { return vec![new, from_url] };
        let Some(connection) = self.connection(id, cx) else { return vec![new, from_url] };
        let is_open = self
            .hub
            .read(cx)
            .session_of(id)
            .is_some_and(|it| !matches!(it.read(cx).state, crate::session::State::Closed));
        let mut entries = Vec::new();
        let (one, two, three, four) =
            (connection.clone(), connection.clone(), connection.clone(), connection.clone());
        if is_open {
            let id = id.to_owned();
            entries.push(item(
                "Refresh",
                Box::new({
                    let id = id.clone();
                    move |it, _, cx| it.refresh(&id, cx)
                }),
            ));
            entries.push(item("Disconnect", Box::new(move |it, _, cx| it.disconnect(&id, cx))));
        } else {
            entries.push(item(
                "Connect",
                Box::new(move |it, _, cx| {
                    it.open.insert(Node::Connection(one.id.clone()));
                    it.connect(&one, cx);
                }),
            ));
        }
        let five = connection.clone();
        entries.push(item(
            "New Console",
            Box::new(move |it, window, cx| {
                it.console_of(&five, None, window, cx);
            }),
        ));
        // What Swift's `ObservabilityTree` lists above the names.
        let asked: &[(&str, String)] = match (&connection.kind, node) {
            (Kind::Prometheus, Node::Table(_, _, name)) => {
                &[("Graph", name.clone()), ("Graph rate(…[5m])", format!("rate({name}[5m])"))]
            }
            (Kind::Prometheus, _) => &[
                ("Targets", ".targets".into()),
                ("Alerts", ".alerts".into()),
                ("Rules", ".rules".into()),
            ],
            (Kind::Tempo, _) => &[("Recent Traces", "{}".into())],
            _ => &[],
        };
        for (words, text) in asked {
            let (made, text) = (connection.clone(), text.clone());
            entries.push(item(
                words,
                Box::new(move |it, window, cx| {
                    it.console_of(&made, Some(text.clone()), window, cx);
                }),
            ));
        }
        if let Node::Value(_, name, value) = node {
            let words = if connection.kind == Kind::Prometheus {
                format!("Graph by {value}")
            } else {
                "Query".to_owned()
            };
            let (made, text) =
                (connection.clone(), Self::value_query(connection.kind, name, value));
            entries.push(item(
                &words,
                Box::new(move |it, window, cx| {
                    it.console_of(&made, Some(text.clone()), window, cx);
                }),
            ));
            let value = value.clone();
            entries.push(item(
                "Copy",
                Box::new(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()));
                }),
            ));
        }
        if let Node::Table(_, _, name) = node {
            let name = name.clone();
            entries.push(item(
                "Copy Name",
                Box::new(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(name.clone()));
                }),
            ));
        }
        entries.push(Entry::Line);
        entries.push(item(
            "Edit Connection…",
            Box::new(move |it, window, cx| {
                it.edit(Some(two.clone()), window, cx);
            }),
        ));
        entries.push(item("Duplicate", Box::new(move |it, _, cx| it.duplicate(&three, cx))));
        entries.push(item(
            "Delete Connection…",
            Box::new(move |it, window, cx| {
                it.ask_delete(four.clone(), window, cx);
            }),
        ));
        entries.push(Entry::Line);
        entries.push(new);
        entries.push(from_url);
        entries
    }
}

impl Lists for DatabasePage {
    type Name = Node;
    type Column = Col;

    fn listing(&self) -> &Listing<Node, Col> {
        &self.listing
    }

    fn listing_mut(&mut self) -> &mut Listing<Node, Col> {
        &mut self.listing
    }

    fn theme(&self) -> &ChromeTheme {
        &self.theme
    }

    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn count(&self) -> usize {
        self.lines.len()
    }

    fn name(&self, at: usize) -> Option<Node> {
        let line = self.lines.get(at)?;
        (!matches!(line.node, Node::Said(..))).then(|| line.node.clone())
    }

    fn place(&self, name: &Node) -> Option<usize> {
        self.lines.iter().position(|it| it.node == *name)
    }

    fn look(&self, at: usize, _: &Context<Self>) -> Look {
        let Some(line) = self.lines.get(at) else { return Look::default() };
        Look {
            depth: line.depth,
            is_open: line.is_open,
            is_dim: matches!(line.node, Node::Said(..)) && !line.is_problem,
            spoken: format!("{} {}", line.words, line.detail).into(),
            ..Look::default()
        }
    }

    fn cell(&self, at: usize, _: &Col, _: &Context<Self>) -> Cell {
        let Some(line) = self.lines.get(at) else { return Cell::words("") };
        let theme = &self.theme;
        let words = gpui::div().flex_none().child(line.words.clone());
        let detail = gpui::div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .text_color(theme.text3)
            .child(line.detail.clone());
        let mut drawn = gpui::div().flex().gap(gpui::px(8.0)).child(words).child(detail);
        if line.is_problem {
            drawn = drawn.text_color(theme.orange_text);
        }
        Cell::drawn(drawn)
    }

    fn folded(&mut self, at: usize, _: bool, cx: &mut Context<Self>) {
        if let Some(line) = self.lines.get(at) {
            let node = line.node.clone();
            self.toggle(&node, cx);
        }
    }

    fn opened(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(line) = self.lines.get(at) {
            let node = line.node.clone();
            let kind = node.connection().and_then(|id| self.connection(id, cx)).map(|it| it.kind);
            match node {
                // A label or a tag opens; a metric graphs.
                Node::Table(..) if matches!(kind, Some(Kind::Loki | Kind::Tempo)) => {
                    self.toggle(&node, cx)
                }
                Node::Table(..) => self.show_rows(&node, window, cx),
                Node::Value(..) => self.query_value(&node, window, cx),
                Node::Query(..) => self.use_query(&node, false, window, cx),
                Node::Found(id) => self.press_found(&id, window, cx),
                _ => self.toggle(&node, cx),
            }
        }
    }

    fn menu(&self, chosen: &[Node], cx: &Context<Self>) -> Vec<Entry> {
        match chosen {
            [one] => self.verbs(one, cx),
            _ => Vec::new(),
        }
    }

    fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = self.window.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
    }
}
