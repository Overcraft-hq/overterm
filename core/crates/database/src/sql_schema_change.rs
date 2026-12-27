//! What a statement changes of the catalog the panel and completion read —
//! the schemas, a schema's tables, their columns and structures — so that
//! only that is dropped and read again after it ran. Read from
//! [`crate::sql::tokens`]: a keyword in a comment or a string is none.
//! Swift's `SQLSchemaChange`.

use std::collections::BTreeSet;

use crate::connection::Kind;
use crate::dialect::Engine;
use crate::sql::{self, Token};

/// One part of the catalog a statement touched. A `None` schema is the name
/// written unqualified.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    /// A table, view or sequence.
    Table { schema: Option<String>, name: String },
    /// Every table of a schema.
    Schema(Option<String>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SchemaChange {
    /// Nothing can be said of what changed: everything read is dropped.
    pub everything: bool,
    /// The list of schemas itself.
    pub schema_list: bool,
    pub targets: BTreeSet<Target>,
}

impl SchemaChange {
    pub fn none() -> SchemaChange {
        SchemaChange::default()
    }

    pub fn all() -> SchemaChange {
        SchemaChange { everything: true, ..SchemaChange::default() }
    }

    fn of_targets(targets: impl IntoIterator<Item = Target>) -> SchemaChange {
        SchemaChange { targets: targets.into_iter().collect(), ..SchemaChange::default() }
    }

    fn schemas() -> SchemaChange {
        SchemaChange { schema_list: true, ..SchemaChange::default() }
    }

    pub fn is_none(&self) -> bool {
        !self.everything && !self.schema_list && self.targets.is_empty()
    }

    pub fn form_union(&mut self, other: SchemaChange) {
        self.everything |= other.everything;
        self.schema_list |= other.schema_list;
        self.targets.extend(other.targets);
    }
}

/// What the statements change together.
pub fn of_all(statements: &[String], engine: Engine) -> SchemaChange {
    let mut change = SchemaChange::none();
    for statement in statements {
        change.form_union(of(statement, engine));
    }
    change
}

/// What the statement changes, in the engine's SQL.
pub fn of(statement: &str, engine: Engine) -> SchemaChange {
    Reader { tokens: sql::tokens(statement, sql::TOKEN_LIMIT), engine, at: 0 }.change()
}

/// The engine whose SQL `of` reads for a kind; `None` for the rest.
pub fn engine(kind: Kind) -> Option<Engine> {
    crate::parameters::dialect(kind).map(|it| it.engine)
}

/// Statements that change no catalog.
pub const LEAVES_CATALOG: &[&str] = &[
    "SELECT",
    "WITH",
    "SHOW",
    "DESCRIBE",
    "DESC",
    "EXPLAIN",
    "VALUES",
    "TABLE",
    "PRAGMA",
    "INSERT",
    "UPDATE",
    "DELETE",
    "MERGE",
    "UPSERT",
    "REPLACE",
    "SET",
    "RESET",
    "USE",
    "COMMIT",
    "END",
    "SAVEPOINT",
    "RELEASE",
    "START",
    "GRANT",
    "REVOKE",
    "LOCK",
    "UNLOCK",
    "ANALYZE",
    "ANALYSE",
    "VACUUM",
    "REINDEX",
    "CLUSTER",
    "CHECKPOINT",
    "OPTIMIZE",
    "LISTEN",
    "NOTIFY",
    "UNLISTEN",
    "PREPARE",
    "DEALLOCATE",
    "DISCARD",
    "FETCH",
    "MOVE",
    "CLOSE",
    "DECLARE",
    "LOAD",
    "INSTALL",
    "FORCE",
    "SYSTEM",
    "KILL",
    "CHECK",
    "FLUSH",
    "HANDLER",
    "HELP",
    "REFRESH",
    "SUMMARIZE",
    "EXPORT",
    "COPY",
    "PUT",
    "GET",
    "REMOVE",
    "LIST",
    "SECURITY",
    "XA",
    "CACHE",
    "PIVOT",
    "UNPIVOT",
    "FROM",
];

/// Words between CREATE (or DROP, ALTER) and what it makes.
pub const MODIFIERS: &[&str] = &[
    "OR",
    "REPLACE",
    "TEMP",
    "TEMPORARY",
    "UNLOGGED",
    "GLOBAL",
    "LOCAL",
    "EXTERNAL",
    "UNIQUE",
    "BITMAP",
    "MATERIALIZED",
    "RECURSIVE",
    "EDITIONABLE",
    "NONEDITIONABLE",
    "EDITIONING",
    "FORCE",
    "NOFORCE",
    "NO",
    "PRIVATE",
    "SHARED",
    "TRANSIENT",
    "VIRTUAL",
    "PERSISTENT",
    "FOREIGN",
    "LIVE",
    "WINDOW",
    "SNAPSHOT",
    "ONLINE",
    "OFFLINE",
    "IGNORE",
    "SQL",
    "SECURITY",
    "DEFINER",
    "INVOKER",
    "ALGORITHM",
    "UNDEFINED",
    "MERGE",
    "TEMPTABLE",
    "SECURE",
    "CONSTRAINT",
    "SHARDED",
    "DUPLICATED",
    "IMMUTABLE",
    "BLOCKCHAIN",
    "JSON",
    "RELATIONAL",
    "DUALITY",
    "PUBLIC",
];

/// What a CREATE, ALTER or DROP may name whose change no catalog read here shows.
pub const NOT_IN_CATALOG: &[&str] = &[
    "FUNCTION",
    "FUNCTIONS",
    "PROCEDURE",
    "ROLE",
    "GROUP",
    "POLICY",
    "RULE",
    "AGGREGATE",
    "OPERATOR",
    "PUBLICATION",
    "SUBSCRIPTION",
    "SERVER",
    "STATISTICS",
    "CAST",
    "COLLATION",
    "CONVERSION",
    "LANGUAGE",
    "EVENT",
    "MACRO",
    "SECRET",
    "PACKAGE",
    "SYNONYM",
    "QUOTA",
    "PROFILE",
    "SETTINGS",
    "ROW",
    "SESSION",
    "SYSTEM",
    "DEFAULT",
    "TABLESPACE",
    "DIRECTORY",
    "LIBRARY",
    "JAVA",
    "CONTEXT",
    "TRIGGER",
    "ACCESS",
    "TEXT",
    "TRANSFORM",
    "LOGFILE",
    "RESOURCE",
    "SPATIAL",
    "NAMED",
    "MASKING",
    "AUDIT",
    "OUTLINE",
    "DIMENSION",
    "EDITION",
    "FLASHBACK",
    "LOCKDOWN",
    "PLUGGABLE",
    "MODEL",
    "SAMPLE",
    "WORKLOAD",
    "CAPABILITY",
    "RESTORE",
    "CATALOG",
    "REPLICATION",
];

struct Reader {
    tokens: Vec<Token>,
    engine: Engine,
    at: usize,
}

fn table(parts: &[String]) -> Target {
    Target::Table { schema: schema_of(parts), name: parts[parts.len() - 1].clone() }
}

fn schema_of(parts: &[String]) -> Option<String> {
    (parts.len() > 1).then(|| parts[parts.len() - 2].clone())
}

fn tables(found: &[Vec<String>]) -> SchemaChange {
    if found.is_empty() {
        SchemaChange::all()
    } else {
        SchemaChange::of_targets(found.iter().map(|it| table(it)))
    }
}

impl Reader {
    fn keyword(&self) -> Option<String> {
        self.tokens.get(self.at).and_then(Token::keyword)
    }

    fn is(&self, word: &str) -> bool {
        self.keyword().as_deref() == Some(word)
    }

    fn next(&mut self) {
        self.at += 1;
    }

    fn skip(&mut self, word: &str) -> bool {
        if !self.is(word) {
            return false;
        }
        self.next();
        true
    }

    fn skip_if_exists(&mut self) {
        if self.is("IF") {
            self.next();
            self.skip("NOT");
            self.skip("EXISTS");
        }
    }

    fn symbol(&self, c: char) -> bool {
        self.tokens.get(self.at) == Some(&Token::Symbol(c))
    }

    /// A dotted name as its parts; `None` where no name stands.
    fn name(&mut self) -> Option<Vec<String>> {
        let mut parts: Vec<String> = Vec::new();
        while let Some(token) = self.tokens.get(self.at) {
            let Some(part) = token.name() else { break };
            if self.engine == Engine::Bigquery && matches!(token, Token::Quoted(_)) {
                parts.extend(part.split('.').filter(|it| !it.is_empty()).map(String::from));
            } else {
                parts.push(part.to_string());
            }
            self.next();
            if !self.symbol('.') {
                break;
            }
            self.next();
        }
        (!parts.is_empty()).then_some(parts)
    }

    fn names(&mut self) -> Vec<Vec<String>> {
        let mut found = Vec::new();
        while let Some(one) = self.name() {
            found.push(one);
            if !self.symbol(',') {
                break;
            }
            self.next();
        }
        found
    }

    /// Where a word stands after here, outside parentheses.
    fn find(&self, word: &str, from: usize) -> Option<usize> {
        let mut depth = 0i64;
        for (index, token) in self.tokens.iter().enumerate().skip(from) {
            match token {
                Token::Symbol('(') => depth += 1,
                Token::Symbol(')') => depth -= 1,
                token => {
                    if depth == 0 && token.keyword().as_deref() == Some(word) {
                        return Some(index);
                    }
                }
            }
        }
        None
    }

    fn skip_modifiers(&mut self) {
        while self.keyword().is_some_and(|it| MODIFIERS.contains(&it.as_str())) {
            self.next();
        }
    }

    fn change(&mut self) -> SchemaChange {
        let Some(verb) = self.keyword() else { return SchemaChange::none() };
        self.next();
        match verb.as_str() {
            "CREATE" | "ALTER" | "DROP" | "UNDROP" => {
                self.skip_modifiers();
                if verb == "ALTER" && (self.is("SESSION") || self.is("SYSTEM")) {
                    return SchemaChange::none();
                }
                self.object(&verb)
            }
            "TRUNCATE" => {
                self.skip("TABLE");
                self.skip_if_exists();
                self.skip("ONLY");
                let found = self.names();
                tables(&found)
            }
            "RENAME" => {
                if self.is("DATABASE") || self.is("SCHEMA") {
                    self.next();
                    let names = self.renamed();
                    return schemas_named(&names);
                }
                self.skip("TABLE");
                self.skip("TABLES");
                self.skip("DICTIONARY");
                let pairs = self.renamed();
                tables(&pairs)
            }
            "EXCHANGE" => {
                self.next();
                let mut found = Vec::new();
                while let Some(one) = self.name() {
                    found.push(one);
                    if !self.is("AND") {
                        break;
                    }
                    self.next();
                }
                tables(&found)
            }
            "COMMENT" => {
                if !self.skip("ON") {
                    return SchemaChange::none();
                }
                self.comment()
            }
            "ATTACH" | "DETACH" => {
                if self.engine == Engine::Clickhouse {
                    return self.object(&verb);
                }
                SchemaChange::schemas()
            }
            "FLASHBACK" => {
                if self.engine != Engine::Oracle || !self.skip("TABLE") {
                    return SchemaChange::none();
                }
                let found = self.names();
                tables(&found)
            }
            "PURGE" => SchemaChange::none(),
            "IMPORT" => SchemaChange::all(),
            "SELECT" => self.select_into(),
            "COPY" => {
                let database = self.tokens.get(self.at + 1).and_then(Token::keyword).as_deref()
                    == Some("DATABASE");
                if self.engine == Engine::Duckdb && self.is("FROM") && database {
                    SchemaChange::all()
                } else {
                    SchemaChange::none()
                }
            }
            "BEGIN" | "DECLARE" => {
                if self.engine == Engine::Oracle {
                    SchemaChange::all()
                } else {
                    SchemaChange::none()
                }
            }
            "DO" | "CALL" | "EXEC" | "EXECUTE" => SchemaChange::all(),
            "ROLLBACK" | "ABORT" => {
                if matches!(
                    self.engine,
                    Engine::Postgres | Engine::Redshift | Engine::Sqlite | Engine::Duckdb
                ) {
                    SchemaChange::all()
                } else {
                    SchemaChange::none()
                }
            }
            other => {
                if LEAVES_CATALOG.contains(&other) {
                    SchemaChange::none()
                } else {
                    SchemaChange::all()
                }
            }
        }
    }

    /// `a TO b, c TO d` — both sides of each.
    fn renamed(&mut self) -> Vec<Vec<String>> {
        let mut found = Vec::new();
        while let Some(from) = self.name() {
            found.push(from);
            if self.is("TO") || self.is("AS") {
                self.next();
                if let Some(to) = self.name() {
                    found.push(to);
                }
            }
            if !self.symbol(',') {
                break;
            }
            self.next();
        }
        found
    }

    fn object(&mut self, verb: &str) -> SchemaChange {
        let Some(object) = self.keyword() else { return SchemaChange::all() };
        self.next();
        match object.as_str() {
            "TABLE" | "VIEW" | "SEQUENCE" | "DICTIONARY" | "TABLES" => {
                self.skip_if_exists();
                self.skip("ONLY");
                let found = if verb == "DROP" || verb == "DETACH" {
                    self.names()
                } else {
                    self.name().map(|it| vec![it]).unwrap_or_default()
                };
                if found.is_empty() {
                    return SchemaChange::all();
                }
                let mut change = tables(&found);
                if verb == "ALTER"
                    && let Some(rename) = self.find("RENAME", self.at)
                {
                    self.at = rename + 1;
                    let named = self.skip("TO") || self.skip("AS");
                    let what = self.keyword().unwrap_or_default();
                    if (named || !["COLUMN", "CONSTRAINT", "INDEX", "KEY"].contains(&what.as_str()))
                        && let Some(mut to) = self.name()
                        && (named || !self.is("TO"))
                    {
                        if to.len() == 1
                            && let Some(schema) = schema_of(&found[0])
                        {
                            to.insert(0, schema);
                        }
                        change.targets.insert(table(&to));
                    }
                }
                if verb == "ALTER"
                    && let Some(set) = self.find("SET", self.at)
                    && set + 2 < self.tokens.len()
                    && self.tokens[set + 1].keyword().as_deref() == Some("SCHEMA")
                    && let Some(schema) = self.tokens[set + 2].name()
                {
                    change.targets.insert(Target::Schema(Some(schema.to_string())));
                }
                change
            }
            "INDEX" | "KEY" => {
                self.skip("CONCURRENTLY");
                self.skip_if_exists();
                if verb == "CREATE" {
                    let Some(on) = self.find("ON", self.at) else { return SchemaChange::all() };
                    self.at = on + 1;
                    self.skip("ONLY");
                    let Some(named) = self.name() else { return SchemaChange::all() };
                    return SchemaChange::of_targets([table(&named)]);
                }
                let indexes = self.names();
                if self.is("ON") {
                    self.next();
                    if let Some(named) = self.name() {
                        return SchemaChange::of_targets([table(&named)]);
                    }
                }
                if indexes.is_empty() {
                    return SchemaChange::all();
                }
                SchemaChange::of_targets(indexes.iter().map(|it| Target::Schema(schema_of(it))))
            }
            "SCHEMA" | "DATABASE" | "NAMESPACE" => {
                if object == "DATABASE"
                    && matches!(self.engine, Engine::Postgres | Engine::Redshift | Engine::Oracle)
                {
                    return SchemaChange::none();
                }
                self.skip_if_exists();
                let Some(named) = self.name() else { return SchemaChange::schemas() };
                SchemaChange {
                    schema_list: true,
                    targets: [Target::Schema(named.last().cloned())].into_iter().collect(),
                    everything: false,
                }
            }
            "USER" => {
                if self.engine == Engine::Oracle {
                    SchemaChange::schemas()
                } else {
                    SchemaChange::none()
                }
            }
            "TYPE" | "DOMAIN" | "ENUM" => {
                self.skip_if_exists();
                let schema = self.name().and_then(|it| schema_of(&it));
                SchemaChange::of_targets([Target::Schema(schema)])
            }
            other => {
                if NOT_IN_CATALOG.contains(&other) {
                    SchemaChange::none()
                } else {
                    SchemaChange::all()
                }
            }
        }
    }

    fn comment(&mut self) -> SchemaChange {
        self.skip_modifiers();
        let Some(object) = self.keyword() else { return SchemaChange::none() };
        self.next();
        match object.as_str() {
            "TABLE" | "VIEW" | "SEQUENCE" => self
                .name()
                .map_or_else(SchemaChange::all, |it| SchemaChange::of_targets([table(&it)])),
            "COLUMN" => match self.name() {
                Some(parts) if parts.len() > 1 => {
                    SchemaChange::of_targets([table(&parts[..parts.len() - 1])])
                }
                _ => SchemaChange::all(),
            },
            "SCHEMA" => self.name().map_or_else(SchemaChange::all, |it| {
                SchemaChange::of_targets([Target::Schema(it.last().cloned())])
            }),
            _ => SchemaChange::none(),
        }
    }

    fn select_into(&mut self) -> SchemaChange {
        if !matches!(self.engine, Engine::Postgres | Engine::Redshift) {
            return SchemaChange::none();
        }
        let Some(into) = self.find("INTO", self.at) else { return SchemaChange::none() };
        self.at = into + 1;
        while self
            .keyword()
            .is_some_and(|it| ["TEMP", "TEMPORARY", "UNLOGGED", "TABLE"].contains(&it.as_str()))
        {
            self.next();
        }
        match self.name() {
            Some(named) => SchemaChange::of_targets([table(&named)]),
            None => SchemaChange::all(),
        }
    }
}

fn schemas_named(names: &[Vec<String>]) -> SchemaChange {
    SchemaChange {
        schema_list: true,
        targets: names
            .iter()
            .filter_map(|it| it.last())
            .map(|it| Target::Schema(Some(it.clone())))
            .collect(),
        everything: false,
    }
}
