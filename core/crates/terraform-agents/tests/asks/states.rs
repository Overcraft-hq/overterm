//! What an agent reads of a state.

use overterm_terraform::state::{Listed, State};
use overterm_terraform_run::session::Contents;
use serde_json::json;

use crate::desk::SECRET;
use crate::office::{Office, dev, has};

const STATE: &str = r#"{"format_version":"1.0","values":{
    "outputs":{"url":{"sensitive":false,"type":"string","value":"https://acme.test"},
        "password":{"sensitive":true,"type":"string","value":"acme-hunter2"}},
    "root_module":{"resources":[{"address":"aws_db.a","mode":"managed","type":"aws_db",
        "name":"a","provider_name":"aws","sensitive_values":{"password":true},
        "values":{"password":"acme-hunter2","size":1,"private_key_id":"acme-kid"}}]}}}"#;

/// The agent's own state: a file of the checkout.
fn local() -> Office {
    let office = Office::new();
    office.desk.has("envs/dev/main.tf", "resource \"aws_db\" \"a\" {}\n");
    office.desk.has("envs/dev/terraform.tfstate", "{}");
    office.desk.says("state-list.stdout", "aws_db.a\nmodule.net.aws_vpc.b\n");
    office.desk.says("show.stdout", STATE);
    office
}

#[test]
fn a_state_elsewhere_is_the_persons_to_open() {
    let office = Office::new();
    for (tool, arguments) in [
        ("tf_state_list", dev()),
        ("tf_state_show", json!({"root": "envs/dev", "address": "aws_db.a"})),
        ("tf_outputs", dev()),
    ] {
        has(&office.refuses(tool, arguments), &["s3 · acme/net.tfstate", "Ask the person"]);
    }
    assert!(office.lines().is_empty());

    let state = State::read(STATE.as_bytes()).unwrap();
    let listed = Listed { addresses: vec!["aws_db.a".to_owned()], others: 0 };
    office.session.keep_state(office.place("envs/dev"), Contents { listed, state: Some(state) }, 0);
    let said = office.says("tf_state_list", dev());
    has(&said, &["(From the state the person read in Overterm just now.)", "  aws_db.a"]);
    let said = office.says("tf_state_show", json!({"address": "aws_db.a"}));
    has(&said, &["size = 1", "private_key_id = (sensitive)"]);
    let outputs = office.says("tf_outputs", dev());
    has(&outputs, &["url (string) = \"https://acme.test\"", "password (string): sensitive"]);
    assert!(!format!("{said}{outputs}").contains(SECRET) && !said.contains("acme-kid"));
    assert!(office.lines().is_empty(), "nothing was run for it");
}

#[test]
fn its_own_is_read_with_no_credential() {
    let office = local();
    let said = office.says("tf_state_list", dev());
    has(&said, &["by the agent's own read", "  aws_db.a", "module.net:"]);
    let said = office.says("tf_state_show", json!({"address": "aws_db.a"}));
    has(&said, &["size = 1"]);
    assert!(!said.contains(SECRET));
    has(&office.says("tf_state_show", json!({"address": "aws_db"})), &["Close: aws_db.a"]);
    for call in office.desk.calls() {
        assert!(!call.all("variable").contains(&"AWS_SECRET_ACCESS_KEY"));
    }
    // Its values start its providers, its addresses don't.
    std::fs::remove_file(office.desk.folder().join(".terraform.lock.hcl")).unwrap();
    has(&office.refuses("tf_outputs", dev()), &["starts its providers", "no .terraform.lock.hcl"]);
    office.says("tf_state_list", dev());
}

#[test]
fn an_object_of_production_is_the_persons_to_look_at() {
    let office = local();
    office.production("envs/dev");
    let said = office.says("tf_state_show", json!({"address": "aws_db.a"}));
    has(&said, &["envs/dev is production: tf_state_show is off there"]);
    assert!(office.lines().is_empty());
    has(&office.says("tf_state_list", dev()), &["PRODUCTION", "aws_db.a"]);
}
