//! A list as CSV or TSV, every cell inert, as Swift's `ListExport` writes it
//! (`Tests/Answers/database/list-export-*`).

use overterm_answers::{load, text, texts};
use overterm_database::export::{Format, inert, list_text};
use serde_json::json;

#[test]
fn a_cell_made_inert() {
    load("database", "list-export-inert").check(|input| json!(inert(text(input, "cell"))));
}

#[test]
fn a_list_as_text() {
    load("database", "list-export-text").check(|input| {
        let format = match text(input, "format") {
            "csv" => Format::Csv,
            "tsv" => Format::Tsv,
            other => panic!("no format {other}"),
        };
        let rows: Vec<Vec<String>> = input["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| {
                row.as_array()
                    .expect("a row")
                    .iter()
                    .map(|it| it.as_str().expect("a cell").to_owned())
                    .collect()
            })
            .collect();
        json!(list_text(format, &texts(input, "columns"), &rows))
    });
}
