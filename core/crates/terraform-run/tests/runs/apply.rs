//! A plan applied: what is looked at before it, and how it is followed to its end.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use futures::executor::block_on;
use overterm_platform::Folder;
use overterm_platform::process::ProcessId;
use overterm_terraform::apply::Unfit;
use overterm_terraform::carried::Carried;
use overterm_terraform::disk::Checkout;
use overterm_terraform::marked::{Answer, Judged, Mark, Unknown, Why};
use overterm_terraform_run::session::{Place, PlanNow, PlanRun, Session};
use overterm_terraform_run::{
    ApplyHow, ApplyNow, ApplyRun, Ask, Does, Moved, NotApplied, Now, Old, Ready, Runs, Scope,
    State, Stop, Unsaid, Unsaved, Yes,
};
use serde_json::{Value, json};

use crate::desk::{Desk, SECRET, eventually, free};

const ROOT: &str = "envs/dev";
const S3: &str =
    "terraform {\n  backend \"s3\" {\n    bucket = \"acme\"\n    key = \"net.tfstate\"\n  }\n}\n";
const LOCK: &str = "provider \"registry.terraform.io/acme/acme\" {\n  version = \"1.0.0\"\n}\n";
const SAVED: &str = "PK\u{3}\u{4}the plan";
/// As terraform saves one: with a lineage, a serial and an end.
const STATE: &str =
    r#"{"version":4,"serial":7,"lineage":"0b1c-acme","resources":[{"secret":"acme-hunter2"}]}"#;
