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

mod cypher_answers {
    use overterm_answers::text;
    use overterm_database::completion::CatalogTable;
    use overterm_database::console::cypher;
    use serde_json::{Value, json};

    #[test]
    fn cypher() {
        let answers = overterm_answers::load("database", "console-cypher");
        answers.check(|input| {
            let statement = text(input, "statement");
            json!({
                "statements": cypher::statements(statement).iter().map(|it| json!([it.start, it.end - it.start])).collect::<Vec<_>>(),
                "verb": cypher::verb(statement),
                "only-reads": cypher::only_reads(statement),
                "agent-reads": cypher::agent_reads(statement),
                "danger": cypher::danger(statement),
                "subject": cypher::subject(statement),
                "stripped": cypher::stripped(statement),
                "procedures": cypher::procedures(&cypher::stripped(statement)),
                "use": cypher::use_database(statement).map(|(database, rest)| json!([database, rest])),
            })
        });
        answers.survives("statement", 64, |it| {
            (cypher::verb(it), cypher::agent_reads(it), cypher::danger(it), cypher::statements(it))
        });
        overterm_answers::load("database", "cypher-names").check(|input| {
            let name = text(input, "name");
            let database = if name == "Person" { "movies" } else { "" };
            let schema = if name == "_x9" { "other" } else { "neo4j" };
            let table = CatalogTable {
                schema: schema.into(),
                name: name.into(),
                is_view: false,
                detail: None,
            };
            json!({
                "name": cypher::name(name),
                "relationship": cypher::relationship_type(name),
                "browse": cypher::browse(&table, database, 25),
                "database": database,
                "schema": schema,
            })
        });
    }

    #[test]
    fn answers() {
        let answers = overterm_answers::load("database", "neo4j-answers");
        answers.check(|input| {
            let data = text(input, "data").as_bytes();
            match cypher::answer(data, input["limit"].as_u64().unwrap_or(0) as usize) {
                Ok(parsed) => json!({
                    "columns": parsed.result.columns,
                    "types": parsed.result.types,
                    "rows": parsed.result.rows,
                    "truncated": parsed.result.truncated,
                    "message": parsed.result.message,
                    "errors": parsed.errors.iter().map(|(code, message)| json!([code, message])).collect::<Vec<_>>(),
                    "raw-rows": cypher::raw_rows(data).len(),
                }),
                Err(error) => json!({"error": error.to_string()}),
            }
        });
        answers.survives("data", 64, |it| cypher::answer(it.as_bytes(), 10).map(|it| it.result));
        overterm_answers::load("database", "neo4j-errors").check(|input| {
            Value::from(cypher::explain(text(input, "code"), text(input, "message")))
        });
    }
}

mod rabbit_answers {
    use overterm_answers::text;
    use overterm_database::completion::CatalogTable;
    use overterm_database::console::rabbit::{self, Command};
    use serde_json::{Map, Value, json};

    fn command(statement: &str) -> Value {
        match rabbit::parse(statement) {
            Ok(Command::Use(vhost)) => json!({"use": vhost}),
            Ok(Command::Peek { queue, count }) => json!({"peek": [queue, count]}),
            Ok(Command::Publish { exchange, routing_key, payload }) => {
                json!({"publish": [exchange, routing_key, payload]})
            }
            Ok(Command::Purge(queue)) => json!({"purge": queue}),
            Ok(Command::Api { method, path, body }) => json!({"api": [method, path, body]}),
            Err(problem) => json!({"problem": problem.0}),
        }
    }

    fn table(name: &str, schema: &str) -> CatalogTable {
        CatalogTable { schema: schema.into(), name: name.into(), is_view: false, detail: None }
    }

    #[test]
    fn the_console() {
        let answers = overterm_answers::load("database", "console-rabbit");
        answers.check(|input| {
            let statement = text(input, "statement");
            json!({
                "command": command(statement),
                "verb": rabbit::verb(statement),
                "only-reads": rabbit::only_reads(statement),
                "agent-reads": rabbit::agent_reads(statement),
                "danger": rabbit::danger(statement),
                "subject": rabbit::subject(statement),
            })
        });
        answers.survives("statement", 64, |it| (rabbit::parse(it), rabbit::agent_reads(it)));
        overterm_answers::load("database", "rabbit-statements").check(|input| {
            json!(
                rabbit::statements(text(input, "text"))
                    .iter()
                    .map(|it| json!([it.start, it.end - it.start]))
                    .collect::<Vec<_>>()
            )
        });
        overterm_answers::load("database", "rabbit-names").check(|input| {
            let name = text(input, "name");
            json!({
                "quoted": rabbit::quoted(name),
                "segment": rabbit::segment(name),
                "exchange": rabbit::exchange_name(name),
                "browse-queue": rabbit::browse(&table(name, "/"), 500),
                "browse-exchange": rabbit::browse(&table(&format!("exchange:{name}"), name), 5),
            })
        });
    }

