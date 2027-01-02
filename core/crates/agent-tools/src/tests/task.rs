//! An agent's proposal from the card to the sheet's end, with a stand-in for the app: the
//! cases are the Swift app's. The repository is the test's own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use overterm_activity::agent::Agent;
use overterm_bridge::{Kind, Reply, Request, Trial};
use overterm_tasks::fields::Location;
use overterm_tasks::proposal::{
    DECLINED, Made, NO_AGENT, NO_CHAINS, Proposal, Proposed, TOO_MANY, WAITING,
};
use serde_json::{Value, json};

use super::git::Home;
use crate::task::{Caller, Ended, Ends, MOVED, Opening, Place, Proposals, TaskHost, place};

type Opens = Box<dyn Fn(Opening) + Send + Sync>;

struct App {
    caller: Mutex<Option<Caller>>,
    checkout: Mutex<Option<PathBuf>>,
    is_an_agents: AtomicBool,
    open: AtomicUsize,
    opens: Opens,
    held: Mutex<Vec<bool>>,
    /// How much later than it is.
    later: Mutex<Duration>,
    waits: Duration,
}

impl TaskHost for App {
    fn caller(&self, _pane: &str) -> Option<Caller> {
        self.caller.lock().unwrap().clone()
    }

    fn is_an_agents(&self, _pane: &str) -> bool {
        self.is_an_agents.load(Ordering::SeqCst)
    }

    fn checkout(&self, _pane: &str) -> Option<PathBuf> {
        self.checkout.lock().unwrap().clone()
    }

    fn open_tasks(&self, _pane: &str, _checkout: &Path) -> usize {
        self.open.load(Ordering::SeqCst)
    }

    fn location(&self) -> Location {
        Location::Beside
    }

    fn preferred(&self) -> Option<Agent> {
        None
    }

    fn is_found(&self, _agent: Agent) -> bool {
        true
    }

    fn opens(&self, opening: Opening) {
        (self.opens)(opening);
    }

    fn holds(&self, _pane: &str, is_held: bool) {
        self.held.lock().unwrap().push(is_held);
    }

    fn now(&self) -> Instant {
        Instant::now() + *self.later.lock().unwrap()
    }

    fn waits(&self) -> Duration {
        self.waits
    }
}

fn caller() -> Caller {
    Caller { agent: Agent::Claude, process: (4242, 1), tab: "api".into(), is_isolated: false }
}

/// A repository `shop`, its worktree `shop-fix`, and in that an agent.
struct Scene {
    _home: Home,
    app: Arc<App>,
    proposals: Proposals,
    trial: Trial,
}

impl Scene {
    fn new(
        person: impl Fn(&Arc<App>, &Request) -> Reply + Send + Sync + 'static,
        opens: impl Fn(Opening) + Send + Sync + 'static,
    ) -> Self {
        Self::waiting(Duration::from_secs(60), person, opens)
    }

    fn waiting(
        waits: Duration,
        person: impl Fn(&Arc<App>, &Request) -> Reply + Send + Sync + 'static,
        opens: impl Fn(Opening) + Send + Sync + 'static,
    ) -> Self {
        let home = Home::new();
        let checkout = std::fs::canonicalize(home.path("shop-fix")).unwrap();
        let app = Arc::new(App {
            caller: Mutex::new(Some(caller())),
            checkout: Mutex::new(Some(checkout)),
            is_an_agents: AtomicBool::new(false),
            open: AtomicUsize::new(0),
            opens: Box::new(opens),
            held: Mutex::default(),
            later: Mutex::default(),
            waits,
        });
        let proposals = Proposals::default();
        let feature = proposals.feature(app.clone(), home.git_program(), || true);
        let his = app.clone();
        let trial = Trial::new(vec![feature], move |request| person(&his, request)).unwrap();
        Self { _home: home, app, proposals, trial }
    }

    fn proposes(&self, branch: &str, task: &str) -> Result<String, String> {
        self.trial.call("task_start", json!({"branch": branch, "task": task}))
    }

    fn passes(&self, seconds: u64) {
        *self.app.later.lock().unwrap() += Duration::from_secs(seconds);
    }
}

fn nobody(_: &Arc<App>, request: &Request) -> Reply {
    panic!("he is asked: {:?}", request.question.title)
}

fn unopened(_: Opening) {
    panic!("it opens");
}

fn yes(_: &Arc<App>, _: &Request) -> Reply {
    Reply::Yes(String::new())
}

fn created() -> Ended {
    let tasks = vec![("feat/a".to_owned(), PathBuf::from("/r/shop-wt-feat-a"))];
    Ended::Created(Made { tasks, changed: Vec::new(), has_agent: true })
}