const LONG: Duration = Duration::from_secs(20);
const NONE: Mark = Mark { is_production: false, is_not_known: false, is_writable: None };
const PRODUCTION: Mark = Mark { is_production: true, is_not_known: false, is_writable: None };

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

    /// With this for the root's configuration.
    fn of(config: &str) -> Self {
        Self::set_up(&Ask::default(), NONE, &[], config)
    }

    fn with(ask: &Ask, mark: Mark, changes: &[(&str, Value)]) -> Self {
        Self::set_up(ask, mark, changes, S3)
    }

    fn set_up(ask: &Ask, mark: Mark, changes: &[(&str, Value)], config: &str) -> Self {
        let desk = Desk::launching();
        set_up(&desk, changes);
        desk.root(ROOT, config);
        let session = Session::default();
        let runs = desk.runs_of(&["bin"], &session);
        let plan = planned(&desk, &runs, &session, ask, mark);
        assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)), "{:?}", plan.now());
        Self { checkout: desk.open(), desk, runs, session, plan }
    }

    fn asks_as(&self, mark: Mark) -> Result<Ready, NotApplied> {
        self.asks(&|| judged(mark), |_| {})
    }

    /// `Session::ready`, with what only the caller knows.
    fn asks(
        &self,
        judged: &(dyn Fn() -> Judged + Sync),
        change: impl FnOnce(&mut Now<'_>),
    ) -> Result<Ready, NotApplied> {
        let terraform = self.desk.find(&self.runs, ROOT);
        let mut now = now(&self.checkout, judged);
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

    /// The next app, with what it finds at its start.
    fn found(&self) -> (Session, Vec<ApplyRun>) {
        let session = Session::default();
        let runs = self.desk.runs_of(&["bin"], &session);
        drop(session.find_applies(&runs, |_| {}).unwrap());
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

    /// Which process terraform is, once its launcher has written it down: that may be a
    /// moment after terraform runs.
    fn began(&self) -> ProcessId {
        let read = || {
            let began = self.names().into_iter().find(|name| name.ends_with(".began"))?;
            fs::read_to_string(self.kept().join(began)).ok()?.trim().parse().ok()
        };
        eventually("it is written down which process terraform is", || read().is_some());
        read().unwrap()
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

fn error(summary: &str) -> String {
    let detail = "Running \"terraform apply\" again at this point will create a forked state";
    let said = json!({"type": "diagnostic", "diagnostic": {"severity": "error",
        "summary": summary, "detail": detail}});
    format!("{said}\n")
}

/// What terraform says at its end when it was asked to stop.
fn halted() -> String {
    error("execution halted")
}

/// The state, which couldn't be saved anywhere else.
fn dump(state: &str) -> String {
    format!("{{\"@message\":\"Emergency state dump\",\"type\":\"log\",\"state\":{state}}}\n")
}

/// What `mark` is told by, for a person who has marked this root or none.
fn judged(mark: Mark) -> Judged {
    let answer = match mark {
        Mark { is_not_known: true, .. } => Answer::NotKnown(Unknown::Workspace),
        Mark { is_production: true, .. } => Answer::Marked(Why::Set),
        _ => Answer::NotMarked { unseen: Vec::new() },
    };
    Judged { answer, is_writable: mark.is_writable, has_marks: mark != NONE }
}

fn unmarked() -> Judged {
    judged(NONE)
}

fn now<'n>(checkout: &'n Checkout, judged: &'n (dyn Fn() -> Judged + Sync)) -> Now<'n> {
    Now { checkout, judged, carried: &|| None, state_elsewhere: None, most_age: Now::MOST_AGE }
}

fn planned(desk: &Desk, runs: &Runs, session: &Session, ask: &Ask, mark: Mark) -> PlanRun {
    let (terraform, root) = (desk.find(runs, ROOT), desk.read(ROOT));
    let (checkout, workspace) = (desk.open().top().to_owned(), "default".to_owned());
    let place = Place { checkout, root: ROOT.to_owned(), workspace };
    block_on(session.plan(&terraform, &root, place, mark, ask, free())).unwrap()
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
    let ApplyNow { progress, end, .. } = ended(&run);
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
    let words = "since it was planned this root counts as production (production: set by hand in \
                 terraform.roots): plan it again";
    assert_eq!(refused.to_string(), words);
    let not_known = Mark { is_not_known: true, ..PRODUCTION };
    let refused = Office::new().asks_as(not_known).unwrap_err();
    assert!(refused.to_string().contains("(may be production: which workspace"), "{refused}");
}

/// The yes was to other words, whenever they became others.
#[test]
fn a_mark_that_is_said_otherwise_is_asked_about_again() {
    let office = Office::with(&Ask::default(), PRODUCTION, &[]);
    let ready = office.asks_as(PRODUCTION).unwrap();
    let yes = Yes { typed: "envs/dev", ..Yes::default() };
    let by_account = || Judged {
        answer: Answer::Marked(Why::Account("123456789012".to_owned())),
        ..judged(PRODUCTION)
    };
    let refused = block_on(ready.apply(&now(&office.checkout, &by_account), yes));
    let Err(NotApplied::AskAgain(again)) = refused else { panic!("{refused:?}") };
    let lines = &again.question().lines;
    assert!(lines.contains(&"Production: account 123456789012".to_owned()), "{lines:?}");
    // At whichever look it is another one, up to the last, just before terraform is let go.
    let is_last = |look: usize| {
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let changes = || match asked.fetch_add(1, Relaxed) {
            before if before < look => judged(PRODUCTION),
            _ => by_account(),
        };
        let refused = block_on(ready.apply(&now(&office.checkout, &changes), yes)).unwrap_err();
        assert!(
            matches!(refused, NotApplied::AskAgain(_) | NotApplied::MarkChanged),
            "{refused:?}"
        );
        assert_eq!(office.count(), 0);
        matches!(refused, NotApplied::MarkChanged)
    };
    assert!((1..10).any(is_last));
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
        let mark = || judged(if asked.fetch_add(1, Relaxed) >= before { PRODUCTION } else { NONE });
        let applied = block_on(ready.apply(&now(&office.checkout, &mark), yes));
        let Err(refused) = applied else { break };
        whys.push(matches!(refused, NotApplied::MarkChanged));
        assert!(matches!(refused, NotApplied::IsProductionNow(_) | NotApplied::MarkChanged));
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
                // By another name first, as whoever installs one does. The one that is there
                // may be a link to what was built.
                let program = it.desk.terraform().program().to_owned();
                let new = program.with_extension("new");
                fs::copy(&program, &new).unwrap();
                let mut file = fs::File::options().append(true).open(&new).unwrap();
                std::io::Write::write_all(&mut file, &[0; 16]).unwrap();
                drop(file);
                fs::rename(new, program).unwrap();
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

fn brings_one() -> Option<Carried> {
    Some(Carried::default())
}

/// The lock file says nothing of a program that came with the repository.
#[test]
fn what_the_repository_brings_is_what_it_was_at_the_plan() {
    let office = Office::new();
    let asked = office.asks(&unmarked, |now| now.carried = &brings_one);
    let Err(NotApplied::Moved(why)) = asked else { panic!("{asked:?}") };
    assert_eq!(why, Moved::Carried);
    // While the person was asked, too.
    let ready = office.ready();
    let now = Now { carried: &brings_one, ..now(&office.checkout, &unmarked) };
    let refused = block_on(ready.apply(&now, Yes::default())).unwrap_err();
    assert!(refused.to_string().ends_with("has changed since the plan: plan again"), "{refused}");
    assert_eq!(office.count(), 0);

    // It brought something then, and brings the same or nothing.
    let terraform = office.desk.find(&office.runs, ROOT);
    let (root, place) = (office.desk.read(ROOT), office.plan.place().clone());
    let look = Box::new(|| Ok(brings_one()));
    let ask = Ask::default();
    let plan = office.session.plan(&terraform, &root, place, NONE, &ask, look);
    let plan = block_on(plan).unwrap();
    assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)));
    let asks = |carried: &(dyn Fn() -> Option<Carried> + Sync)| {
        let now = Now { carried, ..now };
        block_on(office.session.ready(&terraform, &plan, &now)).err()
    };
    assert!(asks(&brings_one).is_none());
    assert!(matches!(asks(&|| None), Some(NotApplied::Moved(Moved::Carried))));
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

/// The disk was full, or it was a script that never started terraform.
#[test]
fn a_zero_alone_doesnt_say_that_it_was_applied() {
    for said in [format!("{STARTS}\n{}", &DONE[..20]), format!("{STARTS}\n{DONE}\n"), String::new()]
    {
        let office = Office::new();
        office.desk.says("apply.stdout", &said);
        let end = ended(&office.applied()).end.unwrap();
        assert_eq!((end.how, end.counts), (ApplyHow::NotKnown(Unsaid::NotSaid), None), "{said}");
        let left_behind = end.left_behind.unwrap();
        assert!(left_behind.contains("never said that it was done"), "{left_behind}");
        // So its state may not have been saved either.
        assert_eq!(end.unsaved, Some(Unsaved::NotKnown(None)));
        assert!(is_in_the_way(&office, &office.desk.checkout()).is_some());
    }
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
    // On a computer that starts all of this in a job it may not.
    let outlives = office.desk.processes.can_outlive_the_app();
    assert_eq!((&*applies[0].root, applies[0].outlives_the_app), (ROOT, outlives));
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
    office.waits(&halted(), "1");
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
    let in_no_state = |run: &ApplyRun| {
        let end = ended(run).end.unwrap();
        assert_eq!(end.unsaved, None);
        end.left_behind.unwrap()
    };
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
    office.waits(&halted(), "1");
    let run = office.applied();
    office.desk.waits("apply");
    office.leaves();
    let (_session, found) = office.found();
    assert!(matches!(found[0].stop(), Stop::Asked));
    assert_eq!(office.desk.heard("apply", 1), 1);
    office.go();
    let halted = ApplyHow::Failed("execution halted".to_owned());
    assert_eq!((how(&run), how(&found[0])), (halted, ApplyHow::Stopped));
}

/// Pressed as its launcher is about to start it: terraform hears it, or never does a thing.
#[test]
fn a_stop_in_the_first_moments_isnt_lost() {
    for at_once in [true, false, false, false, false, false] {
        let office = Office::new();
        office.waits(&halted(), "1");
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
    let NotApplied::Elsewhere(elsewhere) = &refused else { panic!("{refused:?}") };
    assert_eq!(elsewhere.place, "envs/dev of acme");
    assert!(!elsewhere.is_ours && elsewhere.is_sure && elsewhere.machine.is_none());
    assert!(refused.to_string().starts_with("another Overterm is applying at this state, in envs"));
    // Nor by a yes to a question that was asked before.
    let refused = office.applies(&ready, Yes::default()).unwrap_err();
    assert!(matches!(refused, NotApplied::Elsewhere(_)), "{refused:?}");
    assert_eq!((office.count(), office.streams().len()), (1, 1));

    // It quits, and what it leaves is followed here though nobody asks again.
    let (told, tells) = std::sync::mpsc::channel();
    let finding = office.session.find_applies(&office.runs, move |run| _ = told.send(run));
    let _finding = finding.unwrap();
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
        unmarked()
    };
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let last = || if asked.fetch_add(1, Relaxed) == 1 { mark() } else { unmarked() };
    let applied = block_on(ready.apply(&now(&office.checkout, &last), Yes::default()));
    assert!(other.get().is_some());
    assert!(matches!(applied, Err(NotApplied::Elsewhere(_))), "{applied:?}");
    office.desk.waits("apply");
    assert_eq!(office.count(), 1);
    office.go();
}

/// It had none when this one looked, and nobody plans or applies here meanwhile.
#[test]
fn an_apply_that_another_app_begins_later_is_found_when_that_ends() {
    let office = Office::new();
    let (told, tells) = std::sync::mpsc::channel();
    let finding = office.session.find_applies(&office.runs, move |run| _ = told.send(run));
    let _finding = finding.unwrap();
    std::thread::sleep(Duration::from_millis(300));
    office.waits(&format!("{SUMMARY}\n"), "0");
    let other = office.desk.app();
    office.desk.waits("apply");
    std::thread::sleep(Duration::from_millis(700));
    assert!(office.session.applies().is_empty(), "it is the other's");
    other.dies();
    let found = tells.recv_timeout(LONG).unwrap();
    office.go();
    assert_eq!(how(&found), ApplyHow::Applied);
}

/// Another worktree has the same root, and the settings don't say where its state is.
#[test]
fn a_state_that_the_settings_dont_tell_is_probably_the_twins() {
    const PG: &str = "terraform {\n  backend \"pg\" {}\n}\n";
    let office = Office::new();
    office.desk.root(ROOT, PG);
    let twin = office.desk.checkout().with_file_name("acme-2");
    fs::create_dir_all(twin.join(ROOT)).unwrap();
    fs::write(twin.join(ROOT).join("main.tf"), PG).unwrap();
    let replan = |office: Office| {
        let (desk, runs, session) = (&office.desk, &office.runs, &office.session);
        let plan = planned(desk, runs, session, &Ask::default(), NONE);
        assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)));
        Office { plan, ..office }
    };
    let office = replan(office);
    let lines = office.ready().question().lines.clone();
    assert!(lines.iter().any(|line| line.contains("another worktree")), "{lines:?}");

    office.waits(&format!("{SUMMARY}\n"), "0");
    let run = office.applied();
    office.desk.waits("apply");
    let checkout = Checkout::open(&twin, &office.desk.home()).unwrap();
    let terraform = {
        let folder = checkout.top().join(ROOT);
        block_on(office.runs.find(&folder, overterm_terraform_run::Asked::default())).unwrap()
    };
    let (top, workspace) = (checkout.top().to_owned(), "default".to_owned());
    let place = Place { checkout: top, root: ROOT.to_owned(), workspace };
    let root = checkout.root(ROOT).unwrap();
    let ask = Ask::default();
    let plan = block_on(office.session.plan(&terraform, &root, place, NONE, &ask, free())).unwrap();
    assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)), "it is in no line with the other");
    let now = now(&checkout, &unmarked);
    let refused = block_on(office.session.ready(&terraform, &plan, &now)).unwrap_err();
    let NotApplied::Elsewhere(elsewhere) = &refused else { panic!("{refused:?}") };
    assert!(elsewhere.is_ours && !elsewhere.is_sure);
    let refused = refused.to_string();
    assert!(refused.contains("don't say whether it is at this state"), "{refused}");
    assert!(refused.contains("of the same name, in envs/dev of acme: wait"), "{refused}");
    office.go();
    how(&run);
    let ready = block_on(office.session.ready(&terraform, &plan, &now)).unwrap();
    assert_eq!(ready.question().title, "Apply this plan to envs/dev?");
}

