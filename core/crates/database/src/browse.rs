//! Browsing a table (Swift's `TableBrowse`, `BrowseRefusal`, `CellCondition`
//! and `SQLDialect`'s references): a one-table SELECT whose WHERE and ORDER
//! BY are written again in place — the filter bar's and a header click's
//! work. What it reads is what [`EditableQuery`] takes, read more strictly:
//! a statement it isn't sure of is refused, and every one it writes is read
//! again and must say what was asked, everything else as it was. A cell
//! becomes a condition on its column only where the text shown is its value.
//!
//! Places are UTF-16, as the scanner's are and the Swift app's `NSRange`s.

use std::sync::LazyLock;

use regex::Regex;

use crate::dialect::{Dialect, Engine, TableName};
use crate::editing::{EditableQuery, is_reserved};
use crate::scanner::{self, Kind, Refusal, Token};

/// Why a filter or a sort isn't run — said at the bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowseRefusal {
    Scan(Refusal),
    Semicolon,
    LineComment,
    OnlyAComment,
    Parenthesis,
    Locks,
    Writes,
    Rownum,
    Unreadable,
    /// The word that starts another clause, as written.
    Clause(String),
    Said(String),
}

impl BrowseRefusal {
    pub fn message(&self) -> String {
        match self {
            BrowseRefusal::Scan(Refusal::OpenString) => {
                "A quote is left open: close it with '.".into()
            }
            BrowseRefusal::Scan(Refusal::OpenName) => "A quoted name is left open.".into(),
            BrowseRefusal::Scan(Refusal::OpenComment) => {
                "A comment is left open: close it with */.".into()
            }
            BrowseRefusal::Scan(Refusal::VersionedComment) => {
                "The server would run what is inside /*! … */: leave it out.".into()
            }
            BrowseRefusal::Scan(Refusal::Ambiguous(what)) => {
                format!("Not read safely: it has {what}. Write it in the console.")
            }
            BrowseRefusal::Semicolon => {
                "A filter is one condition: a ; would end the statement.".into()
            }
            BrowseRefusal::LineComment => {
                "A -- comment would take the rest of the statement with it: use /* … */.".into()
            }
            BrowseRefusal::OnlyAComment => "Only a comment: there is no condition in it.".into(),
            BrowseRefusal::Parenthesis => "Its parentheses don't pair up.".into(),
            BrowseRefusal::Locks => "It would lock the rows it reads: a filter only reads.".into(),
            BrowseRefusal::Writes => "It would change rows: a filter only reads.".into(),
            BrowseRefusal::Rownum => {
                "Oracle counts ROWNUM before it sorts: write it in the console.".into()
            }
            BrowseRefusal::Clause(word) => format!(
                "{} starts another clause: a filter is only what follows WHERE. A column of that name goes in quotes.",
                word.to_uppercase()
            ),
            BrowseRefusal::Unreadable => {
                "The statement can't be written again safely: change it in the console.".into()
            }
            BrowseRefusal::Said(words) => words.clone(),
        }
    }
}

/// One of ORDER BY's, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortItem {
    pub text: String,
    /// The column it names; none for an expression, a position.
    pub column: Option<String>,
    pub quoted: bool,
    pub ascending: bool,
    /// Its name as written, and what follows its direction (NULLS LAST).
    name_text: String,
    nulls: String,
}

impl SortItem {
    fn plain(text: String) -> SortItem {
        SortItem {
            text,
            column: None,
            quoted: false,
            ascending: true,
            name_text: String::new(),
            nulls: String::new(),
        }
    }

    /// A header click's: the column quoted, its direction.
    pub fn make(column: &str, ascending: bool, dialect: Dialect) -> SortItem {
        let name = column_reference(dialect, column);
        SortItem {
            text: format!("{name}{}", if ascending { "" } else { " DESC" }),
            column: Some(column.to_owned()),
            quoted: true,
            ascending,
            name_text: name,
            nulls: String::new(),
        }
    }

    fn turned(&self, ascending: bool) -> SortItem {
        SortItem {
            ascending,
            text: format!(
                "{}{}{}",
                self.name_text,
                if ascending { "" } else { " DESC" },
                self.nulls
            ),
            ..self.clone()
        }
    }
}

/// Which way a header sorts next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Ascending,
    Descending,
    None,
}

impl Direction {
    /// Its name as Swift spells the case.
    pub fn name(self) -> &'static str {
        match self {
            Direction::Ascending => "ascending",
            Direction::Descending => "descending",
            Direction::None => "none",
        }
    }
}

/// A one-table SELECT, read for its WHERE and ORDER BY.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableBrowse {
    pub statement: String,
    pub dialect: Dialect,
    pub table: TableName,
    /// The WHERE's expression on one line; "" for none.
    pub filter: String,
    pub sort: Vec<SortItem>,
    /// What follows them, as written: LIMIT 100.
    tail: String,
    /// Whether the filter has an OR a condition joined to it would fall into.
    filter_needs_parentheses: bool,
    /// WHERE's keyword to its last token, and the expression alone.
    where_range: Option<(usize, usize)>,
    filter_range: Option<(usize, usize)>,
    order_range: Option<(usize, usize)>,
    sort_range: Option<(usize, usize)>,
    /// Where a WHERE goes when there is none: after the table and its alias.
    table_end: usize,
    /// A clause a line, as the statement is laid out.
    multiline: bool,
}

