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
