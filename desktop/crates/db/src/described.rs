//! The page as a scenario reads it and presses it (issue-tracker#188): the
//! tree's lines, what was said, the console shown — its status, its result's
//! columns and first rows, a column named like a secret masked.
//!
//! ```text
//! page #page.database [focused] "Databases"
//!   row #database.connection.1 [open] "Shop · connected"
//!     button #database.connection.1.console "New Console"
//!   row #database.schema.1.main [open] "main · 1"
//!   row #database.table.1.main.t "t"
//!   console #database.console "Shop"
//!     button #database.console.run "Run"
//!     status #database.console.status "1 row"
//!     result #database.console.result "a\n1"
//!   sheet #database.sheet "Connection"
//! ```
//!
//! `database.new` is New Connection…; the form, under the window's `sheet`,
//! is `database.sheet.<field>` (a secret's `database.sheet.secret.password`,
//! dots), `.kind.<raw>`, `.flag.<switch>` and `.save`; the console's History
//! is `database.history`, its search and a row a statement (`database.history.0`).
//!
//! A row is pressed as Return on it does — a connection, a schema or a label
//! opens, a table's rows are read in its console —, chosen first.

use gpui::{App, Context, Focusable as _, Window};
use overterm_e2e::Node as Described;
use overterm_masking::names::is_secret_column;
use overterm_resource_list::Lists as _;

use overterm_database::connection::Kind;
use overterm_database::observability::Refresh;

use crate::page::DatabasePage;
use crate::tree::Node;

/// Rows of a result described at most.
const ROWS_SHOWN: usize = 20;

/// A line's id, by what it is of.
pub fn row_id(node: &Node) -> Option<String> {
    Some(match node {
        Node::Group(title) => format!("database.group.{title}"),
        Node::Connection(id) => format!("database.connection.{id}"),
        Node::Schema(id, schema) => format!("database.schema.{id}.{schema}"),
        Node::Table(id, schema, name) => format!("database.table.{id}.{schema}.{name}"),
        Node::Saved(id) => format!("database.saved.{id}"),
        Node::Query(id, query) => format!("database.query.{id}.{query}"),
        Node::Found(id) => format!("database.found.{id}"),
        Node::Value(id, name, value) => format!("database.value.{id}.{name}.{value}"),
        Node::Said(..) => return None,
    })
}