/// Clauses that may follow a WHERE or an ORDER BY.
const ENDERS: [&str; 4] = ["ORDER", "LIMIT", "OFFSET", "FETCH"];
const LIMIT_WORDS: [&str; 13] = [
    "LIMIT", "OFFSET", "FETCH", "FIRST", "NEXT", "ROW", "ROWS", "ONLY", "ALL", "NULL", "PERCENT",
    "WITH", "TIES",
];

/// Words at the top level that make it another statement than this one
/// knows, by engine — a name one engine keeps is a column to the next.
fn stops(engine: Engine) -> Vec<&'static str> {
    let mut words = vec![
        "WHERE",
        "ORDER",
        "LIMIT",
        "OFFSET",
        "FETCH",
        "GROUP",
        "HAVING",
        "UNION",
        "INTERSECT",
        "EXCEPT",
        "WINDOW",
        "FOR",
        "INTO",
        "JOIN",
        "NATURAL",
        "CROSS",
        "LATERAL",
        "SELECT",
        "WITH",
        "RETURNING",
        "USING",
        "ON",
    ];
    words.extend_from_slice(match engine {
        Engine::Mysql | Engine::Mariadb => &["LOCK", "PROCEDURE"][..],
        Engine::Clickhouse => &["SETTINGS", "FORMAT", "PREWHERE", "QUALIFY", "SAMPLE", "PARALLEL"],
        Engine::Oracle => &["MINUS", "CONNECT", "START", "MODEL"],
        Engine::Redshift => &["MINUS", "QUALIFY", "CONNECT", "START"],
        Engine::Duckdb => &["QUALIFY", "SAMPLE", "TABLESAMPLE"],
        Engine::Bigquery => &["QUALIFY", "TABLESAMPLE"],
        Engine::Postgres => &["TABLESAMPLE"],
        Engine::Sqlite => &["INDEXED"],
    });
    words
}

fn opens(text: &str) -> bool {
    matches!(text, "(" | "[" | "{")
}

fn closes(text: &str) -> bool {
    matches!(text, ")" | "]" | "}")
}

