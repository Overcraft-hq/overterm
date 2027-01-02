//! One request run from start to end, as Bruno runs it (Swift's
//! `APIExecution`): pre-request scripts, the request as they left it, then
//! what the response sets (`vars:post-response`), the post-response
//! scripts, the assert block and the tests. Scripts follow bruno.json's
//! `scripts.flow`: "sandwich" runs pre-request scripts collection → folders
//! → request and the others the other way round; "sequential" runs both
//! from the outside in. Sending is a [`Sender`]'s, so the run is the same
//! over the network or a test's stand-in.

use std::collections::{BTreeMap, BTreeSet};

use overterm_api::bru::{BruFile, Pair};
use overterm_api::curl::form_pairs;
use overterm_api::import::{Json, compact_json, json_equal, parse_json, parse_json_fragment};
use overterm_api::plan::{self, Context, Plan};
use overterm_api::request::BodyMode;
use overterm_api::response::Options;
use overterm_api::variables::Variables;

use crate::{Input, Level, Outcome, Phase, ScriptRequest, ScriptResponse, TestResult, run};

/// Sends a plan; what came back, or why nothing did ("Cancelled." when it was).
pub trait Sender {
    fn send(&self, plan: &Plan, options: &Options) -> Result<ScriptResponse, String>;
}

#[derive(Clone, Debug, Default)]
pub struct Setup {
    pub file: BruFile,
    pub request_name: String,
    pub collection_name: String,
    pub collection_root: Option<String>,
    pub collection_file: Option<BruFile>,
    pub folder_files: Vec<BruFile>,
    /// `sandwich` (Bruno's default) or `sequential`.
    pub script_flow: String,
    pub environment_name: Option<String>,
    /// The environment's variables, secrets filled in.
    pub environment: BTreeMap<String, String>,
    pub runtime: BTreeMap<String, String>,
    pub runtime_json: BTreeMap<String, String>,
    pub process_env: BTreeMap<String, String>,
    pub options: Options,
    /// The multipart boundary the plan uses.
    pub boundary: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunResult {
    pub plan: Option<Plan>,
    pub response: Option<ScriptResponse>,
    /// Why nothing came back: a bad URL, a refused connection, a script
    /// that threw before the request left.
    pub error: Option<String>,
    pub tests: Vec<TestResult>,
    pub logs: Vec<(Level, String)>,
    /// The runtime variables after the run, for the next one.
    pub runtime: BTreeMap<String, String>,
    pub runtime_json: BTreeMap<String, String>,
    /// What `bru.setEnvVar` changed, for the session.
    pub environment: BTreeMap<String, String>,
    pub next_request: Option<String>,
    pub stop: bool,
    pub skipped: bool,
    pub environment_name: Option<String>,
}

impl RunResult {
    pub fn passed(&self) -> usize {
        self.tests.iter().filter(|it| it.passed).count()
    }

    pub fn failed(&self) -> usize {
        self.tests.len() - self.passed()
    }

    /// Sent and answered, then judged: by its tests and assertions when it
    /// has any — a 404 they expect passes —, else by the status, below 400.
    pub fn succeeded(&self) -> bool {
        match (&self.error, &self.response) {
            (None, Some(response)) => {
                if self.tests.is_empty() {
                    response.status < 400
                } else {
                    self.failed() == 0
                }
            }
            _ => false,
        }
    }
}

fn map(pairs: &[Pair]) -> BTreeMap<String, String> {
    Variables::map(pairs)
}

struct Run<'a> {
    setup: &'a Setup,
    file: BruFile,
    environment: BTreeMap<String, String>,
    result: RunResult,
}

impl Run<'_> {
    fn layers(&self) -> Variables {
        Variables {
            collection: map(&self
                .setup
                .collection_file
                .as_ref()
                .map(|it| it.pairs("vars:pre-request"))
                .unwrap_or_default()),
            environment: self.environment.clone(),
            folders: self
                .setup
                .folder_files
                .iter()
                .map(|it| map(&it.pairs("vars:pre-request")))
                .collect(),
            request: map(&self.file.pairs("vars:pre-request")),
            runtime: self.result.runtime.clone(),
            process_env: self.setup.process_env.clone(),
        }
    }

    fn input(&self, request: &ScriptRequest, response: Option<&ScriptResponse>) -> Input {
        let vars = self.layers();
        let mut folder_vars = BTreeMap::new();
        for layer in &vars.folders {
            folder_vars.extend(layer.clone());
        }
        Input {
            request_name: self.setup.request_name.clone(),
            collection_name: self.setup.collection_name.clone(),
            environment_name: self.setup.environment_name.clone(),
            variables: vars.merged(),
            runtime: self.result.runtime.clone(),
            runtime_json: self.result.runtime_json.clone(),
            environment: self.environment.clone(),
            request_vars: vars.request.clone(),
            folder_vars,
            collection_vars: vars.collection.clone(),
            process_env: self.setup.process_env.clone(),
            request: request.clone(),
            response: response.cloned(),
        }
    }

    /// Takes in what a phase did; false when it failed.
    fn absorb(&mut self, outcome: &Outcome, phase: &str) -> bool {
        self.result.runtime.extend(outcome.runtime.clone());
        self.result.runtime_json.extend(outcome.runtime_json.clone());
        for name in &outcome.deleted {
            self.result.runtime.remove(name);
            self.result.runtime_json.remove(name);
        }
        self.environment.extend(outcome.environment.clone());
        self.result.environment.extend(outcome.environment.clone());
        self.result.tests.extend(outcome.tests.clone());
        self.result.logs.extend(outcome.logs.clone());
        if let Some(next) = &outcome.next_request {
            self.result.next_request = Some(next.clone());
        }
        self.result.stop |= outcome.stop;
        self.result.skipped |= outcome.skip;
        if let Some(failure) = &outcome.failure {
            self.result.logs.push((Level::Error, format!("{phase}: {failure}")));
            // A script that threw after the response is a failure, as in
            // Bruno: what it didn't run can't count as passed.
            if self.result.response.is_some() {
                self.result.tests.push(TestResult {
                    name: phase.into(),
                    passed: false,
                    error: Some(failure.clone()),
                    milliseconds: 0.0,
                    is_assertion: false,
                });
            }
            return false;
        }
        true
    }
}

