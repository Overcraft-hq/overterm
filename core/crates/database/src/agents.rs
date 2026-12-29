//! What agents may do with a connection, and how its answers read to them
//! (Swift's `DatabaseAgentAccess` and `DatabaseMCP`'s pure parts): a
//! connection closed to them, open for its schema only, read freely, or
//! asked before every read; production asking unless set otherwise; a write
//! on production refused unless the person allows it; a result as a bounded
//! Markdown table, a column named like a secret masked whole. Pure.

use std::collections::BTreeSet;

use overterm_masking::names::{is_secret_column, mask};
use unicode_segmentation::UnicodeSegmentation;

use crate::connection::{AgentAccess, Connection};
use crate::export::{self, Format};
use crate::result::QueryResult;

/// Whether a read of rows, files or the server goes ahead, is asked, or is
/// refused — with the refusal's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    Allowed,
    Asked,
    Refused(String),
}

/// Unset: production asks (D-3), any other connection reads.
pub fn standard(production: bool) -> AgentAccess {
    if production { AgentAccess::Ask } else { AgentAccess::Read }
}

/// What agents may do here: set in its form, else its class's default.
pub fn access(connection: &Connection) -> AgentAccess {
    connection.agent_access.unwrap_or_else(|| standard(connection.is_production))
}

pub fn title(access: AgentAccess) -> &'static str {
    match access {
        AgentAccess::Off => "Off",
        AgentAccess::Schema => "Schema only",
        AgentAccess::Read => "Read",
        AgentAccess::Ask => "Ask every time",
    }
}

/// As an agent's list says it.
pub fn said(access: AgentAccess) -> &'static str {
    match access {
        AgentAccess::Off => "closed to agents",
        AgentAccess::Schema => "schema only",
        AgentAccess::Read => "reads",
        AgentAccess::Ask => "each read asked",
    }
}

pub fn gate(access: AgentAccess, what: &str, name: &str) -> Gate {
    match access {
        AgentAccess::Read => Gate::Allowed,
        AgentAccess::Ask => Gate::Asked,
        AgentAccess::Schema => Gate::Refused(format!(
            "“{name}” is open to agents for its schema only: {what} isn't. The user can change that in the connection's form."
        )),
        AgentAccess::Off => Gate::Refused(closed(name)),
    }
}

pub fn closed(name: &str) -> String {
    format!("“{name}” is closed to agents. The user can open it in the connection's form.")
}

/// Why an agent's write on `connection` is refused before it is asked:
/// production, while `database.agentWritesOnProduction` is off.
pub fn production_refusal(connection: &Connection, allowed: bool) -> Option<String> {
    (connection.is_production && !allowed).then(|| {
        format!(
            "“{}” is marked production in its settings. Agents don't write to production connections here; the user can allow it in Settings ▸ Database, and each write is then asked with the connection's name typed.",
            connection.name
        )
    })
}