impl TableBrowse {
    /// The statement read, or none where it isn't one table's rows read plainly.
    pub fn parse(statement: &str, dialect: Dialect) -> Option<TableBrowse> {
        let query = EditableQuery::parse(statement).ok()?;
        let all = scanner::tokens(statement, dialect).ok()?;
        let mut tokens: Vec<&Token> = all.iter().filter(|it| !it.is_comment()).collect();
        while tokens.last().is_some_and(|it| it.text == ";") {
            tokens.pop();
        }
        if tokens.iter().any(|it| it.text == ";") {
            return None;
        }
        let units: Vec<u16> = statement.encode_utf16().collect();
        let keyword = |index: usize| tokens.get(index).map(|it| it.keyword()).unwrap_or_default();
        let text = |index: usize| tokens.get(index).map_or("", |it| it.text.as_str());
        let is_name = |index: usize| {
            tokens.get(index).is_some_and(|it| {
                it.kind == Kind::Name || (it.kind == Kind::Word && !is_reserved(&it.keyword()))
            })
        };
        if keyword(0) != "SELECT" {
            return None;
        }
        let mut at = 1;
        // The select list: `*`, names, `t.name`, `t.*`.
        loop {
            if text(at) == "*" {
                at += 1;
            } else {
                if !is_name(at) {
                    return None;
                }
                at += 1;
                if text(at) == "." {
                    if !(text(at + 1) == "*" || is_name(at + 1)) {
                        return None;
                    }
                    at += 2;
                }
            }
            if text(at) != "," {
                break;
            }
            at += 1;
        }
        if keyword(at) != "FROM" {
            return None;
        }
        let multiline = units[tokens[at - 1].range.end..tokens[at].range.start].contains(&0x0A);
        at += 1;
        if !is_name(at)
            || ["ONLY", "LATERAL", "TABLE", "UNNEST", "VALUES", "FINAL"]
                .contains(&keyword(at).as_str())
        {
            return None;
        }
        at += 1;
        if text(at) == "." {
            if !tokens.get(at + 1).is_some_and(|it| matches!(it.kind, Kind::Name | Kind::Word)) {
                return None;
            }
            at += 2;
        }
        let stops = stops(dialect.engine);
        let stop = |word: &str| stops.contains(&word);
        let clickhouse = dialect.engine == Engine::Clickhouse;
        if keyword(at) == "AS" {
            if !is_name(at + 1) || stop(&keyword(at + 1)) {
                return None;
            }
            at += 2;
        } else if is_name(at) && !stop(&keyword(at)) && !(clickhouse && keyword(at) == "FINAL") {
            at += 1;
        }
        if clickhouse && keyword(at) == "FINAL" {
            at += 1;
        }
        let table_end = tokens[at - 1].range.end;

        // From `start`, the first index at the top level that starts another clause.
        let clause_end = |start: usize| -> Option<usize> {
            let mut depth = 0i64;
            let mut index = start;
            while index < tokens.len() {
                let piece = text(index);
                if opens(piece) {
                    depth += 1;
                } else if closes(piece) {
                    depth -= 1;
                    if depth < 0 {
                        return None;
                    }
                } else {
                    let word = keyword(index);
                    if depth == 0 && ENDERS.contains(&word.as_str()) {
                        return Some(index);
                    }
                    if depth == 0 && stop(&word) {
                        return None;
                    }
                    // IS DISTINCT FROM alone: any other FROM is another statement's.
                    let before = if index > 0 { keyword(index - 1) } else { String::new() };
                    if depth == 0 && word == "FROM" && before != "DISTINCT" {
                        return None;
                    }
                }
                index += 1;
            }
            (depth == 0).then_some(index)
        };
        let span = |from: usize, to: usize| (tokens[from].range.start, tokens[to - 1].range.end);
        let one_line = |(start, end): (usize, usize)| {
            one_line(all.iter().filter(|it| it.range.start >= start && it.range.end <= end))
        };

        let mut browse = TableBrowse {
            statement: statement.to_owned(),
            dialect,
            table: query.table,
            filter: String::new(),
            sort: Vec::new(),
            tail: String::new(),
            filter_needs_parentheses: false,
            where_range: None,
            filter_range: None,
            order_range: None,
            sort_range: None,
            table_end,
            multiline,
        };
        if keyword(at) == "WHERE" {
            let end = clause_end(at + 1).filter(|end| *end > at + 1)?;
            let body = &tokens[at + 1..end];
            // Oracle's ROWNUM is counted before the sort: sorted there, its rows would be others.
            if dialect.engine == Engine::Oracle && body.iter().any(|it| it.keyword() == "ROWNUM") {
                return None;
            }
            browse.where_range = Some(span(at, end));
            let range = span(at + 1, end);
            browse.filter_range = Some(range);
            browse.filter = one_line(range);
            browse.filter_needs_parentheses = has_loose_or(body);
            at = end;
        }
        if keyword(at) == "ORDER" {
            if keyword(at + 1) != "BY" {
                return None;
            }
            let end = clause_end(at + 2).filter(|end| *end > at + 2)?;
            let mut depth = 0i64;
            let mut start = at + 2;
            for index in (at + 2)..=end {
                let piece = if index < end { text(index) } else { "," };
                if opens(piece) {
                    depth += 1;
                }
                if closes(piece) {
                    depth -= 1;
                }
                if piece != "," || depth != 0 {
                    continue;
                }
                if index <= start {
                    return None;
                }
                let item = sort_item(&tokens[start..index], one_line(span(start, index)));
                // ORDER BY ALL is every column, not one beside another.
                if item.column.as_deref().is_some_and(|it| it.to_uppercase() == "ALL")
                    && !item.quoted
                {
                    return None;
                }
                browse.sort.push(item);
                start = index + 1;
            }
            browse.order_range = Some(span(at, end));
            browse.sort_range = Some(span(at + 2, end));
            at = end;
        }
        // Only the row limits may follow.
        if at < tokens.len() {
            if !ENDERS.contains(&keyword(at).as_str()) || keyword(at) == "ORDER" {
                return None;
            }
            for index in at..tokens.len() {
                let token = tokens[index];
                let placeholder =
                    index > at && tokens[index - 1].text == ":" && token.kind == Kind::Word;
                let fits = token.kind == Kind::Number
                    || [",", ":"].contains(&token.text.as_str())
                    || token.text.starts_with('$')
                    || LIMIT_WORDS.contains(&token.keyword().as_str())
                    || placeholder;
                if !fits {
                    return None;
                }
            }
            browse.tail = one_line(span(at, tokens.len()));
        }
        Some(browse)
    }

    // MARK: The filter

    /// The statement with `expression` as its WHERE — or none, for an empty
    /// one. Refused, with why, when it would be more than a condition.
    pub fn filtered(&self, expression: &str) -> Result<TableBrowse, BrowseRefusal> {
        let condition = condition(expression, self.dialect)?;
        if condition == self.filter {
            return Ok(self.clone());
        }
        self.rewritten(Some(&condition), None)
    }

    /// The statement with a condition added to its WHERE (Filter by This Value).
    pub fn adding(&self, condition: &str) -> Result<TableBrowse, BrowseRefusal> {
        if self.filter.is_empty() {
            return self.filtered(condition);
        }
        // Asked again: it is there already.
        if self.filter == condition
            || (!self.filter_needs_parentheses
                && self.filter.ends_with(&format!(" AND {condition}")))
        {
            return Ok(self.clone());
        }
        let filter = if self.filter_needs_parentheses {
            format!("({})", self.filter)
        } else {
            self.filter.clone()
        };
        self.filtered(&format!("{filter} AND {condition}"))
    }

    // MARK: The sort

    /// Which of the sort's items is `column`'s.
    pub fn sort_index(&self, column: &str) -> Option<usize> {
        self.sort.iter().position(|it| it.column.as_deref() == Some(column)).or_else(|| {
            self.sort.iter().position(|item| match &item.column {
                Some(name) if !item.quoted || folds_quoted_names(self.dialect) => {
                    case_insensitive_same(name, column)
                }
                _ => false,
            })
        })
    }

