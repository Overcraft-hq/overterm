//! Editing a result's rows (Swift's `TableEditing`): which results can be
//! edited — a SELECT of one table's rows —, its columns matched to the table's
//! and the key that finds a row again, the edits not saved yet, and the
//! statements a Save runs. Every name is quoted and every value a literal.

use std::collections::{BTreeMap, BTreeSet};

use crate::dialect::{CellValue, Dialect, TableName};
use crate::driver::{Answer, Told};
use crate::result::QueryResult;

// MARK: Tokens

/// SQL cut into words, names, strings and symbols, comments skipped — enough
/// to tell a one-table SELECT from anything else (Swift's `SQLTokens`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    Word(String),
    /// A quoted name: `"a b"`, `` `a` ``, `[a]`.
    Quoted(String),
    String,
    Number,
    Symbol(char),
}

impl Token {
    pub fn name(&self) -> Option<&str> {
        match self {
            Token::Word(text) | Token::Quoted(text) => Some(text),
            _ => None,
        }
    }

    pub fn is_quoted(&self) -> bool {
        matches!(self, Token::Quoted(_))
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self, Token::Word(text) if text.to_uppercase() == word)
    }
}

/// Words that end a select list or a FROM's table.
pub const CLAUSES: [&str; 25] = [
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
    "JOIN",
    "LEFT",
    "RIGHT",
    "INNER",
    "OUTER",
    "FULL",
    "CROSS",
    "NATURAL",
    "WINDOW",
    "FOR",
    "ON",
    "USING",
    "LATERAL",
    "INTO",
    "AS",
];
/// Words at a statement's top level that make its rows other than one table's.
pub const JOINS_OR_GROUPS: [&str; 12] = [
    "JOIN",
    "GROUP",
    "HAVING",
    "UNION",
    "INTERSECT",
    "EXCEPT",
    "WINDOW",
    "INTO",
    "NATURAL",
    "CROSS",
    "LATERAL",
    "DISTINCT",
];

/// Words that are never a column in a select list.
pub fn is_reserved(word: &str) -> bool {
    CLAUSES.contains(&word)
        || ["SELECT", "FROM", "DISTINCT", "ALL", "CASE", "NOT", "NULL", "TOP"].contains(&word)
}

pub fn tokens(sql: &str) -> Vec<Token> {
    let chars: Vec<char> = sql.chars().collect();
    let word_start = |c: char| c == '_' || c.is_alphabetic();
    let word_part = |c: char| word_start(c) || c == '$' || c.is_ascii_digit();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '-' && chars.get(i + 1) == Some(&'-') || c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c == '\'' {
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            i += 1;
            out.push(Token::String);
        } else if c == '"' || c == '`' || c == '[' {
            let close = if c == '[' { ']' } else { c };
            let mut text = String::new();
            i += 1;
            while i < chars.len() {
                if chars[i] == close {
                    if close != ']' && chars.get(i + 1) == Some(&close) {
                        text.push(close);
                        i += 2;
                        continue;
                    }
                    break;
                }
                text.push(chars[i]);
                i += 1;
            }
            i += 1;
            out.push(Token::Quoted(text));
        } else if c.is_ascii_digit() {
            while i < chars.len() && (word_part(chars[i]) || chars[i] == '.') {
                i += 1;
            }
            out.push(Token::Number);
        } else if word_start(c) {
            let mut text = String::new();
            while i < chars.len() && word_part(chars[i]) {
                text.push(chars[i]);
                i += 1;
            }
            out.push(Token::Word(text));
        } else {
            out.push(Token::Symbol(c));
            i += 1;
        }
    }
    out
}

// MARK: Which results can be edited

/// Why a result isn't edited — said in the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditRefusal {
    NotOneTable,
    Expressions,
    SeveralStatements,
    NoKey(String),
    KeyNotShown(Vec<String>),
    UnknownColumn(String),
    DuplicateColumn(String),
    TruncatedKey,
    /// A kind's own reason, in its words.
    Said(String),
}

