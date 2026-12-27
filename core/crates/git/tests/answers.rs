//! Every reader against what Swift answered (`Tests/Answers/git`,
//! `GitAnswerTests`), and every reader given the outputs garbled.

use overterm_answers::{load, text};
use overterm_git::log::CommitRef;
use overterm_git::status::ChangedFile;
use overterm_git::{diff, graph, log, refs, remote, stash, status, worktree};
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

fn reference(reference: &CommitRef) -> Json {
    json!({"kind": reference.kind.name(), "name": reference.name, "head": reference.head})
}

#[test]
fn status() {
    load("git", "status-porcelain").check(|input| {
        json!(status::porcelain(text(input, "output")).iter().map(file).collect::<Vec<_>>())
    });
    load("git", "name-status").check(|input| {
        json!(status::name_status(text(input, "output")).iter().map(file).collect::<Vec<_>>())
    });
}

#[test]
fn numstat() {
    load("git", "numstat").check(|input| {
        let counts: Map<String, Json> = status::numstat(text(input, "output"))
            .into_iter()
            .map(|(path, (added, removed))| (path, json!({"added": added, "removed": removed})))
            .collect();
        Json::Object(counts)
    });
}

#[test]
fn unified_diff() {
    load("git", "unified-diff").check(|input| {
        let limit = input["limit"].as_u64().expect("a limit") as usize;
        let (lines, truncated) = diff::parse(text(input, "diff"), limit);
        let lines: Vec<Json> = lines
            .iter()
            .map(|line| json!({"id": line.id, "kind": line.kind.name(), "text": line.text, "old": line.old, "new": line.new}))
            .collect();
        json!({"lines": lines, "truncated": truncated})
    });
    load("git", "hunk-starts").check(|input| {
        let (old, new) = diff::hunk_starts(text(input, "header"));
        json!({"old": old, "new": new})
    });
}

#[test]
fn worktrees() {
    load("git", "worktrees").check(|input| {
        let trees: Vec<Json> = worktree::parse(text(input, "output"))
            .iter()
            .map(|tree| {
                json!({
                    "path": tree.path, "head": tree.head, "branch": tree.branch, "bare": tree.bare,
                    "detached": tree.detached, "locked": tree.locked, "prunable": tree.prunable, "main": tree.main,
                })
            })
            .collect();
        json!(trees)
    });
}

