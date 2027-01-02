//! What a terraform that somebody typed in a terminal makes old.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use futures::executor::block_on;
use overterm_terraform::command::{command, of_process};
use overterm_terraform::marked::Mark;
use overterm_terraform::running::{Process, Selects};
use overterm_terraform_run::session::{Place, PlanRun, Session};
use overterm_terraform_run::{Ask, By, Old, Went, What, Wrote, writes_a_state};

use crate::desk::{Desk, free};

const LONG: Duration = Duration::from_secs(20);
const PLAN: &str = r#"{"format_version":"1.2","terraform_version":"1.17.1","applyable":true,
    "complete":true,"errored":false,"resource_changes":[]}"#;

fn s3(key: &str) -> String {
    format!(
        "terraform {{\n  backend \"s3\" {{\n    bucket = \"acme\"\n    key = \"{key}\"\n  }}\n}}\n"
    )
}

/// Three roots, two of them of one state.
fn desk() -> Desk {
    let desk = Desk::new();
    std::fs::create_dir_all(desk.checkout().join(".git")).unwrap();
    desk.root("envs/dev", &s3("dev"));
    desk.root("envs/copy", &s3("dev"));
    desk.root("envs/live", &s3("live"));
    desk.says("plan.out", "PK\u{3}\u{4}the plan");
    desk.says("plan.exit", "2");
    desk.says("show.stdout", PLAN);
    desk
}

fn plan(desk: &Desk, session: &Session, folder: &str) -> PlanRun {
    let runs = desk.runs_of(&["bin"], session);
    let (terraform, root) = (desk.find(&runs, folder), desk.read(folder));
    let place = Place {
        checkout: desk.open().top().to_owned(),
        root: folder.to_owned(),
        workspace: "default".to_owned(),
    };
    let ask = Ask::default();
    let run =
        block_on(session.plan(&terraform, &root, place, Mark::default(), &ask, free())).unwrap();
    run.wait(LONG);
    run
}

fn process(line: &str, folder: Option<PathBuf>) -> Process {
    let words: Vec<_> = line.split(' ').map(str::to_owned).collect();
    let command = of_process(&words).unwrap();
    Process { number: 4242, command, folder, selects: Some(Selects::default()) }
}

/// Which of the three are old by it, begun and ended.
fn old(desk: &Desk, wrote: &Wrote) -> Vec<&'static str> {
    let session = Session::default();
    let roots = ["envs/dev", "envs/copy", "envs/live"];
    let plans = roots.map(|root| (root, plan(desk, &session, root)));
    assert!(plans.iter().all(|(_, it)| session.old(it).is_none()));
    let apply = command("terraform apply").unwrap();
    let typed = session.typed(&apply, wrote.clone(), SystemTime::now());
    let is_old = |it: &PlanRun| matches!(session.old(it), Some(Old::State));
    let old = plans.iter().filter(|(_, it)| is_old(it)).map(|it| it.0).collect();
    // One that was made while it ran.
    let meanwhile = plan(desk, &session, "envs/dev");
    assert!(session.old(&meanwhile).is_none());
    let bears = is_old(&plans[0].1);
    typed.ends(None);
    assert_eq!(is_old(&meanwhile), bears);
    assert!(session.old(&plan(desk, &session, "envs/dev")).is_none(), "it is of what is there now");
    old
}

#[test]
fn plans_of_its_state_are_old_by_whichever_root() {
    let desk = desk();
    let at = |path: &str| Some(desk.checkout().join(path));
    for (line, folder, expected) in [
        ("terraform apply", at("envs/dev"), &["envs/dev", "envs/copy"][..]),
        ("terraform -chdir=envs/live destroy", at(""), &["envs/live"]),
        // It has gone there by itself.
        ("terraform -chdir=envs/live state rm a.b", at("envs/live"), &["envs/live"]),
        ("tofu import a.b c", at("envs/live"), &["envs/live"]),
    ] {
        let wrote = Wrote::by(&process(line, folder), &desk.home()).unwrap();
        assert!(matches!(wrote, Wrote::State(..)), "{line}: {wrote:?}");
        assert_eq!(old(&desk, &wrote), expected, "{line}");
    }
    // Another workspace is another state.
    let selects = Some(Selects { workspace: Some("x".to_owned()), data_dir: None });
    let other = Process { selects, ..process("terraform apply", at("envs/dev")) };
    assert_eq!(old(&desk, &Wrote::by(&other, &desk.home()).unwrap()), [""; 0]);
}

