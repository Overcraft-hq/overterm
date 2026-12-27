//! The rows an UPDATE or a DELETE will change, counted before it is sent
//! (DB-N8): the same table and WHERE as a `SELECT count(*)`. Only a statement
//! on one table whose WHERE is plain is counted. Swift's `SQLRowCount`.

use crate::connection::Kind;
use crate::driver::literal;
use crate::format::{self, Token, TokenKind};
use crate::result::QueryResult;
use crate::sql;

/// What a statement's count is run as, and the table it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Count {
    pub table: String,
    pub sql: String,
    pub deletes: bool,
    /// The table's schema as the statement names it (unquoted).
    pub schema: Option<String>,
    /// The table's own name, unquoted.
    pub name: String,
}

/// What the question says of the rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// `cascades`: the tables a DELETE's foreign keys may delete rows of too.
    Counted { rows: i64, table: String, deletes: bool, cascades: Vec<String> },
    /// Not counted: why, in words.
    NotCounted(String),
}

/// Why a statement isn't counted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotSql,
    NotAChange,
    Unreadable,
    SeveralTables,
    OrderOrLimit,
    Cursor,
    With,
    Hint,
    Locks,
    /// A function the count would call that may do more than read.
    Function(String),
}

impl Refusal {
    pub fn words(&self) -> String {
        match self {
            Refusal::NotSql => "this connection's statements aren't SQL".into(),
            Refusal::NotAChange => "it isn't an UPDATE or a DELETE".into(),
            Refusal::Unreadable => "Overterm couldn't read its table and WHERE".into(),
            Refusal::SeveralTables => "it names more than one table (a join, FROM or USING)".into(),
            Refusal::OrderOrLimit => "its ORDER BY or LIMIT picks the rows".into(),
            Refusal::Cursor => "it changes a cursor's row".into(),
            Refusal::With => "it starts with WITH".into(),
            Refusal::Hint => "it has an optimizer hint or a versioned comment, which the engine reads and a count wouldn't".into(),
            Refusal::Locks => "its WHERE locks rows (FOR UPDATE or FOR SHARE)".into(),
            Refusal::Function(name) => format!("its WHERE calls {name}(), which a count would call too"),
        }
    }
}

/// Whether the statement is one this counts (an UPDATE or a DELETE on a SQL connection).
pub fn applies(statement: &str, kind: Kind) -> bool {
    if format::dialect(kind).is_none() {
        return false;
    }
    let verb = sql::verb(statement);
    if verb == "WITH" {
        static CHANGES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r"\b(UPDATE|DELETE)\b").expect("a pattern")
        });
        return CHANGES.is_match(&sql::stripped(statement).to_uppercase());
    }
    verb == "UPDATE" || verb == "DELETE"
}

/// Whether a statement of a run comes after one that may change rows.
pub fn changed_earlier(
    statements: &[String],
    index: usize,
    only_reads: impl Fn(&str) -> bool,
) -> bool {
    statements.iter().take(index).any(|statement| {
        !only_reads(statement)
            && !["BEGIN", "START", "SAVEPOINT"].contains(&sql::verb(statement).as_str())
    })
}

/// Why a later write of a run isn't counted.
pub const EARLIER_CHANGE: &str = "an earlier statement in this run changes rows first, and the count would read them as they are now";

fn upper_at(tokens: &[Token], index: usize) -> String {
    tokens
        .get(index)
        .filter(|it| it.kind == TokenKind::Word)
        .map_or(String::new(), |it| it.text.to_uppercase())
}

fn is_name(token: Option<&Token>) -> bool {
    token.is_some_and(|it| it.kind == TokenKind::Word || it.kind == TokenKind::Quoted)
}

