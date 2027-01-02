//! Every reader against what Swift answered (`Tests/Answers/github`,
//! `GitHubAnswerTests`), and every reader given gh's answers garbled.

use overterm_answers::{load, text};
use overterm_github::ci::{self, Change, Failure};
use overterm_github::program::message;
use overterm_github::pull_request::{
    Check, CheckState, CheckSummary, ConversationKind, Detail, ReviewSide, ReviewThread, Summary,
    rollup_check,
};
use serde_json::{Value as Json, json};

fn check(check: &Check) -> Json {
    json!({"name": check.name, "state": check.state.name(), "url": check.url, "workflow": check.workflow})
}

fn checks(checks: &CheckSummary) -> Json {
    json!({
        "passed": checks.passed, "failed": checks.failed, "pending": checks.pending, "total": checks.total(),
        "failing": checks.failing.iter().map(check).collect::<Vec<_>>(), "overall": checks.overall().name(),
    })
}

fn summary(pr: &Summary) -> Json {
    json!({
        "number": pr.number, "title": pr.title, "branch": pr.branch, "state": pr.state.name(), "url": pr.url,
        "checks": checks(&pr.checks), "headOid": pr.head_oid, "author": pr.author,
        "reviewDecision": pr.review_decision.map(|it| it.raw()), "mergeable": pr.mergeable.map(|it| it.raw()),
        "reviewRequested": pr.review_requested, "crossRepository": pr.cross_repository, "base": pr.base,
    })
}

fn list(output: &str) -> Vec<Summary> {
    Summary::parse_list(output.as_bytes()).unwrap_or_default()
}

#[test]
fn pull_request_list() {
    let answers = load("github", "pull-request-list");
    answers.check(|input| {
        Summary::parse_list(text(input, "output").as_bytes())
            .map_or(Json::Null, |it| json!(it.iter().map(summary).collect::<Vec<_>>()))
    });
    answers.survives("output", 64, |output| Summary::parse_list(output.as_bytes()));
}

#[test]
fn lists() {
    load("github", "by-branch").check(|input| {
        let by = Summary::by_branch(&list(text(input, "output")));
        json!(
            by.into_iter()
                .map(|(branch, pr)| (branch, json!(pr.number)))
                .collect::<serde_json::Map<_, _>>()
        )
    });
    load("github", "grouped").check(|input| {
        let groups = Summary::grouped(&list(text(input, "output")), input["me"].as_str());
        json!(
            groups
                .iter()
                .map(|(title, prs)| json!({"title": title, "numbers": prs.iter().map(|it| it.number).collect::<Vec<_>>()}))
                .collect::<Vec<_>>()
        )
    });
    load("github", "merged").check(|input| {
        let merged = Summary::merged(&list(text(input, "first")), &list(text(input, "second")));
        json!(
            merged
                .iter()
                .map(|it| json!({"number": it.number, "title": it.title}))
                .collect::<Vec<_>>()
        )
    });
    let first =
        load("github", "pull-request-list").cases()[0].input["output"].as_str().unwrap().to_owned();
    load("github", "asks").check(|input| {
        json!(list(&first).first().is_some_and(|it| it.asks(input["login"].as_str())))
    });
}

#[test]
fn rollup_items() {
    let answers = load("github", "rollup-item");
    answers.check(|input| {
        serde_json::from_str::<Json>(text(input, "output"))
            .ok()
            .and_then(|value| rollup_check(&value).ok())
            .map_or(Json::Null, |it| check(&it))
    });
}

#[test]
fn actions_job() {
    load("github", "actions-job").check(|input| {
        let url = text(input, "url");
        let check = Check {
            name: "c".to_owned(),
            state: CheckState::Failure,
            url: (!url.is_empty()).then(|| url.to_owned()),
            workflow: None,
        };
        check.actions_job().map_or(Json::Null, |(run, job)| json!({"run": run, "job": job}))
    });
}

