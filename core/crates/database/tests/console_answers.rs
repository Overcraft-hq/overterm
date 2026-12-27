//! `overterm_database::console` against what Swift's `KindConsoleText` kinds
//! answered (`Tests/Answers/database`, `DatabaseConsoleAnswerTests`).

use overterm_answers::text;
use overterm_database::console::duck;
use serde_json::json;

#[test]
fn duckdb() {
    let answers = overterm_answers::load("database", "console-duck");
    answers.check(|input| {
        let statement = text(input, "statement");
        json!({
            "only-reads": duck::only_reads(statement),
            "agent-reads": duck::agent_reads(statement),
            "outside": duck::outside(statement),
            "subject": duck::subject(statement),
        })
    });
    answers.survives("statement", 64, |it| (duck::agent_reads(it), duck::outside(it)));
}

mod dynamo_answers {
    use overterm_answers::{text, texts};
    use overterm_database::console::dynamo;
    use serde_json::{Map, Value, json};

    #[test]
    fn partiql() {
        overterm_answers::load("database", "console-dynamo").check(|input| {
            let statement = text(input, "statement");
            json!({
                "only-reads": dynamo::only_reads(statement),
                "agent-reads": dynamo::agent_reads(statement),
                "danger": dynamo::danger(statement),
                "subject": dynamo::subject(statement),
            })
        });
        overterm_answers::load("database", "dynamo-names")
            .check(|input| json!({"quote": dynamo::quote(text(input, "name")), "browse": dynamo::browse(text(input, "name"))}));
    }

    #[test]
    fn items() {
        overterm_answers::load("database", "dynamo-items").check(|input| {
            let parsed: Vec<Map<String, Value>> =
                serde_json::from_str::<Vec<Value>>(text(input, "items"))
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|it| it.as_object().cloned())
                    .collect();
            let (columns, types, rows) = dynamo::rows(&parsed, &texts(input, "keys"));
            let shown: Vec<Value> = parsed
                .iter()
                .map(|item| {
                    let mut keys: Vec<&String> = item.keys().collect();
                    keys.sort();
                    json!(
                        keys.iter()
                            .map(|key| json!([key, item[*key].as_object().map(dynamo::to_json)]))
                            .collect::<Vec<_>>()
                    )
                })
                .collect();
            json!({"columns": columns, "types": types, "rows": rows, "json": shown})
        });
    }

    #[test]
    fn descriptions_and_errors() {
        overterm_answers::load("database", "dynamo-columns").check(|input| {
            let description: Map<String, Value> = serde_json::from_str(text(input, "description")).unwrap_or_default();
            json!({
                "columns": dynamo::columns("orders", &description).iter().map(|it| json!([it.name, it.kind, it.nullable])).collect::<Vec<_>>(),
                "keys": dynamo::key_names(&description),
            })
        });
        overterm_answers::load("database", "dynamo-errors").check(|input| match dynamo::error_type(text(input, "data").as_bytes()) {
            Some((kind, message)) => json!({"type": kind, "message": message, "explained": dynamo::explain(&kind, &message)}),
            None => Value::Null,
        });
        overterm_answers::load("database", "dynamo-hosts").check(|input| {
            let host = text(input, "host");
            json!({"aws": dynamo::is_aws(host), "endpoint": dynamo::endpoint(if host.starts_with('x') { "cn-north-1" } else { "" })})
        });
    }
}
