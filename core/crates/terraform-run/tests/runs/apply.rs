//! A plan applied: what is looked at before it, and how it is followed to its end.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use futures::executor::block_on;
use overterm_platform::Folder;
use overterm_platform::process::ProcessId;
use overterm_terraform::apply::{Mark, Unfit};
use overterm_terraform::disk::Checkout;
use overterm_terraform_run::session::{Place, PlanNow, PlanRun, Session};
use overterm_terraform_run::{
    ApplyHow, ApplyNow, ApplyRun, Ask, Does, Moved, NotApplied, Now, Old, Ready, Runs, Scope,
    State, Stop, Unsaid, Unsaved, Yes,
};
use serde_json::{Value, json};

use crate::desk::{Desk, SECRET, eventually};

const ROOT: &str = "envs/dev";
const S3: &str =
    "terraform {\n  backend \"s3\" {\n    bucket = \"acme\"\n    key = \"net.tfstate\"\n  }\n}\n";
const LOCK: &str = "provider \"registry.terraform.io/acme/acme\" {\n  version = \"1.0.0\"\n}\n";
const SAVED: &str = "PK\u{3}\u{4}the plan";
const LONG: Duration = Duration::from_secs(20);
const NONE: Mark = Mark { is_production: false, is_writable: None };
const PRODUCTION: Mark = Mark { is_production: true, is_writable: None };

const STARTS: &str =
    r#"{"type":"apply_start","hook":{"resource":{"addr":"acme_disk.a"},"action":"create"}}"#;
const ONE: &str = "terraform apply ended with 1";
const DONE: &str = r#"{"type":"apply_complete","hook":{"resource":{"addr":"acme_disk.a"},"action":"create","elapsed_seconds":2}}"#;
const SUMMARY: &str =
    r#"{"type":"change_summary","changes":{"add":1,"change":0,"remove":0,"operation":"apply"}}"#;

fn plan_json(changes: &[(&str, Value)]) -> String {
    let mut plan = json!({
        "format_version": "1.2", "terraform_version": "1.17.1",
        "applyable": true, "complete": true, "errored": false,
        "prior_state": {"format_version": "1.0", "terraform_version": "1.17.0"},
        "resource_changes": [{
            "address": "acme_disk.a", "mode": "managed", "type": "acme_disk", "name": "a",
            "provider_name": "acme",
            "change": {"actions": ["create"], "before": null,
                "after": {"key": SECRET, "size": 1},
                "before_sensitive": false, "after_sensitive": {"key": true}}
        }]
    });
    for (name, value) in changes {
        plan[name] = value.clone();
    }
    plan.to_string()
}

/// A root with a plan of it.
struct Office {
    desk: Desk,
    runs: Runs,
    session: Session,
    checkout: Checkout,
    plan: PlanRun,
}

impl Office {
    fn new() -> Self {
        Self::with(&Ask::default(), NONE, &[])
    }

    fn with(ask: &Ask, mark: Mark, changes: &[(&str, Value)]) -> Self {
        let desk = Desk::launching();
        set_up(&desk, changes);
        let session = Session::default();
        let runs = desk.runs_of(&["bin"], &session);
        let plan = planned(&desk, &runs, &session, ask, mark);
        assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)), "{:?}", plan.now());
        Self { checkout: desk.open(), desk, runs, session, plan }
    }

    fn asks_as(&self, mark: Mark) -> Result<Ready, NotApplied> {
        self.asks(&|| mark, |_| {})
    }

    /// `Session::ready`, with what only the caller knows.
    fn asks(
        &self,
        mark: &(dyn Fn() -> Mark + Sync),
        change: impl FnOnce(&mut Now<'_>),
    ) -> Result<Ready, NotApplied> {
        let terraform = self.desk.find(&self.runs, ROOT);
        let mut now = now(&self.checkout, mark);
        change(&mut now);
        block_on(self.session.ready(&terraform, &self.plan, &now))
    }

    fn ready(&self) -> Ready {
        self.asks_as(NONE).unwrap()
    }

    fn applies(&self, ready: &Ready, yes: Yes<'_>) -> Result<ApplyRun, NotApplied> {
        block_on(ready.apply(&now(&self.checkout, &unmarked), yes))
    }

    fn applied(&self) -> ApplyRun {
        self.applies(&self.ready(), Yes::default()).unwrap()
    }

    /// Terraform says that it is at it, and goes on until it is told to.
    fn waits(&self, then: &str, exit: &str) {
        self.desk.says("apply.stdout", format!("{STARTS}\n"));
        self.desk.says("apply.then", then);
        self.desk.says("apply.hears", "");
        self.desk.says("apply.exit", exit);
    }

    fn go(&self) {
        self.desk.says("apply.go", "");
    }

    /// How often terraform was started to apply.
    fn count(&self) -> usize {
        let calls = self.desk.calls();
        calls.iter().filter(|call| call.all("argument").first() == Some(&"apply")).count()
    }

    fn kept(&self) -> PathBuf {
        self.desk.platform.folders().path(Folder::Support).join("terraform-applies")
    }

    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(self.kept()).into_iter().flatten().flatten();
        entries.map(|entry| entry.file_name().into_string().unwrap()).collect()
    }

    fn streams(&self) -> Vec<PathBuf> {
        let all = self.desk.platform.folders().path(Folder::Temporary).join("terraform-applies");
        fs::read_dir(all).into_iter().flatten().flatten().map(|entry| entry.path()).collect()
    }

    /// Whether a copy of the plan lies on the disk: on Windows, while terraform has it.
    fn has_a_copy(&self) -> bool {
        let files = self.streams().into_iter().flat_map(|folder| fs::read_dir(folder).unwrap());
        files.flatten().any(|file| file.file_name().to_string_lossy().starts_with("lent-"))
    }

    /// The app that has started them is gone, by what stands on the disk.
    fn leaves(&self) {
        for name in self.names() {
            if let Some((apply, _)) = name.split_once('@') {
                let gone = self.kept().join(format!("{apply}@4711.1.0.json"));
                fs::rename(self.kept().join(&name), gone).unwrap();
            }
        }
    }

    /// The next app, with what it finds.
    fn found(&self) -> (Session, Vec<ApplyRun>) {
        let session = Session::default();
        let runs = self.desk.runs_of(&["bin"], &session);
        session.find_applies(&runs, |_| {}).unwrap();
        let found = session.applies();
        (session, found)
    }

    fn change_marker(&self, change: impl FnOnce(&mut Value)) {
        let name = self.names().into_iter().find(|name| name.ends_with(".json")).unwrap();
        let path = self.kept().join(name);
        let mut marker = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(&mut marker);
        fs::write(path, marker.to_string()).unwrap();
    }

    fn launcher(&self) -> ProcessId {
        let mut launcher = None;
        self.change_marker(|marker| {
            launcher = marker["launcher"].as_str().unwrap().parse().ok();
        });
        launcher.unwrap()
    }

    /// Its launcher alone, and not terraform.
    fn kill_launcher(&self) {
        let launcher = self.launcher();
        let number = launcher.pid().to_string();
        let (program, words) = match cfg!(windows) {
            true => ("taskkill", vec!["/F", "/PID", &number]),
            false => ("/bin/kill", vec!["-9", &number]),
        };
        let killed = std::process::Command::new(program).args(words).output().unwrap();
        assert!(killed.status.success(), "{killed:?}");
        eventually("the launcher is gone", || !launcher.is_running());
    }
}

