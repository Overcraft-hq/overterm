//! A plan is asked about, made, read, and set beside another.

use std::time::Duration;

use overterm_bridge::Reply;
use overterm_terraform::marked::{Marked, Set};
use overterm_terraform_agents::Mark;
use overterm_terraform_run::By;
use serde_json::json;

use crate::desk::SECRET;
use crate::office::{LOCK, Office, S3, dev, has};

/// As every plan's file begins.
const SAVED: &str = "PK\u{3}\u{4}the plan";

fn plan(size: u32) -> String {
    format!(
        r#"{{"format_version":"1.2","terraform_version":"1.17.1","applyable":true,"complete":true,
        "errored":false,"prior_state":{{"format_version":"1.0"}},"resource_changes":[{{
        "address":"aws_db.a","mode":"managed","type":"aws_db","name":"a","provider_name":"aws",
        "change":{{"actions":["update"],"before":{{"size":1,"password":"{SECRET}"}},
        "after":{{"size":{size},"password":"{SECRET}"}},"before_sensitive":{{"password":true}},
        "after_sensitive":{{"password":true}}}}}}]}}"#
    )
}

fn office() -> Office {
    let office = Office::new();
    office.desk.says("plan.out", SAVED);
    office.desk.says("plan.exit", "2");
    office.desk.says("show.stdout", plan(2));
    office
}

/// The ID of the run that `said` tells of, once it is over.
#[track_caller]
fn over(office: &Office, said: &str) -> String {
    let id = said.rsplit("id ").next().unwrap().trim_end_matches('.').to_owned();
    let run = office.session.plan_called(&id).unwrap_or_else(|| panic!("no run in: {said}"));
    run.wait(Duration::from_secs(20));
    assert!(run.is_over(), "{:?}", run.now());
    id
}

#[test]
fn it_is_asked_about_once_and_made_without_a_flag() {
    let office = office();
    let id = over(&office, &office.says("tf_plan", dev()));
    let [question] = &office.asked()[..] else { panic!("asked once") };
    assert_eq!(question.title, "Let the agent plan envs/dev?");
    assert_eq!(
        question.scope.as_deref(),
        Some("envs/dev · workspace default · s3 · acme/net.tfstate")
    );
    has(
        &question.detail,
        &[
            "AWS_PROFILE acme-dev",
            "outside whatever keeps the agent in",
            "• the provider registry.terraform.io/hashicorp/aws runs",
        ],
    );
    let lines = office.lines();
    let expected = "plan -input=false -json -detailed-exitcode -lock=true -lock-timeout=0s -out=";
    assert!(lines[0].starts_with(expected) && !lines[0].contains("-var"), "{lines:?}");

    let said = office.says("tf_run_status", json!({"id": id}));
    has(&said, &["(envs/dev): planned.", "+0 ~1 -0 ±0", "~ aws_db.a — size"]);
    assert!(!said.contains(SECRET), "{said}");
    has(&office.says("tf_plan_summary", dev()), &[&format!("Run {id}")]);
    assert_eq!(office.session.logged()[0].by, By::Agent, "a person sees whose it was");

    over(&office, &office.says("tf_plan", dev()));
    assert!(office.asked().is_empty(), "nothing more is run than before");
}

#[test]
fn it_is_asked_about_again_when_the_code_runs_more() {
    let office = office();
    over(&office, &office.says("tf_plan", dev()));
    office.asked();
    office.desk.has("envs/dev/more.tf", "data \"external\" \"a\" {}\n");
    over(&office, &office.says("tf_plan", dev()));
    let [question] = &office.asked()[..] else { panic!("asked again") };
    has(&question.detail, &["more since:\n• data.external runs a program on this computer"]);
    assert!(!question.detail.contains("hashicorp/aws"), "that was agreed to");

    // On another state it is another question.
    office.desk.has("envs/dev/main.tf", &S3.replace("net.tfstate", "db.tfstate"));
    over(&office, &office.says("tf_plan", dev()));
    has(&office.asked()[0].detail, &["What its code runs or reaches:"]);
    // Less is no question.
    std::fs::remove_file(office.desk.folder().join("more.tf")).unwrap();
    over(&office, &office.says("tf_plan", dev()));
    assert!(office.asked().is_empty());
}