impl EditRefusal {
    pub fn message(&self) -> String {
        match self {
            EditRefusal::NotOneTable => "Rows are edited in a SELECT from one table — no join, group, DISTINCT or UNION.".into(),
            EditRefusal::Expressions => "Rows are edited when the columns are selected by name or *, not computed or renamed.".into(),
            EditRefusal::SeveralStatements => "One statement at a time.".into(),
            EditRefusal::NoKey(table) => {
                format!("{table} has no primary key or unique key over NOT NULL columns: a row couldn't be found again.")
            }
            EditRefusal::KeyNotShown(columns) => format!("Select {} too — the key finds each row again.", columns.join(", ")),
            EditRefusal::UnknownColumn(name) => format!("“{name}” isn't one of the table's columns."),
            EditRefusal::DuplicateColumn(name) => format!("“{name}” is selected twice."),
            EditRefusal::TruncatedKey => "The key's values aren't all there.".into(),
            EditRefusal::Said(message) => message.clone(),
        }
    }
}

/// A statement whose rows are one table's, each row that table's row:
/// `SELECT * | col, col FROM [schema.]table [alias] [WHERE …] [ORDER BY …]
/// [LIMIT …] [OFFSET …]` and nothing else at its top level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditableQuery {
    pub table: TableName,
    /// `*` was selected (with or without names beside it).
    pub star: bool,
    /// The columns selected by name, as written (unquoted).
    pub named: Vec<String>,
}

impl EditableQuery {
    /// The query, or why its rows can't be edited.
    pub fn parse(sql: &str) -> Result<EditableQuery, EditRefusal> {
        let tokens = tokens(sql);
        let mut at = 0;
        let peek = |at: usize| tokens.get(at);
        let word = |at: usize, word: &str| peek(at).is_some_and(|it| it.is_word(word));
        let not_one = EditRefusal::NotOneTable;
        if !word(at, "SELECT") {
            return Err(not_one);
        }
        at += 1;
        let mut star = false;
        let mut named = Vec::new();
        // The select list: `*`, names, `t.name`, `t.*`, separated by commas.
        loop {
            let Some(first) = peek(at) else { return Err(not_one) };
            if *first == Token::Symbol('*') {
                star = true;
                at += 1;
            } else if let Some(name) =
                first.name().filter(|name| !is_reserved(&name.to_uppercase()) || first.is_quoted())
            {
                at += 1;
                if peek(at) == Some(&Token::Symbol('.')) {
                    at += 1;
                    if peek(at) == Some(&Token::Symbol('*')) {
                        star = true;
                        at += 1;
                    } else if let Some(column) = peek(at).and_then(Token::name) {
                        named.push(column.to_string());
                        at += 1;
                    } else {
                        return Err(not_one);
                    }
                } else {
                    named.push(name.to_string());
                }
            } else {
                return Err(not_one);
            }
            if peek(at) == Some(&Token::Symbol(',')) {
                at += 1;
                continue;
            }
            break;
        }
        if !word(at, "FROM") {
            return Err(if word(at, "INTO") { not_one } else { EditRefusal::Expressions });
        }
        at += 1;
        let Some(first) = peek(at).and_then(Token::name) else { return Err(not_one) };
        at += 1;
        let mut table = TableName { schema: None, name: first.to_string() };
        if peek(at) == Some(&Token::Symbol('.')) {
            at += 1;
            let Some(second) = peek(at).and_then(Token::name) else { return Err(not_one) };
            at += 1;
            table = TableName { schema: Some(first.to_string()), name: second.to_string() };
        }
        if peek(at) == Some(&Token::Symbol('.')) {
            return Err(not_one);
        }
        // An alias, with or without AS.
        if word(at, "AS") {
            at += 2;
        } else if let Some(Token::Word(text)) = peek(at) {
            if !CLAUSES.contains(&text.to_uppercase().as_str()) {
                at += 1;
            }
        } else if peek(at).is_some_and(Token::is_quoted) {
            at += 1;
        }
        // What may follow: WHERE, ORDER BY, LIMIT, OFFSET, FETCH — nothing at
        // the top level that joins, groups or adds rows.
        let mut depth = 0i64;
        let mut after_table = true;
        let mut previous: Option<&Token> = None;
        while let Some(token) = peek(at) {
            at += 1;
            match token {
                Token::Symbol('(') => depth += 1,
                Token::Symbol(')') => depth -= 1,
                Token::Symbol(';') => {
                    if at >= tokens.len() {
                        return Ok(EditableQuery { table, star, named });
                    }
                    return Err(EditRefusal::SeveralStatements);
                }
                Token::Symbol(',') if depth == 0 && after_table => return Err(not_one),
                Token::Word(text) if depth == 0 => {
                    let upper = text.to_uppercase();
                    // `a IS [NOT] DISTINCT FROM b` compares: it is no SELECT DISTINCT.
                    let compares = upper == "DISTINCT"
                        && !after_table
                        && previous.is_some_and(|it| it.is_word("IS") || it.is_word("NOT"));
                    if !compares {
                        if JOINS_OR_GROUPS.contains(&upper.as_str()) {
                            return Err(not_one);
                        }
                        if after_table
                            && !["WHERE", "ORDER", "LIMIT", "OFFSET", "FETCH"]
                                .contains(&upper.as_str())
                        {
                            return Err(not_one);
                        }
                        after_table = false;
                    }
                }
                _ => {
                    if depth == 0 && after_table {
                        return Err(not_one);
                    }
                }
            }
            previous = Some(token);
        }
        Ok(EditableQuery { table, star, named })
    }
}

