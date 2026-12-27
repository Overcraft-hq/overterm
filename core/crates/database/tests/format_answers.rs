//! `overterm_database::format` and `transactions` against what Swift's
//! `SQLFormatter`, `SQLTemplates` and `SQLTransactions` answered
//! (`Tests/Answers/database`, `DatabaseFormatAnswerTests`).

use overterm_answers::{text, texts};
use overterm_database::connection::Kind;
use overterm_database::format::{self, Template};
use overterm_database::transactions::{self, State};
use serde_json::{Map, Value, json};

const KINDS: [(&str, Kind); 6] = [
    ("postgres", Kind::Postgres),
    ("mysql", Kind::Mysql),
    ("sqlite", Kind::Sqlite),
    ("clickhouse", Kind::Clickhouse),
    ("oracle", Kind::Oracle),
    ("redis", Kind::Redis),
];

#[test]
fn a_statement_laid_out() {
    let answers = overterm_answers::load("database", "format");
    answers.check(|input| {
        let statement = text(input, "statement");
        Value::Object(
            KINDS
                .iter()
                .map(|(name, kind)| (name.to_string(), json!(format::format_for(statement, *kind))))
                .collect::<Map<_, _>>(),
        )
    });
    answers.survives("statement", 64, |it| format::format_for(it, Kind::Postgres));
}

#[test]
fn a_tables_statements() {
    overterm_answers::load("database", "templates").check(|input| {
        let columns = texts(input, "columns");
        let key = texts(input, "key");
        let quote = |name: &str| format!("\"{name}\"");
        json!({
            "select": format::template(Template::Select, "\"s\".\"t\"", &columns, &key, 50, quote),
            "insert": format::template(Template::Insert, "\"s\".\"t\"", &columns, &key, 50, quote),
            "update": format::template(Template::Update, "\"s\".\"t\"", &columns, &key, 50, quote),
            "delete": format::template(Template::Delete, "\"s\".\"t\"", &columns, &key, 50, quote),
        })
    });
}

#[test]
fn a_consoles_transaction() {
    let kinds = [
        ("postgres", Kind::Postgres),
        ("mysql", Kind::Mysql),
        ("mariadb", Kind::Mariadb),
        ("sqlite", Kind::Sqlite),
        ("oracle", Kind::Oracle),
    ];
    overterm_answers::load("database", "transactions").check(|input| {
        let run = texts(input, "run");
        let open = input["open"].as_bool().unwrap_or(false);
        let before = State { open, autocommit_touched: false };
        Value::Object(
            kinds
                .iter()
                .map(|(name, kind)| {
                    let after = transactions::after(&run, before, *kind);
                    let (last, ran) = run
                        .split_last()
                        .map_or((None, &run[..]), |(last, ran)| (Some(last.as_str()), ran));
                    let partial = transactions::after_partial(ran, last, before, *kind);
                    let answer = json!({
                        "open": after.open,
                        "autocommit": after.autocommit_touched,
                        "partial-open": partial.open,
                        "partial-autocommit": partial.autocommit_touched,
                    });
                    (name.to_string(), answer)
                })
                .collect::<Map<_, _>>(),
        )
    });
}