impl DatabasePage {
    /// What it shows now, as text. Never a password: none is shown.
    pub fn nodes(&self, cx: &App) -> Vec<Described> {
        let mut nodes = vec![
            Described::new("button").id("database.new").text("New Connection…"),
            Described::new("field").id("database.filter").text(self.filter.read(cx).text()),
        ];
        for line in &self.lines {
            let words = if line.detail.is_empty() {
                line.words.clone()
            } else {
                format!("{} · {}", line.words, line.detail)
            };
            let mut node = match row_id(&line.node) {
                Some(id) => Described::new("row").id(&id).text(&words),
                None => Described::new("note").text(&words),
            };
            match line.is_open {
                Some(true) => node = node.state("open"),
                Some(false) => node = node.state("closed"),
                None => {}
            }
            if line.is_problem {
                node = node.state("problem");
            }
            if self.listing.chosen.contains(&line.node) {
                node = node.state("selected");
            }
            if let (Node::Connection(_), Some(row)) = (&line.node, row_id(&line.node)) {
                node = node.child(
                    Described::new("button").id(&format!("{row}.console")).text("New Console"),
                );
            }
            nodes.push(node);
        }
        if let Some(said) = &self.said {
            nodes.push(Described::new("said").id("database.said").text(said));
        }
        if self.sheet.is_some() {
            nodes.push(Described::new("sheet").id("database.sheet").text("Connection"));
        }
        if let Some(console) = self.console.and_then(|at| self.consoles.get(at)) {
            let console = console.read(cx);
            let mut node =
                Described::new("console").id("database.console").text(&console.connection.name);
            if console.connection.is_production {
                node = node.state("production");
            }
            if console.connection.read_only {
                node = node.state("read-only");
            }
            node = node
                .child(
                    Described::new("editor").id("database.console.editor").text(&console.text(cx)),
                )
                .child(Described::new("button").id("database.console.run").text("Run"))
                .child(Described::new("button").id("database.console.close").text("Close Console"));
            if overterm_database::explain::plan(console.connection.kind, "SELECT 1", false).is_ok()
            {
                node = node
                    .child(Described::new("button").id("database.console.explain").text("Explain"))
                    .child(
                        Described::new("button")
                            .id("database.console.analyze")
                            .text("Explain Analyze"),
                    );
            }
            if let Some(mark) = &console.error_mark {
                let text = console.text(cx);
                let (line, column) = mark.place(&text);
                let word = text.get(mark.range()).unwrap_or_default();
                let words = format!("{line}:{column} · {word} · {}", mark.words);
                node = node.child(Described::new("mark").id("database.console.error").text(&words));
            }
            if console.transaction.open {
                node = node.state("transaction");
            }
            let offered = console.editor.read(cx).shown_completions();
            if !offered.is_empty() {
                let list = Described::new("list").id("database.console.completions");
                node = node.child(list.text(&offered.join("\n")));
            }
            let words = if console.shows_history { "Console" } else { "History" };
            node = node.child(Described::new("button").id("database.console.history").text(words));
            if let (true, Some((history, _))) = (console.shows_history, &console.history) {
                node = node.child(history_node(history.read(cx), cx));
            }
            if console.is_running(cx) {
                node =
                    node.child(Described::new("button").id("database.console.stop").text("Stop"));
            }
            if let Some(asking) = &console.asking {
                for (name, field) in &asking.fields {
                    let id = format!("database.console.value.{name}");
                    node = node.child(Described::new("field").id(&id).text(field.read(cx).text()));
                }
            }
            if console.grid.as_ref().is_some_and(|it| it.read(cx).result.truncated) {
                node = node
                    .child(Described::new("button").id("database.console.more").text("Load More"));
            }
            if let Some((words, failed)) = &console.status {
                let status = Described::new("status").id("database.console.status").text(words);
                node = node.child(if *failed { status.state("problem") } else { status });
            }
            if console.connection.kind == Kind::Redis {
                let words = if console.shows_keys { "Console" } else { "Keys" };
                node = node.child(Described::new("button").id("database.console.keys").text(words));
            }
            if console.connection.kind == Kind::Redis {
                let words = if console.shows_pubsub { "Console" } else { "Pub/Sub" };
                node =
                    node.child(Described::new("button").id("database.console.pubsub").text(words));
            }
            if let (true, Some(pubsub)) = (console.shows_pubsub, &console.pubsub) {
                node = node.child(pubsub_node(pubsub.read(cx), cx));
            }
            if console.has_server(cx) {
                let words = if console.shows_server { "Console" } else { "Server" };
                node =
                    node.child(Described::new("button").id("database.console.server").text(words));
            }
            if let (true, Some(server)) = (console.shows_server, &console.server) {
                node = node.child(server_node(server.read(cx)));
            }
            if console.shows_keys
                && let Some((keys, _)) = &console.keys
            {
                node = node.child(redis_keys(keys.read(cx), cx));
            }
            if let Some(storage) = &console.storage {
                node = node.child(storage_node(storage.read(cx), storage.read(cx).writes(cx), cx));
            }
            if console.connection.kind.is_observability() {
                let zone = jiff::tz::TimeZone::system();
                let words = format!("{} ▾", console.range.title(&zone));
                let mut range = Described::new("button").id("database.console.range").text(&words);
                if console.range.is_custom() {
                    range = range.state("custom");
                }
                node = node.child(range);
            }
            if console.connection.kind == Kind::Prometheus {
                let words = match console.refresh {
                    Refresh::Off => "Refresh: Off ▾".to_owned(),
                    refresh => format!("{} ▾", refresh.title()),
                };
                let mut refresh =
                    Described::new("button").id("database.console.refresh").text(&words);
                if console.refreshes(cx) {
                    refresh = refresh.state("refreshing");
                }
                node = node.child(refresh);
            }
            if let Some((observed, _)) = &console.observed {
                node = node.child(observed_node(observed.read(cx)));
            }
            if let Some(grid) = &console.grid {
                node =
                    node.child(Described::new("result").id("database.console.result").text(
                        &result_text(&grid.read(cx).result.columns, &grid.read(cx).result.rows),
                    ));
            }
            nodes.push(node);
        }
        nodes
    }

    /// A row or a button pressed; None when none has that id.
    pub fn press_node(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        if id == "database.console.run" {
            let console = self.console.and_then(|at| self.consoles.get(at)).cloned();
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            console.update(cx, |it, cx| it.run(true, window, cx));
            return Some(Ok(()));
        }
        // `database.from-url:<url>`: that URL, as if it were the clipboard's —
        // a scenario leaves the system's clipboard alone.
        if let Some(url) = id.strip_prefix("database.from-url:") {
            let url = url.to_owned();
            cx.defer_in(window, move |it, window, cx| it.paste_url_text(&url, window, cx));
            return Some(Ok(()));
        }
        if id == "database.new" {
            // The form is laid over the window, which is busy with this press.
            cx.defer_in(window, |it, window, cx| it.edit(None, window, cx));
            return Some(Ok(()));
        }
        if let Some(done) = self.press_in_sheet(id, window, cx) {
            return Some(done);
        }
        if let Some(done) = self.press_in_console(id, window, cx) {
            return Some(done);
        }
        if let Some(row) = id.strip_suffix(".console") {
            let line = self.lines.iter().find(|it| row_id(&it.node).as_deref() == Some(row))?;
            let Node::Connection(connection) = &line.node else { return None };
            let Some(connection) = self.connection(connection, cx) else {
                return Some(Err("That connection is gone.".into()));
            };
            self.console_of(&connection, None, window, cx);
            return Some(Ok(()));
        }
        let at = self.lines.iter().position(|it| row_id(&it.node).as_deref() == Some(id))?;
        let node = self.lines[at].node.clone();
        self.listing.chosen.one(node);
        self.opened(at, window, cx);
        Some(Ok(()))
    }
}

