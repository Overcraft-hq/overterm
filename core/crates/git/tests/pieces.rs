//! A diff's hunks, a worktree's status, a failure said plainly and the
//! branch tree, against what Swift answered (`Tests/Answers/git`,
//! `GitPiecesAnswerTests`).

use std::collections::BTreeSet;

use overterm_answers::{load, text, texts};
use overterm_git::branch_tree;
use overterm_git::diff_patch::{self, Direction};
use overterm_git::failure::{self, GitFailure};
use overterm_git::refs;
use overterm_git::worktree_status::{self, Attention, WorktreeStatus};
use serde_json::json;

#[test]
fn diff_patch() {
    let answers = load("git", "diff-patch");
    answers.check(|input| {
        let diff = text(input, "diff");
        let (header, hunks) = diff_patch::split(diff);
        json!({"header": header, "hunks": hunks, "patches": diff_patch::patches(diff)})
    });
    answers.survives("diff", 64, diff_patch::patches);
    load("git", "diff-patch-subset").check(|input| {
        let selected: BTreeSet<usize> = input["selected"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it.as_u64().unwrap() as usize)
            .collect();
        let direction = if text(input, "direction") == "forward" {
            Direction::Forward
        } else {
            Direction::Reverse
        };
        match diff_patch::subset(text(input, "patch"), &selected, direction) {
            Ok(patch) => json!({"patch": patch}),
            Err(error) => json!({"error": error.0}),
        }
    });
}

#[test]
fn worktree_status() {
    load("git", "worktree-left-right").check(|input| {
        json!(worktree_status::left_right(text(input, "output")).map(|(b, a)| vec![b, a]))
    });
    load("git", "worktree-shortstat").check(|input| {
        let (files, insertions, deletions) = worktree_status::shortstat(text(input, "output"));
        json!([files, insertions, deletions])
    });
    load("git", "worktree-commit-time").check(|input| {
        json!(worktree_status::commit_time(text(input, "output")).map(|it| it as i64))
    });
    let now = 1_700_000_000.0;
    load("git", "worktree-status").check(|input| {
        let status = WorktreeStatus {
            ahead: input["ahead"].as_i64(),
            behind: input["behind"].as_i64(),
            files: input["files"].as_i64().unwrap(),
            insertions: input["insertions"].as_i64().unwrap(),
            deletions: input["deletions"].as_i64().unwrap(),
            last_commit: input["lastCommit"].as_i64().map(|it| it as f64),
            base: input["base"].as_str().map(str::to_owned),
        };
        json!({"summary": status.summary(now), "help": status.help(now), "isDirty": status.is_dirty()})
    });
    load("git", "worktree-age").check(|input| {
        json!(worktree_status::age(now - input["seconds"].as_i64().unwrap() as f64, now))
    });
    load("git", "worktree-attention").check(|input| {
        let all = [
            Attention::AgentWaiting,
            Attention::ChecksFailed,
            Attention::ChangesRequested,
            Attention::None,
        ];
        let attention: Vec<Attention> = input["attention"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| *all.iter().find(|a| **a as i64 == it.as_i64().unwrap()).unwrap())
            .collect();
        let indices: Vec<usize> = (0..attention.len()).collect();
        json!({
            "ordered": Attention::ordered(&indices, |it| attention[*it]),
            "said": attention.iter().map(|it| it.said()).collect::<Vec<_>>(),
        })
    });
}

#[test]
fn failure() {
    let answers = load("git", "failure");
    answers.check(|input| {
        let stderr = text(input, "stderr");
        let failure = GitFailure::read(stderr);
        let titles = |steps: Vec<failure::Next>| steps.into_iter().map(|it| it.title()).collect::<Vec<_>>();
        json!({
            "failure": failure.name(), "sentence": failure.sentence(Some("feat/a")), "sentenceDetached": failure.sentence(None),
            "pushing": titles(failure.next(true, Some("feat/a"), false, false)),
            "pushingDefault": titles(failure.next(true, Some("main"), true, false)),
            "pulling": titles(failure.next(false, Some("feat/a"), false, false)),
            "detached": titles(failure.next(true, None, false, false)),
            "network": titles(failure.next(true, Some("feat/a"), false, true)),
            "excerpt": failure::excerpt(stderr, 8, 900),
        })
    });
    answers.survives("stderr", 64, GitFailure::read);
    load("git", "failure-excerpt").check(|input| {
        let most = |key: &str| input[key].as_u64().unwrap() as usize;
        json!(failure::excerpt(text(input, "text"), most("lines"), most("characters")))
    });
    load("git", "failure-terminal-line")
        .check(|input| json!(failure::terminal_line(&texts(input, "arguments"))));
    load("git", "failure-default").check(|input| {
        json!(failure::is_default(input["branch"].as_str(), input["defaultBranch"].as_str()))
    });
    load("git", "failure-force-push").check(|input| {
        json!(failure::force_push_arguments(
            text(input, "remote"),
            text(input, "branch"),
            text(input, "target")
        ))
    });
}

#[test]
fn branch_tree() {
    // `branch-tree` (rows and their words) is checked by overterm-github's speech test.
    load("git", "branch-tree-matching").check(|input| {
        let matching =
            branch_tree::matching(&refs::branches(text(input, "output")), text(input, "query"));
        json!({
            "names": matching.iter().map(|it| it.name.clone()).collect::<Vec<_>>(),
            "folders": branch_tree::folders(&matching),
        })
    });
    load("git", "check-out-rows").check(|input| {
        let rows = branch_tree::check_out_rows(
            &refs::branches(text(input, "output")),
            input["current"].as_str(),
        );
        json!(
            rows.iter().map(|it| json!({"name": it.name, "remote": it.remote})).collect::<Vec<_>>()
        )
    });
}
