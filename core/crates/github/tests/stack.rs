//! Stacked branches and what stands beside them, against what Swift
//! answered (`Tests/Answers/github`, `GitStackAnswerTests`).

use std::collections::{BTreeMap, HashSet};

use overterm_answers::{load, text, texts};
use overterm_git::refs;
use overterm_github::merged::{self, Reason};
use overterm_github::pull_request::Summary;
use overterm_github::stack::{
    self, BranchStack, RestackCheckout, RestackOutcome, RestackQuestion, RestackRefusal,
    RestackStep,
};
use serde_json::{Map, Value as Json, json};

fn by_branch(output: &str) -> BTreeMap<String, Summary> {
    Summary::by_branch(&Summary::parse_list(output.as_bytes()).unwrap())
}

fn stack_json(stack: &BranchStack) -> Json {
    json!({
        "trunk": stack.trunk, "bottom": stack.bottom(), "needsRestack": stack.needs_restack(),
        "rows": stack.rows.iter().map(|row| json!({
            "branch": row.branch, "parent": row.parent.name, "source": row.parent.source.name(), "onto": row.onto,
            "depth": row.depth, "pullRequest": row.pull_request.as_ref().map(|it| it.number), "needsRestack": row.needs_restack,
            "retarget": row.retarget, "parentMerged": row.parent_merged(),
        })).collect::<Vec<_>>(),
    })
}

struct Setup {
    locals: Vec<String>,
    pull_requests: BTreeMap<String, Summary>,
    config: String,
    ancestry: BTreeMap<String, String>,
}