#[test]
fn what_is_written_while_the_person_reads_isnt_agreed_to() {
    let office = office();
    let file = office.desk.folder().join("more.tf");
    let mut written = false;
    office.person(move |_| {
        if !std::mem::replace(&mut written, true) {
            std::fs::write(&file, "data \"external\" \"a\" {}\n").unwrap();
        }
        Reply::Yes(String::new())
    });
    over(&office, &office.says("tf_plan", dev()));
    let asked = office.asked();
    assert_eq!(asked.len(), 2);
    has(&asked[1].detail, &["more since:\n• data.external"]);

    // One that writes more each time is run never.
    let folder = office.desk.folder();
    let mut count = 0;
    office.person(move |_| {
        count += 1;
        std::fs::write(folder.join("more.tf"), format!("action \"a{count}\" \"b\" {{}}\n"))
            .unwrap();
        Reply::Yes(String::new())
    });
    office.desk.has("envs/dev/more.tf", "action \"a0\" \"b\" {}\n");
    let before = office.lines().len();
    has(&office.refuses("tf_plan", dev()), &["changes faster than a person can agree"]);
    assert_eq!(office.lines().len(), before);
}

#[test]
fn a_no_runs_nothing() {
    let office = office();
    office.person(|_| Reply::No);
    has(&office.refuses("tf_plan", dev()), &["The person declined tf_plan", "nothing was done"]);
    has(&office.refuses("tf_drift", dev()), &["The person declined tf_drift"]);
    assert!(office.lines().is_empty());
    office.person(|_| Reply::Yes(String::new()));
    office.asked();
    over(&office, &office.says("tf_plan", dev()));
    assert_eq!(office.asked().len(), 1, "a no isn't remembered as a yes");
}

#[test]
fn production_is_never_planned_for_an_agent() {
    let office = office();
    office.production("envs/dev");
    has(&office.refuses("tf_plan", dev()), &["envs/dev is production: an agent doesn't plan it"]);
    has(&office.refuses("tf_drift", dev()), &["doesn't check its drift"]);
    // Nor once it was agreed to, and marked since.
    office.mark("envs/dev", Mark::default());
    over(&office, &office.says("tf_plan", dev()));
    office.production("envs/dev");
    let before = office.lines().len();
    office.refuses("tf_plan", dev());
    assert_eq!((office.lines().len(), office.asked().len()), (before, 1));
}

/// The mark is another root's, which nobody has asked about yet.
#[test]
fn a_root_with_the_state_of_one_that_is_marked_is_never_planned() {
    let office = Office::new();
    office.desk.has("envs/live/main.tf", S3);
    let production = Set { is_production: true, ..Set::default() };
    office.marked(Marked::new([("envs/live".to_owned(), production)], "", [], []));
    let refused = office.refuses("tf_plan", dev());
    has(&refused, &["envs/dev is production"]);
    assert!(office.asked().is_empty());
}

#[test]
fn marked_while_the_person_reads_it_isnt_run() {
    let office = std::sync::Arc::new(office());
    let own = std::sync::Arc::downgrade(&office);
    office.person(move |_| {
        own.upgrade().unwrap().production("envs/dev");
        Reply::Yes(String::new())
    });
    has(&office.refuses("tf_plan", dev()), &["is production"]);
    assert!(office.lines().is_empty());
}

#[test]
fn a_root_that_nobody_can_place_isnt_planned() {
    let office = office();
    office.desk.has("envs/dev/main.tf", "");
    office.desk.has("envs/dev/large.tf", &"#".repeat(300 << 10));
    has(&office.refuses("tf_plan", dev()), &["nobody can say which state it is on"]);
    assert!(office.lines().is_empty() && office.asked().is_empty());
}