/// `envs/dev` with a plan that makes a disk, and a terraform that makes it.
fn set_up(desk: &Desk, changes: &[(&str, Value)]) {
    desk.root(ROOT, S3);
    desk.has("envs/dev/.terraform.lock.hcl", LOCK);
    desk.says("plan.out", SAVED);
    desk.says("plan.exit", "2");
    desk.says("show.stdout", plan_json(changes));
    desk.says("version.stdout", r#"{"terraform_version":"1.17.1"}"#);
    desk.says("apply.stdout", format!("{STARTS}\n{DONE}\n{SUMMARY}\n"));
}

fn unmarked() -> Mark {
    NONE
}

fn now<'n>(checkout: &'n Checkout, mark: &'n (dyn Fn() -> Mark + Sync)) -> Now<'n> {
    Now { checkout, mark, state_elsewhere: None, most_age: Now::MOST_AGE }
}

fn planned(desk: &Desk, runs: &Runs, session: &Session, ask: &Ask, mark: Mark) -> PlanRun {
    let (terraform, root) = (desk.find(runs, ROOT), desk.read(ROOT));
    let (checkout, workspace) = (desk.open().top().to_owned(), "default".to_owned());
    let place = Place { checkout, root: ROOT.to_owned(), workspace };
    block_on(session.plan(&terraform, &root, place, mark, ask)).unwrap()
}

#[track_caller]
fn ended(run: &ApplyRun) -> ApplyNow {
    let now = run.wait(LONG);
    assert!(now.end.is_some(), "it goes on");
    now
}

#[track_caller]
fn how(run: &ApplyRun) -> ApplyHow {
    ended(run).end.unwrap().how
}

#[test]
fn the_plan_that_was_shown_is_applied_once() {
    let office = Office::new();
    let ready = office.ready();
    let question = ready.question();
    assert_eq!(question.title, "Apply this plan to envs/dev?");
    assert_eq!((&question.typed, &question.moves), (&None, &None));
    let line = "terraform apply -input=false -json -lock=true -lock-timeout=10s (this plan)";
    assert!(question.lines.iter().any(|it| it == line), "{:?}", question.lines);
    assert_eq!(office.count(), 0, "a question starts nothing");

    let run = office.applies(&ready, Yes::default()).unwrap();
    let ApplyNow { progress, end } = ended(&run);
    let end = end.unwrap();
    assert_eq!((end.how, end.counts.unwrap().add, end.left_behind), (ApplyHow::Applied, 1, None));
    assert_eq!((progress.rows[0].state, progress.rows[0].seconds), (State::Done, Some(2)));
    assert!(progress.log.iter().any(|line| line == "Apply: 1 added, 0 changed, 0 destroyed."));

    let calls = office.desk.calls();
    let call =
        |name| calls.iter().find(|call| call.all("argument").first() == Some(&name)).unwrap();
    let (plan, apply) = (call("plan"), call("apply"));
    assert_eq!(
        apply.all("argument")[..5],
        ["apply", "-input=false", "-json", "-lock=true", "-lock-timeout=10s"]
    );
    assert_eq!(apply.all("argument").len(), 6);
    assert_eq!(apply.one("plan"), format!("{SAVED:?}"));
    assert_eq!(apply.one("folder"), plan.one("folder"));
    assert_eq!(apply.one("TF_WORKSPACE"), "default");
    assert_eq!(apply.all("variable"), plan.all("variable"));

    assert!(matches!(office.asks_as(NONE), Err(NotApplied::NoPlan)));
    assert!(matches!(office.applies(&ready, Yes::default()), Err(NotApplied::NoPlan)));
    assert_eq!(office.count(), 1);

    assert!(!office.names().is_empty() && office.session.applies().len() == 1);
    run.seen();
    assert_eq!((office.names(), office.streams()), (Vec::new(), Vec::new()));
    assert!(office.session.applies().is_empty());
}

#[test]
fn production_wants_the_name_and_a_mark_that_has_risen_another_plan() {
    let office = Office::with(&Ask::default(), PRODUCTION, &[]);
    let ready = office.asks_as(PRODUCTION).unwrap();
    assert_eq!(ready.question().typed.as_deref(), Some("envs/dev"));
    for typed in ["", "envs", "envs/dev "] {
        let refused = office.applies(&ready, Yes { typed, ..Yes::default() });
        assert!(matches!(refused, Err(NotApplied::OtherName)), "{typed:?}");
    }
    let only_planned = Mark { is_writable: Some(false), ..PRODUCTION };
    let refused = office.asks_as(only_planned).unwrap_err();
    assert!(matches!(refused, NotApplied::Unfit(Unfit::PlanOnly)));

    let refused = Office::new().asks_as(PRODUCTION).unwrap_err();
    assert!(matches!(refused, NotApplied::IsProductionNow));
}

/// What is looked at can take a minute, and a person marks a root meanwhile.
#[test]
fn the_mark_that_counts_is_the_last_one() {
    let office = Office::new();
    let ready = office.ready();
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let yes = Yes { typed: "envs/dev", to_the_move: true };
    let mut whys = Vec::new();
    // Marked before the first time that anybody asks, before the second, and so on.
    for before in 0.. {
        asked.store(0, Relaxed);
        let mark = || if asked.fetch_add(1, Relaxed) >= before { PRODUCTION } else { NONE };
        let applied = block_on(ready.apply(&now(&office.checkout, &mark), yes));
        let Err(refused) = applied else { break };
        whys.push(matches!(refused, NotApplied::MarkChanged));
        assert!(matches!(refused, NotApplied::IsProductionNow | NotApplied::MarkChanged));
        assert_eq!((office.count(), office.names().len()), (0, 0));
    }
    assert_eq!(whys, [false, false, true], "the last is right before it is let go");
}

#[test]
fn a_part_isnt_applied_to_production() {
    let some = Ask { scope: Scope::Only(vec!["acme_disk.a".to_owned()]), ..Ask::default() };
    let office = Office::with(&some, PRODUCTION, &[]);
    let refused = office.asks_as(PRODUCTION).unwrap_err();
    assert!(matches!(refused, NotApplied::Unfit(Unfit::Partial)));
    let ready = office.ready();
    let lines = &ready.question().lines;
    assert!(lines.iter().any(|line| line.starts_with("It is a part of the changes")));
}

#[test]
fn a_state_that_moves_on_is_agreed_to_by_itself() {
    let prior = json!({"format_version": "1.0", "terraform_version": "1.9.8"});
    let office = Office::with(&Ask::default(), NONE, &[("prior_state", prior)]);
    let ready = office.ready();
    assert!(ready.question().moves.is_some());
    assert!(matches!(office.applies(&ready, Yes::default()), Err(NotApplied::NotAgreed)));
    let run = office.applies(&ready, Yes { to_the_move: true, ..Yes::default() }).unwrap();
    assert_eq!(how(&run), ApplyHow::Applied);
}

#[test]
fn a_question_that_has_become_another_is_asked_again() {
    let office = Office::with(&Ask::default(), NONE, &[("prior_state", Value::Null)]);
    let ready = office.ready();
    let elsewhere = Now { state_elsewhere: Some("acme-2"), ..now(&office.checkout, &unmarked) };
    let refused = block_on(ready.apply(&elsewhere, Yes::default())).unwrap_err();
    let NotApplied::AskAgain(again) = refused else { panic!("{refused:?}") };
    assert_eq!(again.question().typed.as_deref(), Some("envs/dev"));
    assert_eq!(office.count(), 0);
    let yes = Yes { typed: "envs/dev", ..Yes::default() };
    assert_eq!(how(&block_on(again.apply(&elsewhere, yes)).unwrap()), ApplyHow::Applied);
}

#[test]
fn what_isnt_as_it_was_wants_another_plan() {
    type Change = fn(&Office);
    type Is = fn(&Moved) -> bool;
    let moved: [(Change, Is); 6] = [
        (|it| it.desk.has("envs/dev/.terraform.lock.hcl", "# none"), |it| *it == Moved::LockFile),
        (
            |it| fs::remove_file(it.desk.folder().join(".terraform.lock.hcl")).unwrap(),
            |it| *it == Moved::LockFile,
        ),
        (
            |it| it.desk.says("version.stdout", r#"{"terraform_version":"1.17.2"}"#),
            |it| matches!(it, Moved::Version { now, .. } if now == "1.17.2"),
        ),
        (
            |it| {
                it.desk.says("workspace-list.stdout", "  default\n* eu\n");
                it.desk.has("envs/dev/.terraform/environment", "eu");
            },
            |it| matches!(it, Moved::Workspace { now, .. } if now == "eu"),
        ),
        (
            |it| {
                it.desk.root(ROOT, &S3.replace("net.tfstate", "db.tfstate"));
            },
            |it| *it == Moved::Backend,
        ),
        // The same path, and another program by its size.
        (
            |it| {
                let program = it.desk.program("bin", "terraform");
                let mut bytes = fs::read(&program).unwrap();
                bytes.extend([0; 16]);
                fs::remove_file(&program).unwrap();
                fs::write(&program, bytes).unwrap();
            },
            |it| *it == Moved::Program,
        ),
    ];
    for (at, (change, is_it)) in moved.into_iter().enumerate() {
        let office = Office::new();
        let ready = office.ready();
        change(&office);
        let refused = office.applies(&ready, Yes::default()).unwrap_err();
        let NotApplied::Moved(what) = &refused else { panic!("{at}: {refused:?}") };
        assert!(is_it(what), "{at}: {what:?}");
        assert_eq!(office.count(), 0);
        assert!(office.names().is_empty());
    }
}

#[test]
fn a_plan_is_applied_in_its_own_folder_alone() {
    let office = Office::new();
    office.desk.root("envs/eu", S3);
    let terraform = office.desk.find(&office.runs, "envs/eu");
    let now = now(&office.checkout, &unmarked);
    let refused = block_on(office.session.ready(&terraform, &office.plan, &now)).unwrap_err();
    assert!(matches!(refused, NotApplied::Moved(Moved::Folder)), "{refused:?}");
}

#[test]
fn what_changed_while_it_was_planned_leaves_a_plan_to_read_and_no_more() {
    let desk = Desk::launching();
    set_up(&desk, &[]);
    desk.says("plan.then", "");
    let session = Session::default();
    let runs = desk.runs_of(&["bin"], &session);
    let plan = planned(&desk, &runs, &session, &Ask::default(), NONE);
    desk.waits("plan");
    desk.has("envs/dev/more.tf", "# more\n");
    desk.says("plan.go", "");
    assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)));
    let office = Office { checkout: desk.open(), desk, runs, session, plan };
    let refused = office.asks_as(NONE).unwrap_err();
    assert!(matches!(refused, NotApplied::Moved(Moved::Meanwhile)), "{refused:?}");
}

