//! Oracle's rows edited, against what Swift's `OracleOps` answered
//! (`Tests/Answers/database/edit-oracle`, `DatabaseEditingEnginesAnswerTests`).

use std::collections::BTreeSet;

use overterm_database::dialect::TableName;
use overterm_database::driver::literal;
use overterm_database::editing::{EditableResult, KeyKind, TableKey, shape};
use overterm_database::monitoring::shape::result_from;
use overterm_database_oracle::edit;
use serde_json::{Value, json};

fn names(found: &[TableName]) -> Value {
    json!(found.iter().map(|it| json!({"schema": it.schema, "name": it.name})).collect::<Vec<_>>())
}

fn result(kind: &str) -> EditableResult {
    let orders = TableName { schema: Some("SHOP".into()), name: "ORDERS".into() };
    if kind == "rowid" {
        let mut key = TableKey::new(orders, KeyKind::Rowid, vec!["rowid".into()]);
        key.read_only_columns = BTreeSet::from(["total".into()]);
        let strings = |it: &[&str]| it.iter().map(|it| it.to_string()).collect::<Vec<_>>();
        return EditableResult::matched(
            &strings(&["rowid", "note", "total", "day"]),
            &strings(&["note", "total", "day"]),
            key,
        )
        .unwrap();
    }
    let mut key = TableKey::new(orders, KeyKind::Primary, vec!["id".into()]);
    key.read_only_columns = BTreeSet::from(["total".into()]);
    shape::editable(key, &[])
}

#[test]
fn keys_and_statements() {
    overterm_answers::load("database", "edit-oracle").check(|input| {
        let (ask, value) = input.as_object().unwrap().iter().next().unwrap();
        match ask.as_str() {
            "candidates" => {
                let asked = TableName {
                    schema: value[0].as_str().map(str::to_string),
                    name: value[1].as_str().unwrap().into(),
                };
                names(&edit::candidates(&asked, value[2].as_str().unwrap()))
            }
            "key-sql" => json!(edit::key_sql(&literal("SHOP"), &literal("it's"))),
            "columns-sql" => json!(edit::columns_sql(&literal("SHOP"), &literal("it's"))),
            "key" => {
                let name = value["table"].as_str().unwrap().to_uppercase();
                shape::key(
                    edit::key(
                        &TableName { schema: Some("SHOP".into()), name },
                        value["heap"].as_bool().unwrap(),
                        &result_from(&value["constraints"]),
                        &result_from(&value["columns"]),
                    )
                    .as_ref(),
                )
            }
            "statements" => shape::statements(&edit::statements(
                &shape::plan(value[1].as_str().unwrap()),
                &shape::rows(),
                &result(value[0].as_str().unwrap()),
            )),
            "nls" => match value.as_str().unwrap() {
                "read" => json!(edit::nls_read_sql()),
                _ => json!(edit::NLS_SET_STATEMENTS),
            },
            "nls-restore" => {
                let saved: Vec<Vec<Option<String>>> = value
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| {
                        row.as_array()
                            .unwrap()
                            .iter()
                            .map(|it| it.as_str().map(str::to_string))
                            .collect()
                    })
                    .collect();
                json!(edit::nls_restore_statements(&saved))
            }
            "note" => match value.as_str().unwrap() {
                "empty-is-null" => json!(edit::EMPTY_IS_NULL),
                _ => json!(edit::ROWID_NOTE),
            },
            other => panic!("{other}"),
        }
    });
    assert_eq!(
        edit::save_note(),
        "In one transaction: if any statement fails, none is kept. Oracle keeps an empty string as NULL."
    );
    assert_eq!(
        edit::table_sql("'SHOP'", "'T'"),
        "SELECT iot_type FROM all_tables WHERE owner = 'SHOP' AND table_name = 'T'"
    );
}