    #[test]
    fn the_answers() {
        overterm_answers::load("database", "rabbit-queues").check(|input| {
            let queue: Map<String, Value> =
                serde_json::from_str(text(input, "queue")).unwrap_or_default();
            json!(rabbit::queue_detail(&queue))
        });
        overterm_answers::load("database", "rabbit-bindings").check(|input| {
            let bindings: Vec<Map<String, Value>> =
                serde_json::from_str::<Vec<Value>>(text(input, "bindings"))
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|it| it.as_object().cloned())
                    .collect();
            json!(
                rabbit::binding_columns(&bindings)
                    .iter()
                    .map(|it| json!([it.table, it.name, it.kind]))
                    .collect::<Vec<_>>()
            )
        });
        overterm_answers::load("database", "rabbit-messages").check(|input| {
            let data = text(input, "data").as_bytes();
            let messages = match rabbit::messages(data, input["limit"].as_u64().unwrap_or(0) as usize) {
                Ok(result) => json!({"columns": result.columns, "types": result.types, "rows": result.rows, "truncated": result.truncated}),
                Err(problem) => json!({"problem": problem.0}),
            };
            json!({"messages": messages, "ready": rabbit::ready_count(data)})
        });
        let rows = overterm_answers::load("database", "rabbit-rows");
        rows.check(|input| match rabbit::rows(text(input, "data").as_bytes(), input["limit"].as_u64().unwrap_or(0) as usize) {
            Ok(result) => json!({
                "columns": result.columns, "types": result.types, "rows": result.rows, "truncated": result.truncated, "message": result.message,
            }),
            Err(_) => json!({"error": true}),
        });
        rows.survives("data", 64, |it| rabbit::rows(it.as_bytes(), 10));
        overterm_answers::load("database", "rabbit-said").check(|input| {
            json!(rabbit::said(
                text(input, "data").as_bytes(),
                input["status"].as_u64().unwrap_or(0) as u16
            ))
        });
    }
}

mod influx_answers {
    use overterm_answers::text;
    use overterm_database::completion::CatalogTable;
    use overterm_database::console::influx::{self, Version};
    use serde_json::json;

    #[test]
    fn the_console() {
        let answers = overterm_answers::load("database", "console-influx");
        answers.check(|input| {
            let statement = text(input, "statement");
            json!({
                "verb": influx::verb(statement),
                "flux": influx::is_flux(statement),
                "only-reads": influx::only_reads(statement),
                "agent-reads": influx::agent_reads(statement),
                "danger": influx::danger(statement),
                "subject": influx::subject(statement),
                "line-protocol": influx::line_protocol(statement),
                "use": influx::use_database(statement).map(|(database, rest)| json!([database, rest])),
            })
        });
        answers.survives("statement", 32, |it| {
            (influx::agent_reads(it), influx::subject(it), influx::statements(it))
        });
        overterm_answers::load("database", "influx-statements").check(|input| {
            json!(
                influx::statements(text(input, "text"))
                    .iter()
                    .map(|it| json!([it.start, it.end - it.start]))
                    .collect::<Vec<_>>()
            )
        });
        overterm_answers::load("database", "influx-browse").check(|input| {
            let table = CatalogTable {
                schema: text(input, "schema").into(),
                name: text(input, "name").into(),
                is_view: false,
                detail: None,
            };
            json!({
                "v1": influx::browse(&table, Some(Version::V1), 7),
                "v2": influx::browse(&table, Some(Version::V2), 7),
                "quote": influx::quote(text(input, "name")),
            })
        });
        overterm_answers::load("database", "influx-version").check(|input| {
            json!(Version::from_header(Some(text(input, "header"))).map(Version::raw))
        });
    }

    #[test]
    fn the_answers() {
        let queries = overterm_answers::load("database", "influx-query");
        queries.check(|input| {
            let limit = input["limit"].as_u64().unwrap_or(0) as usize;
            match influx::influxql(text(input, "data").as_bytes()) {
                Ok(statements) => json!(
                    statements
                        .iter()
                        .map(|series| {
                            let result = influx::rows(series, limit);
                            json!({"columns": result.columns, "rows": result.rows, "truncated": result.truncated})
                        })
                        .collect::<Vec<_>>()
                ),
                Err(error) => json!({"error": error.to_string()}),
            }
        });
        queries.survives("data", 32, |it| influx::influxql(it.as_bytes()));
        let csv = overterm_answers::load("database", "influx-csv");
        csv.check(|input| {
            let text = text(input, "csv");
            let limit = input["limit"].as_u64().unwrap_or(0) as usize;
            let flux = match influx::flux(text, limit) {
                Ok(result) => json!({"columns": result.columns, "types": result.types, "rows": result.rows, "truncated": result.truncated}),
                Err(error) => json!({"error": error.to_string()}),
            };
            let plain = influx::plain_csv(text, limit);
            json!({
                "flux": flux,
                "csv": influx::csv(text),
                "plain": {"columns": plain.columns, "rows": plain.rows, "truncated": plain.truncated},
                "column": influx::column("_value", &plain),
            })
        });
        csv.survives("csv", 32, |it| (influx::flux(it, 10), influx::plain_csv(it, 10)));
    }
}

