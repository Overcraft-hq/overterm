//! The page's list: the connections in their groups (Swift's
//! `DatabaseConnectionGroups`), and under an opened one its schemas and their
//! tables; its saved queries under "Saved Queries". Pure: made from what
//! the sessions and the hub hold, never a read.

use std::collections::{HashMap, HashSet};

use overterm_database::completion::CatalogTable;
use overterm_database::connection::{Connection, Kind};
use overterm_database::found::{FoundDatabase, SECTION_TITLE};
use overterm_database::history::SavedQuery;

use crate::session::{Part, State};

/// Found Here's lines, above the connections: those `found::listed` kept,
/// matching the filter.
pub fn found_lines(found: &[FoundDatabase], folded: &HashSet<String>, filter: &str) -> Vec<Line> {
    let shown: Vec<&FoundDatabase> = found
        .iter()
        .filter(|it| {
            filter.trim().is_empty() || matches(&it.name, filter) || matches(&it.title, filter)
        })
        .collect();
    if shown.is_empty() {
        return Vec::new();
    }
    let title = SECTION_TITLE.to_owned();
    let is_open = !folded.contains(&title);
    let mut lines = vec![Line {
        node: Node::Group(title.clone()),
        depth: 0,
        words: title,
        detail: shown.len().to_string(),
        is_open: Some(is_open),
        is_problem: false,
    }];
    if is_open {
        lines.extend(shown.into_iter().map(|it| Line {
            node: Node::Found(it.id.clone()),
            depth: 1,
            words: it.name.clone(),
            detail: it.detail(),
            is_open: None,
            is_problem: false,
        }));
    }
    lines
}

/// The group of a connection marked production and named in no group.
pub const PRODUCTION: &str = "Production";

/// A line of the list, wherever it moves to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Node {
    Group(String),
    Connection(String),
    Schema(String, String),
    Table(String, String, String),
    /// What couldn't be read, or is being read, under its part.
    Said(String, String),
    /// A connection's saved queries, and one of them by its id.
    Saved(String),
    Query(String, String),
    /// A database found running beside the saved ones, by its finder's id.
    Found(String),
    /// An observability name's label or value: the connection, the name, it.
    Value(String, String, String),
}

impl Node {
    /// The connection it is of.
    pub fn connection(&self) -> Option<&str> {
        match self {
            Node::Group(_) | Node::Found(_) => None,
            Node::Connection(id)
            | Node::Schema(id, _)
            | Node::Table(id, _, _)
            | Node::Said(id, _)
            | Node::Saved(id)
            | Node::Query(id, _)
            | Node::Value(id, _, _) => Some(id),
        }
    }
}

/// What the list knows of a session.
pub struct Seen<'a> {
    pub state: &'a State,
    pub schemas: &'a [String],
    pub tables: &'a HashMap<String, Vec<CatalogTable>>,
    pub gaps: &'a HashMap<Part, String>,
    pub reading: &'a HashSet<Part>,
    pub values: &'a HashMap<String, Vec<String>>,
}

/// Values listed under a name at most (Swift's `shownLimit`).
pub const VALUES_SHOWN: usize = 500;

/// A Tempo tag as the panel names it: without its scope (`service.name`),
/// the whole name on hover — cut in the middle, `resource.…` names all
/// looked the same.
pub fn tag_title(name: &str) -> &str {
    const SCOPES: [&str; 5] = ["resource", "span", "event", "link", "instrumentation"];
    match name.split_once('.') {
        Some((scope, rest)) if SCOPES.contains(&scope) => rest,
        _ => name,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub node: Node,
    pub depth: usize,
    pub words: String,
    /// Beside the words, dimmer.
    pub detail: String,
    pub is_open: Option<bool>,
    /// A state, a refusal: said in another colour.
    pub is_problem: bool,
}

/// The group a connection is listed under: the one named, else Production
/// for one marked so, else none.
pub fn group_of(connection: &Connection) -> Option<String> {
    let named = connection.group.trim();
    if !named.is_empty() {
        return Some(named.to_owned());
    }
    connection.is_production.then(|| PRODUCTION.to_owned())
}

/// Ungrouped first, then each group where its first connection stands.
pub fn sections(connections: &[Connection]) -> Vec<(Option<String>, Vec<&Connection>)> {
    let mut sections: Vec<(Option<String>, Vec<&Connection>)> = vec![(None, Vec::new())];
    for connection in connections {
        let title = group_of(connection);
        match sections.iter_mut().find(|(it, _)| *it == title) {
            Some((_, members)) => members.push(connection),
            None => sections.push((title, vec![connection])),
        }
    }
    sections.retain(|(_, members)| !members.is_empty());
    sections
}

fn matches(words: &str, filter: &str) -> bool {
    filter.split_whitespace().all(|word| words.to_lowercase().contains(&word.to_lowercase()))
}

/// A connection's saved queries under the filter: all of them when its own
/// name matches, else those whose names do (Swift's `shownSaved`).
fn shown_saved<'a>(
    connection: &Connection,
    saved: &'a [SavedQuery],
    filter: &str,
) -> Vec<&'a SavedQuery> {
    let all = filter.trim().is_empty() || matches(&connection.name, filter);
    saved.iter().filter(|it| all || matches(&it.name, filter)).collect()
}

