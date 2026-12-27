//! Agents compared, and a task wound down.

use std::path::Path;

use jiff::{SignedDuration, Timestamp};
use overterm_activity::agent::Agent;
use overterm_layout::Mark;
use overterm_tasks::board::{Tab, rows};
use overterm_tasks::compare::{
    Changed, Cost, Tried, branches, duration, keeping, problem, stem, tried,
};
use overterm_tasks::finish::{Archive, Checks, Facts, Line, Review, State, Step};
use overterm_tasks::leftovers::{Held, Leftovers, Loose, Part, Stack, is_mounted};
use overterm_tasks::{PullRequest, PullRequestState, Task, leftovers};

fn at(minute: i64) -> Timestamp {
    Timestamp::from_second(1_798_000_000 + minute * 60).unwrap()
}

#[test]
fn each_agent_has_its_branch() {
    use Agent::{Claude, Codex, Gemini, Pi};
    let made = branches("feat/x", &[Codex, Claude]);
    assert_eq!(made, [(Codex, "feat/x-codex".to_owned()), (Claude, "feat/x-claude".to_owned())]);
    assert_eq!(stem("feat/x-codex", Some(Codex)), "feat/x");
    assert_eq!(stem("feat/x-codex", Some(Claude)), "feat/x-codex");
    assert_eq!((stem("feat/xcodex", Some(Codex)), stem("a-pi", None)), ("feat/xcodex", "a-pi"));
    assert_eq!(problem(&[Claude, Codex, Pi]), None);
    assert_eq!(problem(&[Claude]), Some("Pick two or three agents to compare."));
    assert_eq!(problem(&[Claude, Codex, Pi, Gemini]), Some("Three agents at most."));
    assert_eq!(problem(&[Claude, Claude]), Some("Each agent only once."));
}

fn sibling(name: &str, agent: Option<Agent>, minute: i64) -> Task {
    let mut task = Task::new(format!("/r/shop-{name}"), "/r/shop", format!("x-{name}"), at(minute));
    task.comparison = Some("1".to_owned());
    task.agent = agent;
    task.base = "main".to_owned();
    task
}

#[test]
fn those_that_were_begun_together_stand_side_by_side() {
    let mut other = sibling("other", None, 0);
    other.comparison = Some("2".to_owned());
    let tasks = [
        sibling("codex", Some(Agent::Codex), 2),
        sibling("claude", Some(Agent::Claude), 1),
        sibling("shell", None, 3),
        other,
    ];
    let tab = |id: u8, name: &str, is_working| {
        let folder = format!("/r/shop-{name}").into();
        Tab { id, folder, mark: Mark::None, is_working }
    };
    let tabs = [tab(1, "codex", true), tab(2, "claude", false), tab(3, "claude", false)];
    let rows = rows(&tasks, &[], &tabs);
    let mut all = tried("1", &rows);
    let said: Vec<_> =
        all.iter().map(|it| (it.task.branch.as_str(), it.state(), it.tabs)).collect();
    let expected = [("x-claude", "Idle", 2), ("x-codex", "Working", 1), ("x-shell", "No tab", 0)];
    assert_eq!(said, expected);
    assert_eq!(
        (all[0].changes(), all[0].cost()),
        ("changes not read".into(), "cost not read yet".into())
    );

    all[0].changed = Some(Changed { files: 3, added: 40, removed: 12 });
    all[1].changed = Some(Changed { files: 1, added: 2, removed: 0 });
    all[2].changed = Some(Changed::default());
    let said: Vec<String> = all.iter().map(Tried::changes).collect();
    assert_eq!(said, ["3 files +40 −12", "1 file +2 −0", "no changes since main"]);
    let read = |dollars, tokens| Some(Cost::Read { dollars, tokens, last: Some(at(11)) });
    all[0].cost = read(Some(1.204), 340_900);
    all[1].cost = read(None, 900);
    all[2].cost = Some(Cost::NotFound);
    let said: Vec<String> = all.iter().map(Tried::cost).collect();
    assert_eq!(said, ["$1.20 · 340k tokens (estimate)", "900 tokens", "no log found"]);
    all[2].cost = Some(Cost::NotRead);
    assert_eq!(all[2].cost(), "cost not read");

    // One that is idle took until its last word, one at work until now.
    let took: Vec<String> = all.iter().map(|it| duration(it.took(at(61)))).collect();
    assert_eq!(took, ["10 min", "59 min", "58 min"]);
    assert_eq!(all[0].took(at(0)), SignedDuration::ZERO, "whatever the clock says");
    let minutes = [0, 1, 60, 125].map(|it| duration(SignedDuration::from_mins(it)));
    assert_eq!(minutes, ["under a minute", "1 min", "1 h", "2 h 5 min"]);

    all[1].uncommitted = Some(1);
    all[2].uncommitted = Some(4);
    let (title, detail) = keeping(Path::new("/r/shop-claude"), &all).unwrap();
    assert_eq!(title, "Keep Claude’s x-claude?");
    let lines: Vec<&str> = detail.lines().skip(1).collect();
    assert_eq!(
        lines,
        [
            "• Codex: x-codex — 1 file not committed, a tab open",
            "• x-shell — 4 files not committed",
        ]
    );
    assert!(detail.starts_with("Nothing is removed by this answer."));
    assert_eq!(keeping(Path::new("/r/shop-shell"), &all).unwrap().0, "Keep x-shell?");
    assert_eq!(keeping(Path::new("/r/nowhere"), &all), None);
    let next: Vec<String> = all.iter().map(Tried::wind_down).collect();
    assert_eq!(next[0], "Close its 2 tabs first.");
    assert!(next[1].starts_with("Close its tab first"));
    assert!(next[2].starts_with("4 files not committed go with it"));
    all[2].uncommitted = Some(0);
    assert_eq!(all[2].wind_down(), "Its branch is kept.");
}