mod ksql_answers {
    use overterm_answers::text;
    use overterm_database::completion::CatalogTable;
    use overterm_database::console::ksql::{self, QueryLine};
    use serde_json::{Value, json};

    #[test]
    fn the_console() {
        let answers = overterm_answers::load("database", "console-ksql");
        answers.check(|input| {
            let statement = text(input, "statement");
            json!({
                "body": ksql::body(statement),
                "verb": ksql::verb(statement),
                "only-reads": ksql::only_reads(statement),
                "agent-reads": ksql::agent_reads(statement),
                "query": ksql::is_query(statement),
                "push": ksql::is_push(statement),
                "danger": ksql::danger(statement),
                "subject": ksql::subject(statement),
            })
        });
        answers.survives("statement", 32, |it| (ksql::subject(it), ksql::danger(it)));
        overterm_answers::load("database", "ksql-tree").check(|input| {
            let (schema, name) = (text(input, "schema"), text(input, "name"));
            let table = CatalogTable {
                schema: schema.into(),
                name: name.into(),
                is_view: false,
                detail: None,
            };
            json!({
                "browse": ksql::browse(&table, 500),
                "show": ksql::show(schema),
                "title": ksql::browse_title(&table),
                "identifier": ksql::identifier(name),
            })
        });
    }

    #[test]
    fn the_answers() {
        let results = overterm_answers::load("database", "ksql-result");
        results.check(|input| {
            let data = text(input, "data").as_bytes();
            match ksql::result(data) {
                Ok(result) => {
                    let count = result.columns.len();
                    let sources = if count >= 4 { ksql::source_tables(data, "tables").unwrap_or_default() } else { Vec::new() };
                    let queries = if count >= 4 { ksql::query_tables(data).unwrap_or_default() } else { Vec::new() };
                    let topics = if count >= 2 { ksql::topic_tables(data).unwrap_or_default() } else { Vec::new() };
                    json!({
                        "columns": result.columns,
                        "types": result.types,
                        "rows": result.rows,
                        "message": result.message,
                        "sources": sources.iter().map(|it| json!([it.name, it.is_view, it.detail])).collect::<Vec<_>>(),
                        "queries": queries.iter().map(|it| json!([it.name, it.detail])).collect::<Vec<_>>(),
                        "topics": topics.iter().map(|it| json!([it.name, it.detail])).collect::<Vec<_>>(),
                    })
                }
                Err(problem) => json!({"problem": problem.0}),
            }
        });
        results.survives("data", 32, |it| ksql::result(it.as_bytes()));
        overterm_answers::load("database", "ksql-columns").check(|input| {
            json!(
                ksql::source_columns(text(input, "data").as_bytes())
                    .unwrap_or_default()
                    .iter()
                    .map(|it| json!([it.table, it.name, it.kind]))
                    .collect::<Vec<_>>()
            )
        });
        let lines = overterm_answers::load("database", "ksql-lines");
        lines.check(|input| match ksql::query_line(text(input, "line")) {
            Some(QueryLine::Header { query_id, columns, types }) => {
                json!({"header": [query_id, columns, types]})
            }
            Some(QueryLine::Row(values)) => json!({"row": values}),
            Some(QueryLine::End(text)) => json!({"end": text}),
            Some(QueryLine::Error(text)) => json!({"error": text}),
            Some(QueryLine::Text(text)) => json!({"text": text}),
            None => Value::Null,
        });
        lines.survives("line", 32, ksql::query_line);
    }
}

mod oracle_answers {
    use overterm_answers::text;
    use overterm_database::completion::CatalogTable;
    use overterm_database::console::oracle;
    use serde_json::{Value, json};

    fn bytes(input: &Value) -> Vec<u8> {
        input["bytes"]
            .as_array()
            .map(|it| it.iter().map(|b| b.as_u64().unwrap_or(0) as u8).collect())
            .unwrap_or_default()
    }

    #[test]
    fn the_console() {
        let answers = overterm_answers::load("database", "console-oracle");
        answers.check(|input| {
            let statement = text(input, "statement");
            json!({
                "statements": oracle::statements(statement).iter().map(|it| json!([it.start, it.end - it.start])).collect::<Vec<_>>(),
                "words": oracle::words(statement, 4),
                "block": oracle::is_block(statement),
                "verb": oracle::verb(statement),
                "only-reads": oracle::only_reads(statement),
                "agent-reads": oracle::agent_reads(statement),
                "danger": oracle::danger(statement),
                "subject": oracle::subject(statement),
                "stripped": oracle::stripped(statement),
                "prepared": oracle::prepared(statement),
                "described": oracle::described(statement).map(|(owner, name)| json!([owner, name])),
            })
        });
        answers.survives("statement", 32, |it| {
            (oracle::statements(it), oracle::danger(it), oracle::prepared(it))
        });
        overterm_answers::load("database", "oracle-statements").check(|input| {
            json!(
                oracle::statements(text(input, "text"))
                    .iter()
                    .map(|it| json!([it.start, it.end - it.start]))
                    .collect::<Vec<_>>()
            )
        });
        overterm_answers::load("database", "oracle-names").check(|input| {
            let name = text(input, "name");
            let table = CatalogTable { schema: "SCOTT".into(), name: name.into(), is_view: false, detail: None };
            json!({"quoted": oracle::quoted(name), "split": oracle::split_name(name), "browse": oracle::browse(&table, 9)})
        });
        overterm_answers::load("database", "oracle-types").check(|input| {
            json!(oracle::type_name(
                text(input, "type"),
                input["length"].as_i64(),
                input["precision"].as_i64(),
                input["scale"].as_i64(),
                input["char-length"].as_i64(),
                input["char-used"].as_str(),
            ))
        });
    }

