//! Format Statement (DB-N10): a statement laid out a clause a line, only the
//! whitespace between tokens changed — never a result whose tokens differ from
//! the statement's. And a table's statements written out with its columns.
//! Swift's `SQLFormatter` and `SQLTemplates`.

use std::sync::LazyLock;

use regex::Regex;

use crate::connection::Kind;
use crate::units;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Word,
    Number,
    String,
    Quoted,
    Symbol,
    LineComment,
    BlockComment,
}

/// One token as written; `spaced`: whitespace stood before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub text: String,
    pub spaced: bool,
}

/// How a dialect writes what a lexer must step over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dialect {
    /// `#` starts a comment (MySQL's, MariaDB's).
    pub hash_comments: bool,
    /// `\` escapes inside a string (MySQL, ClickHouse, BigQuery).
    pub backslash_escapes: bool,
    /// `$tag$ … $tag$` strings (PostgreSQL's, DuckDB's).
    pub dollar_quotes: bool,
}

/// The SQL kinds it formats; `None` for a console that isn't SQL.
pub fn dialect(kind: Kind) -> Option<Dialect> {
    Some(match kind {
        Kind::Postgres | Kind::Redshift | Kind::Duckdb => {
            Dialect { dollar_quotes: true, ..Dialect::default() }
        }
        Kind::Mysql | Kind::Mariadb => {
            Dialect { hash_comments: true, backslash_escapes: true, ..Dialect::default() }
        }
        Kind::Clickhouse | Kind::Bigquery => {
            Dialect { backslash_escapes: true, ..Dialect::default() }
        }
        Kind::Sqlite | Kind::Oracle => Dialect::default(),
        _ => return None,
    })
}

pub fn format_for(statement: &str, kind: Kind) -> Option<String> {
    format(statement, dialect(kind)?)
}

fn word_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn word_part(c: char) -> bool {
    word_start(c) || c == '$' || c.is_ascii_digit()
}

/// Where `$tag$` ends, when one starts at `i`.
fn dollar_tag(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while j < chars.len()
        && (chars[j] == '_' || chars[j].is_alphabetic() || (j > i + 1 && chars[j].is_ascii_digit()))
    {
        j += 1;
    }
    (j < chars.len() && chars[j] == '$').then_some(j + 1)
}

