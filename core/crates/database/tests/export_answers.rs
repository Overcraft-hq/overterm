//! `overterm_database::export` against what Swift's `ResultExport` answered
//! (`Tests/Answers/database`, `DatabaseExportAnswerTests`).

use overterm_answers::text;
use overterm_database::export::{self, Format, InsertStyle, Value as Cell};
use serde_json::{Map, Value, json};

fn rows(input: &Value) -> Vec<Vec<Cell>> {
    input["rows"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row.as_array()
                        .map(|it| it.iter().map(|cell| cell.as_str().map(String::from)).collect())
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn every_format() {
    overterm_answers::load("database", "export").check(|input| {
        let columns = overterm_answers::texts(input, "columns");
        let rows = rows(input);
        let table = text(input, "table");
        let mut answer = Map::new();
        for format in Format::ALL {
            answer.insert(
                format.name().into(),
                json!(export::text(format, &columns, &rows, table, true, None)),
            );
        }
        answer.insert(
            "tsv-no-header".into(),
            json!(export::text(Format::Tsv, &columns, &rows, table, false, None)),
        );
        answer.insert(
            "csv-no-header".into(),
            json!(export::text(Format::Csv, &columns, &rows, table, false, None)),
        );
        let identifier = |name: &str| format!("[{name}]");
        let literal = |value: &str| format!("«{value}»");
        let style = InsertStyle {
            identifier: &identifier,
            literal: &literal,
            types: ["int4", "text", "Nullable(Decimal(9, 2))", "", "BIGINT UNSIGNED"]
                .map(String::from)
                .to_vec(),
        };
        answer.insert(
            "insert-styled".into(),
            json!(export::text(Format::Insert, &columns, &rows, table, true, Some(&style))),
        );
        Value::Object(answer)
    });
}

#[test]
fn formats_names() {
    overterm_answers::load("database", "export-formats").check(|input| {
        let format = Format::ALL
            .into_iter()
            .find(|it| it.name() == text(input, "format"))
            .expect("a format");
        json!({"title": format.title(), "extension": format.file_extension()})
    });
}

#[test]
fn a_column_type_that_holds_a_number() {
    let answers = overterm_answers::load("database", "numeric-type");
    answers.check(|input| json!(export::is_numeric(text(input, "type"))));
    answers.survives("type", 64, export::is_numeric);
}

#[test]
fn a_name_as_sql_takes_it() {
    overterm_answers::load("database", "plain-name")
        .check(|input| json!(export::plain_name(text(input, "name"))));
}

#[test]
fn rows_in_a_columns_order() {
    overterm_answers::load("database", "sorted").check(|input| {
        let column = input["column"].as_u64().unwrap_or(0) as usize;
        json!(export::sorted_indexes(
            &rows(input),
            column,
            input["ascending"].as_bool().unwrap_or(true)
        ))
    });
}