#[test]
fn one_that_is_on_its_way_isnt_begun_twice() {
    let office = office();
    office.desk.says("plan.then", "");
    let first = office.says("tf_plan", dev());
    has(&office.says("tf_plan", dev()), &["is on its way already"]);
    has(&office.says("tf_drift", dev()), &["Another plan of envs/dev is on its way"]);
    let id = first.rsplit("id ").next().unwrap().trim_end_matches('.').to_owned();
    let said = office.says("tf_run_status", json!({"id": id}));
    assert!(said.contains("running") || said.contains("starting"), "{said}");
    office.desk.says("plan.go", "");
    over(&office, &first);
    assert_eq!(office.lines().iter().filter(|line| line.starts_with("plan")).count(), 1);
}

/// Another that the agent puts there while the plan waits is no one's that was agreed to.
#[test]
fn what_it_starts_is_looked_at_once_more_when_it_is_its_turn() {
    for brings in [true, false] {
        let office = office();
        office.desk.has("envs/twin/main.tf", crate::office::S3);
        office.desk.has("envs/twin/.terraform.lock.hcl", crate::office::LOCK);
        office.commit();
        office.desk.says("plan.then", "");
        let first = office.says("tf_plan", dev());
        office.desk.waits("plan");
        let second = office.says("tf_plan", json!({"root": "envs/twin"}));
        if brings {
            office.desk.has("envs/twin/.terraform/providers/x/provider", "a program");
            office.git(&["add", "--force", "envs/twin/.terraform/providers/x/provider"]);
        } else {
            let other = crate::office::LOCK.replace("aws", "globex");
            office.desk.has("envs/twin/.terraform.lock.hcl", &other);
        }
        office.desk.says("plan.go", "");
        over(&office, &first);
        let id = over(&office, &second);
        let said = office.says("tf_run_status", json!({"id": id}));
        has(&said, &["isn't what was agreed to: nothing was run, plan again"]);
        assert_eq!(office.lines().iter().filter(|line| line.starts_with("plan")).count(), 1);
    }
}

/// The person marks it, or the agent writes more into it, while its plan waits in the line.
#[test]
fn a_root_is_judged_once_more_when_it_is_its_turn() {
    for is_marked in [true, false] {
        let office = office();
        office.desk.has("envs/twin/main.tf", crate::office::S3);
        office.desk.has("envs/twin/.terraform.lock.hcl", crate::office::LOCK);
        office.commit();
        office.desk.says("plan.then", "");
        let first = office.says("tf_plan", dev());
        office.desk.waits("plan");
        let second = office.says("tf_plan", json!({"root": "envs/twin"}));
        if is_marked {
            office.production("envs/twin");
        } else {
            let more = "\ndata \"external\" \"x\" {\n  program = [\"sh\"]\n}\n";
            office.desk.has("envs/twin/main.tf", &format!("{}{more}", crate::office::S3));
        }
        office.desk.says("plan.go", "");
        over(&office, &first);
        let id = over(&office, &second);
        let said = office.says("tf_run_status", json!({"id": id}));
        let why = if is_marked { "is production: nothing was run" } else { "plan again" };
        has(&said, &[why]);
        assert_eq!(office.lines().iter().filter(|line| line.starts_with("plan")).count(), 1);
    }
}

#[test]
fn another_worktrees_plan_is_compared_and_its_run_is_its_own() {
    let office = office();
    office.git(&["worktree", "add", "-q", "-b", "other", "../acme-other"]);
    let own = over(&office, &office.says("tf_plan", dev()));
    office.works_in("acme-other");
    has(&office.says("tf_run_status", json!({"id": own})), &["No run", "in this checkout"]);
    has(&office.says("tf_plan_summary", dev()), &["hasn't planned envs/dev"]);
    office.asked();
    office.desk.says("show.stdout", plan(3));
    over(&office, &office.says("tf_plan", dev()));
    assert_eq!(office.asked().len(), 1, "another checkout has other code");

    let with = |worktree: &str| json!({"root": "envs/dev", "worktree": worktree});
    let said = office.says("tf_plan_diff", with("acme"));
    has(&said, &[" in acme, just now → ", " in acme-other, just now: 1 with other", "size: 2 → 3"]);
    has(&office.says("tf_plan_diff", with("main")), &["Worktrees with one: acme."]);
}

