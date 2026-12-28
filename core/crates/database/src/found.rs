//! The panel's Found Here (`FoundDatabase`, `DatabaseDiscovery`): a database
//! found running beside the saved ones — a container's, as its list says it;
//! nothing of it inspected or connected to —, and which of those the panel
//! lists beside its connections, in what order. Pure: who finds them (Docker's
//! list) is asked elsewhere.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use unicode_segmentation::UnicodeSegmentation;

use crate::collation::standard_compare;
use crate::connection::{Connection, Kind};
use crate::origin::Origin;

/// The section's header, and the "+" menu's first section.
pub const SECTION_TITLE: &str = "Found Here";

/// Whether it can be reached now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Stopped,
    Paused,
    Restarting,
    /// It runs, and no port of its reaches this computer; `Some(port)`: the
    /// one it listens on beside others that are published.
    NotPublished(Option<i64>),
}

impl State {
    pub fn word(self) -> String {
        match self {
            State::Running => "running".into(),
            State::Stopped => "stopped".into(),
            State::Paused => "paused".into(),
            State::Restarting => "restarting".into(),
            State::NotPublished(None) => "port not published".into(),
            State::NotPublished(Some(port)) => format!("port {port} not published"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FoundDatabase {
    /// Where it was found by whoever found it: a container's id.
    pub id: String,
    /// The name its connection would take.
    pub name: String,
    pub kind: Kind,
    /// The kind as it is called: MinIO by its own name.
    pub title: String,
    pub state: State,
    /// Where its compose project's files are (`checkouts::key`); empty for
    /// one of no project.
    pub folders: Vec<String>,
    /// Its address as published — host, port, tunnel; no user or database,
    /// which only its inspect says. None while it can't be reached.
    pub address: Option<Connection>,
    /// What a connection made of it remembers.
    pub origin: Option<Origin>,
}

impl FoundDatabase {
    /// Beneath its name: what it is and whether it can be reached.
    pub fn detail(&self) -> String {
        format!("{} · {}", self.title, self.state.word())
    }

    /// The row's in the panel's tree.
    pub fn key(&self) -> String {
        format!("found-{}", self.id)
    }

    /// The row's tooltip.
    pub fn help(&self) -> String {
        format!("{} — {}. Click for its connection, filled in.", self.name, self.detail())
    }
}

/// Which of `found` the panel lists, in its order: the checkout's own stacks'
/// first, then the rest; running ones before the others, by name. One whose
/// server is a connection's already is left out: that row stands for it.
/// `known`: the panel's connections; `opened`: the ids of those connected to
/// without being saved; `checkout`: the panel's, as `checkouts::key` spells it.
pub fn listed(
    found: &[FoundDatabase],
    known: &[Connection],
    opened: &BTreeSet<String>,
    checkout: Option<&str>,
) -> Vec<FoundDatabase> {
    let mut shown: Vec<FoundDatabase> = found
        .iter()
        .filter(|one| !opened.contains(&one.id) && !known.iter().any(|it| stands(it, one, found)))
        .cloned()
        .collect();
    let rank = |one: &FoundDatabase| {
        (if is_here(one, checkout) { 0 } else { 2 }) + usize::from(one.state != State::Running)
    };
    shown.sort_by(|a, b| match rank(a).cmp(&rank(b)) {
        Ordering::Equal => standard_compare(&a.name, &b.name),
        other => other,
    });
    shown
}

/// Whether a connection is the one of `found`: by where it came from,
/// whatever it is called now — one from elsewhere never is. Without that, by
/// its name, or its address while it has one — unless the connection is named
/// after another found here: two projects' databases take turns on one port.
/// One that isn't reachable now has only its name and kind to know it by.
pub fn stands(connection: &Connection, found: &FoundDatabase, all: &[FoundDatabase]) -> bool {
    if connection.kind != found.kind {
        return false;
    }
    if connection.origin.as_ref().is_some_and(|it| it.is_same(found.origin.as_ref())) {
        return true;
    }
    if connection.is_from_elsewhere(found.origin.as_ref()) {
        return false;
    }
    if connection.name == found.name {
        return true;
    }
    let Some(address) = &found.address else { return false };
    if !connection.is_same_server(address) {
        return false;
    }
    !all.iter()
        .any(|it| it.id != found.id && it.kind == connection.kind && it.name == connection.name)
}

/// Whether its compose project's files are in the checkout. The top of the
/// disk — one character — is nobody's checkout.
pub fn is_here(found: &FoundDatabase, checkout: Option<&str>) -> bool {
    let Some(checkout) = checkout.filter(|it| it.graphemes(true).count() > 1) else {
        return false;
    };
    let below = format!("{checkout}/");
    found.folders.iter().any(|it| it == checkout || it.starts_with(&below))
}

/// The database found that a connection came from (`DatabaseModel.found(of:)`).
pub fn found_of<'a>(
    found: &'a [FoundDatabase],
    connection: &Connection,
) -> Option<&'a FoundDatabase> {
    found.iter().find(|it| {
        it.kind == connection.kind
            && connection.origin.as_ref().is_some_and(|origin| origin.is_same(it.origin.as_ref()))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn found(id: &str, origin: Option<Origin>) -> FoundDatabase {
        FoundDatabase {
            id: id.into(),
            name: id.into(),
            kind: Kind::Postgres,
            title: "PostgreSQL".into(),
            state: State::Running,
            folders: Vec::new(),
            address: None,
            origin,
        }
    }

    #[test]
    fn a_connection_finds_the_database_it_came_from() {
        let shop = Origin::read(&json!({"kind": "container", "name": "shop"}));
        let blog = Origin::read(&json!({"kind": "container", "name": "blog"}));
        let all = [found("blog", Some(blog)), found("shop", Some(shop.clone()))];
        let mut connection = Connection::new("1", "x", Kind::Postgres);
        assert_eq!(found_of(&all, &connection), None);
        connection.origin = Some(shop);
        assert_eq!(found_of(&all, &connection).map(|it| it.id.as_str()), Some("shop"));
        connection.kind = Kind::Mysql;
        assert_eq!(found_of(&all, &connection), None);
    }
}