/// The lines, as the person opened them; `filter` keeps the connections whose
/// name, kind or host has every word, and the tables and saved queries that
/// do. `saved`: each connection's saved queries, in the order shown.
pub fn lines(
    connections: &[Connection],
    sessions: &HashMap<String, Seen<'_>>,
    saved: &HashMap<String, Vec<SavedQuery>>,
    open: &HashSet<Node>,
    folded: &HashSet<String>,
    filter: &str,
) -> Vec<Line> {
    let mut lines = Vec::new();
    for (title, members) in sections(connections) {
        let shown: Vec<&Connection> = members
            .into_iter()
            .filter(|it| {
                let words = format!("{} {} {}", it.name, it.kind.title(), it.host);
                let queries = saved.get(&it.id).map(Vec::as_slice).unwrap_or_default();
                filter.trim().is_empty()
                    || matches(&words, filter)
                    || queries.iter().any(|query| matches(&query.name, filter))
                    || {
                        // A table that has the words keeps its connection.
                        sessions.get(&it.id).is_some_and(|seen| {
                            seen.tables.values().flatten().any(|table| matches(&table.name, filter))
                        })
                    }
            })
            .collect();
        if shown.is_empty() {
            continue;
        }
        let mut depth = 0;
        if let Some(title) = &title {
            let is_open = !folded.contains(title);
            lines.push(Line {
                node: Node::Group(title.clone()),
                depth: 0,
                words: title.clone(),
                detail: shown.len().to_string(),
                is_open: Some(is_open),
                is_problem: false,
            });
            if !is_open {
                continue;
            }
            depth = 1;
        }
        for connection in shown {
            let queries = saved.get(&connection.id).map(Vec::as_slice).unwrap_or_default();
            connection_lines(connection, depth, sessions, queries, open, filter, &mut lines);
        }
    }
    lines
}

