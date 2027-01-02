//! Bruno's scripts, tests and assertions run (Swift's `APIScriptRuntime`):
//! the same prelude the Swift app runs in JavaScriptCore — Bruno's `bru`,
//! `req`, `res`, `test` and a Chai-style `expect` — here in Boa, each run in
//! a fresh context, bounded so a loop that never ends doesn't hold the
//! request. The world goes in as JSON (`__input`) and comes back as JSON
//! (`__finish()`).

use std::collections::BTreeMap;

use boa_engine::property::Attribute;
use boa_engine::{
    Context, JsError, JsResult, JsString, JsValue, NativeFunction, Source, js_string,
};
use overterm_api::bru::Pair;
use overterm_api::import::{Json, parse_json, parse_json_fragment};
use overterm_api::protobuf::{base64, from_base64};

pub mod agent;
pub mod client;
pub mod discovery;
pub mod execution;
pub mod grpc;
pub mod history;
pub mod identity;
pub mod line_diff;
pub mod mcp;
pub mod mcp_forms;
pub mod mcp_inspect;
pub mod mcp_sign_in;
pub mod mock_server;
pub mod protoc;
pub mod runner;
pub mod websocket;

/// The prelude, as the Swift app's `APIScriptPrelude` has it.
pub const PRELUDE: &str = include_str!("prelude.js");

/// One test's result: a `test()` in a tests block or script, or a line of
/// the `assert` block.
#[derive(Clone, Debug, PartialEq)]
pub struct TestResult {
    pub name: String,
    pub passed: bool,
    pub error: Option<String>,
    pub milliseconds: f64,
    /// From the assert block rather than a `test()`.
    pub is_assertion: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Log,
    Warn,
    Error,
}

impl Level {
    pub fn raw(self) -> &'static str {
        match self {
            Level::Log => "log",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }
}

/// The request as a script sees and changes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptRequest {
    pub url: String,
    pub method: String,
    pub headers: BTreeMap<String, String>,
    /// JSON text for a JSON body, the text for any other.
    pub body: Option<String>,
    pub timeout: Option<f64>,
    /// The script set the body to null: nothing is sent.
    pub body_cleared: bool,
}

/// What came back, as a post-response script reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub duration: f64,
    pub url: Option<String>,
    /// An event stream's events as they came; `None` for any other body.
    pub events: Option<Vec<overterm_api::response::StreamEvent>>,
    /// Milliseconds from the request leaving to its first event.
    pub first_event: Option<f64>,
    /// Why a stream ended before the server closed it.
    pub stream_end: Option<String>,
    /// The `Cookie` header the client added from the collection's cookies.
    pub sent_cookie: Option<String>,
    /// How many redirects were followed.
    pub redirects: usize,
}

/// What the runtime hands a script about the world around it.
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub request_name: String,
    pub collection_name: String,
    pub environment_name: Option<String>,
    /// Every variable, merged: what `bru.getVar` falls back to.
    pub variables: BTreeMap<String, String>,
    pub runtime: BTreeMap<String, String>,
    /// The runtime variables as JSON-encoded values, where they are known.
    pub runtime_json: BTreeMap<String, String>,
    pub environment: BTreeMap<String, String>,
    pub request_vars: BTreeMap<String, String>,
    pub folder_vars: BTreeMap<String, String>,
    pub collection_vars: BTreeMap<String, String>,
    pub process_env: BTreeMap<String, String>,
    pub request: ScriptRequest,
    pub response: Option<ScriptResponse>,
}

/// What one script phase did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Runtime variables set, as `{{name}}` reads them (text) …
    pub runtime: BTreeMap<String, String>,
    /// … and as JavaScript values, JSON-encoded.
    pub runtime_json: BTreeMap<String, String>,
    pub deleted: Vec<String>,
    pub environment: BTreeMap<String, String>,
    pub tests: Vec<TestResult>,
    pub logs: Vec<(Level, String)>,
    pub next_request: Option<String>,
    pub skip: bool,
    pub stop: bool,
    /// What `req` holds after the script.
    pub request: Option<ScriptRequest>,
    /// `res.setBody(…)`, as JSON text.
    pub response_body: Option<String>,
    /// The script threw, or ran past its limit.
    pub failure: Option<String>,
}

