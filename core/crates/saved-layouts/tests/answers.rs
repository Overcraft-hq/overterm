//! Saved layouts as Swift's `SavedLayout` and `SavedLayouts` answer them
//! (`Tests/Answers/layouts`): the file read and written again byte for byte.

use overterm_answers::{load, text, texts};
use overterm_saved_layouts::{self as layouts, Agent, Isolation, Leaf, SavedLayout};
use serde_json::json;

#[test]
fn the_file() {
    let answers = load("layouts", "file");
    answers.check(|input| {
        let text = input.as_str().expect("a file");
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("layouts.json");
        std::fs::write(&file, text).expect("written");
        if layouts::decode(text).is_err() {
            return json!({ "unreadable": true });
        }
        let read = layouts::load(&file);
        layouts::remove("\u{1}none", &file).expect("written again");
        json!({
            "written": std::fs::read_to_string(&file).expect("read"),
            "summaries": read.iter().map(SavedLayout::summary).collect::<Vec<_>>(),
            "leaves": read.iter().map(|layout| {
                layout.tabs.iter().map(|tab| tab.panes.leaves().iter().map(|leaf| leaf.folder.clone()).collect::<Vec<_>>()).collect::<Vec<_>>()
            }).collect::<Vec<_>>(),
        })
    });
    answers.survives("text", 32, |text| layouts::decode(text).map(|it| layouts::encode(&it)));
}

#[test]
fn a_panes_folder() {
    load("layouts", "folder")
        .check(|input| json!(SavedLayout::folder(input["path"].as_str(), text(input, "checkout"))));
    load("layouts", "resolve").check(|input| {
        let present = texts(input, "present");
        json!(SavedLayout::resolve(text(input, "folder"), text(input, "checkout"), |path| {
            present.iter().any(|it| it == path)
        }))
    });
}

#[test]
fn what_a_pane_types_and_the_names() {
    load("layouts", "start-input").check(|input| {
        json!(SavedLayout::start_input(
            input["agentCommand"].as_str(),
            input["command"].as_str(),
            input["holdReturn"].as_bool().expect("holdReturn"),
        ))
    });
    load("layouts", "clean-name")
        .check(|input| json!(SavedLayout::clean_name(input.as_str().expect("a name"))));
    load("layouts", "leaf").check(|input| {
        let leaf = Leaf::new(
            "web",
            input["agent"].as_str().and_then(Agent::from_name),
            input["command"].as_str().map(str::to_string),
            None,
            None,
            input["isolation"].as_str().and_then(Isolation::from_name),
        );
        json!({ "command": leaf.command, "isolation": leaf.isolation.map(Isolation::name) })
    });
}