    #[test]
    fn addresses_and_values() {
        let addresses = overterm_answers::load("database", "oracle-addresses");
        addresses.check(|input| match oracle::parse_address(text(input, "text")) {
            Some(it) => json!({
                "host": it.host, "port": it.port, "service": it.service, "sid": it.sid, "tls": it.tls, "user": it.user, "password": it.password,
            }),
            None => Value::Null,
        });
        addresses.survives("text", 32, oracle::parse_address);
        overterm_answers::load("database", "oracle-numbers")
            .check(|input| json!(oracle::number(&bytes(input))));
        overterm_answers::load("database", "oracle-dates").check(|input| {
            json!(oracle::date_time(&bytes(input), input["zone"].as_bool().unwrap_or(false)))
        });
        overterm_answers::load("database", "oracle-intervals").check(|input| {
            json!(oracle::interval(&bytes(input), input["year"].as_bool().unwrap_or(false)))
        });
        overterm_answers::load("database", "oracle-hex")
            .check(|input| json!(oracle::hex(&bytes(input))));
    }
}

mod kafka_answers {
    use overterm_answers::text;
    use overterm_database::completion::CatalogTable;
    use overterm_database::console::kafka::{
        self, Command, ConfigChange, ResetTarget, Start, TailStart,
    };
    use overterm_database::result::QueryResult;
    use serde_json::{Value, json};

    fn tail(start: TailStart) -> Value {
        match start {
            TailStart::Latest => json!("latest"),
            TailStart::Beginning => json!("beginning"),
            TailStart::Offset(o) => json!({"offset": o}),
            TailStart::Time(ms) => json!({"time": ms}),
            TailStart::Ago(s) => json!({"ago": s}),
        }
    }

    fn describe(command: &Command) -> Value {
        match command {
            Command::Topics => json!({"topics": true}),
            Command::Groups => json!({"groups": true}),
            Command::Describe(t) => json!({"describe": t}),
            Command::Lag(g) => json!({"lag": g}),
            Command::Configs(t) => json!({"configs": t}),
            Command::DeleteTopic(t) => json!({"delete": t}),
            Command::Peek { topic, count, partition, from } => {
                let start = match from {
                    Start::Newest => json!("newest"),
                    Start::Beginning => json!("beginning"),
                    Start::Offset(o) => json!({"offset": o}),
                };
                json!({"peek": [topic, count, partition, start]})
            }
            Command::Tail { topic, partition, from } => {
                json!({"tail": [topic, partition, tail(*from)]})
            }
            Command::Publish { topic, partition, key, value } => {
                json!({"publish": [topic, partition, key, value]})
            }
            Command::CreateTopic(t) => {
                json!({"create": [t.name, t.partitions, t.replication, t.configs.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()]})
            }
            Command::AlterTopic(topic, changes) => {
                let said: Vec<Value> = changes
                    .iter()
                    .map(|change| match change {
                        ConfigChange::Set(k, v) => json!(["set", k, v]),
                        ConfigChange::Reset(k) => json!(["reset", k]),
                    })
                    .collect();
                json!({"alter": [topic, said]})
            }
            Command::ResetOffsets { group, topic, to, execute } => {
                let target = match to {
                    ResetTarget::Earliest => json!("earliest"),
                    ResetTarget::Latest => json!("latest"),
                    ResetTarget::Timestamp(ms) => json!({"timestamp": ms}),
                    ResetTarget::Offset(o) => json!({"offset": o}),
                };
                json!({"reset": [group, topic, target, execute]})
            }
        }
    }

    #[test]
    fn the_console() {
        let answers = overterm_answers::load("database", "console-kafka");
        answers.check(|input| {
            let statement = text(input, "statement");
            let parsed = kafka::parse(statement);
            json!({
                "command": match &parsed {
                    Ok(command) => describe(command),
                    Err(problem) => json!({"problem": problem.0}),
                },
                "spelled": parsed.as_ref().ok().map(kafka::spelled),
                "verb": kafka::verb(statement),
                "only-reads": kafka::only_reads(statement),
                "preview": kafka::preview(statement),
                "note": kafka::preview_note(statement),
                "danger": kafka::danger(statement),
                "typed": kafka::typed_name(statement),
                "subject": kafka::subject(statement),
            })
        });
        answers.survives("statement", 32, kafka::parse);
        overterm_answers::load("database", "kafka-statements").check(|input| {
            json!(
                kafka::statements(text(input, "text"))
                    .iter()
                    .map(|it| json!([it.start, it.end - it.start]))
                    .collect::<Vec<_>>()
            )
        });
    }

