//! A table of notes: what a `dataview` block asks, in the part of Dataview's
//! language that a table over properties needs, so that the same block reads
//! in Obsidian with the plugin.
//!
//! ```text
//! TABLE [WITHOUT ID] status, due AS "Due", file.folder
//! FROM "Projects" AND #work
//! WHERE status = "open" AND contains(tags, "q4")
//! SORT due ASC, file.name DESC
//! LIMIT 20
//! ```
//!
//! `LIST [field]` lists the notes. A field is a property, in any case, or
//! `file.name`, `file.folder`, `file.path`, `file.tags`, `file.mtime`. FROM
//! takes folders in quotes and tags, joined by AND and OR. WHERE compares with
//! `= != < <= > >=` and `contains(field, "x")`; a field alone is whether it
//! says something and isn't false; `!`, AND, OR and parentheses.

use std::cmp::Ordering;
use std::time::SystemTime;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::code;
use crate::index::Index;
use crate::names::{self, Order};
use crate::parser::Note;
use crate::sort::{Place, Real};
use crate::yaml;

/// The most rows a table has, whatever its LIMIT.
pub const MOST_ROWS: usize = 500;

/// Deeper parentheses are no one's question, and would end the stack.
const DEEPEST: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub is_list: bool,
    pub without_id: bool,
    pub fields: Vec<Field>,
    pub from: Option<Source>,
    pub filter: Option<Expression>,
    pub sort: Vec<Sort>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Folder(String),
    Tag(String),
    And(Box<Source>, Box<Source>),
    Or(Box<Source>, Box<Source>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expression {
    Field(String),
    Value(Value),
    Compare(Box<Expression>, Compare, Box<Expression>),
    Contains(Box<Expression>, Box<Expression>),
    Not(Box<Expression>),
    And(Box<Expression>, Box<Expression>),
    Or(Box<Expression>, Box<Expression>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sort {
    pub field: String,
    pub is_descending: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<String>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    /// More notes answered than a table shows.
    pub is_cut: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    /// The note to open, on the cell that names it.
    pub path: Option<String>,
}

/// The blocks of a note that ask for a table, each with its fence's line and
/// what it asks.
pub fn blocks(text: &str) -> Vec<(usize, &str)> {
    let blocks = code::blocks(text).into_iter();
    let asking = blocks.filter(|block| block.language.eq_ignore_ascii_case("dataview"));
    asking.map(|block| (block.line, &text[block.body])).collect()
}

/// What `text` asks, over the vault; or why it can't be read, for a person.
/// `zone` says when a file changed.
pub fn table(text: &str, index: &Index, zone: &TimeZone) -> Result<Table, String> {
    Ok(Query::parse(text)?.run(index, zone))
}

// Reading

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Number(f64),
    Tag(String),
    Sign(&'static str),
}

impl std::fmt::Display for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Word(word) => f.write_str(word),
            Self::Text(text) => write!(f, "\"{text}\""),
            Self::Number(number) => f.write_str(&yaml::number_text(*number)),
            Self::Tag(tag) => write!(f, "#{tag}"),
            Self::Sign(sign) => f.write_str(sign),
        }
    }
}

const SIGNS: &[&str] = &["!=", "<=", ">=", "==", "=", "<", ">", "!", "(", ")", ","];

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let while_in = |from: usize, is_in: &dyn Fn(char) -> bool| {
            rest[from..].find(|char| !is_in(char)).map_or(rest.len(), |at| from + at)
        };
        let is_letter = |char: char| char.is_alphanumeric();
        let end = if first.is_whitespace() {
            first.len_utf8()
        } else if first == '"' || first == '\'' {
            let (text, end) = quoted(rest, first).ok_or("A quoted text isn't closed.")?;
            tokens.push(Token::Text(text));
            end
        } else if first == '#' {
            let end = while_in(1, &|char| is_letter(char) || "_-/".contains(char));
            tokens.push(Token::Tag(rest[1..end].to_owned()));
            end
        } else if first.is_numeric() {
            let end = while_in(0, &|char| char.is_numeric() || char == '.');
            let next = rest[end..].chars().next();
            // A date or a version is words: 2026-11-28.
            if next.is_some_and(|next| next == '-' || next.is_alphabetic()) {
                let end = while_in(end, &|char| !char.is_whitespace() && !",()".contains(char));
                tokens.push(Token::Word(rest[..end].to_owned()));
                end
            } else {
                let number = rest[..end].parse().map(Token::Number);
                tokens.push(number.unwrap_or_else(|_| Token::Word(rest[..end].to_owned())));
                end
            }
        } else if first.is_alphabetic() || first == '_' {
            let end = while_in(0, &|char| is_letter(char) || "_.-".contains(char));
            tokens.push(Token::Word(rest[..end].to_owned()));
            end
        } else if let Some(sign) = SIGNS.iter().find(|sign| rest.starts_with(**sign)) {
            tokens.push(Token::Sign(if *sign == "==" { "=" } else { sign }));
            sign.len()
        } else {
            return Err(format!("“{first}” isn't understood here."));
        };
        rest = &rest[end..];
    }
    Ok(tokens)
}

