//! Swift's `observabilityScenario`, its kept checks a fake can answer
//! (docs/scenarios/173-databases.md): Prometheus, Loki and Tempo connect to
//! the fake; Prometheus's metrics and a Loki label's values in the panel; a
//! PromQL query graphs its series, a dragged span is a Custom window asked
//! again and not refreshed; a LogQL query lists its lines newest first, Live
//! puts new ones on top until stopped, a line's trace opens Tempo's console;
//! a trace's id reads its spans; a saved query is listed under its
//! connection and in ⌘K, put in its console and run there; ⌘K opens a
//! console on a connection.

use std::time::Duration;

use overterm_fakes::databases::observability::{FakeObservability, TRACE_ID};

use super::saved::{self, text};
use crate::{Drive, Given, Run, Scenario};

const PROMETHEUS: &str = "0A1B2C3D-0000-4000-8000-0000000000A1";
const LOKI: &str = "0A1B2C3D-0000-4000-8000-0000000000A2";
const TEMPO: &str = "0A1B2C3D-0000-4000-8000-0000000000A3";
const SAVED: &str = "0A1B2C3D-0000-4000-8000-0000000000B1";
const SAVED_TEXT: &str = "sum by (code) (http_requests_total)";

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
    let saved = serde_json::json!([{
        "id": SAVED, "connection": PROMETHEUS, "name": "Requests by code",
        "text": SAVED_TEXT, "date": 1_798_000_000.0,
    }]);
    let folder = given.platform().folders().path(overterm_platform::Folder::Support).join("Database");
    std::fs::write(folder.join("saved.json"), saved.to_string())
        .map_err(|error| format!("saved.json: {error}"))?;
    given.keep(fake);
    Ok(())
}

/// The fake's requests whose path starts with `path`.
fn asked_of(fake: &FakeObservability, path: &str) -> Vec<String> {
    fake.asked().into_iter().filter(|it| it.starts_with(path)).collect()
}

/// A query's parameter, as a number.
fn parameter(target: &str, name: &str) -> Option<f64> {
    let query = target.split_once('?')?.1;
    let value = query.split('&').find_map(|it| it.strip_prefix(&format!("{name}=")))?;
    value.parse().ok()
}

/// Whether a row whose id ends with `end` comes to be listed.
fn listed(run: &mut Run<'_>, end: &str) -> bool {
    let end = end.to_owned();
    run.eventually(Duration::from_secs(10), move |drive: &mut dyn Drive| {
        drive.view().nodes().into_iter().any(|it| it.role == "row" && it.id.ends_with(end.as_str()))
    })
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
    let Some(fake) = run.fake::<FakeObservability>() else {
        return run.check("its fake is there", false, String::new);
    };
    if saved::opened(run, PROMETHEUS, "Metrics") {
        let _ = run.drive().press(&format!("database.schema.{PROMETHEUS}.metrics"));
        let metrics = listed(run, ".http_requests_total") && listed(run, ".process_cpu_seconds_total");
        let view = run.view();
        run.check("Prometheus lists its metrics", metrics, || view.to_string());
        let ran = saved::ran(run, "http_requests_total");
        let graph = observed(run, &["graph · 2 series", "code=\"500\""]);
        let view = run.view();
        run.check("a PromQL query graphs its series", ran && graph, || view.to_string());
        windows(run, fake);
        let _ = run.drive().press("database.console.editor");
        let _ = run.drive().key("secondary-a");
        run.drive().type_text("rate(process_c");
        let offered = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
            text(&drive.view(), "database.console.completions")
                .is_some_and(|it| it.lines().any(|line| line == "process_cpu_seconds_total"))
        });
        let view = run.view();
        run.check("a PromQL console completes a metric of the catalog", offered, || view.to_string());
        let _ = run.drive().key("escape");
    }
    if saved::opened(run, LOKI, "Logs") {
        let _ = run.drive().press(&format!("database.schema.{LOKI}.labels"));
        let _ = listed(run, &format!("{LOKI}.labels.app"));
        let _ = run.drive().press(&format!("database.table.{LOKI}.labels.app"));
        let values = listed(run, &format!("{LOKI}.app.api")) && listed(run, &format!("{LOKI}.app.worker"));
        let view = run.view();
        run.check("a Loki label's values", values, || view.to_string());
        let _ = run.drive().press("database.console.editor");
        let ran = saved::ran(run, "{app=\"api\"}");
        let lines = observed(run, &["logs · 3 lines\nlevel=error msg=\"payment failed\""]);
        let view = run.view();
        run.check("a LogQL query lists its lines, newest first", ran && lines, || {
            view.to_string()
        });
        live(run, fake);
    }
    if saved::opened(run, TEMPO, "Traces") {
        // The line's trace left its id in the console: typed over.
        let _ = run.drive().press("database.console.editor");
        let _ = run.drive().key("secondary-a");
        let ran = saved::ran(run, TRACE_ID);
        let trace = observed(run, &["· 2 spans", "api POST /pay", "  payments charge"]);
        let view = run.view();
        run.check("a trace's id reads its spans, a child under its parent", ran && trace, || {
            view.to_string()
        });
    }
    saved_query(run, fake);
    let asked = fake.asked();
    let reached = ["/api/v1/query_range", "/loki/api/v1/query_range", "/api/traces/"]
        .iter()
        .all(|path| asked.iter().any(|it| it.starts_with(path)));
    run.check("each API was asked of the fake", reached, || format!("{asked:?}"));
}

