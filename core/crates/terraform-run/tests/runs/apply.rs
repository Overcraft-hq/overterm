//! A plan applied: what is looked at before it, and how it is followed to its end.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use futures::executor::block_on;
use overterm_platform::Folder;
use overterm_terraform::apply::{Mark, Unfit};
use overterm_terraform::disk::Checkout;
use overterm_terraform_run::session::{Place, PlanNow, PlanRun, Session};
use overterm_terraform_run::{
    ApplyHow, ApplyNow, ApplyRun, Ask, Moved, NotApplied, Now, Old, Ready, Runs, Scope, State, Yes,
};
use serde_json::{Value, json};

use crate::desk::{Desk, SECRET};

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
        desk.root(ROOT, S3);
        desk.has("envs/dev/.terraform.lock.hcl", LOCK);
        desk.says("plan.out", SAVED);
        desk.says("plan.exit", "2");
        desk.says("show.stdout", plan_json(changes));
        desk.says("version.stdout", r#"{"terraform_version":"1.17.1"}"#);
        desk.says("apply.stdout", format!("{STARTS}\n{DONE}\n{SUMMARY}\n"));
        let (runs, session) = (desk.runs(&["bin"]), Session::default());
        let plan = planned(&desk, &runs, &session, ask, mark);
        assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)), "{:?}", plan.now());
        Self { checkout: desk.open(), desk, runs, session, plan }
    }

    /// `Session::ready`, with the root as it is now.
    fn asks(&self, change: impl FnOnce(&mut Now<'_>)) -> Result<Ready, NotApplied> {
        let (terraform, root) = (self.desk.find(&self.runs, ROOT), self.desk.read(ROOT));
        let mut now = now(&self.checkout, &root);
        change(&mut now);
        block_on(self.session.ready(&terraform, &self.plan, &now))
    }

    fn ready(&self) -> Ready {
        self.asks(|_| {}).unwrap()
    }

    fn applies(&self, ready: &Ready, yes: Yes<'_>) -> Result<ApplyRun, NotApplied> {
        let root = self.desk.read(ROOT);
        block_on(ready.apply(&now(&self.checkout, &root), yes))
    }

    fn applied(&self) -> ApplyRun {
        self.applies(&self.ready(), Yes::default()).unwrap()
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
}

fn now<'n>(checkout: &'n Checkout, root: &'n overterm_terraform::disk::Root) -> Now<'n> {
    Now { checkout, root, mark: NONE, state_elsewhere: None, most_age: Now::MOST_AGE }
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
    let line = "terraform apply -input=false -json -lock=true -lock-timeout=60s (this plan)";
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
        ["apply", "-input=false", "-json", "-lock=true", "-lock-timeout=60s"]
    );
    assert_eq!(apply.all("argument").len(), 6);
    assert_eq!(apply.one("plan"), format!("{SAVED:?}"));
    assert_eq!(apply.one("folder"), plan.one("folder"));
    assert_eq!(apply.one("TF_WORKSPACE"), "default");
    assert_eq!(apply.all("variable"), plan.all("variable"));

    assert!(matches!(office.asks(|_| {}), Err(NotApplied::NoPlan)));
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
    let ready = office.asks(|now| now.mark = PRODUCTION).unwrap();
    assert_eq!(ready.question().typed.as_deref(), Some("envs/dev"));
    for typed in ["", "envs", "envs/dev "] {
        let refused = office.applies(&ready, Yes { typed, ..Yes::default() });
        assert!(matches!(refused, Err(NotApplied::OtherName)), "{typed:?}");
    }
    let only_planned = Mark { is_writable: Some(false), ..PRODUCTION };
    let refused = office.asks(|now| now.mark = only_planned).unwrap_err();
    assert!(matches!(refused, NotApplied::Unfit(Unfit::PlanOnly)));

    let office = Office::new();
    let ready = office.ready();
    let refused = office.asks(|now| now.mark = PRODUCTION).unwrap_err();
    assert!(matches!(refused, NotApplied::IsProductionNow));
    // Marked while the question was open.
    let (root, checkout) = (office.desk.read(ROOT), &office.checkout);
    let marked = Now { mark: PRODUCTION, ..now(checkout, &root) };
    let yes = Yes { typed: "envs/dev", to_the_move: true };
    let refused = block_on(ready.apply(&marked, yes)).unwrap_err();
    assert!(matches!(refused, NotApplied::IsProductionNow));
    assert_eq!(office.count(), 0);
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
    let (root, checkout) = (office.desk.read(ROOT), &office.checkout);
    let elsewhere = Now { state_elsewhere: Some("acme-2"), ..now(checkout, &root) };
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
    let moved: [(Change, Is); 5] = [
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
fn another_environment_is_said_by_names_alone() {
    let office = Office::new();
    let environment =
        office.desk.environment(&["bin"]).with("AWS_SECRET_ACCESS_KEY", "acme-hunter3");
    let environment = environment.with("AWS_PROFILE", "acme-prod");
    let runs = Runs::new(&office.desk.platform, &office.desk.processes, &environment);
    let (terraform, root) = (office.desk.find(&runs, ROOT), office.desk.read(ROOT));
    let refused =
        block_on(office.session.ready(&terraform, &office.plan, &now(&office.checkout, &root)));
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
    let aged = office.asks(|now| now.most_age = Duration::ZERO);
    assert!(matches!(old(aged), Old::Age(_)));
    office.desk.has("envs/dev/more.tf", "# more\n");
    assert_eq!(old(office.asks(|_| {})), Old::Files);
    fs::remove_file(office.desk.folder().join("more.tf")).unwrap();
    // By what is in it: written again as it was, it is what was planned.
    office.desk.root(ROOT, S3);
    office.ready();

    let office = Office::new();
    office.session.state_was_written(office.plan.place(), None);
    assert_eq!(old(office.asks(|_| {})), Old::State);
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

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::PermissionsExt as _;

    use overterm_platform::process::{ProcessId, Signal};
    use overterm_terraform_run::{Does, Stop, Unsaid};

    use super::*;
    use crate::desk::eventually;

    impl Office {
        /// Terraform says that it is at it, and does `script` after that.
        fn does(&self, script: &str) {
            self.desk.does("apply", &format!("echo '{STARTS}'; {script}"));
        }

        fn has(&self, name: &str) -> bool {
            self.desk.bin().join(name).exists()
        }

        fn go(&self) {
            self.desk.says("go", "");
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

        fn found(&self) -> (Session, Vec<ApplyRun>) {
            let session = Session::default();
            // Of another app, whose runs have their own line.
            let runs = self.desk.runs(&["bin"]);
            let found = session.find_applies(&runs).unwrap();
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

        fn kill_launcher(&self) {
            let launcher = self.launcher();
            let number = launcher.to_string();
            let number = number.split('.').next().unwrap();
            let killed = std::process::Command::new("/bin/kill").args(["-9", number]).status();
            assert!(killed.unwrap().success());
            eventually("the launcher is gone", || !launcher.is_running());
        }
    }

    #[test]
    fn it_is_followed_line_by_line() {
        let office = Office::new();
        office.does(&format!("wait_for go; echo '{DONE}'; echo '{SUMMARY}'"));
        let run = office.applied();
        eventually("it is at it", || {
            run.read(|now| now.progress.count(State::Running) == 1 && now.end.is_none())
        });
        let (applies, tests) = office.session.going();
        assert_eq!((&*applies[0].root, applies[0].outlives_the_app), (ROOT, true));
        assert!(tests.is_empty());
        run.seen();
        assert!(!office.names().is_empty(), "it isn't over");
        office.go();
        assert_eq!(how(&run), ApplyHow::Applied);
        assert!(office.session.going().0.is_empty());
    }

    #[test]
    fn a_stop_is_remembered_by_whoever_comes_after() {
        let office = Office::new();
        office.desk.hears("apply");
        let run = office.applied();
        eventually("it can hear", || office.has("ready"));
        assert!(run.cut_off().is_none(), "nobody has stopped it");
        assert!(matches!(run.stop(), Stop::Asked));
        assert!(matches!(run.stop(), Stop::WasAsked));
        office.leaves();
        let (_session, found) = office.found();
        assert!(found[0].was_stopped() && matches!(found[0].stop(), Stop::WasAsked));
        assert_eq!(office.desk.interrupts(1), 1);
        assert!(!run.is_over());
        assert!(matches!(found[0].cut_off(), Some(Stop::Asked)));
        assert_eq!(office.desk.interrupts(2), 2);
        office.go();
        for run in [&run, &found[0]] {
            assert_eq!(how(run), ApplyHow::Stopped);
        }
        assert!(ended(&found[0]).end.unwrap().left_behind.unwrap().contains("in no state"));
        assert!(matches!(run.stop(), Stop::Over));
    }

    /// Without its launcher, too, and by an app that hasn't started it.
    #[test]
    fn one_stop_is_one_interrupt_of_an_apply_that_was_found() {
        for is_launcher_there in [true, false] {
            let office = Office::new();
            office.desk.hears("apply");
            let run = office.applied();
            eventually("it can hear", || office.has("ready"));
            if !is_launcher_there {
                office.kill_launcher();
            }
            office.leaves();
            let (_session, found) = office.found();
            assert!(matches!(found[0].stop(), Stop::Asked));
            assert_eq!(office.desk.interrupts(1), 1, "{is_launcher_there}");
            office.go();
            assert!(ended(&run).end.is_some() && ended(&found[0]).end.is_some());
        }
    }

    #[test]
    fn it_is_found_again_and_says_nothing_that_may_be_secret() {
        let office = Office::new();
        let output = json!({"type": "provision_progress", "hook": {"resource":
            {"addr": "acme_disk.a"}, "provisioner": "local-exec", "output": SECRET}});
        let error = json!({"type": "diagnostic", "diagnostic": {"severity": "error",
            "summary": "No room", "detail": SECRET, "address": "acme_disk.a"}});
        office.does(&format!("echo '{output}'; echo > ready; wait_for go; echo '{error}'; exit 1"));
        let run = office.applied();
        eventually("it has said it", || office.has("ready"));
        assert!(office.found().1.is_empty(), "its app runs");
        office.leaves();
        let (session, found) = office.found();
        let [again] = &found[..] else { panic!("one") };
        assert!(again.is_found() && !run.is_found());
        assert_eq!((again.place(), again.began()), (run.place(), run.began()));
        assert!(office.found().1.is_empty(), "it is somebody's again");
        eventually("it is followed", || {
            again.read(|now| now.progress.count(State::Running) == 1 && now.progress.held_back == 1)
        });
        assert_eq!(session.going().0.len(), 1);
        office.go();
        let now = ended(again);
        assert_eq!(now.end.as_ref().unwrap().how, ApplyHow::Failed("No room".to_owned()));
        assert_eq!(now.progress.held_back, 2);
        assert!(!format!("{now:?}").contains(SECRET));
        assert!(again.held_back().unwrap().iter().any(|line| line.contains(SECRET)));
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
    fn a_plan_waits_for_it_and_hears_that_the_state_was_written() {
        let office = Office::new();
        office.does(&format!("wait_for go; echo '{SUMMARY}'"));
        let other = planned(&office.desk, &office.runs, &office.session, &Ask::default(), NONE);
        other.wait(LONG);
        let run = office.applied();
        let waits = planned(&office.desk, &office.runs, &office.session, &Ask::default(), NONE);
        let PlanNow::Waiting(Some(who)) = waits.now() else { panic!("{:?}", waits.now()) };
        assert_eq!(who.does, Does::Apply);
        let terraform = office.desk.find(&office.runs, ROOT);
        let root = office.desk.read(ROOT);
        let busy =
            block_on(office.session.ready(&terraform, &other, &now(&office.checkout, &root)));
        assert!(matches!(busy, Err(NotApplied::Busy(_))));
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
        let old = block_on(office.session.ready(&terraform, &other, &now(&office.checkout, &root)));
        assert!(matches!(old, Err(NotApplied::Old(Old::State))), "{old:?}");
    }

    #[test]
    fn a_plan_waits_for_one_that_was_found() {
        let office = Office::new();
        office.does(&format!("wait_for go; echo '{SUMMARY}'"));
        let _run = office.applied();
        office.leaves();
        let (session, runs) = (Session::default(), office.desk.runs(&["bin"]));
        let found = session.find_applies(&runs).unwrap();
        let plan = planned(&office.desk, &runs, &session, &Ask::default(), NONE);
        assert!(matches!(plan.now(), PlanNow::Waiting(Some(who)) if who.does == Does::Apply));
        office.go();
        assert_eq!(how(&found[0]), ApplyHow::Applied);
        assert!(plan.wait(LONG).is_over());
    }

    #[test]
    fn a_launcher_that_was_killed_leaves_terraform_followed_and_its_end_unknown() {
        let office = Office::new();
        office.does(&format!("echo $$ > ready; wait_for go; echo '{DONE}'; echo '{SUMMARY}'"));
        let run = office.applied();
        eventually("it runs", || office.has("ready"));
        office.kill_launcher();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!run.is_over(), "terraform goes on");
        office.go();
        let now = ended(&run);
        // All that it said is well, and nobody has its exit code.
        assert_eq!(now.progress.rows[0].state, State::Done);
        let end = now.end.unwrap();
        assert_eq!(end.how, ApplyHow::NotKnown(Unsaid::NotWrittenDown));
        assert!(end.left_behind.unwrap().contains("may still be locked"));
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
        office.does("echo > ready; wait_for go");
        let run = office.applied();
        eventually("it runs", || office.has("ready"));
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

    #[test]
    fn a_log_that_is_taken_away_leaves_how_it_ended() {
        let office = Office::new();
        office.does(&format!("echo > ready; wait_for go; echo '{SUMMARY}'; exit 3"));
        let run = office.applied();
        eventually("it runs", || office.has("ready"));
        for folder in office.streams() {
            fs::remove_dir_all(folder).unwrap();
        }
        office.go();
        assert!(matches!(how(&run), ApplyHow::Failed(_)));
        office.leaves();
        let (_session, found) = office.found();
        assert_eq!(how(&found[0]), ApplyHow::Failed("terraform apply ended with 3".to_owned()));
        assert!(found[0].held_back().is_err());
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
        for name in office.names() {
            let kept = fs::read_to_string(office.kept().join(name)).unwrap();
            assert!(!kept.contains(SECRET) && !kept.contains("AWS"), "{kept}");
        }
    }
}