#[test]
fn every_plan_of_the_checkout_is_old_where_nobody_can_say_which_state_it_was() {
    let desk = desk();
    desk.has("envs/worked-out/main.tf", &s3("a").replace("\"a\"", "var.key"));
    let at = |path: &str| Some(desk.checkout().join(path));
    let top = desk.open().top().to_owned();
    let mut unsure = vec![
        process("terraform -chdir=../live apply", at("envs/dev")),
        process("terraform -chdir=$ENV apply", at("envs")),
        process("terraform apply", at("envs/worked-out")),
        process("terraform workspace delete live", at("envs/dev")),
        process("terraform init -migrate-state", at("envs/dev")),
        process("terragrunt run --all apply", at("envs")),
        process("terragrunt apply", at("envs/dev")),
    ];
    let hidden = process("terraform apply", at("envs/dev"));
    unsure.push(Process { selects: None, ..hidden.clone() });
    let data_dir = Some("/work/data".to_owned());
    unsure.push(Process { selects: Some(Selects { workspace: None, data_dir }), ..hidden });
    for one in unsure {
        let wrote = Wrote::by(&one, &desk.home());
        assert_eq!(wrote, Some(Wrote::Checkout(top.clone())), "{one:?}");
        assert!(writes_a_state(&one.command), "{one:?}");
    }
    let typed = command("terraform apply").unwrap();
    let near = Wrote::near(&desk.folder(), &typed, &desk.home());
    assert_eq!(near, Some(Wrote::Checkout(top.clone())), "a line doesn't say its variables");
    assert_eq!(old(&desk, &Wrote::Checkout(top)), ["envs/dev", "envs/copy", "envs/live"]);
    // Of another checkout it is no business.
    let other = desk.home().join("acme-2");
    std::fs::create_dir_all(other.join(".git")).unwrap();
    let other = Wrote::near(&other, &typed, &desk.home()).unwrap();
    assert_eq!(old(&desk, &other), [""; 0]);
    assert_eq!(Wrote::by(&process("terraform apply", None), &desk.home()), None);
}

#[test]
fn what_writes_no_state_makes_nothing_old() {
    for line in ["terraform plan", "terraform test", "terraform force-unlock a-1", "terraform init"]
    {
        assert!(!writes_a_state(&command(line).unwrap()), "{line}");
    }
    for line in ["terraform refresh", "terraform state push a", "terraform taint a.b", "make apply"]
    {
        assert!(writes_a_state(&command(line).unwrap()), "{line}");
    }
}

#[test]
fn it_is_listed_until_it_ends() {
    let (desk, session) = (desk(), Session::default());
    let began = SystemTime::now();
    let one = process("terraform apply -var=password=acme-hunter2", Some(desk.folder()));
    let wrote = Wrote::by(&one, &desk.home()).unwrap();
    let typed = session.typed(&one.command, wrote, began);
    let whole = Wrote::Checkout(desk.open().top().to_owned());
    let make = session.typed(&command("make apply").unwrap(), whole, began);
    let lines = session.logged();
    let [second, first] = &lines[..] else { panic!("{lines:?}") };
    assert_eq!((first.by, &first.end), (By::Terminal, &None));
    let said = "terraform apply".to_owned();
    assert_eq!(first.what, What::Typed { said, is_whole: false });
    assert_eq!((first.place.name(), &*first.place.workspace), ("envs/dev", "default"));
    assert_eq!(second.what, What::Typed { said: "make apply".to_owned(), is_whole: true });
    assert!(!format!("{lines:?}").contains("acme-hunter2"));
    typed.ends(Some(1));
    make.ends(Some(0));
    let went: Vec<_> = session.logged().into_iter().map(|it| it.end.unwrap()).collect();
    assert_eq!((went[0].0, went[1].0), (Went::Well, Went::Badly));
    assert_eq!(went[1].1, "ended with 1");
    assert!(session.opened(&session.logged()[0]).is_none());
    // One that nobody has heard the end of is no success.
    let whole = Wrote::Checkout(desk.open().top().to_owned());
    session.typed(&one.command, whole, began).ends(None);
    let (went, words) = session.logged().remove(0).end.unwrap();
    assert_eq!((went, &*words), (Went::NotSaid, "ended; nobody knows how"));
}