#[test]
fn what_cannot_be_read_of_another_apply_blocks() {
    let office = Office::new();
    fs::create_dir_all(office.kept()).unwrap();
    let odd = office.kept().join("abc@4711.1.0.json");
    fs::write(&odd, "no JSON").unwrap();
    let refused = office.asks_as(NONE).unwrap_err();
    assert!(matches!(refused, NotApplied::Unseen(_)), "{refused:?}");
    assert!(refused.to_string().contains("abc@4711.1.0.json"), "{refused}");
    fs::remove_file(odd).unwrap();
    office.ready();
}

/// A home that two computers share: the number of a process there says nothing here.
#[test]
fn an_apply_of_another_computer_blocks_with_its_name() {
    let office = Office::new();
    let ready = office.ready();
    how(&office.applied());
    office.change_marker(|marker| {
        marker["machine"] = json!("another");
        marker["machine_name"] = json!("acme-desk");
    });
    // It had begun, and nobody has written down how it ended. What it said is there.
    for name in office.names() {
        match name.split_once('@') {
            Some((apply, _)) => {
                let began = office.kept().join(format!("{apply}.outcome.began"));
                fs::write(began, "starting\n").unwrap();
            }
            None => fs::remove_file(office.kept().join(name)).unwrap(),
        }
    }
    for folder in office.streams() {
        fs::remove_dir_all(folder).unwrap();
    }
    office.leaves();
    let (session, found) = office.found();
    assert!(found.is_empty() && office.names().len() == 2);
    let runs = office.desk.runs_of(&["bin"], &session);
    let plan = planned(&office.desk, &runs, &session, &Ask::default(), NONE);
    plan.wait(LONG);
    let terraform = office.desk.find(&runs, ROOT);
    let now = now(&office.checkout, &unmarked);
    let refused = || block_on(session.ready(&terraform, &plan, &now)).unwrap_err();
    let NotApplied::Elsewhere(elsewhere) = refused() else { panic!("{:?}", refused()) };
    let said = elsewhere.to_string();
    assert!(said.contains("on the computer acme-desk") && said.contains(".json"), "{said}");
    let question = elsewhere.if_it_is_gone().unwrap();
    assert!(question.contains("acme-desk, on 20") && question.contains("a backup"), "{question}");

    // It is gone, the person says. How the apply has ended nobody knows then.
    session.its_computer_is_gone(&runs, &elsewhere).unwrap();
    let [run] = &session.applies()[..] else { panic!("it is this Overterm's now") };
    assert_eq!(how(run), ApplyHow::NotKnown(Unsaid::NotWrittenDown));
    // It may have written the state, whatever became of it.
    assert!(matches!(refused(), NotApplied::Old(_)), "{:?}", refused());
    assert!(is_in_the_way(&office, &office.desk.checkout()).is_some());
    run.state_was_saved().unwrap();
    assert_eq!(is_in_the_way(&office, &office.desk.checkout()), None);
    drop(ready);
}

/// It had ended there, and nobody here could say that its state is saved.
#[test]
fn an_unsaved_state_of_a_computer_that_is_gone_can_be_seen_to() {
    let office = Office::new();
    office.desk.says("apply.stdout", format!("{STARTS}\n{}", error("Failed to serialize state")));
    office.desk.says("apply.exit", "1");
    how(&office.applied());
    office.change_marker(|marker| {
        marker["machine"] = json!("another");
        marker["machine_name"] = json!("acme-desk");
    });
    office.leaves();
    let refused = refusal(&office, &twin(&office)).unwrap();
    let NotApplied::Elsewhere(elsewhere) = &refused else { panic!("{refused:?}") };
    assert!(elsewhere.unsaved.is_some());
    assert!(refused.to_string().contains("on the computer acme-desk"), "{refused}");
    let (session, _) = office.found();
    let runs = office.desk.runs_of(&["bin"], &session);
    session.its_computer_is_gone(&runs, elsewhere).unwrap();
    let applies = session.applies();
    assert_eq!(ended(&applies[0]).end.unwrap().unsaved, Some(Unsaved::Lost));
    applies[0].state_was_saved().unwrap();
    assert_eq!(is_in_the_way(&office, &twin(&office)), None);
}

/// Whoever is told waits for the thread that ends the looking.
#[test]
fn the_looking_ends_though_who_is_told_waits_for_that() {
    let office = Office::new();
    let (told, tells) = std::sync::mpsc::channel::<()>();
    let (goes_on, may_go_on) = std::sync::mpsc::channel::<()>();
    let may_go_on = std::sync::Mutex::new(may_go_on);
    let session = Session::default();
    let runs = office.desk.runs_of(&["bin"], &session);
    let finding = session.find_applies(&runs, move |_| {
        told.send(()).unwrap();
        may_go_on.lock().unwrap().recv_timeout(LONG).unwrap();
    });
    let finding = finding.unwrap();
    let run = office.applied();
    tells.recv_timeout(LONG).unwrap();
    drop(finding);
    goes_on.send(()).unwrap();
    how(&run);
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
    assert_eq!(end.unsaved, None, "its last words come after the state is saved");
    assert!(end.left_behind.unwrap().contains("may still be locked"));
    assert!(!office.has_a_copy(), "whoever sees the end deletes it");
}

/// An apply that is a script: it starts this one, which says that it is at it and waits, and
/// ends with `exit` at once.
fn leaves_behind(name: &str, exit: &str) -> (Office, ApplyRun) {
    let office = Office::new();
    if name != "terraform" {
        office.desk.program("bin", name);
    }
    office.desk.says("apply.stdout", "");
    office.desk.says("apply.leaves", format!("{name} behind"));
    office.desk.says("apply.exit", exit);
    office.desk.says("behind.stdout", format!("{STARTS}\n"));
    office.desk.says("behind.then", format!("{DONE}\n{SUMMARY}\n"));
    office.desk.says("behind.hears", "");
    let run = office.applied();
    office.desk.waits("behind");
    // Longer than it takes to look what runs. Whatever the one behind has inherited, a plan
    // that is open for one: the launcher doesn't wait for it, and tells who was left.
    std::thread::sleep(Duration::from_millis(1_200));
    assert!(!office.launcher().is_running(), "it waits for something: {:?}", office.names());
    (office, run)
}

/// By its number, as the stand-in has written it down.
fn behind(office: &Office) -> ProcessId {
    let calls = office.desk.calls();
    let call = calls.iter().find(|call| call.all("argument") == ["behind"]).unwrap();
    ProcessId::of(call.one("process").parse().unwrap()).unwrap()
}

/// This one alone.
fn kill(process: &ProcessId) {
    let number = process.pid().to_string();
    let (program, words) = match cfg!(windows) {
        true => ("taskkill", ["/F", "/PID"]),
        false => ("/bin/kill", ["-9", "--"]),
    };
    let killed = std::process::Command::new(program).args(words).arg(number).output().unwrap();
    assert!(killed.status.success(), "{killed:?}");
    eventually("it is gone", || !process.is_running());
}