fn setup() -> Setup {
    let input = load("github", "stack-parents").cases()[0].input.clone();
    Setup {
        locals: texts(&input, "locals"),
        pull_requests: by_branch(text(&input, "pullRequests")),
        config: text(&input, "config").to_owned(),
        ancestry: input["ancestry"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
            .collect(),
    }
}

fn set(names: Vec<String>) -> HashSet<String> {
    names.into_iter().collect()
}

#[test]
fn parents_and_stacks() {
    let answers = load("github", "stack-config");
    answers.check(|input| {
        let parents: Map<String, Json> = stack::parse_config(text(input, "output"))
            .into_iter()
            .map(|(name, it)| {
                (
                    name,
                    json!({"name": it.name, "source": it.source.name(), "said": it.source.said()}),
                )
            })
            .collect();
        Json::Object(parents)
    });
    answers.survives("output", 64, stack::parse_config);
    load("github", "stack-ancestry").check(|input| {
        let branch = text(input, "branch");
        json!({
            "parent": stack::ancestry_parent(branch, text(input, "log"), &set(texts(input, "locals"))),
            "arguments": stack::ancestry_arguments(branch, "refs/remotes/origin/main"),
        })
    });
    let setup = setup();
    let config = stack::parse_config(&setup.config);
    let parents =
        stack::parents(&setup.locals, "main", &setup.pull_requests, &config, &setup.ancestry);
    load("github", "stack-parents").check(|_| {
        let all: Map<String, Json> = parents
            .iter()
            .map(|(name, it)| (name.clone(), json!({"name": it.name, "source": it.source.name()})))
            .collect();
        Json::Object(all)
    });
    load("github", "stacks").check(|input| {
        let stacks = stack::stacks(&setup.locals, "main", &parents, &setup.pull_requests, &set(texts(input, "restack")));
        json!({
            "stacks": stacks.iter().map(stack_json).collect::<Vec<_>>(),
            "candidates": stack::restack_candidates(&stacks).into_iter().map(|(a, b)| vec![a, b]).collect::<Vec<_>>(),
            "onto": setup.locals.iter().map(|it| stack::onto(it, &parents, "main", &setup.pull_requests)).collect::<Vec<_>>(),
            "text": stack::stack_text(&stacks, Some("feat/mid")),
            "offers": stack::retarget_offers(&stacks).iter().map(|it| json!({"arguments": it.arguments(), "title": it.title(), "detail": it.detail()})).collect::<Vec<_>>(),
        })
    });
    load("github", "stack-text-empty").check(|_| json!(stack::stack_text(&[], None)));
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
}

#[test]
fn restack() {
    let setup = setup();
    let config = stack::parse_config(&setup.config);
    let ancestry = map(&[("hist/b", "hist/a"), ("hist/a", "main")]);
    let parents = stack::parents(&setup.locals, "main", &setup.pull_requests, &config, &ancestry);
    let stacks = stack::stacks(
        &setup.locals,
        "main",
        &parents,
        &setup.pull_requests,
        &set(vec!["feat/mid".to_owned(), "hist/b".to_owned()]),
    );
    let tips = map(&[
        ("feat/mid", "mmmm"),
        ("feat/top", "tttt"),
        ("hist/b", "bbbb"),
        ("cfg/child", "cccc"),
    ]);
    let old_bases =
        map(&[("feat/mid", "0123456789abcdef0123"), ("feat/top", "mmmm0"), ("hist/b", "aaaa")]);
    let checkout = |branch: &str, path: &str| RestackCheckout {
        branch: branch.to_owned(),
        path: path.to_owned(),
        ..RestackCheckout::default()
    };
    let checkouts = vec![
        RestackCheckout {
            dirty: true,
            in_progress: Some("Rebase".to_owned()),
            busy: vec!["Claude Code".to_owned()],
            ..checkout("feat/top", "/repo/acme/top")
        },
        RestackCheckout {
            busy: vec!["Claude Code".to_owned(), "make test".to_owned()],
            ..checkout("feat/mid", "/repo/acme/mid")
        },
        checkout("hist/b", "/repo/b"),
    ];
    load("github", "restack-plan").check(|input| {
        let stack = stacks.iter().find(|it| it.bottom() == text(input, "bottom")).unwrap();
        let steps = stack::restack_steps(stack, "refs/remotes/origin/main", &tips, &old_bases);
        let pushed: Vec<String> = steps.iter().take(1).map(|it| it.branch.clone()).collect();
        let question = RestackQuestion::make(stack, &steps, &pushed, Some("A note."));
        let quiet = RestackQuestion::make(stack, &steps, &[], None);
        json!({
            "branches": stack::restack_branches(stack),
            "steps": steps.iter().map(|it| json!({"branch": it.branch, "onto": it.onto, "ontoRef": it.onto_ref, "oldBase": it.old_base, "tip": it.tip, "command": it.command()})).collect::<Vec<_>>(),
            "refusals": RestackRefusal::check(&steps, &checkouts).iter().map(|it| it.sentence(None)).collect::<Vec<_>>(),
            "question": [question.title, question.detail, question.typed_name.unwrap_or_default()],
            "quiet": [quiet.title, quiet.detail, quiet.typed_name.unwrap_or_default()],
        })
    });
    load("github", "restack-refusal-none").check(|_| {
        json!(
            RestackRefusal::check(&[], &[]).iter().map(|it| it.sentence(None)).collect::<Vec<_>>()
        )
    });
    let step = RestackStep {
        branch: "feat/top".to_owned(),
        onto: "feat/mid".to_owned(),
        onto_ref: "refs/heads/feat/mid".to_owned(),
        old_base: "abcdef0123456789".to_owned(),
        tip: "t".to_owned(),
    };
    load("github", "restack-outcome").check(|input| {
        let outcome = match text(input, "case") {
            "one" => RestackOutcome::Done(map(&[("feat/top", "x")])),
            "two" => RestackOutcome::Done(map(&[("feat/top", "x"), ("feat/mid", "y")])),
            "conflict" => RestackOutcome::Conflict {
                branch: "feat/top".to_owned(),
                onto: "feat/mid".to_owned(),
                files: (1..=14).map(|it| format!("f{it}.swift")).collect(),
                steps: vec![step.clone(), step.clone()],
            },
            "conflict-few" => RestackOutcome::Conflict {
                branch: "feat/top".to_owned(),
                onto: "feat/mid".to_owned(),
                files: vec!["a.swift".to_owned()],
                steps: vec![step.clone()],
            },
            "failed" => RestackOutcome::Failed {
                branch: Some("feat/top".to_owned()),
                message: "fatal: bad".to_owned(),
            },
            _ => RestackOutcome::Failed { branch: None, message: "No scratch.".to_owned() },
        };
        json!({"title": outcome.title(), "detail": outcome.detail()})
    });
}

const BRANCHES: &str = "refs/heads/feat/base\0b\0origin/feat/base\0[gone]\x001700000000\0B\nrefs/heads/feat/mid\0m\0origin/feat/mid\0\x001700000000\0M\nrefs/heads/feat/top\0t\0fork/feat/top-renamed\0[ahead 1]\x001700000000\0T\nrefs/heads/hist/a\0a\0\0\x001700000000\0A\nrefs/heads/hist/b\0bb\0nowhere/hist/b\0\x001700000000\0B\n";

#[test]
fn push_stack() {
    let setup = setup();
    let ancestry = map(&[("hist/b", "hist/a"), ("hist/a", "main"), ("feat/base", "main")]);
    let parents =
        stack::parents(&setup.locals, "main", &setup.pull_requests, &BTreeMap::new(), &ancestry);
    let stacks = stack::stacks(&setup.locals, "main", &parents, &BTreeMap::new(), &HashSet::new());
    let branches = refs::branches(BRANCHES);
    let remotes = vec!["origin".to_owned(), "fork".to_owned()];
    load("github", "stack-push").check(|input| {
        let stack = stacks.iter().find(|it| it.bottom() == text(input, "bottom")).unwrap();
        let (pushes, skipped) = stack::push_plan(stack, &branches, &remotes, input["remote"].as_str());
        json!({
            "pushes": pushes.iter().map(|it| json!({"branch": it.branch, "arguments": it.arguments, "forced": it.forced})).collect::<Vec<_>>(),
            "skipped": skipped, "detail": stack::push_detail(&pushes, &skipped),
        })
    });
}

fn said(reasons: BTreeMap<String, Reason>) -> Json {
    json!(reasons.into_iter().map(|(name, it)| (name, it.said())).collect::<BTreeMap<_, _>>())
}

#[test]
fn merged_worktrees() {
    load("github", "merged-refs").check(|input| {
        json!(merged::parse_refs(text(input, "output")).iter().map(|it| json!({"name": it.name, "hasUpstream": it.has_upstream, "upstreamGone": it.upstream_gone})).collect::<Vec<_>>())
    });
    load("github", "merged-worktrees").check(|input| {
        said(merged::merged(
            &merged::parse_refs(text(input, "output")),
            &set(texts(input, "reachable")),
            &set(texts(input, "pushed")),
            "origin/main",
            &set(texts(input, "protected")),
        ))
    });
    load("github", "merged-by-pull-request").check(|input| {
        let tips: BTreeMap<String, String> = input["tips"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
            .collect();
        said(merged::merged_by_pull_request(
            &by_branch(text(input, "pullRequests")),
            &texts(input, "branches"),
            &tips,
        ))
    });
}
