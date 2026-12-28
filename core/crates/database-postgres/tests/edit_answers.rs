//! PostgreSQL's rows edited, against what Swift's `PostgresOps` answered
//! (`Tests/Answers/database/edit-postgres`, `DatabaseEditingEnginesAnswerTests`).

use overterm_database::connection::Kind;
use overterm_database::dialect::TableName;
use overterm_database::editing::shape;
use overterm_database::monitoring::shape::result_from;
use overterm_database_postgres::edit;
use serde_json::json;

#[test]
fn keys() {
    overterm_answers::load("database", "edit-postgres").check(|input| {
        if let Some(table) = input.get("key-sql") {
            let table = TableName {
                schema: table[0].as_str().map(str::to_string),
                name: table[1].as_str().unwrap().into(),
            };
            return json!(edit::key_sql(&edit::regclass(&table)));
        }
        shape::key(edit::key(&result_from(&input["key"])).as_ref())
    });
}

#[test]
fn redshifts_rows_arent_edited() {
    assert!(edit::edits_rows(Kind::Postgres));
    assert!(!edit::edits_rows(Kind::Redshift));
    let generated = edit::generated(&result_from(
        &json!({"columns": ["attname"], "rows": [["total"], [null], ["sum"]]}),
    ));
    assert_eq!(generated.into_iter().collect::<Vec<_>>(), ["sum", "total"]);
    assert!(edit::generated_sql("'t'").contains("to_regclass('t')"));
}