#[test]
fn a_terraform_behind_a_script_that_has_ended_holds_its_state() {
    for (name, exit) in [("terraform", "0"), ("terraform-1.17.1", "0"), ("terraform-1.17.1", "1")] {
        let (office, run) = leaves_behind(name, exit);
        assert!(!run.is_over(), "terraform goes on");
        assert_eq!(office.session.going().0.len(), 1, "it is asked about before quitting");
        // Whoever plans there waits for it, and nobody applies.
        let next = planned(&office.desk, &office.runs, &office.session, &Ask::default(), NONE);
        assert!(matches!(next.now(), PlanNow::Waiting(Some(who)) if who.does == Does::Apply));
        let other = Session::default();
        let runs = office.desk.runs_of(&["bin"], &other);
        let next_apps = planned(&office.desk, &runs, &other, &Ask::default(), NONE);
        assert!(matches!(next_apps.now(), PlanNow::Waiting(Some(who)) if who.does == Does::Apply));
        kill(&behind(&office));
        let end = ended(&run).end.unwrap();
        assert_eq!(end.how, ApplyHow::NotKnown(Unsaid::NotWrittenDown), "{name} {exit}");
        assert_eq!(end.unsaved, Some(Unsaved::NotKnown(None)));
        assert!(office.session.going().0.is_empty());
        assert!(!office.has_a_copy(), "terraform had the plan open until now");
        assert!(is_in_the_way(&office, &office.desk.checkout()).is_some());
    }
}

/// Its last words are its own, whatever the script ended with.
#[test]
fn one_behind_a_script_is_applied_once_it_says_so() {
    for exit in ["0", "1"] {
        let (office, run) = leaves_behind("terraform-1.17.1", exit);
        // By the next app too.
        office.leaves();
        let (session, found) = office.found();
        std::thread::sleep(Duration::from_millis(1_200));
        assert!(!found[0].is_over() && session.going().0.len() == 1);
        office.desk.says("behind.go", "");
        for run in [&run, &found[0]] {
            let end = ended(run).end.unwrap();
            assert_eq!((end.how, end.counts.unwrap().add), (ApplyHow::Applied, 1), "{exit}");
            assert_eq!((end.unsaved, end.left_behind), (None, None));
        }
        let refused = refusal(&office, &office.desk.checkout());
        assert!(refused.is_none(), "{refused:?}");
    }
}

/// It ends while no app is there, and the next one finds only the script's exit code.
#[test]
fn one_behind_a_script_that_ended_unseen_is_applied_too() {
    for exit in ["0", "1"] {
        let (office, run) = leaves_behind("terraform-1.17.1", exit);
        let kept = office.names().into_iter().map(|name| {
            let path = office.kept().join(&name);
            let text = fs::read(&path).unwrap();
            (name, text)
        });
        let kept: Vec<_> = kept.collect();
        office.desk.says("behind.go", "");
        ended(&run);
        // As it was when terraform still ran.
        for name in office.names() {
            fs::remove_file(office.kept().join(name)).unwrap();
        }
        kept.into_iter()
            .for_each(|(name, text)| fs::write(office.kept().join(name), text).unwrap());
        office.leaves();
        let (_session, found) = office.found();
        let end = ended(&found[0]).end.unwrap();
        assert_eq!((end.how, end.unsaved), (ApplyHow::Applied, None), "{exit}");
    }
}

/// On Windows nobody can, and that is said before anybody presses.
#[test]
fn one_behind_a_script_is_stopped_where_it_can_be() {
    let (office, run) = leaves_behind("terraform-1.17.1", "0");
    let why = run.now().out_of_reach;
    if cfg!(windows) {
        let named = format!("terraform-1.17.1.exe (process {})", behind(&office).pid());
        assert!(why.unwrap().contains(&named));
        assert!(matches!(run.stop(), Stop::NotHeard(None)));
        assert!(!run.was_stopped());
    } else {
        assert_eq!(why, None);
        assert!(matches!(run.stop(), Stop::Asked));
        assert_eq!(office.desk.heard("behind", 1), 1);
    }
    office.desk.says("behind.go", "");
    let now = ended(&run);
    assert_eq!((now.end.unwrap().how, now.out_of_reach), (ApplyHow::Applied, None));
}

/// The first interrupt ends the script alone. Its launcher waits for terraform then, and the
/// second is for that one: it isn't said to be asked while nobody hears.
#[test]
fn one_behind_a_script_hears_the_second_interrupt() {
    let office = Office::new();
    office.desk.says("apply.stdout", "");
    office.desk.says("apply.leaves", "terraform behind");
    office.desk.says("apply.hangs", "");
    office.desk.says("behind.stdout", format!("{STARTS}\n"));
    office.desk.says("behind.then", format!("{DONE}\n{SUMMARY}\n"));
    office.desk.says("behind.hears", "");
    let run = office.applied();
    office.desk.waits("behind");
    assert!(matches!(run.stop(), Stop::Asked));
    assert_eq!(office.desk.heard("behind", 1), 1);
    eventually("the script is no more", || office.began() == behind(&office));
    assert!(office.launcher().is_running() && !run.is_over());
    // By the next app too, which only finds it.
    office.leaves();
    let (_session, found) = office.found();
    assert!(matches!(found[0].cut_off(), Some(Stop::Asked)));
    assert_eq!(office.desk.heard("behind", 2), 2);
    assert!(matches!(run.cut_off(), Some(Stop::Asked)));
    assert_eq!(office.desk.heard("behind", 3), 3);
    office.desk.says("behind.go", "");
    for run in [&run, &found[0]] {
        assert_eq!(how(run), ApplyHow::NotKnown(Unsaid::NotWrittenDown));
        assert!(matches!(run.cut_off(), Some(Stop::Over)));
    }
}

/// A provisioner may leave whatever it likes, and by whatever name.
#[test]
fn a_terraform_that_a_provisioner_has_left_holds_nothing() {
    let error = error("No room for it");
    for (said, exit) in [(format!("{STARTS}\n{DONE}\n{SUMMARY}\n"), "0"), (error, "1")] {
        let office = Office::new();
        office.desk.program("bin", "terraform-1.17.1");
        office.desk.says("apply.stdout", said);
        office.desk.says("apply.leaves", "terraform-1.17.1 behind");
        office.desk.says("behind.then", "");
        office.desk.says("apply.exit", exit);
        let end = ended(&office.applied()).end.unwrap();
        office.desk.waits("behind");
        let left = behind(&office);
        assert!(left.is_running(), "it isn't waited for");
        assert_eq!(matches!(end.how, ApplyHow::Applied), exit == "0", "{:?}", end.how);
        assert_eq!(matches!(end.how, ApplyHow::Failed(_)), exit == "1", "{:?}", end.how);
        let named = format!("(process {})", left.pid());
        assert!(end.still_running[0].ends_with(&named), "{:?}", end.still_running);
        assert!(office.session.going().0.is_empty());
        let refused = refusal(&office, &office.desk.checkout());
        assert!(refused.is_none(), "{refused:?}");
        kill(&left);
    }
}

/// A shell's copy of itself, which has terraform's name only once it has started that.
#[cfg(unix)]
#[test]
fn a_script_that_puts_terraform_in_the_background_is_seen() {
    let office = Office::new();
    office.desk.program("bin", "terraform-1.17.1");
    office.desk.does("apply", "(/bin/sleep 0.8; exec ./terraform-1.17.1 behind) & exit 0");
    office.desk.says("behind.stdout", format!("{STARTS}\n"));
    office.desk.says("behind.then", format!("{DONE}\n{SUMMARY}\n"));
    let run = office.applied();
    office.desk.waits("behind");
    std::thread::sleep(Duration::from_millis(700));
    assert!(!run.is_over());
    office.desk.says("behind.go", "");
    assert_eq!(how(&run), ApplyHow::Applied);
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
    kill(&tunnel);
}

// A state that couldn't be saved

/// Planned anew by a session of its own, there: `None` where nothing is in the way.
fn refusal(office: &Office, checkout: &std::path::Path) -> Option<NotApplied> {
    let session = Session::default();
    let runs = office.desk.runs_of(&["bin"], &session);
    let checkout = Checkout::open(checkout, &office.desk.home()).unwrap();
    let asked = overterm_terraform_run::Asked::default();
    let terraform = block_on(runs.find(&checkout.top().join(ROOT), asked)).unwrap();
    let (top, workspace) = (checkout.top().to_owned(), "default".to_owned());
    let place = Place { checkout: top, root: ROOT.to_owned(), workspace };
    let root = checkout.root(ROOT).unwrap();
    let ask = Ask::default();
    let plan = block_on(session.plan(&terraform, &root, place, NONE, &ask, free())).unwrap();
    assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)), "{:?}", plan.now());
    let now = now(&checkout, &unmarked);
    block_on(session.ready(&terraform, &plan, &now)).err()
}

