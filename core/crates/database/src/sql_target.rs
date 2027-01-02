//! F12 in a console: the table a name in a statement stands for — written
//! out, qualified, quoted, or an alias — among the tables a connection has
//! read, its names compared as the engine compares them. A column goes to
//! its table only where the statement leaves no doubt which that is.
//! Swift's `SQLTarget`.

use std::collections::BTreeSet;
use std::ops::Range;

use crate::completion::{Catalog, CatalogTable};
use crate::dialect::{Dialect, Engine};
use crate::scanner::{self, Kind, Token};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The table — or, of one name in several schemas, each, the default schema's first.
    Tables(Vec<CatalogTable>),
    /// Not known until this schema is read.
    Read(String),
    /// There is none, or no telling: why, for the person.
    Nothing(String),
}

fn nothing(why: impl Into<String>) -> Answer {
    Answer::Nothing(why.into())
}

/// What the name at `offset` (UTF-16) stands for.
pub fn find(offset: usize, statement: &str, dialect: Dialect, catalog: &Catalog) -> Answer {
    let Ok(all) = scanner::tokens(statement, dialect) else {
        return nothing("This statement can't be read for its names.");
    };
    Target::new(all.into_iter().filter(|it| !it.is_comment()).collect(), dialect, catalog)
        .answer(offset)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Name {
    text: String,
    quoted: bool,
}

/// `schema.table`, or `alias.column`: names with dots between them.
#[derive(Clone, Debug)]
struct Chain {
    parts: Vec<Name>,
    tokens: Range<usize>,
}

#[derive(Clone, Debug)]
struct Source {
    /// `None`: a subquery, or a function's rows.
    chain: Option<Chain>,
    alias: Option<Name>,
    alias_token: Option<usize>,
    scope: Vec<usize>,
}

/// Words that end a FROM list or stand where an alias would.
pub const RESERVED: [&str; 81] = [
    "SELECT",
    "FROM",
    "WHERE",
    "GROUP",
    "ORDER",
    "BY",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "FETCH",
    "FOR",
    "UNION",
    "INTERSECT",
    "EXCEPT",
    "MINUS",
    "JOIN",
    "INNER",
    "LEFT",
    "RIGHT",
    "FULL",
    "CROSS",
    "OUTER",
    "NATURAL",
    "ON",
    "USING",
    "AS",
    "SET",
    "VALUES",
    "RETURNING",
    "WITH",
    "AND",
    "OR",
    "NOT",
    "IN",
    "IS",
    "NULL",
    "LIKE",
    "BETWEEN",
    "CASE",
    "WHEN",
    "THEN",
    "ELSE",
    "END",
    "EXISTS",
    "DISTINCT",
    "ALL",
    "INTO",
    "UPDATE",
    "DELETE",
    "INSERT",
    "CREATE",
    "ALTER",
    "DROP",
    "TABLE",
    "WINDOW",
    "QUALIFY",
    "SAMPLE",
    "FINAL",
    "PREWHERE",
    "TABLESAMPLE",
    "LATERAL",
    "ASOF",
    "ANY",
    "ASC",
    "DESC",
    "DEFAULT",
    "CASCADE",
    "RESTRICT",
    "ADD",
    "REFERENCES",
    "INDEXED",
    "FORCE",
    "IGNORE",
    "USE",
    "START",
    "CONNECT",
    "PIVOT",
    "UNPIVOT",
    "SETTINGS",
    "FORMAT",
    "ARRAY",
];

fn reserved(word: &str) -> bool {
    RESERVED.contains(&word)
}

struct Target<'a> {
    tokens: Vec<Token>,
    dialect: Dialect,
    catalog: &'a Catalog,
    scopes: Vec<Vec<usize>>,
    sources: Vec<Source>,
    ctes: Vec<Name>,
    cte_tokens: BTreeSet<usize>,
}

/// Whether a name written in the statement is one of the catalog's.
fn is_known(written: &Name, known: &str, dialect: Dialect) -> bool {
    match dialect.engine {
        Engine::Postgres => {
            if written.quoted {
                written.text == known
            } else {
                written.text.to_lowercase() == known
            }
        }
        Engine::Oracle => {
            if written.quoted {
                written.text == known
            } else {
                written.text.to_uppercase() == known
            }
        }
        Engine::Clickhouse | Engine::Bigquery => written.text == known,
        Engine::Redshift | Engine::Mysql | Engine::Mariadb | Engine::Sqlite | Engine::Duckdb => {
            written.text.to_lowercase() == known.to_lowercase()
        }
    }
}