#[test]
fn another_environment_is_said_by_names_alone() {
    let office = Office::new();
    let environment =
        office.desk.environment(&["bin"]).with("AWS_SECRET_ACCESS_KEY", "acme-hunter3");
    let environment = environment.with("AWS_PROFILE", "acme-prod");
    let (platform, processes) = (&office.desk.platform, &office.desk.processes);
    let runs = Runs::new(platform, processes, &environment, &office.session);
    let terraform = office.desk.find(&runs, ROOT);
    let now = now(&office.checkout, &unmarked);
    let refused = block_on(office.session.ready(&terraform, &office.plan, &now));
    let refused = refused.unwrap_err();
    let said = refused.to_string();
    assert!(said.contains("(AWS_PROFILE, AWS_SECRET_ACCESS_KEY)"), "{said}");
    assert!(!format!("{refused:?}{said}").contains("hunter"));
}

#[test]
fn an_old_plan_isnt_applied() {
    let office = Office::new();
    let old = |refused: Result<Ready, NotApplied>| match refused.unwrap_err() {
        NotApplied::Old(old) => old,
        other => panic!("{other:?}"),
    };
    let aged = office.asks(&unmarked, |now| now.most_age = Duration::ZERO);
    assert!(matches!(old(aged), Old::Age(_)));
    office.desk.has("envs/dev/more.tf", "# more\n");
    assert_eq!(old(office.asks_as(NONE)), Old::Files);
    fs::remove_file(office.desk.folder().join("more.tf")).unwrap();
    // By what is in it: written again as it was, it is what was planned.
    office.desk.root(ROOT, S3);
    office.ready();

    let office = Office::new();
    office.session.state_was_written(office.plan.place(), None);
    assert_eq!(old(office.asks_as(NONE)), Old::State);
}

