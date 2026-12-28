//! The rail's Docker panel against Swift's answers (`Tests/Answers/docker`,
//! written by `DockerPanelAnswerTests`): which containers outside the
//! checkout went wrong while watched, and what their section is called.

use std::time::{Duration, SystemTime};

use overterm_answers::load;
use overterm_docker::elsewhere::{self, Failures, StopsAsked};
use overterm_docker::models::{ContainerSummary, Event};
use serde_json::{Value, json};

#[test]
fn what_went_wrong_elsewhere() {
    load("docker", "panel-failures").check(|input| {
        let (mut failures, mut stops) = (Failures::default(), StopsAsked::default());
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let steps = input.as_array().unwrap().iter().map(|step| {
            let at = start + Duration::from_secs_f64(step["at"].as_f64().unwrap_or(0.0));
            if let Some(id) = step["dismiss"].as_str() {
                failures.dismiss(id);
            } else if let Some(event) = step.get("event") {
                let event: Event = serde_json::from_value(event.clone()).unwrap();
                stops.note(&event, at);
            } else if let Some(containers) = step.get("note") {
                let containers: Vec<ContainerSummary> =
                    serde_json::from_value(containers.clone()).unwrap();
                failures.note(&containers, at, &stops);
            }
            json!(failures.listed().collect::<Vec<_>>())
        });
        Value::Array(steps.collect())
    });
}

#[test]
fn what_the_section_is_called() {
    load("docker", "panel-elsewhere-title").check(|input| {
        let (show_all, failing) =
            (input["showAll"].as_bool().unwrap(), input["failing"].as_bool().unwrap());
        json!(elsewhere::title(show_all, failing))
    });
}