    /// What a header click does next to a column: ascending, descending, none
    /// — ascending again when it sorts after another.
    pub fn next_direction(&self, column: &str) -> Direction {
        match self.sort_index(column) {
            Some(0) if self.sort[0].ascending => Direction::Descending,
            Some(0) => Direction::None,
            _ => Direction::Ascending,
        }
    }

    /// The statement sorted by `column` first. The person's own ORDER BY stays
    /// after it; `replacing`, the column a header click put there before, goes.
    pub fn sorted(
        &self,
        column: &str,
        direction: Direction,
        replacing: Option<&str>,
    ) -> Result<TableBrowse, BrowseRefusal> {
        let index = self.sort_index(column);
        let existing = index.map(|it| self.sort[it].clone());
        let mut drop = Vec::new();
        drop.extend(index);
        if let Some(replacing) = replacing
            && replacing != column
            && self.sort_index(replacing) == Some(0)
        {
            drop.push(0);
        }
        let mut items: Vec<SortItem> = self
            .sort
            .iter()
            .enumerate()
            .filter(|(at, _)| !drop.contains(at))
            .map(|(_, item)| item.clone())
            .collect();
        if direction != Direction::None {
            let ascending = direction == Direction::Ascending;
            let item = match existing {
                Some(existing) => existing.turned(ascending),
                None => SortItem::make(column, ascending, self.dialect),
            };
            items.insert(0, item);
        }
        self.rewritten(None, Some(&items))
    }

    /// The statement without its ORDER BY.
    pub fn unsorted(&self) -> Result<TableBrowse, BrowseRefusal> {
        self.rewritten(None, Some(&[]))
    }

    // MARK: Writing

    /// The statement with its clauses replaced (none: kept, byte for byte),
    /// read again: what it says now must be what was asked.
    fn rewritten(
        &self,
        filter: Option<&str>,
        sort: Option<&[SortItem]>,
    ) -> Result<TableBrowse, BrowseRefusal> {
        let mut text: Vec<u16> = self.statement.encode_utf16().collect();
        let gap = if self.multiline { "\n" } else { " " };
        let splice = |text: &mut Vec<u16>, (start, end): (usize, usize), with: &str| {
            text.splice(start..end, with.encode_utf16());
        };
        // The later clause first: the earlier one's place holds.
        if let Some(sort) = sort {
            let list = sort.iter().map(|it| it.text.as_str()).collect::<Vec<_>>().join(", ");
            if let (Some(order), Some(range)) = (self.order_range, self.sort_range) {
                if sort.is_empty() {
                    self.remove(order, &mut text);
                } else {
                    splice(&mut text, range, &list);
                }
            } else if !sort.is_empty() {
                let at = self.where_range.map_or(self.table_end, |it| it.1);
                splice(&mut text, (at, at), &format!("{gap}ORDER BY {list}"));
            }
        }
        if let Some(filter) = filter {
            if let (Some(clause), Some(range)) = (self.where_range, self.filter_range) {
                if filter.is_empty() {
                    self.remove(clause, &mut text);
                } else {
                    splice(&mut text, range, filter);
                }
            } else if !filter.is_empty() {
                splice(
                    &mut text,
                    (self.table_end, self.table_end),
                    &format!("{gap}WHERE {filter}"),
                );
            }
        }
        let written = String::from_utf16_lossy(&text);
        let read = TableBrowse::parse(&written, self.dialect).ok_or(BrowseRefusal::Unreadable)?;
        let texts = |items: &[SortItem]| items.iter().map(|it| it.text.clone()).collect::<Vec<_>>();
        let same = read.table == self.table
            && read.tail == self.tail
            && read.filter == filter.unwrap_or(&self.filter)
            && texts(&read.sort) == texts(sort.unwrap_or(&self.sort));
        if same { Ok(read) } else { Err(BrowseRefusal::Unreadable) }
    }

    /// A clause out with the space before it — kept after a `--` comment,
    /// whose line it ends.
    fn remove(&self, (from, to): (usize, usize), text: &mut Vec<u16>) {
        let mut start = from;
        let mut end = to;
        let space = |unit: u16| char::from_u32(u32::from(unit)).is_some_and(char::is_whitespace);
        while start > 0 && space(text[start - 1]) {
            start -= 1;
        }
        let after_comment = scanner::tokens(&self.statement, self.dialect).is_ok_and(|tokens| {
            tokens.iter().any(|it| it.kind == Kind::LineComment && it.range.end == start)
        });
        if after_comment {
            start = from;
            // The clause's own line goes, not left empty.
            if start > 0 && text[start - 1] == 0x0A && end < text.len() && text[end] == 0x0A {
                end += 1;
            }
        }
        text.drain(start..end);
    }
}

