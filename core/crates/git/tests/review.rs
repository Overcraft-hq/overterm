//! A review's pieces against what Swift answered (`Tests/Answers/git`,
//! `ReviewAnswerTests`): the patch cut into files, rows side by side, the
//! file list, its filter, and what changed inside an edited line.

use overterm_answers::{load, text};
use overterm_git::diff::{self, Line};
use overterm_git::highlight;
use overterm_git::review::{self, FileFilter, ListRow, Source};
use overterm_git::status::{ChangedFile, Kind};
use serde_json::{Map, Value as Json, json};

fn file(file: &ChangedFile) -> Json {
    json!({
        "path": file.path,
        "original": file.original,
        "kind": file.kind.name(),
        "staged": file.staged,
        "unstaged": file.unstaged,
        "added": file.added,
        "removed": file.removed,
        "unmerged": file.unmerged,
    })
}

fn line(line: &Line) -> Json {
    json!({"id": line.id, "kind": line.kind.name(), "text": line.text, "old": line.old, "new": line.new})
}

fn parsed(input: &Json) -> Vec<Line> {
    diff::parse(text(input, "diff"), 20_000).0
}

fn changed(path: &str, original: Option<&str>) -> ChangedFile {
    ChangedFile {
        path: path.to_owned(),
        original: original.map(str::to_owned),
        kind: Kind::Modified,
        staged: false,
        unstaged: false,
        added: None,
        removed: None,
        unmerged: None,
    }
}

#[test]
fn titles() {
    load("git", "review-title").check(|input| {
        let field = |key: &str| text(input, key).to_owned();
        let source = match text(input, "kind") {
            "branch" => Source::Branch {
                merge_base: field("mergeBase"),
                base: field("base"),
                branch: field("branch"),
            },
            "uncommitted" => {
                Source::Uncommitted { branch: input["branch"].as_str().map(str::to_owned) }
            }
            "range" => Source::Range { base: field("base"), head: field("head") },
            "commits" => Source::Commits { from: field("from"), to: field("to") },
            "pullRequest" => Source::PullRequest(input["number"].as_i64().expect("a number")),
            "paths" => Source::Paths {
                base: field("base"),
                head: field("head"),
                paths: input["paths"]
                    .as_array()
                    .expect("paths")
                    .iter()
                    .map(|it| it.as_str().expect("a path").to_owned())
                    .collect(),
            },
            other => panic!("no source {other}"),
        };
        json!({"title": source.title(), "subtitle": source.subtitle()})
    });
}

#[test]
fn patch() {
    let answers = load("git", "review-patch");
    answers.check(|input| {
        let files: Vec<Json> = review::split_patch(text(input, "diff"))
            .iter()
            .map(|it| json!({"file": file(&it.file), "patch": it.patch}))
            .collect();
        json!(files)
    });
    answers.survives("diff", 256, review::split_patch);
    load("git", "review-unquote").check(|input| json!(review::unquote(text(input, "name"))));
}

#[test]
fn rows() {
    load("git", "review-split-rows").check(|input| {
        let rows: Vec<Json> = review::split_rows(&parsed(input))
            .iter()
            .map(|row| {
                json!({
                    "id": row.id,
                    "left": row.left.as_ref().map(line),
                    "right": row.right.as_ref().map(line),
                    "full": row.full.as_ref().map(line),
                })
            })
            .collect();
        json!(rows)
    });
}

#[test]
fn files() {
    load("git", "review-files").check(|input| {
        let paths: Vec<ChangedFile> = input["paths"]
            .as_array()
            .expect("paths")
            .iter()
            .map(|it| changed(it.as_str().expect("a path"), None))
            .collect();
        let ordered = review::ordered(&paths);
        let rows: Vec<Json> = review::list_rows(&ordered)
            .iter()
            .map(|row| match row {
                ListRow::Folder(name) => json!({"folder": name}),
                ListRow::File { file, indented } => json!({"file": file.path, "indented": indented}),
            })
            .collect();
        json!({"ordered": ordered.iter().map(|it| it.path.as_str()).collect::<Vec<_>>(), "rows": rows})
    });
    load("git", "review-file-filter").check(|input| {
        let files: Vec<ChangedFile> = input["files"]
            .as_array()
            .expect("files")
            .iter()
            .map(|it| changed(text(it, "path"), it["original"].as_str()))
            .collect();
        let viewed: Vec<&str> =
            input["viewed"].as_array().expect("viewed").iter().map(|it| it.as_str().expect("a path")).collect();
        let filter = FileFilter::new(text(input, "query"));
        let kept = filter.files(&files, &viewed);
        json!({"empty": filter.is_empty(), "files": kept.iter().map(|it| it.path.as_str()).collect::<Vec<_>>()})
    });
}

#[test]
fn changed_inside_a_line() {
    load("git", "diff-changed").check(|input| {
        match highlight::changed_ranges(text(input, "old"), text(input, "new")) {
            Some((old, new)) => json!({"old": [old.0, old.1], "new": [new.0, new.1]}),
            None => Json::Null,
        }
    });
    load("git", "diff-styles").check(|input| {
        let lines = parsed(input);
        let changed: Map<String, Json> = highlight::changed(&lines)
            .into_iter()
            .map(|(id, range)| (id.to_string(), json!([range.0, range.1])))
            .collect();
        let pairs: Vec<Json> = highlight::pairs(&lines)
            .into_iter()
            .map(|(a, b)| json!([lines[a].id, lines[b].id]))
            .collect();
        json!({"changed": changed, "pairs": pairs})
    });
}
