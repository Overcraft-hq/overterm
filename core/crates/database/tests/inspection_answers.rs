//! A result looked into against what Swift answered (`Tests/Answers/database`,
//! `DatabaseInspectionAnswerTests`): the fetched rows searched, a selection
//! summed, a value laid out, Load More's next limit, a browsed statement's place.

use overterm_answers::load;
use overterm_database::inspection;
use serde_json::{Value as Json, json};

fn row(cells: &[Option<&str>]) -> Vec<Option<String>> {
    cells.iter().map(|it| it.map(str::to_owned)).collect()
}

#[test]
fn search() {
    let rows = vec![
        row(&[Some("1"), Some("Ada Quokka"), None]),
        row(&[Some("2"), Some("Grace"), Some("admin")]),
        row(&[Some("3"), Some("ada"), Some("admin")]),
        row(&[Some("4"), Some("Çağla"), Some("İstanbul")]),
        row(&[Some("5"), Some("9.5"), Some(" 20 ")]),
    ];
    load("database", "inspection-search").check(|input| {
        let columns: Option<Vec<usize>> = match input["columns"].as_str().unwrap() {
            "all" => None,
            "second" => Some(vec![1]),
            "third and first" => Some(vec![2, 0]),
            _ => Some(vec![7]),
        };
        let text = input["text"].as_str().unwrap();
        json!(inspection::matching(&rows, text, columns.as_deref()))
    });
}

#[test]
fn summary() {
    let columns: Vec<String> = ["id", "total", "note"].map(str::to_owned).to_vec();
    let rows = [
        row(&[Some("1"), Some("9.5"), Some("a")]),
        row(&[Some("2"), Some("20"), None]),
        row(&[Some("3"), None, Some("c")]),
        row(&[Some("4"), Some(" 1e3 "), Some("-2.25")]),
        row(&[Some("5"), Some("x"), Some("0.1")]),
    ];
    load("database", "inspection-summary").check(|input| {
        if let Some(value) = input.get("number") {
            return inspection::number(value.as_f64().unwrap()).into();
        }
        let (picked, column): (&[usize], Option<usize>) = match input["summary"].as_str().unwrap() {
            "none" => (&[], Some(1)),
            "one" => (&[0], Some(1)),
            "numbers" => (&[0, 1, 2], Some(1)),
            "text" => (&[0, 1, 2], Some(2)),
            "no column" => (&[0, 1], None),
            "exponent" => (&[0, 3], Some(1)),
            "a word among them" => (&[0, 4], Some(1)),
            "past the end" => (&[0, 1], Some(9)),
            _ => (&[3, 4], Some(2)),
        };
        let rows: Vec<Vec<Option<String>>> = picked.iter().map(|it| rows[*it].clone()).collect();
        inspection::summary(&columns, &rows, column).map_or(Json::Null, Json::from)
    });
}

#[test]
fn pretty() {
    load("database", "inspection-pretty").check(|input| {
        let value = input.as_str().unwrap();
        json!({"pretty": inspection::pretty(value), "json": inspection::is_json(value)})
    });
}

#[test]
fn next_limit() {
    load("database", "inspection-next-limit").check(|input| {
        let limit = input["limit"].as_u64().map(|it| it as usize);
        json!(inspection::next_limit(limit, input["step"].as_u64().unwrap() as usize))
    });
}

#[test]
fn place() {
    let text = "SELECT * FROM t;\nSELECT * FROM u LIMIT 5;\n\nSELECT * FROM t;\n";
    let statements = [0..15, 17..40, 43..58];
    load("database", "inspection-place").check(|input| {
        let forms: Vec<String> = input["forms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it.as_str().unwrap().to_owned())
            .collect();
        let caret = input["caret"].as_u64().unwrap() as usize;
        inspection::place(&forms, text, &statements, caret)
            .map_or(Json::Null, |it| json!([it.start, it.len()]))
    });
}
