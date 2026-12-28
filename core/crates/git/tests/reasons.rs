//! By Reason and the Draft against what Swift answered (`Tests/Answers/git`,
//! `GitReasonsAnswerTests`).

use std::collections::BTreeMap;

use overterm_answers::{load, text};
use overterm_git::reasons::{self, Edit, FileChanges, Hunk, Reason, RecentCommit};
use serde_json::{Value as Json, json};

fn strings(value: &Json) -> Vec<String> {
    value.as_array().map_or_else(Vec::new, |it| {
        it.iter().map(|s| s.as_str().expect("a string").to_owned()).collect()
    })
}

fn edit(item: &Json) -> Edit {
    let hunks = item["hunks"].as_array().map_or_else(Vec::new, |it| {
        it.iter()
            .map(|h| {
                let n = |at: usize| h[at].as_i64().expect("a number");
                Hunk { old_start: n(0), old_lines: n(1), new_start: n(2), new_lines: n(3) }
            })
            .collect()
    });
    Edit {
        reason: item["reason"].as_str().map(|text| Reason {
            text: text.to_owned(),
            agent: item["agent"].as_str().unwrap_or("claude").to_owned(),
        }),
        time: item["time"].as_f64(),
        hunks,
    }
}

fn edits(value: &Json) -> BTreeMap<String, Vec<Edit>> {
    value
        .as_object()
        .map(|it| {
            it.iter()
                .map(|(path, list)| {
                    (path.clone(), list.as_array().expect("edits").iter().map(edit).collect())
                })
                .collect()
        })
        .unwrap_or_default()
}

fn recent(value: &Json) -> Vec<RecentCommit> {
    value
        .as_array()
        .expect("recent")
        .iter()
        .map(|it| RecentCommit {
            subject: text(it, "subject").to_owned(),
            files: strings(&it["files"]),
        })
        .collect()
}

fn range(range: (i64, i64)) -> Json {
    json!([range.0, range.1])
}

#[test]
fn by_reason() {
    let answers = load("git", "reasons-files");
    answers.check(|input| {
        let files: Vec<Json> = reasons::files(text(input, "diff"), &strings(&input["paths"]))
            .iter()
            .map(|it| json!({"path": it.path, "header": it.header, "hunks": it.hunks, "untracked": it.untracked}))
            .collect();
        json!(files)
    });
    answers.survives("diff", 128, |diff| {
        reasons::files(diff, &["a b.txt".to_owned(), "c.txt".to_owned()])
    });
    load("git", "reasons-new-lines")
        .check(|input| reasons::new_lines(text(input, "hunk")).map_or(Json::Null, range));
    load("git", "reasons-current-lines").check(|input| {
        let list: Vec<Edit> = input.as_array().expect("edits").iter().map(edit).collect();
        json!(
            reasons::current_lines(&list)
                .iter()
                .map(|it| it.iter().map(|r| range(*r)).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        )
    });
    load("git", "reasons-groups").check(|input| {
        let files: Vec<FileChanges> = input["files"]
            .as_array()
            .expect("files")
            .iter()
            .map(|it| FileChanges {
                path: text(it, "path").to_owned(),
                header: it["header"].as_str().unwrap_or("").to_owned(),
                hunks: strings(&it["hunks"]),
                untracked: it["untracked"].as_bool().unwrap_or(false),
            })
            .collect();
        let groups = reasons::groups(&files, &edits(&input["edits"]));
        let answer: Vec<Json> = groups
            .iter()
            .map(|group| {
                let (patch, untracked) = reasons::patch(group, &files);
                let items: Vec<Json> = group
                    .items
                    .iter()
                    .map(|it| json!({"id": it.id(), "label": it.label(), "hunk": it.hunk, "lines": it.lines.map(range)}))
                    .collect();
                json!({
                    "id": group.id(),
                    "reason": group.reason.as_ref().map(|it| json!({"text": it.text, "agent": it.agent})),
                    "time": group.time.map(|it| it as i64),
                    "summary": group.summary(),
                    "message": group.message(),
                    "items": items,
                    "patch": patch,
                    "untracked": untracked,
                })
            })
            .collect();
        json!(answer)
    });
    load("git", "reasons-message").check(|input| json!(reasons::message(text(input, "reason"))));
}

#[test]
fn draft() {
    let answers = load("git", "draft-log");
    answers.check(|input| {
        let commits: Vec<Json> = reasons::parse_log(text(input, "text"))
            .iter()
            .map(|it| json!({"subject": it.subject, "files": it.files}))
            .collect();
        json!(commits)
    });
    answers.survives("text", 128, reasons::parse_log);
    load("git", "draft-log-arguments").check(|_| json!(reasons::log_arguments()));
    load("git", "draft-area").check(|input| json!(reasons::area_of(text(input, "subject"))));
    load("git", "draft-style").check(|input| {
        let style = reasons::style(&strings(&input["subjects"]));
        json!({"areaPrefixed": style.area_prefixed, "lowercase": style.lowercase, "period": style.period})
    });
    load("git", "draft-area-for").check(|input| {
        json!(reasons::area_for(&strings(&input["paths"]), &recent(&input["recent"])))
    });
    load("git", "draft").check(|input| {
        json!(reasons::draft(
            &strings(&input["files"]),
            &edits(&input["reasons"]),
            &recent(&input["recent"])
        ))
    });
    load("git", "draft-cased").check(|input| {
        let text = text(input, "text");
        json!({"lower": reasons::cased(text, true), "upper": reasons::cased(text, false)})
    });
}