#[test]
fn commit_log() {
    load("git", "commit-log").check(|input| {
        let commits: Vec<Json> = log::parse(text(input, "output"))
            .iter()
            .map(|commit| {
                json!({
                    "sha": commit.sha, "short": commit.short, "parents": commit.parents, "author": commit.author,
                    "email": commit.email, "date": commit.date, "relative": commit.relative, "subject": commit.subject,
                    "body": commit.body, "refs": commit.refs.iter().map(reference).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!(commits)
    });
    load("git", "decorations").check(|input| {
        json!(log::decorations(text(input, "decoration")).iter().map(reference).collect::<Vec<_>>())
    });
}

#[test]
fn branches_tags_remotes() {
    load("git", "branches").check(|input| {
        let branches: Vec<Json> = refs::branches(text(input, "output"))
            .iter()
            .map(|branch| {
                json!({
                    "name": branch.name, "remote": branch.remote, "sha": branch.sha, "upstream": branch.upstream,
                    "ahead": branch.ahead, "behind": branch.behind, "gone": branch.gone, "date": branch.date, "subject": branch.subject,
                })
            })
            .collect();
        json!(branches)
    });
    load("git", "track").check(|input| {
        let (ahead, behind, gone) = refs::track(text(input, "text"));
        json!({"ahead": ahead, "behind": behind, "gone": gone})
    });
    load("git", "tags").check(|input| {
        let tags: Vec<Json> = refs::tags(text(input, "output"))
            .iter()
            .map(|tag| json!({"name": tag.name, "sha": tag.sha, "date": tag.date, "subject": tag.subject}))
            .collect();
        json!(tags)
    });
    load("git", "remotes").check(|input| {
        let remotes: Vec<Json> = refs::remotes(text(input, "output"))
            .iter()
            .map(|remote| json!({"name": remote.name, "url": remote.url, "host": remote.host()}))
            .collect();
        json!(remotes)
    });
}

#[test]
fn stashes() {
    load("git", "stashes").check(|input| {
        let stashes: Vec<Json> = stash::parse(text(input, "output"))
            .iter()
            .map(|it| json!({"ref": it.reference, "sha": it.sha, "relative": it.relative, "subject": it.subject, "index": it.index()}))
            .collect();
        json!(stashes)
    });
}

#[test]
fn remote_addresses() {
    load("git", "remote-address").check(|input| {
        match remote::RemoteUrl::parse(text(input, "url")) {
            None => Json::Null,
            Some(url) => json!({"host": url.host, "path": url.path, "key": url.key()}),
        }
    });
    // The masking area asks the same of Swift's GitRemoteURL. Its written
    // differences are masking's: this one answers as Swift does.
    load("masking", "url-without-userinfo")
        .exactly()
        .check(|input| json!(remote::without_userinfo(text(input, "url"))));
    load("masking", "text-without-userinfo")
        .exactly()
        .check(|input| json!(remote::strip_userinfo(text(input, "text"))));
}

#[test]
fn graph_lanes() {
    load("git", "graph").check(|input| {
        let commits: Vec<(String, Vec<String>)> = input["commits"]
            .as_array()
            .expect("commits")
            .iter()
            .map(|pair| {
                let sha = pair[0].as_str().expect("a sha").to_owned();
                let parents = pair[1].as_array().expect("parents").iter().map(|it| it.as_str().expect("a sha").to_owned()).collect();
                (sha, parents)
            })
            .collect();
        let max = input["maxLanes"].as_u64().expect("a budget") as usize;
        let rows = graph::rows_of(commits.iter().map(|(sha, parents)| (sha.as_str(), parents.as_slice())), max);
        let rows_json: Vec<Json> = rows
            .iter()
            .map(|row| {
                json!({
                    "sha": row.sha, "lane": row.lane,
                    "through": row.through.iter().map(|edge| vec![edge.from, edge.to]).collect::<Vec<_>>(),
                    "incoming": row.incoming, "outgoing": row.outgoing, "width": row.width,
                })
            })
            .collect();
        json!({"width": graph::width(&rows), "rows": rows_json})
    });
}

#[test]
fn garbled_output_never_takes_a_reader_down() {
    load("git", "status-porcelain").survives("output", 256, status::porcelain);
    load("git", "name-status").survives("output", 256, status::name_status);
    load("git", "numstat").survives("output", 256, status::numstat);
    load("git", "unified-diff").survives("diff", 256, |it| diff::parse(it, 20_000));
    load("git", "hunk-starts").survives("header", 256, diff::hunk_starts);
    load("git", "worktrees").survives("output", 256, worktree::parse);
    load("git", "commit-log").survives("output", 256, log::parse);
    load("git", "decorations").survives("decoration", 256, log::decorations);
    load("git", "branches").survives("output", 256, refs::branches);
    load("git", "track").survives("text", 256, refs::track);
    load("git", "tags").survives("output", 256, refs::tags);
    load("git", "remotes").survives("output", 256, |it| {
        refs::remotes(it).iter().map(refs::Remote::host).collect::<Vec<_>>()
    });
    load("git", "stashes").survives("output", 256, |it| {
        stash::parse(it).iter().map(stash::Stash::index).collect::<Vec<_>>()
    });
    load("git", "remote-address")
        .survives("url", 256, |it| remote::RemoteUrl::parse(it).map(|url| url.key()));
    load("masking", "text-without-userinfo").survives("text", 256, remote::strip_userinfo);
}