/// The count to run; else why it can't be.
pub fn count(statement: &str, kind: Kind) -> Result<Count, Refusal> {
    let dialect = format::dialect(kind).ok_or(Refusal::NotSql)?;
    let raw = format::tokens(statement, dialect).ok_or(Refusal::Unreadable)?;
    // An optimizer hint or MySQL's versioned comment is read by the engine.
    if raw.iter().any(|it| {
        it.kind == TokenKind::BlockComment
            && (it.text.starts_with("/*!") || it.text.starts_with("/*+"))
    }) {
        return Err(Refusal::Hint);
    }
    // MySQL's `--` is a comment only before whitespace.
    if matches!(kind, Kind::Mysql | Kind::Mariadb)
        && raw.iter().any(|it| {
            it.kind == TokenKind::LineComment
                && it.text.starts_with("--")
                && it.text[2..].chars().next().is_some_and(|c| !c.is_whitespace())
        })
    {
        return Err(Refusal::Unreadable);
    }
    // Comments out — a space where one was, never two words glued.
    let mut tokens: Vec<Token> = Vec::new();
    let mut gap = false;
    for token in raw {
        if token.kind == TokenKind::LineComment || token.kind == TokenKind::BlockComment {
            gap = true;
            continue;
        }
        let mut token = token;
        if gap {
            token.spaced = true;
        }
        gap = false;
        tokens.push(token);
    }
    while tokens.last().is_some_and(|it| it.text == ";") {
        tokens.pop();
    }
    if tokens.iter().any(|it| it.text == ";") {
        return Err(Refusal::Unreadable);
    }
    let upper = |index: usize| upper_at(&tokens, index);
    let verb = upper(0);
    if verb == "WITH" {
        return Err(Refusal::With);
    }
    if verb != "UPDATE" && verb != "DELETE" {
        return Err(Refusal::NotAChange);
    }
    let mut at = 1;
    if verb == "DELETE" {
        if upper(at) != "FROM" {
            return Err(Refusal::SeveralTables);
        }
        at += 1;
    }
    // ONLY (PostgreSQL), LOW_PRIORITY and IGNORE (MySQL) before the table.
    let mut lead: Vec<Token> = Vec::new();
    while ["ONLY", "LOW_PRIORITY", "IGNORE", "QUICK"].contains(&upper(at).as_str()) {
        if upper(at) == "ONLY" {
            lead.push(tokens[at].clone());
        }
        at += 1;
    }
    // The table: a name, `schema.name`, quoted or not.
    let table_start = at;
    if !is_name(tokens.get(at)) {
        return Err(Refusal::Unreadable);
    }
    at += 1;
    while at + 1 < tokens.len() && tokens[at].text == "." && is_name(tokens.get(at + 1)) {
        at += 2;
    }
    let table: Vec<Token> = tokens[table_start..at].to_vec();
    // An alias: `AS a`, or a name that isn't the next clause's word.
    let mut alias: Vec<Token> = Vec::new();
    if upper(at) == "AS" {
        if !is_name(tokens.get(at + 1)) {
            return Err(Refusal::Unreadable);
        }
        alias = tokens[at..=at + 1].to_vec();
        at += 2;
    } else if is_name(tokens.get(at))
        && !["SET", "WHERE", "USING", "RETURNING"].contains(&upper(at).as_str())
    {
        alias = vec![tokens[at].clone()];
        at += 1;
    }
    // What follows, at the top level: SET's list, then WHERE, then RETURNING.
    let mut depth = 0i64;
    let mut where_at: Option<usize> = None;
    let mut end = tokens.len();
    if at > tokens.len() {
        return Err(Refusal::Unreadable);
    }
    for index in at..tokens.len() {
        let token = &tokens[index];
        if token.text == "(" {
            depth += 1;
        }
        if token.text == ")" {
            depth -= 1;
        }
        if depth != 0 {
            continue;
        }
        let word = upper(index);
        if token.text == "," && where_at.is_none() && verb == "DELETE" {
            return Err(Refusal::SeveralTables);
        }
        match word.as_str() {
            "JOIN" | "FROM" | "USING" => return Err(Refusal::SeveralTables),
            "ORDER" | "LIMIT" => return Err(Refusal::OrderOrLimit),
            "WHERE" => {
                if where_at.is_none() {
                    where_at = Some(index);
                }
            }
            "RETURNING" | "OUTPUT" => end = index,
            _ => {}
        }
        if end != tokens.len() {
            break;
        }
        if word == "CURRENT" && upper(index + 1) == "OF" {
            return Err(Refusal::Cursor);
        }
    }
    if verb == "UPDATE" {
        // A comma before SET is MySQL's several tables.
        if upper(at) != "SET" {
            return Err(Refusal::SeveralTables);
        }
    } else if at != where_at.unwrap_or(end) {
        return Err(Refusal::Unreadable);
    }
    let mut named: Vec<Token> = lead;
    named.extend(table.iter().cloned());
    named.extend(alias);
    let mut sql = format!("SELECT count(*) FROM {}", text(&named));
    if let Some(where_at) = where_at {
        if where_at + 1 >= end {
            return Err(Refusal::Unreadable);
        }
        let condition = &tokens[where_at + 1..end];
        if let Some(why) = refusal_in_where(condition) {
            return Err(why);
        }
        sql.push_str(" WHERE ");
        sql.push_str(&text(condition));
    }
    let names: Vec<String> = table.iter().filter(|it| it.text != ".").map(unquoted).collect();
    Ok(Count {
        table: text(&table),
        sql,
        deletes: verb == "DELETE",
        schema: (names.len() > 1).then(|| names[names.len() - 2].clone()),
        name: names.last().cloned().unwrap_or_default(),
    })
}