/// Swift's name, words and arguments.
#[test]
fn it_is_the_tool_that_swift_has() {
    let scene = Scene::new(nobody, unopened);
    let feature = scene.proposals.feature(scene.app.clone(), None, || true);
    let swift = overterm_answers::load("bridge", "tools");
    let [tool] = feature.tools() else { panic!("{feature:?}") };
    let theirs = swift.cases().iter().find(|case| case.answer["name"] == "task_start").unwrap();
    assert_eq!(tool.described(), theirs.answer);
}

#[test]
fn the_card_then_new_task_then_his_answer() {
    let (asked, opened) = (Arc::new(Mutex::new(None)), Arc::new(Mutex::new(None)));
    let (asks, opens) = (asked.clone(), opened.clone());
    let scene = Scene::new(
        move |_, request| {
            *asks.lock().unwrap() = Some(request.question.clone());
            Reply::Yes(String::new())
        },
        move |opening| {
            let (pane, proposed, place, ends) = opening.into_parts();
            *opens.lock().unwrap() = Some((pane, proposed, place));
            ends.say(created());
        },
    );
    scene.app.caller.lock().unwrap().as_mut().unwrap().is_isolated = true;
    let said = scene.proposes("feat/a", "Fix\u{7} it\n\n        then\n\n  test").unwrap();
    assert!(said.contains("branch feat/a in /r/shop-wt-feat-a."), "{said}");

    let question = asked.lock().unwrap().take().unwrap();
    assert_eq!(question.kind, Kind::Task);
    assert_eq!(question.title, "Claude Code proposes a task on feat/a");
    assert!(
        question.detail.starts_with(
            "feat/a, a new branch from main, in shop, with Claude Code started on it.\n"
        )
    );
    assert!(!question.detail.contains("Fix"), "his words and the agent's are never mixed");
    assert_eq!((&*question.button, &*question.cancel), ("Open New Task…", "Not Now"));

    let (pane, proposed, place) = opened.lock().unwrap().take().unwrap();
    assert_eq!((&*pane, place.is_there), ("trial", false));
    let text = "Fix\\u{7} it\n\n        then\n\n  test";
    // What he read on the card is what the sheet has, and is sent.
    assert_eq!(question.words.as_deref(), Some(text));
    let whole = Proposed {
        branch: "feat/a".into(),
        base: "main".into(),
        agent: Agent::Claude,
        text: text.into(),
        by: "Claude Code".into(),
        tab: "api".into(),
        is_isolated: true,
    };
    assert_eq!(proposed, whole);
}

#[test]
fn not_now_and_cancel_are_both_a_no() {
    let (asks, opens) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let says_yes = Arc::new(AtomicBool::new(false));
    let (asked, opened, is_yes) = (asks.clone(), opens.clone(), says_yes.clone());
    let scene = Scene::new(
        move |_, _| {
            asked.fetch_add(1, Ordering::SeqCst);
            if is_yes.load(Ordering::SeqCst) { Reply::Yes(String::new()) } else { Reply::No }
        },
        move |opening| {
            opened.fetch_add(1, Ordering::SeqCst);
            // The sheet went away, and nobody said how.
            drop(opening);
        },
    );
    let count = |it: &AtomicUsize| it.load(Ordering::SeqCst);
    assert_eq!(scene.proposes("a", "one"), Ok(DECLINED.into()));
    assert_eq!(count(&opens), 0);
    assert!(scene.proposes("b", "two").unwrap_err().contains("for a minute"));
    assert_eq!(count(&asks), 1, "refused before he is asked");
    scene.passes(61);
    says_yes.store(true, Ordering::SeqCst);
    assert_eq!(scene.proposes("b", "two"), Ok(DECLINED.into()));
    assert_eq!(count(&opens), 1);
    scene.passes(61);
    assert!(scene.proposes("b", "else").unwrap_err().contains("already declined"));
    assert!(!scene.proposals.is_held("trial"));
    assert_eq!(scene.proposes("c", "three"), Ok(DECLINED.into()));
    assert!(scene.proposals.is_held("trial"));
    assert_eq!(*scene.app.held.lock().unwrap(), [true]);
    scene.passes(5_000);
    assert!(scene.proposes("d", "four").unwrap_err().contains("Allow Again"));
    assert_eq!(count(&asks), 3);
    scene.proposals.allow_again("trial");
    assert_eq!(scene.proposes("d", "four"), Ok(DECLINED.into()));
    assert_eq!(count(&asks), 4);
}