/// How a table's rows are found again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyKind {
    Primary,
    /// A unique key over columns that can't be NULL: its name.
    Unique(String),
    /// SQLite's rowid, for a rowid table without a primary key.
    Rowid,
    /// A row's own identity, said as the engine says it.
    Identity(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableKey {
    /// The table, resolved: its schema as the database names it.
    pub table: TableName,
    pub kind: KeyKind,
    pub columns: Vec<String>,
    /// Columns a cell can't be written back into: generated ones, and those
    /// whose text isn't their value.
    pub read_only_columns: BTreeSet<String>,
    /// Columns a new row sets but an existing row's UPDATE can't change.
    pub fixed_columns: BTreeSet<String>,
    pub label: Option<String>,
    pub note: Option<String>,
}

impl TableKey {
    pub fn new(table: TableName, kind: KeyKind, columns: Vec<String>) -> TableKey {
        TableKey {
            table,
            kind,
            columns,
            read_only_columns: BTreeSet::new(),
            fixed_columns: BTreeSet::new(),
            label: None,
            note: None,
        }
    }

    /// What the status bar says the rows are found by.
    pub fn summary(&self) -> String {
        let names = self.columns.join(", ");
        match &self.kind {
            KeyKind::Primary => format!("primary key {names}"),
            KeyKind::Unique(index) => format!("unique key {index} ({names})"),
            KeyKind::Rowid => "rowid".into(),
            KeyKind::Identity(what) => what.clone(),
        }
    }
}

/// A result's columns matched to its table's, and the key that finds a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditableResult {
    pub key: TableKey,
    /// Each result column's table column (as the catalog spells it).
    pub columns: Vec<String>,
    /// Where each key column is in the result.
    pub key_indexes: Vec<usize>,
    /// A row is a document or an item: a cell's field can be removed.
    pub removes_fields: bool,
    pub types: Vec<String>,
}

impl EditableResult {
    /// The result's columns against the table's catalog columns and its key.
    pub fn matched(
        result_columns: &[String],
        table_columns: &[String],
        key: TableKey,
    ) -> Result<EditableResult, EditRefusal> {
        let mut matched: Vec<String> = Vec::new();
        let mut seen = BTreeSet::new();
        for name in result_columns {
            let lower = name.to_lowercase();
            let column = if key.kind == KeyKind::Rowid
                && ["rowid", "_rowid_", "oid"].contains(&lower.as_str())
            {
                "rowid".to_string()
            } else if let Some(found) = table_columns
                .iter()
                .find(|it| *it == name)
                .or_else(|| table_columns.iter().find(|it| it.to_lowercase() == lower))
            {
                found.clone()
            } else {
                return Err(EditRefusal::UnknownColumn(name.clone()));
            };
            if !seen.insert(column.to_lowercase()) {
                return Err(EditRefusal::DuplicateColumn(column));
            }
            matched.push(column);
        }
        let mut indexes = Vec::new();
        let mut missing = Vec::new();
        for column in &key.columns {
            match matched.iter().position(|it| it.to_lowercase() == column.to_lowercase()) {
                Some(at) => indexes.push(at),
                None => missing.push(column.clone()),
            }
        }
        if !missing.is_empty() {
            return Err(EditRefusal::KeyNotShown(missing));
        }
        Ok(EditableResult {
            key,
            columns: matched,
            key_indexes: indexes,
            removes_fields: false,
            types: Vec::new(),
        })
    }