/// Refresh every 10 seconds, then a span dragged over the graph: a Custom
/// window, asked again over it, not refreshed.
fn windows(run: &mut Run<'_>, fake: &FakeObservability) {
    let _ = run.drive().press("database.console.refresh");
    let _ = run.drive().press("menu.Every 10 seconds");
    let refreshing = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("database.console.refresh").is_some_and(|it| it.is("refreshing"))
    });
    let view = run.view();
    run.check("a graph is refreshed every 10 seconds, as picked", refreshing, || {
        view.to_string()
    });
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |it| it.as_secs());
    let (from, to) = (now - 1_800, now - 900);
    let before = asked_of(fake, "/api/v1/query_range").len();
    // Dragged from the later time to the earlier: the window is earlier first.
    let _ = run.drive().press(&format!("database.console.observed.zoom:{to},{from}"));
    let custom = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.console.range").is_some_and(|it| it.is("custom"))
    });
    let view = run.view();
    let words = view.find("database.console.range").map(|it| it.text.clone()).unwrap_or_default();
    #[expect(clippy::cast_precision_loss, reason = "seconds since 1970")]
    let (from, to) = (from as f64, to as f64);
    let asked = run.eventually(Duration::from_secs(10), |_: &mut dyn Drive| {
        asked_of(fake, "/api/v1/query_range").iter().skip(before).any(|it| {
            parameter(it, "start").is_some_and(|it| (it - from).abs() < 1.0)
                && parameter(it, "end").is_some_and(|it| (it - to).abs() < 1.0)
        })
    });
    run.check("a dragged span is a Custom window, earlier first", custom && words.contains(" – "), || {
        view.to_string()
    });
    run.check("…the graph asked again over it", asked, || {
        format!("{:?}", asked_of(fake, "/api/v1/query_range"))
    });
    let view = run.view();
    let still = view.find("database.console.refresh").is_some_and(|it| !it.is("refreshing"));
    run.check("…and not refreshed: it doesn't move", still, || view.to_string());
}

/// Live over Loki's lines, stopped; then a line's trace in Tempo's console.
fn live(run: &mut Run<'_>, fake: &FakeObservability) {
    let tails = |fake: &FakeObservability| {
        asked_of(fake, "/loki/api/v1/query_range")
            .iter()
            .filter(|it| it.contains("direction=forward"))
            .count()
    };
    let _ = run.drive().press("database.console.observed.live");
    let on_top = observed(run, &["logs · 4 lines\ntailed line"]);
    let view = run.view();
    run.check("Live puts new lines on top", on_top, || view.to_string());
    let _ = run.drive().press("database.console.observed.live");
    let stopped = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.console.observed.live").as_deref() == Some("Live")
    });
    let asked = tails(fake);
    run.drive().settle(Duration::from_secs(5));
    let still = tails(fake) == asked;
    run.check("and stops when asked", stopped && still, || format!("{asked} then {}", tails(fake)));

    let view = run.view();
    let trace = view
        .nodes()
        .into_iter()
        .find(|it| it.id.starts_with("database.console.observed.trace."))
        .map(|it| it.id.clone());
    let Some(trace) = trace else {
        return run.check("a log line's trace opens Tempo's console", false, || view.to_string());
    };
    let _ = run.drive().press(&trace);
    let opened = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "database.console").as_deref() == Some("Traces")
            && text(&view, "database.console.observed").is_some_and(|it| it.contains("· 2 spans"))
    });
    let view = run.view();
    run.check("a log line's trace opens Tempo's console, its spans", opened, || view.to_string());
}

/// The saved query under its connection, put in its console unrun, then run.
fn saved_query(run: &mut Run<'_>, fake: &FakeObservability) {
    let row = format!("database.saved.{PROMETHEUS}");
    let query = format!("database.query.{PROMETHEUS}.{SAVED}");
    let _ = run.drive().press(&row);
    let shown = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), &query).is_some_and(|it| it.starts_with("Requests by code"))
    });
    let view = run.view();
    run.check("a saved query is listed under its connection", shown, || view.to_string());
    let before = asked_of(fake, "/api/v1/query_range").len();
    let _ = run.drive().press(&query);
    let put = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "database.console").as_deref() == Some("Metrics")
            && text(&view, "database.console.editor").is_some_and(|it| it.contains(SAVED_TEXT))
    });
    let unrun = asked_of(fake, "/api/v1/query_range").len() == before;
    let view = run.view();
    run.check("it is put in its console, not run", put && unrun, || view.to_string());
    let _ = run.drive().press("database.console.run");
    let ran = run.eventually(Duration::from_secs(10), |_: &mut dyn Drive| {
        asked_of(fake, "/api/v1/query_range").len() > before
    });
    let graph = observed(run, &["graph · 2 series"]);
    run.check("and runs in its console", ran && graph, || format!("{:?}", fake.asked()));

    if !run.perform("palette.show") {
        return;
    }
    run.drive().type_text("Requests by code");
    let offered = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().nodes().into_iter().any(|it| {
            it.id.starts_with("palette.row.") && it.text.starts_with("Requests by code")
        })
    });
    let view = run.view();
    run.check("⌘K lists the saved query", offered, || view.to_string());
    let _ = run.drive().key("enter");
    let again = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "database.console.editor")
            .is_some_and(|it| it.matches(SAVED_TEXT).count() == 2)
    });
    let view = run.view();
    run.check("and puts it in its console", again, || view.to_string());
    if run.perform("palette.show") {
        run.drive().type_text("New Console on Logs");
        let console = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
            drive.view().nodes().into_iter().any(|it| {
                it.id.starts_with("palette.row.") && it.text.starts_with("New Console on Logs")
            })
        });
        let _ = run.drive().key("enter");
        let shown = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
            text(&drive.view(), "database.console").as_deref() == Some("Logs")
        });
        let view = run.view();
        run.check("⌘K opens a console on each connection", console && shown, || view.to_string());
    }
}
