use std::collections::BTreeSet;
use std::path::{MAIN_SEPARATOR_STR, Path};

use futures::executor::block_on;
#[cfg(unix)]
use overterm_platform::process::Pressed;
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
    block_on(desk.terraform().test(&desk.read("envs/dev"), &desk.open(), only, &agreed))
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

/// Terraform would test another configuration than the one that stands there.
#[test]
fn tests_of_tofus_arent_run_by_terraform() {
    let desk = desk(MOCKED);
    desk.has("envs/dev/disk.tofu", "");
    let refused = test(&desk, None, &[aws()]).unwrap_err();
    assert!(matches!(refused, Refused::IsTofus(_)), "{refused:?}");
    assert!(desk.calls().is_empty());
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
        block_on(terraform.test(&root, &checkout, None, &nothing))
    };
    desk.says("test.then", "");
    let going = test(&dev).unwrap();
    let Refused::Busy(who) = test(&dev).unwrap_err() else { panic!() };
    assert_eq!(who, Who { does: Does::Test, folder: desk.folder() });
    let other = test(&dns).unwrap();
    // What it uses is changed by an init, which waits.
    let init = block_on(dev.init(&root, &[])).unwrap();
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
    let ended = ended(&format!("{wrong}{LEFT}{failed}"), "1");
    assert!(matches!(&ended.outcome, Outcome::Failed(why) if why == "No such bucket"));
    assert_eq!(ended.told.left, ["aws_s3_bucket.acme"]);
    assert!(!ended.was_cut_off);
}

#[test]
fn a_root_of_hcps_isnt_tested() {
    let desk = desk(MOCKED);
    let cloud = "terraform {\n  cloud {\n    organization = \"acme\"\n  }\n}\n";
    desk.has("envs/dev/more.tf", cloud);
    let refused = test(&desk, None, &[aws()]).unwrap_err();
    assert!(matches!(refused, Refused::TestsElsewhere), "{refused}");
    assert!(refused.to_string().contains("isn't known"), "{refused}");
    assert!(desk.calls().is_empty());
}

const FILE: &str = "{\"type\":\"test_file\",\"test_file\":{\"path\":\"tests/net.tftest.hcl\",\
                    \"progress\":\"PROGRESS\"}}\n";
const LEFT: &str = "{\"type\":\"test_cleanup\",\"test_cleanup\":{\"failed_resources\":\
                    [{\"instance\":\"aws_s3_bucket.acme\"}]}}\n";

