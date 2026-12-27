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

/// `.overterm/snippets.json` on disk, laid out as each case says: links
/// need a Unix, and so do the modes compared.
#[cfg(unix)]
mod on_disk {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;

    use overterm_answers::{load, text};
    use overterm_snippets::repo::{self, MAX_BYTES, Problem, Read, RepoSnippet, WriteError};
    use serde_json::{Value, json};

    fn lay(layout: &str, text: &str, root: &Path, outside: &Path) {
        let folder = root.join(".overterm");
        let file = folder.join("snippets.json");
        let max = usize::try_from(MAX_BYTES).expect("small");
        match layout {
            "none" => {}
            "folder" => fs::create_dir_all(&folder).expect("made"),
            "file" | "file-0600" | "large" | "exact" => {
                fs::create_dir_all(&folder).expect("made");
                let mut bytes = text.to_string();
                if layout == "large" {
                    bytes += &" ".repeat(max + 1 - text.len());
                }
                if layout == "exact" {
                    bytes += &" ".repeat(max - text.len());
                }
                fs::write(&file, bytes).expect("written");
                let mode = if layout == "file-0600" { 0o600 } else { 0o644 };
                fs::set_permissions(&file, fs::Permissions::from_mode(mode)).expect("set");
            }
            "folder-link" => {
                let elsewhere = outside.join("elsewhere");
                fs::create_dir_all(&elsewhere).expect("made");
                fs::write(elsewhere.join("snippets.json"), text).expect("written");
                symlink(&elsewhere, &folder).expect("linked");
            }
            "file-link" => {
                fs::create_dir_all(&folder).expect("made");
                let target = outside.join("theirs.json");
                fs::write(&target, text).expect("written");
                symlink(&target, &file).expect("linked");
            }
            "folder-is-file" => fs::write(&folder, text).expect("written"),
            "file-is-folder" => fs::create_dir_all(&file).expect("made"),
            other => panic!("no layout {other}"),
        }
    }

    fn problem(problem: &Problem) -> String {
        if problem.line.is_none() { problem.message.clone() } else { "the JSON parser's".into() }
    }

    fn laid(input: &Value) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let base = tempfile::tempdir().expect("a folder");
        let root = base.path().join("repo");
        let outside = base.path().join("outside");
        fs::create_dir_all(&root).expect("made");
        fs::create_dir_all(&outside).expect("made");
        lay(text(input, "layout"), text(input, "text"), &root, &outside);
        (base, root, outside)
    }

    #[test]
    fn read_without_following() {
        load("snippets", "repo-read").check(|input| {
            let (_base, root, _) = laid(input);
            match repo::read(&root) {
                Read::Missing => json!("missing"),
                Read::Contents(contents) => json!({ "contents": {
                    "snippets": contents.snippets.iter().map(|it| json!({
                        "name": it.name, "command": it.command, "description": it.description, "group": it.group,
                    })).collect::<Vec<_>>(),
                    "skipped": contents.skipped,
                }}),
                Read::Broken(it) => json!({ "broken": problem(&it) }),
                Read::Refused(why) => json!({ "refused": why }),
            }
        });
    }

    #[test]
    fn added_without_following() {
        load("snippets", "repo-add").check(|input| {
            let (_base, root, outside) = laid(input);
            let snippet =
                RepoSnippet::new("Lint", "swiftlint --strict", None, Some("Checks".into()));
            let result = match repo::add(&snippet, &root) {
                Ok(()) => "added".to_string(),
                Err(WriteError::Broken(it)) if it.line.is_some() => {
                    "broken: the JSON parser's".into()
                }
                Err(error) => error.sentence(),
            };
            let file = root.join(".overterm/snippets.json");
            let facts = fs::symlink_metadata(&file).ok().filter(fs::Metadata::is_file);
            let written = facts.as_ref().and_then(|_| fs::read_to_string(&file).ok());
            let mode = facts.map(|it| it.permissions().mode() & 0o777);
            let mut left: Vec<String> = fs::read_dir(root.join(".overterm"))
                .map(|it| it.flatten().map(|it| it.file_name().to_string_lossy().into_owned()).collect())
                .unwrap_or_default();
            left.sort();
            let theirs = fs::read_to_string(outside.join("theirs.json")).ok();
            json!({ "result": result, "file": written, "mode": mode, "left": left, "theirs": theirs })
        });
    }
}

