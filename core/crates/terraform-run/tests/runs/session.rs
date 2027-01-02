//! What is kept of the runs, and what a plan is read as.

use std::collections::BTreeSet;
use std::fs::File;
use std::time::Duration;

use futures::StreamExt as _;
use futures::executor::block_on;
use overterm_platform::Folder;
use overterm_terraform::marked::Mark;
use overterm_terraform::state::Listed;
use overterm_terraform::stream::Status;
use overterm_terraform_run::session::{Contents, How, Place, PlanNow, PlanRun, Session};
use overterm_terraform_run::{Ask, By, NotShown, Opened, Scope, Went, What};

use crate::desk::{Desk, SECRET, eventually, free};

const S3: &str =
    "terraform {\n  backend \"s3\" {\n    bucket = \"acme\"\n    key = \"net.tfstate\"\n  }\n}\n";
/// As every plan's file begins.
const SAVED: &str = "PK\u{3}\u{4}the plan";
const PLAN: &str = r#"{"format_version":"1.2","terraform_version":"1.17.1","applyable":true,
    "complete":true,"errored":false,"resource_changes":[{"address":"acme_disk.a",
    "mode":"managed","type":"acme_disk","name":"a","provider_name":"acme","change":{
        "actions":["create"],"before":null,"after":{"key":"acme-hunter2","size":1},
        "before_sensitive":false,"after_sensitive":{"key":true}}}]}"#;
const LONG: Duration = Duration::from_secs(20);

fn place(desk: &Desk, root: &str) -> Place {
    let (checkout, root) = (desk.open().top().to_owned(), root.to_owned());
    Place { checkout, root, workspace: "default".to_owned() }
}

fn desk() -> Desk {
    let desk = Desk::new();
    desk.root("envs/dev", S3);
    desk.says("plan.out", SAVED);
    desk.says("plan.exit", "2");
    desk.says("show.stdout", PLAN);
    desk
}

fn plan(desk: &Desk, session: &Session, folder: &str) -> PlanRun {
    let runs = desk.runs_of(&["bin"], session);
    let terraform = desk.find(&runs, folder);
    let root = desk.read(folder);
    let (place, mark) = (place(desk, folder), Mark::default());
    block_on(session.plan(&terraform, &root, place, mark, &Ask::default(), free())).unwrap()
}

#[test]
fn a_plan_that_would_start_something_else_by_its_turn_doesnt_start() {
    let (desk, session) = (desk(), Session::default());
    let terraform = desk.find(&desk.runs_of(&["bin"], &session), "envs/dev");
    let root = desk.read("envs/dev");
    let look = Box::new(|| Err("it is another: plan again".to_owned()));
    let (place, ask) = (place(&desk, "envs/dev"), Ask::default());
    let run = session.plan(&terraform, &root, place, Mark::default(), &ask, look);
    let run = block_on(run).unwrap();
    let PlanNow::Failed(failure) = run.wait(LONG) else { panic!("{:?}", run.now()) };
    assert_eq!(failure.why, "it is another: plan again");
    assert!(desk.calls().is_empty());
    assert!(matches!(plan(&desk, &session, "envs/dev").wait(LONG), PlanNow::Planned(_)));
}

#[test]
fn a_plan_is_followed_to_its_end_and_read() {
    let (desk, session) = (desk(), Session::default());
    desk.says(
        "plan.stdout",
        "{\"type\":\"refresh_complete\",\"hook\":{\"resource\":{\"addr\":\"acme_disk.b\"}}}\n",
    );
    let run = plan(&desk, &session, "envs/dev");
    assert_eq!((run.scope(), &*run.place().root), (&Scope::All, "envs/dev"));
    let PlanNow::Planned(shown) = run.wait(LONG) else { panic!("{:?}", run.now()) };
    assert!(shown.has_changes);
    assert_eq!(shown.plan.changes[0].address, "acme_disk.a");
    assert!(!format!("{shown:?}{:?}", shown.plan).contains(SECRET));
    assert!(shown.hidden.is_in(SECRET), "it is masked while it is applied");

    let calls = desk.calls();
    let [_, show] = &calls[..] else { panic!("{} calls", calls.len()) };
    assert_eq!(show.one("plan"), format!("{SAVED:?}"));
    assert!(show.all("variable").contains(&"AWS_SECRET_ACCESS_KEY"));
    let line = show.all("argument");
    assert_eq!(line[..3], ["show", "-json", "-no-color"]);
    if cfg!(unix) {
        assert_eq!(line[3], "/dev/fd/3");
    }
    let found = session.plan_called(run.id()).unwrap();
    assert_eq!(found.id(), run.id());
    assert!(session.plan_called("tf-0").is_none());
}