#[test]
fn a_look_is_accepted_into_the_state() {
    let drift = json!([{
        "address": "acme_disk.a", "mode": "managed", "type": "acme_disk", "name": "a",
        "provider_name": "acme", "change": {"actions": ["update"], "before": {"size": 1},
            "after": {"size": 2}, "before_sensitive": {}, "after_sensitive": {}}
    }]);
    let changes = [("resource_changes", json!([])), ("resource_drift", drift)];
    let ask = Ask { scope: Scope::Drift, ..Ask::default() };
    let office = Office::with(&ask, NONE, &changes);
    let ready = office.ready();
    assert_eq!(ready.question().button, "Accept");
    assert_eq!(how(&office.applies(&ready, Yes::default()).unwrap()), ApplyHow::Applied);
    assert!(office.desk.calls().iter().all(|call| !call.0.contains("argument -auto-approve")));
}

#[test]
fn an_error_is_its_summary_and_its_address() {
    let office = Office::new();
    let error = json!({"type": "diagnostic", "diagnostic": {"severity": "error",
        "summary": "No room for acme-hunter2", "detail": "key acme-hunter2 was refused",
        "address": "acme_disk.a"}});
    office.desk.says("apply.stdout", format!("{STARTS}\n{error}\n"));
    office.desk.says("apply.exit", "1");
    let run = office.applied();
    let now = ended(&run);
    let ApplyHow::Failed(why) = &now.end.as_ref().unwrap().how else { panic!("{:?}", now.end) };
    assert!(why.starts_with("No room for") && !why.contains(SECRET), "{why}");
    assert_eq!(now.progress.rows[0].state, State::Failed);
    assert!(!format!("{now:?}{run:?}").contains(SECRET));
    // Its state may be another all the same.
    let next = planned(&office.desk, &office.runs, &office.session, &Ask::default(), NONE);
    assert!(matches!(next.wait(LONG), PlanNow::Planned(_)));
}

#[test]
fn a_log_that_ends_too_soon_leaves_it_to_the_exit_code() {
    let office = Office::new();
    office.desk.says("apply.stdout", format!("{STARTS}\n{}", &DONE[..20]));
    let end = ended(&office.applied()).end.unwrap();
    assert_eq!((end.how, end.counts), (ApplyHow::Applied, None));
    assert!(end.left_behind.unwrap().contains("ends before that"));
}

/// The line belongs to the session: the person's variables have changed, and there are
/// other runs.
#[test]
fn other_runs_of_the_same_session_are_in_one_line() {
    let office = Office::new();
    office.waits(SUMMARY, "0");
    let run = office.applied();
    let environment = office.desk.environment(&["bin"]).with("AWS_PROFILE", "acme-prod");
    let (platform, processes) = (&office.desk.platform, &office.desk.processes);
    let runs = Runs::new(platform, processes, &environment, &office.session);
    let plan = planned(&office.desk, &runs, &office.session, &Ask::default(), NONE);
    assert!(matches!(plan.now(), PlanNow::Waiting(Some(who)) if who.does == Does::Apply));
    office.go();
    assert_eq!(how(&run), ApplyHow::Applied);
    assert!(plan.wait(LONG).is_over());
}

#[test]
fn it_is_followed_line_by_line() {
    let office = Office::new();
    office.waits(&format!("{DONE}\n{SUMMARY}\n"), "0");
    let run = office.applied();
    eventually("it is at it", || {
        run.read(|now| now.progress.count(State::Running) == 1 && now.end.is_none())
    });
    assert_eq!(office.has_a_copy(), cfg!(windows));
    let (applies, tests) = office.session.going();
    assert_eq!((&*applies[0].root, applies[0].outlives_the_app), (ROOT, true));
    assert!(tests.is_empty());
    run.seen();
    assert!(!office.names().is_empty(), "it isn't over");
    office.go();
    assert_eq!(how(&run), ApplyHow::Applied);
    assert!(office.session.going().0.is_empty() && !office.has_a_copy());
}

// Stopped

#[test]
fn a_stop_is_remembered_by_whoever_comes_after() {
    let office = Office::new();
    office.waits("", "1");
    let run = office.applied();
    office.desk.waits("apply");
    assert!(run.cut_off().is_none(), "nobody has stopped it");
    assert!(matches!(run.stop(), Stop::Asked));
    assert!(matches!(run.stop(), Stop::WasAsked));
    office.leaves();
    let (_session, found) = office.found();
    assert!(found[0].was_stopped() && matches!(found[0].stop(), Stop::WasAsked));
    assert_eq!(office.desk.heard("apply", 1), 1);
    assert!(!run.is_over());
    assert!(matches!(found[0].cut_off(), Some(Stop::Asked)));
    assert_eq!(office.desk.heard("apply", 2), 2);
    office.go();
    for run in [&run, &found[0]] {
        assert_eq!(how(run), ApplyHow::Stopped);
    }
    let in_no_state = |run: &ApplyRun| ended(run).end.unwrap().left_behind.unwrap();
    assert!(in_no_state(&found[0]).contains("in no state"));
    assert!(matches!(run.stop(), Stop::Over));
    // And by the one after that, who hasn't done it.
    office.leaves();
    let (_session, found) = office.found();
    assert!(in_no_state(&found[0]).contains("in no state"));
}

