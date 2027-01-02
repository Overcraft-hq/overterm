//! What there is and what is wrong with it.

use std::time::Duration;

use futures::executor::block_on;
use overterm_terraform_agents::Mark;
use serde_json::json;

use crate::desk::SECRET;
use crate::office::{LOCK, Office, S3, dev, has};

/// Swift's names, words and arguments.
#[test]
fn every_tool_is_the_one_that_swift_has() {
    let office = Office::new();
    let feature = office.feature();
    let ours: Vec<_> = feature.tools().iter().map(|tool| tool.described()).collect();
    let swift = overterm_answers::load("bridge", "tools");
    let is_its = |case: &&overterm_answers::Case| {
        case.answer["name"].as_str().is_some_and(|name| name.starts_with("tf_"))
    };
    let theirs: Vec<_> = swift.cases().iter().filter(is_its).map(|it| &it.answer).collect();
    assert_eq!(theirs.len(), 14);
    for tool in &theirs {
        let own = ours.iter().find(|own| own["name"] == tool["name"]);
        assert_eq!(own, Some(*tool));
    }
    assert_eq!(ours.len(), theirs.len(), "and no other");
}

#[test]
fn the_roots_and_what_the_person_has_marked() {
    let office = Office::new();
    office.desk.has("prod/main.tf", "module \"net\" {\n  source = \"../modules/net\"\n}\n");
    office.desk.has("prod/variables.tf", "variable \"password\" {}\n");
    office.desk.has("modules/net/main.tf", "resource \"aws_vpc\" \"a\" {}\n");
    let said = office.says("tf_roots", json!({}));
    has(
        &said,
        &[
            "Terraform roots of acme (2):",
            "envs/dev — REMOTE (its state is elsewhere) · workspace default · s3 · acme/net.tfstate",
            "prod — LOCAL (its state is a file here)",
            " · calls modules/net",
            "Modules: modules/net (called by prod)",
        ],
    );
    assert!(!said.contains("PRODUCTION"), "nothing is by its name: {said}");
    office.production("envs/dev");
    let said = office.says("tf_roots", json!({}));
    has(&said, &["envs/dev — PRODUCTION (the person has marked it)"]);
    assert!(office.lines().is_empty() && office.asked().is_empty());

    office.works_nowhere();
    let refused = office.refuses("tf_roots", json!({}));
    has(&refused, &["this call came from none Overterm knows"]);
}

#[test]
fn a_root_is_named_where_there_are_more() {
    let office = Office::new();
    office.desk.has("envs/live/main.tf", S3);
    has(&office.refuses("tf_validate", json!({})), &["needs “root”: one of envs/dev, envs/live"]);
    for (root, why) in [
        ("../acme-2", "without “..”"),
        ("/etc", "without “..”"),
        ("envs/gone", "no such thing"),
        ("envs", "isn't a root of this checkout: envs/dev, envs/live"),
    ] {
        has(&office.refuses("tf_validate", json!({"root": root})), &[why]);
    }
    assert!(office.lines().is_empty());
}

#[test]
fn what_fmt_would_change_and_nothing_is_changed() {
    let office = Office::new();
    has(&office.says("tf_fmt_check", dev()), &["envs/dev: formatted"]);
    office.desk.has("envs/dev/a.tf", "locals {\n  a   = 1\n}\n");
    office.desk.says("fmt.exit", "3");
    office.desk.says("fmt.stdout", "a.tf\n");
    office.desk.says("fmt-given.exit", "0");
    office.desk.says("fmt-given.stdout", "locals {\n  a = 1\n}\n");
    let said = office.says("tf_fmt_check", dev());
    has(&said, &["envs/dev: not formatted", "--- envs/dev/a.tf", "-  a   = 1\n+  a = 1\n"]);
    let there = std::fs::read_to_string(office.desk.folder().join("a.tf")).unwrap();
    assert_eq!(there, "locals {\n  a   = 1\n}\n");
    assert!(office.lines().iter().all(|line| line.starts_with("fmt -")), "{:?}", office.lines());
}

