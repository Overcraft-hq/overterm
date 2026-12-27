//! A .bru grpc block made into a call, against Swift's `GRPCPlan.make`
//! (`Tests/Answers/api/grpc-plan.jsonl`, `APIGRPCPlanAnswerTests`).

use std::fs;
use std::path::{Path, PathBuf};

use overterm_answers::{load, text};
use overterm_api::bru::BruFile;
use overterm_api::collection::Collection;
use overterm_api::grpc::{self, endpoint};
use overterm_api::import::Json;
use overterm_api::plan::Context;
use overterm_api::variables::{Layer, Variables};
use serde_json::{Value, json};

fn layer(value: &Value) -> Layer {
    value
        .as_object()
        .map(|it| {
            it.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned())).collect()
        })
        .unwrap_or_default()
}

fn variables(layers: &Value) -> Variables {
    Variables {
        collection: layer(&layers["collection"]),
        environment: layer(&layers["environment"]),
        folders: layers["folders"]
            .as_array()
            .map(|it| it.iter().map(layer).collect())
            .unwrap_or_default(),
        request: layer(&layers["request"]),
        runtime: layer(&layers["runtime"]),
        process_env: layer(&layers["processEnv"]),
    }
}

/// JSON as `JSONSerialization` writes a number back: 1.0 as 1.
fn to_value(json: &Json) -> Value {
    match json {
        Json::Null => Value::Null,
        Json::Bool(it) => json!(it),
        Json::Integer(digits) => serde_json::from_str(digits).unwrap_or(Value::Null),
        Json::Float(it) if it.fract() == 0.0 && it.abs() < 1e15 => json!(*it as i64),
        Json::Float(it) => json!(it),
        Json::String(it) => json!(it),
        Json::Array(items) => Value::Array(items.iter().map(to_value).collect()),
        Json::Object(entries) => {
            Value::Object(entries.iter().map(|(k, v)| (k.clone(), to_value(v))).collect())
        }
    }
}

const HOME: &str = "/home-of-the-test";

/// A path with `/` between its parts, as Swift wrote them: on Windows the
/// plan's paths are Windows' own, `\` and all, and rightly so — they are
/// opened there.
fn slashed(path: &Path) -> String {
    let text = path.display().to_string();
    if cfg!(windows) { text.replace('\\', "/") } else { text }
}

fn shown(path: Option<&PathBuf>, root: &Path) -> Value {
    let Some(path) = path else { return Value::Null };
    if let Ok(rest) = path.strip_prefix(root) {
        return json!(format!("<root>/{}", slashed(rest)));
    }
    if let Ok(rest) = path.strip_prefix(root.parent().unwrap()) {
        return json!(format!("<above>/{}", slashed(rest)));
    }
    if let Ok(rest) = path.strip_prefix(HOME) {
        return json!(format!("<home>/{}", slashed(rest)));
    }
    json!(slashed(path))
}

#[test]
fn requests_made_into_calls() {
    load("api", "grpc-plan").check(|input| {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("Shop");
        fs::create_dir_all(&root).unwrap();
        let bruno = input["bruno"].as_str();
        if let Some(bruno) = bruno {
            fs::write(root.join("bruno.json"), bruno).unwrap();
        }
        let collection = bruno.and_then(|_| Collection::load(&root));
        let files: Vec<BruFile> = input["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| BruFile::parse(it.as_str().unwrap()))
            .collect();
        let context = Context {
            collection_file: files.first().cloned(),
            folder_files: files.iter().skip(1).cloned().collect(),
            variables: variables(&input["layers"]),
            collection_root: bruno.map(|_| root.display().to_string()),
            ..Context::default()
        };
        let file = BruFile::parse(text(input, "text"));
        match grpc::make(&file, &context, collection.as_ref(), Some(Path::new(HOME))) {
            Ok(plan) => json!({
                "address": plan.address,
                "method": plan.method,
                "metadata": plan.metadata.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
                "messages": plan.messages.iter().map(to_value).collect::<Vec<_>>(),
                "protoFiles": plan.proto_files.iter().map(|it| shown(Some(it), &root)).collect::<Vec<_>>(),
                "importPaths": plan.import_paths.iter().map(|it| shown(Some(it), &root)).collect::<Vec<_>>(),
                "clientCertificate": plan.client_certificate.as_ref().map(|source| json!({
                    "domain": source.domain,
                    "certificate": shown(source.certificate.as_ref(), &root),
                    "key": shown(source.key.as_ref(), &root),
                    "bundle": shown(source.bundle.as_ref(), &root),
                    "passphrase": source.passphrase,
                    "summary": source.summary(),
                })),
                "endpoint": endpoint(&plan.address).map(|it| json!([it.host, it.port, it.tls, it.prefix])),
            }),
            Err(problem) => json!({"problem": problem.message}),
        }
    });
}

#[test]
fn a_schema_is_its_protos_else_its_server() {
    let mut plan = grpc::Plan::new("grpc://x", "/a/B", Vec::new(), Vec::new());
    assert_eq!(plan.schema_key(), "reflection:grpc://x");
    plan.proto_files = vec!["/c/a.proto".into(), "/c/b.proto".into()];
    assert_eq!(plan.schema_key(), "proto:/c/a.proto,/c/b.proto");
}