/// By an app that hasn't started it.
#[test]
fn one_stop_is_one_interrupt_of_an_apply_that_was_found() {
    let office = Office::new();
    office.waits("", "1");
    let run = office.applied();
    office.desk.waits("apply");
    office.leaves();
    let (_session, found) = office.found();
    assert!(matches!(found[0].stop(), Stop::Asked));
    assert_eq!(office.desk.heard("apply", 1), 1);
    office.go();
    assert_eq!((how(&run), how(&found[0])), (ApplyHow::Failed(ONE.to_owned()), ApplyHow::Stopped));
}

/// Pressed as its launcher is about to start it: terraform hears it, or never does a thing.
#[test]
fn a_stop_in_the_first_moments_isnt_lost() {
    for at_once in [true, false, false, false, false, false] {
        let office = Office::new();
        office.waits("", "1");
        let run = office.applied();
        let is_starting = || {
            let began = office.names().into_iter().find(|name| name.ends_with(".began"));
            began.is_some() || run.is_over()
        };
        while !at_once && !is_starting() {
            std::hint::spin_loop();
        }
        assert!(matches!(run.stop(), Stop::Asked));
        eventually("it is heard", || {
            let heard = office.desk.bin().join("apply.heard");
            heard.exists() || run.is_over()
        });
        office.go();
        let how = how(&run);
        let is_early = how == ApplyHow::NeverBegan("it was stopped before it had begun".into());
        assert!(is_early || how == ApplyHow::Stopped, "{how:?}");
    }
}

// Found again

#[test]
fn it_is_found_again_and_says_nothing_that_may_be_secret() {
    let office = Office::new();
    let output = json!({"type": "provision_progress", "hook": {"resource":
        {"addr": "acme_disk.a"}, "provisioner": "local-exec", "output": SECRET}});
    let error = json!({"type": "diagnostic", "diagnostic": {"severity": "error",
        "summary": format!("CREATE USER acme PASSWORD '{SECRET}'"), "detail": SECRET,
        "address": "acme_disk.a"}});
    office.waits(&format!("{error}\n"), "1");
    office.desk.says("apply.stdout", format!("{STARTS}\n{output}\n"));
    let run = office.applied();
    office.desk.waits("apply");
    office.leaves();
    let (session, found) = office.found();
    let [again] = &found[..] else { panic!("one") };
    assert!(again.is_found() && !run.is_found());
    assert_eq!((again.place(), again.began()), (run.place(), run.began()));
    eventually("it is followed", || {
        again.read(|now| now.progress.count(State::Running) == 1 && now.progress.held_back == 1)
    });
    assert_eq!(session.going().0.len(), 1);
    office.go();
    let now = ended(again);
    let ApplyHow::Failed(why) = &now.end.as_ref().unwrap().how else { panic!("{:?}", now.end) };
    assert!(why.contains("may have a secret"), "{why}");
    assert_eq!((now.progress.held_back, now.progress.rows[0].state), (2, State::Failed));
    assert!(!format!("{now:?}").contains(SECRET));
    assert!(again.all_it_said().unwrap().iter().any(|line| line.contains(SECRET)));
    // The one that has the plan masks it.
    assert!(!format!("{:?}", ended(&run)).contains(SECRET));
}

#[test]
fn an_end_that_nobody_has_seen_is_told_by_the_next_app() {
    let office = Office::new();
    assert_eq!(how(&office.applied()), ApplyHow::Applied);
    for _ in 0..2 {
        office.leaves();
        let (_session, found) = office.found();
        assert_eq!(how(&found[0]), ApplyHow::Applied);
    }
    office.leaves();
    let (session, found) = office.found();
    how(&found[0]);
    found[0].seen();
    assert!(session.applies().is_empty() && office.names().is_empty());
    assert!(office.streams().is_empty() && office.found().1.is_empty());
}

#[test]
fn a_plan_waits_for_one_that_was_found() {
    let office = Office::new();
    office.waits(SUMMARY, "0");
    let _run = office.applied();
    office.leaves();
    let session = Session::default();
    let runs = office.desk.runs_of(&["bin"], &session);
    // Nobody has looked for them yet.
    let plan = planned(&office.desk, &runs, &session, &Ask::default(), NONE);
    assert!(matches!(plan.now(), PlanNow::Waiting(Some(who)) if who.does == Does::Apply));
    let found = session.applies();
    office.go();
    assert_eq!(how(&found[0]), ApplyHow::Applied);
    assert!(plan.wait(LONG).is_over());
}

/// The app is killed, as by a crash, with an apply on its way.
#[test]
fn an_apply_goes_on_when_its_app_is_killed_and_the_next_one_finds_it() {
    let office = Office::new();
    office.waits(&format!("{DONE}\n{SUMMARY}\n"), "0");
    let other = office.desk.app();
    office.desk.waits("apply");
    assert!(office.found().1.is_empty(), "it is the other's");
    other.dies();
    let (_session, found) = office.found();
    assert!(!found[0].is_over() && office.has_a_copy() == cfg!(windows));
    office.go();
    let end = ended(&found[0]).end.unwrap();
    assert_eq!((end.how, end.counts.unwrap().add), (ApplyHow::Applied, 1));
    assert!(!office.has_a_copy(), "its launcher has deleted it");
    assert_eq!(office.count(), 1);
}

// Two apps

#[test]
fn two_apps_dont_apply_at_one_state() {
    let office = Office::new();
    let ready = office.ready();
    office.waits(&format!("{SUMMARY}\n"), "0");
    let other = office.desk.app();
    office.desk.waits("apply");
    let refused = office.asks_as(NONE).unwrap_err();
    let NotApplied::Elsewhere(place) = &refused else { panic!("{refused:?}") };
    assert_eq!(place, "envs/dev of acme");
    // Nor by a yes to a question that was asked before.
    let refused = office.applies(&ready, Yes::default()).unwrap_err();
    assert!(matches!(refused, NotApplied::Elsewhere(_)), "{refused:?}");
    assert_eq!((office.count(), office.streams().len()), (1, 1));

    // It quits, and what it leaves is followed here though nobody asks again.
    let (told, tells) = std::sync::mpsc::channel();
    office.session.find_applies(&office.runs, move |run| _ = told.send(run)).unwrap();
    assert!(office.session.applies().is_empty());
    other.quits();
    let found = tells.recv_timeout(LONG).unwrap();
    assert!(!found.is_over());
    assert!(matches!(office.asks_as(NONE), Err(NotApplied::Busy(_))));
    assert!(matches!(found.stop(), Stop::Asked));
    assert_eq!(office.desk.heard("apply", 1), 1);
    office.go();
    assert_eq!(how(&found), ApplyHow::Applied, "it was done before it could stop");
    assert!(matches!(office.asks_as(NONE), Err(NotApplied::Old(Old::State))));
}

