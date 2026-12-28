//! Oracle's Server page, against what Swift's `OracleOps` answered
//! (`Tests/Answers/database`, `DatabaseOracleMonitoringAnswerTests`).

use overterm_database::monitoring::shape;
use overterm_database::result::QueryResult;
use overterm_database_oracle::monitor::{self, Segments};
use serde_json::{Value, json};

#[test]
fn statements_and_errors() {
    overterm_answers::load("database", "monitoring-oracle-statements").check(|input| {
        match input.as_str().unwrap() {
            "overview-full" => json!(monitor::overview_sql(true)),
            "overview" => json!(monitor::overview_sql(false)),
            "activity" => json!(monitor::ACTIVITY_SQL),
            "slow-total" => json!(monitor::slow_sql(false)),
            "slow-mean" => json!(monitor::slow_sql(true)),
            "locks" => json!(monitor::LOCKS_SQL),
            "schema-sizes" => json!(monitor::SCHEMA_SIZES_SQL),
            "dba-tables" => json!(monitor::segment_sizes_sql(Segments::Every, false)),
            "dba-indexes" => json!(monitor::segment_sizes_sql(Segments::Every, true)),
            "user-tables" => json!(monitor::segment_sizes_sql(Segments::Own, false)),
            "user-indexes" => json!(monitor::segment_sizes_sql(Segments::Own, true)),
            "program" => json!(overterm_database_oracle::PROGRAM),
            other => panic!("{other}"),
        }
    });
    overterm_answers::load("database", "monitoring-oracle-errors")
        .check(|input| json!(monitor::is_privilege(input.as_str().unwrap())));
    overterm_answers::load("database", "monitoring-oracle-stop-statements").check(|input| {
        let id = input.as_str().unwrap();
        json!({
            "session": monitor::is_session(id),
            "cancel": monitor::stop_statement(id, false),
            "kill": monitor::stop_statement(id, true),
        })
    });
}

#[test]
fn stops() {
    overterm_answers::load("database", "monitoring-oracle-stops").check(|input| {
        json!(
            monitor::stops(&shape::session_from(input)).iter().map(shape::stop).collect::<Vec<_>>()
        )
    });
}

#[test]
fn overview() {
    overterm_answers::load("database", "monitoring-oracle-overview")
        .check(|input| shape::overview(&monitor::overview(&shape::result_from(input))));
}

#[test]
fn activity_and_slow() {
    overterm_answers::load("database", "monitoring-oracle-activity").check(|input: &Value| {
        json!(
            monitor::activity(&shape::result_from(input))
                .iter()
                .map(shape::session)
                .collect::<Vec<_>>()
        )
    });
    overterm_answers::load("database", "monitoring-oracle-slow").check(|input: &Value| {
        let results: Vec<QueryResult> =
            input.as_array().unwrap().iter().map(shape::result_from).collect();
        json!(monitor::slow_queries(&results).iter().map(shape::slow).collect::<Vec<_>>())
    });
}
