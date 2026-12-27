use std::path::Path;

use futures::executor::block_on;
use overterm_platform::Folder;
use overterm_platform::process::ProcessId;
use overterm_terraform::agent;
use overterm_terraform::state::Listed;
use overterm_terraform_run::{Error, Refused};

use crate::desk::{Desk, SECRET, eventually};

const S3: &str =
    "terraform {\n  backend \"s3\" {\n    bucket = \"acme\"\n    key = \"net.tfstate\"\n  }\n}\n";
const STATE: &str = r#"{"format_version":"1.0","values":{
    "outputs":{"password":{"sensitive":true,"type":"string","value":"acme-hunter2"}},
    "root_module":{"resources":[{"address":"acme_disk.a","mode":"managed","type":"acme_disk",
        "name":"a","provider_name":"acme","sensitive_values":{"key":true},
        "values":{"key":"acme-hunter2","note":"is acme-hunter2","private_key_id":"acme-kid"}}]}}}"#;

fn has_state(desk: &Desk) {
    desk.says("state-list.stdout", "acme_disk.a\nmodule.net.acme_disk.b[0]\n");
    desk.says("show.stdout", STATE);
}

#[test]
fn the_person_reads_it_with_their_credentials_and_masked() {
    let desk = Desk::new();
    has_state(&desk);
    let state = block_on(desk.terraform().state(&desk.root("envs/dev", S3))).unwrap();
    let listed = block_on(state.addresses()).unwrap();
    assert_eq!(listed.addresses, ["acme_disk.a", "module.net.acme_disk.b[0]"]);
    let values = block_on(state.values()).unwrap();
    assert!(!format!("{values:?}").contains(SECRET), "{values:?}");
    assert!(format!("{values:?}").contains("acme-kid"));

    let calls = desk.calls();
    let lines = calls.iter().map(|call| call.all("argument").join(" "));
    assert_eq!(lines.collect::<Vec<_>>(), ["state list -no-color", "show -json -no-color"]);
    for call in calls {
        assert!(call.all("variable").contains(&"AWS_SECRET_ACCESS_KEY"));
        assert_eq!(call.one("TF_WORKSPACE"), "default", "and not the shell's");
        assert_eq!(Path::new(call.one("HOME")), desk.home());
    }
}

#[test]
fn another_workspace_is_selected_and_none_is_made() {
    let desk = Desk::new();
    let root = desk.root("envs/dev", S3);
    let select = |name: &str| block_on(desk.terraform().select(&root, name));
    for odd in ["-or-create", "", "a b", ".."] {
        assert!(matches!(select(odd), Err(Refused::NoWorkspace(_))), "{odd}");
    }
    let hcp = desk.root("envs/hcp", "terraform {\n  cloud {}\n}\n");
    let there = block_on(desk.terraform().select(&hcp, "live"));
    assert!(matches!(there, Err(Refused::RunsElsewhere)));
    assert!(desk.calls().is_empty());

    select("live").unwrap();
    let calls = desk.calls();
    assert_eq!(calls[0].all("argument"), ["workspace", "select", "live"]);
    assert!(!calls[0].all("variable").contains(&"TF_WORKSPACE"), "it would refuse any");
    desk.says("workspace-select-live.stderr", "\nWorkspace \"live\" doesn't exist.\n");
    desk.says("workspace-select-live.exit", "1");
    let why = select("live").unwrap_err().to_string();
    assert!(why.contains("as it was") && why.contains("doesn't exist"), "{why}");
}

#[test]
fn an_agent_reads_a_file_of_its_checkout_with_no_credential() {
    let desk = Desk::new();
    has_state(&desk);
    desk.has("envs/dev/.terraform/environment", "live");
    desk.has("envs/dev/terraform.tfstate.d/live/terraform.tfstate", "{}");
    let root = desk.root("envs/dev", "");
    let state = desk.terraform().state_for_agent(&root, &desk.open()).unwrap();
    assert_eq!(block_on(state.addresses()).unwrap().addresses.len(), 2);
    let values = block_on(state.values()).unwrap();
    let said = agent::resource(&values, "acme_disk.a", "envs/dev").unwrap();
    assert!(said.contains("private_key_id = (sensitive)"), "less than the person sees: {said}");
    assert!(!format!("{said}{values:?}").contains(SECRET));

    let calls = desk.calls();
    let lines = calls.iter().map(|call| call.all("argument").join(" "));
    assert_eq!(lines.collect::<Vec<_>>(), ["state list -no-color", "show -json -no-color"]);
    let scratch = desk.platform.folders().path(Folder::Cache).join("terraform");
    for call in calls {
        let theirs = ["AWS_SECRET_ACCESS_KEY", "SSH_AUTH_SOCK", "TF_VAR_password"];
        assert!(call.all("variable").iter().all(|name| !theirs.contains(name)));
        assert_eq!(Path::new(call.one("HOME")), scratch.join("home"));
        assert_eq!(Path::new(call.one("TF_CLI_CONFIG_FILE")), scratch.join("terraformrc"));
        assert_eq!(call.one("TF_WORKSPACE"), "live");
    }
}

