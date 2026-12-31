//! Swift's `observabilityScenario`, its kept checks a fake can answer
//! (docs/scenarios/173-databases.md): Prometheus, Loki and Tempo connect to
//! the fake, a PromQL query graphs its series, a LogQL query lists its lines
//! newest first, and a trace's id reads its spans, a TraceQL search its traces.

use std::time::Duration;

use overterm_fakes::databases::observability::{FakeObservability, TRACE_ID};

use super::saved::{self, text};
use crate::{Drive, Given, Run, Scenario};

const PROMETHEUS: &str = "0A1B2C3D-0000-4000-8000-0000000000A1";
const LOKI: &str = "0A1B2C3D-0000-4000-8000-0000000000A2";
const TEMPO: &str = "0A1B2C3D-0000-4000-8000-0000000000A3";

pub fn scenario() -> Scenario {
    Scenario::new(
        "Prometheus, Loki and Tempo connect, graph a query, list log lines and read a trace",
        steps,
    )
    .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    let fake = FakeObservability::start().map_err(|error| format!("the fake: {error}"))?;
    let port = fake.port();
    let connection = |id: &str, name: &str, kind: &str| {
        serde_json::json!({
            "id": id, "name": name, "kind": kind, "host": "127.0.0.1", "port": port,
            "sslMode": "disable",
        })
    };
    saved::connections(
        given,
        serde_json::json!([
            connection(PROMETHEUS, "Metrics", "prometheus"),
            connection(LOKI, "Logs", "loki"),
            connection(TEMPO, "Traces", "tempo"),
        ]),
    )?;
    given.keep(fake);
    Ok(())
}

/// Whether what the console shows of its answer comes to hold `wanted`.
fn observed(run: &mut Run<'_>, wanted: &[&str]) -> bool {
    let wanted: Vec<String> = wanted.iter().map(|it| (*it).to_owned()).collect();
    run.eventually(Duration::from_secs(10), move |drive: &mut dyn Drive| {
        text(&drive.view(), "database.console.observed")
            .is_some_and(|it| wanted.iter().all(|word| it.contains(word.as_str())))
    })
}

fn steps(run: &mut Run<'_>) {
    if saved::opened(run, PROMETHEUS, "Metrics") {
        let ran = saved::ran(run, "http_requests_total");
        let graph = observed(run, &["graph · 2 series", "code=\"500\""]);
        let view = run.view();
        run.check("a PromQL query graphs its series", ran && graph, || view.to_string());
    }
    if saved::opened(run, LOKI, "Logs") {
        let ran = saved::ran(run, "{app=\"api\"}");
        let lines = observed(run, &["logs · 3 lines\nlevel=error msg=\"payment failed\""]);
        let view = run.view();
        run.check("a LogQL query lists its lines, newest first", ran && lines, || {
            view.to_string()
        });
    }
    if saved::opened(run, TEMPO, "Traces") {
        let ran = saved::ran(run, TRACE_ID);
        let trace = observed(run, &["· 2 spans", "api POST /pay", "  payments charge"]);
        let view = run.view();
        run.check("a trace's id reads its spans, a child under its parent", ran && trace, || {
            view.to_string()
        });
    }
    let Some(fake) = run.fake::<FakeObservability>() else {
        return run.check("its fake is there", false, String::new);
    };
    let asked = fake.asked();
    let reached = ["/api/v1/query_range", "/loki/api/v1/query_range", "/api/traces/"]
        .iter()
        .all(|path| asked.iter().any(|it| it.starts_with(path)));
    run.check("each API was asked of the fake", reached, || format!("{asked:?}"));
}
