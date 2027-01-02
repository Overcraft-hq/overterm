//! The tasks and their file, as a person's days with them would have it.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use overterm_activity::agent::Agent;
use overterm_tasks::{Archived, Proposer, PullRequest, PullRequestState, Task, Tasks};
use serde_json::{Value, json};
use tempfile::TempDir;

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_798_000_000 + second).unwrap()
}

fn task(name: &str) -> Task {
    Task::new(format!("/r/shop-wt-{name}"), "/r/shop", format!("feat/{name}"), at(0))
}

fn worktree(name: &str) -> PathBuf {
    format!("/r/shop-wt-{name}").into()
}

fn empty() -> (TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("support/tasks.json");
    (folder, file)
}

fn holding(list: &Value) -> (TempDir, PathBuf) {
    let (folder, file) = empty();
    fs::create_dir(file.parent().unwrap()).unwrap();
    fs::write(&file, list.to_string()).unwrap();
    (folder, file)
}

fn json(file: &Path) -> Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

fn branches(tasks: &Tasks) -> Vec<&str> {
    tasks.all().iter().map(|task| task.branch.as_str()).collect()
}

#[test]
fn a_task_is_kept_beyond_its_tab() {
    let (_folder, file) = empty();
    let mut tasks = Tasks::open(&file);
    assert!(tasks.all().is_empty() && tasks.note().is_none() && !file.exists());
    let mut one = task("a");
    one.text = "\n  Sepete kupon ekle \nayrıntı".to_owned();
    one.base = "main".to_owned();
    one.agent = Some(Agent::Codex);
    one.comparison = Some("c1".to_owned());
    one.pull_request = Some(PullRequest { number: 7, state: PullRequestState::Draft });
    one.proposer =
        Some(Proposer { agent: "Claude".into(), pane: "p".into(), checkout: "/r/shop".into() });
    tasks.begin(one.clone()).unwrap();
    tasks.begin(task("b")).unwrap();

    let again = Tasks::open(&file);
    assert_eq!(again.all(), tasks.all());
    let found = again.of(&worktree("a")).unwrap();
    assert_eq!((found.title(), found.agent), ("Sepete kupon ekle", Some(Agent::Codex)));
    assert_eq!(again.of(&worktree("b")).unwrap().title(), "feat/b", "nothing was asked");
    assert!(again.of(&worktree("c")).is_none());

    // A worktree that is made again is another task's.
    one.text = "another".to_owned();
    tasks.begin(one).unwrap();
    assert_eq!(branches(&tasks), ["feat/b", "feat/a"]);
    assert_eq!(tasks.of(&worktree("a")).unwrap().title(), "another");
}

#[test]
fn a_folder_belongs_to_the_innermost_worktree() {
    let (_folder, file) = empty();
    let mut tasks = Tasks::open(file);
    tasks.begin(Task::new("/r/shop", "/r/shop", "main", at(0))).unwrap();
    tasks.begin(Task::new("/r/shop/.worktrees/a", "/r/shop", "a", at(0))).unwrap();
    let around = |folder: &str| tasks.around(Path::new(folder)).map(|task| task.branch.as_str());
    assert_eq!(around("/r/shop/.worktrees/a/src"), Some("a"));
    assert_eq!(around("/r/shop/.worktrees/a"), Some("a"));
    assert_eq!(around("/r/shop/.worktrees/ab"), Some("main"), "a name that begins alike");
    assert_eq!(around("/r/shop-2"), None);
    assert_eq!(around("/r"), None);
}

#[test]
fn an_agents_conversation_is_followed_only_by_another() {
    let (_folder, file) = empty();
    let mut tasks = Tasks::open(&file);
    tasks.begin(task("a")).unwrap();
    tasks.begin(task("b")).unwrap();
    let inside = worktree("a").join("src");
    let mut note = |agent, session, second| {
        tasks.note_agent(&inside, agent, session, at(second)).unwrap();
        let task = tasks.of(&worktree("a")).unwrap();
        (task.agent, task.session.clone(), task.updated)
    };
    let s = |text: &str| Some(text.to_owned());
    assert_eq!(note(Agent::Claude, Some("1"), 1), (Some(Agent::Claude), s("1"), at(1)));
    assert_eq!(note(Agent::Claude, None, 2), (Some(Agent::Claude), s("1"), at(1)), "not read");
    assert_eq!(note(Agent::Claude, Some("1"), 3), (Some(Agent::Claude), s("1"), at(1)));
    assert_eq!(note(Agent::Claude, Some("2"), 4), (Some(Agent::Claude), s("2"), at(4)), "/clear");
    assert_eq!(note(Agent::Codex, None, 5), (Some(Agent::Codex), None, at(5)), "another's");
    assert_eq!(tasks.of(&worktree("b")).unwrap().agent, None);
    tasks.note_agent(Path::new("/elsewhere"), Agent::Pi, None, at(6)).unwrap();
    assert_eq!(Tasks::open(&file).all(), tasks.all(), "each was written");
}

