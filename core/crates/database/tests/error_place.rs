//! Where a statement failed, as each engine says it: `SQLErrorPlaceTests`'
//! cases, the answers Swift's own tests hold.

use std::collections::HashMap;

use overterm_database::dialect::{Dialect, Engine};
use overterm_database::error_place as place;
use overterm_database::{connection::Kind, parameters, sql};

fn text(place: Option<std::ops::Range<usize>>, sql: &str) -> Option<String> {
    place.map(|it| sql::substring(sql, &it))
}

#[test]
fn postgres_counts_characters() {
    let sql = "SELECT 'ığ👍', nope FROM t";
    let position = sql[..sql.find("nope").unwrap()].chars().count() + 1;
    assert_eq!(
        text(place::postgres(Some(&position.to_string()), sql), sql).as_deref(),
        Some("nope")
    );
    let windows = "SELECT 1,\r\n\r\n  nope";
    assert_eq!(text(place::postgres(Some("16"), windows), windows).as_deref(), Some("nope"));
}

#[test]
fn postgres_at_the_end_marks_the_last_word() {
    let sql = "SELECT * FROM \n";
    // Swift's `count` is Characters: "\n" one.
    assert_eq!(
        text(place::postgres(Some(&(sql.chars().count() + 1).to_string()), sql), sql).as_deref(),
        Some("FROM")
    );
    assert_eq!(text(place::postgres(Some("10"), "SELECT (1"), "SELECT (1").as_deref(), Some("1"));
}

#[test]
fn postgres_says_nothing_or_nonsense() {
    for position in [None, Some(""), Some("0"), Some("-3"), Some("x"), Some("99")] {
        assert_eq!(place::postgres(position, "SELECT 1"), None, "{position:?}");
    }
    assert_eq!(place::postgres(Some("1"), "  \n"), None);
}

