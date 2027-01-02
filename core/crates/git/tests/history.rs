//! An earlier commit edited and the way back from the last move, against
//! what Swift answered (`Tests/Answers/git`, `GitWritesAnswerTests`).

use overterm_answers::{load, text};
use overterm_git::history::{self, HistoryEdit, Moving, Undo, UndoKind};
use overterm_git::log::{Commit, CommitRef, RefKind};
use serde_json::{Map, Value as Json, json};

fn commit(sha: &str, parents: &[&str], subject: &str, head: bool) -> Commit {
    Commit {
        sha: sha.to_owned(),
        short: sha.chars().take(7).collect(),
        parents: parents.iter().map(|it| (*it).to_owned()).collect(),
        author: String::new(),
        email: String::new(),
        date: 0,
        relative: String::new(),
        subject: subject.to_owned(),
        body: String::new(),
        refs: if head {
            vec![CommitRef { kind: RefKind::Branch, name: "main".to_owned(), head: true }]
        } else {
            Vec::new()
        },
    }
}

const A: &str = "aaaaaaaaaa";
const B: &str = "bbbbbbbbbb";
const C: &str = "cccccccccc";
const D: &str = "dddddddddd";

#[test]
fn history_edit() {
    let commits: Vec<String> = [A, B, C, D].map(str::to_owned).to_vec();
    load("git", "history-edit").check(|input| {
        let target = text(input, "commit");
        let edit = match text(input, "edit") {
            "reword" => HistoryEdit::Reword,
            "squash" => HistoryEdit::SquashIntoParent,
            "fixup" => HistoryEdit::Fixup { into: B.to_owned() },
            "drop" => HistoryEdit::Drop,
            _ => return json!(HistoryEdit::Drop.todo(target, &[A.to_owned()], None)),
        };
        let parent = if target == A {
            vec![]
        } else if target == C {
            vec![B]
        } else {
            vec![C]
        };
        let subject = format!("Do {}", &target[..1]);
        let it = commit(target, &parent, &subject, false);
        let rewritten = if target == D { 1 } else { 3 };
        let pushed = if target == C {
            2
        } else if target == A {
            1
        } else {
            0
        };
        let (title, detail) = edit.question(&it, "feat/x", rewritten, pushed);
        json!({
            "title": edit.title(&it), "oldest": edit.oldest(&it),
            "todo": edit.todo(target, &commits, Some("git commit --amend -F '/tmp/m'")),
            "todoNoAmend": edit.todo(target, &commits, None), "question": [title, detail],
        })
    });
    load("git", "history-edit-arguments").check(|input| {
        let base = input["base"].as_str();
        let environment: Map<String, Json> = history::environment("/tmp/it's todo")
            .into_iter()
            .map(|(k, v)| (k, json!(v)))
            .collect();
        json!({
            "range": history::range_arguments(base), "unpushed": history::unpushed_arguments(base),
            "rebase": history::rebase_arguments(base), "parent": history::parent_arguments(A),
            "message": history::message_arguments(A), "environment": environment,
            "amend": history::amend_command("/tmp/msg file"),
        })
    });
    let answers = load("git", "history-edit-linear");
    answers.check(|input| json!(history::linear(text(input, "output"))));
    answers.survives("output", 64, history::linear);
    load("git", "history-edit-squashed").check(|input| {
        json!(history::squashed_message(text(input, "parent"), text(input, "commit")))
    });
    load("git", "history-edit-branch-line").check(|input| {
        let commits = if text(input, "case") == "loaded" {
            vec![
                commit("x1", &["x0"], "Subject", false),
                commit("h3", &["h2", "s9"], "Subject", true),
                commit("h2", &["h1"], "Subject", false),
                commit("s9", &["h1"], "Subject", false),
                commit("h1", &["gone"], "Subject", false),
            ]
        } else {
            vec![commit("x", &[], "Subject", false)]
        };
        json!(history::branch_line(&commits).iter().map(|it| it.sha.clone()).collect::<Vec<_>>())
    });
}

#[test]
fn undo() {
    load("git", "undo").check(|input| {
        let name = text(input, "case");
        let (kind, what) = match name {
            "moved" => (UndoKind::Moved { branch: Some("main".to_owned()), from: "0123456789".to_owned(), to: "fedcba9876".to_owned() }, "Reset to fedcba9"),
            "detached" => (UndoKind::Moved { branch: None, from: "0123456789".to_owned(), to: "fedcba9876".to_owned() }, "Pull"),
            "branch" => (UndoKind::DeletedBranch { name: "feat/x".to_owned(), sha: "abc".to_owned() }, "Delete of feat/x"),
            _ => (UndoKind::DroppedStash { sha: "def".to_owned(), message: "On main: wip".to_owned() }, "Drop of stash"),
        };
        let undo = Undo { kind, what: what.to_owned() };
        let (title, detail) = undo.question(if name == "detached" { None } else { Some("main") });
        json!({
            "title": undo.title(), "arguments": undo.arguments(), "question": [title, detail],
            "applies": [
                undo.still_applies(Some("main"), Some("fedcba9876")), undo.still_applies(None, Some("fedcba9876")),
                undo.still_applies(Some("main"), Some("0123456789")),
            ],
        })
    });
    load("git", "undo-what").check(|input| {
        let short = "0123456".to_owned();
        let moving = match text(input, "command") {
            "pull" => Moving::Pull,
            "merge" => Moving::Merge("feat/x".to_owned()),
            "rebase" => Moving::Rebase("origin/main".to_owned()),
            "cherry" => Moving::CherryPick(short),
            "revert" => Moving::Revert(short),
            "reset" => Moving::Reset(short),
            "here" => Moving::ResetHere("fedcba9876543".to_owned()),
            "edit" => Moving::EditHistory(short),
            "continue" => Moving::Continue,
            _ => return Json::Null,
        };
        json!(moving.what())
    });
    let answers = load("git", "reflog");
    answers.check(|input| {
        let output = text(input, "output");
        if output == "arguments" {
            return json!([
                history::reflog_arguments(50),
                history::reflog_arguments(5),
                history::HEAD_ARGUMENTS
            ]);
        }
        json!(
            history::reflog(output)
                .iter()
                .map(|it| [&it.sha, &it.short, &it.selector, &it.subject, &it.relative])
                .collect::<Vec<_>>()
        )
    });
    answers.survives("output", 64, history::reflog);
}