/// What is between quotes, and where it ends; `\` takes the next sign as it
/// is.
fn quoted(text: &str, quote: char) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut signs = text.char_indices().skip(1);
    while let Some((at, sign)) = signs.next() {
        if sign == quote {
            return Some((out, at + 1));
        }
        let sign = if sign == '\\' { signs.next()?.1 } else { sign };
        out.push(sign);
    }
    None
}

struct Reader {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token>>,
    depth: usize,
}

impl Reader {
    fn is_at(&mut self, words: &[&str]) -> bool {
        let Some(Token::Word(next)) = self.tokens.peek() else { return false };
        words.iter().any(|word| next.eq_ignore_ascii_case(word))
    }

    fn takes(&mut self, words: &[&str]) -> bool {
        self.is_at(words) && self.tokens.next().is_some()
    }

    fn takes_sign(&mut self, sign: &str) -> bool {
        self.tokens.next_if(|next| matches!(next, Token::Sign(it) if *it == sign)).is_some()
    }

    fn sources(&mut self) -> Result<Source, String> {
        let mut sources = self.source()?;
        loop {
            // From left to right, whichever they are.
            if self.takes(&["AND"]) {
                sources = Source::And(Box::new(sources), Box::new(self.source()?));
            } else if self.takes(&["OR"]) {
                sources = Source::Or(Box::new(sources), Box::new(self.source()?));
            } else {
                return Ok(sources);
            }
        }
    }

    fn source(&mut self) -> Result<Source, String> {
        match self.tokens.next() {
            Some(Token::Text(folder)) => Ok(Source::Folder(folder)),
            Some(Token::Tag(tag)) => Ok(Source::Tag(tag)),
            _ => Err("FROM takes a folder in quotes or a #tag.".to_owned()),
        }
    }

    fn any(&mut self) -> Result<Expression, String> {
        let mut left = self.all()?;
        while self.takes(&["OR"]) {
            left = Expression::Or(Box::new(left), Box::new(self.all()?));
        }
        Ok(left)
    }

    fn all(&mut self) -> Result<Expression, String> {
        let mut left = self.one()?;
        while self.takes(&["AND"]) {
            left = Expression::And(Box::new(left), Box::new(self.one()?));
        }
        Ok(left)
    }

    fn one(&mut self) -> Result<Expression, String> {
        if self.depth == DEEPEST {
            return Err("WHERE nests too deep.".to_owned());
        }
        self.depth += 1;
        let one = self.unnested();
        self.depth -= 1;
        one
    }

    fn unnested(&mut self) -> Result<Expression, String> {
        if self.takes_sign("!") {
            return Ok(Expression::Not(Box::new(self.one()?)));
        }
        if self.takes_sign("(") {
            let inner = self.any()?;
            return if self.takes_sign(")") {
                Ok(inner)
            } else {
                Err("A parenthesis isn't closed.".to_owned())
            };
        }
        let left = self.operand()?;
        let compare = match self.tokens.peek() {
            Some(Token::Sign("=")) => Compare::Equal,
            Some(Token::Sign("!=")) => Compare::NotEqual,
            Some(Token::Sign("<")) => Compare::Less,
            Some(Token::Sign("<=")) => Compare::LessOrEqual,
            Some(Token::Sign(">")) => Compare::Greater,
            Some(Token::Sign(">=")) => Compare::GreaterOrEqual,
            _ => return Ok(left),
        };
        self.tokens.next();
        Ok(Expression::Compare(Box::new(left), compare, Box::new(self.operand()?)))
    }

    fn operand(&mut self) -> Result<Expression, String> {
        let value = match self.tokens.next() {
            Some(Token::Text(text)) => Value::Text(text),
            Some(Token::Number(number)) => Value::Number(number),
            Some(Token::Tag(tag)) => Value::Text(format!("#{tag}")),
            Some(Token::Word(word)) => match &*word.to_lowercase() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                "null" => Value::Null,
                "contains" if self.takes_sign("(") => {
                    let within = self.operand()?;
                    if !self.takes_sign(",") {
                        return Err("contains takes two: contains(tags, \"work\")".to_owned());
                    }
                    let what = self.operand()?;
                    if !self.takes_sign(")") {
                        return Err("contains( isn't closed.".to_owned());
                    }
                    return Ok(Expression::Contains(Box::new(within), Box::new(what)));
                }
                // A date without quotes is its words.
                _ if word.starts_with(char::is_numeric) => Value::Text(word),
                _ => return Ok(Expression::Field(word)),
            },
            _ => {
                return Err(
                    "WHERE compares a field with a value: WHERE status = \"open\"".to_owned()
                );
            }
        };
        Ok(Expression::Value(value))
    }
}

