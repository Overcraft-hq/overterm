//! The browser's tools, against what Swift's bridge lists
//! (`Tests/Answers/bridge/tools.jsonl`).

use overterm_browser::tools::{Does, definitions};

#[test]
fn every_tool_is_the_one_that_swift_has() {
    let ours: Vec<_> = definitions().iter().map(|it| it.described()).collect();
    let swift = overterm_answers::load("bridge", "tools");
    let theirs: Vec<_> = swift
        .cases()
        .iter()
        .map(|it| &it.answer)
        .filter(|it| it["name"].as_str().is_some_and(|name| name.starts_with("browser_")))
        .collect();
    assert_eq!(theirs.len(), 24);
    for tool in &theirs {
        let own = ours.iter().find(|own| own["name"] == tool["name"]);
        assert_eq!(own, Some(*tool));
    }
    assert_eq!(ours.len(), theirs.len(), "and no other");
}

/// Only switching tabs changes something without asking: the bridge
/// refuses any other tool that would.
#[test]
fn only_the_tab_switch_asks_nobody() {
    let shows: Vec<_> =
        definitions().into_iter().filter(|it| it.does == Does::Shows).map(|it| it.name).collect();
    assert_eq!(shows, ["browser_tab_select"]);
}