fn facts() -> Facts {
    Facts {
        path: "/r/shop-a".to_owned(),
        branch: Some("feat/a".to_owned()),
        ahead: Some(("origin/main".to_owned(), 0)),
        ..Facts::default()
    }
}

fn line(facts: &Facts, step: Step) -> Line {
    facts.lines().into_iter().find(|line| line.step == step).unwrap()
}

#[test]
fn a_task_is_wound_down_in_order() {
    let mut it = facts();
    assert_eq!(it.headline(), "feat/a · nothing ahead of origin/main");
    let steps: Vec<Step> = it.lines().iter().map(|line| line.step).collect();
    assert_eq!(steps, [Step::Review, Step::PullRequest, Step::Stack, Step::Tabs, Step::Worktree]);
    assert_eq!(it.next(), Some(Step::Worktree), "there is nothing in it");

    it.ahead = Some(("origin/main".to_owned(), 2));
    (it.files, it.added, it.removed) = (1, 3, 1);
    it.tabs = vec!["claude".to_owned()];
    it.working = 1;
    it.stack = Some(("stack 3/4 up".to_owned(), true));
    it.frees = Some("Frees about 3.9 GB.".to_owned());
    let headline = "feat/a · 2 commits ahead of origin/main · 1 file not committed (+3 −1)";
    assert_eq!(it.headline(), headline);
    let line = |it: &Facts, step| {
        let line = line(it, step);
        (line.detail, line.state, line.button, line.destroys)
    };
    let said = |detail: &str, state, button: Option<&str>, destroys| {
        (detail.to_owned(), state, button.map(str::to_owned), destroys)
    };
    let changes = "2 commits since origin/main, 1 file not committed, in a review tab.";
    assert_eq!(line(&it, Step::Review), said(changes, State::ToDo, Some("Review"), false));
    let none = "None yet for feat/a: pushed if it isn't, then opened.";
    let button = Some("Create Pull Request…");
    assert_eq!(line(&it, Step::PullRequest), said(none, State::ToDo, button, false));
    let stack = "Stack 3/4 up: docker compose down, in a tab. Its volumes stay.";
    assert_eq!(line(&it, Step::Stack), said(stack, State::ToDo, Some("Take Down…"), true));
    let tab = "“claude” is open in it. Its agent is still working.";
    assert_eq!(line(&it, Step::Tabs), said(tab, State::ToDo, Some("Close Tab…"), true));
    let first = "Close its tabs first: a shell would be left in a deleted folder.";
    assert_eq!(line(&it, Step::Worktree), said(first, State::Blocked, None, false));
    it.tabs = vec!["a".to_owned(), "b".to_owned()];
    it.working = 2;
    let tabs = "2 tabs are open in it. 2 agents are still working.";
    assert_eq!(line(&it, Step::Tabs), said(tabs, State::ToDo, Some("Close 2 Tabs…"), true));
    it.tabs.clear();
    let gone = "Deletes /r/shop-a. Frees about 3.9 GB. Its 1 file not committed go with it: \
                asked again, with Force. The branch feat/a is kept.";
    let button = Some("Remove Worktree…");
    assert_eq!(line(&it, Step::Worktree), said(gone, State::ToDo, button, true));
    it.stack = Some(("stack down".to_owned(), false));
    assert_eq!(line(&it, Step::Stack), said("Down (stack down).", State::Done, None, false));
}