pub enum Phase {
    PreRequest(String),
    PostResponse(String),
    Tests(String),
    /// The assert block's lines.
    Assertions(Vec<Pair>),
    /// vars:post-response: name → expression.
    Capture(Vec<Pair>),
}

const STOPPED: &str = "The script ran longer than its time limit and was stopped.";

/// How many loop turns a run may take before it is stopped: Boa has no
/// clock of its own, so a count stands in for JavaScriptCore's ten seconds.
pub const LOOP_LIMIT: u64 = 10_000_000;

fn btoa(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let text =
        args.first().cloned().unwrap_or_default().to_string(context)?.to_std_string_escaped();
    Ok(JsValue::from(JsString::from(base64(text.as_bytes()).as_str())))
}

fn atob(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let text =
        args.first().cloned().unwrap_or_default().to_string(context)?.to_std_string_escaped();
    let decoded =
        from_base64(&text).map(|it| String::from_utf8_lossy(&it).into_owned()).unwrap_or_default();
    Ok(JsValue::from(JsString::from(decoded.as_str())))
}

/// What a thrown value says: its `message`, else itself as text.
fn thrown(error: &JsError, context: &mut Context) -> String {
    if error.to_string().contains("RuntimeLimit") {
        return STOPPED.into();
    }
    let Ok(value) = error.clone().into_opaque(context) else { return error.to_string() };
    if let Some(object) = value.as_object()
        && let Ok(message) = object.get(js_string!("message"), context)
        && !message.is_undefined()
        && let Ok(text) = message.to_string(context)
    {
        return text.to_std_string_escaped();
    }
    value.to_string(context).map(|it| it.to_std_string_escaped()).unwrap_or_default()
}

/// Runs one phase in a fresh context.
pub fn run(phase: &Phase, input: &Input) -> Outcome {
    run_limited(phase, input, LOOP_LIMIT)
}

/// [`run`], stopped after `loop_limit` loop turns.
pub fn run_limited(phase: &Phase, input: &Input, loop_limit: u64) -> Outcome {
    let mut context = Context::default();
    context.runtime_limits_mut().set_loop_iteration_limit(loop_limit);
    let mut failure: Option<String> = None;
    let setup = (|| -> JsResult<()> {
        context.register_global_property(
            js_string!("__input"),
            JsString::from(input_json(input).as_str()),
            Attribute::all(),
        )?;
        context.register_global_callable(
            js_string!("btoa"),
            1,
            NativeFunction::from_fn_ptr(btoa),
        )?;
        context.register_global_callable(
            js_string!("atob"),
            1,
            NativeFunction::from_fn_ptr(atob),
        )?;
        context.eval(Source::from_bytes(PRELUDE))?;
        Ok(())
    })();
    if let Err(error) = setup {
        let said = thrown(&error, &mut context);
        return Outcome {
            failure: Some(format!("Overterm's script runtime failed to start: {said}")),
            ..Outcome::default()
        };
    }
    let mut record = |result: JsResult<JsValue>, context: &mut Context| {
        if let Err(error) = result {
            failure = Some(thrown(&error, context));
        }
        let _ = context.run_jobs();
    };
    match phase {
        Phase::PreRequest(script) | Phase::PostResponse(script) | Phase::Tests(script) => {
            // Wrapped in a function, so `return` behaves as in Bruno.
            let wrapped = format!("(function(){{\n{script}\n}})();");
            let result = context.eval(Source::from_bytes(wrapped.as_bytes()));
            record(result, &mut context);
        }
        Phase::Assertions(pairs) | Phase::Capture(pairs) => {
            let name = if matches!(phase, Phase::Assertions(_)) {
                js_string!("__assertion")
            } else {
                js_string!("__capture")
            };
            for pair in pairs.iter().filter(|it| it.enabled) {
                let function = context.global_object().get(name.clone(), &mut context);
                let result = function.and_then(|function| {
                    let arguments = [
                        JsValue::from(JsString::from(pair.key.as_str())),
                        JsValue::from(JsString::from(pair.value.as_str())),
                    ];
                    match function.as_callable() {
                        Some(callable) => {
                            callable.call(&JsValue::undefined(), &arguments, &mut context)
                        }
                        None => Ok(JsValue::undefined()),
                    }
                });
                record(result, &mut context);
            }
        }
    }
    let finished =
        context.global_object().get(js_string!("__finish"), &mut context).and_then(|it| {
            match it.as_callable() {
                Some(callable) => callable.call(&JsValue::undefined(), &[], &mut context),
                None => Ok(JsValue::undefined()),
            }
        });
    let mut late = None;
    let text = match finished {
        Ok(value) => {
            value.to_string(&mut context).map(|it| it.to_std_string_escaped()).unwrap_or_default()
        }
        Err(error) => {
            late = Some(thrown(&error, &mut context));
            "{}".into()
        }
    };
    let mut outcome = outcome(&text);
    outcome.failure = failure.or(late);
    outcome
}

