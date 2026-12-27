//! How an engine writes names and values in the statements Overterm makes for
//! it (rows edited, users changed). Every name is quoted and every value a
//! literal — a name or a value never ends the statement it is in. Swift's
//! `SQLDialect`.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Engine {
    Postgres,
    Redshift,
    Mysql,
    Mariadb,
    Sqlite,
    Oracle,
    Clickhouse,
    Bigquery,
    Duckdb,
}

impl Engine {
    pub const ALL: [Engine; 9] = [
        Engine::Postgres,
        Engine::Redshift,
        Engine::Mysql,
        Engine::Mariadb,
        Engine::Sqlite,
        Engine::Oracle,
        Engine::Clickhouse,
        Engine::Bigquery,
        Engine::Duckdb,
    ];

    /// Its name as Swift spells the case: `postgres`, `mariadb`…
    pub fn name(self) -> &'static str {
        match self {
            Engine::Postgres => "postgres",
            Engine::Redshift => "redshift",
            Engine::Mysql => "mysql",
            Engine::Mariadb => "mariadb",
            Engine::Sqlite => "sqlite",
            Engine::Oracle => "oracle",
            Engine::Clickhouse => "clickhouse",
            Engine::Bigquery => "bigquery",
            Engine::Duckdb => "duckdb",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Dialect {
    pub engine: Engine,
    /// MySQL's and MariaDB's strings take `\` as an escape, unless the
    /// session's sql_mode has NO_BACKSLASH_ESCAPES.
    pub backslash_escapes: bool,
}

/// A table with its schema (MySQL's database) when it has one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TableName {
    pub schema: Option<String>,
    pub name: String,
}

/// A cell's value as an edit sets it: NULL and the empty string are two.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CellValue {
    Null,
    Text(String),
    /// No value, not even null: a document's or an item's field removed.
    Absent,
}

impl Dialect {
    pub fn new(engine: Engine) -> Dialect {
        Dialect { engine, backslash_escapes: true }
    }

    pub fn is_mysql(self) -> bool {
        matches!(self.engine, Engine::Mysql | Engine::Mariadb)
    }

    /// ClickHouse's and BigQuery's names and strings escape with a backslash,
    /// always.
    fn escapes_with_backslash(self) -> bool {
        matches!(self.engine, Engine::Clickhouse | Engine::Bigquery)
    }

    /// `"a""b"`, MySQL's `` `a``b` ``, ClickHouse's and BigQuery's `` `a\`b` ``.
    pub fn identifier(self, name: &str) -> String {
        if self.escapes_with_backslash() {
            return format!("`{}`", backslashed(name, '`'));
        }
        if self.is_mysql() {
            format!("`{}`", name.replace('`', "``"))
        } else {
            format!("\"{}\"", name.replace('"', "\"\""))
        }
    }

    /// `'it''s'` — MySQL's backslashes doubled too while they escape;
    /// ClickHouse's and BigQuery's `'it\'s'`.
    pub fn literal(self, text: &str) -> String {
        if self.escapes_with_backslash() {
            return format!("'{}'", backslashed(text, '\''));
        }
        let body = if self.is_mysql() && self.backslash_escapes {
            text.replace('\\', "\\\\")
        } else {
            text.to_string()
        };
        format!("'{}'", body.replace('\'', "''"))
    }

    pub fn value(self, cell: &CellValue) -> String {
        match cell {
            CellValue::Null => "NULL".into(),
            CellValue::Text(text) => self.literal(text),
            // Only a document's field is removed; a SQL column has its default.
            CellValue::Absent => "DEFAULT".into(),
        }
    }

    pub fn qualified(self, table: &TableName) -> String {
        match table.schema.as_deref() {
            Some(schema) if !schema.is_empty() => {
                format!("{}.{}", self.identifier(schema), self.identifier(&table.name))
            }
            _ => self.identifier(&table.name),
        }
    }
}

/// The backslash, the quote and control characters escaped — a BigQuery string
/// may not hold a raw newline. By scalar.
fn backslashed(text: &str, quote: char) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\x00"),
            c if c == quote => {
                out.push('\\');
                out.push(quote);
            }
            c => out.push(c),
        }
    }
    out
}