fn scripts_of(files: &[&BruFile], block: &str) -> Vec<String> {
    files
        .iter()
        .filter_map(|it| it.text_block(block).map(str::to_owned))
        .filter(|it| !it.is_empty())
        .collect()
}

/// Runs `setup`'s request from start to end.
pub fn run_request(setup: &Setup, sender: &dyn Sender) -> RunResult {
    let mut state = Run {
        setup,
        file: setup.file.clone(),
        environment: setup.environment.clone(),
        result: RunResult {
            runtime: setup.runtime.clone(),
            runtime_json: setup.runtime_json.clone(),
            environment_name: setup.environment_name.clone(),
            ..RunResult::default()
        },
    };
    let mut options = setup.options.clone();
    let outer: Vec<&BruFile> =
        setup.collection_file.iter().chain(setup.folder_files.iter()).collect();
    let sandwich = setup.script_flow != "sequential";

    // Pre-request: the request as written, its variables not yet filled in.
    let mut removed = BTreeSet::new();
    let mut in_order = outer.clone();
    let own = state.file.clone();
    in_order.push(&own);
    let pre = scripts_of(&in_order, "script:pre-request");
    if !pre.is_empty() {
        let mut request = raw_request(&state.file, &outer);
        let original = request.clone();
        for script in pre {
            let outcome = run(&Phase::PreRequest(script), &state.input(&request, None));
            if let Some(changed) = &outcome.request {
                request = changed.clone();
            }
            if !state.absorb(&outcome, "Pre-request script") {
                state.result.error = outcome.failure.clone();
                return state.result;
            }
            if state.result.skipped {
                return state.result;
            }
        }
        removed = apply(&request, &original, &mut state.file, &mut options);
    }

    // The request.
    let context = Context {
        collection_root: setup.collection_root.clone(),
        collection_file: setup.collection_file.clone(),
        folder_files: setup.folder_files.clone(),
        variables: state.layers(),
        removed_headers: removed,
        ..Context::default()
    };
    let made = match plan::make(&state.file, &context, &setup.boundary) {
        Ok(made) => made,
        Err(problem) => {
            state.result.error = Some(problem.to_string());
            return state.result;
        }
    };
    state.result.plan = Some(made.clone());
    let mut response = match sender.send(&made, &options) {
        Ok(response) => response,
        Err(error) => {
            state.result.error = Some(error);
            return state.result;
        }
    };
    state.result.response = Some(response.clone());
    let mut headers = BTreeMap::new();
    for (name, value) in &made.headers {
        headers.insert(name.clone(), value.clone());
    }
    let sent = ScriptRequest {
        url: made.url.clone(),
        method: made.method.clone(),
        headers,
        body: made.body.as_ref().map(|it| String::from_utf8_lossy(it).into_owned()),
        timeout: Some(options.timeout * 1000.0),
        body_cleared: false,
    };

    // After: captures, then scripts, the assert block, the tests.
    let captures: Vec<Pair> =
        state.file.pairs("vars:post-response").into_iter().filter(|it| it.enabled).collect();
    if !captures.is_empty() {
        let outcome = run(&Phase::Capture(captures), &state.input(&sent, Some(&response)));
        state.absorb(&outcome, "vars:post-response");
    }
    let mut after: Vec<&BruFile> =
        if sandwich { outer.iter().rev().copied().collect() } else { outer.clone() };
    let own = state.file.clone();
    if sandwich {
        after.insert(0, &own);
    } else {
        after.push(&own);
    }
    for script in scripts_of(&after, "script:post-response") {
        let outcome = run(&Phase::PostResponse(script), &state.input(&sent, Some(&response)));
        if let Some(body) = &outcome.response_body {
            response.body = body.clone().into_bytes();
        }
        state.absorb(&outcome, "Post-response script");
    }
    state.result.response = Some(response.clone());
    let assertions: Vec<Pair> =
        state.file.pairs("assert").into_iter().filter(|it| it.enabled).collect();
    if !assertions.is_empty() {
        let outcome = run(&Phase::Assertions(assertions), &state.input(&sent, Some(&response)));
        state.absorb(&outcome, "Assertions");
    }
    for script in scripts_of(&after, "tests") {
        let outcome = run(&Phase::Tests(script), &state.input(&sent, Some(&response)));
        state.absorb(&outcome, "Tests");
    }
    state.result
}