#[test]
fn a_plan_of_another_repository_is_none_to_compare_with() {
    let office = office();
    over(&office, &office.says("tf_plan", dev()));
    // The same root by its path, in a checkout that git doesn't list beside this one.
    let elsewhere = office.desk.checkout().with_file_name("globex");
    std::fs::create_dir_all(elsewhere.join("envs/dev")).unwrap();
    std::fs::write(elsewhere.join("envs/dev/main.tf"), S3).unwrap();
    office.git(&["init", "-q", "../globex"]);
    office.works_in("globex");
    over(&office, &office.says("tf_plan", dev()));
    let other = json!({"root": "envs/dev", "worktree": "acme"});
    has(&office.says("tf_plan_diff", other), &["No other worktree has one."]);
}

#[test]
fn a_drift_is_said_as_one() {
    let office = office();
    let drift = plan(2).replace("resource_changes", "resource_drift");
    office.desk.says("show.stdout", drift);
    let id = over(&office, &office.says("tf_drift", dev()));
    let question = &office.asked()[0];
    assert_eq!(question.title, "Let the agent check envs/dev's drift?");
    has(&office.lines()[0], &[" -refresh-only"]);
    let said = office.says("tf_run_status", json!({"id": id}));
    has(
        &said,
        &["drift checked — 1 object changed outside Terraform.", "Accepting it into the state is"],
    );
    // What was agreed to is the same for both: neither changes a thing.
    over(&office, &office.says("tf_plan", dev()));
    assert!(office.asked().is_empty());
}

#[test]
fn a_plan_of_older_files_is_said_to_be_one() {
    let office = office();
    let id = over(&office, &office.says("tf_plan", dev()));
    assert!(!office.says("tf_run_status", json!({"id": id})).contains("Stale"));
    let status = || office.says("tf_run_status", json!({"id": id}));
    let path = office.desk.folder().join("main.tf");
    let later = std::time::SystemTime::now() + Duration::from_secs(5);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(later).unwrap();
    assert!(!status().contains("Stale"), "what is in it is the same");
    let code = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{code}# more\n")).unwrap();
    has(&status(), &["Stale: its files have changed"]);
    std::fs::write(&path, code).unwrap();
    let run = office.session.plan_called(&id).unwrap();
    office.session.state_was_written(run.place(), None);
    has(&status(), &["Stale: its state was written"]);
}

#[test]
fn one_resource_and_two_plans() {
    let office = office();
    let address = json!({"root": "envs/dev", "address": "aws_db.a"});
    has(&office.says("tf_plan_resource", address.clone()), &["No plan of envs/dev"]);
    has(&office.says("tf_plan_diff", dev()), &["No finished plan of envs/dev"]);
    over(&office, &office.says("tf_plan", dev()));
    let said = office.says("tf_plan_resource", address.clone());
    has(&said, &["~ aws_db.a  update", "  size: 1 → 2"]);
    assert!(!said.contains(SECRET));
    let app = "data \"terraform_remote_state\" \"net\" {\n  backend = \"s3\"\n  config = {\n    \
               bucket = \"acme\"\n    key = \"net.tfstate\"\n  }\n}\n";
    office.desk.has("envs/app/main.tf", app);
    let said = office.says("tf_plan_resource", address);
    has(&said, &["This root's state is read by: envs/app"]);
    let near = json!({"root": "envs/dev", "address": "aws_db"});
    has(&office.says("tf_plan_resource", near), &["isn't in the plan", "Close: aws_db.a"]);

    has(&office.says("tf_plan_diff", dev()), &["Only one plan of envs/dev"]);
    office.desk.says("show.stdout", plan(3));
    over(&office, &office.says("tf_plan", dev()));
    let said = office.says("tf_plan_diff", dev());
    has(&said, &["1 with other values", "    size: 2 → 3", "not compared: password"]);
    assert!(!said.contains(SECRET));
    let other = json!({"root": "envs/dev", "worktree": "main"});
    has(&office.says("tf_plan_diff", other), &["No plan of envs/dev in a worktree named main"]);
}