fn connection_lines(
    connection: &Connection,
    depth: usize,
    sessions: &HashMap<String, Seen<'_>>,
    saved: &[SavedQuery],
    open: &HashSet<Node>,
    filter: &str,
    lines: &mut Vec<Line>,
) {
    let id = connection.id.clone();
    let node = Node::Connection(id.clone());
    let seen = sessions.get(&id);
    let is_open = open.contains(&node);
    let state = seen.map_or(&State::Closed, |it| it.state);
    let mut detail = connection.kind.title().to_owned();
    if connection.read_only {
        detail.push_str(" · read-only");
    }
    // Marked so by the person, never guessed from a name (DB-G2).
    if connection.is_production {
        detail.push_str(" · production");
    }
    if !matches!(state, State::Closed) {
        detail = format!("{detail} · {}", state.word());
    }
    lines.push(Line {
        node,
        depth,
        words: connection.name.clone(),
        detail,
        is_open: Some(is_open),
        is_problem: matches!(state, State::Failed(_)),
    });
    if !is_open {
        return;
    }
    let queries = shown_saved(connection, saved, filter);
    if !queries.is_empty() {
        let node = Node::Saved(id.clone());
        let is_open = open.contains(&node) || !filter.trim().is_empty();
        lines.push(Line {
            node,
            depth: depth + 1,
            words: "Saved Queries".into(),
            detail: queries.len().to_string(),
            is_open: Some(is_open),
            is_problem: false,
        });
        if is_open {
            for query in queries {
                lines.push(Line {
                    node: Node::Query(id.clone(), query.id.clone()),
                    depth: depth + 2,
                    words: query.name.clone(),
                    detail: query.text.lines().next().unwrap_or_default().to_owned(),
                    is_open: None,
                    is_problem: false,
                });
            }
        }
    }
    let said = |words: String, is_problem: bool| Line {
        node: Node::Said(id.clone(), words.clone()),
        depth: depth + 1,
        words,
        detail: String::new(),
        is_open: None,
        is_problem,
    };
    let Some(seen) = seen else { return };
    match seen.state {
        State::Closed => return,
        State::Opening => return lines.push(said("Connecting…".into(), false)),
        State::Failed(why) => return lines.push(said(why.clone(), true)),
        State::Open => {}
    }
    if let Some(gap) = seen.gaps.get(&Part::Schemas) {
        lines.push(said(format!("The schemas couldn't be read: {gap}"), true));
    } else if seen.schemas.is_empty() {
        lines.push(said(format!("No {}s", connection.kind.schema_noun()), false));
    }
    for schema in seen.schemas {
        let node = Node::Schema(id.clone(), schema.clone());
        let tables = seen.tables.get(schema);
        let wanted: Vec<&CatalogTable> = tables
            .map(|all| {
                all.iter()
                    .filter(|it| filter.trim().is_empty() || matches(&it.name, filter))
                    .collect()
            })
            .unwrap_or_default();
        // A filter that finds a table already read opens the tree to it.
        let is_open = open.contains(&node) || (!filter.trim().is_empty() && !wanted.is_empty());
        lines.push(Line {
            node,
            depth: depth + 1,
            words: schema.clone(),
            detail: tables.map(|it| it.len().to_string()).unwrap_or_default(),
            is_open: Some(is_open),
            is_problem: false,
        });
        if !is_open {
            continue;
        }
        let part = Part::Tables(schema.clone());
        let under = |words: String, is_problem: bool| Line {
            node: Node::Said(id.clone(), format!("{schema}\u{0}{words}")),
            depth: depth + 2,
            words,
            detail: String::new(),
            is_open: None,
            is_problem,
        };
        if let Some(gap) = seen.gaps.get(&part) {
            lines.push(under(format!("The tables couldn't be read: {gap}"), true));
        } else if seen.reading.contains(&part) {
            lines.push(under("Reading…".into(), false));
        } else if tables.is_some_and(Vec::is_empty) {
            lines.push(under("No tables".into(), false));
        }
        let observes = connection.kind.is_observability();
        for table in wanted {
            let node = Node::Table(id.clone(), schema.clone(), table.name.clone());
            let is_open = observes && open.contains(&node);
            let words = if connection.kind == Kind::Tempo {
                tag_title(&table.name).to_owned()
            } else {
                table.name.clone()
            };
            lines.push(Line {
                node,
                depth: depth + 2,
                words,
                detail: match (&table.detail, table.is_view) {
                    (Some(detail), _) => detail.clone(),
                    (None, true) => "view".into(),
                    (None, false) => String::new(),
                },
                is_open: observes.then_some(is_open),
                is_problem: false,
            });
            if is_open {
                values(lines, &id, &table.name, seen, depth + 3);
            }
        }
    }
}

/// A name's labels or values, as far as they were read.
fn values(lines: &mut Vec<Line>, id: &str, name: &str, seen: &Seen<'_>, depth: usize) {
    let said = |words: String, is_problem: bool| Line {
        node: Node::Said(id.to_owned(), format!("{name}\u{1}{words}")),
        depth,
        words,
        detail: String::new(),
        is_open: None,
        is_problem,
    };
    let part = Part::Values(name.to_owned());
    if let Some(gap) = seen.gaps.get(&part) {
        return lines.push(said(format!("Couldn't be read: {gap}"), true));
    }
    let Some(values) = seen.values.get(name) else {
        return lines.push(said("Reading…".into(), false));
    };
    if values.is_empty() {
        lines.push(said("None".into(), false));
    }
    for value in values.iter().take(VALUES_SHOWN) {
        lines.push(Line {
            node: Node::Value(id.to_owned(), name.to_owned(), value.clone()),
            depth,
            words: value.clone(),
            detail: String::new(),
            is_open: None,
            is_problem: false,
        });
    }
    if values.len() > VALUES_SHOWN {
        lines.push(said(format!("{} more", values.len() - VALUES_SHOWN), false));
    }
}

#[cfg(test)]
mod tests {
    use overterm_database::connection::Kind;

    use super::*;

    fn connection(id: &str, name: &str, group: &str, production: bool) -> Connection {
        let mut it = Connection::new(id, name, Kind::Postgres);
        it.group = group.into();
        it.is_production = production;
        it
    }

    #[test]
    fn ungrouped_come_first_then_each_group_where_it_first_stands() {
        let all = [
            connection("1", "a", "Work", false),
            connection("2", "b", "", false),
            connection("3", "c", "", true),
            connection("4", "d", " Work ", false),
        ];
        let made = sections(&all);
        let titles: Vec<_> = made.iter().map(|it| it.0.clone()).collect();
        assert_eq!(titles, [None, Some("Work".into()), Some(PRODUCTION.into())]);
        assert_eq!(made[1].1.len(), 2);
    }