/// The statement's tokens; `None` when a string, quoted name or comment is left open.
pub fn tokens(text: &str, dialect: Dialect) -> Option<Vec<Token>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    let mut spaced = false;
    let slice = |from: usize, to: usize| chars[from..to].iter().collect::<String>();
    let add = |out: &mut Vec<Token>, kind: TokenKind, text: String, spaced: &mut bool| {
        out.push(Token { kind, text, spaced: *spaced });
        *spaced = false;
    };
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c.is_whitespace() {
            spaced = true;
            i += 1;
        } else if (c == '-' && next == Some('-')) || (c == '#' && dialect.hash_comments) {
            let start = i;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            add(&mut out, TokenKind::LineComment, slice(start, i), &mut spaced);
        } else if c == '/' && next == Some('*') {
            let start = i;
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            if i + 1 >= chars.len() {
                return None;
            }
            i += 2;
            add(&mut out, TokenKind::BlockComment, slice(start, i), &mut spaced);
        } else if c == '\'' {
            // E'…' (PostgreSQL) escapes with a backslash wherever it is written.
            let prefixed = !spaced
                && out.last().is_some_and(|it| {
                    it.kind == TokenKind::Word && (it.text == "E" || it.text == "e")
                });
            let escaped = dialect.backslash_escapes || prefixed;
            let start = i;
            i += 1;
            let mut closed = false;
            while i < chars.len() {
                if escaped && chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        i += 2;
                        continue;
                    }
                    closed = true;
                    i += 1;
                    break;
                }
                i += 1;
            }
            if !closed {
                return None;
            }
            add(&mut out, TokenKind::String, slice(start, i.min(chars.len())), &mut spaced);
        } else if c == '"' || c == '`' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < chars.len() {
                if c == '`'
                    && dialect.backslash_escapes
                    && !dialect.hash_comments
                    && chars[i] == '\\'
                {
                    i += 2;
                    continue;
                }
                if chars[i] == c {
                    if chars.get(i + 1) == Some(&c) {
                        i += 2;
                        continue;
                    }
                    closed = true;
                    i += 1;
                    break;
                }
                i += 1;
            }
            if !closed {
                return None;
            }
            add(&mut out, TokenKind::Quoted, slice(start, i.min(chars.len())), &mut spaced);
        } else if let Some(tag_end) =
            (c == '$' && dialect.dollar_quotes).then(|| dollar_tag(&chars, i)).flatten()
        {
            let tag: Vec<char> = chars[i..tag_end].to_vec();
            let start = i;
            i = tag_end;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '$'
                    && i + tag.len() <= chars.len()
                    && chars[i..i + tag.len()] == *tag
                {
                    i += tag.len();
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return None;
            }
            add(&mut out, TokenKind::String, slice(start, i), &mut spaced);
        } else if c.is_ascii_digit()
            || (c == '.'
                && next.is_some_and(|it| it.is_ascii_digit())
                && !out
                    .last()
                    .is_some_and(|it| it.kind == TokenKind::Word || it.kind == TokenKind::Quoted))
        {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == '_')
            {
                i += 1;
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    i = j;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            // `1abc` reads as one word to the lexer's eye: kept together.
            while i < chars.len() && word_part(chars[i]) {
                i += 1;
            }
            add(&mut out, TokenKind::Number, slice(start, i), &mut spaced);
        } else if word_start(c) {
            let start = i;
            while i < chars.len() && word_part(chars[i]) {
                i += 1;
            }
            add(&mut out, TokenKind::Word, slice(start, i), &mut spaced);
        } else if matches!(c, ':' | '@' | '$' | '?')
            && next.is_some_and(word_part)
            && !(c == ':' && out.last().is_some_and(|it| it.text == ":") && !spaced)
        {
            // A placeholder or variable: `:name`, `@var`, `$1`, `?1` — one token.
            let start = i;
            i += 1;
            while i < chars.len() && word_part(chars[i]) {
                i += 1;
            }
            add(&mut out, TokenKind::Word, slice(start, i), &mut spaced);
        } else {
            let start = i;
            let three = if i + 2 < chars.len() { slice(i, i + 3) } else { String::new() };
            let two = if i + 1 < chars.len() { slice(i, i + 2) } else { String::new() };
            if ["->>", "#>>", "<=>"].contains(&three.as_str()) {
                i += 3;
            } else if [
                "<=", ">=", "<>", "!=", "::", "||", "->", "#>", "@>", "<@", ":=", "=>", "&&", "<<",
                ">>", "~*", "!~",
            ]
            .contains(&two.as_str())
            {
                i += 2;
            } else {
                i += 1;
            }
            add(&mut out, TokenKind::Symbol, slice(start, i), &mut spaced);
        }
    }
    Some(out)
}

const CLAUSES: [&str; 17] = [
    "SELECT",
    "FROM",
    "WHERE",
    "GROUP",
    "ORDER",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "UNION",
    "INTERSECT",
    "EXCEPT",
    "VALUES",
    "SET",
    "RETURNING",
    "WINDOW",
    "FETCH",
    "QUALIFY",
];
const JOIN_STARTS: [&str; 8] =
    ["JOIN", "LEFT", "RIGHT", "INNER", "FULL", "CROSS", "NATURAL", "OUTER"];
const JOIN_WORDS: [&str; 7] = ["LEFT", "RIGHT", "INNER", "FULL", "CROSS", "NATURAL", "OUTER"];
const CONDITIONS: [&str; 4] = ["WHERE", "HAVING", "ON", "JOIN"];

/// Each open parenthesis: whether it holds a query (its lines break) and the
/// clause outside it.
struct Level {
    query: bool,
    clause: String,
    between: bool,
}

