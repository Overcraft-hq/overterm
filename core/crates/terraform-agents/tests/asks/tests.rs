//! `terraform test`, for an agent.

use overterm_bridge::Reply;
use overterm_terraform_agents::Mark;
use serde_json::json;

use crate::office::{Office, dev, has};

const RUN: &str = "run \"makes\" {}\n";
const PASSED: &str = "{\"type\":\"test_run\",\"test_run\":{\"path\":\"net.tftest.hcl\",\"run\":\"makes\",\
                      \"progress\":\"complete\",\"status\":\"pass\"}}\n{\"type\":\"test_summary\",\
                      \"test_summary\":{\"status\":\"pass\",\"passed\":1,\"failed\":0,\"errored\":0,\
                      \"skipped\":0}}\n";

/// A root with its state here, and a test of it that has `mocks` in front.
fn office(mocks: &str) -> Office {
    let office = Office::new();
    office.desk.has("envs/dev/main.tf", "resource \"aws_vpc\" \"a\" {}\n");
    office.desk.has("envs/dev/net.tftest.hcl", &format!("{mocks}{RUN}"));
    office.desk.says("test.stdout", PASSED);
    office
}

#[test]
fn one_that_is_mocked_runs_at_once_with_no_credential() {
    let office = office("mock_provider \"aws\" {}\n");
    let said = office.says("tf_test", dev());
    has(
        &said,
        &["envs/dev: passed. Every provider is mocked", "1 passed", "pass  net.tftest.hcl · makes"],
    );
    assert!(office.asked().is_empty());
    let call = &office.desk.calls()[0];
    assert!(!call.all("variable").contains(&"AWS_SECRET_ACCESS_KEY"));
    has(&office.refuses("tf_test", json!({"file": "gone.tftest.hcl"})), &["no test file gone"]);
    has(&office.refuses("tf_test", json!({"file": "../a.tftest.hcl"})), &["no test file"]);
}

#[test]
fn one_that_makes_real_things_is_asked_about_each_time() {
    let office = office("");
    for _ in 0..2 {
        has(&office.says("tf_test", dev()), &["envs/dev: passed."]);
        let [question] = &office.asked()[..] else { panic!("asked once a call") };
        assert_eq!(question.title, "Run envs/dev's tests with real providers?");
        assert!(question.critical);
        has(
            &question.detail,
            &[
                "real infrastructure with AWS_PROFILE acme-dev",
                "• the provider aws isn't mocked",
                "Files: net.tftest.hcl",
            ],
        );
    }
    let call = &office.desk.calls()[0];
    assert!(call.all("variable").contains(&"AWS_SECRET_ACCESS_KEY"));
    office.person(|_| Reply::No);
    has(&office.refuses("tf_test", dev()), &["The person declined tf_test"]);
    assert_eq!(office.lines().len(), 2);
}

#[test]
fn what_is_written_while_the_person_reads_isnt_run() {
    let office = office("");
    let file = office.desk.folder().join("more.tf");
    office.person(move |_| {
        std::fs::write(&file, "resource \"google_dns\" \"a\" {}\n").unwrap();
        Reply::Yes(String::new())
    });
    has(&office.refuses("tf_test", dev()), &["not run", "the provider google isn't mocked"]);
    assert!(office.lines().is_empty());
}

/// The root was one that may be written to when it was asked about.
#[test]
fn a_root_that_is_closed_while_the_person_reads_is_left_alone() {
    let office = office("");
    let mark = office.marker();
    office.person(move |_| {
        mark("envs/dev", Mark { is_writable: Some(false), ..Mark::default() });
        Reply::Yes(String::new())
    });
    has(&office.refuses("tf_test", dev()), &["writable", "nothing was run"]);
    assert_eq!(office.asked().len(), 1);
    // Or its state is on another computer by now, which nobody has opened to agents.
    let office = self::office("");
    let file = office.desk.folder().join("backend.tf");
    office.person(move |_| {
        std::fs::write(&file, crate::office::S3).unwrap();
        Reply::Yes(String::new())
    });
    has(&office.refuses("tf_test", dev()), &["on a remote root only where", "nothing was run"]);
    assert!(office.lines().is_empty());
}

/// After the yes as well: until terraform is found a mark may have come.
#[test]
fn a_root_that_is_marked_while_terraform_is_looked_for_is_left_alone() {
    let marks = [
        (Mark { is_production: true, ..Mark::default() }, "envs/dev is production"),
        (Mark { is_writable: Some(false), ..Mark::default() }, "writable"),
    ];
    for (it, says) in marks {
        let office = office("");
        let mark = office.marker();
        office.meanwhile(move || mark("envs/dev", it));
        has(&office.refuses("tf_test", dev()), &[says, "nothing was run"]);
        assert_eq!(office.asked().len(), 1);
        assert!(office.lines().is_empty());
    }
}

#[test]
fn real_things_are_made_only_where_they_may_be() {
    let office = office("");
    office.production("envs/dev");
    has(&office.refuses("tf_test", dev()), &["envs/dev is production"]);
    office.mark("envs/dev", Mark { is_writable: Some(false), ..Mark::default() });
    has(&office.refuses("tf_test", dev()), &["writable"]);
    // Its state is elsewhere: only where the person has said so.
    office.mark("envs/dev", Mark::default());
    office.desk.has("envs/dev/backend.tf", crate::office::S3);
    has(&office.refuses("tf_test", dev()), &["on a remote root only where"]);
    assert!(office.asked().is_empty() && office.lines().is_empty());
    office.mark("envs/dev", Mark { is_writable: Some(true), ..Mark::default() });
    has(&office.says("tf_test", dev()), &["passed"]);
    assert_eq!(office.asked().len(), 1);
}

#[test]
fn a_mocked_one_runs_on_production_and_needs_its_providers() {
    let office = office("mock_provider \"aws\" {}\n");
    office.production("envs/dev");
    has(&office.says("tf_test", dev()), &["passed"]);
    std::fs::remove_file(office.desk.folder().join(".terraform.lock.hcl")).unwrap();
    has(&office.refuses("tf_test", dev()), &["needs init: it has no .terraform.lock.hcl"]);
    // With nothing but what terraform has built in there is none to start.
    office.desk.has("envs/dev/main.tf", "resource \"terraform_data\" \"a\" {}\n");
    office.desk.has("envs/dev/net.tftest.hcl", "run \"a\" {\n  command = plan\n}\n");
    has(&office.says("tf_test", dev()), &["passed"]);
}