/// An expression on one line, when it is one condition and nothing else.
pub fn condition(expression: &str, dialect: Dialect) -> Result<String, BrowseRefusal> {
    let mut tokens = scanner::tokens(expression, dialect).map_err(BrowseRefusal::Scan)?;
    // `WHERE total > 5`, typed whole.
    if tokens.first().is_some_and(|it| it.keyword() == "WHERE") {
        tokens.remove(0);
    }
    if tokens.is_empty() {
        return Ok(String::new());
    }
    let words: Vec<&Token> = tokens.iter().filter(|it| !it.is_comment()).collect();
    if words.is_empty() {
        return Err(if tokens[0].kind == Kind::LineComment {
            BrowseRefusal::LineComment
        } else {
            BrowseRefusal::OnlyAComment
        });
    }
    if words.iter().any(|it| it.text == ";") {
        return Err(BrowseRefusal::Semicolon);
    }
    if tokens.iter().any(|it| it.kind == Kind::LineComment) {
        return Err(BrowseRefusal::LineComment);
    }
    let mut stops = stops(dialect.engine);
    stops.push("FROM");
    let mut open: Vec<&str> = Vec::new();
    for (index, token) in words.iter().enumerate() {
        let next = words.get(index + 1).map(|it| it.keyword()).unwrap_or_default();
        let piece = token.text.as_str();
        if opens(piece) {
            open.push(piece);
        } else if closes(piece) {
            let pair = match piece {
                ")" => "(",
                "]" => "[",
                _ => "{",
            };
            if open.pop() != Some(pair) {
                return Err(BrowseRefusal::Parenthesis);
            }
        }
        let keyword = token.keyword();
        let distinct_from =
            keyword == "FROM" && index > 0 && words[index - 1].keyword() == "DISTINCT";
        if open.is_empty() && stops.contains(&keyword.as_str()) && !distinct_from {
            return Err(BrowseRefusal::Clause(token.text.clone()));
        }
        // Inside a subquery too: a new table or file, rows locked or written.
        if keyword == "INTO" {
            return Err(BrowseRefusal::Clause(token.text.clone()));
        }
        if keyword == "FOR" && ["UPDATE", "SHARE", "NO", "KEY"].contains(&next.as_str()) {
            return Err(BrowseRefusal::Locks);
        }
        if keyword == "LOCK" && next == "IN" {
            return Err(BrowseRefusal::Locks);
        }
        if piece == "(" && ["INSERT", "UPDATE", "DELETE", "MERGE"].contains(&next.as_str()) {
            return Err(BrowseRefusal::Writes);
        }
        if dialect.engine == Engine::Oracle && keyword == "ROWNUM" {
            return Err(BrowseRefusal::Rownum);
        }
    }
    if !open.is_empty() {
        return Err(BrowseRefusal::Parenthesis);
    }
    // A comment at either end belongs to nothing: the clause ends at its last word.
    let first = tokens.iter().position(|it| !it.is_comment()).unwrap_or(0);
    let last = tokens.iter().rposition(|it| !it.is_comment()).map_or(0, |it| it + 1);
    Ok(one_line(tokens[first..last].iter()))
}

fn sort_item(tokens: &[&Token], text: String) -> SortItem {
    let mut item = SortItem::plain(text);
    let Some(first) = tokens.first().filter(|it| it.name.is_some()) else { return item };
    let mut named = *first;
    let mut at = 1;
    if tokens.len() > 2 && tokens[1].text == "." && tokens[2].name.is_some() {
        named = tokens[2];
        at = 3;
    }
    let name_text: String = tokens[..at].iter().map(|it| it.text.as_str()).collect();
    let mut ascending = true;
    if at < tokens.len() && ["ASC", "DESC"].contains(&tokens[at].keyword().as_str()) {
        ascending = tokens[at].keyword() == "ASC";
        at += 1;
    }
    let mut nulls = String::new();
    if at + 1 < tokens.len()
        && tokens[at].keyword() == "NULLS"
        && ["FIRST", "LAST"].contains(&tokens[at + 1].keyword().as_str())
    {
        nulls = format!(" {} {}", tokens[at].text, tokens[at + 1].text);
        at += 2;
    }
    if at != tokens.len() {
        return item;
    }
    item.column = named.name.clone();
    item.quoted = named.kind == Kind::Name;
    item.ascending = ascending;
    item.name_text = name_text;
    item.nulls = nulls;
    item
}

/// An OR at the top level (or what binds as loosely): AND after it would
/// take only its last part.
fn has_loose_or(tokens: &[&Token]) -> bool {
    let mut depth = 0i64;
    for (index, token) in tokens.iter().enumerate() {
        if opens(&token.text) {
            depth += 1;
        }
        if closes(&token.text) {
            depth -= 1;
        }
        if depth != 0 {
            continue;
        }
        if ["OR", "XOR", "CASE"].contains(&token.keyword().as_str()) {
            return true;
        }
        // MySQL's `||` is an OR; `:=` binds loosest of all.
        if token.text == "|"
            && index > 0
            && tokens[index - 1].text == "|"
            && tokens[index - 1].range.end == token.range.start
        {
            return true;
        }
        if token.text == "=" && index > 0 && tokens[index - 1].text == ":" {
            return true;
        }
    }
    false
}

/// Foundation's `.whitespaces`: spaces and tabs, no line ends.
fn is_horizontal_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

