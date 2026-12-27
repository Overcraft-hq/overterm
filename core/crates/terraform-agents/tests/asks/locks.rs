//! A lock file that isn't the base branch's, and providers that the repository brings: a
//! person hears of them.

use overterm_bridge::Reply;
use serde_json::json;

use crate::office::{LOCK, Office, SETTINGS, dev, has};

const VALID: &str = r#"{"format_version":"1.0","valid":true,"diagnostics":[]}"#;

fn office() -> Office {
    let office = Office::new();
    office.desk.says("validate.stdout", VALID);
    office
}

fn commits(office: &Office, lock: &str) {
    office.desk.has("envs/dev/.terraform.lock.hcl", lock);
    office.commit();
}

/// The same versions, by which other programs start.
fn other_hashes() -> String {
    LOCK.replace("\n}", "\n  hashes = [\"h1:an-agents-own\"]\n}")
}

#[test]
fn one_that_is_committed_and_not_mains_is_asked_about_once() {
    let office = office();
    assert_eq!(office.says("tf_validate", dev()), "envs/dev: valid.");
    assert!(office.asked().is_empty(), "main's own");

    let net = LOCK.replace("hashicorp/aws", "acme/net");
    let new = format!("{}{net}", LOCK.replace("6.2.0", "6.3.0"));
    commits(&office, &new);
    for _ in 0..2 {
        assert_eq!(office.says("tf_validate", dev()), "envs/dev: valid.");
    }
    let [question] = &office.asked()[..] else { panic!("asked once") };
    assert_eq!(question.title, "Start the providers of envs/dev for the agent?");
    has(
        &question.detail,
        &[
            "Its lock file isn't main's: acme/net 6.2.0 is new, hashicorp/aws 6.2.0 → 6.3.0.",
            "without your credentials",
        ],
    );
    // Another is another question, and what was agreed to stays agreed to.
    commits(&office, &LOCK.replace("6.2.0", "6.4.0"));
    office.says("tf_validate", dev());
    assert_eq!(office.asked().len(), 1);
    commits(&office, &new);
    office.says("tf_validate", dev());
    assert!(office.asked().is_empty());
}

#[test]
fn a_no_starts_no_provider() {
    let office = office();
    commits(&office, &other_hashes());
    office.person(|_| Reply::No);
    has(&office.refuses("tf_validate", dev()), &["The person declined tf_validate"]);
    has(&office.asked()[0].detail, &["the same versions with other hashes"]);
    assert!(office.lines().is_empty());
}

#[test]
fn what_isnt_committed_is_refused_without_a_question() {
    let office = office();
    office.desk.has("envs/dev/.terraform.lock.hcl", &other_hashes());
    has(&office.says("tf_validate", dev()), &["isn't committed"]);
    assert!(office.asked().is_empty() && office.lines().is_empty());
}

#[test]
fn where_the_branch_began_is_mains_too() {
    let office = office();
    // main goes on with a newer one, and the branch has the one it began with.
    office.git(&["switch", "-q", "main"]);
    commits(&office, &LOCK.replace("6.2.0", "6.3.0"));
    office.git(&["switch", "-q", "work"]);
    assert_eq!(office.says("tf_validate", dev()), "envs/dev: valid.");
    assert!(office.asked().is_empty());
}

#[test]
fn without_a_base_it_is_asked_about() {
    let office = office();
    office.desk.has("envs/new/main.tf", "resource \"aws_vpc\" \"a\" {}\n");
    office.desk.has("envs/new/.terraform.lock.hcl", LOCK);
    office.commit();
    office.says("tf_validate", json!({"root": "envs/new"}));
    has(&office.asked()[0].detail, &["main has no lock file for it."]);

    office.git(&["branch", "-q", "-D", "main"]);
    office.says("tf_validate", dev());
    let detail = &office.asked()[0].detail;
    has(detail, &["no other branch to compare", "It names hashicorp/aws 6.2.0."]);
}

#[test]
fn a_plan_has_it_in_its_own_question() {
    let office = office();
    office.desk.says("plan.exit", "1");
    let plan = |office: &Office| {
        let said = office.says("tf_plan", dev());
        let id = said.rsplit("id ").next().unwrap().trim_end_matches('.').to_owned();
        let run = office.session.plan_called(&id).unwrap();
        run.wait(std::time::Duration::from_secs(20));
    };
    plan(&office);
    assert!(!office.asked()[0].detail.contains("lock file"));
    // The same providers by their names.
    commits(&office, &other_hashes());
    plan(&office);
    let [question] = &office.asked()[..] else { panic!("asked again, once") };
    has(
        &question.detail,
        &["agreed to a plan of it before", "with other hashes", "may have written this one"],
    );
    office.says("tf_validate", dev());
    plan(&office);
    assert!(office.asked().is_empty(), "it is known by now");
}