#[test]
fn one_that_fails_says_why_and_who_is_in_the_way() {
    let (desk, session) = (desk(), Session::default());
    desk.says("plan.exit", "1");
    let lock = "{\"type\":\"diagnostic\",\"diagnostic\":{\"severity\":\"error\",\"summary\":\"Error \
                acquiring the state lock\",\"detail\":\"Lock Info:\\n  ID: a-1\\n  Who: ci@globex\\n\"}}\n";
    desk.says("plan.stdout", lock);
    let run = plan(&desk, &session, "envs/dev");
    let PlanNow::Failed(failure) = run.wait(LONG) else { panic!("{:?}", run.now()) };
    assert_eq!(failure.why, "Error acquiring the state lock");
    assert_eq!(failure.told.lock.as_ref().unwrap().id, "a-1");

    // Planned, and terraform can't read it.
    desk.says("plan.exit", "2");
    desk.says("show.exit", "1");
    desk.says("show.stderr", format!("Error: No such provider\n\n  {SECRET}\n"));
    let run = plan(&desk, &session, "envs/dev");
    let PlanNow::Failed(failure) = run.wait(LONG) else { panic!("{:?}", run.now()) };
    assert_eq!(failure.why, "No such provider");
}

#[test]
fn one_that_is_stopped_says_so() {
    let (desk, session) = (desk(), Session::default());
    desk.says("plan.hangs", "");
    let run = plan(&desk, &session, "envs/dev");
    eventually("it runs", || run.stopper().is_some() && !desk.calls().is_empty());
    assert!(matches!(run.wait(Duration::from_millis(50)), PlanNow::Running(_)));
    run.stopper().unwrap().stop();
    // The stand-in ends at the interrupt and tidies nothing up.
    let PlanNow::Failed(failure) = run.wait(LONG) else { panic!("{:?}", run.now()) };
    assert_eq!(failure.why, "it was cut off");
    assert!(failure.left_behind.as_ref().unwrap().contains("may still be locked"));

    #[cfg(unix)]
    {
        desk.does("plan", "trap 'exit 1' INT; echo x > up; wait_for go");
        let run = plan(&desk, &session, "envs/dev");
        eventually("it runs", || run.stopper().is_some() && desk.bin().join("up").exists());
        run.stopper().unwrap().stop();
        assert!(matches!(run.wait(LONG), PlanNow::Stopped), "{:?}", run.now());
    }
}

#[test]
fn the_last_plans_of_a_root_are_kept() {
    let (desk, session) = (desk(), Session::default());
    desk.root("envs/live", &S3.replace("net", "live"));
    let other = plan(&desk, &session, "envs/live");
    other.wait(LONG);
    let all: Vec<_> = (0..4)
        .map(|_| {
            let run = plan(&desk, &session, "envs/dev");
            run.wait(LONG);
            run.id().to_owned()
        })
        .collect();
    let kept = |root| {
        let plans = session.plans(&place(&desk, root));
        plans.iter().map(|run| run.id().to_owned()).collect::<Vec<_>>()
    };
    // The newest, and the two that were over by then.
    assert_eq!(kept("envs/dev"), [&*all[3], &*all[2], &*all[1]], "the last first");
    assert_eq!(kept("envs/live"), [other.id()]);
    assert!(session.plan_called(&all[0]).is_none());
}

#[test]
fn a_plan_that_an_agent_saved_is_read_with_no_credential() {
    let desk = desk();
    desk.has("envs/dev/saved.tfplan", SAVED);
    let open = |path: &str| desk.open().open_file(path).unwrap();
    let terraform = desk.terraform();
    let plan = block_on(terraform.show_for_agent(open("envs/dev/saved.tfplan"))).unwrap();
    assert_eq!(plan.changes.len(), 1);
    assert!(!format!("{plan:?}").contains(SECRET));
    let calls = desk.calls();
    assert_eq!((calls.len(), calls[0].one("plan")), (1, &*format!("{SAVED:?}")));
    let theirs = ["AWS_SECRET_ACCESS_KEY", "SSH_AUTH_SOCK", "TF_VAR_password"];
    assert!(calls[0].all("variable").iter().all(|name| !theirs.contains(name)));
    assert!(desk.folder().join("saved.tfplan").exists(), "it is theirs");
    let copies = desk.platform.folders().path(Folder::Temporary).join("terraform-plans");
    assert_eq!(std::fs::read_dir(copies).unwrap().count(), 0);

    desk.has("envs/dev/other.tfplan", "resource {}");
    let refused = block_on(terraform.show_for_agent(open("envs/dev/other.tfplan"))).unwrap_err();
    assert!(matches!(refused, NotShown::NoPlan), "{refused}");
    let large = File::create(desk.folder().join("large.tfplan")).unwrap();
    large.set_len(65 << 20).unwrap();
    let refused = block_on(terraform.show_for_agent(open("envs/dev/large.tfplan"))).unwrap_err();
    assert!(matches!(refused, NotShown::TooLarge), "{refused}");
    assert_eq!(desk.calls().len(), 1);
}