    #[test]
    fn times_and_values() {
        overterm_answers::load("database", "kafka-milliseconds")
            .check(|input| json!(kafka::milliseconds(text(input, "text"))));
        let zone =
            jiff::tz::TimeZone::fixed(jiff::tz::Offset::from_seconds(3 * 3600).expect("an offset"));
        overterm_answers::load("database", "kafka-tail-start").check(
            |input| match kafka::tail_start(text(input, "word"), &zone) {
                Some(start) => {
                    json!({"start": tail(start), "spelled": start.spelled(), "said": start.said()})
                }
                None => Value::Null,
            },
        );
        overterm_answers::load("database", "kafka-values").check(|input| {
            let bytes: Option<Vec<u8>> = input["bytes"]
                .as_array()
                .map(|it| it.iter().map(|b| b.as_u64().unwrap_or(0) as u8).collect());
            json!(kafka::text(
                bytes.as_deref(),
                input["size"].as_u64().map(|it| it as usize),
                input["cut"].as_u64().unwrap_or(0) as usize
            ))
        });
        let previews = [
            QueryResult {
                columns: ["topic", "partition", "current", "new"].map(String::from).to_vec(),
                rows: (0..52)
                    .map(|n: i64| {
                        vec![
                            Some("t".into()),
                            Some(n.to_string()),
                            (n != 1).then(|| n.to_string()),
                            Some((n + 10).to_string()),
                        ]
                    })
                    .collect(),
                ..QueryResult::default()
            },
            QueryResult::said("No partitions."),
            QueryResult {
                columns: vec!["a".into()],
                rows: vec![vec![Some("x".into())]],
                ..QueryResult::default()
            },
        ];
        overterm_answers::load("database", "kafka-preview").check(|input| {
            json!(kafka::preview_text(&previews[input["preview"].as_u64().unwrap_or(0) as usize]))
        });
        overterm_answers::load("database", "kafka-names").check(|input| {
            let name = text(input, "name");
            let table = |schema: &str| CatalogTable { schema: schema.into(), name: name.into(), is_view: false, detail: None };
            json!({"quoted": kafka::quoted(name), "topic": kafka::browse(&table("topics"), 5000), "group": kafka::browse(&table("groups"), 5)})
        });
    }
}

mod connect_answers {
    use std::collections::BTreeMap;

    use overterm_answers::text;
    use overterm_database::completion::CatalogTable;
    use overterm_database::console::connect::{self, Command, Problem};
    use overterm_database::result::QueryResult;
    use serde_json::{Value, json};

    fn describe(command: &Command) -> Value {
        match command {
            Command::Info => json!("info"),
            Command::Connectors => json!("connectors"),
            Command::Plugins => json!("plugins"),
            Command::Status(n) => json!({"status": n}),
            Command::Config(n) => json!({"config": n}),
            Command::Pause(n) => json!({"pause": n}),
            Command::Resume(n) => json!({"resume": n}),
            Command::Delete(n) => json!({"delete": n}),
            Command::Restart { name, task, only_failed } => {
                json!({"restart": [name, task, only_failed]})
            }
            Command::Create { name, config } => json!({"create": [name, config]}),
            Command::Update { name, set, remove } => json!({"update": [name, set, remove]}),
            Command::Replace { name, config } => json!({"replace": [name, config]}),
            Command::Diff(inner) => json!({"diff": describe(inner)}),
        }
    }

