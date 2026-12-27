//! What a new task begins with, as Swift's `TaskSetup`, `TaskPorts`, `TaskPortBlock` and
//! `TaskPreset` have it (`Tests/Answers/tasks`).

use std::fs;
use std::path::{Path, PathBuf};

use overterm_answers::{load, text, texts};
use overterm_tasks::copy;
use overterm_tasks::ports::{Block, Blocks, Ports, free};
use overterm_tasks::presets::{Offered, Preset, Presets, arguments_line, filled};
use overterm_tasks::setup::{Setup, Setups, paths, run_title};
use serde_json::{Map, Value, json};
use tempfile::TempDir;

/// A file with this in it.
fn kept(found: &Value) -> (TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("kept.json");
    fs::write(&file, found.to_string()).unwrap();
    (folder, file)
}

fn read(file: &Path) -> Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

#[test]
fn what_is_typed() {
    load("tasks", "paths").check(|input| json!(paths(text(input, "typed"))));
    load("tasks", "variables").check(|input| json!(Ports::variables(text(input, "typed"))));
    load("tasks", "arguments-line").check(|input| json!(arguments_line(text(input, "typed"))));
    load("tasks", "run-title").check(|input| json!(run_title(text(input, "command"))));
    load("tasks", "path-problem").check(|input| json!(copy::problem(text(input, "path"))));
    load("tasks", "filled").check(|input| json!(filled(text(input, "text"), "feat/a", "main")));
    load("tasks", "preset-name").check(|input| json!(Preset::name_problem(text(input, "name"))));
}

#[test]
fn a_setup() {
    let repository = Path::new("/r/shop");
    load("tasks", "setup").check(|input| {
        let (_folder, file) = kept(&json!({"/r/shop": input}));
        let setup = Setups::open(&file).of(repository);
        // As it is written where there was none.
        let (_folder, file) = kept(&json!({}));
        Setups::open(&file).set(repository, &setup).unwrap();
        let written = read(&file).get("/r/shop").cloned();
        let none = || {
            let mut all = json!({"archive": "", "command": "", "copy": [], "run": ""});
            all["ports"] = json!({"enabled": false, "size": 10, "variables": []});
            all
        };
        json!({
            "written": written.unwrap_or_else(none),
            "problem": setup.problem(),
            "isEmpty": setup == Setup::default(),
        })
    });
}

#[test]
fn a_port_block() {
    load("tasks", "block").check(|input| {
        let (_folder, file) = kept(&json!([input]));
        let blocks = Blocks::open(&file);
        let [block] = blocks.all() else { panic!("{input}") };
        let (start, size) = (*block.ports.start(), block.ports.len() as u16);
        let named: Vec<Option<&str>> =
            (start..=start + size).map(|port| block.variable(port)).collect();
        let given: Map<String, Value> = Block::environment(block)
            .into_iter()
            .map(|(name, value)| (name, value.into()))
            .collect();
        json!({
            "environment": given,
            "span": block.span(),
            "variables": named,
            "summary": blocks.summary(),
        })
    });
    load("tasks", "free-ports").check(|input| {
        let port = |it: &Value| u16::try_from(it.as_u64().unwrap()).unwrap();
        let list = |name: &str| input[name].as_array().unwrap().clone();
        let taken: Vec<_> = list("taken").iter().map(|it| port(&it[0])..=port(&it[1])).collect();
        let busy: Vec<u16> = list("busy").iter().map(port).collect();
        let found = free(port(&input["size"]), &taken, 100..=139, |port| busy.contains(&port));
        json!(found.map(|it| [*it.start(), *it.end()]))
    });
}

#[test]
fn a_preset() {
    let repository = Path::new("/r/shop");
    load("tasks", "preset").check(|input| {
        let (_folder, file) = kept(&json!({"/r/shop": [input["preset"]]}));
        let mut presets = Presets::open(&file);
        let Some(preset) = presets.of(repository).pop() else { return Value::Null };
        presets.save(repository, &preset).unwrap();
        let offers = input["offers"] == true;
        let contexts = input["contexts"].is_array().then(|| texts(input, "contexts"));
        let layouts = if offers { vec!["wide".to_owned()] } else { Vec::new() };
        let sheet = Offered {
            base: "develop",
            has_compose_file: offers,
            contexts: contexts.as_deref(),
            layouts: &layouts,
        };
        let (on, notes) = preset.on(sheet);
        json!({
            "written": read(&file)["/r/shop"][0],
            "summary": preset.summary(),
            "notes": notes,
            "base": on.base,
            "startsStack": on.starts_stack,
            "context": on.kube_context,
            "layout": on.layout,
        })
    });
}