fn cte(name: &str) -> Answer {
    nothing(format!("“{name}” is this statement's own (WITH), not a table."))
}

impl<'a> Target<'a> {
    fn new(tokens: Vec<Token>, dialect: Dialect, catalog: &'a Catalog) -> Target<'a> {
        let mut target = Target {
            tokens,
            dialect,
            catalog,
            scopes: Vec::new(),
            sources: Vec::new(),
            ctes: Vec::new(),
            cte_tokens: BTreeSet::new(),
        };
        target.read_scopes();
        target.read_ctes();
        target.read_sources();
        target
    }

    fn keyword(&self, i: isize) -> String {
        if i >= 0 && (i as usize) < self.tokens.len() {
            self.tokens[i as usize].keyword()
        } else {
            String::new()
        }
    }

    fn symbol(&self, i: isize) -> &str {
        if i >= 0
            && (i as usize) < self.tokens.len()
            && self.tokens[i as usize].kind == Kind::Symbol
        {
            &self.tokens[i as usize].text
        } else {
            ""
        }
    }

    fn has_name(&self, i: isize) -> bool {
        i >= 0 && (i as usize) < self.tokens.len() && self.tokens[i as usize].name.is_some()
    }

    fn is_name(&self, i: isize) -> bool {
        if i < 0 || i as usize >= self.tokens.len() {
            return false;
        }
        let token = &self.tokens[i as usize];
        token.kind == Kind::Name || (token.kind == Kind::Word && !reserved(&token.keyword()))
    }

    fn read_scopes(&mut self) {
        let mut stack = vec![0usize];
        let mut next = 1;
        for i in 0..self.tokens.len() {
            let at = i as isize;
            if self.symbol(at) == ")" && stack.len() > 1 {
                stack.pop();
            } else if ["UNION", "INTERSECT", "EXCEPT", "MINUS"].contains(&self.keyword(at).as_str())
            {
                let last = stack.len() - 1;
                stack[last] = next;
                next += 1;
            }
            self.scopes.push(stack.clone());
            if self.symbol(at) == "(" {
                stack.push(next);
                next += 1;
            }
        }
    }

    /// Past the parenthesis that opens at `i`; the end when it never closes.
    fn past(&self, i: usize) -> usize {
        let mut depth = 0i64;
        for j in i..self.tokens.len() {
            if self.symbol(j as isize) == "(" {
                depth += 1;
            }
            if self.symbol(j as isize) == ")" {
                depth -= 1;
                if depth == 0 {
                    return j + 1;
                }
            }
        }
        self.tokens.len()
    }

    fn read_ctes(&mut self) {
        for start in 0..self.tokens.len() {
            if self.keyword(start as isize) != "WITH" {
                continue;
            }
            let mut i = start + 1;
            if self.keyword(i as isize) == "RECURSIVE" {
                i += 1;
            }
            while self.is_name(i as isize) {
                let name = i;
                i += 1;
                if self.symbol(i as isize) == "(" {
                    i = self.past(i);
                }
                if self.keyword(i as isize) != "AS" {
                    break;
                }
                i += 1;
                while ["NOT", "MATERIALIZED"].contains(&self.keyword(i as isize).as_str()) {
                    i += 1;
                }
                if self.symbol(i as isize) != "(" {
                    break;
                }
                let token = &self.tokens[name];
                self.ctes.push(Name {
                    text: token.name.clone().unwrap_or_default(),
                    quoted: token.kind == Kind::Name,
                });
                self.cte_tokens.insert(name);
                i = self.past(i);
                if self.symbol(i as isize) != "," {
                    break;
                }
                i += 1;
            }
        }
    }

    /// The names joined by dots that token `i` is one of.
    fn chain(&self, i: usize) -> Option<Chain> {
        if !self.has_name(i as isize) {
            return None;
        }
        let mut first = i as isize;
        while self.symbol(first - 1) == "." && self.has_name(first - 2) {
            first -= 2;
        }
        let mut last = i as isize;
        while self.symbol(last + 1) == "." && self.has_name(last + 2) {
            last += 2;
        }
        let (first, last) = (first as usize, last as usize);
        Some(Chain { parts: self.parts(first, last), tokens: first..last + 1 })
    }

    fn parts(&self, first: usize, last: usize) -> Vec<Name> {
        (first..=last)
            .step_by(2)
            .flat_map(|i| {
                let token = &self.tokens[i];
                let name = token.name.clone().unwrap_or_default();
                let quoted = token.kind == Kind::Name;
                // BigQuery's `project.dataset.table` is one quoted path.
                if self.dialect.engine == Engine::Bigquery && quoted {
                    name.split('.')
                        .filter(|it| !it.is_empty())
                        .map(|it| Name { text: it.into(), quoted: true })
                        .collect()
                } else {
                    vec![Name { text: name, quoted }]
                }
            })
            .collect()
    }

    fn read_sources(&mut self) {
        let mut i = 0usize;
        let mut listing: BTreeSet<Vec<usize>> = BTreeSet::new();
        while i < self.tokens.len() {
            let at = i as isize;
            let word = self.keyword(at);
            let scope = self.scopes[i].clone();
            let mut expects = false;
            match word.as_str() {
                "FROM" => {
                    expects = self.keyword(at - 1) != "DISTINCT" && !self.is_argument(i);
                    if expects {
                        listing.insert(scope.clone());
                    }
                }
                "JOIN" | "INTO" | "UPDATE" | "TABLE" | "REFERENCES" | "USING" => {
                    expects = word != "USING" || self.symbol(at + 1) != "("
                }
                "WHERE" | "GROUP" | "ORDER" | "HAVING" | "LIMIT" | "SET" | "ON" | "WINDOW"
                | "UNION" | "INTERSECT" | "EXCEPT" | "VALUES" | "SELECT" | "RETURNING" => {
                    listing.remove(&scope);
                }
                _ => expects = self.symbol(at) == "," && listing.contains(&scope),
            }
            i += 1;
            if !expects {
                continue;
            }
            while ["ONLY", "LATERAL", "IF", "NOT", "EXISTS", "OVERWRITE", "IGNORE"]
                .contains(&self.keyword(i as isize).as_str())
            {
                i += 1;
            }
            i = self.read_source(i, scope);
        }
    }

    /// Whether a FROM is inside a function's parentheses: no SELECT before it there.
    fn is_argument(&self, i: usize) -> bool {
        if self.scopes[i].len() <= 1 {
            return false;
        }
        for j in (0..i).rev() {
            if self.scopes[j] == self.scopes[i]
                && ["SELECT", "DELETE"].contains(&self.keyword(j as isize).as_str())
            {
                return false;
            }
            if self.scopes[j].len() < self.scopes[i].len() {
                return true;
            }
        }
        true
    }

    fn name_at(&self, i: usize) -> Name {
        Name {
            text: self.tokens[i].name.clone().unwrap_or_default(),
            quoted: self.tokens[i].kind == Kind::Name,
        }
    }

    /// The alias at `i`, after an AS or none.
    fn alias(&self, i: usize) -> Option<usize> {
        let at = i as isize;
        if self.keyword(at) == "AS" {
            return self.has_name(at + 1).then_some(i + 1);
        }
        (self.is_name(at) && self.symbol(at + 1) != "(" && self.symbol(at + 1) != ".").then_some(i)
    }

    fn read_source(&mut self, start: usize, scope: Vec<usize>) -> usize {
        let mut i = start;
        let mut source = Source { chain: None, alias: None, alias_token: None, scope };
        if self.symbol(i as isize) == "(" {
            let end = self.past(i);
            if let Some(at) = self.alias(end) {
                source.alias = Some(self.name_at(at));
                source.alias_token = Some(at);
            }
            self.sources.push(source);
            return i + 1;
        }
        if !self.is_name(i as isize) {
            return start;
        }
        let Some(chain) = self.chain(i) else { return start };
        i = chain.tokens.end;
        if self.symbol(i as isize) == "("
            && !["INTO", "TABLE", "REFERENCES"].contains(&self.keyword(start as isize - 1).as_str())
        {
            i = self.past(i);
        } else {
            source.chain = Some(chain);
        }
        if let Some(at) = self.alias(i) {
            source.alias = Some(self.name_at(at));
            source.alias_token = Some(at);
            i = at + 1;
        }
        self.sources.push(source);
        i
    }

    /// Two names written in the statement: an alias and its use.
    fn same(&self, a: &Name, b: &Name) -> bool {
        let folded = |name: &Name| match self.dialect.engine {
            Engine::Postgres if !name.quoted => name.text.to_lowercase(),
            Engine::Oracle if !name.quoted => name.text.to_uppercase(),
            Engine::Postgres | Engine::Oracle | Engine::Clickhouse | Engine::Bigquery => {
                name.text.clone()
            }
            Engine::Redshift
            | Engine::Mysql
            | Engine::Mariadb
            | Engine::Sqlite
            | Engine::Duckdb => name.text.to_lowercase(),
        };
        folded(a) == folded(b)
    }

    /// The tables a path names.
    fn tables(&self, path: &[Name]) -> Answer {
        let Some(table) = path.last() else { return nothing("No table there.") };
        let named = |schema: &str| -> Vec<CatalogTable> {
            let all = self.catalog.tables.get(schema).cloned().unwrap_or_default();
            let exact: Vec<CatalogTable> =
                all.iter().filter(|it| it.name == table.text).cloned().collect();
            if self.dialect.is_mysql() && !exact.is_empty() {
                return exact;
            }
            all.into_iter().filter(|it| is_known(table, &it.name, self.dialect)).collect()
        };
        let schemas = &self.catalog.schemas;
        if path.len() > 1 {
            let written = &path[path.len() - 2];
            let folds = matches!(self.dialect.engine, Engine::Postgres | Engine::Oracle);
            let exact = if folds { None } else { schemas.iter().find(|it| **it == written.text) };
            let Some(schema) =
                exact.or_else(|| schemas.iter().find(|it| is_known(written, it, self.dialect)))
            else {
                return nothing(format!("No schema “{}” on this connection.", written.text));
            };
            if !self.catalog.tables.contains_key(schema) {
                return Answer::Read(schema.clone());
            }
            let found = named(schema);
            return if found.is_empty() {
                nothing(format!("No table “{}” in {schema}.", table.text))
            } else {
                Answer::Tables(found)
            };
        }
        let start = self
            .catalog
            .default_schema
            .as_ref()
            .filter(|it| schemas.contains(it))
            .or(schemas.first());
        let Some(start) = start else {
            return nothing("No schema of this connection has been read.");
        };
        if !self.catalog.tables.contains_key(start) {
            return Answer::Read(start.clone());
        }
        let found: Vec<CatalogTable> = std::iter::once(start)
            .chain(schemas.iter().filter(|it| *it != start))
            .flat_map(|it| named(it))
            .collect();
        if !found.is_empty() {
            return Answer::Tables(found);
        }
        let unread = schemas.iter().filter(|it| !self.catalog.tables.contains_key(*it)).count();
        let more = if unread == 0 {
            String::new()
        } else {
            format!(
                " {unread} other {} read yet: open {} in the Database panel.",
                if unread == 1 { "schema isn't" } else { "schemas aren't" },
                if unread == 1 { "it" } else { "them" }
            )
        };
        nothing(format!(
            "No table “{}” in {}.{more}",
            table.text,
            if unread == 0 { "this connection's schemas" } else { "the schemas read" }
        ))
    }

    fn is_cte(&self, chain: &Chain) -> bool {
        chain.parts.len() == 1 && self.ctes.iter().any(|it| self.same(it, &chain.parts[0]))
    }

    /// The sources a scope sees, its own first, then those around it.
    fn visible(&self, scope: &[usize]) -> Vec<Vec<&Source>> {
        (1..=scope.len())
            .rev()
            .map(|depth| self.sources.iter().filter(|it| it.scope == scope[..depth]).collect())
            .collect()
    }

    fn answer(&self, offset: usize) -> Answer {
        let at = self
            .tokens
            .iter()
            .position(|it| it.name.is_some() && offset >= it.range.start && offset < it.range.end)
            .or_else(|| {
                self.tokens.iter().position(|it| it.name.is_some() && it.range.end == offset)
            });
        let Some((at, chain)) = at.and_then(|at| self.chain(at).map(|chain| (at, chain))) else {
            return nothing("No table's name at the caret.");
        };
        if self.cte_tokens.contains(&at) {
            return cte(self.tokens[at].name.as_deref().unwrap_or_default());
        }
        if let Some(source) = self
            .sources
            .iter()
            .find(|it| it.chain.as_ref().is_some_and(|c| c.tokens == chain.tokens))
        {
            return self.go(source, source.chain.as_ref());
        }
        if let Some(source) = self.sources.iter().find(|it| it.alias_token == Some(at)) {
            return self.go(source, None);
        }
        let around = self.visible(&self.scopes[at]);
        if chain.parts.len() > 1 {
            for level in &around {
                if let Some(source) = level
                    .iter()
                    .find(|it| it.alias.as_ref().is_some_and(|a| self.same(a, &chain.parts[0])))
                {
                    return self.go(source, None);
                }
                let written = &chain.parts[..chain.parts.len() - 1];
                let named: Vec<&&Source> = level
                    .iter()
                    .filter(|source| {
                        let Some(path) = source.chain.as_ref().map(|it| &it.parts) else {
                            return false;
                        };
                        source.alias.is_none()
                            && written.len() <= path.len()
                            && written
                                .iter()
                                .rev()
                                .zip(path.iter().rev())
                                .all(|(a, b)| self.same(a, b))
                    })
                    .collect();
                if named.len() == 1 {
                    return self.go(named[0], None);
                }
                if named.len() > 1 {
                    return nothing(format!(
                        "More than one table here is called “{}”.",
                        chain.parts[0].text
                    ));
                }
            }
            return self.tables(&chain.parts);
        }
        let name = &chain.parts[0];
        if self.tokens[at].kind == Kind::Word
            && (self.symbol(at as isize + 1) == "(" || reserved(&self.tokens[at].keyword()))
        {
            if let Answer::Tables(found) = self.tables(std::slice::from_ref(name)) {
                return Answer::Tables(found);
            }
            return nothing(format!("“{}” isn't a table's or a column's name here.", name.text));
        }
        for level in &around {
            if let Some(source) =
                level.iter().find(|it| it.alias.as_ref().is_some_and(|a| self.same(a, name)))
            {
                return self.go(source, None);
            }
        }
        self.column(name, &around)
    }

    fn go(&self, source: &Source, path: Option<&Chain>) -> Answer {
        let Some(chain) = path.or(source.chain.as_ref()) else {
            return nothing(format!(
                "“{}” is a subquery or a function's rows, not a table.",
                source.alias.as_ref().map_or("It", |it| it.text.as_str())
            ));
        };
        if self.is_cte(chain) {
            return cte(&chain.parts[0].text);
        }
        self.tables(&chain.parts)
    }

    /// A bare column: the one table of its scope that has it.
    fn column(&self, name: &Name, around: &[Vec<&Source>]) -> Answer {
        for level in around {
            if level.is_empty() {
                continue;
            }
            let mut holders: Vec<CatalogTable> = Vec::new();
            for source in level {
                let Some(chain) = source.chain.as_ref().filter(|it| !self.is_cte(it)) else {
                    return nothing(format!(
                        "“{}” may come from a subquery or a WITH here: there is no telling its table.",
                        name.text
                    ));
                };
                match self.tables(&chain.parts) {
                    Answer::Read(schema) => return Answer::Read(schema),
                    Answer::Nothing(why) => return Answer::Nothing(why),
                    Answer::Tables(found) => {
                        if found.len() != 1 {
                            return nothing(format!(
                                "“{}” is in more than one schema: go to it first, then to its column.",
                                chain.parts.last().map_or("", |it| it.text.as_str())
                            ));
                        }
                        let table = &found[0];
                        let Some(columns) = self.catalog.columns.get(&table.schema) else {
                            return Answer::Read(table.schema.clone());
                        };
                        if columns.iter().any(|it| {
                            it.table == table.name
                                && it.name.to_lowercase() == name.text.to_lowercase()
                        }) {
                            holders.push(table.clone());
                        }
                    }
                }
            }
            let mut distinct: Vec<&CatalogTable> = Vec::new();
            for holder in &holders {
                if !distinct.contains(&holder) {
                    distinct.push(holder);
                }
            }
            if distinct.len() == 1 {
                return Answer::Tables(vec![distinct[0].clone()]);
            }
            if distinct.len() > 1 {
                let mut names: Vec<&str> = holders.iter().map(|it| it.name.as_str()).collect();
                names.sort();
                return nothing(format!(
                    "“{}” is a column of {}: there is no telling which is meant.",
                    name.text,
                    names.join(" and ")
                ));
            }
        }
        let table = self.tables(std::slice::from_ref(name));
        if matches!(table, Answer::Nothing(_)) && !self.sources.is_empty() {
            return nothing(format!(
                "No table or column “{}” in what is read of this statement's tables.",
                name.text
            ));
        }
        table
    }
}
