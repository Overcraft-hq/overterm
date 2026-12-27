//! What Overgit's sections read besides the log and refs, against what
//! Swift answered (`Tests/Answers/git`, `GitOvergitAnswerTests`).

use overterm_answers::{load, text, texts};
use overterm_git::blame::{self, LineBlame};
use overterm_git::branch_log;
use overterm_git::log::Commit;
use overterm_git::search::CommitSearch;
use overterm_git::show::{self, CommitDetail};
use overterm_git::state::{self, InProgress, ResetMode, Rewrite, Tracking};
use serde_json::{Map, Value as Json, json};

#[test]
fn commit_show() {
    load("git", "commit-show").check(|input| {
        let sha = text(input, "sha");
        json!({
            "header": show::header_arguments(sha), "files": show::files_arguments(sha),
            "numstat": show::numstat_arguments(sha),
            "diff": show::diff_arguments(sha, text(input, "path"), input["original"].as_str()),
        })
    });
    load("git", "commit-detail").check(|input| {
        let Some(detail) = CommitDetail::read(text(input, "header"), text(input, "files"), text(input, "numstat")) else {
            return Json::Null;
        };
        json!({
            "sha": detail.commit.sha, "added": detail.added(), "removed": detail.removed(),
            "files": detail.files.iter().map(|it| json!({"path": it.path, "added": it.added, "removed": it.removed})).collect::<Vec<_>>(),
        })
    });
}

#[test]
fn line_blame() {
    let answers = load("git", "line-blame");
    answers.check(|input| {
        blame::parse(text(input, "output")).map_or(Json::Null, |it| {
            json!({"sha": it.sha, "author": it.author, "date": it.date.map(|it| it as i64), "summary": it.summary, "isUncommitted": it.is_uncommitted()})
        })
    });
    answers.survives("output", 64, blame::parse);
    load("git", "blame-arguments").check(|input| {
        json!(blame::arguments(text(input, "file"), input["line"].as_i64().unwrap()))
    });
    load("git", "blame-said").check(|input| {
        let blame = LineBlame {
            sha: text(input, "sha").to_owned(),
            author: text(input, "author").to_owned(),
            date: input["date"].as_i64().map(|it| it as f64),
            summary: text(input, "summary").to_owned(),
        };
        json!(
            blame.said(
                input["now"].as_i64().unwrap() as f64,
                input["limit"].as_u64().unwrap() as usize
            )
        )
    });
    load("git", "ago").check(|input| {
        let now = 1_700_000_000.0;
        json!(blame::ago(now - input["seconds"].as_i64().unwrap() as f64, now))
    });
    load("git", "history-query").check(|input| json!(blame::history_query(text(input, "path"))));
}

#[test]
fn commit_search() {
    load("git", "commit-search").check(|input| {
        let search = CommitSearch::new(text(input, "query"));
        json!({
            "words": search.words, "author": search.author, "path": search.path, "code": search.code,
            "since": search.since, "ref": search.reference, "isEmpty": search.is_empty(),
            "possibleSHA": search.possible_sha(), "arguments": search.arguments(50, true), "head": search.arguments(0, false),
        })
    });
    let commit = Commit {
        sha: "deadbeef00112233445566778899aabbccddeeff".to_owned(),
        short: "deadbee".to_owned(),
        parents: Vec::new(),
        author: "Ayla Kaya".to_owned(),
        email: "ayla@example.com".to_owned(),
        date: 0,
        relative: String::new(),
        subject: "Fix the café login".to_owned(),
        body: "Résumé of the change.\nMore".to_owned(),
        refs: Vec::new(),
    };
    load("git", "commit-search-matches")
        .check(|input| json!(CommitSearch::new(text(input, "query")).matches(&commit)));
}

#[test]
fn branch_log() {
    let answers = load("git", "branch-log");
    answers.check(|input| {
        let commits = branch_log::parse(text(input, "output"));
        let by_file: Map<String, Json> = branch_log::by_file(&commits)
            .into_iter()
            .map(|(path, commits)| (path, json!(commits.iter().map(|it| it.sha.clone()).collect::<Vec<_>>())))
            .collect();
        json!({
            "commits": commits.iter().map(|it| json!({"sha": it.sha, "short": it.short, "date": it.date, "subject": it.subject, "body": it.body, "files": it.files})).collect::<Vec<_>>(),
            "byFile": by_file,
        })
    });
    answers.survives("output", 64, branch_log::parse);
    load("git", "branch-log-arguments").check(|input| {
        json!(branch_log::arguments(
            text(input, "since"),
            input["limit"].as_u64().unwrap() as usize
        ))
    });
}

#[test]
fn in_progress() {
    load("git", "in-progress").check(|input| {
        let operation = InProgress::ALL.into_iter().find(|it| it.name() == text(input, "operation")).unwrap();
        let (ours, theirs) = operation.side_titles(Some("main"));
        let (ours_detached, theirs_detached) = operation.side_titles(None);
        json!({
            "title": operation.title(), "command": operation.command(), "continue": operation.continue_arguments(),
            "abort": operation.abort_arguments(), "sides": [ours, theirs], "sidesDetached": [ours_detached, theirs_detached],
        })
    });
    load("git", "in-progress-read").check(|input| {
        let folder = tempfile::tempdir().unwrap();
        for name in texts(input, "files") {
            std::fs::write(folder.path().join(name), "").unwrap();
        }
        json!(InProgress::read(folder.path()).map(InProgress::name))
    });
}

#[test]
fn tracking() {
    load("git", "tracking").check(|input| {
        let tracking = Tracking::parse(input["upstream"].as_str(), input["counts"].as_str());
        json!({"upstream": tracking.upstream, "ahead": tracking.ahead, "behind": tracking.behind})
    });
    load("git", "split-remote-branch").check(|input| {
        state::split_remote_branch(text(input, "name"), &texts(input, "remotes"))
            .map_or(Json::Null, |(remote, branch)| json!({"remote": remote, "branch": branch}))
    });
}

#[test]
fn rewrite() {
    load("git", "rewrite-question").check(|input| {
        let short_sha = "0123456".to_owned();
        let rewrite = match text(input, "command") {
            "rebase" => Rewrite::Rebase { onto: "origin/main".to_owned() },
            "soft" => Rewrite::Reset { short_sha, mode: ResetMode::Soft },
            "mixed" => Rewrite::Reset { short_sha, mode: ResetMode::Mixed },
            "hard" => Rewrite::Reset { short_sha, mode: ResetMode::Hard },
            _ => return Json::Null,
        };
        rewrite
            .question(input["current"].as_str(), input["pushed"].as_i64().unwrap())
            .map_or(Json::Null, |(title, detail)| json!({"title": title, "detail": detail}))
    });
    load("git", "rewrite-arguments").check(|input| {
        let base = text(input, "base");
        json!({
            "count": state::rewrite_count_arguments(base), "unpushed": state::rewrite_unpushed_arguments(base),
            "ancestor": state::rewrite_ancestor_arguments(base), "tracking": state::TRACKING_ARGUMENTS,
            "trackingCount": state::TRACKING_COUNT_ARGUMENTS,
        })
    });
}
