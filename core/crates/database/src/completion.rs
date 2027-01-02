//! What completion offers in a console: tables after FROM, a table's columns
//! after `alias.`, and elsewhere the columns of the statement's tables, the
//! keywords and the tables — from the connection's catalog. Swift's
//! `SQLCompletion`.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::connection::{Connection, Kind};
use crate::sql::{self, CompletionContext};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CandidateKind {
    Table,
    View,
    Column,
    Schema,
    Keyword,
}

impl CandidateKind {
    pub fn name(self) -> &'static str {
        match self {
            CandidateKind::Table => "table",
            CandidateKind::View => "view",
            CandidateKind::Column => "column",
            CandidateKind::Schema => "schema",
            CandidateKind::Keyword => "keyword",
        }
    }
}

/// One thing offered: what the list shows, what is typed, and beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub label: String,
    pub insert: String,
    pub kind: CandidateKind,
    pub detail: String,
}

impl Candidate {
    pub fn new(
        label: impl Into<String>,
        insert: impl Into<String>,
        kind: CandidateKind,
        detail: impl Into<String>,
    ) -> Candidate {
        Candidate { label: label.into(), insert: insert.into(), kind, detail: detail.into() }
    }
}

/// A table or a view in the catalog.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CatalogTable {
    pub schema: String,
    pub name: String,
    pub is_view: bool,
    /// What the tree says beside it: an index's documents, an alias's index.
    pub detail: Option<String>,
}

/// A column of a table in the catalog.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CatalogColumn {
    pub table: String,
    pub name: String,
    pub kind: String,
    pub nullable: bool,
}

/// The catalog as far as it is read: tables by schema, columns by schema.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    pub schemas: Vec<String>,
    pub default_schema: Option<String>,
    pub tables: BTreeMap<String, Vec<CatalogTable>>,
    pub columns: BTreeMap<String, Vec<CatalogColumn>>,
}

/// Foundation's case-insensitive equality, as near as lower case comes.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Catalog {
    /// A table's columns: in its schema, else the default schema's, else the
    /// first schema that has the table.
    pub fn columns_of(&self, table: &str, schema: Option<&str>) -> Vec<&CatalogColumn> {
        let schemas: Vec<&str> = match schema {
            Some(schema) => vec![schema],
            None => self
                .default_schema
                .iter()
                .map(String::as_str)
                .chain(self.schemas.iter().map(String::as_str))
                .collect(),
        };
        for schema in schemas {
            let found: Vec<&CatalogColumn> = self
                .columns
                .get(schema)
                .map(|it| it.iter().filter(|column| same(&column.table, table)).collect())
                .unwrap_or_default();
            if !found.is_empty() {
                return found;
            }
        }
        Vec::new()
    }
}

/// The schemas whose columns (or tables) it needs and hasn't read — read,
/// then asked again.
pub fn missing(
    context: &CompletionContext,
    statement: &str,
    catalog: &Catalog,
) -> BTreeSet<String> {
    let mut wanted = BTreeSet::new();
    match context {
        CompletionContext::Table { schema, .. } => {
            if let Some(schema) = schema.as_ref().or(catalog.default_schema.as_ref())
                && !catalog.tables.contains_key(schema)
            {
                wanted.insert(schema.clone());
            }
        }
        _ => {
            for table in sql::tables(statement) {
                if let Some(schema) = table.schema.as_ref().or(catalog.default_schema.as_ref())
                    && !catalog.columns.contains_key(schema)
                {
                    wanted.insert(schema.clone());
                }
            }
            if let CompletionContext::QualifiedColumn { .. } = context
                && let Some(schema) = &catalog.default_schema
                && !catalog.columns.contains_key(schema)
            {
                wanted.insert(schema.clone());
            }
        }
    }
    wanted
}

