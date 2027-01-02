//! `overterm_database::editing` against what Swift's `TableEditing` answered
//! (`Tests/Answers/database`, `DatabaseEditingAnswerTests`).

use std::collections::{BTreeMap, BTreeSet};

use overterm_answers::{text, texts};
use overterm_database::dialect::{CellValue, Dialect, Engine, TableName};
use overterm_database::editing::{
    self, EditableQuery, EditableResult, KeyKind, PendingEdits, TableKey, Token,
};
use serde_json::{Map, Value, json};

#[test]
fn which_results_can_be_edited() {
    let answers = overterm_answers::load("database", "editable-query");
    answers.check(|input| match EditableQuery::parse(text(input, "sql")) {
        Ok(query) => json!({"schema": query.table.schema, "name": query.table.name, "star": query.star, "named": query.named}),
        Err(why) => json!({"refused": why.message()}),
    });
    answers.survives("sql", 64, EditableQuery::parse);
}

fn key(kind: &str) -> TableKey {
    match kind {
        "rowid" => TableKey::new(
            TableName { schema: None, name: "t".into() },
            KeyKind::Rowid,
            vec!["rowid".into()],
        ),
        "unique" => TableKey::new(
            TableName { schema: Some("shop".into()), name: "orders".into() },
            KeyKind::Unique("orders_code".into()),
            vec!["Code".into(), "region".into()],
        ),
        _ => {
            let mut key = TableKey::new(
                TableName { schema: Some("public".into()), name: "orders".into() },
                KeyKind::Primary,
                vec!["id".into()],
            );
            key.read_only_columns = BTreeSet::from(["total".to_string()]);
            key.fixed_columns = BTreeSet::from(["day".to_string()]);
            key
        }
    }
}

#[test]
fn a_results_columns_and_key() {
    overterm_answers::load("database", "editable-result").check(|input| {
        match EditableResult::matched(&texts(input, "result"), &texts(input, "table"), key(text(input, "key"))) {
            Ok(matched) => json!({
                "columns": matched.columns,
                "key-indexes": matched.key_indexes,
                "editable": (0..matched.columns.len()).map(|it| matched.is_editable(it)).collect::<Vec<_>>(),
                "updatable": (0..matched.columns.len()).map(|it| matched.is_updatable(it)).collect::<Vec<_>>(),
                "summary": matched.key.summary(),
            }),
            Err(why) => json!({"refused": why.message()}),
        }
    });
}

fn text_cell(text: &str) -> CellValue {
    CellValue::Text(text.into())
}

fn cell(value: &CellValue) -> Value {
    match value {
        CellValue::Null => Value::Null,
        CellValue::Text(text) => json!(text),
        CellValue::Absent => json!({"absent": true}),
    }
}

fn plan(name: &str) -> PendingEdits {
    let mut edits = PendingEdits::default();
    match name {
        "mixed" => {
            edits.set(0, 1, text_cell("new \\ 'value'"), Some("it's"));
            edits.set(1, 1, CellValue::Null, None);
            edits.delete(&[1]);
            edits.add(BTreeMap::from([(1, text_cell("added")), (2, text_cell("99"))]));
            edits.add(BTreeMap::new());
        }
        "set-back" => {
            edits.set(0, 1, text_cell("x"), Some("it's"));
            edits.set(0, 1, text_cell("it's"), Some("it's"));
            edits.set(1, 3, text_cell("2027-01-01"), Some("2026-01-02"));
        }
        "no-key" => edits.set(2, 1, text_cell("x"), Some("no key")),
        "past-the-rows" => edits.delete(&[7]),
        "read-only" => edits.set(0, 2, text_cell("11"), Some("10")),
        _ => {
            edits.set(0, 1, CellValue::Absent, Some("it's"));
            edits.add(BTreeMap::from([(0, text_cell("5")), (1, text_cell("line\nbreak\t\0"))]));
        }
    }
    edits
}

#[test]
fn the_statements_a_save_runs() {
    let rows: Vec<Vec<Option<String>>> = [
        [Some("1"), Some("it's"), Some("10"), Some("2026-01-01")],
        [Some("2"), None, Some("20"), Some("2026-01-02")],
        [None, Some("no key"), Some("30"), Some("2026-01-03")],
    ]
    .iter()
    .map(|row| row.iter().map(|it| it.map(String::from)).collect())
    .collect();
    let columns: Vec<String> = ["id", "note", "total", "day"].map(String::from).to_vec();
    let result = EditableResult::matched(&columns, &columns, key("primary")).expect("matched");
    let dialects = [
        ("postgres", Engine::Postgres),
        ("mysql", Engine::Mysql),
        ("sqlite", Engine::Sqlite),
        ("clickhouse", Engine::Clickhouse),
        ("bigquery", Engine::Bigquery),
        ("oracle", Engine::Oracle),
    ];
    overterm_answers::load("database", "edit-statements").check(|input| {
        let edits = plan(text(input, "plan"));
        let mut answer = Map::new();
        answer.insert("count".into(), json!(edits.count()));
        answer.insert("empty".into(), json!(edits.is_empty()));
        for (name, engine) in dialects {
            let said = match editing::statements(&edits, &rows, &result, Dialect::new(engine)) {
                Ok(statements) => json!(
                    statements.iter().map(|it| json!({"sql": it.sql, "count": it.count_sql, "expected": it.expected_rows})).collect::<Vec<_>>()
                ),
                Err(why) => json!({"refused": why.message()}),
            };
            answer.insert(name.into(), said);
        }
        let duplicate = PendingEdits::duplicate(&rows[0], &result);
        answer.insert("duplicate".into(), json!(duplicate.iter().map(|(at, value)| json!([at, cell(value)])).collect::<Vec<_>>()));
        Value::Object(answer)
    });
}

#[test]
fn tokens() {
    overterm_answers::load("database", "edit-tokens").check(|input| {
        json!(
            editing::tokens(text(input, "text"))
                .iter()
                .map(|token| match token {
                    Token::Word(word) => json!(["word", word]),
                    Token::Quoted(name) => json!(["quoted", name]),
                    Token::String => json!(["string"]),
                    Token::Number => json!(["number"]),
                    Token::Symbol(symbol) => json!(["symbol", symbol.to_string()]),
                })
                .collect::<Vec<_>>()
        )
    });
}
