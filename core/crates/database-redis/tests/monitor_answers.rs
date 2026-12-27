//! Redis's Server page, against what Swift's `RedisOps` answered
//! (`Tests/Answers/database`, `DatabaseRedisMonitoringAnswerTests`).

use overterm_answers::text;
use overterm_database::monitoring::shape;
use overterm_database_redis::monitor;
use serde_json::json;

#[test]
fn overview() {
    overterm_answers::load("database", "monitoring-redis-overview").check(|input| {
        shape::overview(&monitor::overview(
            &monitor::Info::parse(text(input, "info")),
            input["max-clients"].as_i64(),
        ))
    });
}

#[test]
fn activity_and_stops() {
    let answers = overterm_answers::load("database", "monitoring-redis-activity");
    answers.check(|input| {
        let clients = monitor::clients(text(input, "list"));
        json!(
            monitor::activity(&clients, input["own"].as_str())
                .iter()
                .map(shape::session)
                .collect::<Vec<_>>()
        )
    });
    answers.survives("list", 64, |it| monitor::activity(&monitor::clients(it), None));
    overterm_answers::load("database", "monitoring-redis-stops").check(|input| {
        json!(
            monitor::session_stops(&shape::session_from(input))
                .iter()
                .map(shape::stop)
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn slow_queries() {
    overterm_answers::load("database", "monitoring-redis-slow").check(|input| {
        let entries: Vec<_> = input
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(index, it)| monitor::SlowEntry {
                id: index as i64,
                time: 0,
                micros: it["micros"].as_i64().unwrap(),
                command: it["command"].as_str().unwrap().to_string(),
                client: String::new(),
            })
            .collect();
        json!(monitor::slow_queries(&entries).iter().map(shape::slow).collect::<Vec<_>>())
    });
}

/// SLOWLOG GET's reply, as Swift's `RedisSlowEntry.parse` reads it: an
/// entry not of its shape left out, the arguments quoted as redis-cli would.
#[test]
fn slow_log_entries() {
    use overterm_database::redis::Value;
    let bulk = |text: &str| Value::Bulk(Some(text.as_bytes().to_vec()));
    let reply = Value::Array(Some(vec![
        Value::Array(Some(vec![
            Value::Integer(7),
            Value::Integer(1_700_000_000),
            Value::Integer(1500),
            Value::Array(Some(vec![bulk("SET"), bulk("a key"), bulk("v")])),
            bulk("127.0.0.1:5000"),
        ])),
        Value::Array(Some(vec![Value::Integer(8), Value::Integer(0), Value::Integer(1)])),
        Value::Simple("odd".into()),
    ]));
    let entries = monitor::slow_entries(&reply);
    assert_eq!(
        entries,
        [monitor::SlowEntry {
            id: 7,
            time: 1_700_000_000,
            micros: 1500,
            command: r#"SET "a key" v"#.into(),
            client: "127.0.0.1:5000".into(),
        }]
    );
    assert!(monitor::slow_entries(&Value::Integer(1)).is_empty());
}