// MARK: In and out

fn string_object(map: &BTreeMap<String, String>) -> Json {
    Json::Object(
        map.iter().map(|(key, value)| (key.clone(), Json::String(value.clone()))).collect(),
    )
}

fn input_json(input: &Input) -> String {
    let mut object: Vec<(String, Json)> = vec![
        ("requestName".into(), Json::String(input.request_name.clone())),
        ("collectionName".into(), Json::String(input.collection_name.clone())),
        ("vars".into(), string_object(&input.variables)),
        ("runtime".into(), string_object(&input.runtime)),
        ("env".into(), string_object(&input.environment)),
        ("requestVars".into(), string_object(&input.request_vars)),
        ("folderVars".into(), string_object(&input.folder_vars)),
        ("collectionVars".into(), string_object(&input.collection_vars)),
        ("processEnv".into(), string_object(&input.process_env)),
    ];
    if let Some(name) = &input.environment_name {
        object.push(("envName".into(), Json::String(name.clone())));
    }
    let mut typed: Vec<(String, Json)> = Vec::new();
    for (name, json) in &input.runtime_json {
        let value = parse_json_fragment(json)
            .unwrap_or_else(|| Json::String(input.runtime.get(name).cloned().unwrap_or_default()));
        typed.push((name.clone(), value));
    }
    for (name, text) in &input.runtime {
        if !typed.iter().any(|(it, _)| it == name) {
            typed.push((name.clone(), Json::String(text.clone())));
        }
    }
    object.push(("runtimeTyped".into(), Json::Object(typed)));
    let mut request = vec![
        ("url".into(), Json::String(input.request.url.clone())),
        ("method".into(), Json::String(input.request.method.clone())),
        ("headers".into(), string_object(&input.request.headers)),
    ];
    if let Some(body) = &input.request.body {
        let trimmed = body.trim();
        let json = if trimmed.starts_with(['{', '[']) { parse_json(trimmed) } else { None };
        request.push(("body".into(), json.unwrap_or_else(|| Json::String(body.clone()))));
    }
    if let Some(timeout) = input.request.timeout {
        request.push(("timeout".into(), Json::Float(timeout)));
    }
    object.push(("req".into(), Json::Object(request)));
    if let Some(response) = &input.response {
        let mut headers: Vec<(String, Json)> = Vec::new();
        for (name, value) in &response.headers {
            let name = name.to_lowercase();
            headers.retain(|(it, _)| *it != name);
            headers.push((name, Json::String(value.clone())));
        }
        let text = String::from_utf8_lossy(&response.body).into_owned();
        let body = if response.body.is_empty() { None } else { parse_json_fragment(&text) };
        object.push((
            "res".into(),
            Json::Object(vec![
                ("status".into(), Json::Integer(response.status.to_string())),
                (
                    "statusText".into(),
                    Json::String(overterm_api::response::status_text(response.status).into()),
                ),
                ("headers".into(), Json::Object(headers)),
                ("body".into(), body.unwrap_or(Json::String(text))),
                (
                    "responseTime".into(),
                    Json::Integer((response.duration.round() as i64).to_string()),
                ),
                ("url".into(), Json::String(response.url.clone().unwrap_or_default())),
            ]),
        ));
    }
    Json::Object(object).compact()
}