/// Both have looked and found nobody. Then each writes itself down before it looks again.
#[test]
fn of_two_apps_that_come_at_the_same_moment_not_both_apply() {
    let office = Office::new();
    let ready = office.ready();
    office.waits(&format!("{SUMMARY}\n"), "0");
    let other = std::sync::OnceLock::new();
    // The last thing that is asked before ours is written down.
    let mark = || {
        other.get_or_init(|| office.desk.app());
        NONE
    };
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let last = || if asked.fetch_add(1, Relaxed) == 1 { mark() } else { NONE };
    let applied = block_on(ready.apply(&now(&office.checkout, &last), Yes::default()));
    assert!(other.get().is_some());
    assert!(matches!(applied, Err(NotApplied::Elsewhere(_))), "{applied:?}");
    office.desk.waits("apply");
    assert_eq!(office.count(), 1);
    office.go();
}

// Its launcher

#[test]
fn a_launcher_that_was_killed_leaves_terraform_followed_and_its_end_unknown() {
    let office = Office::new();
    office.waits(&format!("{DONE}\n{SUMMARY}\n"), "0");
    let run = office.applied();
    office.desk.waits("apply");
    office.kill_launcher();
    std::thread::sleep(Duration::from_millis(700));
    assert!(!run.is_over(), "terraform goes on");
    assert_eq!(office.has_a_copy(), cfg!(windows));
    office.go();
    let now = ended(&run);
    // All that it said is well, and nobody has its exit code.
    assert_eq!(now.progress.rows[0].state, State::Done);
    let end = now.end.unwrap();
    assert_eq!(end.how, ApplyHow::NotKnown(Unsaid::NotWrittenDown));
    assert!(end.left_behind.unwrap().contains("may still be locked"));
    assert!(!office.has_a_copy(), "whoever sees the end deletes it");
}

#[test]
fn an_app_that_goes_before_anything_starts_has_started_nothing() {
    let office = Office::new();
    how(&office.applied());
    for name in office.names().iter().filter(|name| !name.ends_with(".json")) {
        fs::remove_file(office.kept().join(name)).unwrap();
    }
    office.leaves();
    let (_session, found) = office.found();
    let ApplyHow::NeverBegan(why) = how(&found[0]) else { panic!("{:?}", found[0].now()) };
    assert!(why.contains("before it had started terraform"), "{why}");
}

/// Providers are nothing without terraform. A tunnel that a provisioner has opened is.
#[test]
fn what_it_leaves_running_is_named_and_goes_on() {
    let office = Office::new();
    office.desk.program("bin", "terraform-provider-acme_v1");
    office.desk.program("bin", "acme-tunnel");
    office.desk.says("apply.leaves", "terraform-provider-acme_v1\nacme-tunnel");
    let run = office.applied();
    let end = ended(&run).end.unwrap();
    assert_eq!(end.how, ApplyHow::Applied);
    let [left] = &end.still_running[..] else { panic!("{:?}", end.still_running) };
    assert!(left.starts_with("acme-tunnel"), "{left}");
    assert!(end.left_behind.unwrap().contains("It has left running: acme-tunnel"));
    let number = left.split("process ").nth(1).unwrap().trim_end_matches(')').parse().unwrap();
    let tunnel = ProcessId::of(number).unwrap();
    assert!(tunnel.is_running());
    let (program, words) = match cfg!(windows) {
        true => ("taskkill", ["/F", "/PID"]),
        false => ("/bin/kill", ["-9", "--"]),
    };
    let number = number.to_string();
    std::process::Command::new(program).args(words).arg(number).output().unwrap();
    eventually("it ends", || !tunnel.is_running());
}

// A state that couldn't be saved

fn diagnostic(summary: &str) -> Value {
    json!({"type": "diagnostic", "diagnostic": {"severity": "error", "summary": summary,
        "detail": "Running \"terraform apply\" again at this point will create a forked state"}})
}

#[test]
fn a_state_that_wasnt_saved_is_said_first_and_nothing_is_applied_before_it_is() {
    let office = Office::new();
    office.waits(&format!("{}\n", diagnostic("Failed to persist state to backend")), "1");
    let run = office.applied();
    office.desk.waits("apply");
    // After a Stop too, where it would only say that it has ended early.
    assert!(matches!(run.stop(), Stop::Asked));
    office.desk.has("envs/dev/errored.tfstate", "{}");
    office.go();
    let end = ended(&run).end.unwrap();
    assert_eq!(end.how, ApplyHow::Stopped);
    let file = office.desk.folder().join("errored.tfstate");
    let Some(Unsaved::File(found)) = &end.unsaved else { panic!("{:?}", end.unsaved) };
    assert_eq!(found.canonicalize().unwrap(), file.canonicalize().unwrap());
    let said = end.left_behind.unwrap();
    assert!(said.contains("“terraform state push errored.tfstate”"), "{said}");
    assert!(!said.contains("Plan it again"), "{said}");

    let other = planned(&office.desk, &office.runs, &office.session, &Ask::default(), NONE);
    other.wait(LONG);
    let office = Office { plan: other, ..office };
    let refused = office.asks_as(NONE).unwrap_err();
    assert!(matches!(refused, NotApplied::Unsaved { unsaved: Unsaved::File(_), .. }));
    assert!(refused.to_string().contains("state push errored.tfstate"));
    fs::remove_file(file).unwrap();
    office.ready();
}