impl DatabasePage {
    /// A press on the form: a field takes the keyboard, a kind is chosen, a
    /// switch turned. None when the id is none of the form's.
    fn press_in_sheet(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let rest = id.strip_prefix("database.sheet.")?;
        let Some((sheet, _)) = &self.sheet else { return Some(Err("No form is shown.".into())) };
        let sheet = sheet.clone();
        if let Some(raw) = rest.strip_prefix("kind.") {
            let Some(kind) = Kind::from_raw(raw) else {
                return Some(Err(format!("No kind is {raw}.")));
            };
            sheet.update(cx, |it, cx| it.kind(kind, cx));
            return Some(Ok(()));
        }
        if let Some(name) = rest.strip_prefix("flag.") {
            let Some(flag) = crate::form::FLAGS.iter().find(|it| flag_name(**it) == name) else {
                return Some(Err(format!("No switch is {name}.")));
            };
            sheet.update(cx, |it, cx| it.turn(*flag, cx));
            return Some(Ok(()));
        }
        if rest == "save" {
            sheet.update(cx, |it, cx| it.save(cx));
            return Some(Ok(()));
        }
        let focus = {
            let sheet = sheet.read(cx);
            match rest.strip_prefix("secret.") {
                Some(name) => sheet
                    .secrets
                    .iter()
                    .find(|(kind, _)| secret_name(**kind) == name)
                    .map(|(_, field)| field.focus_handle(cx)),
                None => sheet
                    .fields
                    .iter()
                    .find(|(which, _)| text_name(**which) == rest)
                    .map(|(_, field)| field.focus_handle(cx)),
            }
        };
        let Some(focus) = focus else { return Some(Err(format!("No field is {rest}."))) };
        window.focus(&focus, cx);
        Some(Ok(()))
    }

