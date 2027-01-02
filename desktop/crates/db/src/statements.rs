//! What the page writes for the person, and what it asks before running
//! (Swift's `DatabaseRowMenus.rows`/`select`/`qualified`, and
//! `SQLConsole.destructiveQuestion`/`namedQuestion`). Pure.

use overterm_database::completion::CatalogTable;
use overterm_database::connection::{Connection, Kind};
use overterm_database::console::{self, influx};
use overterm_database::dialect::{Dialect, Engine};
use overterm_database::{console::kind as kinds, sql};

/// A name quoted only where it has to be.
pub fn quote(name: &str, connection: &Connection) -> String {
    let mut chars = name.chars();
    let plain = chars.next().is_some_and(|c| c == '_' || c.is_ascii_lowercase())
        && chars.all(|c| c == '_' || c.is_ascii_lowercase() || c.is_ascii_digit());
    if plain {
        return name.to_owned();
    }
    let engine = match connection.kind {
        Kind::Mysql | Kind::Mariadb => Engine::Mysql,
        Kind::Clickhouse => Engine::Clickhouse,
        _ => Engine::Postgres,
    };
    Dialect::new(engine).identifier(name)
}

/// A table as a statement names it on the connection.
pub fn qualified(table: &CatalogTable, connection: &Connection) -> String {
    match connection.kind {
        Kind::Elasticsearch | Kind::Opensearch => table.name.clone(),
        Kind::Sqlite => quote(&table.name, connection),
        Kind::Bigquery => Dialect::new(Engine::Bigquery)
            .identifier(&format!("{}.{}.{}", connection.project, table.schema, table.name)),
        _ => format!("{}.{}", quote(&table.schema, connection), quote(&table.name, connection)),
    }
}

/// What a kind with a console language of its own reads a table's rows with.
fn browse(connection: &Connection, table: &CatalogTable, limit: usize) -> Option<String> {
    Some(match connection.kind {
        Kind::Dynamodb => console::dynamo::browse(&table.name),
        Kind::Influxdb => {
            influx::browse(table, influx::Version::from_raw(&connection.location), limit)
        }
        Kind::Neo4j => console::cypher::browse(table, &connection.database, limit),
        Kind::Rabbitmq => console::rabbit::browse(table, limit),
        Kind::Oracle => console::oracle::browse(table, limit),
        Kind::Kafka => console::kafka::browse(table, limit),
        Kind::KafkaConnect => return console::connect::browse(table),
        Kind::Ksqldb => return console::ksql::browse(table, limit),
        _ => return None,
    })
}

/// The statement a table's rows are shown with.
pub fn select(table: &CatalogTable, limit: usize, connection: &Connection) -> String {
    if connection.kind.is_mongo() {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        return console::mongo::find(&table.name, &table.schema, limit);
    }
    if connection.kind.is_search() {
        return format!(
            "GET /{}/_search\n{{\n  \"size\": {limit},\n  \"seq_no_primary_term\": true\n}}",
            table.name
        );
    }
    browse(connection, table, limit)
        .unwrap_or_else(|| format!("SELECT * FROM {} LIMIT {limit};", qualified(table, connection)))
}

/// What a table's row runs, where it has rows to show (Swift's `rows(of:)`).
pub fn rows(table: &CatalogTable, connection: &Connection) -> Option<String> {
    match connection.kind {
        Kind::Ksqldb => console::ksql::browse(table, 100),
        Kind::KafkaConnect => (table.schema == console::connect::CONNECTORS_SCHEMA)
            .then(|| console::connect::browse(table))
            .flatten(),
        // A metric's click graphs it (Swift's `ObservabilityTree`).
        Kind::Prometheus => Some(table.name.clone()),
        kind if kind.is_redis() || kind.is_observability() || kind.is_storage() => None,
        _ => Some(select(table, 100, connection)),
    }
}

