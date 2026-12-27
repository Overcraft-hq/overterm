//! A task as Swift's `TaskRecord`, `TaskRecords` and `TaskArchive` have it
//! (`Tests/Answers/tasks`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use overterm_activity::agent::Agent;
use overterm_answers::{load, text, texts};
use overterm_layout::Mark;
use overterm_tasks::archive::{Facts, message, place};
use overterm_tasks::board::{Row, Tab, Worktree, rows};
use overterm_tasks::task::worktree_of;
use overterm_tasks::{Archived, PullRequest, PullRequestState, Task, Tasks};
use serde_json::{Value, json};

#[test]
fn a_record() {
    let answers = load("tasks", "record");
    answers.check(|input| {
        let Some(task) = Task::read(input) else { return Value::Null };
        json!({
            "title": task.title(),
            "isArchived": task.is_archived(),
            "isAnAgents": task.is_an_agents(),
            "written": task.written(),
        })
    });
}

#[test]
fn the_worktree_around_a_folder() {
    load("tasks", "around").check(|input| {
        let worktrees = texts(input, "worktrees");
        let found = worktree_of(Path::new(text(input, "folder")), worktrees.iter().map(Path::new));
        json!(found)
    });
}

fn maybe(input: &Value, name: &str) -> Option<String> {
    input[name].as_str().map(str::to_owned)
}

#[test]
fn putting_away() {
    load("tasks", "archive").check(|input| {
        let facts = Facts {
            name: "shop-a".to_owned(),
            branch: maybe(input, "branch"),
            is_main: input["isMain"] == true,
            uncommitted: input["uncommitted"].as_u64().unwrap() as usize,
            command: maybe(input, "command"),
            frees: maybe(input, "frees"),
        };
        json!({
            "refusal": facts.refusal(false),
            "refusalCommitting": facts.refusal(true),
            "title": facts.title(),
            "detail": facts.detail(),
            "box": facts.commit_box(),
        })
    });
    load("tasks", "archive-message").check(|input| {
        let task = maybe(input, "task").map(|text| {
            let mut task = Task::new("/a", "/r", "feat/a", Timestamp::UNIX_EPOCH);
            task.text = text;
            task
        });
        json!(message(task.as_ref()))
    });
    load("tasks", "place").check(|input| {
        let taken = texts(input, "taken");
        let is_taken = |path: &Path| taken.iter().any(|it| path == Path::new(it));
        let found = place(Path::new(text(input, "before")), is_taken).unwrap();
        // Windows writes the last part with its own mark before it.
        json!(found.to_str().unwrap().replace('\\', "/"))
    });
}

#[test]
fn steps() {
    load("tasks", "steps").check(|input| {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("tasks.json");
        let mut tasks = Tasks::open(&file);
        for (second, step) in input["steps"].as_array().unwrap().iter().enumerate() {
            take(step, &mut tasks, Timestamp::from_second(1_798_000_000 + second as i64).unwrap());
        }
        json!(Tasks::open(&file).all().iter().map(Task::written).collect::<Vec<_>>())
    });
}

fn agent(step: &Value) -> Option<Agent> {
    let name = step["agent"].as_str()?;
    Agent::ALL.into_iter().find(|agent| agent.command() == name)
}

fn take(step: &Value, tasks: &mut Tasks, now: Timestamp) {
    let name = step["name"].as_str().unwrap_or_default();
    let worktree = PathBuf::from(format!("/r/shop-{name}"));
    let branch = format!("feat/{name}");
    match text(step, "do") {
        "begin" => {
            let mut task = Task::new(&worktree, "/r/shop", branch, now);
            task.text = maybe(step, "text").unwrap_or_default();
            task.agent = agent(step);
            task.comparison = maybe(step, "comparison");
            tasks.begin(task)
        }
        "agent" => {
            let session = step["session"].as_str();
            tasks.note_agent(&worktree.join("src"), agent(step).unwrap(), session, now)
        }
        "pullRequest" => {
            let named = |state: &PullRequestState| state.name() == text(step, "state");
            let state = PullRequestState::ALL.into_iter().find(named).unwrap();
            let found = PullRequest { number: step["number"].as_u64().unwrap(), state };
            tasks.note_pull_requests(Path::new("/r/shop"), &HashMap::from([(branch, found)]), now)
        }
        "keep" => tasks.keep(&worktree, now),
        "archive" => {
            let archived = Archived { at: now, head: Some("abc".to_owned()), is_committed: false };
            tasks.archive(&worktree, archived, now)
        }
        "restore" => {
            let is_it = |task: &&Task| task.is_archived() && task.worktree == worktree;
            let archived = tasks.all().iter().find(is_it).cloned();
            archived.map_or(Ok(()), |archived| tasks.restore(&archived, &worktree, now))
        }
        _ => {
            let gone = texts(step, "gone");
            tasks.forget_deleted(|path| gone.iter().any(|it| path == Path::new(it)))
        }
    }
    .unwrap();
}

fn pull_request(input: &Value) -> Option<PullRequest> {
    let found = input["pullRequest"].as_object()?;
    let named = |state: &PullRequestState| Some(state.name()) == found["state"].as_str();
    let state = PullRequestState::ALL.into_iter().find(named)?;
    Some(PullRequest { number: found["number"].as_u64()?, state })
}

#[test]
fn the_board() {
    let at = |second: i64| Timestamp::from_second(1_798_000_000 + second).unwrap();
    let folder = |input: &Value| PathBuf::from(format!("/r/shop-{}", text(input, "name")));
    let list = |input: &Value, name: &str| input[name].as_array().unwrap().clone();
    load("tasks", "board").check(|input| {
        let task = |one: &Value| {
            let branch = format!("feat/{}", text(one, "name"));
            let created = at(one["created"].as_i64().unwrap());
            let mut task = Task::new(folder(one), "/r/shop", branch, created);
            task.text = text(one, "text").to_owned();
            task.pull_request = pull_request(one);
            let archived = Archived { at: at(9), head: None, is_committed: false };
            task.archived = (one["isArchived"] == true).then_some(archived);
            task
        };
        let worktree = |one: &Value| Worktree {
            path: folder(one),
            branch: maybe(one, "branch"),
            pull_request: pull_request(one),
        };
        let marks = [
            ("none", Mark::None),
            ("done", Mark::Done),
            ("failed", Mark::Failed),
            ("waiting", Mark::Waiting),
        ];
        let tab = |one: &Value| Tab {
            id: one["id"].as_u64().unwrap(),
            folder: text(one, "folder").into(),
            mark: marks.into_iter().find(|it| it.0 == text(one, "mark")).unwrap().1,
            is_working: one["isWorking"] == true,
        };
        let tasks: Vec<Task> = list(input, "tasks").iter().map(task).collect();
        let worktrees: Vec<Worktree> = list(input, "worktrees").iter().map(worktree).collect();
        let tabs: Vec<Tab<u64>> = list(input, "tabs").iter().map(tab).collect();
        let said = |row: &Row<'_, u64>| {
            json!({
                "worktree": row.worktree,
                "branch": row.branch,
                "title": row.title,
                "column": row.column.title(),
                "tab": row.tab,
                "tabs": row.tabs,
                "pullRequest": row.pull_request.map(|it| it.number),
                "isTask": row.task.is_some(),
            })
        };
        json!(rows(&tasks, &worktrees, &tabs).iter().map(said).collect::<Vec<_>>())
    });
}