/// Swift's `Character.isNewline`, for the characters a line may end with.
fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Tokens on one line: every space between them one space, a `--` comment a
/// `/* … */` — or it would take what follows with it.
fn one_line<'a>(tokens: impl Iterator<Item = &'a Token>) -> String {
    let mut out = String::new();
    let mut end: Option<usize> = None;
    for token in tokens {
        let text = match token.kind {
            Kind::LineComment => {
                let words =
                    token.text.trim_start_matches(['-', '#']).trim_matches(is_horizontal_space);
                if words.is_empty() || words.contains("*/") || words.contains("/*") {
                    continue;
                }
                format!("/* {words} */")
            }
            Kind::BlockComment => token
                .text
                .split(is_newline)
                .filter(|it| !it.is_empty())
                .map(|it| it.trim_matches(is_horizontal_space))
                .collect::<Vec<_>>()
                .join(" "),
            _ => token.text.clone(),
        };
        if let Some(end) = end
            && (token.range.start > end || token.kind == Kind::LineComment)
        {
            out.push(' ');
        }
        out.push_str(&text);
        end = Some(token.range.end);
    }
    out
}

/// Foundation's `caseInsensitiveCompare` saying two names are the same:
/// folded as Unicode folds case (ß and SS alike).
fn case_insensitive_same(a: &str, b: &str) -> bool {
    a.to_lowercase().to_uppercase() == b.to_lowercase().to_uppercase()
}

/// The columns the word before the caret may be the start of, those it
/// starts first; nothing in a string, a comment or a quoted name. The word
/// typed, and the columns.
pub fn completion(
    before: &str,
    columns: &[String],
    dialect: Dialect,
) -> Option<(String, Vec<String>)> {
    let tokens = scanner::tokens(before, dialect).ok()?;
    let last = tokens.last()?;
    if last.kind != Kind::Word || last.range.end != before.encode_utf16().count() {
        return None;
    }
    let typed = last.text.clone();
    let lowered = typed.to_lowercase();
    let starts: Vec<String> =
        columns.iter().filter(|it| it.to_lowercase().starts_with(&lowered)).cloned().collect();
    let holds = columns
        .iter()
        .filter(|it| !starts.contains(it) && it.to_lowercase().contains(&lowered))
        .cloned();
    let found: Vec<String> = starts.iter().cloned().chain(holds).collect();
    // Written whole already: nothing to offer, so ↩ runs the filter.
    if found.is_empty() || found.iter().any(|it| plain_reference(dialect, it) == typed) {
        return None;
    }
    Some((typed, found))
}

// MARK: Names

/// Whether two quoted names that differ in case are the same column.
pub fn folds_quoted_names(dialect: Dialect) -> bool {
    match dialect.engine {
        Engine::Mysql
        | Engine::Mariadb
        | Engine::Sqlite
        | Engine::Duckdb
        | Engine::Bigquery
        | Engine::Redshift => true,
        Engine::Postgres | Engine::Oracle | Engine::Clickhouse => false,
    }
}

/// A result's column as a condition or a sort names it: quoted — but a row's
/// own address, which is no column's name.
pub fn column_reference(dialect: Dialect, name: &str) -> String {
    if dialect.engine == Engine::Sqlite
        && ["rowid", "_rowid_", "oid"].contains(&name.to_lowercase().as_str())
    {
        return name.to_owned();
    }
    if dialect.engine == Engine::Oracle && name == "ROWID" {
        return name.to_owned();
    }
    dialect.identifier(name)
}

static ORACLE_PLAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Z][A-Z0-9_]*$").expect("a pattern"));
static POSTGRES_PLAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z_][a-z0-9_]*$").expect("a pattern"));
static PLAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").expect("a pattern"));
static NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^-?(0|[1-9][0-9]*)(\.[0-9]+)?$").expect("a pattern"));
static WHOLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^-?(0|[1-9][0-9]{0,17})$").expect("a pattern"));
static BLOB_SIZE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^<[0-9]+ bytes>$").expect("a pattern"));
static BIGQUERY_TYPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9_(), ]*$").expect("a pattern"));

/// Words some engine keeps for itself: a column called one is quoted.
const WORDS: &[&str] = &[
    "ALTER",
    "ANALYZE",
    "AND",
    "ANY",
    "ARRAY",
    "ASC",
    "BETWEEN",
    "BOTH",
    "BY",
    "CHECK",
    "COLLATE",
    "COLUMN",
    "COMMENT",
    "CONSTRAINT",
    "CREATE",
    "CURRENT",
    "CURRENT_DATE",
    "CURRENT_TIME",
    "CURRENT_TIMESTAMP",
    "CURRENT_USER",
    "DATE",
    "DEFAULT",
    "DELETE",
    "DESC",
    "DROP",
    "ELSE",
    "END",
    "EXISTS",
    "FALSE",
    "FOREIGN",
    "FORMAT",
    "GRANT",
    "GROUPS",
    "IF",
    "IN",
    "INDEX",
    "INSERT",
    "INTERVAL",
    "IS",
    "KEY",
    "KEYS",
    "LEVEL",
    "LIKE",
    "LOCK",
    "MINUS",
    "MODE",
    "NUMBER",
    "OF",
    "OR",
    "PLACING",
    "PRIMARY",
    "QUALIFY",
    "RANGE",
    "RANK",
    "REFERENCES",
    "RETURNING",
    "ROW",
    "ROWNUM",
    "ROWS",
    "SAMPLE",
    "SESSION",
    "SESSION_USER",
    "SET",
    "SETTINGS",
    "SIZE",
    "SOME",
    "START",
    "SYMMETRIC",
    "TABLE",
    "THEN",
    "TO",
    "TRAILING",
    "TRUE",
    "UID",
    "UNIQUE",
    "UPDATE",
    "USER",
    "VALUES",
    "VIEW",
    "WHEN",
    "WITH",
];

