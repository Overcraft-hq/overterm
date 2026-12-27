//! The pull request inbox against what Swift answered (`Tests/Answers/github`,
//! `GitHubInboxAnswerTests`), and its answer given garbled.

use std::collections::BTreeMap;

use overterm_answers::{load, text, texts};
use overterm_github::inbox::{self, InboxError, Row, Scope, Seen};
use serde_json::{Value as Json, json};

fn row(row: &Row, seen: &Seen) -> Json {
    json!({
        "id": row.id, "repository": row.repository, "number": row.number, "title": row.title, "author": row.author,
        "url": row.url, "isDraft": row.is_draft, "updatedAt": row.updated_at,
        "reviewDecision": row.review_decision.map(|it| it.raw()), "ci": row.ci.name(),
        "mergeable": row.mergeable.map(|it| it.raw()), "mergeState": row.merge_state, "branch": row.branch,
        "crossRepository": row.cross_repository, "reasons": row.reasons.iter().map(|it| it.name()).collect::<Vec<_>>(),
        "section": row.section().name(), "why": row.why(), "reviewSaid": row.review_said(),
        "mergeableSaid": row.mergeable_said(), "standing": row.standing(), "isBlocked": row.is_blocked(),
        "said": row.said(true), "saidRead": row.said(false), "unread": seen.is_unread(row),
    })
}

#[test]
fn scope() {
    load("github", "inbox-scope").check(|input| {
        let scope = Scope::from(text(input, "setting"), &texts(input, "organizations"), &texts(input, "checkouts"));
        json!({
            "qualifiers": scope.qualifiers(), "said": scope.said(), "nothingToAsk": scope.nothing_to_ask(),
            "arguments": inbox::arguments(&scope),
        })
    });
    load("github", "inbox-names").check(|input| {
        let name = text(input, "name");
        json!({"isOwner": inbox::is_owner(name), "isRepository": inbox::is_repository(name)})
    });
}

fn answer_seen() -> Seen {
    let seen: BTreeMap<String, String> = [
        ("PR_1", "2026-09-20T10:00:00Z"),
        ("PR_3", "2026-09-21T09:00:00Z"),
        ("PR_5", "not a date"),
        ("PR_6", "garbage"),
    ]
    .into_iter()
    .map(|(id, updated)| (id.to_owned(), updated.to_owned()))
    .collect();
    Seen { seen }
}

#[test]
fn answer() {
    let seen = answer_seen();
    let answers = load("github", "inbox");
    answers.check(|input| match inbox::parse(text(input, "output").as_bytes()) {
        Ok(answer) => json!({
            "viewer": answer.viewer, "truncated": answer.truncated.iter().map(|it| it.name()).collect::<Vec<_>>(),
            "rows": answer.rows.iter().map(|it| row(it, &seen)).collect::<Vec<_>>(),
        }),
        Err(InboxError::GraphQl(message)) => json!({"error": message}),
        Err(InboxError::Decode(_)) => Json::Null,
    });
    answers.survives("output", 64, |output| inbox::parse(output.as_bytes()));
}

#[test]
fn seen() {
    let first = load("github", "inbox").cases()[0].input["output"].as_str().unwrap().to_owned();
    let rows = inbox::parse(first.as_bytes()).unwrap().rows;
    load("github", "inbox-seen").check(|input| {
        let file = text(input, "file");
        if file == "looked" {
            let mut seen = Seen { seen: BTreeMap::from([("PR_9".to_owned(), "2026-01-01T00:00:00Z".to_owned())]) };
            seen.look_at(&rows[..2]);
            return json!({
                "seen": seen.seen, "unread": rows.iter().map(|it| seen.is_unread(it)).collect::<Vec<_>>(), "encoded": seen.encoded(),
            });
        }
        let decoded = Seen::decoded((!file.is_empty()).then_some(file.as_bytes()));
        json!({"seen": decoded.seen, "unread": rows.iter().map(|it| decoded.is_unread(it)).collect::<Vec<_>>()})
    });
}
