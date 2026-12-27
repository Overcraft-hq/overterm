use std::collections::BTreeSet;
use std::path::{MAIN_SEPARATOR_STR, Path};

use futures::executor::block_on;
use overterm_platform::process::ProcessId;
use overterm_terraform::testing::Reach;
use overterm_terraform_run::{Does, Going, Outcome, Refused, Test, Who};

use crate::desk::{Desk, SECRET, eventually};

const CODE: &str = "resource \"aws_s3_bucket\" \"acme\" {}\n";
const MOCKED: &str = "mock_provider \"aws\" {}\nrun \"plans\" {\n  command = plan\n}\n";
const REAL: &str = "run \"makes\" {}\n";
const PASSED: &str = "{\"type\":\"test_summary\",\"test_summary\":{\"status\":\"pass\",\"passed\":1,\
                      \"failed\":0,\"errored\":0,\"skipped\":0}}\n";

/// A desk whose `envs/dev` has this for its test.
fn desk(test: &str) -> Desk {
    let desk = Desk::new();
    desk.has("envs/dev/main.tf", CODE);
    desk.has("envs/dev/tests/net.tftest.hcl", test);
    desk.says("test.stdout", PASSED);
    desk
}

fn test(desk: &Desk, only: Option<&str>, agreed: &[Reach]) -> Result<Going<Test>, Refused> {
    let agreed: BTreeSet<Reach> = agreed.iter().cloned().collect();
    block_on(desk.terraform().test(&desk.open(), only, &agreed))
}

fn aws() -> Reach {
    Reach::Provider("aws".into())
}

#[test]
fn tests_that_only_look_at_the_code_have_no_credential() {
    let desk = desk(MOCKED);
    let ended = block_on(test(&desk, None, &[]).unwrap().ended()).unwrap();
    assert!(matches!(ended.outcome, Outcome::Done(())), "{ended:?}");
    assert_eq!(ended.told.tests.unwrap().passed, 1);
    let call = desk.calls().pop().unwrap();
    assert_eq!(call.all("argument"), ["test", "-json", "-no-color"]);
    let variables = call.all("variable");
    for name in ["AWS_SECRET_ACCESS_KEY", "SSH_AUTH_SOCK", "TF_VAR_password", "TF_WORKSPACE"] {
        assert!(!variables.contains(&name), "{name}");
    }
    assert_ne!(Path::new(call.one("HOME")), desk.home());
}

#[test]
fn what_nobody_agreed_to_isnt_run() {
    let desk = desk(REAL);
    let refused = test(&desk, None, &[]).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the tests do more than look at the code: the provider aws isn't mocked"
    );
    // It said more by the time it was to run.
    desk.has("envs/dev/more.tf", "data \"external\" \"acme\" {}\n");
    let external = Reach::Provider("external".into());
    let Refused::Reaches(more) = test(&desk, None, &[aws()]).unwrap_err() else { panic!() };
    assert_eq!(more, [external.clone()].into());
    assert!(desk.calls().is_empty());

    block_on(test(&desk, None, &[aws(), external]).unwrap().ended()).unwrap();
    let call = desk.calls().pop().unwrap();
    let variables = call.all("variable");
    assert!(variables.contains(&"AWS_SECRET_ACCESS_KEY"), "as the person has it");
    for name in ["TF_LOG", "TF_CLI_ARGS_fmt", "TF_WORKSPACE"] {
        assert!(!variables.contains(&name), "{name}");
    }
    assert!(!call.0.contains(SECRET));
}