/// It hears one interrupt, and takes its time.
#[cfg(unix)]
#[test]
fn one_that_cleans_up_can_be_watched() {
    let desk = desk(REAL);
    let bin = desk.bin();
    let said = |progress: &str| FILE.replace("PROGRESS", progress);
    desk.says("begun", said("starting"));
    desk.says("cleaning", format!("{}{LEFT}", said("teardown")));
    desk.says("ended", format!("{}{PASSED}", said("complete")));
    desk.does(
        "test",
        "trap '/bin/cat cleaning; echo x >> asked' INT; /bin/cat begun; wait_for asked; \
         wait_for go; /bin/cat ended; exit 1",
    );
    let going = test(&desk, None, &[aws()]).unwrap();
    block_on(going.next()).unwrap();
    let stopper = going.stopper();
    assert_eq!((going.ending(), stopper.ending()), (None, None));
    let before = std::time::Instant::now();
    going.stop();
    // Terraform's answer, in one piece or in two.
    eventually("it says what it is at", || {
        stopper.ending().is_some_and(|ending| !ending.left.is_empty())
    });
    for _ in 0..3 {
        stopper.stop();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let ending = stopper.ending().unwrap();
    assert!(before <= ending.since && ending.since.elapsed().as_millis() >= 150);
    assert_eq!(ending.unfinished, ["tests/net.tftest.hcl"]);
    assert_eq!(ending.left, ["aws_s3_bucket.acme"]);
    assert_eq!(going.ending(), Some(ending));
    // Who let go of it may still look.
    desk.says("go", "");
    let ended = block_on(going.ended()).unwrap();
    assert_eq!(stopper.ending(), None);
    assert_eq!(std::fs::read_to_string(bin.join("asked")).unwrap(), "x\n");
    assert!(matches!(ended.outcome, Outcome::Stopped), "{ended:?}");
    assert!(!ended.was_cut_off && ended.told.unfinished.is_empty());
    assert_eq!(ended.left_behind, None);
    assert_eq!(ended.told.left, ["aws_s3_bucket.acme"]);
}

#[cfg(unix)]
#[test]
fn one_nobody_waits_for_is_still_seen() {
    let desk = desk(MOCKED);
    desk.does("test", "trap 'echo x > asked' INT; echo ready; wait_for asked; wait_for go");
    let going = test(&desk, None, &[]).unwrap();
    block_on(going.next()).unwrap();
    let stopper = going.stopper();
    drop(going);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let ending = stopper.ending().expect("it was asked to end");
    assert!(ending.if_cut_off().ends_with("leaves nothing behind."), "{}", ending.if_cut_off());
    desk.says("go", "");
    eventually("it ends", || stopper.ending().is_none());
}

/// Whatever its exit code is: what it made wasn't taken away.
#[test]
fn a_file_without_an_end_is_told() {
    let desk = desk(REAL);
    desk.says("test.stdout", FILE.replace("PROGRESS", "starting"));
    desk.says("test.exit", "1");
    let ended = block_on(test(&desk, None, &[aws()]).unwrap().ended()).unwrap();
    assert!(ended.was_cut_off);
    assert_eq!(ended.told.unfinished, ["tests/net.tftest.hcl"]);
}

/// At the second interrupt terraform says what is still there, and takes nothing away.
#[cfg(unix)]
#[test]
fn a_person_may_cut_it_off_and_is_told_what_is_left() {
    let desk = desk(REAL);
    desk.says("begun", FILE.replace("PROGRESS", "starting"));
    let left = "{\"type\":\"test_interrupt\",\"test_interrupt\":{\"state\":\
                [{\"instance\":\"aws_eks_cluster.acme\"}],\"planned\":[\"aws_vpc.acme\"]}}\n";
    desk.says("left", left);
    desk.does(
        "test",
        "trap 'if [ -e once ]; then /bin/cat left; exit 1; fi; echo x > once' INT; \
         /bin/cat begun; wait_for go",
    );
    let going = test(&desk, None, &[aws()]).unwrap();
    block_on(going.next()).unwrap();
    let stopper = going.stopper();
    going.stop();
    let ending = stopper.ending().unwrap();
    let asked = ending.if_cut_off();
    assert!(
        asked.contains("no state knows of it. Not done with: tests/net.tftest.hcl."),
        "{asked}"
    );
    eventually("it heard", || desk.bin().join("once").exists());
    assert_eq!(stopper.cut_off(), Some(Pressed::Heard));
    let ended = block_on(going.ended()).unwrap();
    assert!(matches!(ended.outcome, Outcome::Stopped) && ended.was_cut_off, "{ended:?}");
    assert_eq!(ended.told.left, ["aws_eks_cluster.acme", "aws_vpc.acme"]);
    let left = ended.left_behind.unwrap();
    assert!(
        left.ends_with("Still there or half made: aws_eks_cluster.acme, aws_vpc.acme."),
        "{left}"
    );
}

#[cfg(unix)]
#[test]
fn one_with_real_things_goes_on_without_the_app_and_a_mocked_one_doesnt() {
    for (code, agreed) in [(REAL, vec![aws()]), (MOCKED, vec![])] {
        let desk = desk(code);
        desk.does("test", "trap '' INT; echo ready; wait_for go");
        let going = test(&desk, None, &agreed).unwrap();
        block_on(going.next()).unwrap();
        let process = ProcessId::of(desk.calls()[0].one("process").parse().unwrap()).unwrap();
        desk.processes.shutdown(std::time::Duration::from_millis(100));
        let ended = block_on(going.ended()).unwrap();
        assert_eq!(process.is_running(), !agreed.is_empty());
        if agreed.is_empty() {
            assert!(matches!(ended.outcome, Outcome::Stopped), "{ended:?}");
            assert_eq!(ended.left_behind, None, "it had made nothing");
        } else {
            assert!(matches!(ended.outcome, Outcome::LetGo), "{ended:?}");
            assert!(ended.left_behind.unwrap().contains("may yet take away"));
        }
        desk.says("go", "");
        eventually("it ends", || !process.is_running());
    }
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
