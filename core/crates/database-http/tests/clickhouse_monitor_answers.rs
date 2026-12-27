//! ClickHouse's Server page read from its `system` tables, against what
//! Swift's `ClickHouseOps` answered (`Tests/Answers/database`,
//! `DatabaseClickHouseMonitoringAnswerTests`).

use overterm_database::monitoring::{self, Sizes, shape};
use overterm_database_http::clickhouse_monitor as page;
use serde_json::{Value, json};

#[test]
fn statements_and_errors() {
    overterm_answers::load("database", "monitoring-clickhouse-statements").check(
        |input| match input.as_str().unwrap() {
            "marker" => json!(page::MARKER),
            "overview" => json!(page::OVERVIEW_SQL),
            "activity" => json!(page::ACTIVITY_SQL),
            "slow-total" => json!(page::slow_sql(false)),
            "slow-mean" => json!(page::slow_sql(true)),
            "database-sizes" => json!(page::DATABASE_SIZES_SQL),
            "table-sizes" => json!(page::TABLE_SIZES_SQL),
            "index-sizes" => json!(page::SKIP_INDEX_SIZES_SQL),
            "query-log-missing" => shape::gap(&page::query_log_missing()),
            other => panic!("{other}"),
        },
    );
    overterm_answers::load("database", "monitoring-clickhouse-errors").check(|input| {
        let text = input.as_str().unwrap();
        json!({"privilege": page::is_privilege(text), "missing": page::is_missing(text)})
    });
}

#[test]
fn overview() {
    overterm_answers::load("database", "monitoring-clickhouse-overview").check(|input| {
        let optional = |value: &Value| (!value.is_null()).then(|| shape::result_from(value));
        shape::overview(&page::overview(
            &shape::result_from(&input["result"]),
            optional(&input["max"]).as_ref(),
            optional(&input["replicas"]).as_ref(),
            input["read-only"].as_bool().unwrap(),
        ))
    });
}

#[test]
fn activity_slow_queries_and_stops() {
    overterm_answers::load("database", "monitoring-clickhouse-activity").check(|input| {
        json!(
            page::activity(&shape::result_from(input))
                .iter()
                .map(shape::session)
                .collect::<Vec<_>>()
        )
    });
    overterm_answers::load("database", "monitoring-clickhouse-slow").check(|input| {
        let results: Vec<_> = input.as_array().unwrap().iter().map(shape::result_from).collect();
        json!(page::slow_queries(&results).iter().map(shape::slow).collect::<Vec<_>>())
    });
    overterm_answers::load("database", "monitoring-clickhouse-stops").check(|input| {
        json!(
            page::session_stops(&shape::session_from(input))
                .iter()
                .map(shape::stop)
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn size_rows() {
    overterm_answers::load("database", "monitoring-size-rows").check(|input| {
        shape::sizes(&Sizes {
            tables: monitoring::sizes_of(&shape::result_from(input)),
            ..Sizes::default()
        })
    });
}