#[test]
fn a_quoted_name_is_marked_whole() {
    let sql = r#"SELECT * FROM "no such" WHERE 1"#;
    assert_eq!(text(place::postgres(Some("15"), sql), sql).as_deref(), Some(r#""no such""#));
}

#[test]
fn sqlite_counts_bytes() {
    let sql = "SELECT 'ığ👍', nope FROM t";
    let offset = sql.find("nope").unwrap() as i64;
    assert_eq!(
        text(place::sqlite(offset, "no such column: nope", sql), sql).as_deref(),
        Some("nope")
    );
    assert_eq!(place::sqlite(-1, "incomplete input", sql), None, "it can't say");
    assert_eq!(place::sqlite(9, "x", sql), None, "inside a letter");
    assert_eq!(
        place::sqlite(7, "no such column: elsewhere", "SELECT total FROM v"),
        None,
        "a view's own text's offset"
    );
}

fn mysql_said(near: &str, line: usize) -> String {
    format!(
        "You have an error in your SQL syntax; check the manual that corresponds to your MySQL server version for the right syntax to use near '{near}' at line {line}"
    )
}

#[test]
fn mysqls_rest_of_the_statement() {
    let sql = "SELECT 'it''s é👍',\n  id\nFORM orders WHERE note = 'x'";
    assert_eq!(
        text(place::mysql(&mysql_said("orders WHERE note = 'x'", 3), sql), sql).as_deref(),
        Some("orders")
    );
    assert_eq!(
        text(place::mysql(&mysql_said("", 3), sql), sql).as_deref(),
        Some("'"),
        "nothing left: the end"
    );
    let windows = sql.replace('\n', "\r\n");
    assert_eq!(
        text(place::mysql(&mysql_said("orders WHERE note = 'x'", 3), &windows), &windows)
            .as_deref(),
        Some("orders")
    );
}

#[test]
fn mysql_cut_at_80() {
    let tail = format!(
        "orders WHERE {}",
        (0..20).map(|it| format!("id = {it}")).collect::<Vec<_>>().join(" OR ")
    );
    let sql = format!("SELECT id\nFORM {tail}");
    assert_eq!(
        text(place::mysql(&mysql_said(&tail[..80], 2), &sql), &sql).as_deref(),
        Some("orders")
    );
    let twice = "SELECT 1\nx y, x y, z";
    assert_eq!(
        text(place::mysql(&mysql_said("x y", 2), twice), twice).as_deref(),
        Some("x y, x y, z")
    );
    assert_eq!(
        text(place::mysql(&mysql_said("other", 2), twice), twice).as_deref(),
        Some("x y, x y, z")
    );
    assert_eq!(place::mysql(&mysql_said("other", 9), twice), None, "no such line");
}

#[test]
fn mysql_with_no_place() {
    assert_eq!(place::mysql("Unknown column 'nope' in 'field list'", "SELECT nope"), None);
    assert_eq!(place::mysql("Table 'shop.nope' doesn't exist", "SELECT * FROM nope"), None);
}

#[test]
fn clickhouse() {
    let sql = "SELECT 'é', 1 FORM t";
    let byte = sql.find("FORM").unwrap() + 1;
    let said = format!(
        "Syntax error: failed at position {byte} ('FORM') (line 1, col {byte}): FORM t. Expected one of: token, Comma, FROM"
    );
    assert_eq!(text(place::clickhouse(&said, sql), sql).as_deref(), Some("FORM"));
    assert_eq!(
        text(
            place::clickhouse(&format!("Syntax error: failed at position {byte}: FORM t."), sql),
            sql
        )
        .as_deref(),
        Some("FORM")
    );
    assert_eq!(
        place::clickhouse(&said.replace("'FORM'", "'WHERE'"), sql),
        None,
        "another text's place"
    );
    assert_eq!(
        text(
            place::clickhouse("Syntax error: failed at position 9 (end of query): .", "SELECT  "),
            "SELECT  "
        )
        .as_deref(),
        Some("SELECT")
    );
    assert_eq!(
        place::clickhouse(
            "Unknown expression identifier `nope` in scope SELECT nope",
            "SELECT nope"
        ),
        None
    );
}

#[test]
fn bigquery() {
    let sql = "SELECT '👍é',\n\tnope\nFROM t";
    assert_eq!(
        text(place::bigquery("Unrecognized name: nope at [2:9]", sql), sql).as_deref(),
        Some("nope")
    );
    assert_eq!(
        text(place::bigquery("Syntax error: Unexpected string at [1:8]", sql), sql).as_deref(),
        Some("'👍é'")
    );
    assert_eq!(place::bigquery("Unrecognized name: nope at [2:3]", sql), None, "inside a tab");
    assert_eq!(place::bigquery("Unrecognized name: nope at [7:1]", sql), None);
    assert_eq!(
        place::bigquery("Invalid view v: Unrecognized name: nope at [1:8]", sql),
        None,
        "the view's own text"
    );
    assert_eq!(place::bigquery("Table \"t\" must be qualified with a dataset", sql), None);
}

#[test]
fn duckdb_drawn_places() {
    let sql = "SELECT id,\n  nope\nFROM orders";
    let said = "Binder Error: Referenced column \"nope\" not found\n\nLINE 2:   nope\n          ^";
    assert_eq!(text(place::duckdb(said, sql), sql).as_deref(), Some("nope"));
    let long = "SELECT 1,\n  'é👍', nope\nFROM orders";
    let said = "Binder Error: Referenced column \"nope\" not found\n\nLINE 2:   'é👍', nope\n                ^";
    assert_eq!(
        text(place::duckdb(said, long), long).as_deref(),
        Some("'é👍', nope"),
        "after a letter not ASCII only the line"
    );
    assert_eq!(place::duckdb("Catalog Error: no such table", sql), None);
}

#[test]
fn a_place_is_mapped_back_over_parameters() {
    let written = "SELECT :first, ':no', :second::int, nope, :first";
    let values: HashMap<String, String> =
        [("first".into(), "it's 👍".into()), ("second".into(), "NULL".into())].into();
    let sent =
        parameters::filled(&[written.to_string()], &values, Kind::Postgres).unwrap().remove(0);
    let postgres = Dialect::new(Engine::Postgres);
    let find = |text: &str, word: &str| {
        let at = text.find(word).unwrap();
        let start = text[..at].encode_utf16().count();
        start..start + word.encode_utf16().count()
    };
    let back = |word: &str| {
        text(place::written(&find(&sent, word), written, &values, postgres, &sent), written)
    };
    assert_eq!(back("nope").as_deref(), Some("nope"));
    assert_eq!(back("'it''s 👍'").as_deref(), Some(":first"), "a value's place is its :name");
    assert_eq!(back("s 👍").as_deref(), Some(":first"), "and so is one inside it");
    assert_eq!(back("NULL").as_deref(), Some(":second"));
    assert_eq!(back("int").as_deref(), Some("int"));
    let at = sent.rfind("'it''s 👍'").unwrap();
    let start = sent[..at].encode_utf16().count();
    let last = start..start + "'it''s 👍'".encode_utf16().count();
    let first_written = written[..written.rfind(":first").unwrap()].encode_utf16().count();
    assert_eq!(
        place::written(&last, written, &values, postgres, &sent).map(|it| it.start),
        Some(first_written)
    );
    let other: HashMap<String, String> =
        [("first".into(), "x".into()), ("second".into(), "1".into())].into();
    assert_eq!(
        place::written(&last, written, &other, postgres, &sent),
        None,
        "other values than were sent"
    );
    assert_eq!(place::written(&last, written, &HashMap::new(), postgres, &sent), None);
}

#[test]
fn a_typed_value_as_sql() {
    let postgres = Dialect::new(Engine::Postgres);
    assert_eq!(parameters::value(" null ", postgres), "NULL");
    assert_eq!(parameters::value("12.5", postgres), "12.5");
    assert_eq!(parameters::value("007", postgres), "'007'");
    assert_eq!(parameters::value("-0", postgres), "-0");
    assert_eq!(parameters::value("it's", postgres), "'it''s'");
    assert_eq!(
        parameters::names(&["select :a, :b, :a".into(), "select :c".into()], Kind::Postgres),
        ["a", "b", "c"]
    );
    assert!(parameters::names(&["GET :a".into()], Kind::Redis).is_empty());
}

/// Every engine's reading against what Swift answered
/// (`Tests/Answers/database/error-place.jsonl`, `DatabaseErrorPlaceAnswerTests`).
#[test]
fn each_engines_words_as_swift_reads_them() {
    use serde_json::{Value, json};
    let range = |it: Option<std::ops::Range<usize>>| {
        it.map_or(Value::Null, |it| json!([it.start, it.end - it.start]))
    };
    overterm_answers::load("database", "error-place").check(|input| {
        let sql = overterm_answers::text(input, "sql");
        let list = |field: &str| input[field].as_array().cloned().unwrap_or_default();
        json!({
            "postgres": list("postgres").iter().map(|it| range(place::postgres(it.as_str(), sql))).collect::<Vec<_>>(),
            "sqlite": list("sqlite").iter().map(|it| range(place::sqlite(it[0].as_i64().unwrap_or(0), it[1].as_str().unwrap_or(""), sql))).collect::<Vec<_>>(),
            "mysql": list("mysql").iter().map(|it| range(place::mysql(it.as_str().unwrap_or(""), sql))).collect::<Vec<_>>(),
            "clickhouse": list("clickhouse").iter().map(|it| range(place::clickhouse(it.as_str().unwrap_or(""), sql))).collect::<Vec<_>>(),
            "bigquery": list("bigquery").iter().map(|it| range(place::bigquery(it.as_str().unwrap_or(""), sql))).collect::<Vec<_>>(),
            "duckdb": list("duckdb").iter().map(|it| range(place::duckdb(it.as_str().unwrap_or(""), sql))).collect::<Vec<_>>(),
            "token": (0..=sql.encode_utf16().count() + 1).map(|it| range(place::token(it, sql))).collect::<Vec<_>>(),
        })
    });
}