impl Query {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut reader = Reader { tokens: tokens(text)?.into_iter().peekable(), depth: 0 };
        let is_list = reader.takes(&["LIST"]);
        if !is_list && !reader.takes(&["TABLE"]) {
            return Err("A notes table starts with TABLE or LIST.".to_owned());
        }
        let mut query = Self {
            is_list,
            without_id: false,
            fields: Vec::new(),
            from: None,
            filter: None,
            sort: Vec::new(),
            limit: None,
        };
        query.read_fields(&mut reader)?;
        while reader.tokens.peek().is_some() {
            if reader.takes(&["FROM"]) {
                query.from = Some(reader.sources()?);
            } else if reader.takes(&["WHERE"]) {
                query.filter = Some(reader.any()?);
            } else if reader.takes(&["SORT"]) {
                loop {
                    let Some(Token::Word(field)) = reader.tokens.next() else {
                        return Err("SORT takes a field: SORT due ASC".to_owned());
                    };
                    let is_descending = reader.takes(&["DESC", "DESCENDING"]);
                    if !is_descending {
                        reader.takes(&["ASC", "ASCENDING"]);
                    }
                    query.sort.push(Sort { field, is_descending });
                    if !reader.takes_sign(",") {
                        break;
                    }
                }
            } else if reader.takes(&["LIMIT"]) {
                let Some(Token::Number(limit)) = reader.tokens.next() else {
                    return Err("LIMIT takes a number.".to_owned());
                };
                query.limit = Some((limit as usize).min(MOST_ROWS));
            } else if let Some(token) = reader.tokens.next() {
                return Err(format!(
                    "“{token}” isn't understood here: FROM, WHERE, SORT or LIMIT."
                ));
            }
        }
        Ok(query)
    }

    fn read_fields(&mut self, reader: &mut Reader) -> Result<(), String> {
        const CLAUSES: &[&str] = &["FROM", "WHERE", "SORT", "LIMIT"];
        if self.is_list {
            if !reader.is_at(CLAUSES)
                && let Some(Token::Word(name)) =
                    reader.tokens.next_if(|next| matches!(next, Token::Word(_)))
            {
                self.fields.push(Field { title: name.clone(), name });
            }
            return Ok(());
        }
        if reader.takes(&["WITHOUT"]) {
            if !reader.takes(&["ID"]) {
                return Err("WITHOUT is followed by ID.".to_owned());
            }
            self.without_id = true;
        }
        while reader.tokens.peek().is_some() && !reader.is_at(CLAUSES) {
            let Some(Token::Word(name)) = reader.tokens.next() else {
                return Err("TABLE lists fields: TABLE status, due".to_owned());
            };
            let title = if reader.takes(&["AS"]) {
                match reader.tokens.next() {
                    Some(Token::Text(title) | Token::Word(title)) => title,
                    _ => return Err("AS takes the column's title.".to_owned()),
                }
            } else {
                name.clone()
            };
            self.fields.push(Field { name, title });
            if !reader.takes_sign(",") {
                break;
            }
        }
        Ok(())
    }

    // Running

    pub fn run(&self, index: &Index, zone: &TimeZone) -> Table {
        let mut rows: Vec<Row<'_>> = index
            .notes()
            .filter_map(|path| Some(Row { path, note: index.note(path)?, index, zone }))
            .filter(|row| self.from.as_ref().is_none_or(|from| row.is_from(from)))
            .filter(|row| self.filter.as_ref().is_none_or(|filter| row.value(filter).is_true()))
            .collect();
        if !self.sort.is_empty() {
            // Notes that are alike stay in the index's order, by path.
            rows.sort_by_cached_key(|row| {
                let keys = self.sort.iter();
                keys.map(|sort| row.field(&sort.field).place().directed(sort.is_descending))
                    .collect::<Vec<_>>()
            });
        }
        let most = self.limit.unwrap_or(MOST_ROWS);
        let is_cut = rows.len() > most && most == MOST_ROWS;
        let has_id = self.is_list || !self.without_id;
        let id = has_id.then(|| "File".to_owned());
        let cells = |row: &Row<'_>| {
            let id = has_id.then(|| Cell {
                text: names::stem(row.path).to_owned(),
                path: Some(row.path.to_owned()),
            });
            let fields = self.fields.iter();
            let fields =
                fields.map(|it| Cell { text: row.field(&it.name).to_string(), path: None });
            id.into_iter().chain(fields).collect()
        };
        Table {
            columns: id.into_iter().chain(self.fields.iter().map(|it| it.title.clone())).collect(),
            rows: rows.iter().take(most).map(cells).collect(),
            is_cut,
        }
    }
}