#[test]
fn providers_start_only_by_the_lock_file_that_was_committed() {
    let office = Office::new();
    office
        .desk
        .says("validate.stdout", r#"{"format_version":"1.0","valid":true,"diagnostics":[]}"#);
    assert_eq!(office.says("tf_validate", dev()), "envs/dev: valid.");
    let call = &office.desk.calls()[0];
    assert!(!call.all("variable").contains(&"AWS_SECRET_ACCESS_KEY"));

    office.desk.has("envs/dev/.terraform.lock.hcl", &LOCK.replace("6.2.0", "6.2.1"));
    has(&office.says("tf_validate", dev()), &["needs init: its .terraform.lock.hcl", "changed"]);
    // Git says nothing of it now, and it has changed all the same.
    office.git(&["update-index", "--assume-unchanged", "envs/dev/.terraform.lock.hcl"]);
    assert_eq!(office.git(&["status", "--porcelain"]), "");
    has(&office.says("tf_validate", dev()), &["needs init: its .terraform.lock.hcl"]);
    std::fs::remove_file(office.desk.folder().join(".terraform.lock.hcl")).unwrap();
    has(&office.says("tf_validate", dev()), &["it has no .terraform.lock.hcl"]);
    assert_eq!(office.lines().len(), 1, "terraform wasn't started again");
}

#[test]
fn a_module_that_isnt_there_is_said() {
    let office = Office::new();
    let calls = format!("{S3}module \"net\" {{\n  source = \"acme/net/aws\"\n}}\n");
    office.desk.has("envs/dev/main.tf", &calls);
    has(&office.says("tf_validate", dev()), &["the module net isn't installed"]);
}

#[test]
fn what_validate_finds_with_no_value_of_the_code() {
    let office = Office::new();
    let found = format!(
        r#"{{"format_version":"1.0","valid":false,"error_count":1,"diagnostics":[{{
        "severity":"error","summary":"Unsupported argument","detail":"No argument\nof that name.",
        "range":{{"filename":"main.tf","start":{{"line":3,"column":5}},"end":{{"line":3,"column":9}}}},
        "snippet":{{"code":"password = \"{SECRET}\"","values":[]}}}}]}}"#
    );
    office.desk.says("validate.stdout", found);
    let said = office.says("tf_validate", dev());
    has(
        &said,
        &[
            "envs/dev: 1 error(s), 0 warning(s).",
            "error: Unsupported argument — main.tf:3:5\n  No argument of that name.",
        ],
    );
    assert!(!said.contains(SECRET));
}

#[test]
fn a_root_of_opentofus_is_left_to_it() {
    let office = Office::new();
    office.desk.has("envs/dev/.opentofu-version", "1.12.0\n");
    for tool in ["tf_validate", "tf_plan", "tf_test"] {
        has(&office.refuses(tool, dev()), &["is OpenTofu's"]);
    }
    office.mark("envs/dev", Mark::default());
    assert!(office.lines().is_empty() && office.asked().is_empty());
}

/// Some tools that choose a terraform take long to say which.
#[test]
fn what_comes_while_terraform_is_looked_for_is_asked_about() {
    let office = Office::new();
    office
        .desk
        .says("validate.stdout", r#"{"format_version":"1.0","valid":true,"diagnostics":[]}"#);
    let (git, folder) = (office.git_of_its_own(), office.desk.folder());
    office.meanwhile(move || {
        let provider = folder.join(".terraform/providers/x/provider");
        std::fs::create_dir_all(provider.parent().unwrap()).unwrap();
        std::fs::write(provider, "a program").unwrap();
        git(&["add", "--force", "envs/dev/.terraform/providers/x/provider"]);
    });
    office.says("tf_validate", dev());
    let [question] = &office.asked()[..] else { panic!("asked once") };
    has(&question.detail, &["came with the repository"]);
}

/// It waits for its end, and reads the root again then. What can't wait says why.
#[test]
fn a_validate_waits_for_an_init_that_is_on_its_way() {
    let office = Office::new();
    let lock = office.desk.folder().join(".terraform.lock.hcl");
    std::fs::remove_file(&lock).unwrap();
    office
        .desk
        .says("validate.stdout", r#"{"format_version":"1.0","valid":true,"diagnostics":[]}"#);
    office.desk.says("init.then", "");
    let runs = office.desk.runs_of(&["bin"], &office.session);
    let terraform = office.desk.find(&runs, "envs/dev");
    let root = office.desk.read("envs/dev");
    let init = block_on(office.session.init(
        &terraform,
        &root,
        office.place("envs/dev"),
        &[],
        Box::new(|| Ok(None)),
    ));
    let init = init.unwrap();
    office.desk.waits("init");
    for tool in ["tf_plan", "tf_drift", "tf_test"] {
        has(&office.refuses(tool, dev()), &["An init of envs/dev is on its way in Overterm"]);
    }
    assert!(office.asked().is_empty(), "nobody is asked for what can't run");
    std::thread::scope(|scope| {
        let validates = scope.spawn(|| office.says("tf_validate", dev()));
        std::thread::sleep(Duration::from_millis(500));
        assert!(!validates.is_finished() && office.lines().len() == 1, "{:?}", office.lines());
        // As the init leaves it.
        std::fs::write(&lock, LOCK).unwrap();
        office.desk.says("init.go", "");
        assert_eq!(validates.join().unwrap(), "envs/dev: valid.");
    });
    assert!(init.is_over());
    assert!(office.lines()[1].starts_with("validate"), "{:?}", office.lines());
}