/// What to offer for the caret's context in `statement`.
pub fn candidates(
    context: &CompletionContext,
    statement: &str,
    catalog: &Catalog,
) -> Vec<Candidate> {
    match context {
        CompletionContext::Table { schema, prefix } => {
            let mut found =
                tables_in(schema.as_deref().or(catalog.default_schema.as_deref()), catalog);
            if schema.is_none() {
                found.extend(
                    catalog
                        .schemas
                        .iter()
                        .map(|it| Candidate::new(it, it, CandidateKind::Schema, "schema")),
                );
            }
            filter(found, prefix)
        }
        CompletionContext::QualifiedColumn { table: qualifier, prefix } => {
            let named = sql::tables(statement);
            // An alias, else a table's own name, else a schema (its tables).
            let table = named
                .iter()
                .find(|it| it.alias.as_deref().is_some_and(|alias| same(alias, qualifier)))
                .or_else(|| named.iter().find(|it| same(&it.name, qualifier)));
            if let Some(table) = table {
                return filter(columns_of(&table.name, table.schema.as_deref(), catalog), prefix);
            }
            let direct = columns_of(qualifier, None, catalog);
            if !direct.is_empty() {
                return filter(direct, prefix);
            }
            if catalog.schemas.iter().any(|it| same(it, qualifier)) {
                return filter(tables_in(Some(qualifier), catalog), prefix);
            }
            Vec::new()
        }
        CompletionContext::Any { prefix } => {
            if prefix.is_empty() {
                return Vec::new();
            }
            let mut found = Vec::new();
            for table in sql::tables(statement) {
                found.extend(columns_of(&table.name, table.schema.as_deref(), catalog));
            }
            // Keywords in the case being typed.
            let lower = prefix.chars().next().is_some_and(char::is_lowercase);
            found.extend(sql::KEYWORDS.iter().map(|it| {
                let word = if lower { it.to_lowercase() } else { (*it).to_string() };
                Candidate::new(word.clone(), word, CandidateKind::Keyword, "")
            }));
            found.extend(tables_in(catalog.default_schema.as_deref(), catalog));
            let mut seen = HashSet::new();
            filter(found, prefix)
                .into_iter()
                .filter(|it| seen.insert(format!("{}|{}", it.kind.name(), it.label.to_lowercase())))
                .collect()
        }
    }
}

fn tables_in(schema: Option<&str>, catalog: &Catalog) -> Vec<Candidate> {
    let Some(schema) = schema else { return Vec::new() };
    catalog
        .tables
        .get(schema)
        .map(|tables| {
            tables
                .iter()
                .map(|it| {
                    Candidate::new(
                        &it.name,
                        &it.name,
                        if it.is_view { CandidateKind::View } else { CandidateKind::Table },
                        schema,
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn columns_of(table: &str, schema: Option<&str>, catalog: &Catalog) -> Vec<Candidate> {
    catalog
        .columns_of(table, schema)
        .into_iter()
        .map(|it| {
            Candidate::new(
                &it.name,
                &it.name,
                CandidateKind::Column,
                format!("{table} · {}", it.kind),
            )
        })
        .collect()
}

/// Those that start with the prefix first, then those that hold it; an exact
/// word already typed isn't offered back.
pub fn filter(candidates: Vec<Candidate>, prefix: &str) -> Vec<Candidate> {
    if prefix.is_empty() {
        return candidates;
    }
    let lower = prefix.to_lowercase();
    let starts = |it: &Candidate| it.label.to_lowercase().starts_with(&lower);
    let (first, rest): (Vec<Candidate>, Vec<Candidate>) =
        candidates.into_iter().partition(|it| starts(it));
    let holds = rest.into_iter().filter(|it| it.label.to_lowercase().contains(&lower));
    first.into_iter().chain(holds).filter(|it| it.label != prefix).collect()
}

/// The schema a connection starts on: its kind's own, its database, else the
/// first — Swift's `DatabaseSession.startingSchema` but Redis's, whose console
/// completes none of it.
pub fn starting_schema(connection: &Connection, schemas: &[String]) -> Option<String> {
    if let Some(preferred) = connection.kind.default_schema()
        && schemas.iter().any(|it| it == preferred)
    {
        return Some(preferred.to_owned());
    }
    if !connection.database.is_empty() && schemas.contains(&connection.database) {
        return Some(connection.database.clone());
    }
    if connection.kind == Kind::Sqlite {
        return Some("main".to_owned());
    }
    schemas.first().cloned()
}
