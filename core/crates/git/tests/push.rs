//! Which remote a push goes to, and the options git takes in a container's
//! worktree, against what Swift answered (`GitStackAnswerTests`).

use std::collections::{BTreeMap, BTreeSet};

use overterm_answers::{load, text, texts};
use overterm_git::container;
use overterm_git::push_remote::{self, Choice};
use serde_json::json;

#[test]
fn push_remote() {
    let answers = load("git", "push-remote-config");
    answers.check(|input| json!(push_remote::parse_config(text(input, "output"))));
    answers.survives("output", 64, push_remote::parse_config);
    load("git", "push-remote-remotes")
        .check(|input| json!(push_remote::parse_remotes(text(input, "output"))));
    load("git", "push-remote-choose").check(|input| {
        let config: BTreeMap<String, String> = input["config"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
            .collect();
        match push_remote::choose(input["branch"].as_str(), &texts(input, "remotes"), &config) {
            Choice::Remote(name) => json!({"remote": name}),
            Choice::Ask { remotes, suggested } => json!({"ask": remotes, "suggested": suggested}),
            Choice::None => json!("none"),
        }
    });
    load("git", "push-remote-arguments").check(|input| {
        if input["setUpstream"] == "constants" {
            return json!([push_remote::REMOTES_ARGUMENTS, push_remote::CONFIG_ARGUMENTS]);
        }
        json!(push_remote::push_arguments(
            text(input, "remote"),
            text(input, "branch"),
            input["setUpstream"].as_bool().unwrap()
        ))
    });
}

#[test]
fn container_worktrees() {
    load("git", "container-worktrees").check(|input| {
        let directory = text(input, "directory");
        let worktrees: BTreeSet<String> = texts(input, "worktrees").into_iter().collect();
        let without_root: BTreeSet<String> = ["/r/wt-a", "/r/wt-b/"].map(str::to_owned).into();
        json!({
            "covers": container::covers(directory, &worktrees), "options": container::options(directory, &worktrees),
            "coversWithoutRoot": container::covers(directory, &without_root),
        })
    });
}
