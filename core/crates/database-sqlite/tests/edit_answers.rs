//! SQLite's rows edited, against what Swift's `SQLiteOps` answered
//! (`Tests/Answers/database/edit-sqlite`, `DatabaseEditingEnginesAnswerTests`).

use overterm_database::dialect::TableName;
use overterm_database::editing::shape;
use overterm_database::monitoring::shape::result_from;
use overterm_database::result::QueryResult;
use overterm_database_sqlite::edit;
use serde_json::json;

#[test]
fn keys() {
    overterm_answers::load("database", "edit-sqlite").check(|input| {
        let indexes: Vec<(String, Vec<String>)> = input["indexes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| {
                let columns = it[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|it| it.as_str().unwrap().to_string())
                    .collect();
                (it[0].as_str().unwrap().to_string(), columns)
            })
            .collect();
        let table = TableName {
            schema: Some(edit::MAIN.into()),
            name: input["table"].as_str().unwrap().into(),
        };
        shape::key(
            edit::key(
                table,
                &result_from(&input["info"]),
                &indexes,
                input["without-rowid"].as_bool().unwrap(),
            )
            .as_ref(),
        )
    });
}

#[test]
fn the_statements_that_find_a_key() {
    assert_eq!(
        edit::kind_sql("main", "it's"),
        "SELECT type, sql FROM \"main\".sqlite_master WHERE name = 'it''s' COLLATE NOCASE"
    );
    assert_eq!(edit::table_info_sql("aux", "t"), "PRAGMA \"aux\".table_xinfo('t')");
    assert_eq!(edit::index_list_sql("main", "t"), "PRAGMA \"main\".index_list('t')");
    assert_eq!(edit::index_info_sql("main", "t_a"), "PRAGMA \"main\".index_info('t_a')");
    assert!(edit::without_rowid("CREATE TABLE t (a PRIMARY KEY) without\n\trowid"));
    assert!(edit::without_rowid("create table t (without int) WITHOUT ROWID"));
    assert!(!edit::without_rowid("CREATE TABLE t (a) -- WITHOUTROWID"));
    assert!(!edit::without_rowid("CREATE TABLE t (a)"));
    let list = result_from(&json!({
        "columns": ["seq", "name", "unique", "origin", "partial"],
        "rows": [["0", "pk_auto", "1", "pk", "0"], ["1", "t_a", "1", "u", "0"], ["2", "t_b", "0", "c", "0"], ["3", "t_c", "1", "c", "1"], ["4", null, "1", "c", "0"]],
    }));
    assert_eq!(edit::unique_indexes(&list), ["t_a"]);
    let info = result_from(
        &json!({"columns": ["seqno", "cid", "name"], "rows": [["0", "1", "a"], ["1", "-1", null]]}),
    );
    assert_eq!(edit::index_columns(&info), ["a"]);
    assert_eq!(edit::index_columns(&QueryResult::default()), Vec::<String>::new());
}