#[test]
fn why_one_failed_and_who_is_in_the_way() {
    let office = office();
    has(&office.says("tf_why", dev()), &["No failed plan or init of envs/dev"]);
    office.desk.says("plan.exit", "1");
    let lock = "{\"type\":\"diagnostic\",\"diagnostic\":{\"severity\":\"error\",\"summary\":\"Error \
                acquiring the state lock\",\"detail\":\"Lock Info:\\n  ID: a-1\\n  Operation: \
                OperationTypeApply\\n  Who: ci@globex\\n\"}}\n";
    office.desk.says("plan.stdout", lock);
    let id = over(&office, &office.says("tf_plan", dev()));
    let said = office.says("tf_run_status", json!({"id": id}));
    has(&said, &["failed — Error acquiring the state lock.", "Don't force-unlock"]);
    has(
        &office.says("tf_why", dev()),
        &["The state's lock is held: ID a-1, by ci@globex, for an apply.", "the person decides"],
    );
}

#[test]
fn a_plan_that_the_agent_has_saved() {
    let office = office();
    office.desk.has("envs/dev/saved.tfplan", SAVED);
    let path = |path: &str| json!({"path": path});
    let said = office.says("tf_plan_summary", path("envs/dev/saved.tfplan"));
    has(&said, &["(envs/dev/saved.tfplan)", "~ aws_db.a — size"]);
    assert!(!said.contains(SECRET));
    let calls = office.desk.calls();
    assert!(!calls[0].all("variable").contains(&"AWS_SECRET_ACCESS_KEY"));
    assert!(office.asked().is_empty());

    has(&office.refuses("tf_plan_summary", path("../a.tfplan")), &["without “..”"]);
    has(&office.refuses("tf_plan_summary", path("envs/dev/gone")), &["no such thing"]);
    office.desk.has("envs/dev/main.tfplan", "resource {}");
    has(&office.says("tf_plan_summary", path("envs/dev/main.tfplan")), &["no saved plan"]);
    office.desk.has("saved.tfplan", SAVED);
    has(&office.refuses("tf_plan_summary", path("saved.tfplan")), &["No Terraform root above"]);
    // A lock file of its own would start a provider of its own.
    office.desk.has("envs/dev/.terraform.lock.hcl", &LOCK.replace("6.2.0", "6.2.1"));
    let said = office.says("tf_plan_summary", path("envs/dev/saved.tfplan"));
    has(&said, &["not read", "reading a plan starts its providers"]);
    assert_eq!(office.lines().len(), 1);
}

/// `size` can't be changed in place, and it reads a variable.
fn replacing() -> String {
    let change = r#""actions":["delete","create"],"replace_paths":[["size"]],"#;
    let reads = r#""configuration":{"root_module":{"resources":[{"address":"aws_db.a",
        "mode":"managed","type":"aws_db","name":"a",
        "expressions":{"size":{"references":["var.size"]}}}]}},"resource_changes""#;
    plan(2).replace(r#""actions":["update"],"#, change).replacen(r#""resource_changes""#, reads, 1)
}

#[test]
fn what_is_replaced_is_followed_to_the_line_that_this_branch_wrote() {
    let office = office();
    office.desk.has("envs/dev/size.tf", "variable \"size\" {\n  default = 1\n}\n");
    office.desk.has("envs/dev/dev.auto.tfvars", "# sizes\nsize = 2\n");
    office.commit();
    office.desk.says("show.stdout", replacing());
    let id = over(&office, &office.says("tf_plan", dev()));
    let why = "← size ← var.size ← envs/dev/dev.auto.tfvars:2  changed in this branch";
    has(&office.says("tf_run_status", json!({"id": id})), &[why]);
    let address = json!({"root": "envs/dev", "address": "aws_db.a"});
    has(&office.says("tf_plan_resource", address), &[why]);
}