/// Words before `(` a count may call: the engines' own pure functions, types
/// and the keywords a parenthesis follows.
pub const PURE_CALLS: &[&str] = &[
    // Keywords and types.
    "in",
    "exists",
    "any",
    "all",
    "some",
    "not",
    "and",
    "or",
    "values",
    "array",
    "row",
    "between",
    "like",
    "ilike",
    "is",
    "on",
    "as",
    "select",
    "where",
    "then",
    "else",
    "when",
    "case",
    "int",
    "integer",
    "bigint",
    "smallint",
    "numeric",
    "decimal",
    "varchar",
    "char",
    "character",
    "text",
    "timestamp",
    "timestamptz",
    "date",
    "time",
    "interval",
    "float",
    "double",
    "real",
    "uuid",
    "boolean",
    "binary",
    "varbinary",
    // Functions that only compute.
    "abs",
    "ceil",
    "ceiling",
    "floor",
    "round",
    "trunc",
    "truncate",
    "mod",
    "power",
    "sqrt",
    "sign",
    "lower",
    "upper",
    "length",
    "char_length",
    "character_length",
    "octet_length",
    "trim",
    "ltrim",
    "rtrim",
    "btrim",
    "substring",
    "substr",
    "left",
    "right",
    "concat",
    "concat_ws",
    "replace",
    "position",
    "strpos",
    "instr",
    "locate",
    "coalesce",
    "nullif",
    "ifnull",
    "nvl",
    "greatest",
    "least",
    "cast",
    "convert",
    "extract",
    "date_trunc",
    "date_part",
    "year",
    "month",
    "day",
    "hour",
    "minute",
    "now",
    "current_date",
    "current_timestamp",
    "localtimestamp",
    "to_char",
    "to_date",
    "to_timestamp",
    "to_number",
    "lpad",
    "rpad",
    "reverse",
    "date_add",
    "date_sub",
    "datediff",
    "unix_timestamp",
    "from_unixtime",
    "strftime",
    "julianday",
    "datetime",
    "json_extract",
    "jsonb_extract_path",
    "jsonb_extract_path_text",
    "json_extract_path_text",
    "lag",
    "md5",
    "regexp_like",
    "if",
];

/// Why a WHERE isn't counted as it is: a lock, or a call to a function that
/// isn't a known pure one.
fn refusal_in_where(tokens: &[Token]) -> Option<Refusal> {
    for (index, token) in tokens.iter().enumerate() {
        let word =
            if token.kind == TokenKind::Word { token.text.to_uppercase() } else { String::new() };
        let next = tokens.get(index + 1);
        if word == "FOR"
            && next.is_some_and(|it| {
                it.kind == TokenKind::Word
                    && ["UPDATE", "SHARE", "NO", "KEY"].contains(&it.text.to_uppercase().as_str())
            })
        {
            return Some(Refusal::Locks);
        }
        if word == "LOCK"
            && next.is_some_and(|it| it.kind == TokenKind::Word && it.text.to_uppercase() == "IN")
        {
            return Some(Refusal::Locks);
        }
        if !next.is_some_and(|it| it.text == "(") || !is_name(Some(token)) {
            continue;
        }
        let qualified = index > 0 && tokens[index - 1].text == ".";
        if token.kind == TokenKind::Quoted
            || qualified
            || !PURE_CALLS.contains(&token.text.to_lowercase().as_str())
        {
            return Some(Refusal::Function(unquoted(token)));
        }
    }
    None
}

/// How a count is sent: read only where the engine has such a transaction,
/// under a time limit where it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sending {
    pub before: Vec<String>,
    pub count: String,
    pub after: Vec<String>,
}

/// Seconds a count may take.
pub const TIMEOUT: u64 = 5;

pub fn sending(count: &Count, kind: Kind) -> Sending {
    let milliseconds = TIMEOUT * 1000;
    let rest = count.sql.strip_prefix("SELECT ").unwrap_or(&count.sql);
    let only = |count: String| Sending { before: Vec::new(), count, after: Vec::new() };
    match kind {
        Kind::Postgres | Kind::Redshift => Sending {
            before: vec![
                "BEGIN READ ONLY".into(),
                format!("SET LOCAL statement_timeout = {milliseconds}"),
            ],
            count: count.sql.clone(),
            after: vec!["ROLLBACK".into()],
        },
        Kind::Mysql => Sending {
            before: vec!["START TRANSACTION READ ONLY".into()],
            count: format!("SELECT /*+ MAX_EXECUTION_TIME({milliseconds}) */ {rest}"),
            after: vec!["ROLLBACK".into()],
        },
        Kind::Mariadb => Sending {
            before: vec!["START TRANSACTION READ ONLY".into()],
            count: format!("SET STATEMENT max_statement_time = {TIMEOUT} FOR {}", count.sql),
            after: vec!["ROLLBACK".into()],
        },
        Kind::Clickhouse => only(format!("{} SETTINGS max_execution_time = {TIMEOUT}", count.sql)),
        _ => only(count.sql.clone()),
    }
}