#[test]
fn a_pull_request_says_where_it_is() {
    let mut it = facts();
    let line = |it: &Facts| {
        let line = line(it, Step::PullRequest);
        (line.title, line.detail, line.state)
    };
    let said = |it: &Facts, detail: &str, state| {
        assert_eq!(line(it), ("Pull request".to_owned(), detail.to_owned(), state));
    };
    said(&it, "No commits to open one for.", State::Blocked);
    it.files = 1;
    said(&it, "No commits to open one for — commit first.", State::Blocked);
    it.merged = Some("merged into main".to_owned());
    said(&it, "None needed: merged into main.", State::Done);
    it.branch = None;
    said(&it, "Detached HEAD: no branch to open one for.", State::Blocked);
    assert!(it.headline().starts_with("detached HEAD · "));
    it.is_main = true;
    said(&it, "The main checkout opens none.", State::Blocked);
    assert_eq!(it.lines().last().unwrap().state, State::Blocked, "it is never removed");
    for (state, checks, detail, now) in [
        (PullRequestState::Open, Checks::Failing(1), "open, 1 check failing", State::ToDo),
        (PullRequestState::Draft, Checks::Running, "a draft, checks running", State::ToDo),
        (PullRequestState::Merged, Checks::Passing, "merged, checks passing", State::Done),
        (PullRequestState::Closed, Checks::None, "closed", State::Done),
    ] {
        let pull_request = PullRequest { number: 7, state };
        it.review = Some(Review { pull_request, title: "Kupon".to_owned(), checks });
        let expected = ("Pull request #7".to_owned(), format!("Kupon — {detail}."), now);
        assert_eq!(line(&it), expected);
    }
}

#[test]
fn the_repositorys_command_comes_before_the_worktree_goes() {
    let mut it = facts();
    for (archive, state, button, other, lets_go) in [
        (Archive::NotRun, State::ToDo, Some("Run"), Some("Skip"), false),
        (Archive::Running, State::ToDo, None, Some("Skip"), false),
        (Archive::Ended(None), State::Done, None, None, true),
        (Archive::Ended(Some(0)), State::Done, None, None, true),
        (Archive::Ended(Some(3)), State::ToDo, Some("Run Again"), Some("Go On Anyway"), false),
        (Archive::Stopped, State::ToDo, Some("Run Again"), Some("Go On Anyway"), false),
        (Archive::Skipped, State::Done, None, None, true),
        (Archive::WentOn, State::Done, None, None, true),
    ] {
        it.archive = Some(("make down".to_owned(), archive));
        let one = line(&it, Step::Archive);
        assert_eq!((one.state, one.button.as_deref(), one.other), (state, button, other));
        let worktree = line(&it, Step::Worktree);
        assert_eq!(worktree.state == State::ToDo, lets_go, "{archive:?}");
        let has_failed = button == Some("Run Again");
        assert_eq!(worktree.detail.contains("failed"), has_failed, "{archive:?}");
        let expected = if lets_go { Step::Worktree } else { Step::Archive };
        assert_eq!(it.next(), Some(expected));
    }
    it.archive = Some(("make down".to_owned(), Archive::Ended(Some(3))));
    let failed = "“make down” failed (exit 3): its output is in its tab. The worktree stays until \
                  you run it again or go on.";
    assert_eq!(line(&it, Step::Archive).detail, failed);
}

fn stack(name: &str, containers: usize, running: usize) -> Stack {
    Stack { name: name.to_owned(), containers, running }
}

fn loose(name: &str, is_running: bool) -> Loose {
    Loose { id: format!("id-{name}"), name: name.to_owned(), is_running }
}