#[test]
fn a_pull_request_is_noted_in_its_repository_alone() {
    let (_folder, file) = empty();
    let mut tasks = Tasks::open(&file);
    tasks.begin(task("a")).unwrap();
    tasks.begin(Task::new("/q/x", "/q", "feat/a", at(0))).unwrap();
    let open = PullRequest { number: 7, state: PullRequestState::Open };
    let mut found = HashMap::from([("feat/a".to_owned(), open.clone())]);
    tasks.note_pull_requests(Path::new("/r/shop"), &found, at(1)).unwrap();
    assert_eq!(tasks.all()[0].pull_request, Some(open.clone()));
    assert_eq!(tasks.all()[1].pull_request, None);
    tasks.note_pull_requests(Path::new("/r/shop"), &found, at(2)).unwrap();
    assert_eq!(tasks.all()[0].updated, at(1), "nothing new");
    found.clear();
    tasks.note_pull_requests(Path::new("/r/shop"), &found, at(3)).unwrap();
    assert_eq!(tasks.all()[0].pull_request, Some(open), "a list without it doesn't undo it");
}

#[test]
fn one_of_those_that_are_compared_is_kept() {
    let (_folder, file) = empty();
    let mut tasks = Tasks::open(&file);
    for (name, comparison) in [("a", Some("1")), ("b", Some("1")), ("c", Some("2")), ("d", None)] {
        let mut task = task(name);
        task.comparison = comparison.map(str::to_owned);
        tasks.begin(task).unwrap();
    }
    let kept = |tasks: &Tasks| -> Vec<bool> { tasks.all().iter().map(|it| it.is_kept).collect() };
    tasks.keep(&worktree("a"), at(1)).unwrap();
    tasks.keep(&worktree("c"), at(1)).unwrap();
    assert_eq!(kept(&tasks), [true, false, true, false]);
    tasks.keep(&worktree("b"), at(2)).unwrap();
    assert_eq!(kept(&tasks), [false, true, true, false]);
    tasks.keep(&worktree("d"), at(3)).unwrap();
    assert_eq!(kept(&tasks), [false, true, true, false], "compared with nothing");
    let updated: Vec<_> = tasks.all().iter().map(|it| it.updated).collect();
    assert_eq!(updated, [at(2), at(2), at(1), at(0)]);
    assert_eq!(kept(&Tasks::open(&file)), [false, true, true, false]);
}

#[test]
fn an_archived_task_stays_and_is_taken_up_again() {
    let (_folder, file) = empty();
    let mut tasks = Tasks::open(&file);
    let mut one = task("a");
    one.text = "Kupon".to_owned();
    tasks.begin(one).unwrap();
    let archived = Archived { at: at(5), head: Some("abc".to_owned()), is_committed: true };
    tasks.archive(&worktree("a"), archived.clone(), at(5)).unwrap();
    tasks.archive(&worktree("gone"), archived.clone(), at(5)).unwrap();
    assert!(tasks.of(&worktree("a")).is_none() && tasks.around(&worktree("a")).is_none());
    assert_eq!(tasks.all()[0].archived, Some(archived));
    tasks.forget_deleted(|_| true).unwrap();
    assert_eq!(branches(&tasks), ["feat/a"], "its worktree is gone on purpose");

    // Its place is free: another task may have it, and be archived there, too.
    let mut other = task("a");
    other.branch = "feat-a".to_owned();
    tasks.begin(other).unwrap();
    assert_eq!(branches(&tasks), ["feat/a", "feat-a"]);
    let archived = Archived { at: at(6), head: None, is_committed: false };
    tasks.archive(&worktree("a"), archived, at(6)).unwrap();

    let mut tasks = Tasks::open(&file);
    let first = tasks.all()[0].clone();
    tasks.restore(&first, &worktree("a-2"), at(7)).unwrap();
    let there = tasks.of(&worktree("a-2")).unwrap();
    assert_eq!((there.title(), there.is_archived(), there.updated), ("Kupon", false, at(7)));
    tasks.restore(&first, &worktree("a-3"), at(8)).unwrap();
    assert!(tasks.of(&worktree("a-3")).is_none(), "it is there already");
    let second = tasks.all()[0].clone();
    assert_eq!((second.branch.as_str(), second.is_archived()), ("feat-a", true));
    tasks.forget(&second).unwrap();
    assert_eq!(branches(&tasks), ["feat/a"]);
    tasks.forget(&second).unwrap();
    assert_eq!(Tasks::open(&file).all(), tasks.all());
}