#[test]
fn an_agent_reads_no_other() {
    let desk = Desk::new();
    has_state(&desk);
    let refused = |config: &str| {
        let root = desk.root("envs/dev", config);
        desk.terraform().state_for_agent(&root, &desk.open()).unwrap_err()
    };
    let elsewhere =
        "terraform {\n  backend \"local\" {\n    path = \"../../../a.tfstate\"\n  }\n}\n";
    for config in [S3, elsewhere, "terraform {\n  cloud {\n    organization = \"acme\"\n  }\n}\n"] {
        assert!(matches!(refused(config), Refused::NotForAgents), "{config}");
    }
    desk.has("envs/dev/.terraform/environment", "gone");
    assert!(matches!(refused(""), Refused::NoWorkspace(name) if name == "gone"));
    desk.has("envs/dev/.terraform/environment", "a b");
    assert!(matches!(refused(""), Refused::OddWorkspace));
    desk.has(
        "envs/dev/.terraform/terraform.tfstate",
        r#"{"version":3,"backend":{"type":"local","config":{"path":"a.tfstate"}}}"#,
    );
    assert!(matches!(refused(S3), Refused::BackendChanged));
    assert!(desk.calls().is_empty(), "not even the backend is asked");
}

#[test]
fn a_workspace_that_is_gone_is_not_made_by_looking() {
    let desk = Desk::new();
    desk.says("workspace-list.stdout", "* default\n");
    desk.has("envs/dev/.terraform/environment", "gone");
    let gone = block_on(desk.terraform().state(&desk.root("envs/dev", S3))).unwrap_err();
    assert!(matches!(gone, Refused::NoWorkspace(name) if name == "gone"));
    assert_eq!(desk.calls().len(), 1);
}

/// It takes no other from anybody, and `workspace list` would say that it is there.
#[test]
fn hcp_terraform_has_the_workspace_that_the_settings_name() {
    let desk = Desk::new();
    has_state(&desk);
    let config = "terraform {\n  cloud {\n    organization = \"acme\"\n    workspaces {\n      \
                  name = \"net\"\n    }\n  }\n}\n";
    desk.has("envs/dev/.terraform/environment", "net");
    let state = block_on(desk.terraform().state(&desk.root("envs/dev", config))).unwrap();
    assert_eq!(block_on(state.addresses()).unwrap().addresses.len(), 2);
    let calls = desk.calls();
    assert_eq!((calls.len(), calls[0].all("TF_WORKSPACE").len()), (1, 0));
}

#[test]
fn what_goes_wrong_is_said_without_a_value() {
    let desk = Desk::new();
    let state = block_on(desk.terraform().state(&desk.root("envs/dev", S3))).unwrap();
    desk.says("state-list.exit", "1");
    desk.says(
        "state-list.stderr",
        "No state file was found!\n\nState management commands require a state file.\n",
    );
    assert_eq!(block_on(state.addresses()).unwrap(), Listed::default(), "nothing was applied yet");
    desk.says("state-list.stderr", "Error: Backend initialization required, please run init\n");
    let error = block_on(state.addresses()).unwrap_err();
    assert_eq!(error.to_string(), "Backend initialization required, please run init");

    desk.says("show.stdout", format!("{{\"format_version\":\"1.0\",\"values\":\"{SECRET}\"}}"));
    let error = block_on(state.values()).unwrap_err();
    assert!(matches!(error, Error::Answer("terraform show", _)));
    assert!(!format!("{error} {error:?}").contains(SECRET));
    desk.says("show.exit", "1");
    desk.says("show.stderr", "Error: Failed to load plugin schemas\n");
    let error = block_on(state.values()).unwrap_err();
    assert_eq!(error.to_string(), "Failed to load plugin schemas");
}

#[test]
fn it_ends_when_nobody_wants_the_answer() {
    let desk = Desk::new();
    has_state(&desk);
    desk.says("show.hangs", "");
    let state = block_on(desk.terraform().state(&desk.root("envs/dev", S3))).unwrap();
    let mut reading = Box::pin(state.values());
    let context = &mut std::task::Context::from_waker(std::task::Waker::noop());
    assert!(reading.as_mut().poll(context).is_pending());
    eventually("it is started", || !desk.calls().is_empty());
    let id = ProcessId::of(desk.calls()[0].one("process").parse().unwrap()).expect("it runs");
    drop(reading);
    eventually("it ends", || !id.is_running());
}