#[test]
fn tests_are_told_run_by_run() {
    let (desk, session) = (Desk::new(), Session::default());
    desk.has("envs/dev/main.tf", "resource \"aws_vpc\" \"a\" {}\n");
    let mocked = "mock_provider \"aws\" {}\nrun \"a\" {\n  command = plan\n}\nrun \"b\" {\n  command = plan\n}\n";
    desk.has("envs/dev/net.tftest.hcl", mocked);
    let run = |name: &str, status: &str| {
        format!(
            "{{\"type\":\"test_run\",\"test_run\":{{\"path\":\"net.tftest.hcl\",\"run\":\
             \"{name}\",\"progress\":\"complete\",\"status\":\"{status}\"}}}}\n"
        )
    };
    let found =
        "{\"type\":\"test_abstract\",\"test_abstract\":{\"net.tftest.hcl\":[\"a\",\"b\"]}}\n";
    let wrong = "{\"type\":\"diagnostic\",\"@testfile\":\"net.tftest.hcl\",\"@testrun\":\"b\",\
                 \"diagnostic\":{\"severity\":\"error\",\"summary\":\"Test assertion failed\"}}\n";
    let end = "{\"type\":\"test_summary\",\"test_summary\":{\"status\":\"fail\",\"passed\":1,\
               \"failed\":1,\"errored\":0,\"skipped\":0}}\n";
    desk.says(
        "test.stdout",
        format!("{found}{}{}{wrong}{end}", run("a", "pass"), run("b", "fail")),
    );
    desk.says("test.exit", "1");
    let (terraform, root, checkout) = (desk.terraform(), desk.read("envs/dev"), desk.open());
    let nothing = BTreeSet::new();
    let place = place(&desk, "envs/dev");
    let mut ended = session.ended_tests();
    let test = session.test(&terraform, &root, &checkout, place.clone(), None, &nothing);
    let test = block_on(test).unwrap();
    let told = block_on(ended.next()).unwrap();
    assert!(told.is_over() && *told.place() == place, "whoever asked for it");
    let now = test.wait(LONG);
    let end = now.end.unwrap();
    assert_eq!(end.how, How::Failed("Test assertion failed".to_owned()));
    let runs: Vec<_> = now.report.runs.iter().map(|run| (&*run.name, run.status)).collect();
    assert_eq!(runs, [("a", Some(Status::Pass)), ("b", Some(Status::Fail))]);
    assert_eq!(now.report.done(), 2);
    assert_eq!(now.report.diagnostics[0].run.as_deref(), Some("b"));
    assert!(test.is_mocked());
    assert!(session.last_test(&place).is_some_and(|last| last.is_over()));
}

#[test]
fn what_a_person_has_read_of_a_state_is_kept_for_a_while() {
    let (desk, session) = (desk(), Session::default());
    let place = place(&desk, "envs/dev");
    let contents = Contents { listed: Listed::default(), state: None };
    session.keep_state(place.clone(), contents, session.clock());
    assert!(session.state(&place, LONG).is_some());
    let live = Place { workspace: "live".to_owned(), ..place.clone() };
    assert!(session.state(&live, LONG).is_none());
    let since = session.clock();
    assert!(!session.was_written(&place, since));
    session.state_was_written(&place, None);
    assert!(session.state(&place, LONG).is_none());
    let contents = Contents { listed: Listed::default(), state: None };
    session.keep_state(place.clone(), contents.clone(), since);
    assert!(session.state(&place, LONG).is_none(), "it was written while it was read");
    session.keep_state(place.clone(), contents, session.clock());
    std::thread::sleep(Duration::from_millis(5));
    assert!(session.state(&place, Duration::from_millis(1)).is_none(), "it is too old");
}

/// Whoever asked, how it ended, and nothing that is secret.
#[test]
fn every_run_leaves_a_line() {
    let (desk, session) = (desk(), Session::default());
    plan(&desk, &session, "envs/dev").wait(LONG);
    desk.says("plan.exit", "1");
    desk.says("plan.stderr", "Error: acme-hunter2 is no size\n");
    plan(&desk, &session.for_agents(), "envs/dev").wait(LONG);
    let lines = session.logged();
    assert_eq!(lines.len(), 2, "both have one list");
    assert_eq!((lines[0].by, lines[1].by), (By::Agent, By::Person));
    assert_eq!(lines[1].what, What::Plan(Scope::All));
    let (went, words) = lines[1].end.clone().unwrap();
    assert_eq!(went, Went::Well);
    assert!(words.starts_with("+1 "), "{words}");
    assert_eq!(lines[0].end.as_ref().unwrap().0, Went::Badly);
    assert!(matches!(session.opened(&lines[0]), Some(Opened::Plan(_))));
}