/// A column's name as a person would write it: quoted only when it has to be.
pub fn plain_reference(dialect: Dialect, name: &str) -> String {
    let pattern = match dialect.engine {
        Engine::Oracle => &*ORACLE_PLAIN,
        Engine::Postgres | Engine::Redshift => &*POSTGRES_PLAIN,
        _ => &*PLAIN,
    };
    let upper = name.to_uppercase();
    let kept = is_reserved(&upper) || WORDS.contains(&upper.as_str());
    if pattern.is_match(name) && !kept { name.to_owned() } else { column_reference(dialect, name) }
}

// MARK: A cell as a condition

/// Filter by This Value and Exclude This Value: `"note" = 'first'`, `"note"
/// IS NULL` — or its opposite. An excluded value leaves the rows with no
/// value in, unless the column can't be NULL. Refused where the text shown
/// isn't the value.
pub fn cell_condition(
    column: &str,
    value: Option<&str>,
    kind: &str,
    excluding: bool,
    nullable: bool,
    dialect: Dialect,
) -> Result<String, BrowseRefusal> {
    let name = column_reference(dialect, column);
    let Some(value) = value else {
        return Ok(format!("{name}{}", if excluding { " IS NOT NULL" } else { " IS NULL" }));
    };
    let Some((side, literal)) = comparison(&name, value, kind, dialect) else {
        let said = if kind.is_empty() {
            String::new()
        } else {
            format!(" ({})", kind.replace("MYSQL_TYPE_", ""))
        };
        return Err(BrowseRefusal::Said(format!(
            "“{column}”{said} isn't compared by the text shown here: write its condition in the filter."
        )));
    };
    if !excluding {
        return Ok(format!("{side} = {literal}"));
    }
    Ok(if nullable {
        format!("({side} <> {literal} OR {name} IS NULL)")
    } else {
        format!("{side} <> {literal}")
    })
}

/// Oracle's types whose text isn't written back (Swift's `OracleOps.unwritable`).
const ORACLE_UNWRITABLE: [&str; 11] = [
    "CLOB", "NCLOB", "BLOB", "BFILE", "LONG", "JSON", "VECTOR", "XMLTYPE", "ROWID", "UROWID",
    "ANYDATA",
];

/// ClickHouse's types a value isn't written into (Swift's `ClickHouseOps.isUnwritable`).
fn clickhouse_unwritable(kind: &str) -> bool {
    let drop = |text: &str, prefix: &str| -> Option<String> {
        text.strip_prefix(prefix).map(|rest| {
            let mut rest = rest.to_owned();
            rest.pop();
            rest
        })
    };
    let bare = drop(kind, "LowCardinality(").unwrap_or_else(|| kind.to_owned());
    let inner = drop(&bare, "Nullable(").unwrap_or(bare);
    [
        "Array(",
        "Map(",
        "Tuple(",
        "Nested(",
        "Object(",
        "JSON",
        "AggregateFunction(",
        "SimpleAggregateFunction(",
        "Variant(",
        "Dynamic",
    ]
    .iter()
    .any(|it| inner.starts_with(it))
}

/// DuckDB's nested types (Swift's `DuckDBOps.isNested`).
fn duckdb_nested(kind: &str) -> bool {
    let upper = kind.to_uppercase();
    upper.ends_with(']')
        || ["STRUCT", "MAP", "UNION", "LIST", "VARIANT"].iter().any(|it| upper.starts_with(it))
}

/// A literal cast to a BigQuery type (Swift's `BigQueryOps.cast`).
fn bigquery_cast(literal: &str, kind: &str) -> String {
    let bare = kind.trim_matches(is_horizontal_space);
    if bare.is_empty() || bare.to_uppercase().starts_with("STRING") || !BIGQUERY_TYPE.is_match(bare)
    {
        return literal.to_owned();
    }
    format!("CAST({literal} AS {bare})")
}

