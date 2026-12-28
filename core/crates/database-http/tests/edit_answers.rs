//! ClickHouse's and BigQuery's rows edited, against what Swift's
//! `ClickHouseOps` and `BigQueryOps` answered
//! (`Tests/Answers/database/edit-clickhouse`, `edit-bigquery`,
//! `DatabaseEditingEnginesAnswerTests`).

use std::collections::BTreeSet;

use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::editing::{KeyKind, TableKey, shape};
use overterm_database::monitoring::ResultRow;
use overterm_database::monitoring::shape::result_from;
use overterm_database::result::QueryResult;
use overterm_database_http::{bigquery_edit, clickhouse_edit};
use serde_json::{Value, json};

fn name(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

#[test]
fn clickhouse() {
    let mut key = TableKey::new(
        TableName { schema: Some("shop".into()), name: "orders".into() },
        KeyKind::Primary,
        vec!["id".into()],
    );
    key.read_only_columns = BTreeSet::from(["total".into()]);
    key.fixed_columns = BTreeSet::from(["day".into()]);
    key.label = Some("mutations".into());
    let result = shape::editable(key, &[]);
    overterm_answers::load("database", "edit-clickhouse").check(|input| {
        let (ask, value) = input.as_object().unwrap().iter().next().unwrap();
        match ask.as_str() {
            "plain-columns" => json!(clickhouse_edit::plain_columns(value.as_str().unwrap())),
            "unwritable" => json!(clickhouse_edit::is_unwritable(value.as_str().unwrap())),
            "key" => {
                let table = result_from(&value["table"]);
                let row = &ResultRow::rows(&table)[0];
                shape::key_result(&clickhouse_edit::key(row, &result_from(&value["columns"])))
            }
            "statements" => shape::statements(&clickhouse_edit::statements(
                &shape::plan(value.as_str().unwrap()),
                &shape::rows(),
                &result,
            )),
            "stopped" => {
                let index = value.as_u64().unwrap() as usize;
                json!(clickhouse_edit::stopped(
                    index,
                    index as i64 * 2,
                    "ALTER TABLE t UPDATE a = 1 WHERE id = 1"
                ))
            }
            "failed" => json!(clickhouse_edit::failed(
                value.as_u64().unwrap() as usize,
                "Code: 62. Syntax error",
                "DELETE FROM t WHERE id = 1"
            )),
            "note" => json!(clickhouse_edit::MUTATION_NOTE),
            other => panic!("{other}"),
        }
    });
}

#[test]
fn clickhouses_statements_that_find_a_key() {
    let table = TableName { schema: None, name: "it's".into() };
    assert_eq!(
        clickhouse_edit::table_sql(&table),
        "/* overterm server page */ SELECT database, name, engine, primary_key, sorting_key, partition_key FROM system.tables WHERE database = currentDatabase() AND name = 'it\\'s'"
    );
    let table = TableName { schema: Some("shop".into()), name: "t".into() };
    assert_eq!(
        clickhouse_edit::columns_sql(&table),
        "/* overterm server page */ SELECT name, type, default_kind, is_in_sorting_key, is_in_partition_key FROM system.columns WHERE database = 'shop' AND table = 't' ORDER BY position"
    );
}

#[test]
fn bigquery() {
    let mut key = TableKey::new(
        TableName { schema: Some("shop".into()), name: "orders".into() },
        KeyKind::Primary,
        vec!["id".into()],
    );
    key.read_only_columns = BTreeSet::from(["total".into()]);
    key.label = Some("key not enforced".into());
    let result = shape::editable(key, &["INT64", "STRING", "ARRAY<INT64>", "DATE"]);
    let dialect = Dialect::new(Engine::Bigquery);
    let schema = bigquery_edit::information_schema("my-project", "shop`s");
    let constraints = result_from(
        &json!({"columns": ["column_name", "ordinal_position"], "rows": [["id", "1"], ["day", "2"]]}),
    );
    let columns = result_from(&json!({
        "columns": ["column_name", "data_type"],
        "rows": [["id", "INT64"], ["note", "STRING"], ["total", "ARRAY<INT64>"], ["day", "DATE"], [null, "INT64"], ["x", null]],
    }));
    overterm_answers::load("database", "edit-bigquery").check(|input| {
        let (ask, value) = input.as_object().unwrap().iter().next().unwrap();
        match ask.as_str() {
            "information-schema" => {
                json!(bigquery_edit::information_schema(
                    value[0].as_str().unwrap(),
                    value[1].as_str().unwrap()
                ))
            }
            "key-sql" => {
                json!(bigquery_edit::key_sql(&schema, &dialect.literal(value.as_str().unwrap())))
            }
            "table" => {
                let table =
                    TableName { schema: name(&value[0]), name: value[1].as_str().unwrap().into() };
                match bigquery_edit::table(&table, value[2].as_str().unwrap()) {
                    Some(found) => json!({"schema": found.schema, "name": found.name}),
                    None => Value::Null,
                }
            }
            "unwritable" => json!(bigquery_edit::is_unwritable(value.as_str().unwrap())),
            "cast" => json!(bigquery_edit::cast("'5'", value.as_str().unwrap())),
            "types" => {
                assert_eq!(result_from(value), columns);
                let (types, order) = bigquery_edit::types(&columns);
                json!({"types": types, "order": order})
            }
            "key" => {
                let keyed = value[1].as_bool().unwrap();
                let empty = QueryResult::default();
                shape::key_result(&bigquery_edit::key(
                    &TableName { schema: Some("shop".into()), name: "orders".into() },
                    value[0].as_str().unwrap(),
                    if keyed { &constraints } else { &empty },
                    &columns,
                ))
            }
            "statements" => {
                let made = bigquery_edit::statements(
                    &shape::plan(value.as_str().unwrap()),
                    &shape::rows(),
                    &result,
                );
                let mut answer = json!({"statements": shape::statements(&made)});
                if let Ok(made) = &made {
                    answer["script"] = json!(bigquery_edit::script(made));
                }
                answer
            }
            "note" => json!(bigquery_edit::SAVE_NOTE),
            other => panic!("{other}"),
        }
    });
    assert_eq!(
        bigquery_edit::table_type_sql("`p`.`d`.INFORMATION_SCHEMA", "'t'"),
        "SELECT table_type FROM `p`.`d`.INFORMATION_SCHEMA.TABLES WHERE table_name = 't'"
    );
    assert_eq!(
        bigquery_edit::columns_sql("S", "'t'"),
        "SELECT column_name, data_type FROM S.COLUMNS WHERE table_name = 't' ORDER BY ordinal_position"
    );
}
