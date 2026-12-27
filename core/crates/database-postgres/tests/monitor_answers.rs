//! PostgreSQL's and Redshift's Server page, against what Swift's
//! `PostgresOps` answered (`Tests/Answers/database`,
//! `DatabasePostgresMonitoringAnswerTests`).

use overterm_database::monitoring::{self, shape};
use overterm_database_postgres::monitor;
use serde_json::json;

#[test]
fn statements() {
    overterm_answers::load("database", "monitoring-postgres-statements").check(|input| {
        let name = input.as_str().unwrap();
        if let Some(version) = name.strip_prefix("slow-").and_then(|it| it.parse().ok()) {
            return json!(monitor::slow_sql(version));
        }
        match name {
            "overview" => json!(monitor::OVERVIEW_SQL),
            "redshift-overview" => json!(monitor::REDSHIFT_OVERVIEW_SQL),
            "activity" => json!(monitor::ACTIVITY_SQL),
            "redshift-activity" => json!(monitor::REDSHIFT_ACTIVITY_SQL),
            "redshift-slow" => json!(monitor::REDSHIFT_SLOW_SQL),
            "locks" => json!(monitor::LOCKS_SQL),
            "redshift-locks" => json!(monitor::REDSHIFT_LOCKS_SQL),
            "database-sizes" => json!(monitor::DATABASE_SIZES_SQL),
            "table-sizes" => json!(monitor::TABLE_SIZES_SQL),
            "index-sizes" => json!(monitor::INDEX_SIZES_SQL),
            "redshift-tables" => json!(monitor::REDSHIFT_TABLES_SQL),
            "statements-missing-shop" => shape::gap(&monitor::statements_missing("shop")),
            "statements-missing" => shape::gap(&monitor::statements_missing("")),
            other => panic!("{other}"),
        }
    });
}

#[test]
fn overview() {
    overterm_answers::load("database", "monitoring-postgres-overview").check(|input| {
        shape::overview(&monitor::overview(
            &shape::result_from(&input["result"]),
            input["redshift"].as_bool().unwrap(),
        ))
    });
}

#[test]
fn activity_slow_queries_and_locks() {
    overterm_answers::load("database", "monitoring-postgres-activity").check(|input| {
        json!(
            monitor::activity(&shape::result_from(input))
                .iter()
                .map(shape::session)
                .collect::<Vec<_>>()
        )
    });
    overterm_answers::load("database", "monitoring-postgres-slow").check(|input| {
        json!(
            monitoring::slow_queries_of(&shape::result_from(input))
                .iter()
                .map(shape::slow)
                .collect::<Vec<_>>()
        )
    });
    overterm_answers::load("database", "monitoring-postgres-locks").check(|input| {
        json!(
            monitoring::locks_of(&shape::result_from(input))
                .iter()
                .map(shape::lock)
                .collect::<Vec<_>>()
        )
    });
}
