//! The Docker page's smaller readers against Swift's answers
//! (`Tests/Answers/docker`, written by `DockerSmallReadersAnswerTests`):
//! Compose's facts, an image older than its code, a commit, a volume's files
//! and a container's folders.

use std::collections::BTreeMap;
use std::path::Path;

use overterm_answers::{load, text, texts};
use overterm_docker::commit::{self, Plan};
use overterm_docker::models::{ContainerSummary, ImageSummary};
use overterm_docker::{facts, files, stale, volume_files};
use serde_json::{Value, json};

fn map(value: &Value) -> BTreeMap<String, String> {
    value
        .as_object()
        .map(|it| {
            it.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or("").to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

fn number(input: &Value, field: &str) -> i64 {
    input[field].as_i64().unwrap_or_else(|| panic!("{field} is a number in {input}"))
}

#[test]
fn compose_facts() {
    load("docker", "facts-arguments").check(|input| {
        let given = input["files"].as_array().map(|_| texts(input, "files"));
        json!(facts::arguments(text(input, "name"), &texts(input, "configFiles"), given.as_deref()))
    });
    let configs = load("docker", "facts-config");
    configs.check(|input| match facts::from_config(text(input, "output")) {
        None => Value::Null,
        Some(read) => {
            json!({"watched": read.watched, "built": read.built, "contexts": read.contexts})
        }
    });
    configs.survives("output", 64, facts::from_config);
    let lists = load("docker", "facts-profiles");
    lists.check(|input| json!(facts::profiles(text(input, "output"))));
    load("docker", "facts-problem").check(|input| {
        let status = i32::try_from(number(input, "status")).unwrap();
        json!({"isTheFiles": facts::is_the_files(status), "problem": facts::problem(status, text(input, "stderr"))})
    });
}

#[test]
fn stale_images() {
    load("docker", "stale-skipped").check(|input| {
        json!(stale::skipped(
            text(input, "context"),
            input["watched"].as_bool().unwrap(),
            &texts(input, "bindSources")
        ))
    });
    let times = load("docker", "stale-commit-times");
    times.check(|input| json!(stale::commit_times(text(input, "output"))));
    times.survives("output", 64, stale::commit_times);
    let paths = load("docker", "stale-paths");
    paths.check(|input| json!(stale::paths(text(input, "output"))));
    paths.survives("output", 64, stale::paths);
    load("docker", "stale-changes").check(|input| {
        let list = |field: &str| -> Vec<i64> {
            input[field].as_array().unwrap().iter().map(|it| it.as_i64().unwrap()).collect()
        };
        json!(stale::changes(&list("commitTimes"), &list("dirtyTimes"), number(input, "created")))
    });
    load("docker", "stale-said")
        .check(|input| json!(stale::said(text(input, "service"), number(input, "changes"))));
}

#[test]
fn commits() {
    load("docker", "commit-name").check(|input| {
        let local: jiff::civil::DateTime = text(input, "local").parse().expect("a local time");
        json!(commit::suggested_name(text(input, "name"), local))
    });
    load("docker", "commit-problem")
        .check(|input| json!(commit::problem(text(input, "reference"))));
    load("docker", "commit-secret-keys")
        .check(|input| json!(commit::secret_keys(&texts(input, "env"), &texts(input, "imageEnv"))));
    load("docker", "commit-changes").check(|input| {
        let labels = map(&input["labels"]);
        json!({
            "changes": commit::changes(&texts(input, "env"), &texts(input, "imageEnv"), &labels),
            "labels": commit::bookkeeping_labels(&labels),
        })
    });
    load("docker", "commit-holds-secret").check(|input| {
        json!(commit::holds_secret(&texts(input, "words"), &texts(input, "values")))
    });
    load("docker", "commit-explanation").check(|input| {
        let plan = Plan {
            secrets: texts(input, "secrets"),
            labels: texts(input, "labels"),
            volumes: texts(input, "volumes"),
            keeps: texts(input, "keeps"),
            running: input["running"].as_bool().unwrap(),
            ..Plan::default()
        };
        json!({
            "explanation": commit::explanation(&plan),
            "note": commit::note("web", "shop/web", "20261028-2321", "sha256:0123456789abcdef0123", &plan),
        })
    });
}

#[test]
fn volume_files() {
    load("docker", "volume-helper-path")
        .check(|input| json!(volume_files::helper_path(text(input, "path"))));
    let said = load("docker", "volume-said");
    said.check(|input| json!(volume_files::said(text(input, "message"))));
    said.survives("message", 64, volume_files::said);
    load("docker", "volume-repository")
        .check(|input| json!(volume_files::repository(text(input, "reference"))));
    load("docker", "volume-shell-images").check(|input| {
        let images: Vec<ImageSummary> =
            texts(input, "images").iter().map(|it| serde_json::from_str(it).unwrap()).collect();
        let containers: Vec<ContainerSummary> =
            texts(input, "containers").iter().map(|it| serde_json::from_str(it).unwrap()).collect();
        let limit = usize::try_from(number(input, "limit")).unwrap();
        json!(volume_files::shell_images(
            &images,
            text(input, "debugImage"),
            &containers,
            input["worked"].as_str(),
            limit
        ))
    });
}

#[test]
fn folders() {
    load("docker", "files-command").check(|input| json!(files::command(text(input, "folder"))));
    let parsed = load("docker", "files-parse");
    parsed.check(|input| {
        json!(
            files::parse(text(input, "output"))
                .iter()
                .map(|it| json!({"name": it.name, "kind": it.kind.letter(), "size": it.size}))
                .collect::<Vec<_>>()
        )
    });
    parsed.survives("output", 64, files::parse);
    load("docker", "files-join")
        .check(|input| json!(files::join(text(input, "folder"), text(input, "name"))));
    load("docker", "files-path").check(|input| {
        let path = text(input, "path");
        json!({
            "parent": files::parent(path),
            "crumbs": files::crumbs(path).iter().map(|(name, path)| json!([name, path])).collect::<Vec<_>>(),
        })
    });
    load("docker", "files-local-copy").check(|input| {
        let copy = files::local_copy(
            text(input, "path"),
            text(input, "container"),
            Path::new("/support"),
            text(input, "folder"),
        );
        // A local path: on Windows its own `\` between the parts, which is
        // right there; Swift wrote `/`.
        let copy = copy.to_string_lossy();
        json!(if cfg!(windows) { copy.replace('\\', "/") } else { copy.into_owned() })
    });
}