/// `user@host:port/database`, or a file, a project (Swift's `summary`).
pub fn summary(connection: &Connection) -> String {
    match connection.kind {
        Kind::Sqlite => connection.file_path.clone(),
        Kind::Duckdb if crate::form::is_in_memory(&connection.file_path) => "In memory".into(),
        Kind::Duckdb => connection.file_path.clone(),
        Kind::Bigquery | Kind::Gcs if connection.project.is_empty() => "No project".into(),
        Kind::Bigquery | Kind::Gcs => connection.project.clone(),
        _ => {
            let user = if connection.user.is_empty() {
                String::new()
            } else {
                format!("{}@", connection.user)
            };
            let port = connection.port.map(|it| format!(":{it}")).unwrap_or_default();
            let database = if connection.database.is_empty() {
                String::new()
            } else {
                format!("/{}", connection.database)
            };
            format!("{user}{}{port}{database}", connection.host)
        }
    }
}

/// What a run asks first, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub scope: String,
    pub lines: Vec<String>,
    /// What has to be typed, to the letter.
    pub typed: Option<String>,
    /// Said in red: production.
    pub is_grave: bool,
}

/// Whether a statement is asked about before it runs on `connection`, and
/// the question: a name typed for what Kafka or Connect names (a topic
/// deleted), a destroying statement asked — on production always, with the
/// connection's name typed —, else nothing. A read-only connection refuses
/// a write anyway, and isn't asked.
pub fn question(statement: &str, connection: &Connection, confirm: bool) -> Option<Question> {
    if connection.read_only {
        return None;
    }
    let kind = connection.kind;
    let title = format!("Run this on “{}”?", connection.name);
    let scope = format!("{} · {}", kind.title(), summary(connection));
    let why = kinds::danger(kind, statement);
    let mut asked = if let Some(name) = kinds::typed_name(kind, statement) {
        let mut lines = vec![statement.trim().to_owned()];
        lines.extend(why.clone());
        lines.push(format!("Type “{name}” to run it."));
        Question { title, scope, lines, typed: Some(name), is_grave: true }
    } else {
        let why = why?;
        if !connection.is_production && !confirm {
            return None;
        }
        Question {
            title,
            scope,
            lines: vec![statement.trim().to_owned(), why],
            typed: None,
            is_grave: false,
        }
    };
    if connection.is_production {
        asked.is_grave = true;
        asked.scope = format!("Production · {}", asked.scope);
        if asked.typed.is_none() {
            asked.typed = Some(connection.name.clone());
            asked
                .lines
                .push(format!("“{}” is production: type its name to go on.", connection.name));
        }
    }
    Some(asked)
}

/// What a counted write asks (Swift's `SQLRowCount.question`, guarded as
/// `DatabaseProduction.guarded`): how many rows it changes, the statement,
/// why it destroys; on production its name typed. The second: whether the
/// yes destroys — a count of none that destroys nothing doesn't.
pub fn count_question(
    statement: &str,
    outcome: &overterm_database::row_count::Outcome,
    connection: &Connection,
) -> (Question, bool) {
    use overterm_database::row_count::{Outcome, sentence};
    let why = kinds::danger(connection.kind, statement);
    let destroys = match outcome {
        Outcome::Counted { rows, .. } => *rows > 0 || why.is_some(),
        Outcome::NotCounted(_) => true,
    };
    let mut lines = vec![sentence(outcome, &connection.name), statement.trim().to_owned()];
    lines.extend(why);
    let mut asked = Question {
        title: format!("Run this on “{}”?", connection.name),
        scope: format!("{} · {}", connection.kind.title(), summary(connection)),
        lines,
        typed: None,
        is_grave: false,
    };
    if connection.is_production {
        asked.is_grave = true;
        asked.scope = format!("Production · {}", asked.scope);
        asked.typed = Some(connection.name.clone());
        asked.lines.push(format!("“{}” is production: type its name to go on.", connection.name));
    }
    (asked, destroys)
}

/// The statements a run sends: the selection's, else the one at the caret.
pub fn to_run(kind: Kind, text: &str, selected: std::ops::Range<usize>) -> Vec<String> {
    let text_of = |range: std::ops::Range<usize>| text.get(range).unwrap_or_default().to_owned();
    if !selected.is_empty() {
        let picked = text_of(selected.clone());
        return kinds::statements(kind, &picked)
            .into_iter()
            .map(|range| sql::substring(&picked, &range))
            .filter(|it| !it.trim().is_empty())
            .collect();
    }
    kinds::statement_at(kind, selected.start, text)
        .map(|range| sql::substring(text, &range))
        .filter(|it| !it.trim().is_empty())
        .into_iter()
        .collect()
}