    /// Whether a column's cells may be written.
    pub fn is_editable(&self, column: usize) -> bool {
        let Some(name) = self.columns.get(column) else { return false };
        if name != "rowid" || self.key.kind != KeyKind::Rowid {
            !self.key.read_only_columns.contains(name)
        } else {
            false
        }
    }

    /// Whether an existing row's cell may be written.
    pub fn is_updatable(&self, column: usize) -> bool {
        self.is_editable(column) && !self.key.fixed_columns.contains(&self.columns[column])
    }
}

// MARK: Pending edits

/// What has been changed in a result and not saved: cells of rows that exist,
/// rows deleted, rows added. Nothing runs until Save.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingEdits {
    /// Row (the result's index) → column → its new value.
    updates: BTreeMap<usize, BTreeMap<usize, CellValue>>,
    deleted: BTreeSet<usize>,
    /// New rows: column → value; a column not set takes its default.
    inserted: Vec<BTreeMap<usize, CellValue>>,
}

fn cell(text: Option<&str>) -> CellValue {
    text.map_or(CellValue::Null, |it| CellValue::Text(it.to_string()))
}

impl PendingEdits {
    pub fn is_empty(&self) -> bool {
        self.updates.is_empty() && self.deleted.is_empty() && self.inserted.is_empty()
    }

    /// Rows a Save changes.
    pub fn count(&self) -> usize {
        self.updates.len() + self.deleted.len() + self.inserted.len()
    }

    pub fn updates(&self) -> &BTreeMap<usize, BTreeMap<usize, CellValue>> {
        &self.updates
    }

    pub fn deleted(&self) -> &BTreeSet<usize> {
        &self.deleted
    }

    pub fn inserted(&self) -> &[BTreeMap<usize, CellValue>] {
        &self.inserted
    }

    /// A cell of a row that exists; set back to what it was, it is no longer an edit.
    pub fn set(&mut self, row: usize, column: usize, value: CellValue, original: Option<&str>) {
        if self.deleted.contains(&row) {
            return;
        }
        let mut cells = self.updates.remove(&row).unwrap_or_default();
        if value == cell(original) {
            cells.remove(&column);
        } else {
            cells.insert(column, value);
        }
        if !cells.is_empty() {
            self.updates.insert(row, cells);
        }
    }

    pub fn value(&self, row: usize, column: usize) -> Option<&CellValue> {
        self.updates.get(&row).and_then(|it| it.get(&column))
    }

    pub fn is_edited(&self, row: usize, column: usize) -> bool {
        self.value(row, column).is_some()
    }

    pub fn delete(&mut self, rows: &[usize]) {
        for row in rows {
            self.deleted.insert(*row);
            self.updates.remove(row);
        }
    }

    /// The row as it was read: its edits and its deletion undone.
    pub fn revert(&mut self, row: usize) {
        self.updates.remove(&row);
        self.deleted.remove(&row);
    }

    /// A new row — `values` from a duplicated row, else every column its default.
    pub fn add(&mut self, values: BTreeMap<usize, CellValue>) -> usize {
        self.inserted.push(values);
        self.inserted.len() - 1
    }

    /// A cell of a new row; `None` gives the column back its default.
    pub fn set_new(&mut self, index: usize, column: usize, value: Option<CellValue>) {
        let Some(row) = self.inserted.get_mut(index) else { return };
        match value {
            Some(value) => {
                row.insert(column, value);
            }
            None => {
                row.remove(&column);
            }
        }
    }

    pub fn remove_new(&mut self, index: usize) {
        if index < self.inserted.len() {
            self.inserted.remove(index);
        }
    }

    pub fn discard(&mut self) {
        *self = PendingEdits::default();
    }

    /// A duplicate's values: the row's, but not its key's (or a generated
    /// column's) — those are the new row's own.
    pub fn duplicate(
        row: &[Option<String>],
        result: &EditableResult,
    ) -> BTreeMap<usize, CellValue> {
        row.iter()
            .enumerate()
            .filter(|(at, _)| !result.key_indexes.contains(at) && result.is_editable(*at))
            .map(|(at, value)| (at, cell(value.as_deref())))
            .collect()
    }
}

/// One statement of a Save, and what it must do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditStatement {
    pub sql: String,
    /// Rows it must change: 1, else the whole Save is rolled back.
    pub expected_rows: u64,
    /// A count of the rows the key finds — for MySQL, whose UPDATE counts only
    /// the rows it actually changed.
    pub count_sql: Option<String>,
    pub note: Option<String>,
    /// What ends it in a listing: `;`, or a blank line after a request whose
    /// body is JSON (Elasticsearch's).
    pub terminator: String,
}

