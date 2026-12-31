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
//! A row is pressed as Return on it does — a connection, a schema or a label
//! opens, a table's rows are read in its console —, chosen first.

use gpui::{App, Context, Window};
use overterm_e2e::Node as Described;
use overterm_masking::names::is_secret_column;
use overterm_resource_list::Lists as _;

use overterm_database::connection::Kind;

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
        let mut nodes = Vec::new();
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
            node = node.child(Described::new("button").id("database.console.run").text("Run"));
            if let Some((words, failed)) = &console.status {
                let status = Described::new("status").id("database.console.status").text(words);
                node = node.child(if *failed { status.state("problem") } else { status });
            }
            if console.connection.kind == Kind::Redis {
                let words = if console.shows_keys { "Console" } else { "Keys" };
                node = node.child(Described::new("button").id("database.console.keys").text(words));
            }
            if console.shows_keys
                && let Some((keys, _)) = &console.keys
            {
                node = node.child(redis_keys(keys.read(cx), cx));
            }
            if let Some(storage) = &console.storage {
                node = node.child(storage_node(storage.read(cx), storage.read(cx).writes(cx), cx));
            }
            if let Some((observed, _)) = &console.observed {
                node = node.child(
                    Described::new("observed")
                        .id("database.console.observed")
                        .text(&observed.read(cx).described()),
                );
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
    /// A press on what the console shows: Keys, a Redis key, a bucket, a
    /// folder or a file. None when the id is none of those.
    fn press_in_console(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        let console = self.console.and_then(|at| self.consoles.get(at)).cloned();
        if id == "database.console.keys" {
            let Some(console) = console else { return Some(Err("No console is shown.".into())) };
            console.update(cx, |it, cx| it.toggle_keys(window, cx));
            return Some(Ok(()));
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

/// A Redis database's keys as listed, and the key opened in their place.
fn redis_keys(keys: &crate::redis::RedisKeys, cx: &App) -> Described {
    let words = format!("db{} · {} keys", keys.db, keys.keys.len());
    let mut node = Described::new("keys").id("database.redis").text(&words);
    if let Some(error) = &keys.error {
        node = node.state("problem").child(Described::new("note").text(error));
    }
    for key in &keys.keys {
        let row = Described::new("row")
            .id(&format!("database.redis.key.{}", key.name))
            .text(&format!("{} · {}", key.name, key.kind));
        node = node.child(row);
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
        node = node.child(
            opened.child(Described::new("value").id("database.redis.opened.value").text(&value)),
        );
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