/// The connections as an agent's list says them; `here`: the ids of the
/// calling pane's checkout's.
pub fn describe(connections: &[&Connection], storage: bool, here: &BTreeSet<String>) -> String {
    if connections.is_empty() {
        return if storage {
            "No storage connections — the user adds them in the Database panel.".into()
        } else {
            "No database connections — the user adds them in the Database panel.".into()
        };
    }
    connections
        .iter()
        .map(|connection| {
            let mut line = format!("- {}: {}", connection.name, connection.kind.title());
            if !connection.database.is_empty() {
                let what = if storage { ", bucket " } else { ", " };
                line.push_str(&format!("{what}{}", connection.database));
            }
            if here.contains(&connection.id) {
                line.push_str(" (this checkout's)");
            }
            if connection.read_only {
                line.push_str(" (read-only)");
            }
            if connection.is_production {
                line.push_str(" (production)");
            }
            let access = access(connection);
            if access != AgentAccess::Read {
                line.push_str(&format!(" ({})", said(access)));
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A result as an agent reads it best: a Markdown table, at most
/// `max_chars`. `reveal`: the connection lets agents see secret-looking
/// columns.
pub fn report(result: &QueryResult, max_chars: usize, reveal: bool) -> String {
    if !result.has_rows() {
        let affected = result
            .affected
            .map(|it| format!("{it} row{} affected.", if it == 1 { "" } else { "s" }));
        let words: Vec<String> = affected.into_iter().chain(result.message.clone()).collect();
        let words = words.join(" ");
        return if words.is_empty() { "Done.".into() } else { words };
    }
    // A column whose name says it holds a secret is masked whole (DB-G3):
    // a bcrypt hash or a session token has no shape the masking knows.
    let secret: Vec<bool> =
        result.columns.iter().map(|it| !reveal && is_secret_column(it)).collect();
    let rows: Vec<Vec<Option<String>>> = result
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(at, value)| match value {
                    Some(value) if secret.get(at) == Some(&true) && !value.is_empty() => {
                        Some(mask(value))
                    }
                    other => other.clone(),
                })
                .collect()
        })
        .collect();
    let mut text = export::text(Format::Markdown, &result.columns, &rows, "table_name", true, None);
    if text.graphemes(true).count() > max_chars {
        text = text.graphemes(true).take(max_chars).collect::<String>();
        text.push_str(&format!("\n… (cut at {max_chars} characters)"));
    }
    let more = if result.truncated {
        " — there are more; add a LIMIT, or raise “limit”"
    } else {
        ""
    };
    let count = result.rows.len();
    let masked: Vec<&str> = result
        .columns
        .iter()
        .zip(&secret)
        .filter(|(_, is)| **is)
        .map(|(name, _)| name.as_str())
        .collect();
    let note = if masked.is_empty() {
        String::new()
    } else {
        format!(
            "\nMasked by their names, which look secret: {}. A guess — a column under another name isn't masked.",
            masked.join(", ")
        )
    };
    format!("{text}\n{count} row{}{more}.{note}", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::Kind;

    #[test]
    fn a_report_is_a_table_its_secrets_masked_by_name() {
        let result = QueryResult {
            columns: vec!["id".into(), "password_hash".into()],
            rows: vec![vec![Some("1".into()), Some("$2b$10$abc".into())]],
            truncated: true,
            ..QueryResult::default()
        };
        let text = report(&result, 60_000, false);
        assert!(!text.contains("$2b$"), "{text}");
        assert!(text.contains("| id | password_hash |"), "{text}");
        assert!(text.contains("1 row — there are more"), "{text}");
        assert!(text.contains("Masked by their names, which look secret: password_hash."));
        assert!(report(&result, 60_000, true).contains("$2b$10$abc"), "revealed where allowed");
        let done = QueryResult { affected: Some(3), ..QueryResult::default() };
        assert_eq!(report(&done, 100, false), "3 rows affected.");
        assert_eq!(report(&QueryResult::default(), 100, false), "Done.");
        let cut = report(&result, 10, true);
        assert!(cut.contains("… (cut at 10 characters)"), "{cut}");
    }

    #[test]
    fn the_list_says_what_each_lets_agents_do() {
        let mut shop = Connection::new("1", "Shop", Kind::Postgres);
        shop.database = "shop".into();
        let mut prod = Connection::new("2", "Prod", Kind::Mysql);
        (prod.is_production, prod.read_only) = (true, true);
        let here = BTreeSet::from(["1".to_owned()]);
        assert_eq!(
            describe(&[&shop, &prod], false, &here),
            "- Shop: PostgreSQL, shop (this checkout's)\n- Prod: MySQL (read-only) (production) (each read asked)"
        );
        assert!(describe(&[], true, &here).starts_with("No storage connections"));
        assert!(production_refusal(&prod, false).is_some());
        assert!(production_refusal(&prod, true).is_none());
        assert!(production_refusal(&shop, false).is_none());
    }
}