/// Nobody presses Create in time: the call ends and the sheet stays. What he does then
/// counts all the same.
#[test]
fn one_waits_a_pane_until_the_sheet_ends() {
    let kept: Arc<Mutex<Option<Ends>>> = Arc::default();
    let keeps = kept.clone();
    let scene = Scene::waiting(Duration::from_millis(30), yes, move |opening| {
        *keeps.lock().unwrap() = Some(opening.into_parts().3);
    });
    let said = scene.proposes("a", "one").unwrap();
    assert!(said.contains("nothing has started"), "{said}");
    assert_eq!(scene.proposes("b", "two"), Err(WAITING.into()));
    kept.lock().unwrap().take().unwrap().say(created());
    assert!(scene.proposes("b", "two").unwrap().contains("nothing has started"));
    // A Cancel long after the call is a No.
    drop(kept.lock().unwrap().take());
    assert!(scene.proposes("b", "two").unwrap_err().contains("already declined"));
}

#[test]
fn nothing_is_asked_without_an_agent_or_with_an_argument_it_has_not() {
    let scene = Scene::new(nobody, unopened);
    let given = json!({"branch": "a", "task": "b", "isolation": "none"});
    assert!(scene.trial.call("task_start", given).unwrap_err().contains("“isolation”"));
    *scene.app.caller.lock().unwrap() = None;
    assert_eq!(scene.proposes("a", "b"), Err(NO_AGENT.into()));
}

#[test]
fn no_chains_and_three_open_at_most() {
    let scene = Scene::new(nobody, unopened);
    scene.app.open.store(3, Ordering::SeqCst);
    assert_eq!(scene.proposes("a", "b"), Err(TOO_MANY.into()));
    scene.app.is_an_agents.store(true, Ordering::SeqCst);
    assert_eq!(scene.proposes("a", "b"), Err(NO_CHAINS.into()));
}

/// The card said one thing, and that is no more: nothing is opened.
#[test]
fn what_changed_while_the_card_waited_opens_nothing() {
    type Changes = fn(&App);
    let moves: Changes = |app| {
        let mut checkout = app.checkout.lock().unwrap();
        *checkout = Some(checkout.as_ref().unwrap().with_file_name("shop"));
    };
    let leaves: Changes = |app| *app.checkout.lock().unwrap() = None;
    let another: Changes = |app| {
        app.caller.lock().unwrap().as_mut().unwrap().process = (4243, 2);
    };
    let marked: Changes = |app| app.is_an_agents.store(true, Ordering::SeqCst);
    let taken: Changes = |app| {
        let checkout = app.checkout.lock().unwrap().clone().unwrap();
        std::fs::create_dir(checkout.with_file_name("shop-wt-a")).unwrap();
    };
    for (change, says) in [
        (moves, MOVED),
        (leaves, "Your pane works in no checkout"),
        (another, "Another agent runs in your pane"),
        (marked, NO_CHAINS),
        (taken, "already exists"),
    ] {
        let scene = Scene::new(
            move |app, _| {
                change(app);
                Reply::Yes(String::new())
            },
            unopened,
        );
        let said = scene.proposes("a", "b").unwrap_err();
        assert!(said.contains(says), "{said}");
    }
}

#[test]
fn the_repository_is_the_callers_own_and_git_checks_the_names() {
    let home = Home::new();
    home.git("shop", &["branch", "old"]);
    let git = home.git_program().unwrap();
    let checkout = std::fs::canonicalize(home.path("shop-fix")).unwrap();
    let find = |branch: &str, base: Option<&str>| -> Result<Place, String> {
        let base = base.map(str::to_owned);
        let asked = Proposal { branch: branch.into(), base, agent: None, text: "t".into() };
        place(&git, &asked, &checkout, Location::Beside)
    };
    let new = find("feat/a", None).unwrap();
    assert_eq!(new.repository.file_name().unwrap(), "shop", "the main checkout's");
    assert_eq!((&*new.base, new.is_there), ("main", false));
    assert!(find("old", None).unwrap().is_there);
    assert_eq!(find("feat/a", Some("fix")).unwrap().base, "fix");
    assert!(find("feat/a", Some("nowhere")).unwrap_err().contains("called nowhere"));
    for taken in ["fix", "main"] {
        assert!(find(taken, None).unwrap_err().contains("already checked out"));
    }
    std::fs::create_dir(home.path("shop-wt-feat-a")).unwrap();
    assert!(find("feat/a", None).unwrap_err().contains("already exists"));
}

#[test]
fn a_shell_or_a_sandbox_decides_who_may_be_started() {
    let scene = Scene::new(nobody, unopened);
    scene.app.caller.lock().unwrap().as_mut().unwrap().is_isolated = true;
    let given: Value = json!({"branch": "a", "task": "b", "agent": "pi"});
    assert!(scene.trial.call("task_start", given).unwrap_err().contains("You run in a sandbox"));
}