/// Every statement of the text, in order.
pub fn all(kind: Kind, text: &str) -> Vec<String> {
    kinds::statements(kind, text)
        .into_iter()
        .map(|range| sql::substring(text, &range))
        .filter(|it| !it.trim().is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(schema: &str, name: &str) -> CatalogTable {
        CatalogTable { schema: schema.into(), name: name.into(), is_view: false, detail: None }
    }

    #[test]
    fn a_tables_rows_are_selected_as_its_engine_names_it() {
        let postgres = Connection::new("1", "Shop", Kind::Postgres);
        assert_eq!(
            select(&table("public", "orders"), 100, &postgres),
            "SELECT * FROM public.orders LIMIT 100;"
        );
        assert_eq!(
            select(&table("public", "Order Lines"), 5, &postgres),
            "SELECT * FROM public.\"Order Lines\" LIMIT 5;"
        );
        let mysql = Connection::new("2", "Shop", Kind::Mysql);
        assert_eq!(
            select(&table("shop", "Users"), 1, &mysql),
            "SELECT * FROM shop.`Users` LIMIT 1;"
        );
        let sqlite = Connection::new("3", "Local", Kind::Sqlite);
        assert_eq!(select(&table("main", "t"), 9, &sqlite), "SELECT * FROM t LIMIT 9;");
        let redis = Connection::new("4", "Cache", Kind::Redis);
        assert_eq!(rows(&table("0", "k"), &redis), None);
    }

    #[test]
    fn a_destroying_statement_is_asked_and_production_types_its_name() {
        let mut shop = Connection::new("1", "Shop", Kind::Postgres);
        shop.host = "db".into();
        assert_eq!(question("SELECT 1", &shop, true), None);
        let asked = question("DELETE FROM orders", &shop, true).unwrap();
        assert_eq!(asked.title, "Run this on “Shop”?");
        assert_eq!(asked.scope, "PostgreSQL · db:5432");
        assert_eq!(asked.lines[1], "It has no WHERE: every row of the table is deleted.");
        assert_eq!(asked.typed, None);
        assert_eq!(question("DELETE FROM orders", &shop, false), None, "Settings say no");
        shop.is_production = true;
        let asked = question("DROP TABLE orders", &shop, false).unwrap();
        assert_eq!(asked.typed.as_deref(), Some("Shop"));
        assert!(asked.is_grave);
        shop.read_only = true;
        assert_eq!(question("DROP TABLE orders", &shop, true), None, "refused anyway");
    }

    #[test]
    fn a_run_is_the_selection_else_the_statement_at_the_caret() {
        let text = "SELECT 1;\nSELECT 2;\n";
        assert_eq!(to_run(Kind::Postgres, text, 12..12), ["SELECT 2"]);
        assert_eq!(to_run(Kind::Postgres, text, 0..text.len()), ["SELECT 1", "SELECT 2"]);
        assert_eq!(all(Kind::Postgres, text).len(), 2);
    }
    #[test]
    fn a_counted_write_says_its_rows_and_production_types_its_name() {
        use overterm_database::row_count::Outcome;
        let mut shop = Connection::new("1", "Shop", Kind::Postgres);
        shop.host = "db".into();
        let counted = Outcome::Counted {
            rows: 0,
            table: "public.users".into(),
            deletes: false,
            cascades: Vec::new(),
        };
        let (asked, destroys) =
            count_question("UPDATE users SET a = 1 WHERE id = 9", &counted, &shop);
        assert_eq!(asked.lines[0], "This changes 0 rows of public.users on “Shop”.");
        assert!(!destroys, "none changed, nothing destroyed");
        let none = Outcome::NotCounted("it starts with WITH".into());
        let (asked, destroys) = count_question("WITH x AS (SELECT 1) DELETE FROM t", &none, &shop);
        assert!(destroys);
        assert_eq!(asked.typed, None);
        shop.is_production = true;
        let (asked, _) = count_question("DELETE FROM t", &none, &shop);
        assert_eq!(asked.typed.as_deref(), Some("Shop"));
        assert!(asked.lines.iter().any(|it| it.contains("no WHERE")), "{:?}", asked.lines);
    }
}