/// The statement laid out; `None` when it can't be read, or when the layout
/// would change a token.
pub fn format(statement: &str, dialect: Dialect) -> Option<String> {
    let trimmed = units::trim_space(statement);
    if trimmed.is_empty() {
        return None;
    }
    let tokens = tokens(trimmed, dialect)?;
    let mut stack = vec![Level { query: true, clause: String::new(), between: false }];
    let mut out = String::new();
    let indent = |stack: &[Level], extra: usize| {
        " ".repeat(4 * (stack.iter().filter(|it| it.query).count() - 1 + extra))
    };
    let newline = |out: &mut String, stack: &[Level], extra: usize| {
        while out.ends_with(' ') {
            out.pop();
        }
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&indent(stack, extra));
    };
    let mut line_comment_open = false;
    for (index, token) in tokens.iter().enumerate() {
        let upper =
            if token.kind == TokenKind::Word { token.text.to_uppercase() } else { String::new() };
        let previous = index.checked_sub(1).map(|it| &tokens[it]);
        let previous_upper = previous.map_or(String::new(), |it| {
            if it.kind == TokenKind::Word { it.text.to_uppercase() } else { String::new() }
        });
        let next_text = tokens.get(index + 1).map_or("", |it| it.text.as_str());
        let breaks = stack.last().is_some_and(|it| it.query);
        // A line may break only where the statement had whitespace, never
        // inside `a.b`, `::int` or `:name`.
        let can_break = index > 0
            && breaks
            && (token.spaced || line_comment_open)
            && previous.is_some_and(|it| it.text != "." && it.text != "::");
        let mut broke = false;
        let clause = stack.last().map_or(String::new(), |it| it.clause.clone());
        if line_comment_open {
            let continues =
                (upper == "AND" || upper == "OR") && CONDITIONS.contains(&clause.as_str());
            newline(&mut out, &stack, usize::from(continues));
            broke = true;
            line_comment_open = false;
        } else if can_break && token.kind == TokenKind::Word {
            if CLAUSES.contains(&upper.as_str())
                && (next_text != "(" || upper == "VALUES" || upper == "SELECT")
            {
                // DELETE FROM, IS DISTINCT FROM and WITHIN GROUP stay on their line.
                let stays = (upper == "FROM"
                    && ["DELETE", "DISTINCT"].contains(&previous_upper.as_str()))
                    || (upper == "GROUP" && previous_upper == "WITHIN");
                if !stays {
                    newline(&mut out, &stack, 0);
                    broke = true;
                }
            } else if JOIN_STARTS.contains(&upper.as_str())
                && next_text != "("
                && !JOIN_WORDS.contains(&previous_upper.as_str())
            {
                newline(&mut out, &stack, 0);
                broke = true;
            } else if (upper == "AND" || upper == "OR") && CONDITIONS.contains(&clause.as_str()) {
                let level = stack.last_mut().expect("the statement's own level");
                if upper == "AND" && level.between {
                    level.between = false;
                } else {
                    newline(&mut out, &stack, 1);
                    broke = true;
                }
            }
        }
        let at_line_start = out.contains('\n')
            && out.chars().rev().take_while(|it| *it != '\n').all(|it| it == ' ');
        if !broke && index > 0 && !at_line_start {
            let previous_text = previous.map_or("", |it| it.text.as_str());
            if token.kind == TokenKind::LineComment || token.kind == TokenKind::BlockComment {
                if token.spaced {
                    out.push(' ');
                }
            } else if [",", ";", ")", ".", "::"].contains(&token.text.as_str()) {
                // Never a space put before these.
            } else if ["(", ".", "::"].contains(&previous_text) {
                if token.spaced {
                    out.push(' ');
                }
            } else if previous_text == "," || token.spaced {
                out.push(' ');
            }
        }
        // A closing parenthesis of a query: on its own line under its opening's line.
        if token.text == ")" && stack.len() > 1 && stack.last().is_some_and(|it| it.query) {
            stack.pop();
            newline(&mut out, &stack, 0);
            out.push(')');
            continue;
        }
        out.push_str(&token.text);
        if token.kind == TokenKind::LineComment {
            line_comment_open = true;
        }
        match token.text.as_str() {
            "(" => {
                let opens_query = ["SELECT", "WITH"].contains(&next_text.to_uppercase().as_str());
                stack.push(Level { query: opens_query, clause: String::new(), between: false });
                if opens_query {
                    newline(&mut out, &stack, 0);
                }
            }
            ")" => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            "," => {
                if breaks
                    && stack.last().is_some_and(|it| it.clause == "SELECT" || it.clause == "SET")
                {
                    newline(&mut out, &stack, 1);
                }
            }
            _ => {}
        }
        if token.kind == TokenKind::Word && breaks {
            let level = stack.last_mut().expect("the statement's own level");
            if CLAUSES.contains(&upper.as_str())
                || ["ON", "JOIN", "WHERE", "HAVING"].contains(&upper.as_str())
            {
                level.clause = upper.clone();
                level.between = false;
            }
            if upper == "BETWEEN" {
                level.between = true;
            }
        }
    }
    let laid_out = units::trim_space(&out).to_string();
    // Only whitespace moved: the same tokens, in the same order.
    let again = self::tokens(&laid_out, dialect)?;
    let same = again.len() == tokens.len()
        && again.iter().zip(&tokens).all(|(a, b)| a.text == b.text && a.kind == b.kind);
    same.then_some(laid_out)
}

