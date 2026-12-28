//! MySQL's rows edited, against what Swift's `MySQLOps` answered
//! (`Tests/Answers/database/edit-mysql`, `DatabaseEditingEnginesAnswerTests`).

use overterm_database::dialect::{Dialect, Engine};
use overterm_database::editing::shape;
use overterm_database::monitoring::shape::result_from;
use overterm_database_mysql::edit;
use serde_json::json;

#[test]
fn keys() {
    let dialect = Dialect::new(Engine::Mysql);
    overterm_answers::load("database", "edit-mysql").check(|input| {
        if let Some(ask) = input.get("key-sql") {
            return json!(edit::key_sql(
                ask[0].as_str().unwrap(),
                &dialect.literal(ask[1].as_str().unwrap())
            ));
        }
        if let Some(ask) = input.get("column-kinds-sql") {
            return json!(edit::column_kinds_sql(
                ask[0].as_str().unwrap(),
                &dialect.literal(ask[1].as_str().unwrap())
            ));
        }
        if let Some(kinds) = input.get("read-only") {
            return json!(edit::read_only_columns(&result_from(kinds)));
        }
        shape::key(edit::key(&result_from(&input["key"])).as_ref())
    });
    assert_eq!(edit::CURRENT_SCHEMA, "DATABASE()");
}