#[test]
fn only_what_a_person_deleted_is_forgotten() {
    let (_folder, file) = empty();
    let mut tasks = Tasks::open(&file);
    tasks.begin(task("a")).unwrap();
    tasks.begin(task("b")).unwrap();
    tasks.forget_deleted(|_| false).unwrap();
    assert_eq!(tasks.all().len(), 2);
    tasks.forget_deleted(|path| path == worktree("a")).unwrap();
    assert_eq!(branches(&tasks), ["feat/b"]);
    assert_eq!(branches(&Tasks::open(&file)), ["feat/b"]);
}

#[test]
fn an_agents_open_ideas_are_counted() {
    let (_folder, file) = empty();
    let mut tasks = Tasks::open(file);
    let proposed = |name: &str, pane: &str, checkout: &str| {
        let mut task = task(name);
        let (pane, checkout) = (pane.to_owned(), checkout.into());
        task.proposer = Some(Proposer { agent: "Claude".to_owned(), pane, checkout });
        task
    };
    tasks.begin(proposed("a", "p", "/r/shop")).unwrap();
    tasks.begin(proposed("b", "old", "/r/shop")).unwrap();
    tasks.begin(proposed("c", "p", "/q")).unwrap();
    tasks.begin(proposed("d", "q", "/q")).unwrap();
    tasks.begin(task("e")).unwrap();
    let count = |pane: &str, checkout: &str| {
        tasks.proposed(pane, Path::new(checkout), |path| path != worktree("b"))
    };
    assert_eq!(count("p", "/r/shop"), 2, "one of the three has no worktree any more");
    assert_eq!(count("new", "/q"), 2);
    assert_eq!(count("new", "/z"), 0);
}