/// The request as pre-request scripts see it: the URL and headers as
/// written — the collection's and folders' headers merged in — and the
/// body's text, a form's fields as an object.
pub fn raw_request(file: &BruFile, outer: &[&BruFile]) -> ScriptRequest {
    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    for pairs in
        outer.iter().map(|it| it.pairs("headers")).chain(std::iter::once(file.pairs("headers")))
    {
        for pair in pairs.into_iter().filter(|it| it.enabled) {
            let lower = pair.key.to_lowercase();
            headers.retain(|name, _| name.to_lowercase() != lower);
            headers.insert(pair.key, pair.value);
        }
    }
    let mode = file.body_mode();
    let mut body = file.body(mode);
    let fields = match mode {
        BodyMode::FormUrlEncoded => Some(file.pairs("body:form-urlencoded")),
        BodyMode::MultipartForm => Some(file.pairs("body:multipart-form")),
        _ => None,
    };
    if let Some(fields) = fields {
        let mut object: BTreeMap<String, String> = BTreeMap::new();
        for pair in fields.into_iter().filter(|it| it.enabled) {
            object.insert(pair.key, pair.value);
        }
        let json = Json::Object(
            object.into_iter().map(|(key, value)| (key, Json::String(value))).collect(),
        );
        body = Some(compact_json(&json));
    }
    ScriptRequest {
        url: file.url(),
        method: file.method(),
        headers,
        body,
        timeout: None,
        body_cleared: false,
    }
}

/// What a pre-request script changed, written into this run's copy of the
/// request (never the file on disk). Returns the headers it deleted that the
/// collection or a folder set, which the plan then leaves out.
pub fn apply(
    request: &ScriptRequest,
    original: &ScriptRequest,
    file: &mut BruFile,
    options: &mut Options,
) -> BTreeSet<String> {
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    if request.url != original.url {
        file.set_url(&request.url);
    }
    if request.method != original.method {
        file.set_method(&request.method);
    }
    let mut removed = BTreeSet::new();
    if request.headers != original.headers {
        let mut pairs = file.pairs("headers");
        for name in original.headers.keys() {
            if !request.headers.keys().any(|it| same(it, name)) {
                removed.insert(name.to_lowercase());
                for pair in pairs.iter_mut().filter(|it| same(&it.key, name)) {
                    pair.enabled = false;
                }
            }
        }
        for (name, value) in &request.headers {
            let before =
                original.headers.iter().find(|(it, _)| same(it, name)).map(|(_, value)| value);
            if before == Some(value) {
                continue;
            }
            match pairs.iter_mut().find(|it| same(&it.key, name)) {
                Some(pair) => *pair = Pair::new(name.clone(), value.clone()),
                None => pairs.push(Pair::new(name.clone(), value.clone())),
            }
        }
        file.set_pairs("headers", pairs, false);
    }
    if request.body_cleared {
        file.set_body_mode(BodyMode::None);
    } else if let Some(body) = &request.body
        && !same_body(body, original.body.as_deref())
    {
        match file.body_mode() {
            BodyMode::FormUrlEncoded => {
                file.set_pairs("body:form-urlencoded", form_fields(body), false)
            }
            BodyMode::MultipartForm => {
                file.set_pairs("body:multipart-form", form_fields(body), false)
            }
            BodyMode::None => {
                file.set_body_mode(BodyMode::Json);
                file.set_body(BodyMode::Json, Some(body));
            }
            mode => file.set_body(mode, Some(body)),
        }
    }
    if let Some(timeout) = request.timeout.filter(|it| *it > 0.0) {
        options.timeout = timeout / 1000.0;
    }
    removed
}

/// The same body, JSON compared as values.
fn same_body(a: &str, b: Option<&str>) -> bool {
    let Some(b) = b else { return false };
    if a == b {
        return true;
    }
    match (parse_json_fragment(a), parse_json_fragment(b)) {
        (Some(x), Some(y)) => json_equal(&x, &y),
        _ => false,
    }
}

/// A form body a script set: an object's keys, or `a=1&b=2`.
fn form_fields(body: &str) -> Vec<Pair> {
    if let Some(Json::Object(entries)) = parse_json(body) {
        let mut sorted: Vec<&(String, Json)> = entries.iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        sorted.dedup_by(|a, b| a.0 == b.0);
        return sorted
            .into_iter()
            .map(|(key, value)| {
                let text = match value {
                    Json::String(text) => text.clone(),
                    other => compact_json(other),
                };
                Pair::new(key.clone(), text)
            })
            .collect();
    }
    form_pairs(body)
}
