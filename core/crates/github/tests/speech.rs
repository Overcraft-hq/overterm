//! What a git row says and what an agent is told, against what Swift
//! answered (`Tests/Answers/github` and `git`, `GitPiecesAnswerTests`).

use std::collections::HashSet;

use overterm_answers::{load, text, texts};
use overterm_git::branch_tree::{self, BranchNode};
use overterm_git::{refs, stash, status};
use overterm_github::agent::{self, Status};
use overterm_github::pull_request::{Check, CheckState, Detail, ReviewThread, Summary};
use overterm_github::speech;
use serde_json::{Value as Json, json};

const FILES: &str = " M src/a.swift\0M  staged.swift\0MM partial.swift\0A  new.swift\0 D gone.swift\0?? scratch.txt\0UU c/conflict.swift\0R  new name.swift\0old name.swift\0 T link\0";

const THREADS: &str = r#"[{"id":1,"path":"b.go","line":20,"body":"root b\nsecond line","user":{"login":"claude[bot]"},"created_at":"2026-09-20T08:00:00Z","diff_hunk":"@@ -1 +1 @@\n+x\n+y"},
 {"id":2,"path":"a.go","body":"outdated token=ghp_abcdefghijklmnopqrstuvwxyz0123456789","user":{"login":"rev"},"side":"LEFT"},
 {"id":3,"in_reply_to_id":1,"path":"b.go","line":20,"body":"> quoted already","user":{"login":"ayla"},"created_at":"2026-09-20T09:00:00Z"}]"#;

fn first_input(area: &str, name: &str) -> String {
    load(area, name).cases()[0].input["output"].as_str().unwrap().to_owned()
}

fn node(node: &BranchNode) -> Json {
    json!({
        "id": node.id, "name": node.name, "depth": node.depth, "count": node.count,
        "branch": node.branch.as_ref().map(|it| it.name.clone()),
        "speech": speech::branch(node, node.branch.as_ref().is_some_and(|it| it.name == "main"), false),
        "speechOpen": speech::branch(node, false, true),
    })
}

#[test]
fn branch_tree() {
    load("git", "branch-tree").check(|input| {
        let branches = refs::branches(text(input, "output"));
        let expanded: HashSet<String> = texts(input, "expanded").into_iter().collect();
        json!(branch_tree::rows(&branches, &expanded).iter().map(node).collect::<Vec<_>>())
    });
}

#[test]
fn rows() {
    let files = status::porcelain(FILES);
    load("github", "row-speech-file").check(|input| {
        let mut file = files.iter().find(|it| it.path == text(input, "path")).unwrap().clone();
        file.added = input["added"].as_i64();
        file.removed = input["removed"].as_i64();
        json!({
            "file": speech::file(&file), "kind": speech::kind(file.kind), "stage": speech::stage(&file),
            "conflict": speech::conflict(&file, "both changed · 2 conflicts"), "conflictBare": speech::conflict(&file, ""),
        })
    });
    load("github", "row-speech-counts")
        .check(|input| json!(speech::counts(input["added"].as_i64(), input["removed"].as_i64())));
    load("github", "row-speech-pull-request").check(|input| {
        let list = Summary::parse_list(text(input, "output").as_bytes()).unwrap();
        let index = input["index"].as_u64().unwrap() as usize;
        let pr = &list[index];
        let mut rows: Vec<String> = pr.checks.failing.iter().map(speech::check_row).collect();
        rows.push(speech::check(CheckState::Skipped).to_owned());
        rows.push(speech::check(CheckState::Pending).to_owned());
        json!({
            "row": speech::pull_request(pr, index == 2, &texts(input, "marks")), "checks": speech::checks(pr.checks.overall()),
            "state": speech::state(pr.state), "checkRows": rows,
        })
    });
    load("github", "row-speech-stash").check(|input| {
        json!(stash::parse(text(input, "output")).iter().map(speech::stash).collect::<Vec<_>>())
    });
}

#[test]
fn agent_text() {
    let list = Summary::parse_list(first_input("github", "pull-request-list").as_bytes()).unwrap();
    let detail = Detail::parse(first_input("github", "detail").as_bytes()).unwrap();
    let threads = ReviewThread::parse(THREADS.as_bytes()).unwrap();
    let now = 1_790_000_000;
    load("github", "agent-status").check(|input| {
        let mut status = Status { folder: "/repo/acme/shop".to_owned(), ..Status::default() };
        let branch = |name: &str| Some(name.to_owned());
        match text(input, "case") {
            "bare" => {}
            "branch, no upstream" => status.branch = branch("feat/a"),
            "even" => {
                status.branch = branch("feat/a");
                status.upstream = branch("origin/feat/a");
                (status.upstream_ahead, status.upstream_behind) = (Some(0), Some(0));
                status.base = branch("origin/main");
                (status.ahead, status.behind) = (Some(0), Some(0));
            }
            "full" => {
                status.branch = branch("feat/a");
                status.upstream = branch("origin/feat/a");
                (status.upstream_ahead, status.upstream_behind) = (Some(1), Some(2));
                status.base = branch("origin/main");
                (status.ahead, status.behind) = (Some(3), Some(0));
                (status.files, status.insertions, status.deletions, status.untracked) =
                    (2, 10, 1, 1);
                status.last_commit = Some(now - 7_200);
                status.pull_request = list.first().cloned();
                status.detail = Some(detail.clone());
                status.threads = Some(threads.clone());
            }
            "error" => {
                status.branch = branch("feat/a");
                status.files = 1;
                status.last_commit = Some(now - 30);
                status.pull_request_error =
                    Some("Not logged in to GitHub — run gh auth login.".to_owned());
            }
            "draft, no detail" => {
                status.branch = branch("feat/b");
                status.untracked = 3;
                status.last_commit = Some(now - 400_000);
                status.pull_request = list.get(1).cloned();
                status.threads = Some(Vec::new());
            }
            "minutes" => {
                status.last_commit = Some(now - 600);
                status.pull_request = list.get(3).cloned();
            }
            other => panic!("{other}"),
        }
        json!(agent::status(&status, now))
    });
    load("github", "agent-threads").check(|input| {
        json!(agent::threads(&detail, if text(input, "case") == "detail" { &threads } else { &[] }))
    });
    let check = Check {
        name: "Lint".to_owned(),
        state: CheckState::Failure,
        url: Some("https://github.com/acme/shop/actions/runs/7/job/71".to_owned()),
        workflow: Some("CI".to_owned()),
    };
    let failed = |name: &str| Check {
        name: name.to_owned(),
        state: CheckState::Failure,
        url: None,
        workflow: None,
    };
    load("github", "agent-failed-log").check(|input| {
        json!(match text(input, "case") {
            "log" => agent::failed_log(
                &check,
                "── Run ──\nFAIL",
                &[check.clone(), failed("Test"), failed("Docs")]
            ),
            _ => agent::failed_log(&failed("Go"), "", &[]),
        })
    });
    load("github", "agent-quoted")
        .check(|input| json!(agent::quoted(text(input, "text"), text(input, "indent"))));
    load("github", "agent-capped").check(|input| {
        json!(agent::capped(text(input, "text"), input["maxBytes"].as_u64().unwrap() as usize))
    });
}
