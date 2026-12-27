//! A request run from start to end: the request scripts see and what they
//! changed against Swift's `APIExecution` (`Tests/Answers/api`,
//! `APIExecutionAnswerTests`), and the run itself over a stand-in sender.

use std::cell::RefCell;
use std::collections::BTreeMap;

use overterm_answers::{load, text};
use overterm_api::bru::BruFile;
use overterm_api::plan::Plan;
use overterm_api::response::Options;
use overterm_api_script::execution::{self, Sender, Setup};
use overterm_api_script::{ScriptRequest, ScriptResponse};
use serde_json::{Value, json};

const COLLECTION: &str = "headers {\n  X-Collection: c\n  X-Shared: collection\n  ~X-Off: off\n}\n";
const FOLDER: &str = "headers {\n  x-shared: folder\n}\n";

fn number(value: f64) -> Value {
    if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
}

fn request(it: &ScriptRequest) -> Value {
    json!({
        "url": it.url, "method": it.method, "headers": it.headers, "body": it.body,
        "timeout": it.timeout.map(number), "bodyCleared": it.body_cleared,
    })
}

fn read_request(value: &Value) -> ScriptRequest {
    ScriptRequest {
        url: value["url"].as_str().unwrap_or_default().into(),
        method: value["method"].as_str().unwrap_or_default().into(),
        headers: value["headers"]
            .as_object()
            .map(|it| {
                it.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned()))
                    .collect()
            })
            .unwrap_or_default(),
        body: value["body"].as_str().map(str::to_owned),
        timeout: value["timeout"].as_f64(),
        body_cleared: value["bodyCleared"].as_bool().unwrap_or(false),
    }
}

#[test]
fn the_request_scripts_see() {
    let outer = [BruFile::parse(COLLECTION), BruFile::parse(FOLDER)];
    let outer: Vec<&BruFile> = outer.iter().collect();
    load("api", "execution-raw").check(|input| {
        request(&execution::raw_request(&BruFile::parse(text(input, "text")), &outer))
    });
}

#[test]
fn what_a_script_changed() {
    let outer = [BruFile::parse(COLLECTION), BruFile::parse(FOLDER)];
    let outer: Vec<&BruFile> = outer.iter().collect();
    load("api", "execution-apply").check(|input| {
        let mut file = BruFile::parse(text(input, "text"));
        let original = execution::raw_request(&file, &outer);
        let changed = read_request(&input["request"]);
        let mut options = Options::default();
        let removed = execution::apply(&changed, &original, &mut file, &mut options);
        json!({ "file": file.text(), "removed": removed, "timeout": number(options.timeout) })
    });
}

/// Answers every plan with a 404 and the plan's URL in its body; keeps the plans.
struct StandIn(RefCell<Vec<Plan>>);

impl Sender for StandIn {
    fn send(&self, plan: &Plan, _: &Options) -> Result<ScriptResponse, String> {
        self.0.borrow_mut().push(plan.clone());
        Ok(ScriptResponse {
            status: 404,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: format!(r#"{{"url":"{}"}}"#, plan.url).into_bytes(),
            duration: 3.0,
            url: Some(plan.url.clone()),
            ..ScriptResponse::default()
        })
    }
}

fn setup(file: &str) -> Setup {
    Setup {
        file: BruFile::parse(file),
        request_name: "R".into(),
        collection_name: "C".into(),
        collection_file: Some(BruFile::parse(
            "script:pre-request {\n  bru.setVar('order', (bru.getVar('order') || '') + 'c');\n}\n\nscript:post-response {\n  bru.setVar('after', (bru.getVar('after') || '') + 'c');\n}\n",
        )),
        folder_files: vec![BruFile::parse(
            "script:pre-request {\n  bru.setVar('order', (bru.getVar('order') || '') + 'f');\n}\n\nscript:post-response {\n  bru.setVar('after', (bru.getVar('after') || '') + 'f');\n}\n",
        )],
        script_flow: "sandwich".into(),
        environment: [("host".to_owned(), "http://api.test".to_owned())].into_iter().collect(),
        options: Options::default(),
        boundary: "B".into(),
        ..Setup::default()
    }
}

const REQUEST: &str = "get {\n  url: {{host}}/users/{{id}}\n  body: none\n  auth: none\n}\n\nscript:pre-request {\n  bru.setVar('order', (bru.getVar('order') || '') + 'r');\n  bru.setVar('id', 7);\n  req.setHeader('X-From-Script', 'yes');\n}\n\nscript:post-response {\n  bru.setVar('after', (bru.getVar('after') || '') + 'r');\n}\n\nvars:post-response {\n  seen: res.body.url\n}\n\nassert {\n  res.status: eq 404\n}\n\ntests {\n  test('a 404', function () { expect(res.getStatus()).to.equal(404); });\n}\n";

#[test]
fn a_request_runs_from_start_to_end() {
    let sender = StandIn(RefCell::new(Vec::new()));
    let result = execution::run_request(&setup(REQUEST), &sender);
    assert_eq!(result.error, None);
    let plans = sender.0.borrow();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].url, "http://api.test/users/7", "the variable the script set filled in");
    assert_eq!(plans[0].header("X-From-Script"), Some("yes"));
    let runtime: BTreeMap<_, _> = result.runtime.clone();
    assert_eq!(
        runtime.get("order").map(String::as_str),
        Some("cfr"),
        "pre-request: collection, folder, request"
    );
    assert_eq!(
        runtime.get("after").map(String::as_str),
        Some("rfc"),
        "post-response in a sandwich: request, folder, collection"
    );
    assert_eq!(runtime.get("seen").map(String::as_str), Some("http://api.test/users/7"));
    assert_eq!(result.tests.len(), 2, "{:?}", result.tests);
    assert!(result.succeeded(), "a 404 its tests expect passes");
}

#[test]
fn sequential_runs_from_the_outside_in() {
    let mut setup = setup(REQUEST);
    setup.script_flow = "sequential".into();
    let result = execution::run_request(&setup, &StandIn(RefCell::new(Vec::new())));
    assert_eq!(result.runtime.get("after").map(String::as_str), Some("cfr"));
}

#[test]
fn a_script_that_throws_stops_the_run_before_it_sends() {
    let sender = StandIn(RefCell::new(Vec::new()));
    let file = "get {\n  url: http://x\n}\n\nscript:pre-request {\n  throw new Error('nope');\n}\n";
    let mut setup = setup(file);
    setup.collection_file = None;
    setup.folder_files.clear();
    let result = execution::run_request(&setup, &sender);
    assert_eq!(result.error.as_deref(), Some("nope"));
    assert!(sender.0.borrow().is_empty());
    assert!(!result.succeeded());
}

#[test]
fn a_skipped_request_isnt_sent() {
    let sender = StandIn(RefCell::new(Vec::new()));
    let file =
        "get {\n  url: http://x\n}\n\nscript:pre-request {\n  bru.runner.skipRequest();\n}\n";
    let mut setup = setup(file);
    setup.collection_file = None;
    setup.folder_files.clear();
    let result = execution::run_request(&setup, &sender);
    assert!(result.skipped);
    assert!(sender.0.borrow().is_empty());
}