/// What is said of a state there that isn't saved.
fn is_in_the_way(office: &Office, checkout: &std::path::Path) -> Option<String> {
    match refusal(office, checkout) {
        None => None,
        Some(NotApplied::Unsaved(way)) => Some(way),
        Some(other) => panic!("{other:?}"),
    }
}

/// Another worktree of the same repository, with the same state.
fn twin(office: &Office) -> PathBuf {
    let twin = office.desk.checkout().with_file_name("acme-2");
    fs::create_dir_all(twin.join(ROOT)).unwrap();
    fs::write(twin.join(ROOT).join("main.tf"), S3).unwrap();
    twin
}

/// Its state isn't saved, whichever way that is: nobody plans or applies there before the
/// person has said that it is, and nothing of it is thrown away.
#[track_caller]
fn is_unsaved(office: &Office, run: &ApplyRun) -> (Unsaved, String) {
    let now = ended(run);
    assert!(!format!("{now:?}").contains(SECRET));
    let end = now.end.unwrap();
    let is_noted = office.names().iter().any(|name| name.ends_with(".state"));
    assert!(is_noted, "every Overterm sees it by the time that the end is told");
    let said = end.left_behind.unwrap();
    assert!(said.contains("“terraform workspace select default”"), "{said}");
    assert!(!said.to_lowercase().contains("plan again"), "{said}");
    assert!(!said.contains("Plan it again"), "{said}");
    assert!(said.contains("workspace default"), "{said}");
    let before = office.names();
    run.seen();
    assert_eq!(office.names(), before, "it is still needed");
    for checkout in [office.desk.checkout(), twin(office)] {
        assert!(is_in_the_way(office, &checkout).is_some(), "{checkout:?}");
    }
    (end.unsaved.expect("it isn't saved"), said)
}

#[test]
fn a_state_in_a_file_is_said_first_after_a_stop_too() {
    let office = Office::new();
    let said =
        [halted(), error("Failed to save state"), error("Failed to persist state to backend")];
    office.waits(&said.concat(), "1");
    let run = office.applied();
    office.desk.waits("apply");
    assert!(matches!(run.stop(), Stop::Asked));
    office.desk.has("envs/dev/errored.tfstate", STATE);
    office.go();
    assert_eq!(how(&run), ApplyHow::Stopped);
    let (unsaved, said) = is_unsaved(&office, &run);
    let file = office.desk.folder().join("errored.tfstate");
    let Unsaved::File(found, _) = unsaved else { panic!("{unsaved:?}") };
    assert_eq!(found.canonicalize().unwrap(), file.canonicalize().unwrap());
    let push =
        "“terraform workspace select default” and then “terraform state push errored.tfstate”";
    assert!(said.contains(push), "{said}");
    // Not pushed yet, or not deleted: the next one may need the place.
    let still_there = run.state_was_saved().unwrap_err();
    assert_eq!(still_there.canonicalize().unwrap(), file.canonicalize().unwrap());
    assert!(is_in_the_way(&office, &twin(&office)).is_some());
    // Pushed and deleted, and still to be said.
    fs::remove_file(&file).unwrap();
    assert!(is_in_the_way(&office, &twin(&office)).is_some());
    run.state_was_saved().unwrap();
    assert!(office.names().is_empty());
    for checkout in [office.desk.checkout(), twin(&office)] {
        assert_eq!(is_in_the_way(&office, &checkout), None);
    }
}

/// What says to which workspace a state is to be pushed.
#[track_caller]
fn gives_no_command(said: &str) {
    for misleading in ["workspace select", "state push", "workspace default", "workspace eu"] {
        assert!(!said.contains(misleading), "{said}");
    }
}

/// One that somebody's terminal has left: nobody has written that down, and it is seen in
/// its own folder. Whose it is nobody knows.
#[test]
fn a_file_that_lies_there_blocks_whoever_has_left_it() {
    let office = Office::new();
    let head = "lineage 0b1c-acme, serial 7, 1 resource.";
    for (state, words) in [(STATE, head), ("{\"version\":4,", "don't push it")] {
        office.desk.has("envs/dev/errored.tfstate", state);
        let refused = office.asks_as(NONE).unwrap_err();
        assert!(matches!(refused, NotApplied::Unsaved(_)));
        assert!(refused.to_string().contains(words), "{refused}");
        gives_no_command(&refused.to_string());
    }
    fs::remove_file(office.desk.folder().join("errored.tfstate")).unwrap();
    office.ready();
}

/// The checkout's disk is full: terraform makes the file, can't fill it, and prints the
/// state. What it has printed is the only copy there is.
#[test]
fn a_state_that_was_printed_counts_for_more_than_a_piece_of_a_file() {
    for piece in [None, Some(""), Some(&STATE[..40])] {
        let office = Office::new();
        let said = [
            dump(STATE),
            halted(),
            error("Failed to save state"),
            error("Failed to create local state file"),
            error("Failed to persist state to backend"),
        ];
        office.waits(&said.concat(), "1");
        let run = office.applied();
        office.desk.waits("apply");
        if let Some(piece) = piece {
            office.desk.has("envs/dev/errored.tfstate", piece);
        }
        office.go();
        let (unsaved, said) = is_unsaved(&office, &run);
        let Unsaved::Said(path) = unsaved else { panic!("{piece:?}: {unsaved:?}") };
        assert!(said.contains("Emergency state dump") && !said.contains(SECRET), "{said}");
        assert!(path.starts_with(office.kept()), "the other folder may be emptied: {path:?}");
        assert!(fs::read_to_string(&path).unwrap().contains(STATE));

        // The next app has it too.
        for folder in office.streams() {
            fs::remove_dir_all(folder).unwrap();
        }
        office.leaves();
        let (_session, found) = office.found();
        let (again, _) = is_unsaved(&office, &found[0]);
        assert_eq!(again, Unsaved::Said(path.clone()));
        assert!(path.exists());
        if piece.is_some() {
            found[0].state_was_saved().unwrap_err();
            fs::remove_file(office.desk.folder().join("errored.tfstate")).unwrap();
        }
        found[0].state_was_saved().unwrap();
        // They may be wrong: it stays for some days, by another name.
        let [kept] = &office.names()[..] else { panic!("{:?}", office.names()) };
        assert!(kept.ends_with(".was-said") && !path.exists(), "{kept}");
        assert!(fs::read_to_string(office.kept().join(kept)).unwrap().contains(STATE));
        assert_eq!(is_in_the_way(&office, &twin(&office)), None);
    }
}

#[test]
fn what_is_missing_from_its_words_may_have_been_about_the_state() {
    let whole = halted();
    let not_at_once = error("Error saving current state");
    let cut = error("Failed to save state");
    for (what, said) in [
        ("it ends without a word", String::new()),
        ("it only couldn't save it at once", not_at_once),
        ("cut in a line", format!("{whole}{}", &cut[..30])),
        ("cut, and more came", format!("{whole}{}{whole}", &cut[..30])),
        ("half a state", format!("{}\n{whole}", &dump(STATE)[..90])),
        ("it says so, and no file is there", format!("{whole}{cut}")),
        ("it says that there is a file", error("Failed to persist state to backend")),
    ] {
        let office = Office::new();
        office.desk.says("apply.stdout", format!("{STARTS}\n{said}"));
        office.desk.says("apply.exit", "1");
        let run = office.applied();
        assert!(matches!(how(&run), ApplyHow::Failed(_)), "{what}");
        let (unsaved, said) = is_unsaved(&office, &run);
        assert_eq!(unsaved, Unsaved::NotKnown(None), "{what}");
        assert!(said.contains("may not have saved the state"), "{what}: {said}");
    }
    let office = Office::new();
    office.desk.says("apply.stdout", format!("{STARTS}\n{}", error("Failed to serialize state")));
    office.desk.says("apply.exit", "1");
    let (unsaved, _) = is_unsaved(&office, &office.applied());
    assert_eq!(unsaved, Unsaved::Lost);
}