#[test]
fn a_test_with_real_things_has_one_question_for_both() {
    let office = office();
    office.desk.has("envs/dev/main.tf", "resource \"aws_vpc\" \"a\" {}\n");
    office.desk.has("envs/dev/net.tftest.hcl", "run \"makes\" {}\n");
    commits(&office, &LOCK.replace("6.2.0", "6.3.0"));
    let _ = office.call("tf_test", dev());
    let [question] = &office.asked()[..] else { panic!("asked once") };
    has(&question.detail, &["real infrastructure", "Its lock file isn't main's"]);
    assert_eq!(office.lines().len(), 1);

    // Another is written, and committed, while the person reads.
    let (lock, git) = (office.desk.folder().join(".terraform.lock.hcl"), office.git_of_its_own());
    office.person(move |_| {
        std::fs::write(&lock, LOCK.replace("6.2.0", "7.0.0")).unwrap();
        let own = ["-c", "user.name=a", "-c", "user.email=a@globex.test"];
        git(&[&own[..], &["commit", "-q", "--no-gpg-sign", "-a", "-m", "b"]].concat());
        Reply::Yes(String::new())
    });
    has(&office.refuses("tf_test", dev()), &["has changed since the person was asked"]);
    assert_eq!(office.lines().len(), 1);
}

/// Whatever the lock file says: it came the same way.
#[test]
fn providers_that_the_repository_brings_are_asked_about() {
    const BRINGS: &str = "It may start providers that came with the repository, not from a \
                          registry: 1 file in ";
    let office = office();
    office.desk.says("plan.exit", "1");
    let provider = ".terraform/providers/x/provider";
    office.desk.has(&format!("envs/dev/{provider}"), "a program");
    office.says("tf_validate", dev());
    assert!(office.asked().is_empty(), "an init here has fetched it");

    office.git(&["add", "--force", &format!("envs/dev/{provider}")]);
    for tool in ["tf_plan", "tf_validate"] {
        let _ = office.call(tool, dev());
        let asked = office.asked();
        if tool == "tf_validate" {
            assert!(asked.is_empty(), "one yes is for the same files");
            continue;
        }
        let [question] = &asked[..] else { panic!("asked once") };
        has(&question.detail, &[BRINGS, "They may be any program."]);
    }
    // Another in its place is another question, of a check as well.
    office.desk.has(&format!("envs/dev/{provider}"), "another program");
    office.person(|_| Reply::No);
    let before = office.lines().len();
    office.refuses("tf_validate", dev());
    let [question] = &office.asked()[..] else { panic!("asked again") };
    has(&question.detail, &[BRINGS, "without your credentials"]);
    assert!(!question.detail.contains("lock file"), "that is main's");
    assert_eq!(office.lines().len(), before);
}

#[test]
fn a_test_with_real_things_names_them_too() {
    let office = office();
    office.desk.has("envs/dev/main.tf", "resource \"aws_vpc\" \"a\" {}\n");
    office.desk.has("envs/dev/net.tftest.hcl", "run \"makes\" {}\n");
    office.desk.has("envs/dev/.terraform/x", "a program");
    office.git(&["add", "--force", "envs/dev/.terraform/x"]);
    office.commit();
    let _ = office.call("tf_test", dev());
    let [question] = &office.asked()[..] else { panic!("asked once") };
    has(&question.detail, &["real infrastructure", "came with the repository"]);
}

/// They can start any program, and a run with the person's variables has them. A check has
/// settings of ours.
#[test]
fn terraforms_settings_from_the_repository_are_named() {
    const SAYS: &str = "own settings from a file of the repository, ";
    let office = office();
    office.desk.says("plan.exit", "1");
    office.desk.has(&format!("envs/dev/{SETTINGS}"), "provider_installation {}\n");
    office.commit();
    office.says("tf_validate", dev());
    assert!(office.asked().is_empty());
    let _ = office.call("tf_plan", dev());
    let [question] = &office.asked()[..] else { panic!("asked once") };
    has(&question.detail, &[SAYS, SETTINGS, "any program as a provider"]);
}