/// A name token without its quotes: `"Order Items"` → `Order Items`.
fn unquoted(token: &Token) -> String {
    let chars: Vec<char> = token.text.chars().collect();
    if token.kind != TokenKind::Quoted || chars.len() < 2 {
        return token.text.clone();
    }
    let close = if chars[0] == '[' { ']' } else { chars[0] };
    let inner: String = chars[1..chars.len() - 1].iter().collect();
    inner.replace(&format!("{close}{close}"), &close.to_string())
}

fn pg_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn mysql_literal(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "''"))
}

/// The tables whose foreign keys delete their rows with a row of `table`
/// (ON DELETE CASCADE): a catalog read, `None` where the kind's isn't read.
pub fn cascade_query(kind: Kind, schema: Option<&str>, table: &str) -> Option<String> {
    Some(match kind {
        Kind::Postgres => {
            let relation = literal(&format!(
                "{}{}",
                schema.map(|it| format!("{}.", pg_identifier(it))).unwrap_or_default(),
                pg_identifier(table)
            ));
            format!(
                "SELECT DISTINCT cn.nspname::text || '.' || cl.relname::text FROM pg_constraint c JOIN pg_class cl ON cl.oid = c.conrelid JOIN pg_namespace cn ON cn.oid = cl.relnamespace WHERE c.contype = 'f' AND c.confdeltype = 'c' AND c.confrelid = {relation}::regclass ORDER BY 1"
            )
        }
        Kind::Mysql | Kind::Mariadb => {
            let database = schema.map_or("DATABASE()".to_string(), mysql_literal);
            format!(
                "SELECT DISTINCT TABLE_NAME FROM information_schema.REFERENTIAL_CONSTRAINTS WHERE DELETE_RULE = 'CASCADE' AND UNIQUE_CONSTRAINT_SCHEMA = {database} AND REFERENCED_TABLE_NAME = {} ORDER BY 1",
                mysql_literal(table)
            )
        }
        Kind::Sqlite => {
            let schema = schema.unwrap_or("main");
            format!(
                "SELECT DISTINCT m.name FROM {}.sqlite_master AS m JOIN pragma_foreign_key_list(m.name, {}) AS f WHERE m.type = 'table' AND f.\"table\" = {} COLLATE NOCASE AND upper(f.on_delete) = 'CASCADE' ORDER BY 1",
                pg_identifier(schema),
                literal(schema),
                literal(table)
            )
        }
        _ => return None,
    })
}

/// The cascade query's answer: each table's name.
pub fn cascades(result: &QueryResult) -> Vec<String> {
    result
        .rows
        .iter()
        .filter_map(|row| row.first().cloned().flatten())
        .filter(|it| !it.is_empty())
        .collect()
}

/// Tokens as text again: a space where the statement had whitespace.
fn text(tokens: &[Token]) -> String {
    let mut out = String::new();
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 && token.spaced {
            out.push(' ');
        }
        out.push_str(&token.text);
    }
    out
}

/// A count's answer: its first cell, a whole number.
pub fn rows(result: &QueryResult) -> Option<i64> {
    let cell = result.rows.first()?.first()?.as_deref()?;
    cell.trim_matches(|c| c == ' ' || c == '\t')
        .parse()
        .ok()
        .or_else(|| crate::number::double(cell).map(|it| it as i64))
}

/// What the question says first: "This changes 12 rows of public.users on “Shop”."
pub fn sentence(outcome: &Outcome, connection_name: &str) -> String {
    match outcome {
        Outcome::Counted { rows, table, deletes, cascades } => {
            let verb = if *deletes { "deletes" } else { "changes" };
            let start = format!(
                "This {verb} {rows} row{} of {table} on “{connection_name}”",
                if *rows == 1 { "" } else { "s" }
            );
            if *rows <= 0 || cascades.is_empty() {
                return format!("{start}.");
            }
            let mut shown = cascades.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
            if cascades.len() > 5 {
                shown.push_str(&format!(" and {} more", cascades.len() - 5));
            }
            format!("{start}, and may cascade to {shown}.")
        }
        Outcome::NotCounted(why) => {
            format!("Overterm couldn't count the rows this changes: {why}.")
        }
    }
}