/// It says that it has written the file, and what lies there has no end.
#[test]
fn a_piece_of_a_file_is_no_state() {
    let office = Office::new();
    let said = [error("Failed to save state"), error("Failed to persist state to backend")];
    office.waits(&said.concat(), "1");
    let run = office.applied();
    office.desk.waits("apply");
    office.desk.has("envs/dev/errored.tfstate", &STATE[..40]);
    office.go();
    how(&run);
    let (unsaved, said) = is_unsaved(&office, &run);
    assert!(matches!(unsaved, Unsaved::NotKnown(Some(_))), "{unsaved:?}");
    assert!(said.contains("is broken, not a whole state: don't push it"), "{said}");
    assert!(said.contains("don't delete it before"), "{said}");
    assert!(!said.contains("state push"), "{said}");
}

/// The disk that had no room for `errored.tfstate` had none for the state either. Terraform
/// refuses to push into a file that it can't read.
#[test]
fn a_state_file_that_may_be_cut_is_put_aside_first() {
    let dumped = [dump(STATE), error("Failed to create local state file")].concat();
    for (said_by, has_backup) in [(&*dumped, false), ("", true)] {
        let office = Office::of("terraform {\n  backend \"local\" {}\n}\n");
        office.desk.says("apply.stdout", format!("{STARTS}\n{said_by}"));
        office.desk.says("apply.exit", "1");
        let said = ended(&office.applied()).end.unwrap().left_behind.unwrap();
        assert!(is_in_the_way(&office, &office.desk.checkout()).is_some());
        // As a person reads and copies it, by the system's own rules alone.
        let folder = office.desk.checkout().canonicalize().unwrap().join("envs").join("dev");
        let folder = folder.to_str().unwrap();
        let folder = folder.strip_prefix(r"\\?\").unwrap_or(folder);
        let file = std::path::Path::new(folder).join("terraform.tfstate");
        let file = file.display();
        let names = said.matches(folder).count();
        assert!(names > 1 && names == said.matches("acme").count(), "{folder}: {said}");
        assert!(said.contains(&format!("{file} was cut short too: move it aside")), "{said}");
        assert_eq!(said.contains(&format!("{file}.backup")), has_backup, "{said}");
    }
    let office = Office::new();
    office.desk.says("apply.stdout", dumped);
    office.desk.says("apply.exit", "1");
    let (_, said) = is_unsaved(&office, &office.applied());
    assert!(!said.contains("aside"), "a bucket's isn't: {said}");
}

/// `workspace select default` fails there: "workspaces not supported".
#[test]
fn a_backend_without_workspaces_is_asked_to_select_none() {
    let office =
        Office::of("terraform {\n  backend \"http\" {\n    address = \"http://a\"\n  }\n}\n");
    office.waits(&error("Failed to persist state to backend"), "1");
    let run = office.applied();
    office.desk.waits("apply");
    office.desk.has("envs/dev/errored.tfstate", STATE);
    office.go();
    let said = ended(&run).end.unwrap().left_behind.unwrap();
    assert!(said.contains("Run “terraform state push errored.tfstate” in"), "{said}");
    assert!(!said.contains("workspace select"), "{said}");
}

/// It lets go of the lock last. Whatever fails before that has an error of its own.
#[test]
fn a_lock_that_isnt_released_is_no_failure_of_the_apply() {
    let locked = error("Error releasing the state lock");
    let office = Office::new();
    office.desk.says("apply.stdout", format!("{STARTS}\n{DONE}\n{locked}"));
    office.desk.says("apply.exit", "1");
    let run = office.applied();
    let end = ended(&run).end.unwrap();
    assert_eq!((&end.how, &end.unsaved), (&ApplyHow::StillLocked, &None));
    let said = end.left_behind.unwrap();
    assert!(said.contains("the state is saved") && said.contains("names the lock"), "{said}");
    assert_eq!(is_in_the_way(&office, &twin(&office)), None);
    // The next app sees the same.
    office.leaves();
    let (_session, found) = office.found();
    assert_eq!(how(&found[0]), ApplyHow::StillLocked);

    // With anything else in what it said, or something missing from it, nobody can say that.
    let not_saved = error("Failed to save state");
    for (said, is_unsaved) in [
        (format!("{STARTS}\n{}{locked}", error("No room")), false),
        // In words that aren't known here, as another terraform may have them.
        (format!("{STARTS}\n{DONE}\n{}", error("Failed to unlock the state")), false),
        (format!("{STARTS}\n{not_saved}{locked}"), true),
        (format!("{STARTS}\n{}\n{locked}", &DONE[..20]), true),
    ] {
        let office = Office::new();
        office.desk.says("apply.stdout", &said);
        office.desk.says("apply.exit", "1");
        let end = ended(&office.applied()).end.unwrap();
        assert!(matches!(end.how, ApplyHow::Failed(_)), "{said}: {:?}", end.how);
        assert_eq!(end.unsaved.is_some(), is_unsaved, "{said}");
    }
}

/// It ends at the interrupt itself, as something does that isn't terraform. What it has said
/// by then says that it had begun.
#[test]
fn one_that_had_spoken_has_begun() {
    let office = Office::new();
    office.waits("", "0");
    fs::remove_file(office.desk.bin().join("apply.hears")).unwrap();
    let run = office.applied();
    office.desk.waits("apply");
    assert!(matches!(run.stop(), Stop::Asked));
    let end = ended(&run).end.unwrap();
    assert_eq!(end.how, ApplyHow::NotKnown(Unsaid::Killed));
    assert!(end.left_behind.unwrap().contains("may be there and in no state"));
}

/// Its launcher can't put the outcome where something else lies, and ends with terraform's
/// code all the same.
#[test]
fn an_outcome_that_isnt_a_file_is_not_known() {
    let office = Office::new();
    office.waits(SUMMARY, "0");
    let run = office.applied();
    office.desk.waits("apply");
    let marker = office.names().into_iter().find(|name| name.ends_with(".json")).unwrap();
    let name = marker.split_once('@').unwrap().0;
    fs::create_dir(office.kept().join(format!("{name}.outcome"))).unwrap();
    office.go();
    assert_eq!(how(&run), ApplyHow::NotKnown(Unsaid::NotWrittenDown));
}

#[test]
fn a_failure_that_has_said_why_is_no_unsaved_state() {
    let office = Office::new();
    office.desk.says("apply.stdout", format!("{STARTS}\n{}", error("No room")));
    office.desk.says("apply.exit", "1");
    let end = ended(&office.applied()).end.unwrap();
    assert_eq!((end.how, end.unsaved), (ApplyHow::Failed("No room".to_owned()), None));
    assert_eq!(is_in_the_way(&office, &twin(&office)), None);
}

/// The file is of the workspace `default`, and the person has selected `eu`, which is empty
/// and would take any state.
#[test]
fn a_file_of_another_workspace_is_never_said_to_be_the_plans() {
    let office = Office::new();
    office.waits(&error("Failed to persist state to backend"), "1");
    let run = office.applied();
    office.desk.waits("apply");
    office.desk.has("envs/dev/errored.tfstate", STATE);
    office.go();
    assert!(matches!(ended(&run).end.unwrap().unsaved, Some(Unsaved::File(..))));

    office.desk.says("workspace-list.stdout", "  default\n* eu\n");
    office.desk.has("envs/dev/.terraform/environment", "eu");
    let terraform = office.desk.find(&office.runs, ROOT);
    let place = Place { workspace: "eu".to_owned(), ..office.plan.place().clone() };
    let root = office.desk.read(ROOT);
    let ask = Ask::default();
    let plan = block_on(office.session.plan(&terraform, &root, place, NONE, &ask, free())).unwrap();
    assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)), "{:?}", plan.now());
    let now = now(&office.checkout, &unmarked);
    let refused = || block_on(office.session.ready(&terraform, &plan, &now)).unwrap_err();
    // The apply that has left it is written down.
    let said = refused().to_string();
    assert!(said.contains("“terraform workspace select default”"), "{said}");
    assert!(!said.contains("workspace eu"), "{said}");
    // Another one lies there by now.
    office.desk.has("envs/dev/errored.tfstate", &STATE.replace("0b1c", "7f3e"));
    let said = refused().to_string();
    assert!(said.contains("lineage 7f3e-acme"), "{said}");
    gives_no_command(&said);
    // Nobody has written anything down.
    for name in office.names() {
        fs::remove_file(office.kept().join(name)).unwrap();
    }
    office.desk.has("envs/dev/errored.tfstate", STATE);
    let said = refused().to_string();
    assert!(said.contains("lineage 0b1c-acme"), "{said}");
    gives_no_command(&said);
}