/// A value as text, the way Bruno interpolates it: a string as it is,
/// anything else as JSON.
fn text_of(value: &Json) -> String {
    match value {
        Json::String(text) => text.clone(),
        Json::Null => "null".into(),
        Json::Bool(flag) => flag.to_string(),
        Json::Integer(digits) => digits.clone(),
        Json::Float(value) => value.to_string(),
        other => other.compact(),
    }
}

fn string_map(value: Option<&Json>) -> BTreeMap<String, String> {
    match value {
        Some(Json::Object(entries)) => {
            entries.iter().map(|(key, value)| (key.clone(), text_of(value))).collect()
        }
        _ => BTreeMap::new(),
    }
}

fn outcome(text: &str) -> Outcome {
    let Some(object) = parse_json(text).filter(Json::is_object) else { return Outcome::default() };
    let mut outcome = Outcome {
        runtime: string_map(object.get("runtime")),
        environment: string_map(object.get("env")),
        ..Outcome::default()
    };
    if let Some(Json::Object(entries)) = object.get("runtime") {
        for (name, value) in entries {
            outcome.runtime_json.insert(name.clone(), value.compact());
        }
    }
    outcome.deleted = object
        .get("deleted")
        .and_then(Json::strings)
        .unwrap_or_default()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let text = |value: &Json, key: &str| value.get(key).and_then(Json::as_str).map(str::to_owned);
    outcome.tests = object
        .get("tests")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .map(|it| TestResult {
            name: text(it, "name").unwrap_or_default(),
            passed: it.get("passed").and_then(Json::as_bool).unwrap_or(false),
            error: text(it, "error"),
            milliseconds: match it.get("ms") {
                Some(Json::Integer(digits)) => digits.parse().unwrap_or(0.0),
                Some(Json::Float(value)) => *value,
                _ => 0.0,
            },
            is_assertion: it.get("assertion").and_then(Json::as_bool).unwrap_or(false),
        })
        .collect();
    outcome.logs = object
        .get("logs")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .map(|it| {
            let level = match text(it, "level").as_deref() {
                Some("warn") => Level::Warn,
                Some("error") => Level::Error,
                _ => Level::Log,
            };
            (level, text(it, "text").unwrap_or_default())
        })
        .collect();
    outcome.next_request = text(&object, "next");
    outcome.skip = object.get("skip").and_then(Json::as_bool).unwrap_or(false);
    outcome.stop = object.get("stop").and_then(Json::as_bool).unwrap_or(false);
    if let Some(request) = object.get("req").filter(|it| it.is_object()) {
        let body = match request.get("body") {
            None | Some(Json::Null) => None,
            Some(Json::String(text)) => Some(text.clone()),
            Some(other) => Some(overterm_api::import::pretty_unsorted(other)),
        };
        outcome.request = Some(ScriptRequest {
            url: text(request, "url").unwrap_or_default(),
            method: text(request, "method").unwrap_or_else(|| "GET".into()).to_uppercase(),
            headers: string_map(request.get("headers")),
            body,
            timeout: match request.get("timeout") {
                Some(Json::Integer(digits)) => digits.parse().ok(),
                Some(Json::Float(value)) => Some(*value),
                _ => None,
            },
            body_cleared: object.get("bodyCleared").and_then(Json::as_bool).unwrap_or(false),
        });
    }
    outcome.response_body = match object.get("resBody") {
        None | Some(Json::Null) => None,
        Some(Json::String(text)) => Some(text.clone()),
        Some(other) => Some(other.compact()),
    };
    outcome
}
