//! `overterm_database::monitoring`'s words against what Swift's `OpsText`
//! and `SessionStop.sql` answered (`Tests/Answers/database`,
//! `DatabaseMonitoringAnswerTests`).

use overterm_database::monitoring::{self, MeasureUnit, SessionStop, shape};
use serde_json::{Value, json};

fn number(input: &Value, field: &str) -> f64 {
    match input[field].as_str().expect("a number as text") {
        "nan" => f64::NAN,
        "inf" => f64::INFINITY,
        "-inf" => f64::NEG_INFINITY,
        text => text.parse().expect("a number"),
    }
}

#[test]
fn durations() {
    overterm_answers::load("database", "monitoring-duration")
        .check(|input| json!(monitoring::duration(number(input, "seconds"))));
}

#[test]
fn measures() {
    overterm_answers::load("database", "monitoring-measure").check(|input| {
        let unit = match input["unit"].as_str() {
            Some("count") => MeasureUnit::Count,
            Some("ratio") => MeasureUnit::Ratio,
            Some("seconds") => MeasureUnit::Seconds,
            _ => MeasureUnit::PerSecond,
        };
        json!(unit.format(number(input, "value")))
    });
}

#[test]
fn statements() {
    let answers = overterm_answers::load("database", "monitoring-statement");
    answers.check(|input| {
        let text = input["text"].as_str();
        let limit = input["limit"].as_u64().expect("a limit") as usize;
        json!({
            "statement": monitoring::statement(text, limit),
            "masked": text.map(monitoring::mask_secrets),
        })
    });
    answers.survives("text", 64, |it| monitoring::statement(Some(it), 20));
}

#[test]
fn sql_session_stops() {
    overterm_answers::load("database", "monitoring-sql-stops").check(|input| {
        let session = shape::session_from(&input["session"]);
        let mysql = input["kind"] != "postgres";
        json!({
            "stops": SessionStop::sql(&session, mysql).iter().map(shape::stop).collect::<Vec<_>>(),
            "active": session.is_active(),
        })
    });
}