    /// A press on what the console shows: Keys, a Redis key, a bucket, a
    /// folder or a file. None when the id is none of those.
    fn press_in_console(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let console = self.console.and_then(|at| self.consoles.get(at)).cloned();
        if id == "database.console.close" {
            let Some(at) = self.console else { return Some(Err("No console is shown.".into())) };
            // What it asks is the window's, which is busy with this press.
            cx.defer_in(window, move |it, window, cx| it.close_console(at, window, cx));
            return Some(Ok(()));
        }
        if id == "database.console.explain" || id == "database.console.analyze" {
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            let analyze = id == "database.console.analyze";
            console.update(cx, |it, cx| it.explain(analyze, cx));
            return Some(Ok(()));
        }
        if id == "database.console.error" {
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            console.update(cx, |it, cx| it.go_to_error(window, cx));
            return Some(Ok(()));
        }
        if id == "database.filter" {
            window.focus(&self.filter.focus_handle(cx), cx);
            return Some(Ok(()));
        }
        if id == "database.console.stop" || id == "database.console.more" {
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            let stop = id == "database.console.stop";
            console.update(cx, |it, cx| if stop { it.stop(cx) } else { it.load_more(cx) });
            return Some(Ok(()));
        }
        if let Some(name) = id.strip_prefix("database.console.value.") {
            let field = console.as_ref().and_then(|it| {
                let asking = it.read(cx).asking.as_ref()?;
                asking.fields.iter().find(|(it, _)| it == name).map(|(_, it)| it.clone())
            });
            let Some(field) = field else {
                return Some(Err(format!("No value :{name} is asked.")));
            };
            window.focus(&field.focus_handle(cx), cx);
            return Some(Ok(()));
        }
        if id == "database.console.history" {
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            console.update(cx, |it, cx| it.toggle_history(window, cx));
            return Some(Ok(()));
        }
        if let Some(rest) = id.strip_prefix("database.history.") {
            let history =
                console.as_ref().and_then(|it| it.read(cx).history.as_ref().map(|it| it.0.clone()));
            let Some(history) = history else { return Some(Err("No history is shown.".into())) };
            if rest == "search" {
                let focus = history.read(cx).search.focus_handle(cx);
                window.focus(&focus, cx);
                return Some(Ok(()));
            }
            let items = history.read(cx).items(cx);
            let Some(item) = rest.parse::<usize>().ok().and_then(|at| items.get(at)) else {
                return Some(Err(format!("No statement {rest} is listed.")));
            };
            let sql = item.sql.clone();
            history.update(cx, |_, cx| cx.emit(crate::history::HistoryEvent::Insert(sql)));
            return Some(Ok(()));
        }
        if id == "database.console.keys" {
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            console.update(cx, |it, cx| it.toggle_keys(window, cx));
            return Some(Ok(()));
        }
        if id == "database.console.editor" {
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            let focus = console.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            return Some(Ok(()));
        }
        if id == "database.console.range" || id == "database.console.refresh" {
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            let (at, range) = (gpui::Point::default(), id == "database.console.range");
            // The menu is the window's: opened once the press's update is over.
            window.defer(cx, move |window, cx| {
                console.update(cx, |it, cx| match range {
                    true => it.range_menu(at, window, cx),
                    false => it.refresh_menu(at, window, cx),
                });
            });
            return Some(Ok(()));
        }
        if let Some(rest) = id.strip_prefix("database.console.observed.") {
            let observed = console
                .as_ref()
                .and_then(|it| it.read(cx).observed.as_ref().map(|it| it.0.clone()));
            let Some(observed) = observed else {
                return Some(Err("Nothing observed is shown.".into()));
            };
            return press_observed(&observed, rest, cx);
        }
        if id == "database.console.pubsub" {
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            console.update(cx, |it, cx| it.toggle_pubsub(window, cx));
            return Some(Ok(()));
        }
        if let Some(part) = id.strip_prefix("database.pubsub.") {
            let pubsub = console.as_ref().and_then(|it| it.read(cx).pubsub.clone());
            let Some(pubsub) = pubsub else { return Some(Err("No Pub/Sub is shown.".into())) };
            return press_pubsub(&pubsub, part, window, cx);
        }
        if id == "database.console.server" {
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            console.update(cx, |it, cx| it.toggle_server(cx));
            return Some(Ok(()));
        }
        if id.starts_with("database.redis.") && !id.starts_with("database.redis.key.") {
            let keys =
                console.as_ref().and_then(|it| it.read(cx).keys.as_ref().map(|it| it.0.clone()));
            let Some(keys) = keys else { return Some(Err("No keys are shown.".into())) };
            return press_redis(&keys, id, window, cx);
        }
        if let Some(name) = id.strip_prefix("database.redis.key.") {
            let keys =
                console.as_ref().and_then(|it| it.read(cx).keys.as_ref().map(|it| it.0.clone()));
            let Some(keys) = keys else { return Some(Err("No keys are shown.".into())) };
            let Some(at) = keys.read(cx).keys.iter().position(|it| it.name == name) else {
                return Some(Err(format!("No key {name} is listed.")));
            };
            keys.update(cx, |it, cx| it.open_key(at, window, cx));
            return Some(Ok(()));
        }
        let storage = || console.as_ref().and_then(|it| it.read(cx).storage.clone());
        if id.starts_with("database.storage.") || id.starts_with("database.transfer.") {
            let Some(storage) = storage() else { return Some(Err("No files are shown.".into())) };
            return press_storage(&storage, id, window, cx);
        }
        if let Some(bucket) = id.strip_prefix("database.bucket.") {
            let Some(storage) = storage() else { return Some(Err("No files are shown.".into())) };
            storage.update(cx, |it, cx| it.open(bucket.to_owned(), String::new(), cx));
            return Some(Ok(()));
        }
        if let Some(prefix) = id.strip_prefix("database.folder.") {
            let Some(storage) = storage() else { return Some(Err("No files are shown.".into())) };
            let Some(bucket) = storage.read(cx).bucket.clone() else {
                return Some(Err("No bucket is open.".into()));
            };
            storage.update(cx, |it, cx| it.open(bucket, prefix.to_owned(), cx));
            return Some(Ok(()));
        }
        if let Some(key) = id.strip_prefix("database.file.") {
            let Some(storage) = storage() else { return Some(Err("No files are shown.".into())) };
            storage.update(cx, |it, cx| it.show(key.to_owned(), cx));
            return Some(Ok(()));
        }
        None
    }
}