#[test]
fn what_a_worktree_leaves_behind_goes_in_order() {
    let nothing = Leftovers { stacks: vec![stack("empty", 0, 0)], ..Leftovers::default() };
    assert!(nothing.is_empty() && nothing.keeps().is_none() && nothing.boxes().is_empty());
    let all = Leftovers {
        stacks: vec![stack("shop", 3, 2), stack("old", 1, 0), stack("blog", 2, 2)],
        containers: vec![loose("dev", true)],
        ports: vec!["/r/shop-a/api".into()],
        binding: Some("kind-dev · shop".to_owned()),
        engine: Some("local".to_owned()),
    };
    assert_eq!(
        all.lines(),
        [
            "• Compose project “shop” — 2 of 3 containers running",
            "• Compose project “old” — 1 container, stopped",
            "• Compose project “blog” — 2 containers, running",
            "• Container “dev” — running, mounting a folder in it",
            "• Ports of its own (Up on Free Ports), kept in Overterm’s folder",
            "• Kubernetes binding — kind-dev · shop",
        ]
    );
    let boxes: Vec<_> = all.boxes().into_iter().map(|(part, _, ticked)| (part, ticked)).collect();
    let expected = [
        (Part::Stacks, true),
        (Part::Volumes, false),
        (Part::Containers, true),
        (Part::Ports, true),
        (Part::Binding, true),
    ];
    assert_eq!(boxes, expected, "data goes only when somebody says so");
    assert!(all.boxes()[0].1.contains("3 stacks"));

    use leftovers::Step::{ForgetPorts, RemoveContainer, RemoveWorktree, TakeDown, Unbind};
    let down = |name: &str, with_volumes| TakeDown { project: name.to_owned(), with_volumes };
    let steps = all.steps(&[Part::Binding, Part::Ports, Part::Containers, Part::Stacks]);
    assert_eq!(
        steps,
        [
            down("shop", false),
            down("old", false),
            down("blog", false),
            RemoveContainer(loose("dev", true)),
            RemoveWorktree,
            ForgetPorts("/r/shop-a/api".into()),
            Unbind,
        ]
    );
    assert_eq!(all.steps(&[Part::Volumes]), [RemoveWorktree], "of nothing that stays up");
    assert_eq!(all.steps(&[Part::Volumes, Part::Stacks])[0], down("shop", true));
    assert_eq!(nothing.steps(&[Part::Stacks, Part::Binding]), [RemoveWorktree]);

    assert_eq!(all.refusal(&steps, Some("local"), false), None);
    assert!(all.refusal(&steps, Some("other"), false).unwrap().contains("another engine"));
    assert!(all.refusal(&steps, None, false).is_some());
    assert!(all.refusal(&steps, Some("local"), true).unwrap().contains("asks before"));
    assert_eq!(all.refusal(&[RemoveWorktree], None, true), None);
    let unknown = Leftovers { engine: None, ..all.clone() };
    assert!(unknown.refusal(&steps, None, false).is_some(), "nobody knows where they are");
}

#[test]
fn what_keeps_a_merged_worktree_is_said() {
    let keeps = |stacks: &[Stack], containers: &[Loose]| {
        let (stacks, containers) = (stacks.to_vec(), containers.to_vec());
        Leftovers { stacks, containers, ..Leftovers::default() }.keeps().unwrap()
    };
    assert_eq!(keeps(&[stack("a", 2, 1)], &[]), "its stack “a” is up");
    assert_eq!(
        keeps(&[stack("a", 2, 0)], &[loose("x", true)]),
        "its stack “a” has stopped containers"
    );
    let two = [stack("a", 1, 0), stack("b", 1, 1)];
    assert_eq!(keeps(&two, &[]), "its 2 compose projects are up");
    assert_eq!(keeps(&[], &[loose("x", false)]), "its container “x” mounts a folder in it");
    assert_eq!(
        keeps(&[], &[loose("x", false), loose("y", true)]),
        "2 containers mount folders in it"
    );

    let process = |many: usize| (1..=many).map(|it| format!("node ({it})")).collect();
    let held = Held {
        name: "shop-a".to_owned(),
        processes: process(1),
        stoppable: 1,
        is_whole: true,
        is_dirty: false,
    };
    assert_eq!(held.lines(), ["• shop-a — 1 process runs in it:", "    node (1)"]);
    assert_eq!(
        Held::title(std::slice::from_ref(&held)),
        "Also stop its process and remove “shop-a”…"
    );
    let many = Held { processes: process(7), stoppable: 6, ..held.clone() };
    let lines = many.lines();
    assert_eq!(lines[0], "• shop-a — 7 processes run in it:");
    assert_eq!(
        lines[6..],
        ["    …and 2 more", "    (not every one can be stopped here — it stays)"]
    );
    let title = Held::title(&[held.clone(), many]);
    assert_eq!(title, "Also stop their 8 processes and remove 2 kept worktrees…");
    let stays = |change: fn(&mut Held)| {
        let mut held = held.clone();
        change(&mut held);
        held.stays()
    };
    assert_eq!(stays(|_| {}), None);
    assert!(stays(|it| it.is_whole = false).unwrap().contains("incomplete"));
    assert!(stays(|it| it.is_dirty = true).unwrap().contains("uncommitted"));
    assert!(stays(|it| it.stoppable = 0).is_some());
    assert!(stays(|it| (it.processes, it.stoppable) = (vec![], 0)).is_some());
}

#[test]
fn a_container_has_a_folder_of_the_worktree() {
    let worktrees = [Path::new("/r/shop-a"), Path::new("/private/r/shop-a")];
    for (source, is_one) in [
        ("/r/shop-a", true),
        ("/r/shop-a/src", true),
        ("/host_mnt/r/shop-a/src", true),
        ("/private/r/shop-a", true),
        ("/r/shop-ab", false),
        ("/r", false),
        ("/host_mntr/shop-a", false),
        ("shop_data", false),
    ] {
        assert_eq!(is_mounted(source, &worktrees), is_one, "{source}");
    }
}