/// The column's side and the value's; none where the text isn't the value.
fn comparison(
    name: &str,
    value: &str,
    written: &str,
    dialect: Dialect,
) -> Option<(String, String)> {
    // Bytes that weren't text.
    if value.contains('\u{FFFD}') || value.contains('\0') {
        return None;
    }
    let kind = written.to_uppercase();
    let kind = kind.trim_matches(is_horizontal_space);
    let literal = dialect.literal(value);
    let is_any =
        |types: &[&str]| types.iter().any(|it| kind == *it || kind.starts_with(&format!("{it}(")));
    let is_number = NUMBER.is_match(value);
    let plain = || Some((name.to_owned(), literal.clone()));
    let cast = |to: &str| Some((format!("CAST({name} AS {to})"), literal.clone()));
    match dialect.engine {
        Engine::Postgres | Engine::Redshift => {
            // Redshift takes a backslash as an escape, PostgreSQL as itself.
            if dialect.engine == Engine::Redshift
                && (value.contains('\\')
                    || is_any(&["SUPER", "GEOMETRY", "GEOGRAPHY", "HLLSKETCH", "VARBYTE"]))
            {
                return None;
            }
            // Types with no `=`: compared as they are written.
            if is_any(&["JSON", "XML"]) {
                return cast("text");
            }
            // Read off the wire as bytes, or an array whose elements' quotes aren't psql's.
            let bytes = [
                "INET", "CIDR", "INTERVAL", "MACADDR", "MACADDR8", "TIME", "TIMETZ", "BIT",
                "VARBIT", "MONEY", "TSVECTOR", "TSQUERY", "POINT", "LINE", "LSEG", "PATH",
                "POLYGON", "BOX", "CIRCLE",
            ];
            if bytes.contains(&kind)
                || kind.ends_with("[]")
                || kind.ends_with("_ARRAY")
                || kind.ends_with("RANGE")
                || kind.starts_with('_')
            {
                return None;
            }
            if value.starts_with("\\x")
                && !is_any(&["BYTEA", "TEXT", "VARCHAR", "BPCHAR", "NAME", "CHAR"])
            {
                return None;
            }
            plain()
        }
        Engine::Mysql | Engine::Mariadb => {
            if is_any(&["MYSQL_TYPE_GEOMETRY", "MYSQL_TYPE_BIT"]) {
                return None;
            }
            // A JSON value is no string, and a FLOAT is nearer its text than the number it is read as.
            if is_any(&["MYSQL_TYPE_JSON", "MYSQL_TYPE_FLOAT"]) {
                return cast("CHAR");
            }
            let numbers =
                ["TINY", "SHORT", "LONG", "LONGLONG", "INT24", "DOUBLE", "DECIMAL", "NEWDECIMAL"];
            let numeric = kind.strip_prefix("MYSQL_TYPE_").is_some_and(|it| numbers.contains(&it));
            Some((
                name.to_owned(),
                if is_number && numeric { value.to_owned() } else { literal.clone() },
            ))
        }
        Engine::Sqlite => {
            // A BLOB is shown as its size.
            if BLOB_SIZE.is_match(value) {
                return None;
            }
            let whole = WHOLE.is_match(value);
            let as_shown =
                || if whole { Some((name.to_owned(), value.to_owned())) } else { cast("TEXT") };
            if ["INT", "REAL", "FLOA", "DOUB"].iter().any(|it| kind.contains(it)) {
                // A fraction is shown to 15 digits: compared as it is shown.
                return as_shown();
            }
            if ["CHAR", "CLOB", "TEXT"].iter().any(|it| kind.contains(it)) {
                return plain();
            }
            // No type, or one that keeps what it was given: 5 and '5' are two values there.
            if kind.is_empty() || kind.contains("BLOB") || kind == "ANY" {
                return cast("TEXT");
            }
            as_shown()
        }
        Engine::Oracle => {
            if ORACLE_UNWRITABLE.iter().any(|it| kind == *it || kind.starts_with(&format!("{it} ")))
            {
                return None;
            }
            match kind {
                "NUMBER" => is_number.then(|| (name.to_owned(), value.to_owned())),
                // The formats the driver writes them in, whatever the session's are.
                "DATE" => {
                    Some((name.to_owned(), format!("TO_DATE({literal}, 'YYYY-MM-DD HH24:MI:SS')")))
                }
                "TIMESTAMP" => Some((
                    name.to_owned(),
                    format!("TO_TIMESTAMP({literal}, 'YYYY-MM-DD HH24:MI:SS.FF')"),
                )),
                "RAW" => Some((name.to_owned(), format!("HEXTORAW({literal})"))),
                "BOOLEAN" => {
                    ["TRUE", "FALSE"].contains(&value).then(|| (name.to_owned(), value.to_owned()))
                }
                "VARCHAR2" | "NVARCHAR2" | "CHAR" | "NCHAR" => plain(),
                _ => None,
            }
        }
        Engine::Clickhouse => {
            (!clickhouse_unwritable(written)).then(|| (name.to_owned(), literal.clone()))
        }
        Engine::Bigquery => {
            // A TIMESTAMP is shown to the millisecond, and holds microseconds.
            if kind.starts_with("ARRAY<")
                || ["RECORD", "STRUCT", "JSON", "GEOGRAPHY", "RANGE", "TIMESTAMP", ""]
                    .contains(&kind)
            {
                return None;
            }
            if kind == "BYTES" {
                return Some((name.to_owned(), format!("FROM_BASE64({literal})")));
            }
            let to = match kind {
                "INTEGER" => "INT64",
                "FLOAT" => "FLOAT64",
                "BOOLEAN" => "BOOL",
                other => other,
            };
            Some((name.to_owned(), bigquery_cast(&literal, to)))
        }
        Engine::Duckdb => {
            if duckdb_nested(kind) || is_any(&["BLOB", "BIT", "GEOMETRY", "ARRAY", ""]) {
                return None;
            }
            plain()
        }
    }
}