    fn result(read: Result<QueryResult, Problem>) -> Value {
        match read {
            Ok(r) => {
                json!({"columns": r.columns, "types": r.types, "rows": r.rows, "message": r.message})
            }
            Err(problem) => json!({"problem": problem.0}),
        }
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn the_console() {
        let answers = overterm_answers::load("database", "console-connect");
        answers.check(|input| {
            let statement = text(input, "statement");
            let parsed = connect::parse(statement);
            json!({
                "command": match &parsed {
                    Ok(command) => describe(command),
                    Err(problem) => json!({"problem": problem.0}),
                },
                "spelled": parsed.as_ref().ok().map(connect::spelled),
                "verb": connect::verb(statement),
                "only-reads": connect::only_reads(statement),
                "danger": connect::danger(statement),
                "preview": connect::preview(statement),
                "note": connect::preview_note(statement),
                "typed": connect::typed_name(statement),
                "subject": connect::subject(statement),
            })
        });
        answers.survives("statement", 32, connect::parse);
        overterm_answers::load("database", "connect-statements").check(|input| {
            json!(
                connect::statements(text(input, "text"))
                    .iter()
                    .map(|it| json!([it.start, it.end - it.start]))
                    .collect::<Vec<_>>()
            )
        });
        overterm_answers::load("database", "connect-names").check(|input| {
            let name = text(input, "name");
            let table = |schema: &str| CatalogTable { schema: schema.into(), name: name.into(), is_view: false, detail: None };
            json!({"quoted": connect::quoted(name), "browse": connect::browse(&table("connectors")), "other": connect::browse(&table("plugins"))})
        });
    }

    #[test]
    fn changes_and_values() {
        let old = map(&[
            ("a", "1"),
            ("password", "x"),
            ("url", "http://u:p@h"),
            ("gone", "g"),
            ("secret.key", "s1"),
        ]);
        let new = connect::merged(
            &old,
            &map(&[("a", "2"), ("secret.key", "s2"), ("fresh", "f")]),
            &["gone".into(), "missing".into()],
        );
        overterm_answers::load("database", "connect-changes").check(|input| {
            let shown = |result: &QueryResult, merged: Value| {
                json!({
                    "columns": result.columns, "rows": result.rows, "message": result.message,
                    "preview": connect::preview_text(result), "merged": merged,
                })
            };
            match text(input, "changes") {
                "diff" => shown(&connect::changes(&old, &new, "s"), json!(new)),
                "same" => shown(&connect::changes(&old, &old, "s"), json!({})),
                "one" => shown(
                    &connect::changes(&map(&[("a", "1")]), &map(&[("a", "2")]), "s"),
                    json!({}),
                ),
                "many" => {
                    let many = QueryResult {
                        columns: ["key", "old", "new"].map(String::from).to_vec(),
                        rows: (0..52)
                            .map(|n| {
                                vec![
                                    Some(format!("k{n}")),
                                    (n != 0).then(|| "o".into()),
                                    (n != 1).then(|| "n".into()),
                                ]
                            })
                            .collect(),
                        ..QueryResult::default()
                    };
                    json!({"preview": connect::preview_text(&many)})
                }
                _ => json!({"preview": connect::preview_text(&QueryResult::said("said"))}),
            }
        });
        overterm_answers::load("database", "connect-shown")
            .check(|input| json!(connect::shown(text(input, "key"), text(input, "value"))));
    }

    #[test]
    fn the_answers() {
        let data = |input: &Value| text(input, "data").as_bytes().to_vec();
        overterm_answers::load("database", "connect-info")
            .check(|input| result(connect::info(&data(input))));
        let statuses = overterm_answers::load("database", "connect-status");
        statuses.check(|input| result(connect::status(&data(input))));
        statuses.survives("data", 32, |it| connect::status(it.as_bytes()));
        overterm_answers::load("database", "connect-config")
            .check(|input| result(connect::config(&data(input))));
        overterm_answers::load("database", "connect-plugins")
            .check(|input| result(connect::plugins(&data(input))));
        overterm_answers::load("database", "connect-connectors").check(|input| match connect::connectors(&data(input)) {
            Ok(list) => json!({"rows": connect::connector_rows(&list).rows, "details": list.iter().map(|it| it.detail()).collect::<Vec<_>>()}),
            Err(problem) => json!({"problem": problem.0}),
        });
        overterm_answers::load("database", "connect-starting").check(|input| {
            let starting = connect::starting(text(input, "name"));
            json!({"rows": starting.rows, "message": starting.message})
        });
    }
}

mod search_answers {
    use overterm_answers::text;
    use overterm_database::console::search::{self, Address, Request};
    use overterm_database::result::QueryResult;
    use serde_json::{Map, Value, json};

    fn result(r: &QueryResult) -> Value {
        json!({
            "columns": r.columns, "types": r.types, "rows": r.rows, "truncated": r.truncated, "message": r.message, "affected": r.affected,
        })
    }

    #[test]
    fn requests() {
        let answers = overterm_answers::load("database", "search-requests");
        answers.check(|input| {
            let text = text(input, "text");
            let request = match Request::parse(text) {
                Ok(r) => json!({
                    "method": r.method, "path": r.path, "body": r.body, "route": r.route(), "parts": r.parts(), "endpoint": r.endpoint(),
                    "indices": r.indices(), "ndjson": r.is_ndjson(), "reads": r.only_reads(), "agent": r.agent_reads(), "danger": r.danger(), "verb": r.verb(),
                }),
                Err(error) => json!({"error": error.to_string()}),
            };
            json!({"request": request, "subject": search::subject(text)})
        });
        answers.survives("text", 32, Request::parse);
        overterm_answers::load("database", "search-statements").check(|input| {
            json!(
                search::statements(text(input, "text"))
                    .iter()
                    .map(|it| json!([it.start, it.end - it.start]))
                    .collect::<Vec<_>>()
            )
        });
    }

    #[test]
    fn answers() {
        let get = Request { method: "GET".into(), path: "/orders/_search".into(), body: None };
        let head = Request { method: "HEAD".into(), path: "/orders".into(), body: None };
        let results = overterm_answers::load("database", "search-results");
        results.check(|input| {
            let request = if text(input, "method") == "HEAD" { &head } else { &get };
            result(&search::result(
                text(input, "data").as_bytes(),
                request,
                input["status"].as_u64().unwrap_or(0) as u16,
                input["limit"].as_u64().unwrap_or(0) as usize,
            ))
        });
        results.survives("data", 32, |it| search::result(it.as_bytes(), &get, 200, 10));
        overterm_answers::load("database", "search-errors").check(|input| {
            json!(search::error(
                text(input, "data").as_bytes(),
                input["status"].as_u64().unwrap_or(0) as u16
            ))
        });
        overterm_answers::load("database", "search-keys")
            .check(|input| json!(search::ordered_keys(text(input, "data").as_bytes())));
    }

