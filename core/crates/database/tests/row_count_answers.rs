//! `overterm_database::row_count` against what Swift's `SQLRowCount` answered
//! (`Tests/Answers/database`, `DatabaseRowCountAnswerTests`).

use overterm_answers::text;
use overterm_database::connection::Kind;
use overterm_database::result::QueryResult;
use overterm_database::row_count::{self, Outcome};
use serde_json::{Map, Value, json};

#[test]
fn a_count() {
    let kinds = [
        ("postgres", Kind::Postgres),
        ("mysql", Kind::Mysql),
        ("mariadb", Kind::Mariadb),
        ("sqlite", Kind::Sqlite),
        ("clickhouse", Kind::Clickhouse),
        ("redis", Kind::Redis),
    ];
    let answers = overterm_answers::load("database", "row-count");
    answers.check(|input| {
        let statement = text(input, "statement");
        Value::Object(
            kinds
                .iter()
                .map(|(name, kind)| {
                    let mut one = Map::new();
                    one.insert("applies".into(), json!(row_count::applies(statement, *kind)));
                    match row_count::count(statement, *kind) {
                        Ok(count) => {
                            let sending = row_count::sending(&count, *kind);
                            one.insert(
                                "count".into(),
                                json!({
                                    "table": count.table, "sql": count.sql, "deletes": count.deletes, "schema": count.schema,
                                    "name": count.name, "before": sending.before, "send": sending.count, "after": sending.after,
                                    "cascade": row_count::cascade_query(*kind, count.schema.as_deref(), &count.name),
                                }),
                            );
                        }
                        Err(why) => {
                            one.insert("refused".into(), json!(why.words()));
                        }
                    }
                    (name.to_string(), Value::Object(one))
                })
                .collect::<Map<_, _>>(),
        )
    });
    answers.survives("statement", 64, |it| row_count::count(it, Kind::Postgres));
}

#[test]
fn the_sentence() {
    overterm_answers::load("database", "row-count-sentence").check(|input| {
        let outcome = match text(input, "outcome") {
            "one" => Outcome::Counted {
                rows: 1,
                table: "public.users".into(),
                deletes: false,
                cascades: Vec::new(),
            },
            "none" => Outcome::Counted {
                rows: 0,
                table: "t".into(),
                deletes: true,
                cascades: vec!["a".into()],
            },
            "cascades" => Outcome::Counted {
                rows: 12,
                table: "t".into(),
                deletes: true,
                cascades: "abcdefg".chars().map(String::from).collect(),
            },
            _ => Outcome::NotCounted("it starts with WITH".into()),
        };
        json!(row_count::sentence(&outcome, "Shop"))
    });
    overterm_answers::load("database", "row-count-rows").check(|input| {
        let result = QueryResult {
            columns: vec!["count".into()],
            rows: vec![vec![Some(text(input, "cell").to_string())]],
            ..QueryResult::default()
        };
        json!(row_count::rows(&result))
    });
}