// MARK: Templates

/// A table's statements written out with its real columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Select,
    Insert,
    Update,
    Delete,
}

static PLAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\A[A-Za-z_][A-Za-z0-9_]*\z").expect("a pattern"));

/// `:name` as a placeholder takes it; another name's is `:column_n`.
pub fn placeholder(column: &str, index: usize) -> String {
    if PLAIN.is_match(column) { format!(":{column}") } else { format!(":column_{}", index + 1) }
}

/// `table` already qualified and quoted as the connection writes it; `quote`
/// a column's name likewise. An UPDATE's and a DELETE's WHERE is the key when
/// it is known, else a placeholder condition to write.
pub fn template(
    statement: Template,
    table: &str,
    columns: &[String],
    key: &[String],
    limit: usize,
    quote: impl Fn(&str) -> String,
) -> String {
    let key_columns: Vec<&String> = key.iter().filter(|it| columns.contains(it)).collect();
    let placeholder_of =
        |name: &str| placeholder(name, columns.iter().position(|it| it == name).unwrap_or(0));
    let condition = if key_columns.is_empty() {
        "<condition>".to_string()
    } else {
        key_columns
            .iter()
            .map(|it| format!("{} = {}", quote(it), placeholder_of(it)))
            .collect::<Vec<_>>()
            .join(" AND ")
    };
    match statement {
        Template::Select => {
            let list = if columns.is_empty() {
                "*".to_string()
            } else {
                columns.iter().map(|it| quote(it)).collect::<Vec<_>>().join(",\n    ")
            };
            format!("SELECT {list}\nFROM {table}\nLIMIT {limit};")
        }
        Template::Insert => {
            if columns.is_empty() {
                return format!("INSERT INTO {table} VALUES (<values>);");
            }
            let names = columns.iter().map(|it| quote(it)).collect::<Vec<_>>().join(", ");
            let values = columns
                .iter()
                .enumerate()
                .map(|(at, it)| placeholder(it, at))
                .collect::<Vec<_>>()
                .join(", ");
            format!("INSERT INTO {table} ({names})\nVALUES ({values});")
        }
        Template::Update => {
            let set: Vec<&String> = columns.iter().filter(|it| !key_columns.contains(it)).collect();
            let chosen: Vec<&String> = if set.is_empty() { columns.iter().collect() } else { set };
            let assignments: Vec<String> =
                chosen.iter().map(|it| format!("{} = {}", quote(it), placeholder_of(it))).collect();
            let assigned = if assignments.is_empty() {
                "<column> = <value>".to_string()
            } else {
                assignments.join(",\n    ")
            };
            format!("UPDATE {table}\nSET {assigned}\nWHERE {condition};")
        }
        Template::Delete => format!("DELETE FROM {table}\nWHERE {condition};"),
    }
}