#[test]
fn detail() {
    let answers = load("github", "detail");
    answers.check(|input| {
        let Ok(detail) = Detail::parse(text(input, "output").as_bytes()) else {
            return Json::Null;
        };
        let conversation: Vec<Json> = detail
            .conversation
            .iter()
            .map(|item| {
                let review = match &item.kind {
                    ConversationKind::Comment => None,
                    ConversationKind::Review(state) => Some(state),
                };
                json!({"id": item.id, "author": item.author, "body": item.body, "date": item.date, "review": review, "url": item.url})
            })
            .collect();
        json!({
            "summary": summary(&detail.summary), "body": detail.body, "author": detail.author, "base": detail.base,
            "additions": detail.additions, "deletions": detail.deletions, "changedFiles": detail.changed_files,
            "checks": detail.checks.iter().map(check).collect::<Vec<_>>(), "conversation": conversation,
            "crossRepository": detail.cross_repository,
        })
    });
    answers.survives("output", 64, |output| Detail::parse(output.as_bytes()));
}

#[test]
fn review_threads() {
    let answers = load("github", "review-threads");
    answers.check(|input| {
        let Ok(threads) = ReviewThread::parse(text(input, "output").as_bytes()) else {
            return Json::Null;
        };
        json!(
            threads
                .iter()
                .map(|thread| json!({
                    "id": thread.id, "path": thread.path, "line": thread.line, "context": thread.context, "url": thread.url,
                    "side": if thread.side == ReviewSide::Left { "left" } else { "right" },
                    "comments": thread.comments.iter().map(|it| json!({"id": it.id, "author": it.author, "body": it.body, "date": it.date})).collect::<Vec<_>>(),
                }))
                .collect::<Vec<_>>()
        )
    });
    answers.survives("output", 64, |output| ReviewThread::parse(output.as_bytes()));
}

fn failure_json(failure: &Failure) -> Json {
    json!({
        "number": failure.number, "title": failure.title, "branch": failure.branch, "head": failure.head,
        "failing": failure.failing.iter().map(|it| it.name.clone()).collect::<Vec<_>>(),
        "rerunning": failure.rerunning, "note": failure.note(),
    })
}

#[test]
fn ci_change() {
    load("github", "ci-change").check(|input| {
        let pr = |key: &str| {
            input[key].as_str().and_then(|it| list(&format!("[{it}]")).into_iter().next())
        };
        let standing = input["standing"].as_object().map(|it| Failure {
            number: it["number"].as_i64().unwrap(),
            title: it["title"].as_str().unwrap().to_owned(),
            branch: it["branch"].as_str().unwrap().to_owned(),
            head: it["head"].as_str().map(str::to_owned),
            failing: it["failing"]
                .as_array()
                .unwrap()
                .iter()
                .map(|name| Check {
                    name: name.as_str().unwrap().to_owned(),
                    state: CheckState::Failure,
                    url: None,
                    workflow: None,
                })
                .collect(),
            rerunning: it["rerunning"].as_bool().unwrap(),
        });
        match Failure::change(pr("previous").as_ref(), pr("now").as_ref(), standing.as_ref()) {
            Change::None => json!("none"),
            Change::Recovered => json!("recovered"),
            Change::Failed(it) => json!({"failed": failure_json(&it)}),
            Change::Rerunning(it) => json!({"rerunning": failure_json(&it)}),
        }
    });
}

#[test]
fn ci_log() {
    let answers = load("github", "ci-log");
    answers.check(|input| {
        let most = |key: &str| input[key].as_u64().unwrap() as usize;
        json!(ci::log_tail(text(input, "raw"), most("maxLines"), most("maxBytes")))
    });
    answers.survives("raw", 64, |raw| ci::log_tail(raw, ci::LOG_LINES, 40));
    load("github", "ci-log-arguments").check(|input| {
        let run = input["run"].as_i64().unwrap();
        json!({"log": ci::log_arguments(run, input["job"].as_i64()), "workflowPath": ci::workflow_path_arguments(run)})
    });
}

#[test]
fn gh_message() {
    load("github", "gh-message").check(|input| json!(message(text(input, "stderr"))));
}
