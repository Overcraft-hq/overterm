//! Snippets as Swift's `Snippet`, `SnippetStore` and `RepoSnippetFile` answer
//! them (`Tests/Answers/snippets`).

use overterm_answers::{load, text};
use overterm_snippets::repo::{self, Problem, RepoSnippet, WriteError};
use overterm_snippets::{Snippet, Store, matching, moving};
use serde_json::{Value, json};

#[test]
fn placeholders_and_filling() {
    load("snippets", "placeholders").check(|input| {
        json!(Snippet::new("", "x", input.as_str().expect("a command")).placeholders())
    });
    load("snippets", "filled").check(|input| {
        let values: Vec<(String, String)> = input["values"]
            .as_object()
            .expect("values")
            .iter()
            .map(|(name, value)| (name.clone(), value.as_str().expect("a value").to_string()))
            .collect();
        json!(Snippet::new("", "x", text(input, "command")).filled(&values))
    });
}

fn snippets(input: &Value) -> Vec<Snippet> {
    input["snippets"]
        .as_array()
        .expect("snippets")
        .iter()
        .map(|it| {
            let parts: Vec<&str> = it
                .as_array()
                .expect("a snippet")
                .iter()
                .map(|it| it.as_str().expect("text"))
                .collect();
            Snippet::new(parts[0], parts[1], parts[2])
        })
        .collect()
}

fn names(snippets: &[Snippet]) -> Value {
    json!(snippets.iter().map(|it| it.name.clone()).collect::<Vec<_>>())
}

#[test]
fn the_filter_and_the_drag() {
    load("snippets", "matching")
        .check(|input| names(&matching(&snippets(input), text(input, "filter"))));
    load("snippets", "moving")
        .check(|input| names(&moving(text(input, "id"), text(input, "onto"), &snippets(input))));
    load("snippets", "delete-question").check(|input| {
        let parts: Vec<&str> = input.as_array().expect("a snippet").iter().map(|it| it.as_str().expect("text")).collect();
        let question = Snippet::new(parts[0], parts[1], parts[2]).delete_question();
        json!({ "title": question.title, "detail": question.detail, "button": question.button, "destroys": question.destroys })
    });
}

#[test]
fn the_file() {
    load("snippets", "file").check(|input| {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("snippets.json");
        std::fs::write(&file, input.as_str().expect("a file")).expect("written");
        let mut store = Store::open(&file);
        let read: Vec<Value> =
            store.snippets().iter().map(|it| json!([it.id, it.name, it.command])).collect();
        let after_open = std::fs::read_to_string(&file).ok();
        store.upsert(Snippet::new("00000000-0000-0000-0000-0000000000AD", "added", "echo added"));
        let written = std::fs::read_to_string(&file).expect("written");
        let aside = std::fs::read_dir(folder.path())
            .expect("listed")
            .filter(|it| {
                it.as_ref()
                    .is_ok_and(|it| it.file_name().to_string_lossy().contains(".unreadable-"))
            })
            .count();
        json!({ "read": read, "afterOpen": after_open, "written": written, "setAside": aside })
    });
}

fn repo_json(snippet: &RepoSnippet) -> Value {
    json!({ "name": snippet.name, "command": snippet.command, "description": snippet.description, "group": snippet.group })
}

fn repo_snippet(input: &Value) -> RepoSnippet {
    RepoSnippet::new(
        text(input, "name"),
        text(input, "command"),
        input["description"].as_str().map(str::to_string),
        input["group"].as_str().map(str::to_string),
    )
}

#[test]
fn a_repositorys_file() {
    let parsed = load("snippets", "repo-parse");
    parsed.check(|input| match repo::parse(input.as_str().expect("a file").as_bytes()) {
        Ok(contents) => json!({
            "snippets": contents.snippets.iter().map(repo_json).collect::<Vec<_>>(),
            "skipped": contents.skipped,
        }),
        Err(problem) => json!({ "problem": if problem.from_parser { "the JSON parser's".into() } else { problem.message } }),
    });
    load("snippets", "repo-grouped").check(|input| {
        let contents = repo::parse(input.as_str().expect("a file").as_bytes()).expect("read");
        json!(
            repo::grouped(&contents.snippets, |it| it.group.clone())
                .into_iter()
                .map(|(group, members)| json!({ "group": group, "names": members.iter().map(|it| it.name.clone()).collect::<Vec<_>>() }))
                .collect::<Vec<_>>()
        )
    });
    let adding = load("snippets", "repo-adding");
    adding
        .check(|input| json!(repo::adding(&repo_snippet(&input["snippet"]), text(input, "text"))));
    let made = RepoSnippet::new("Lint", "ls", None, None);
    adding.survives("text", 32, |text| repo::adding(&made, text));
    load("snippets", "repo-new-file").check(|input| {
        let snippets: Vec<RepoSnippet> =
            input.as_array().expect("snippets").iter().map(repo_snippet).collect();
        json!(repo::new_file(&snippets))
    });
    let lint = RepoSnippet::new(
        "Lint",
        "swiftlint --strict",
        Some("Before a push".into()),
        Some("Checks".into()),
    );
    load("snippets", "repo-question").check(|input| {
        let question = repo::question(
            &lint,
            "acme",
            input["fileExists"].as_bool().expect("fileExists"),
            input["moving"].as_bool().expect("moving"),
        );
        json!({ "title": question.title, "detail": question.detail, "button": question.button, "destroys": question.destroys })
    });
    load("snippets", "repo-sentence").check(|input| {
        let problem = |message: &str, line: Option<usize>, column: Option<usize>| Problem {
            message: message.into(),
            line,
            column,
            from_parser: false,
        };
        let error = match input.as_str().expect("a kind") {
            "broken" => WriteError::Broken(problem("Badly formed object.", Some(3), Some(19))),
            "broken-line" => WriteError::Broken(problem("Garbage.", Some(2), None)),
            "broken-none" => WriteError::Broken(problem("Odd.", None, None)),
            "refused" => WriteError::Refused(".overterm is a link or not a folder.".into()),
            "already" => WriteError::AlreadyThere,
            _ => WriteError::Failed("Permission denied".into()),
        };
        json!(error.sentence())
    });
    load("snippets", "repo-place").check(|input| {
        let offset = usize::try_from(input.as_u64().expect("an offset")).expect("an offset");
        let (line, column) = repo::place(offset, "ab\ncé\n\nxyz".as_bytes());
        json!([line, column])
    });
}
