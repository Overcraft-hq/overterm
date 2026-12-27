//! What is written on GitHub for the person and a body cut into blocks,
//! against what Swift answered (`Tests/Answers/github`, `GitWritesAnswerTests`).

use overterm_answers::{load, text};
use overterm_github::markdown::{self, Block};
use overterm_github::write::{self, MergeMethod, Write};
use serde_json::{Value as Json, json};

#[test]
fn pull_request_write() {
    let create = |title: &str, base: &str, head: &str, draft: bool| Write::Create {
        title: title.to_owned(),
        body: if title == "Fix login" { "Body".to_owned() } else { String::new() },
        base: base.to_owned(),
        head: head.to_owned(),
        draft,
    };
    load("github", "pull-request-write").check(|input| {
        let write = match text(input, "case") {
            "create" => create("Fix login", "main", "fix/login", false),
            "create-draft" => create("  ", "main", "fix/login", true),
            "create-no-base" => create("T", " ", "x", false),
            "create-same" => create("T", "x", "x", false),
            "ready" => Write::Ready { number: 12 },
            "approve" => Write::Approve { number: 12, body: String::new() },
            "approve-body" => Write::Approve { number: 12, body: "LGTM".to_owned() },
            "changes" => Write::RequestChanges { number: 12, body: "Rename it".to_owned() },
            "changes-empty" => Write::RequestChanges { number: 12, body: " \n".to_owned() },
            "merge" => Write::Merge { number: 12, method: MergeMethod::Squash, head: Some("abc".to_owned()) },
            "merge-any" => Write::Merge { number: 12, method: MergeMethod::Rebase, head: None },
            "merge-commit" => Write::Merge { number: 3, method: MergeMethod::Merge, head: None },
            _ => Write::RerunFailed { run: 777 },
        };
        let question = write.question("acme/shop");
        json!({
            "arguments": write.arguments(), "problem": write.problem(), "destroys": write.destroys(),
            "question": [question.title, question.scope, question.detail, question.button],
        })
    });
    load("github", "merge-methods")
        .check(|_| json!(MergeMethod::ALL.map(|it| [it.name(), it.title()])));
}

#[test]
fn draft() {
    load("github", "draft").check(|input| {
        let commits = write::commits(text(input, "log"));
        let (title, body) = write::fill(&commits, text(input, "branch"));
        json!({"commits": commits.iter().map(|it| [it.subject.clone(), it.body.clone()]).collect::<Vec<_>>(), "title": title, "body": body})
    });
    load("github", "draft-title").check(|input| json!(write::title(text(input, "branch"))));
    load("github", "draft-number").check(|input| json!(write::number(text(input, "output"))));
}

fn block(block: &Block) -> Json {
    match block {
        Block::Heading { level, text } => json!({"heading": text, "level": level}),
        Block::Paragraph(text) => json!({"paragraph": text}),
        Block::ListItem { depth, ordinal, checked, text } => {
            json!({"item": text, "depth": depth, "ordinal": ordinal, "checked": checked})
        }
        Block::Code { language, text } => json!({"code": text, "language": language}),
        Block::Quote(text) => json!({"quote": text}),
        Block::Rule => json!({"rule": true}),
        Block::Table(rows) => json!({"table": rows}),
    }
}

#[test]
fn markdown_blocks() {
    let answers = load("github", "markdown");
    answers.check(|input| {
        json!(markdown::parse(text(input, "text")).iter().map(block).collect::<Vec<_>>())
    });
    answers.survives("text", 64, markdown::parse);
}