/// Both workspaces' applies write the same file.
#[test]
fn a_file_is_nobodys_where_two_were_in_the_folder() {
    let office = Office::new();
    office.waits(&error("Failed to persist state to backend"), "1");
    let run = office.applied();
    office.desk.waits("apply");
    let marker = office.names().into_iter().find(|name| name.ends_with(".json")).unwrap();
    let mut beside: Value =
        serde_json::from_slice(&fs::read(office.kept().join(&marker)).unwrap()).unwrap();
    beside["workspace"] = json!("eu");
    let app = marker.split_once('@').unwrap().1;
    fs::write(office.kept().join(format!("other@{app}")), beside.to_string()).unwrap();
    fs::write(office.kept().join("other.outcome.began"), "starting\n").unwrap();
    office.desk.has("envs/dev/errored.tfstate", STATE);
    office.go();
    let end = ended(&run).end.unwrap();
    assert!(matches!(end.unsaved, Some(Unsaved::Unclaimed(..))), "{:?}", end.unsaved);
    gives_no_command(&end.left_behind.unwrap());
}

/// Nobody has its exit code, and its last words, which come once the state is saved, are
/// missing.
#[test]
fn an_end_that_nobody_knows_may_be_one_of_an_unsaved_state() {
    // It says why it fails, and what it says of the state would come after.
    for said in [format!("{DONE}\n"), error("No room")] {
        let office = Office::new();
        office.waits(&said, "0");
        let run = office.applied();
        office.desk.waits("apply");
        office.kill_launcher();
        office.go();
        assert_eq!(how(&run), ApplyHow::NotKnown(Unsaid::NotWrittenDown));
        let (unsaved, _) = is_unsaved(&office, &run);
        assert_eq!(unsaved, Unsaved::NotKnown(None), "{said}");
    }
}