impl EditStatement {
    pub fn new(sql: String, count_sql: Option<String>) -> EditStatement {
        EditStatement { sql, expected_rows: 1, count_sql, note: None, terminator: ";".into() }
    }
}

/// Statements as the preview and the confirmation list them.
pub fn listing(statements: &[EditStatement]) -> String {
    statements
        .iter()
        .map(|it| format!("{}{}", it.sql, it.terminator))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What a Save's confirmation says of how its statements run together, for a
/// driver that runs them in one transaction.
pub const SAVE_NOTE: &str = "In one transaction: if any statement fails, none is kept.";

/// Why a Save stopped, said with the statement as it is shown (Swift's
/// `EditApplyError.wrongCount`).
pub fn wrong_count(index: usize, changed: u64, sql: &str) -> String {
    format!(
        "Statement {} changed {changed} rows, not 1 — the row has changed or gone since it was read. Nothing was saved.\n{sql}",
        index + 1
    )
}

/// The statements as the preview shows them, or why they can't be made.
pub fn preview(statements: &Result<Vec<EditStatement>, EditRefusal>) -> String {
    match statements {
        Ok(statements) if statements.is_empty() => "Nothing to save.".into(),
        Ok(statements) => listing(statements),
        Err(refusal) => refusal.message(),
    }
}

/// What a Save asks before it runs: every statement shown, each statement's
/// own note once, then how they run together. The connection's name as its
/// scope, and production's guard, are the caller's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveConfirmation {
    pub title: String,
    pub detail: String,
    pub button: String,
    /// A row is deleted.
    pub destroys: bool,
}

/// The table as a Save's title names it: a kind of its own (a label, a
/// collection) as it is — its database, then its name —, else quoted.
pub fn save_table(key: Option<&TableKey>, dialect: Dialect) -> String {
    match key {
        None => String::new(),
        Some(key) if matches!(key.kind, KeyKind::Identity(_)) => {
            [key.table.schema.as_deref(), Some(key.table.name.as_str())]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(".")
        }
        Some(key) => dialect.qualified(&key.table),
    }
}

/// Swift's `ResultEditor.save`'s confirmation: "Save N changes to t?".
pub fn save_confirmation(
    edits: &PendingEdits,
    table: &str,
    statements: &[EditStatement],
    save_note: &str,
) -> SaveConfirmation {
    let count = edits.count();
    let mut notes: Vec<&str> = Vec::new();
    for note in statements.iter().filter_map(|it| it.note.as_deref()) {
        if !notes.contains(&note) {
            notes.push(note);
        }
    }
    let mut detail = listing(statements);
    for note in notes {
        detail.push_str("\n\n");
        detail.push_str(note);
    }
    detail.push_str("\n\n");
    detail.push_str(save_note);
    SaveConfirmation {
        title: format!("Save {count} change{} to {table}?", if count == 1 { "" } else { "s" }),
        detail,
        button: "Save".into(),
        destroys: !edits.deleted().is_empty(),
    }
}

/// Each key column's name, its place in the result and its value as it was
/// read, for one row — `TruncatedKey` when the row or a value isn't there.
pub fn key_values<'a>(
    rows: &'a [Vec<Option<String>>],
    row: usize,
    result: &'a EditableResult,
) -> Result<Vec<(&'a str, usize, &'a str)>, EditRefusal> {
    let values = rows.get(row).ok_or(EditRefusal::TruncatedKey)?;
    result
        .key
        .columns
        .iter()
        .zip(&result.key_indexes)
        .map(|(column, at)| {
            let value =
                values.get(*at).and_then(|it| it.as_deref()).ok_or(EditRefusal::TruncatedKey)?;
            Ok((column.as_str(), *at, value))
        })
        .collect()
}