struct Row<'a> {
    path: &'a str,
    note: &'a Note,
    index: &'a Index,
    zone: &'a TimeZone,
}

impl Row<'_> {
    fn field(&self, name: &str) -> Value {
        match &*name.to_lowercase() {
            "file.name" => Value::Text(names::stem(self.path).to_owned()),
            "file.folder" => Value::Text(names::folder(self.path).to_owned()),
            "file.path" => Value::Text(self.path.to_owned()),
            "file.tags" => {
                Value::List(self.note.all_tags().iter().map(|tag| format!("#{tag}")).collect())
            }
            "file.mtime" => {
                let modified =
                    self.index.facts(self.path).and_then(|it| changed(it.modified, self.zone));
                modified.map_or(Value::Null, Value::Text)
            }
            _ => match self.note.property(name) {
                None | Some(yaml::Value::Null) => Value::Null,
                Some(yaml::Value::Bool(is_set)) => Value::Bool(*is_set),
                Some(yaml::Value::List(items)) => {
                    Value::List(items.iter().map(ToString::to_string).collect())
                }
                Some(other) => {
                    other.as_f64().map_or_else(|| Value::Text(other.to_string()), Value::Number)
                }
            },
        }
    }

    fn is_from(&self, from: &Source) -> bool {
        match from {
            Source::Folder(folder) => {
                let folder = folder.trim_matches('/');
                names::is_within(self.path, folder)
                    || names::without_md(self.path) == names::without_md(folder)
            }
            Source::Tag(tag) => {
                let tag = names::key(tag);
                self.note.tags.iter().any(|it| names::is_within(&names::key(&it.name), &tag))
            }
            Source::And(one, other) => self.is_from(one) && self.is_from(other),
            Source::Or(one, other) => self.is_from(one) || self.is_from(other),
        }
    }

    fn value(&self, expression: &Expression) -> Value {
        let is_true = |it: &Expression| self.value(it).is_true();
        Value::Bool(match expression {
            Expression::Field(name) => return self.field(name),
            Expression::Value(value) => return value.clone(),
            Expression::Not(inner) => !is_true(inner),
            Expression::And(one, other) => is_true(one) && is_true(other),
            Expression::Or(one, other) => is_true(one) || is_true(other),
            Expression::Contains(within, what) => {
                let what = names::key(&self.value(what).to_string());
                match self.value(within) {
                    Value::List(items) => items.iter().any(|item| {
                        names::key(item).trim_start_matches('#') == what.trim_start_matches('#')
                    }),
                    other => names::key(&other.to_string()).contains(&what),
                }
            }
            Expression::Compare(one, how, other) => {
                let order = self.value(one).compared(&self.value(other));
                match how {
                    Compare::Equal => order.is_eq(),
                    Compare::NotEqual => order.is_ne(),
                    Compare::Less => order.is_lt(),
                    Compare::LessOrEqual => order.is_le(),
                    Compare::Greater => order.is_gt(),
                    Compare::GreaterOrEqual => order.is_ge(),
                }
            }
        })
    }
}

/// When a file changed, once that is known.
fn changed(at: SystemTime, zone: &TimeZone) -> Option<String> {
    let at = Timestamp::try_from(at).ok().filter(|at| *at != Timestamp::UNIX_EPOCH)?;
    Some(at.to_zoned_datetime(zone.clone()).strftime("%Y-%m-%d %H:%M").to_string())
}

impl Value {
    fn is_true(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(is_true) => *is_true,
            Self::Number(number) => *number != 0.0,
            Self::Text(text) => !text.is_empty(),
            Self::List(items) => !items.is_empty(),
        }
    }

    /// A number, one written as words too.
    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Text(text) => text.parse().ok(),
            _ => None,
        }
        .filter(|number| number.is_finite())
    }

    fn place(&self) -> Place {
        match self.number() {
            _ if *self == Self::Null => Place::Nothing,
            Some(number) => Place::Number(Real(number)),
            None => Place::Words(Order::of(&self.to_string())),
        }
    }

    /// Numbers by their value, the rest as names; null after all.
    fn compared(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Null, Self::Null) => Ordering::Equal,
            (Self::Null, _) => Ordering::Greater,
            (_, Self::Null) => Ordering::Less,
            _ => {
                if let (Some(one), Some(other)) = (self.number(), other.number()) {
                    return one.total_cmp(&other);
                }
                let order = |value: &Self| Order::of(&names::composed(&value.to_string()));
                order(self).cmp(&order(other))
            }
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Null => Ok(()),
            Self::Bool(is_true) => write!(f, "{is_true}"),
            Self::Number(number) => f.write_str(&yaml::number_text(*number)),
            Self::Text(text) => f.write_str(text),
            Self::List(items) => f.write_str(&items.join(", ")),
        }
    }
}