/// Terraform couldn't write the file either: then what it says is the only copy there is.
#[test]
fn a_state_that_only_stands_in_its_words_isnt_thrown_away() {
    let office = Office::new();
    let dump = json!({"@message": "Emergency state dump", "type": "log",
        "state": {"version": 4, "secret": SECRET}});
    let said = [
        dump,
        diagnostic("Failed to save state"),
        diagnostic("Failed to create local state file"),
        diagnostic("Failed to persist state to backend"),
    ];
    let said: String = said.iter().map(|line| format!("{line}\n")).collect();
    office.desk.says("apply.stdout", said);
    office.desk.says("apply.exit", "1");
    let run = office.applied();
    assert!(!format!("{:?}", ended(&run)).contains(SECRET));
    let has_it = |run: &ApplyRun| {
        let end = ended(run).end.unwrap();
        let Some(Unsaved::Said(path)) = end.unsaved else { panic!("{:?}", end.unsaved) };
        assert!(fs::read_to_string(&path).unwrap().contains(SECRET));
        run.seen();
        assert!(path.exists(), "it is nowhere else");
        path
    };
    let path = has_it(&run);
    assert!(path.starts_with(office.kept()), "the other folder may be emptied: {path:?}");
    for folder in office.streams() {
        fs::remove_dir_all(folder).unwrap();
    }
    // The next app has it too, and applies nothing there.
    office.leaves();
    let (session, found) = office.found();
    has_it(&found[0]);
    let runs = office.desk.runs_of(&["bin"], &session);
    let plan = planned(&office.desk, &runs, &session, &Ask::default(), NONE);
    plan.wait(LONG);
    let terraform = office.desk.find(&runs, ROOT);
    let now = now(&office.checkout, &unmarked);
    let refused = block_on(session.ready(&terraform, &plan, &now)).unwrap_err();
    assert!(matches!(refused, NotApplied::Unsaved { unsaved: Unsaved::Said(_), .. }));
    found[0].state_was_saved();
    assert!(!path.exists() && office.names().is_empty());
    block_on(session.ready(&terraform, &plan, &now)).unwrap();
}

#[test]
fn a_crash_of_terraforms_is_no_failure_that_it_has_said() {
    let office = Office::new();
    office.desk.says("apply.stderr", format!("panic: runtime error, key {SECRET}\n"));
    office.desk.says("apply.exit", "11");
    let now = ended(&office.applied());
    let end = now.end.as_ref().unwrap();
    assert_eq!(end.how, ApplyHow::NotKnown(Unsaid::Crashed(11)));
    assert!(end.left_behind.as_ref().unwrap().contains("has crashed: it ended with 11"));
    assert!(!format!("{now:?}").contains(SECRET));
}

/// Of a long one only the end is read, and it may begin in the middle of a value.
#[test]
fn what_it_says_beside_its_stream_is_masked_from_a_lines_beginning() {
    let office = Office::new();
    let before = "x".repeat(40);
    let end = format!("{}\nError: Unknown flag\n", "y".repeat((16 << 10) - 28));
    // The part that is read begins within the secret.
    office.desk.says("apply.stderr", format!("{before}{SECRET}{end}"));
    office.desk.says("apply.stdout", "");
    office.desk.says("apply.exit", "1");
    let now = ended(&office.applied());
    assert_eq!(now.end.as_ref().unwrap().how, ApplyHow::Failed("Unknown flag".to_owned()));
    assert!(!format!("{now:?}").contains("hunter2"));

    // Without an error of terraform's it is the first line, and not half of one.
    let end = format!("{}\nno such flag\n", "y".repeat((16 << 10) - 18));
    let office = Office::new();
    office.desk.says("apply.stderr", format!("{before}{SECRET}{end}"));
    office.desk.says("apply.stdout", "");
    office.desk.says("apply.exit", "1");
    assert_eq!(how(&office.applied()), ApplyHow::Failed("no such flag".to_owned()));

    let office = Office::new();
    office.desk.says("apply.stderr", format!("no such flag, {SECRET}\n"));
    office.desk.says("apply.stdout", "");
    office.desk.says("apply.exit", "1");
    let ApplyHow::Failed(why) = how(&office.applied()) else { panic!("it has failed") };
    assert!(why.starts_with("no such flag, ") && !why.contains(SECRET), "{why}");
}