fn map_of(value: &Value) -> std::collections::BTreeMap<String, String> {
    value
        .as_object()
        .expect("values")
        .iter()
        .map(|(name, it)| (name.clone(), it.as_str().expect("a value").to_string()))
        .collect()
}

#[test]
fn snippets_about_a_file() {
    use overterm_snippets::on_file;
    load("snippets", "file-placeholders").check(|input| {
        let command = input.as_str().expect("a command");
        json!({ "placeholders": on_file::placeholders(command), "aboutAFile": on_file::is_about_a_file(command) })
    });
    load("snippets", "file-values").check(|input| {
        json!(on_file::values(
            text(input, "file"),
            input["root"].as_str(),
            input["line"].as_i64(),
            input["selection"].as_str(),
        ))
    });
    load("snippets", "file-fill").check(|input| {
        let values = map_of(&input["values"]);
        let command = text(input, "command");
        json!({ "filled": on_file::fill(command, &values), "unfilled": on_file::unfilled(command, &values) })
    });
    load("snippets", "file-typed").check(|input| {
        json!(on_file::typed(text(input, "command"), text(input, "root"), input["cwd"].as_str()))
    });
}

#[test]
fn the_checkouts_entry_points() {
    use overterm_snippets::tasks::{self, RepoTask, Tool};
    load("snippets", "make-targets").check(|input| {
        json!(
            tasks::make_targets(text(input, "text"))
                .iter()
                .map(|it| json!({ "name": it.name, "comment": it.comment, "phony": it.phony }))
                .collect::<Vec<_>>()
        )
    });
    load("snippets", "package-scripts")
        .check(|input| json!(tasks::package_scripts(text(input, "text").as_bytes())));
    load("snippets", "package-runner").check(|input| {
        let files = input["files"]
            .as_array()
            .expect("files")
            .iter()
            .map(|it| it.as_str().expect("a name").to_string())
            .collect();
        json!(
            tasks::package_runner(&files, input["packageJSON"].as_str().map(str::as_bytes)).name()
        )
    });
    load("snippets", "just-recipes").check(|input| {
        json!(tasks::just_recipes(text(input, "text"))
            .iter()
            .map(|it| json!({ "name": it.name, "parameters": it.parameters, "comment": it.comment }))
            .collect::<Vec<_>>())
    });
    load("snippets", "make-targets").survives("text", 64, tasks::make_targets);
    load("snippets", "just-recipes").survives("text", 64, tasks::just_recipes);
    load("snippets", "package-scripts")
        .survives("text", 64, |it| tasks::package_scripts(it.as_bytes()));
    load("snippets", "task-command").check(|input| {
        let tool = Tool::from_name(text(input, "tool")).expect("a tool");
        let task = RepoTask::new(tool, text(input, "name"), None);
        json!({ "command": task.command(), "label": tool.label() })
    });
}

/// The entry points read from a folder of the test's own: links need a Unix.
#[cfg(unix)]
#[test]
fn the_entry_points_read_without_following() {
    use overterm_snippets::tasks;
    load("snippets", "tasks-read").check(|input| {
        let base = tempfile::tempdir().expect("a folder");
        let root = base.path().join("repo");
        let outside = base.path().join("outside");
        std::fs::create_dir_all(&root).expect("made");
        std::fs::create_dir_all(&outside).expect("made");
        for (name, text) in map_of(&input["files"]) {
            std::fs::write(root.join(name), text).expect("written");
        }
        for (name, text) in map_of(&input["links"]) {
            std::fs::write(outside.join(&name), text).expect("written");
            std::os::unix::fs::symlink(outside.join(&name), root.join(&name)).expect("linked");
        }
        if let Some(large) = input["large"].as_str() {
            let count = usize::try_from(tasks::MAX_BYTES).expect("small") / 3 + 10;
            std::fs::write(root.join(large), "x:\n".repeat(count)).expect("written");
        }
        json!(
            tasks::read(&root)
                .iter()
                .map(|it| json!([it.tool.name(), it.name, it.detail]))
                .collect::<Vec<_>>()
        )
    });
}
