//! BigQuery's Server page, against what Swift's `BigQueryOps` answered
//! (`Tests/Answers/database`, `DatabaseBigQueryMonitoringAnswerTests`).

use std::collections::HashSet;

use overterm_answers::text;
use overterm_database::monitoring::shape;
use overterm_database_http::bigquery_monitor as page;
use serde_json::{Value, json};

#[test]
fn regions_job_ids_and_gaps() {
    overterm_answers::load("database", "monitoring-bigquery-regions").check(|input| {
        let (region, assumed) = page::region(input.as_str().unwrap());
        json!({
            "region": region, "assumed": assumed, "slow": page::slow_sql(&region),
            "datasets": page::dataset_sizes_sql(&region), "tables": page::table_sizes_sql(&region),
        })
    });
    overterm_answers::load("database", "monitoring-bigquery-job-ids")
        .check(|input| json!(page::is_job_id(input.as_str().unwrap())));
    overterm_answers::load("database", "monitoring-bigquery-gaps").check(|input| {
        shape::gap(&page::jobs_gap(
            text(input, "message"),
            "`region-us`",
            input["assumed"].as_bool().unwrap(),
        ))
    });
}

#[test]
fn jobs_and_overview() {
    overterm_answers::load("database", "monitoring-bigquery-jobs").check(|input| {
        let answer: Value = serde_json::from_str(text(input, "answer")).unwrap();
        let own: HashSet<String> = input["own"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it.as_str().unwrap().to_string())
            .collect();
        let (jobs, locations) =
            page::jobs(answer.as_object().unwrap(), input["now"].as_f64().unwrap(), &own);
        let mut located: Vec<_> = locations.into_iter().collect();
        located.sort();
        let overview = page::overview(
            text(input, "project"),
            text(input, "location"),
            input["datasets"].as_u64().map(|it| it as usize),
            &jobs,
            input["everyone"].as_bool().unwrap(),
        );
        json!({
            "jobs": jobs.iter().map(shape::session).collect::<Vec<_>>(),
            "locations": located.iter().map(|(id, at)| json!([id, at])).collect::<Vec<_>>(),
            "overview": shape::overview(&overview),
        })
    });
    overterm_answers::load("database", "monitoring-bigquery-stops").check(|input| {
        json!(
            page::session_stops(&shape::session_from(input))
                .iter()
                .map(shape::stop)
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn slow_queries() {
    overterm_answers::load("database", "monitoring-bigquery-slow").check(|input| {
        json!(
            page::slow_queries(&shape::result_from(input))
                .iter()
                .map(shape::slow)
                .collect::<Vec<_>>()
        )
    });
}
