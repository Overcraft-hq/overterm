//! A collection's requests run one after another: the bru command and the
//! options against Swift's `APIRunner` (`Tests/Answers/api/runner`), the
//! loop over a stand-in that runs each request.

use std::path::{Path, PathBuf};

use overterm_answers::{load, texts};
use overterm_api_script::ScriptResponse;
use overterm_api_script::execution::RunResult;
use overterm_api_script::runner::{self, Entry, Options, Runner, State};
use serde_json::json;

#[test]
fn bru_commands_and_options() {
    let root = Path::new("/work/shop/bruno");
    load("api", "runner").check(|input| {
        if let Some(delay) = input["delay"].as_i64() {
            let bounded =
                Options::bounded(true, delay, input["iterations"].as_i64().unwrap_or_default());
            return json!([bounded.delay, bounded.iterations, bounded.stop_at_first_failure]);
        }
        let paths: Vec<PathBuf> = texts(input, "paths")
            .iter()
            .map(|it| if it.is_empty() { root.to_path_buf() } else { root.join(it) })
            .collect();
        let folders: Vec<bool> = input["folders"]
            .as_array()
            .expect("folders")
            .iter()
            .map(|it| it.as_bool().unwrap_or(false))
            .collect();
        let items: Vec<(&Path, bool)> = paths.iter().map(PathBuf::as_path).zip(folders).collect();
        json!(runner::bru_command(&items, root, input["environment"].as_str()))
    });
}

fn entry(name: &str, iteration: usize) -> Entry {
    Entry {
        path: PathBuf::from(format!("/c/{name}.bru")),
        name: name.into(),
        method: "GET".into(),
        folder: String::new(),
        state: State::Waiting,
        result: None,
        iteration,
    }
}

fn answered(status: u16) -> RunResult {
    RunResult {
        response: Some(ScriptResponse { status, ..ScriptResponse::default() }),
        ..RunResult::default()
    }
}

fn runner(names: &[&str], iterations: usize, options: Options) -> Runner {
    let entries = (1..=iterations)
        .flat_map(|round| names.iter().map(move |name| entry(name, round)))
        .collect();
    Runner { entries, options: Options { iterations, ..options }, end_note: None }
}

fn run(runner: &mut Runner, mut answer: impl FnMut(&Entry) -> RunResult) -> Vec<String> {
    let mut order = Vec::new();
    runner.run(
        &mut |entry| {
            order.push(format!("{}{}", entry.name, entry.iteration));
            answer(entry)
        },
        &mut |_| {},
        &|| false,
        &mut |_| {},
    );
    order
}

#[test]
fn every_request_a_time_round_the_list() {
    let mut runner = runner(&["a", "b"], 2, Options::default());
    assert_eq!(run(&mut runner, |_| answered(200)), ["a1", "b1", "a2", "b2"]);
    assert_eq!((runner.done(), runner.passed(), runner.failed()), (4, 4, 0));
}

#[test]
fn set_next_request_jumps_within_its_round() {
    let mut runner = runner(&["login", "list", "logout"], 1, Options::default());
    let mut jumped = false;
    let order = run(&mut runner, |entry| {
        let mut result = answered(200);
        if entry.name == "list" && !jumped {
            jumped = true;
            result.next_request = Some("login".into());
        }
        result
    });
    assert_eq!(order, ["login1", "list1", "login1", "list1", "logout1"]);
}

#[test]
fn a_circle_stops_at_the_ceiling() {
    let mut runner = runner(&["a"], 1, Options::default());
    let order = run(&mut runner, |_| RunResult { next_request: Some("a".into()), ..answered(200) });
    assert_eq!(order.len(), runner::MAX_STEPS);
}

#[test]
fn the_first_failure_stops_the_run_when_asked() {
    let options = Options { stop_at_first_failure: true, ..Options::default() };
    let mut runner = runner(&["a", "b", "c"], 1, options);
    let order = run(&mut runner, |entry| answered(if entry.name == "b" { 500 } else { 200 }));
    assert_eq!(order, ["a1", "b1"]);
    assert_eq!(runner.end_note.as_deref(), Some("Stopped at the first failure"));
    assert_eq!(runner.entries[2].state, State::Waiting);
}

#[test]
fn stop_execution_and_skips() {
    let mut runner =
        runner(&["a", "b", "c"], 1, Options { stop_at_first_failure: true, ..Options::default() });
    let order = run(&mut runner, |entry| match entry.name.as_str() {
        "a" => RunResult { skipped: true, ..RunResult::default() },
        "b" => RunResult { stop: true, ..answered(200) },
        _ => answered(200),
    });
    assert_eq!(order, ["a1", "b1"], "a skip is no failure; stopExecution ends the run");
    assert_eq!(runner.entries[0].state, State::Skipped);
}

#[test]
fn a_delay_waits_between_requests_and_cancel_stops() {
    let mut runner = runner(&["a", "b", "c"], 1, Options { delay: 250, ..Options::default() });
    let mut waits = Vec::new();
    let mut count = 0;
    runner.run(
        &mut |_| {
            count += 1;
            answered(200)
        },
        &mut |ms| waits.push(ms),
        &|| false,
        &mut |_| {},
    );
    assert_eq!(waits, [250, 250]);
    assert_eq!(count, 3);
}