    #[test]
    fn an_opened_connection_shows_its_schemas_and_tables() {
        let all = [connection("1", "Shop", "", false)];
        let state = State::Open;
        let schemas = vec!["public".to_owned()];
        let mut tables = HashMap::new();
        let table = |name: &str| CatalogTable {
            schema: "public".into(),
            name: name.into(),
            is_view: false,
            detail: None,
        };
        tables.insert("public".into(), vec![table("orders"), table("users")]);
        let (gaps, reading, values) = (HashMap::new(), HashSet::new(), HashMap::new());
        let seen = Seen {
            state: &state,
            schemas: &schemas,
            tables: &tables,
            gaps: &gaps,
            reading: &reading,
            values: &values,
        };
        let sessions = HashMap::from([("1".to_owned(), seen)]);
        let open = HashSet::from([
            Node::Connection("1".into()),
            Node::Schema("1".into(), "public".into()),
        ]);
        let words = |filter: &str| -> Vec<String> {
            lines(&all, &sessions, &HashMap::new(), &open, &HashSet::new(), filter)
                .into_iter()
                .map(|it| it.words)
                .collect()
        };
        assert_eq!(words(""), ["Shop", "public", "orders", "users"]);
        assert_eq!(words("ord"), ["Shop", "public", "orders"]);
        assert_eq!(words("nothing"), Vec::<String>::new());
    }

    #[test]
    fn a_folded_group_hides_its_connections() {
        let all = [connection("1", "a", "Work", false)];
        let folded = HashSet::from(["Work".to_owned()]);
        let made = lines(&all, &HashMap::new(), &HashMap::new(), &HashSet::new(), &folded, "");
        assert_eq!(made.len(), 1);
        assert_eq!(made[0].is_open, Some(false));
    }

    #[test]
    fn a_connections_saved_queries_are_under_it_and_found_by_name() {
        let all = [connection("1", "Shop", "", false), connection("2", "Cache", "", false)];
        let query = |id: &str, name: &str| SavedQuery {
            id: id.into(),
            connection: "1".into(),
            name: name.into(),
            text: "SELECT 1".into(),
            date: 0.0,
        };
        let saved =
            HashMap::from([("1".to_owned(), vec![query("a", "Late orders"), query("b", "Users")])]);
        let open = HashSet::from([Node::Connection("1".into()), Node::Saved("1".into())]);
        let words = |filter: &str| -> Vec<String> {
            lines(&all, &HashMap::new(), &saved, &open, &HashSet::new(), filter)
                .into_iter()
                .map(|it| it.words)
                .collect()
        };
        assert_eq!(words(""), ["Shop", "Saved Queries", "Late orders", "Users", "Cache"]);
        assert_eq!(words("late"), ["Shop", "Saved Queries", "Late orders"], "its query keeps it");
        assert_eq!(
            words("shop"),
            ["Shop", "Saved Queries", "Late orders", "Users"],
            "all: its name"
        );
    }
}

#[cfg(test)]
mod observed {
    use overterm_database::connection::Kind;

    use super::*;

    #[test]
    fn a_label_opens_to_its_values_and_a_tag_drops_its_scope() {
        let mut loki = Connection::new("1", "Logs", Kind::Loki);
        loki.host = "127.0.0.1".into();
        let state = State::Open;
        let schemas = vec!["labels".to_owned()];
        let table = |name: &str| CatalogTable {
            schema: "labels".into(),
            name: name.into(),
            is_view: false,
            detail: None,
        };
        let tables = HashMap::from([("labels".to_owned(), vec![table("app"), table("env")])]);
        let values = HashMap::from([("app".to_owned(), vec!["api".to_owned(), "web".to_owned()])]);
        let (gaps, reading) = (HashMap::new(), HashSet::new());
        let seen = Seen {
            state: &state,
            schemas: &schemas,
            tables: &tables,
            gaps: &gaps,
            reading: &reading,
            values: &values,
        };
        let sessions = HashMap::from([("1".to_owned(), seen)]);
        let open = HashSet::from([
            Node::Connection("1".into()),
            Node::Schema("1".into(), "labels".into()),
            Node::Table("1".into(), "labels".into(), "app".into()),
            Node::Table("1".into(), "labels".into(), "env".into()),
        ]);
        let all = [loki];
        let shown = lines(&all, &sessions, &HashMap::new(), &open, &HashSet::new(), "");
        let words: Vec<&str> = shown.iter().map(|it| it.words.as_str()).collect();
        assert_eq!(words, ["Logs", "labels", "app", "api", "web", "env", "Reading…"]);
        assert_eq!(shown[3].node, Node::Value("1".into(), "app".into(), "api".into()));
        assert_eq!(tag_title("resource.service.name"), "service.name");
        assert_eq!(tag_title("http.method"), "http.method");
    }
}