#[test]
fn another_workspace_of_the_folder_is_another_state() {
    let office = Office::new();
    office.waits(&format!("{SUMMARY}\n"), "0");
    let run = office.applied();
    office.desk.waits("apply");
    office.desk.says("workspace-list.stdout", "  default\n* eu\n");
    office.desk.has("envs/dev/.terraform/environment", "eu");
    let terraform = office.desk.find(&office.runs, ROOT);
    let place = Place { workspace: "eu".to_owned(), ..office.plan.place().clone() };
    let root = office.desk.read(ROOT);
    let ask = Ask::default();
    let plan = block_on(office.session.plan(&terraform, &root, place, NONE, &ask, free())).unwrap();
    assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)), "{:?}", plan.now());
    let now = now(&office.checkout, &unmarked);
    block_on(office.session.ready(&terraform, &plan, &now)).unwrap();
    office.go();
    how(&run);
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
    let end = now.end.as_ref().unwrap();
    assert_eq!(end.how, ApplyHow::Failed("Unknown flag".to_owned()));
    assert_eq!(end.unsaved, None, "it had no stream yet, and said why beside it");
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

    const ONE: &str = "terraform apply ended with 1";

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
        office.waits(&halted(), "1");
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

    /// A script by the name of terraform that starts it and doesn't become it. The interrupt
    /// ends the script, and terraform goes on for as long as it takes.
    #[test]
    fn a_script_before_terraform_that_an_interrupt_ends_isnt_its_end() {
        let office = Office::new();
        let real = office.desk.program("real", "terraform");
        let beside = |of: &str, text: &str| {
            fs::write(real.with_file_name(format!("apply-real.{of}")), text).unwrap();
        };
        beside("stdout", &format!("{STARTS}\n"));
        beside("then", &format!("{DONE}\n{SUMMARY}\n"));
        beside("hears", "");
        office.desk.does("apply", &format!("'{}' apply real & wait", real.display()));
        let run = office.applied();
        let is_there = |of: &str| real.with_file_name(format!("apply-real.{of}")).exists();
        eventually("it can hear", || is_there("ready"));
        assert!(matches!(run.stop(), Stop::Asked));
        eventually("it is heard", || is_there("heard"));
        std::thread::sleep(Duration::from_millis(500));
        assert!(!run.is_over(), "terraform still tidies");
        beside("go", "");
        let now = ended(&run);
        assert_eq!(now.progress.rows[0].state, State::Done);
        assert_eq!(now.end.unwrap().how, ApplyHow::NotKnown(Unsaid::NotWrittenDown));
    }

    /// The disk is full: an app that comes after wouldn't know of it, and its first Stop
    /// would be the second.
    #[test]
    fn a_stop_that_cannot_be_written_down_is_asked_about_first() {
        let office = Office::new();
        office.waits(&halted(), "1");
        let run = office.applied();
        office.desk.waits("apply");
        let set = |mode| fs::set_permissions(office.kept(), fs::Permissions::from_mode(mode));
        set(0o500).unwrap();
        assert!(matches!(run.stop(), Stop::NotNoted(_)));
        assert!(!run.was_stopped() && run.cut_off().is_none());
        std::thread::sleep(Duration::from_millis(200));
        assert!(!office.has("apply.heard"), "nothing was sent");
        assert!(matches!(run.stop_unnoted(), Stop::Asked));
        assert_eq!(office.desk.heard("apply", 1), 1);
        assert!(matches!(run.stop(), Stop::WasAsked));
        set(0o700).unwrap();
        office.go();
        assert_eq!(how(&run), ApplyHow::Stopped);
    }

    /// The launcher is held up as it looks who is left: nobody hears a stop then.
    #[test]
    fn a_stop_after_the_end_is_no_stop() {
        stops_after_the_end(false);
    }

    /// The same when it has written the end down, and is about to go.
    #[test]
    fn a_stop_after_the_outcome_is_no_stop() {
        stops_after_the_end(true);
    }

    fn stops_after_the_end(is_written_down: bool) {
        let office = Office::new();
        office.waits(&halted(), "1");
        let run = office.applied();
        office.desk.waits("apply");
        let launcher = office.launcher();
        let signal = |name: &str| {
            let kill = std::process::Command::new("/bin/kill")
                .args([name, &launcher.pid().to_string()])
                .status();
            assert!(kill.unwrap().success());
        };
        let terraform = office.began();
        signal("-STOP");
        office.go();
        eventually("terraform has ended", || !terraform.is_running());
        if is_written_down {
            let began = office.names().into_iter().find(|name| name.ends_with(".began")).unwrap();
            let outcome = office.kept().join(began.strip_suffix(".began").unwrap());
            fs::write(outcome, "code 1\n").unwrap();
            fs::remove_file(office.kept().join(began)).unwrap();
        }
        std::thread::scope(|scope| {
            let stops = scope.spawn(|| run.stop());
            std::thread::sleep(Duration::from_millis(300));
            assert!(!stops.is_finished(), "it can't be said yet");
            signal("-CONT");
            assert!(matches!(stops.join().unwrap(), Stop::Over));
        });
        assert!(!run.was_stopped() && !office.has("apply.heard"));
        assert_eq!(how(&run), ApplyHow::Failed("execution halted".to_owned()));
    }

    /// Its launcher was killed before it could write down which process terraform is.
    #[test]
    fn a_terraform_that_nobody_has_named_hears_a_stop() {
        let office = Office::new();
        office.waits(&halted(), "1");
        let run = office.applied();
        office.desk.waits("apply");
        office.kill_launcher();
        let began = office.names().into_iter().find(|name| name.ends_with(".began")).unwrap();
        fs::write(office.kept().join(began), "starting\n").unwrap();
        assert!(matches!(run.stop(), Stop::Asked));
        assert_eq!(office.desk.heard("apply", 1), 1);
        office.go();
        assert_eq!(how(&run), ApplyHow::NotKnown(Unsaid::NotWrittenDown));
    }

    /// The disk has no room for the only copy as it ends. It lies where the system may empty
    /// a folder then, so it is tried again.
    #[test]
    fn what_was_printed_is_put_aside_as_soon_as_that_can_be() {
        let office = Office::new();
        office.waits(&dump(STATE), "1");
        let run = office.applied();
        office.desk.waits("apply");
        let set = |mode| fs::set_permissions(office.kept(), fs::Permissions::from_mode(mode));
        set(0o500).unwrap();
        office.go();
        let end = ended(&run).end.unwrap();
        let Some(Unsaved::Said(path)) = end.unsaved else { panic!("{:?}", end.unsaved) };
        assert!(!path.starts_with(office.kept()));
        assert!(end.left_behind.unwrap().contains(path.to_str().unwrap()));
        set(0o700).unwrap();
        assert!(!office.names().iter().any(|name| name.contains(".said")), "no piece is left");

        let ask = Ask::default();
        let plan = planned(&office.desk, &office.runs, &office.session, &ask, NONE);
        plan.wait(LONG);
        let terraform = office.desk.find(&office.runs, ROOT);
        let now = now(&office.checkout, &unmarked);
        let refused = block_on(office.session.ready(&terraform, &plan, &now)).unwrap_err();
        let end = ended(&run).end.unwrap();
        let Some(Unsaved::Said(safe)) = end.unsaved else { panic!("{:?}", end.unsaved) };
        assert!(safe.starts_with(office.kept()), "{safe:?}");
        assert!(fs::read_to_string(&safe).unwrap().contains(STATE));
        for said in [end.left_behind.unwrap(), refused.to_string()] {
            assert!(said.contains(safe.to_str().unwrap()), "{said}");
        }
    }

    /// The disk is full as it ends. Another Overterm sees that it has ended and not what has
    /// become of its state: to that it goes on.
    #[test]
    fn a_state_that_cannot_be_written_down_counts_as_not_looked_at() {
        let office = Office::new();
        office.waits(&error("Failed to save state"), "1");
        let run = office.applied();
        office.desk.waits("apply");
        let set = |mode| fs::set_permissions(office.kept(), fs::Permissions::from_mode(mode));
        set(0o500).unwrap();
        office.go();
        assert_eq!(ended(&run).end.unwrap().unsaved, Some(Unsaved::NotKnown(None)));
        set(0o700).unwrap();
        assert!(!office.names().iter().any(|name| name.ends_with(".state")));

        // Somebody else's, who still runs.
        let marker = office.names().into_iter().find(|name| name.ends_with(".json")).unwrap();
        let other = ProcessId::of(std::os::unix::process::parent_id()).unwrap();
        let its = format!("{}@{other}.json", marker.split_once('@').unwrap().0);
        fs::rename(office.kept().join(&marker), office.kept().join(&its)).unwrap();
        let refused = refusal(&office, &twin(&office)).unwrap();
        assert!(matches!(refused, NotApplied::Elsewhere(_)), "{refused:?}");

        // Its own app writes it down as soon as it can, and then every one says what it is.
        fs::rename(office.kept().join(its), office.kept().join(marker)).unwrap();
        let ask = Ask::default();
        let plan = planned(&office.desk, &office.runs, &office.session, &ask, NONE);
        plan.wait(LONG);
        let terraform = office.desk.find(&office.runs, ROOT);
        let now = now(&office.checkout, &unmarked);
        let refused = block_on(office.session.ready(&terraform, &plan, &now)).unwrap_err();
        assert!(matches!(refused, NotApplied::Unsaved(_)), "{refused:?}");
        assert!(office.names().iter().any(|name| name.ends_with(".state")));
    }

    /// A provisioner has left something that has one of its own.
    #[test]
    fn a_provider_that_still_serves_somebody_is_left() {
        let office = Office::new();
        let provider = office.desk.program("bin", "terraform-provider-acme_v1");
        let beside = |of: &str| office.desk.bin().join(of);
        let script = format!(
            "cd '{}'; ( '{}' --sleeps & echo $! > provider.part; \
             /bin/mv provider.part provider; wait ) & \
             wait_for go",
            office.desk.bin().display(),
            provider.display(),
        );
        office.desk.does("apply", &script);
        let run = office.applied();
        eventually("it is there", || beside("provider").exists());
        let provider = fs::read_to_string(beside("provider")).unwrap();
        let provider = ProcessId::of(provider.trim().parse().unwrap()).unwrap();
        office.kill_launcher();
        std::thread::sleep(Duration::from_millis(1500));
        fs::write(beside("go"), "").unwrap();
        ended(&run);
        std::thread::sleep(Duration::from_millis(200));
        let is_left = provider.is_running();
        // This test's own.
        provider.parent().unwrap().kill();
        provider.kill();
        assert!(is_left);
    }

    /// Whoever comes after sees what they are by the time that terraform is gone.
    #[test]
    fn providers_of_a_terraform_without_a_launcher_end_with_it() {
        let office = Office::new();
        let provider = office.desk.program("bin", "terraform-provider-acme_v1");
        office.waits(SUMMARY, "0");
        office.desk.says("apply.leaves", "terraform-provider-acme_v1");
        let run = office.applied();
        office.desk.waits("apply");
        let listed = || {
            let all = office.launcher().session();
            let is_it = |id: &ProcessId| {
                id.program().is_some_and(|program| program.file_name() == provider.file_name())
            };
            all.into_iter().find(is_it)
        };
        eventually("it is there", || listed().is_some());
        let provider = listed().unwrap();
        office.kill_launcher();
        std::thread::sleep(Duration::from_millis(1500));
        assert!(provider.is_running() && !run.is_over());
        office.go();
        how(&run);
        eventually("it ends", || !provider.is_running());
    }

    #[test]
    fn an_outcome_that_cannot_be_read_is_none_that_is_known() {
        let office = Office::new();
        office.waits(SUMMARY, "0");
        let run = office.applied();
        office.desk.waits("apply");
        office.kill_launcher();
        let marker = office.names().into_iter().find(|name| name.ends_with(".json")).unwrap();
        let name = marker.split_once('@').unwrap().0;
        fs::write(office.kept().join(format!("{name}.outcome")), "code 0").unwrap();
        office.go();
        assert_eq!(how(&run), ApplyHow::NotKnown(Unsaid::NotWrittenDown));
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
        assert!(said.contains("started again") && said.contains("may still be locked"), "{said}");
        assert_eq!(end.unsaved, Some(Unsaved::NotKnown(None)));
    }

    #[test]
    fn a_full_disk_leaves_nobody_who_knows_whether_it_was_done() {
        let office = Office::new();
        // As far as it goes: a file of this program may have 1 KB.
        office.does(&format!(
            "trap '' XFSZ; ulimit -f 1; n=0; while [ $n -lt 200 ]; do echo '{DONE}' 2>/dev/null; \
             n=$((n+1)); done; echo '{SUMMARY}' 2>/dev/null; exit 0"
        ));
        let end = ended(&office.applied()).end.unwrap();
        assert_eq!((end.how, end.counts), (ApplyHow::NotKnown(Unsaid::NotSaid), None));
        assert_eq!(end.unsaved, Some(Unsaved::NotKnown(None)));
        assert!(end.left_behind.is_some());
    }

    /// Nor has the launcher room for a line: whoever has started it sees its own code.
    #[test]
    fn an_end_that_cannot_be_written_down_is_seen_by_the_app_that_is_there() {
        for (says, code, expected) in [
            (SUMMARY, "0", ApplyHow::Applied),
            ("", "0", ApplyHow::NotKnown(Unsaid::NotSaid)),
            ("", "1", ApplyHow::Failed(ONE.to_owned())),
        ] {
            let office = Office::new();
            office.waits(says, code);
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