#[test]
fn what_a_newer_version_wrote_is_written_again() {
    let file = json!([
        {
            "worktree": "/r/shop-wt-a", "repo": "/r/shop", "branch": "feat/a", "base": "main",
            "task": "x", "kept": false, "created": "2026-12-01T10:00:00Z",
            "updated": "2026-12-01T10:00:00Z",
            "agent": "aider", "session": "s1", "color": {"name": "red"}, "tags": ["ui"],
            "pullRequest": {"number": 7, "state": "open", "title": "Kupon"},
            "startedByAgent": {"agent": "Claude", "pane": "p", "checkout": "/r", "turn": 3},
        },
        {"id": 7, "kind": "a task in no worktree"},
        {
            "worktree": "/r/shop-wt-b", "repo": "/r/shop", "branch": "feat/b", "base": "",
            "task": "", "kept": false, "created": "2026-12-01T10:00:00Z",
            "updated": "2026-12-01T10:00:00Z",
            "pullRequest": {"number": 8, "state": "queued"}, "startedByAgent": "Claude",
        },
        {
            "worktree": "/r/shop-wt-c", "repo": "/r/shop", "branch": "feat/c", "base": "",
            "task": "", "kept": false, "created": "2026-12-01T10:00:00Z",
            "updated": "2026-12-01T10:00:00Z", "archived": {"when": "yesterday"},
        },
    ]);
    let (_folder, path) = holding(&file);
    let mut tasks = Tasks::open(&path);
    assert_eq!(branches(&tasks), ["feat/a", "feat/b", "feat/c"]);
    assert!(tasks.all()[0].agent.is_none(), "an agent that isn't known is a shell");
    let by_agents: Vec<_> = tasks.all().iter().map(Task::is_an_agents).collect();
    assert_eq!(by_agents, [true, true, false], "one that can't be read is an agent's, too");
    assert!(tasks.all()[2].is_archived(), "not one whose worktree was deleted");
    tasks.forget_deleted(|path| path.ends_with("shop-wt-c")).unwrap();

    // Something else changes, and everything is written.
    tasks.begin(task("d")).unwrap();
    let mut found = json(&path);
    let mut list = found.as_array_mut().unwrap().clone();
    let odd = list.pop().unwrap();
    assert_eq!(odd, file[1], "the one that can't be read, at the end");
    assert_eq!(list.pop().unwrap()["branch"], "feat/d");
    assert_eq!(list, [file[0].clone(), file[2].clone(), file[3].clone()]);

    // What is known now is written over what wasn't understood, and only that.
    let found = HashMap::from([
        ("feat/a".to_owned(), PullRequest { number: 7, state: PullRequestState::Merged }),
        ("feat/b".to_owned(), PullRequest { number: 9, state: PullRequestState::Open }),
    ]);
    tasks.note_pull_requests(Path::new("/r/shop"), &found, at(1)).unwrap();
    tasks.note_agent(&worktree("a"), Agent::Claude, None, at(1)).unwrap();
    let list = json(&path);
    assert_eq!(list[0]["pullRequest"], json!({"number": 7, "state": "merged", "title": "Kupon"}));
    assert_eq!(list[1]["pullRequest"], json!({"number": 9, "state": "open"}));
    assert_eq!((&list[0]["agent"], &list[0]["tags"]), (&json!("claude"), &json!(["ui"])));
    assert_eq!(list[0].get("session"), None, "that was the other agent's");
    let next = PullRequest { number: 10, state: PullRequestState::Open };
    let found = HashMap::from([("feat/a".to_owned(), next)]);
    tasks.note_pull_requests(Path::new("/r/shop"), &found, at(2)).unwrap();
    let title = "another one has another title";
    assert_eq!(json(&path)[0]["pullRequest"], json!({"number": 10, "state": "open"}), "{title}");
}

#[test]
fn an_older_or_hand_written_file_is_read() {
    let (_folder, file) = holding(&json!([
        {"worktree": "/r/a", "created": 7, "session": null, "startedByAgent": null, "archived": null},
        {"worktree": ""},
        {"branch": "b"},
        "text",
    ]));
    let tasks = Tasks::open(&file);
    let [one] = tasks.all() else { panic!("{:?}", tasks.all()) };
    assert_eq!(
        (one.branch.as_str(), one.created, one.updated),
        ("", Timestamp::UNIX_EPOCH, Timestamp::UNIX_EPOCH)
    );
    assert!(!one.is_archived() && !one.is_an_agents() && one.title().is_empty());
}

#[test]
fn a_file_that_cant_be_read_is_laid_aside_before_a_new_one() {
    for garbled in ["[{\"worktree\": \"/r/a\"", "{\"version\": 2}", ""] {
        let (_folder, file) = empty();
        fs::create_dir(file.parent().unwrap()).unwrap();
        fs::write(&file, garbled).unwrap();
        let mut tasks = Tasks::open(&file);
        let note = tasks.note().unwrap().to_owned();
        assert!(note.contains("is kept as tasks.unreadable-2"), "{note}");
        tasks.begin(task("a")).unwrap();
        let names = fs::read_dir(file.parent().unwrap()).unwrap().flatten();
        let aside = names.map(|it| it.path()).find(|path| *path != file).unwrap();
        assert_eq!(fs::read_to_string(aside).unwrap(), garbled);
        let again = Tasks::open(&file);
        assert_eq!((again.all().len(), again.note()), (1, None));
    }
}

#[test]
fn what_cant_be_looked_at_is_not_written_over() {
    let (_folder, file) = empty();
    fs::create_dir(file.parent().unwrap()).unwrap();
    // More than anybody's tasks take.
    fs::File::create(&file).unwrap().set_len(33 << 20).unwrap();
    let mut tasks = Tasks::open(&file);
    assert!(tasks.note().unwrap().contains("isn't written over"), "{:?}", tasks.note());
    assert!(tasks.begin(task("a")).unwrap_err().to_string().contains("too large"));
    assert_eq!(tasks.all().len(), 1, "it is there until Overterm is closed");
    assert_eq!(fs::metadata(&file).unwrap().len(), 33 << 20);
}