/// The statements a Save runs, in the order it runs them: deletes (so a new
/// row may take a deleted one's key), updates, inserts — each row found by its
/// key's values as they were read.
pub fn statements(
    edits: &PendingEdits,
    rows: &[Vec<Option<String>>],
    result: &EditableResult,
    dialect: Dialect,
) -> Result<Vec<EditStatement>, EditRefusal> {
    let table = dialect.qualified(&result.key.table);
    let where_key = |row: usize| -> Result<String, EditRefusal> {
        let values = rows.get(row).ok_or(EditRefusal::TruncatedKey)?;
        let parts: Result<Vec<String>, EditRefusal> = result
            .key
            .columns
            .iter()
            .zip(&result.key_indexes)
            .map(|(column, at)| {
                let value = values.get(*at).cloned().flatten().ok_or(EditRefusal::TruncatedKey)?;
                let name = if column == "rowid" && result.key.kind == KeyKind::Rowid {
                    "rowid".to_string()
                } else {
                    dialect.identifier(column)
                };
                Ok(format!("{name} = {}", dialect.literal(&value)))
            })
            .collect();
        Ok(parts?.join(" AND "))
    };
    let count = |condition: &str| {
        dialect.is_mysql().then(|| format!("SELECT COUNT(*) FROM {table} WHERE {condition}"))
    };
    let mut out = Vec::new();
    for row in &edits.deleted {
        let condition = where_key(*row)?;
        out.push(EditStatement::new(
            format!("DELETE FROM {table} WHERE {condition}"),
            count(&condition),
        ));
    }
    for (row, cells) in &edits.updates {
        if cells.is_empty() {
            continue;
        }
        let condition = where_key(*row)?;
        let sets: Result<Vec<String>, EditRefusal> = cells
            .iter()
            .map(|(column, value)| {
                if !result.is_editable(*column) {
                    return Err(EditRefusal::UnknownColumn(
                        result.columns.get(*column).cloned().unwrap_or_else(|| "?".into()),
                    ));
                }
                Ok(format!(
                    "{} = {}",
                    dialect.identifier(&result.columns[*column]),
                    dialect.value(value)
                ))
            })
            .collect();
        out.push(EditStatement::new(
            format!("UPDATE {table} SET {} WHERE {condition}", sets?.join(", ")),
            count(&condition),
        ));
    }
    for values in &edits.inserted {
        let columns: Vec<usize> =
            values.keys().copied().filter(|it| result.is_editable(*it)).collect();
        if columns.is_empty() {
            let sql = if dialect.is_mysql() {
                format!("INSERT INTO {table} () VALUES ()")
            } else {
                format!("INSERT INTO {table} DEFAULT VALUES")
            };
            out.push(EditStatement::new(sql, None));
        } else {
            let names = columns
                .iter()
                .map(|it| dialect.identifier(&result.columns[*it]))
                .collect::<Vec<_>>()
                .join(", ");
            let literals =
                columns.iter().map(|it| dialect.value(&values[it])).collect::<Vec<_>>().join(", ");
            out.push(EditStatement::new(
                format!("INSERT INTO {table} ({names}) VALUES ({literals})"),
                None,
            ));
        }
    }
    Ok(out)
}

// MARK: A driver's editing

/// A driver whose results can be edited (Swift's `DatabaseTableEditing`): it
/// finds a table's key, makes a Save's statements and applies them together.
/// Reached through [`crate::driver::Driver::editing`].
pub trait TableEditing: Send + Sync {
    /// How names and values are written in its statements.
    fn edit_dialect(&self) -> Told<'_, Dialect>;

    /// The table's key — primary, else a unique key over NOT NULL columns
    /// (SQLite: else its rowid); `None` when it has none, or no such table. A
    /// kind that says why a table's rows aren't edited fails with its words.
    fn key<'a>(&'a self, table: &'a TableName) -> Answer<'a, Option<TableKey>>;

    /// The statements together — in one transaction where the engine has
    /// one, each checked to change the rows it expects; any failure rolls back
    /// all of them. Refused on a read-only connection
    /// ([`crate::result::DatabaseError::ReadOnly`]).
    fn apply(&self, statements: Vec<EditStatement>) -> Answer<'_, ()>;

    /// A kind whose statements aren't SQL (documents, items, hits, nodes)
    /// finds its rows itself: the result's key and columns, or why not.
    /// `None`: the SQL way — [`EditableQuery`], [`TableEditing::key`], the
    /// catalog's columns.
    fn editable_result<'a>(
        &'a self,
        _statement: &'a str,
        _result: &'a QueryResult,
    ) -> Answer<'a, Option<Result<EditableResult, EditRefusal>>> {
        Box::pin(async { Ok(None) })
    }

    /// The statements a Save runs, in its own console language — what the
    /// preview and the confirmation show, and what [`TableEditing::apply`]
    /// runs. SQL's by default ([`statements`]).
    fn edit_statements<'a>(
        &'a self,
        edits: &'a PendingEdits,
        rows: &'a [Vec<Option<String>>],
        result: &'a EditableResult,
    ) -> Answer<'a, Result<Vec<EditStatement>, EditRefusal>> {
        Box::pin(async move {
            let dialect = self.edit_dialect().await;
            Ok(statements(edits, rows, result, dialect))
        })
    }

    /// What the confirmation says of how they run together.
    fn save_note(&self) -> Told<'_, String> {
        Box::pin(async { SAVE_NOTE.to_string() })
    }
}

