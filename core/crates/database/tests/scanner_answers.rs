//! `overterm_database::scanner` and `dialect` against what Swift's
//! `SQLScanner` and `SQLDialect` answered (`Tests/Answers/database`,
//! `DatabaseScannerAnswerTests`).

use overterm_answers::text;
use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::scanner::{self, Kind, Refusal};
use serde_json::{Map, Value, json};

fn dialects() -> Vec<(&'static str, Dialect)> {
    let mut all: Vec<(&'static str, Dialect)> =
        Engine::ALL.into_iter().map(|it| (it.name(), Dialect::new(it))).collect();
    all.push(("mysql-no-backslash", Dialect { engine: Engine::Mysql, backslash_escapes: false }));
    all
}

fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Word => "word",
        Kind::Number => "number",
        Kind::String => "string",
        Kind::Name => "name",
        Kind::Symbol => "symbol",
        Kind::LineComment => "line-comment",
        Kind::BlockComment => "block-comment",
    }
}

fn refusal(refusal: &Refusal) -> String {
    match refusal {
        Refusal::OpenString => "open string".into(),
        Refusal::OpenName => "open name".into(),
        Refusal::OpenComment => "open comment".into(),
        Refusal::VersionedComment => "versioned comment".into(),
        Refusal::Ambiguous(what) => format!("ambiguous: {what}"),
    }
}

fn read(text: &str, dialect: Dialect) -> Value {
    match scanner::tokens(text, dialect) {
        Ok(tokens) => json!(
            tokens
                .iter()
                .map(|it| json!([
                    kind(it.kind),
                    it.text,
                    [it.range.start, it.range.end - it.range.start],
                    it.name
                ]))
                .collect::<Vec<_>>()
        ),
        Err(why) => json!(refusal(&why)),
    }
}

#[test]
fn a_statement_as_each_engine_reads_it() {
    let answers = overterm_answers::load("database", "scanner");
    answers.check(|input| {
        let text = text(input, "text");
        Value::Object(
            dialects()
                .into_iter()
                .map(|(name, dialect)| (name.to_string(), read(text, dialect)))
                .collect::<Map<_, _>>(),
        )
    });
    answers.survives("text", 32, |text| {
        dialects()
            .into_iter()
            .map(|(_, dialect)| scanner::tokens(text, dialect))
            .collect::<Vec<_>>()
    });
}

#[test]
fn names_and_values_as_each_engine_writes_them() {
    overterm_answers::load("database", "dialect").check(|input| {
        let text = text(input, "text");
        Value::Object(
            dialects()
                .into_iter()
                .map(|(name, dialect)| {
                    let answer = json!({
                        "identifier": dialect.identifier(text),
                        "literal": dialect.literal(text),
                        "qualified": dialect.qualified(&TableName { schema: Some(text.into()), name: "t".into() }),
                        "unqualified": dialect.qualified(&TableName { schema: Some(String::new()), name: text.into() }),
                    });
                    (name.to_string(), answer)
                })
                .collect::<Map<_, _>>(),
        )
    });
}
