//! A merge's conflicts against what Swift answered (`Tests/Answers/git`,
//! `GitConflictAnswerTests`).

use std::collections::{BTreeMap, HashSet};

use overterm_answers::{load, text, texts};
use overterm_git::conflict::{
    self, ConflictProgress, MarkerCount, MergeConflict, Side, WorktreeConflict,
};
use overterm_git::state::InProgress;
use overterm_git::status;
use serde_json::json;

#[test]
fn merge_conflict() {
    let titles = ("Keep main’s Version", "Take the Merged Branch’s Version");
    load("git", "merge-conflict").check(|input| {
        let conflict = MergeConflict::new(input["code"].as_str());
        let (ours, theirs) = (
            MergeConflict::take_title(Side::Ours, conflict.as_ref(), titles),
            MergeConflict::take_title(Side::Theirs, conflict.as_ref(), titles),
        );
        match conflict {
            None => json!({"titleOurs": ours, "titleTheirs": theirs}),
            Some(it) => json!({
                "oursMissing": it.ours_missing(), "theirsMissing": it.theirs_missing(), "hasMarkers": it.has_markers(),
                "summary": it.summary(), "takeOurs": it.arguments(Side::Ours, "src/a b.swift"),
                "takeTheirs": it.arguments(Side::Theirs, "-x"), "titleOurs": ours, "titleTheirs": theirs,
            }),
        }
    });
}

#[test]
fn markers() {
    let answers = load("git", "conflict-markers");
    answers.check(|input| {
        let count = conflict::count_markers(text(input, "text"));
        json!({"conflicts": count.conflicts, "firstLine": count.first_line})
    });
    answers.survives("text", 64, conflict::count_markers);
    let answers = load("git", "conflict-list");
    answers.check(|input| json!(conflict::conflict_list(text(input, "text"))));
    answers.survives("text", 64, conflict::conflict_list);
}

#[test]
fn progress() {
    let markers: BTreeMap<String, MarkerCount> = [
        ("src/b.swift", MarkerCount { conflicts: 2, first_line: Some(4) }),
        ("file10.txt", MarkerCount { conflicts: 1, first_line: Some(1) }),
        ("x.swift", MarkerCount { conflicts: 0, first_line: None }),
    ]
    .into_iter()
    .map(|(path, count)| (path.to_owned(), count))
    .collect();
    load("git", "conflict-progress").check(|input| {
        let unresolved: Vec<_> = input["unresolved"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| {
                let record = format!("{} {}\0", it["code"].as_str().unwrap(), it["path"].as_str().unwrap());
                status::porcelain(&record).remove(0)
            })
            .collect();
        let known: HashSet<String> = texts(input, "known").into_iter().collect();
        let operation = input["operation"].as_str().and_then(|name| InProgress::ALL.into_iter().find(|it| it.name() == name));
        let progress = ConflictProgress::new(operation, unresolved.clone(), &known, markers.clone());
        json!({
            "all": progress.all, "resolved": progress.resolved(), "resolvedCount": progress.resolved_count(),
            "isEmpty": progress.is_empty(), "counter": progress.counter(),
            "details": unresolved.iter().map(|it| progress.detail(it)).collect::<Vec<_>>(),
            "brief": progress.brief(Some("feat/a")), "briefDetached": progress.brief(None),
        })
    });
}

#[test]
fn worktree_conflicts() {
    load("git", "merge-tree-version").check(|input| {
        let output = text(input, "output");
        json!({
            "version": conflict::git_version(output).map(|(major, minor)| vec![major, minor]),
            "supported": conflict::merge_tree_supported(output), "unsupported": conflict::merge_tree_unsupported(output),
        })
    });
    let answers = load("git", "merge-tree");
    answers.check(|input| json!(conflict::merge_tree(text(input, "output"))));
    answers.survives("output", 64, conflict::merge_tree);
    load("git", "merge-tree-pairs").check(|input| {
        let pairs = conflict::merge_tree_pairs(
            &texts(input, "branches"),
            input["limit"].as_u64().unwrap() as usize,
        );
        json!(pairs.into_iter().map(|(a, b)| vec![a, b]).collect::<Vec<_>>())
    });
    load("git", "merge-tree-key")
        .check(|input| json!(conflict::merge_tree_key(text(input, "a"), text(input, "b"))));
    load("git", "merge-tree-arguments").check(|input| {
        json!(conflict::merge_tree_arguments(text(input, "ours"), text(input, "theirs")))
    });
    load("git", "worktree-conflict").check(|input| {
        let list: Vec<WorktreeConflict> = input["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| WorktreeConflict {
                other: it["other"].as_str().unwrap().to_owned(),
                files: texts(it, "files"),
                is_base: it["isBase"].as_bool().unwrap(),
            })
            .collect();
        json!({"summary": WorktreeConflict::summary(&list), "help": WorktreeConflict::help(&list)})
    });
}
