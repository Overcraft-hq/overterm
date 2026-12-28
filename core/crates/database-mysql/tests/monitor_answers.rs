//! MySQL's and MariaDB's Server page, against what Swift's `MySQLOps`
//! answered (`Tests/Answers/database`, `DatabaseMySQLMonitoringAnswerTests`).

use overterm_database::monitoring::shape;
use overterm_database_mysql::monitor;
use serde_json::{Value, json};

#[test]
fn statements_and_errors() {
    overterm_answers::load("database", "monitoring-mysql-statements").check(|input| {
        match input.as_str().unwrap() {
            "status" => json!(monitor::STATUS_SQL),
            "variables" => json!(monitor::VARIABLES_SQL),
            "activity" => json!(monitor::ACTIVITY_SQL),
            "digest" => json!(monitor::digest_sql()),
            "slow-log" => json!(monitor::SLOW_LOG_SQL),
            "mysql-locks" => json!(monitor::MYSQL_LOCKS_SQL),
            "maria-locks" => json!(monitor::MARIA_LOCKS_SQL),
            "database-sizes" => json!(monitor::DATABASE_SIZES_SQL),
            "table-sizes" => json!(monitor::table_sizes_sql()),
            "index-sizes" => json!(monitor::index_sizes_sql()),
            "off-mysql" => shape::gap(&monitor::performance_schema_off(false)),
            "off-mariadb" => shape::gap(&monitor::performance_schema_off(true)),
            other => panic!("{other}"),
        }
    });
    overterm_answers::load("database", "monitoring-mysql-errors")
        .check(|input| json!(monitor::is_privilege(input.as_str().unwrap())));
}

#[test]
fn overview() {
    overterm_answers::load("database", "monitoring-mysql-overview").check(|input| {
        let replica = (!input["replica"].is_null()).then(|| shape::result_from(&input["replica"]));
        shape::overview(&monitor::overview(
            &shape::result_from(&input["status"]),
            &shape::result_from(&input["variables"]),
            replica.as_ref(),
        ))
    });
}

#[test]
fn activity() {
    overterm_answers::load("database", "monitoring-mysql-activity").check(|input: &Value| {
        json!(
            monitor::activity(&shape::result_from(input))
                .iter()
                .map(shape::session)
                .collect::<Vec<_>>()
        )
    });
}