#[test]
fn one_file_is_run_by_its_path() {
    let desk = desk(MOCKED);
    desk.has("envs/dev/tests/real.tftest.hcl", REAL);
    assert!(matches!(test(&desk, None, &[]), Err(Refused::Reaches(_))));
    block_on(test(&desk, Some("tests/net.tftest.hcl"), &[]).unwrap().ended()).unwrap();
    let filter = format!("-filter=tests{MAIN_SEPARATOR_STR}net.tftest.hcl");
    assert_eq!(desk.calls()[0].all("argument"), ["test", "-json", "-no-color", &filter]);
    for none in ["tests/no.tftest.hcl", "../dev/tests/net.tftest.hcl", "main.tf", "-verbose", ""] {
        assert!(matches!(test(&desk, Some(none), &[]), Err(Refused::NoTests)), "{none}");
    }
    let none = Desk::new();
    none.has("envs/dev/main.tf", CODE);
    assert!(matches!(test(&none, None, &[]), Err(Refused::NoTests)));
}

#[test]
fn never_two_at_a_time_nor_beside_an_init() {
    let desk = desk(MOCKED);
    desk.has("envs/dns/main.tf", CODE);
    desk.has("envs/dns/dns.tftest.hcl", MOCKED);
    let root = desk.read("envs/dev");
    let runs = desk.runs(&["bin"]);
    let [dev, dns] = ["envs/dev", "envs/dns"].map(|folder| desk.find(&runs, folder));
    let (checkout, nothing) = (desk.open(), BTreeSet::new());
    let test = |terraform: &overterm_terraform_run::Terraform| {
        block_on(terraform.test(&checkout, None, &nothing))
    };
    desk.says("test.then", "");
    let going = test(&dev).unwrap();
    let Refused::Busy(who) = test(&dev).unwrap_err() else { panic!() };
    assert_eq!(who, Who { does: Does::Test, folder: desk.folder() });
    let other = test(&dns).unwrap();
    // What it uses is changed by an init, which waits.
    let init = block_on(dev.init(&root)).unwrap();
    assert_eq!(init.behind().map(|who| who.does), Some(Does::Test));
    desk.says("test.go", "");
    for going in [going, other] {
        block_on(going.ended()).unwrap();
    }
    let refused = test(&dev).unwrap_err();
    assert_eq!(refused.to_string(), "terraform init is on its way here");
    block_on(block_on(init).ended()).unwrap();
    block_on(test(&dev).unwrap().ended()).unwrap();
}

#[test]
fn how_it_ended_and_what_it_left() {
    let desk = desk(REAL);
    let ended = |stdout: &str, exit: &str| {
        desk.says("test.stdout", stdout);
        desk.says("test.exit", exit);
        block_on(test(&desk, None, &[aws()]).unwrap().ended()).unwrap()
    };
    let failed = PASSED.replace("pass\"", "fail\"").replace("\"failed\":0", "\"failed\":2");
    // Whatever the exit code says.
    for exit in ["0", "1"] {
        let ended = ended(&failed, exit);
        let Outcome::Failed(why) = ended.outcome else { panic!("{ended:?}") };
        assert_eq!(why, "Failure! 1 passed, 2 failed.");
    }
    let wrong = "{\"type\":\"diagnostic\",\"@testfile\":\"tests/net.tftest.hcl\",\"diagnostic\":\
                 {\"severity\":\"error\",\"summary\":\"No such bucket\",\"detail\":\"\"}}\n";
    let left = "{\"type\":\"test_cleanup\",\"test_cleanup\":{\"failed_resources\":\
                [{\"instance\":\"aws_s3_bucket.acme\"}]}}\n";
    let ended = ended(&format!("{wrong}{left}{failed}"), "1");
    assert!(matches!(&ended.outcome, Outcome::Failed(why) if why == "No such bucket"));
    assert_eq!(ended.told.left, ["aws_s3_bucket.acme"]);
    assert!(!ended.was_cut_off);
}

#[test]
fn one_that_is_stopped_says_so() {
    let desk = desk(MOCKED);
    desk.says("test.hangs", "");
    let going = test(&desk, None, &[]).unwrap();
    eventually("it is started", || !desk.calls().is_empty());
    let process = ProcessId::of(desk.calls()[0].one("process").parse().unwrap()).unwrap();
    going.stop();
    assert!(matches!(block_on(going.ended()).unwrap().outcome, Outcome::Stopped));
    assert!(!process.is_running());
}