    #[test]
    fn catalog_addresses_auth() {
        overterm_answers::load("database", "search-mappings").check(|input| {
            let found = search::mappings(text(input, "data").as_bytes());
            Value::Object(
                found
                    .into_iter()
                    .map(|(index, fields)| {
                        (
                            index,
                            json!(
                                fields
                                    .iter()
                                    .map(|(name, kind)| json!([name, kind]))
                                    .collect::<Vec<_>>()
                            ),
                        )
                    })
                    .collect::<Map<_, _>>(),
            )
        });
        overterm_answers::load("database", "search-docs").check(|input| {
            let count = text(input, "count");
            json!({"docs": search::docs(Some(count)), "hidden": search::is_hidden(count)})
        });
        let addresses = overterm_answers::load("database", "search-addresses");
        addresses.check(|input| match Address::parse(text(input, "text")) {
            Some(it) => json!({"host": it.host, "port": it.port, "tls": it.tls, "path": it.path, "user": it.user, "password": it.password}),
            None => Value::Null,
        });
        addresses.survives("text", 32, Address::parse);
        overterm_answers::load("database", "search-auth").check(|input| {
            json!(search::auth_header(text(input, "user"), input["secret"].as_str()))
        });
        overterm_answers::load("database", "search-aws").check(|input| {
            let host = text(input, "host");
            json!({"service": search::aws_service(host), "region": search::aws_region(host)})
        });
    }
}

mod mongo_shell_answers {
    use overterm_answers::text;
    use overterm_database::bson::{Document, ObjectId, Value};
    use overterm_database::console::mongo::{self, Action, Command, Fresh, Parser, SystemFresh};
    use overterm_database::result::QueryResult;
    use serde_json::{Value as Json, json};

    /// Ids, times and UUIDs that never come out the same twice: a made one
    /// is said as `<made>`.
    struct Made(u32);

    impl Fresh for Made {
        fn object_id(&mut self) -> ObjectId {
            self.0 += 1;
            let mut bytes = [0xEEu8; 12];
            bytes[8..].copy_from_slice(&self.0.to_be_bytes());
            ObjectId(bytes)
        }

        fn now(&mut self) -> i64 {
            0
        }

        fn uuid(&mut self) -> [u8; 16] {
            [0; 16]
        }
    }

    fn action(action: &Action) -> String {
        match action {
            Action::Command => "command".into(),
            Action::Cursor => "cursor".into(),
            Action::FindOne => "findOne".into(),
            Action::Count => "count".into(),
            Action::Distinct => "distinct".into(),
            Action::Write => "write".into(),
            Action::FindAndModify => "findAndModify".into(),
            Action::ShowDatabases => "showDatabases".into(),
            Action::ShowCollections => "showCollections".into(),
            Action::CollectionNames => "collectionNames".into(),
            Action::Use(db) => format!("use {db}"),
        }
    }

    fn body(command: &Command, statement: &str) -> String {
        let mut body = command.body.clone();
        if command.name() == "insert"
            && let Some(Value::Array(documents)) = body.get("documents").cloned()
        {
            let documents = documents
                .into_iter()
                .map(|value| match value {
                    Value::Document(mut document) => {
                        if let Some(Value::ObjectId(id)) = document.get("_id")
                            && !statement.contains(&id.hex())
                        {
                            document.set("_id", Some(Value::String("<made>".into())));
                        }
                        Value::Document(document)
                    }
                    other => other,
                })
                .collect();
            body.set("documents", Some(Value::Array(documents)));
        }
        Value::Document(body).shell()
    }

    fn table(r: &QueryResult) -> Json {
        json!({"columns": r.columns, "types": r.types, "rows": r.rows, "truncated": r.truncated})
    }

    #[test]
    fn values() {
        let answers = overterm_answers::load("database", "mongo-shell-values");
        answers.check(|input| {
            let mut fresh = Made(0);
            let mut parser = Parser::new(text(input, "text"), &mut fresh);
            match parser.value() {
                Ok(value) => json!({"shell": value.shell(), "type": value.type_name(), "end": parser.at_end()}),
                Err(error) => json!({"error": error.0}),
            }
        });
        answers.survives("text", 64, |it| Parser::new(it, &mut Made(0)).value());
        overterm_answers::load("database", "mongo-shell-dates")
            .check(|input| json!(mongo::date(text(input, "text")).map(|it| it.to_string())));
    }