/// Editing's shapes as JSON, as the shared answers record them
/// (`Tests/Answers/database/edit-*`, Swift's
/// `DatabaseEditingEnginesAnswerTests`), and the edits each engine's
/// statements are asked for there.
pub mod shape {
    use serde_json::{Value, json};

    use super::*;

    /// A key as the answers write it; `None` as null.
    pub fn key(key: Option<&TableKey>) -> Value {
        let Some(key) = key else { return Value::Null };
        let kind = match &key.kind {
            KeyKind::Primary => json!("primary"),
            KeyKind::Unique(name) => json!(["unique", name]),
            KeyKind::Rowid => json!("rowid"),
            KeyKind::Identity(what) => json!(["identity", what]),
        };
        json!({
            "schema": key.table.schema, "name": key.table.name, "kind": kind, "columns": key.columns,
            "read-only": key.read_only_columns, "fixed": key.fixed_columns, "label": key.label,
            "note": key.note, "summary": key.summary(),
        })
    }

    /// A key, or why there is none.
    pub fn key_result(found: &Result<TableKey, EditRefusal>) -> Value {
        match found {
            Ok(found) => key(Some(found)),
            Err(why) => json!({"refused": why.message()}),
        }
    }

    /// A Save's statements, or why they can't be made.
    pub fn statements(made: &Result<Vec<EditStatement>, EditRefusal>) -> Value {
        match made {
            Ok(made) => json!(
                made.iter()
                    .map(|it| json!({
                        "sql": it.sql, "count": it.count_sql, "expected": it.expected_rows,
                        "note": it.note, "terminator": it.terminator,
                    }))
                    .collect::<Vec<_>>()
            ),
            Err(why) => json!({"refused": why.message()}),
        }
    }

    /// The rows the edits are made over: `id` the key, `note` text, `total`
    /// a number, `day` fixed where a key says so.
    pub fn rows() -> Vec<Vec<Option<String>>> {
        [
            [Some("1"), Some("it's"), Some("10"), Some("2026-01-01")],
            [Some("2"), None, Some("20"), Some("2026-01-02")],
            [None, Some("no key"), Some("30"), Some("2026-01-03")],
        ]
        .iter()
        .map(|row| row.iter().map(|it| it.map(str::to_string)).collect())
        .collect()
    }

    fn text(value: &str) -> CellValue {
        CellValue::Text(value.into())
    }

    /// The edits by name.
    pub fn plan(name: &str) -> PendingEdits {
        let mut edits = PendingEdits::default();
        match name {
            "mixed" => {
                edits.set(0, 1, text("new \\ 'value'\n"), Some("it's"));
                edits.set(1, 1, CellValue::Null, None);
                edits.delete(&[1]);
                edits.add(BTreeMap::from([(1, text("added")), (2, text("99"))]));
            }
            "empty-row" => {
                edits.add(BTreeMap::new());
            }
            "fixed-column" => edits.set(0, 3, text("2027-01-01"), Some("2026-01-01")),
            "typed" => {
                edits.set(1, 2, text("21"), Some("20"));
                edits.add(BTreeMap::from([(0, text("7")), (3, text("2026-02-02"))]));
            }
            "no-key" => edits.delete(&[2]),
            "read-only" => edits.set(0, 2, text("11"), Some("10")),
            "past-the-rows" => edits.set(9, 1, text("x"), None),
            other => panic!("no plan {other}"),
        }
        edits
    }

    /// `id, note, total, day` matched to the same table's columns by `key`.
    pub fn editable(key: TableKey, types: &[&str]) -> EditableResult {
        let columns: Vec<String> = ["id", "note", "total", "day"].map(String::from).to_vec();
        let mut result = EditableResult::matched(&columns, &columns, key).expect("matched");
        result.types = types.iter().map(|it| it.to_string()).collect();
        result
    }
}
