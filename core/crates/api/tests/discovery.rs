//! What the API panel offers to start from in a checkout, against Swift's
//! `APIDiscovery` (`Tests/Answers/api/discovery-*.jsonl`,
//! `APIDiscoveryAnswerTests`).

use std::fs;
use std::path::Path;

use overterm_answers::load;
use overterm_api::discovery::{self, SPEC_PATHS, Source};
use serde_json::{Value, json};

/// Inside the checkout, its parts joined by `/` as Swift wrote them: which
/// separator a system prints is no part of what was found.
fn relative(path: &Path, root: &Path) -> String {
    let inside = path.strip_prefix(root).unwrap();
    inside.components().map(|it| it.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

#[test]
fn files_found() {
    load("api", "discovery-files").check(|input| {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("checkout");
        let files = input["files"].as_object().unwrap();
        for (path, text) in files {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, text.as_str().unwrap()).unwrap();
        }
        let found: Vec<Value> = discovery::find_files(&root, 4)
            .iter()
            .map(|source| match source {
                Source::File { path, kind } => {
                    json!([relative(path, &root), kind.raw(), source.title()])
                }
                Source::Server { .. } => json!([]),
            })
            .collect();
        let mut paths: Vec<&String> = files.keys().collect();
        paths.sort();
        let kinds: Vec<Value> = paths
            .iter()
            .map(|path| json!([path, discovery::kind_of(&root.join(path)).map(|it| it.raw())]))
            .collect();
        json!({"found": found, "kinds": kinds})
    });
}

#[test]
fn server_titles() {
    load("api", "discovery-titles").check(|input| {
        if input.get("specPaths").is_some() {
            return json!(SPEC_PATHS);
        }
        let source = Source::Server {
            base: input["base"].as_str().unwrap().into(),
            spec: input["spec"].as_str().unwrap().into(),
            title: input["title"].as_str().unwrap().into(),
        };
        json!({"title": source.title(), "id": source.id()})
    });
}