    #[test]
    fn statements() {
        let answers = overterm_answers::load("database", "mongo-shell-statements");
        answers.check(|input| {
            let statement = text(input, "statement");
            let mut answer = json!({
                "verb": mongo::verb(statement), "reads": mongo::only_reads(statement), "danger": mongo::danger(statement),
                "subject": mongo::subject(statement),
            });
            match mongo::read(statement, &mut Made(0)) {
                Ok(command) => {
                    answer["command"] = json!({
                        "database": command.database, "collection": command.collection, "method": command.method, "body": body(&command, statement),
                        "action": action(&command.action), "limit": command.limit, "name": command.name(),
                    })
                }
                Err(error) => answer["error"] = json!(error.0),
            }
            answer
        });
        answers.survives("statement", 64, |it| mongo::read(it, &mut SystemFresh));
        overterm_answers::load("database", "mongo-shell-ranges").check(|input| {
            json!(
                mongo::statements(text(input, "text"))
                    .iter()
                    .map(|it| json!([it.start, it.end - it.start]))
                    .collect::<Vec<_>>()
            )
        });
        overterm_answers::load("database", "mongo-shell-finds").check(|input| {
            json!(mongo::find(text(input, "collection"), text(input, "database"), 50))
        });
    }

    #[test]
    fn results() {
        let id = Value::ObjectId(ObjectId::from_hex("507f1f77bcf86cd799439011").expect("an id"));
        let doc = |fields: Vec<(&str, Value)>| {
            Document::new(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
        };
        let documents = vec![
            doc(vec![
                ("name", Value::String("Ada".into())),
                ("_id", id.clone()),
                ("n", Value::Null),
            ]),
            doc(vec![
                ("_id", Value::Int32(2)),
                ("n", Value::Int32(3)),
                ("tags", Value::Array(vec![Value::String("a".into())])),
            ]),
            doc(vec![
                ("_id", Value::Int32(3)),
                ("n", Value::String("x".into())),
                ("when", Value::Date(1_700_000_000_000)),
                ("sub", Value::Document(doc(vec![("k", Value::Bool(true))]))),
            ]),
            doc(vec![("_id", Value::Int32(4)), ("n", Value::Int64(1))]),
        ];
        overterm_answers::load("database", "mongo-shell-rows").check(|input| {
            table(&mongo::rows(&documents, input["limit"].as_u64().unwrap_or(0) as usize))
        });
        overterm_answers::load("database", "mongo-shell-tables").check(|input| {
            match text(input, "which") {
                "fields" => {
                    let r = mongo::fields(&doc(vec![
                        ("ok", Value::Double(1.0)),
                        ("version", Value::String("8.0".into())),
                        ("none", Value::Null),
                    ]));
                    json!({"columns": r.columns, "types": r.types, "rows": r.rows})
                }
                "values" => table(&mongo::values(
                    &[Value::String("a".into()), Value::Int32(1), Value::Null],
                    2,
                )),
                _ => json!({"types": mongo::values(&[], 5).types}),
            }
        });
        let replies: Vec<(&str, Document)> = vec![
            ("db.c.insertMany([{ _id: 1 }, { _id: 'b' }])", doc(vec![("n", Value::Int32(1))])),
            (
                "db.c.updateMany({}, { $set: { a: 1 } })",
                doc(vec![("n", Value::Int32(3)), ("nModified", Value::Int32(2))]),
            ),
            (
                "db.c.updateOne({}, { $set: { a: 1 } }, { upsert: true })",
                doc(vec![
                    ("n", Value::Int32(1)),
                    ("nModified", Value::Int32(0)),
                    (
                        "upserted",
                        Value::Array(vec![Value::Document(doc(vec![
                            ("index", Value::Int32(0)),
                            ("_id", id.clone()),
                        ]))]),
                    ),
                ]),
            ),
            ("db.c.deleteMany({ a: 1 })", doc(vec![("n", Value::Int64(4))])),
            (
                "db.c.deleteOne({})",
                doc(vec![
                    ("n", Value::Int32(0)),
                    (
                        "writeErrors",
                        Value::Array(vec![
                            Value::Document(doc(vec![("errmsg", Value::String("boom".into()))])),
                            Value::Document(Document::default()),
                        ]),
                    ),
                ]),
            ),
            (
                "db.c.insertOne({ _id: 9 })",
                doc(vec![(
                    "writeErrors",
                    Value::Array(vec![Value::Document(Document::default())]),
                )]),
            ),
            ("db.c.drop()", Document::default()),
        ];
        overterm_answers::load("database", "mongo-shell-writes").check(|input| {
            let statement = text(input, "statement");
            let (_, reply) = replies.iter().find(|it| it.0 == statement).expect("a reply");
            assert_eq!(Value::Document(reply.clone()).shell(), text(input, "reply"));
            let r = mongo::write(reply, &mongo::read(statement, &mut Made(0)).expect("a command"));
            json!({"columns": r.columns, "types": r.types, "rows": r.rows, "message": r.message, "affected": r.affected})
        });
    }

    #[test]
    fn completion() {
        overterm_answers::load("database", "mongo-shell-completion").check(|input| {
            let collections: Vec<String> =
                input["collections"].as_array().map(|it| it.iter().filter_map(|c| c.as_str().map(String::from)).collect()).unwrap_or_default();
            match mongo::complete(text(input, "before"), &collections) {
                Some((typed, candidates)) => json!({
                    "typed": typed,
                    "candidates": candidates.iter().map(|it| json!([it.label, it.insert, it.kind.name(), it.detail])).collect::<Vec<_>>(),
                }),
                None => Json::Null,
            }
        });
    }
}