#[test]
fn only_the_plan_that_was_shown_is_there_to_apply() {
    let office = Office::new();
    // The marker, and all that is beside it, holds nothing of the plan's.
    how(&office.applied());
    for name in office.names() {
        let kept = fs::read_to_string(office.kept().join(name)).unwrap();
        assert!(!kept.contains(SECRET) && !kept.contains("AWS"), "{kept}");
    }
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::PermissionsExt as _;

    use overterm_platform::process::Signal;
    use overterm_platform::sealed::SealedError;

    use super::*;

    impl Office {
        /// Terraform says that it is at it, and does `script` after that.
        fn does(&self, script: &str) {
            self.desk.does("apply", &format!("echo '{STARTS}'; {script}"));
        }

        fn has(&self, name: &str) -> bool {
            self.desk.bin().join(name).exists()
        }
    }

    /// Who sends it is the app, and nobody hands it on.
    #[test]
    fn one_stop_is_one_interrupt_and_the_apps_own() {
        let office = Office::new();
        office.desk.hears("apply");
        let run = office.applied();
        eventually("it can hear", || office.has("ready"));
        for _ in 0..3 {
            run.stop();
        }
        assert_eq!(office.desk.interrupts(1), 1);
        assert!(matches!(run.cut_off(), Some(Stop::Asked)));
        assert_eq!(office.desk.interrupts(2), 2);
        office.desk.says("go", "");
        assert_eq!(how(&run), ApplyHow::Stopped);
    }

    /// Somebody had the file open while terraform wrote it, and writes to it later.
    #[test]
    fn a_plan_whose_bytes_have_changed_isnt_applied() {
        let desk = Desk::launching();
        set_up(&desk, &[]);
        desk.does(
            "plan",
            r#"for word in "$@"; do case $word in -out=*) out=${word#-out=};; esac; done
            printf 'PK\003\004the plan' > "$out"
            /usr/bin/perl -e 'setpgrp; open my $plan, ">>", shift; open my $file, ">", "holds";
                close $file; for (1..1500) { last if -e "change"; select undef, undef, undef, 0.02 }
                print $plan "and more"; close $plan; open $file, ">", "changed"' "$out" \
                > /dev/null 2>&1 < /dev/null &
            wait_for holds; exit 2"#,
        );
        let session = Session::default();
        let runs = desk.runs_of(&["bin"], &session);
        let plan = planned(&desk, &runs, &session, &Ask::default(), NONE);
        assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)), "{:?}", plan.now());
        let office = Office { checkout: desk.open(), desk, runs, session, plan };
        let ready = office.ready();
        office.desk.says("change", "");
        eventually("it has changed", || office.has("changed"));
        let refused = office.applies(&ready, Yes::default()).unwrap_err();
        assert!(matches!(refused, NotApplied::File(SealedError::Changed)), "{refused:?}");
        assert_eq!((office.count(), office.names().len()), (0, 0));
    }

    /// Without its launcher, too. On Windows nobody can press the key for it then.
    #[test]
    fn a_terraform_without_its_launcher_hears_a_stop() {
        let office = Office::new();
        office.waits("", "1");
        let run = office.applied();
        office.desk.waits("apply");
        office.kill_launcher();
        assert!(matches!(run.stop(), Stop::Asked));
        assert_eq!(office.desk.heard("apply", 1), 1);
        office.go();
        assert!(matches!(how(&run), ApplyHow::NotKnown(_)));
    }

    #[test]
    fn a_plan_waits_for_it_and_hears_that_the_state_was_written() {
        let office = Office::new();
        office.waits(SUMMARY, "0");
        let other = planned(&office.desk, &office.runs, &office.session, &Ask::default(), NONE);
        other.wait(LONG);
        let run = office.applied();
        let waits = planned(&office.desk, &office.runs, &office.session, &Ask::default(), NONE);
        let PlanNow::Waiting(Some(who)) = waits.now() else { panic!("{:?}", waits.now()) };
        assert_eq!(who.does, Does::Apply);
        let office = Office { plan: other, ..office };
        assert!(matches!(office.asks_as(NONE), Err(NotApplied::Busy(_))));
        // Its plan says how it is by then.
        office.desk.does("plan", "echo > planning; wait_for plan-go; exit 2");
        office.go();
        assert_eq!(how(&run), ApplyHow::Applied);
        eventually("its turn", || office.has("planning"));
        eventually(
            "it is told",
            || matches!(waits.now(), PlanNow::Running(progress) if progress.was_overtaken),
        );
        office.desk.says("plan-go", "");
        waits.wait(LONG);
        assert!(matches!(office.asks_as(NONE), Err(NotApplied::Old(Old::State))));
    }

    #[test]
    fn one_that_is_killed_has_neither_failed_nor_gone_well() {
        let office = Office::new();
        office.does("kill -9 $$");
        assert_eq!(how(&office.applied()), ApplyHow::NotKnown(Unsaid::Killed));
    }

    #[test]
    fn a_restart_of_the_computer_is_said() {
        let office = Office::new();
        office.waits("", "0");
        let run = office.applied();
        office.desk.waits("apply");
        // As it would stand there after one: another run of the computer, nobody that has
        // its number, and nothing written down.
        let launcher = office.launcher();
        office.desk.processes.signal_session(&launcher, Signal::Kill).unwrap();
        assert_eq!(how(&run), ApplyHow::NotKnown(Unsaid::NotWrittenDown));
        office.change_marker(|marker| marker["boot"] = json!("another"));
        office.leaves();
        let (_session, found) = office.found();
        let end = ended(&found[0]).end.unwrap();
        assert_eq!(end.how, ApplyHow::NotKnown(Unsaid::Restarted));
        let said = end.left_behind.unwrap();
        assert!(said.contains("started again") && said.contains("Plan it again"), "{said}");
    }

    #[test]
    fn a_full_disk_cuts_its_words_and_not_its_end() {
        let office = Office::new();
        // As far as it goes: a file of this program may have 1 KB.
        office.does(&format!(
            "trap '' XFSZ; ulimit -f 1; n=0; while [ $n -lt 200 ]; do echo '{DONE}' 2>/dev/null; \
             n=$((n+1)); done; echo '{SUMMARY}' 2>/dev/null; exit 0"
        ));
        let end = ended(&office.applied()).end.unwrap();
        assert_eq!((end.how, end.counts), (ApplyHow::Applied, None));
        assert!(end.left_behind.is_some());
    }

    /// Nor has the launcher room for a line: whoever has started it sees its own code.
    #[test]
    fn an_end_that_cannot_be_written_down_is_seen_by_the_app_that_is_there() {
        for (code, expected) in [("0", ApplyHow::Applied), ("1", ApplyHow::Failed(ONE.to_owned()))]
        {
            let office = Office::new();
            office.waits("", code);
            let run = office.applied();
            office.desk.waits("apply");
            let set = |mode| fs::set_permissions(office.kept(), fs::Permissions::from_mode(mode));
            set(0o500).unwrap();
            office.go();
            let how = how(&run);
            set(0o700).unwrap();
            assert_eq!(how, expected);
            office.leaves();
            let (_session, found) = office.found();
            assert_eq!(super::how(&found[0]), ApplyHow::NotKnown(Unsaid::NotWrittenDown));
        }
    }

    #[test]
    fn a_log_that_is_taken_away_leaves_how_it_ended() {
        let office = Office::new();
        office.waits(SUMMARY, "1");
        let run = office.applied();
        office.desk.waits("apply");
        for folder in office.streams() {
            fs::remove_dir_all(folder).unwrap();
        }
        office.go();
        assert!(matches!(how(&run), ApplyHow::Failed(_)));
        office.leaves();
        let (_session, found) = office.found();
        assert_eq!(how(&found[0]), ApplyHow::Failed(ONE.to_owned()));
        assert!(found[0].all_it_said().is_err());
    }

    #[test]
    fn what_cannot_be_written_down_never_begins() {
        let office = Office::new();
        let ready = office.ready();
        fs::create_dir_all(office.kept()).unwrap();
        let set = |mode| fs::set_permissions(office.kept(), fs::Permissions::from_mode(mode));
        set(0o500).unwrap();
        let refused = office.applies(&ready, Yes::default()).unwrap_err();
        set(0o700).unwrap();
        assert!(matches!(refused, NotApplied::Kept(_)), "{refused:?}");
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!((office.count(), office.streams().len()), (0, 0));
        assert!(office.session.applies().is_empty());
        // The plan is still there.
        assert_eq!(how(&office.applies(&ready, Yes::default()).unwrap()), ApplyHow::Applied);
    }

    #[test]
    fn only_this_user_reads_what_it_says() {
        let office = Office::new();
        how(&office.applied());
        for folder in office.streams() {
            let mode =
                |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&folder), 0o700);
            assert_eq!(mode(&folder.join("stdout")), 0o600);
        }
    }
}