/// A storage verb pressed: New Bucket…, New Folder…, Delete Folder…, the
/// shown file's Download…, Copy…, Move… and Delete…, a transfer's Cancel
/// and ×. `database.storage.drop:<path>|<path>…` is those paths dropped on
/// the list — no press drops, so a scenario names them. Download… answers
/// the save panel with its first offer, the Downloads folder.
fn press_storage(
    storage: &gpui::Entity<crate::storage::StorageView>,
    id: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<(), String>> {
    use crate::storage::Naming;
    if let Some(paths) = id.strip_prefix("database.storage.drop:") {
        let paths = paths.split('|').map(std::path::PathBuf::from).collect();
        storage.update(cx, |it, cx| it.upload_paths(paths, cx));
        return Some(Ok(()));
    }
    if let Some(transfer) = id.strip_prefix("database.transfer.") {
        let (number, verb) = transfer.split_once('.')?;
        let number: u64 = number.parse().ok()?;
        match verb {
            "cancel" => storage.update(cx, |it, cx| it.cancel(number, cx)),
            "dismiss" => storage.update(cx, |it, cx| it.dismiss(number, cx)),
            _ => return None,
        }
        return Some(Ok(()));
    }
    let shown = storage.read(cx).file.as_ref().map(|(key, _)| key.clone());
    let writes = storage.read(cx).writes(cx);
    let verb = id.strip_prefix("database.storage.")?;
    let file = |verb: &str| match &shown {
        Some(key) => Ok(key.clone()),
        None => Err(format!("No file is shown to {verb}.")),
    };
    let refused = || Some(Err("This connection only reads.".to_owned()));
    match verb {
        "new-bucket" | "new-folder" | "delete-folder" | "file.copy" | "file.move"
        | "file.delete"
            if !writes =>
        {
            refused()
        }
        "new-bucket" => {
            storage.update(cx, |it, cx| it.begin_naming(Naming::Bucket, window, cx));
            Some(Ok(()))
        }
        "new-folder" => {
            storage.update(cx, |it, cx| it.begin_naming(Naming::Folder, window, cx));
            Some(Ok(()))
        }
        "delete-folder" => {
            let prefix = storage.read(cx).prefix.clone();
            if prefix.is_empty() {
                return Some(Err("No folder is open.".into()));
            }
            storage.update(cx, |it, cx| it.delete(prefix, cx));
            Some(Ok(()))
        }
        "file.download" => Some(file("download").map(|key| {
            storage.update(cx, |it, cx| {
                let to = it.first_offer(&key);
                if let Some(folder) = to.parent() {
                    let _ = std::fs::create_dir_all(folder);
                }
                it.download_to(key, to, cx);
            });
        })),
        "file.copy" => Some(file("copy").map(|key| {
            storage.update(cx, |it, cx| it.begin_naming(Naming::Copy(key), window, cx));
        })),
        "file.move" => Some(file("move").map(|key| {
            storage.update(cx, |it, cx| it.begin_naming(Naming::Move(key), window, cx));
        })),
        "file.delete" => Some(file("delete").map(|key| {
            storage.update(cx, |it, cx| it.delete(key, cx));
        })),
        _ => None,
    }
}

/// A press on what a Prometheus, Loki or Tempo query gave back: Live and
/// Stop over Loki's lines, a line's Open Trace (`trace.<n>`, the line's
/// place newest first), and `zoom:<from>,<to>` — seconds since 1970 — a
/// span dragged over the graph, which no press can drag.
fn press_observed(
    observed: &gpui::Entity<crate::observe::Observed>,
    rest: &str,
    cx: &mut App,
) -> Option<Result<(), String>> {
    use crate::observe::ObservedEvent;
    if rest == "live" {
        observed.update(cx, |it, cx| {
            if it.is_live() {
                it.stop_following(cx);
            } else {
                it.follow(cx);
            }
        });
        return Some(Ok(()));
    }
    if let Some(at) = rest.strip_prefix("trace.") {
        let at: usize = at.parse().ok()?;
        let id = observed.read(cx).lines().get(at).and_then(|it| it.trace_id());
        let Some(id) = id else { return Some(Err(format!("Line {at} names no trace."))) };
        observed.update(cx, |it, cx| it.ask(ObservedEvent::OpenTrace(id), cx));
        return Some(Ok(()));
    }
    let (from, to) = rest.strip_prefix("zoom:")?.split_once(',')?;
    let (Ok(from), Ok(to)) = (from.parse::<f64>(), to.parse::<f64>()) else {
        return Some(Err(format!("“{rest}” isn't a span.")));
    };
    observed.update(cx, |it, cx| it.ask(ObservedEvent::Zoom(from, to), cx));
    Some(Ok(()))
}

/// What a Prometheus, Loki or Tempo query gave back, as `described` says it;
/// Loki's lines' Live, and a line's Open Trace where it names one.
fn observed_node(observed: &crate::observe::Observed) -> Described {
    let mut node =
        Described::new("observed").id("database.console.observed").text(&observed.described());
    if observed.is_logs() {
        let words = if observed.is_live() { "Stop" } else { "Live" };
        node =
            node.child(Described::new("button").id("database.console.observed.live").text(words));
        for (at, line) in observed.lines().iter().enumerate().take(ROWS_SHOWN) {
            if let Some(id) = line.trace_id() {
                let shown: String = id.chars().take(8).collect();
                node = node.child(
                    Described::new("button")
                        .id(&format!("database.console.observed.trace.{at}"))
                        .text(&format!("Open Trace {shown}…")),
                );
            }
        }
    }
    node
}

/// A press on Pub/Sub: a field (it takes the keyboard), Listen or Stop,
/// Publish.
fn press_pubsub(
    pubsub: &gpui::Entity<crate::pubsub::PubSub>,
    part: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<(), String>> {
    let field = match part {
        "channels" => pubsub.read(cx).channels.clone(),
        "channel" => pubsub.read(cx).channel.clone(),
        "message" => pubsub.read(cx).message.clone(),
        "listen" => {
            pubsub.update(cx, |it, cx| match it.listening.is_some() {
                true => it.stop(cx),
                false => it.listen(cx),
            });
            return Some(Ok(()));
        }
        "publish" => {
            pubsub.update(cx, |it, cx| it.publish(cx));
            return Some(Ok(()));
        }
        _ => return None,
    };
    let focus = gpui::Focusable::focus_handle(field.read(cx), cx);
    window.focus(&focus, cx);
    Some(Ok(()))
}

/// Pub/Sub: what it listens on, its fields, what it said and heard.
fn pubsub_node(pubsub: &crate::pubsub::PubSub, cx: &App) -> Described {
    let words = match &pubsub.listening {
        Some(channels) => format!("Listening on {}", channels.join(", ")),
        None => "Not listening".to_owned(),
    };
    let mut node = Described::new("pubsub").id("database.pubsub").text(&words);
    let field = |part: &str, field: &gpui::Entity<overterm_field::Field>| {
        Described::new("field").id(&format!("database.pubsub.{part}")).text(field.read(cx).text())
    };
    let listen = if pubsub.listening.is_some() { "Stop" } else { "Listen" };
    node = node
        .child(field("channels", &pubsub.channels))
        .child(Described::new("button").id("database.pubsub.listen").text(listen));
    if pubsub.publishes() {
        node = node
            .child(field("channel", &pubsub.channel))
            .child(field("message", &pubsub.message))
            .child(Described::new("button").id("database.pubsub.publish").text("Publish"));
    }
    if let Some((said, failed)) = &pubsub.said {
        let said = Described::new("said").id("database.pubsub.said").text(said);
        node = node.child(if *failed { said.state("problem") } else { said });
    }
    for (at, heard) in pubsub.heard.iter().take(ROWS_SHOWN).enumerate() {
        node = node.child(
            Described::new("row")
                .id(&format!("database.pubsub.heard.{at}"))
                .text(&format!("{} · {}", heard.channel, heard.message)),
        );
    }
    node
}

/// A press on the keys: a folder opened or closed, New Key and its form's
/// fields (pressed, the field takes the keyboard) and Add, the key's page's
/// rows (chosen, the value in a field to change), ← Keys.
fn press_redis(
    keys: &gpui::Entity<crate::redis::RedisKeys>,
    id: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<(), String>> {
    let rest = id.strip_prefix("database.redis.")?;
    if let Some(prefix) = rest.strip_prefix("folder.") {
        keys.update(cx, |it, cx| it.toggle_folder(prefix.to_owned(), cx));
        return Some(Ok(()));
    }
    if rest == "new" {
        if !keys.read(cx).writes() {
            return Some(Err("This connection only reads.".into()));
        }
        keys.update(cx, |it, cx| it.begin_new_key(window, cx));
        return Some(Ok(()));
    }
    if let Some(part) = rest.strip_prefix("form.") {
        let form = keys.read(cx).creating.as_ref();
        let Some(form) = form else { return Some(Err("No new key's form is open.".into())) };
        let field = match part {
            "name" => form.name.clone(),
            "ttl" => form.ttl.clone(),
            "value" => form.first.clone(),
            "second" => form.second.clone(),
            "add" => {
                keys.update(cx, |it, cx| it.make_key(window, cx));
                return Some(Ok(()));
            }
            _ => return None,
        };
        let focus = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&focus, cx);
        return Some(Ok(()));
    }
    let page = keys.read(cx).key.as_ref().map(|it| it.0.clone());
    let Some(page) = page else { return Some(Err("No key is open.".into())) };
    if rest == "opened.back" {
        keys.update(cx, |it, cx| it.back(cx));
        return Some(Ok(()));
    }
    let at: usize = rest.strip_prefix("opened.row.")?.parse().ok()?;
    let Some(row) = page.read(cx).rows.get(at).cloned() else {
        return Some(Err(format!("The key has no row {at}.")));
    };
    page.update(cx, |it, cx| it.select(row, window, cx));
    Some(Ok(()))
}

/// A Redis database's keys as listed — as folders, those open with what is
/// in them, or a list —, a new key's form, and the key opened in their place.
fn redis_keys(keys: &crate::redis::RedisKeys, cx: &App) -> Described {
    use crate::redis::Shown;
    let words = format!("db{} · {} keys", keys.db, keys.keys.len());
    let mut node = Described::new("keys").id("database.redis").text(&words);
    if let Some(error) = &keys.error {
        node = node.state("problem").child(Described::new("note").text(error));
    }
    if keys.writes() {
        node = node.child(Described::new("button").id("database.redis.new").text("New Key"));
    }
    let key_row = |key: &crate::redis::Key| {
        Described::new("row")
            .id(&format!("database.redis.key.{}", key.name))
            .text(&format!("{} · {}", key.name, key.kind))
    };
    if keys.folders {
        for line in crate::redis::shown(&keys.keys, &keys.open) {
            match line {
                Shown::Folder { name, prefix, count, is_open, .. } => {
                    let row = Described::new("row")
                        .id(&format!("database.redis.folder.{prefix}"))
                        .text(&format!("{name} · {count}"))
                        .state(if is_open { "open" } else { "closed" });
                    node = node.child(row);
                }
                Shown::Key { at, .. } => {
                    if let Some(key) = keys.keys.get(at) {
                        node = node.child(key_row(key));
                    }
                }
            }
        }
    } else {
        for key in &keys.keys {
            node = node.child(key_row(key));
        }
    }
    if let Some(form) = &keys.creating {
        let mut described = Described::new("form").id("database.redis.form").text(form.kind);
        if let Some(error) = &form.error {
            described = described.state("problem").child(Described::new("note").text(error));
        }
        for (part, field) in [("name", &form.name), ("value", &form.first), ("ttl", &form.ttl)] {
            described = described.child(
                Described::new("field")
                    .id(&format!("database.redis.form.{part}"))
                    .text(field.read(cx).text()),
            );
        }
        node = node.child(
            described.child(Described::new("button").id("database.redis.form.add").text("Add")),
        );
    }
    if let Some((key, _)) = &keys.key {
        let key = key.read(cx);
        let mut opened = Described::new("key")
            .id("database.redis.opened")
            .text(&format!("{} · {}", key.name, key.kind));
        if let Some(error) = &key.error {
            opened = opened.state("problem").child(Described::new("note").text(error));
        }
        let value = match &key.text {
            Some(text) => text.clone(),
            None => {
                let rows = key.rows.iter().take(ROWS_SHOWN).map(|it| it.cells.join("\t"));
                rows.collect::<Vec<_>>().join("\n")
            }
        };
        opened = opened
            .child(Described::new("button").id("database.redis.opened.back").text("← Keys"))
            .child(Described::new("value").id("database.redis.opened.value").text(&value));
        if key.text.is_none() {
            for (at, row) in key.rows.iter().take(ROWS_SHOWN).enumerate() {
                opened = opened.child(
                    Described::new("row")
                        .id(&format!("database.redis.opened.row.{at}"))
                        .text(&row.cells.join("\t")),
                );
            }
        }
        if let Some((_, field)) = &key.selected {
            opened = opened.child(
                Described::new("field")
                    .id("database.redis.opened.editing")
                    .text(field.read(cx).text()),
            );
        }
        node = node.child(opened);
    }
    node
}

/// The Server page: the part shown, and what it read — the overview's facts
/// a line each, `title: value`.
fn server_node(server: &crate::server::Server) -> Described {
    use crate::server::Read;
    let mut node = Described::new("server").id("database.server").text(server.part.title());
    if let Some(error) = &server.error {
        node = node.state("problem").child(Described::new("note").text(error));
    }
    if let Some(Read::Overview(overview)) = &server.read {
        let facts = overview.facts.iter().map(|it| format!("{}: {}", it.title, it.value));
        let text = facts.chain(overview.notes.iter().cloned()).collect::<Vec<_>>().join("\n");
        node = node.child(Described::new("overview").id("database.server.overview").text(&text));
    }
    node
}

/// A storage connection's buckets, the folder open, its files and the one shown.
fn storage_node(storage: &crate::storage::StorageView, writes: bool, cx: &App) -> Described {
    use crate::storage::Shown;
    let place = match &storage.bucket {
        Some(bucket) => format!("{bucket}/{}", storage.prefix),
        None => String::new(),
    };
    let mut node = Described::new("storage").id("database.storage").text(&place);
    if let Some(error) = &storage.error {
        node = node.state("problem").child(Described::new("note").text(error));
    }
    if let Some((said, failed)) = &storage.said {
        let said = Described::new("said").id("database.storage.said").text(said);
        node = node.child(if *failed { said.state("problem") } else { said });
    }
    if writes {
        let button = |id: &str, words: &str| Described::new("button").id(id).text(words);
        node = node.child(button("database.storage.new-bucket", "New Bucket…"));
        if storage.bucket.is_some() {
            node = node
                .child(button("database.storage.new-folder", "New Folder…"))
                .child(Described::new("drop").id("database.storage.drop").text("Upload…"));
        }
        if !storage.prefix.is_empty() {
            node = node.child(button("database.storage.delete-folder", "Delete Folder…"));
        }
    }
    if let Some((naming, field, _)) = &storage.naming {
        let words = format!("{} · {}", naming.title(), field.read(cx).text());
        node = node.child(Described::new("field").id("database.storage.naming").text(&words));
    }
    for bucket in &storage.buckets {
        let mut row = Described::new("row")
            .id(&format!("database.bucket.{}", bucket.name))
            .text(&bucket.name);
        if storage.bucket.as_deref() == Some(bucket.name.as_str()) {
            row = row.state("selected");
        }
        node = node.child(row);
    }
    for folder in &storage.listing.folders {
        let words = crate::storage::under(folder, &storage.prefix);
        node =
            node.child(Described::new("row").id(&format!("database.folder.{folder}")).text(&words));
    }
    for object in &storage.listing.objects {
        let words = format!(
            "{} · {}",
            crate::storage::under(&object.key, &storage.prefix),
            overterm_database::byte_count::file(object.size)
        );
        node = node
            .child(Described::new("row").id(&format!("database.file.{}", object.key)).text(&words));
    }
    if let Some((key, shown)) = &storage.file {
        let (words, failed) = match shown {
            Shown::Reading => ("Reading…".to_owned(), false),
            Shown::Text { text, .. } => (text.chars().take(2_000).collect(), false),
            Shown::Image { .. } => ("an image".to_owned(), false),
            Shown::Not { why, .. } => (why.clone(), false),
            Shown::Failed(why) => (why.clone(), true),
        };
        let file = Described::new("file").id("database.storage.file").text(&words);
        let mut file = if failed { file.state("problem") } else { file };
        file = file.child(Described::new("note").text(key));
        let mut verbs = vec![("download", "Download…")];
        if writes {
            verbs.extend([("copy", "Copy…"), ("move", "Move…"), ("delete", "Delete…")]);
        }
        for (verb, words) in verbs {
            let id = format!("database.storage.file.{verb}");
            file = file.child(Described::new("button").id(&id).text(words));
        }
        node = node.child(file);
    }
    for transfer in &storage.transfers {
        let state = if let Some(why) = &transfer.error {
            why.clone()
        } else if transfer.cancelled {
            "Cancelled".into()
        } else if transfer.done {
            "Done".into()
        } else {
            "Running".into()
        };
        let row = format!("database.transfer.{}", transfer.id);
        let (verb, words) =
            if transfer.running() { ("cancel", "Cancel") } else { ("dismiss", "×") };
        node = node.child(
            Described::new("transfer")
                .id(&row)
                .text(&format!("{} · {state}", transfer.name))
                .child(Described::new("button").id(&format!("{row}.{verb}")).text(words)),
        );
    }
    node
}

/// A result as a scenario reads it: its columns, then its first rows, a
/// tab between cells; a column named like a secret masked.
pub fn result_text(columns: &[String], rows: &[Vec<Option<String>>]) -> String {
    let secret: Vec<bool> = columns.iter().map(|it| is_secret_column(it)).collect();
    let mut lines = vec![columns.join("\t")];
    for row in rows.iter().take(ROWS_SHOWN) {
        let cells: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(at, cell)| match cell {
                Some(_) if secret.get(at) == Some(&true) => "••••".to_owned(),
                Some(cell) => cell.clone(),
                None => "NULL".to_owned(),
            })
            .collect();
        lines.push(cells.join("\t"));
    }
    if rows.len() > ROWS_SHOWN {
        lines.push(format!("… {} more", rows.len() - ROWS_SHOWN));
    }
    lines.join("\n")
}

/// A field's name in an id: its variant's, in small letters (`database.sheet.name`).
fn text_name(which: crate::form::Text) -> String {
    format!("{which:?}").to_lowercase()
}

fn secret_name(kind: overterm_database::store::SecretKind) -> String {
    format!("{kind:?}").to_lowercase()
}

fn flag_name(flag: crate::form::Flag) -> String {
    format!("{flag:?}").to_lowercase()
}

/// The form as a scenario reads it: its kind, each field with what is in it,
/// a secret's as dots (never the secret), each switch, what it says is wrong.
pub(crate) fn sheet_nodes(sheet: &crate::sheet::ConnectionSheet, cx: &App) -> Vec<Described> {
    use crate::form::Row;
    let mut nodes =
        vec![Described::new("field").id("database.sheet.kind").text(sheet.draft.kind.raw())];
    for row in crate::form::rows(&sheet.draft, &sheet.saved) {
        match row {
            Row::Text { which, label, .. } => {
                let text = sheet.fields.get(&which).map(|it| it.read(cx).text().to_owned());
                let id = format!("database.sheet.{}", text_name(which));
                let mut node = Described::new("field").id(&id).text(&text.unwrap_or_default());
                node = node.child(Described::new("label").text(&label));
                nodes.push(node);
            }
            Row::Secret { kind, label } => {
                let typed = sheet.secrets.get(&kind).is_some_and(|it| !it.read(cx).is_empty());
                let id = format!("database.sheet.secret.{}", secret_name(kind));
                let node =
                    Described::new("field").id(&id).text(if typed { "••••" } else { "" });
                nodes.push(node.child(Described::new("label").text(&label)));
            }
            Row::Flag { which, label, .. } => {
                let id = format!("database.sheet.flag.{}", flag_name(which));
                let mut node = Described::new("switch").id(&id).text(&label);
                if crate::form::is_on(&sheet.draft, which) {
                    node = node.state("on");
                }
                nodes.push(node);
            }
            Row::Pick { .. } | Row::Note(_) => {}
        }
    }
    if let Some(problem) = &sheet.problem {
        nodes.push(
            Described::new("said").id("database.sheet.problem").text(problem).state("problem"),
        );
    }
    nodes.push(Described::new("button").id("database.sheet.save").text("Save"));
    nodes
}

/// The history in the console's place: its search, and each statement as
/// `who · statement · what it came to`, newest first.
fn history_node(history: &crate::history::HistoryView, cx: &App) -> Described {
    use overterm_database::history::words;
    let search = history.search.read(cx).text().to_owned();
    let mut node = Described::new("history")
        .id("database.history")
        .text(&format!("History — {}", history.connection_name()))
        .child(Described::new("field").id("database.history.search").text(&search));
    for (at, item) in history.items(cx).iter().enumerate() {
        let words = format!(
            "{} · {} · {}",
            words::who(item),
            item.sql.replace('\n', " "),
            words::outcome(item)
        );
        node = node.child(Described::new("row").id(&format!("database.history.{at}")).text(&words));
    }
    node
}
