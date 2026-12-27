//! A state as Terraform writes it.

mod common;

use common::*;
use overterm_terraform::agent;
use overterm_terraform::state::{Error, Listed, State, grouped};
use overterm_terraform::value::Value;
use serde_json::json;

fn text(text: &str) -> Value {
    Value::Text(text.into())
}

#[test]
fn it_is_read_by_name_and_masked() {
    let state = State::read(STATE).unwrap();
    assert_eq!(state.terraform_version.as_deref(), Some("1.17.1"));
    let addresses = [
        "terraform_data.acme_api",
        "terraform_data.globex",
        "terraform_data.acme_list[0]",
        "data.terraform_remote_state.globex",
        "module.acme_net.terraform_data.inner",
    ];
    assert_eq!(state.addresses(), addresses);
    assert_eq!(state.resources[4].module.as_deref(), Some("module.acme_net"));
    assert_eq!(state.resources[2].index.as_deref(), Some("0"));
    assert!(state.resources[3].is_data);

    let api = state.resource("terraform_data.acme_api").unwrap().values.as_ref().unwrap();
    let (input, output) = (api.field("input").unwrap(), api.field("output").unwrap());
    assert_eq!(input.field("password"), Some(&Value::Sensitive), "marked");
    assert_eq!(output.field("password"), Some(&Value::Sensitive), "and where it isn't");
    assert_eq!(input.field("name"), Some(&text("acme-api")));
    assert_eq!(input.field("port"), Some(&Value::Number("8443".into())));
    let globex = state.resource("terraform_data.globex").unwrap();
    assert!(globex.is_tainted);
    assert_eq!(globex.depends_on, ["terraform_data.acme_api"]);
    let input = globex.values.as_ref().unwrap().field("input").unwrap();
    assert_eq!(input.field("token"), Some(&Value::Sensitive), "by its name");
    assert_eq!(input.field("key_name"), Some(&text("globex-key")));
    assert_eq!(input.field("kms_key_id"), Some(&text("alias/globex")));
}

#[test]
fn a_sensitive_output_has_no_value() {
    let state = State::read(STATE).unwrap();
    let of = |name| state.outputs.iter().find(|output| output.name == name).unwrap();
    for name in ["db_password", "pin"] {
        assert!(of(name).is_sensitive && of(name).value.is_none(), "{name}");
    }
    assert_eq!(of("pin_copy").value, Some(Value::Sensitive), "a number marked elsewhere");
    let leak = of("leak").value.as_ref().unwrap();
    assert_eq!(leak.field("password"), Some(&Value::Sensitive));
    assert_eq!(leak.field("note"), Some(&Value::Sensitive), "one that holds another");
    assert_eq!(of("api_url").value, Some(text("https://acme-api.example.test:8443/v1")));
    assert_eq!(of("names").kind, "list(string)");
    assert_eq!(of("leak").kind, "object({name=string, note=string, password=string, port=number})");
}

#[test]
fn no_secret_is_left_in_what_is_read() {
    let state = State::read(STATE).unwrap();
    let agents = state.for_agent();
    let mut said = vec![
        format!("{state:?}"),
        format!("{agents:#?}"),
        agent::outputs(&agents, "envs/dev"),
        agent::addresses("envs/dev", state.addresses(), 100),
    ];
    for address in state.addresses() {
        said.push(agent::resource(&agents, address, "envs/dev").unwrap());
    }
    for said in said {
        assert_kept_back(&said, &SECRETS);
        assert_kept_back(&said, &[PIN, "planted", "schema_version"]);
    }
}

#[test]
fn an_agent_is_kept_from_more() {
    let whole = json!({ "format_version": "1.0", "values": {
        "outputs": { "session_key": { "sensitive": false, "value": "acme-session", "type": "string" } },
        "root_module": { "resources": [{
            "address": "a.b", "type": "a", "name": "b", "provider_name": "p",
            "values": { "private_key_id": "acme-kid", "region": "eu-west-1", "auth": { "x": "acme-x" }, "key": null },
        }] },
    } });
    let person = state(&whole);
    assert_eq!(person.outputs[0].value, Some(text("acme-session")));
    let agent = person.for_agent();
    assert!(agent.outputs[0].is_sensitive && agent.outputs[0].value.is_none());
    assert_eq!(
        agent::resource(&agent, "a.b", "envs/dev").unwrap(),
        "a.b in envs/dev (a, p)\n  auth = (sensitive)\n  key = null\n  private_key_id = (sensitive)\n  \
         region = \"eu-west-1\"\nMasked by Terraform's sensitive marks and Overterm's rules: a value \
         marked sensitive is never shown."
    );
    assert_eq!(agent::resource(&agent, "a.c", "envs/dev"), None);
    let outputs = "Outputs of envs/dev (1):\n  session_key (string): sensitive — never shown\n";
    assert!(agent::outputs(&agent, "envs/dev").starts_with(outputs));
}

#[test]
fn an_empty_one_and_one_that_is_none() {
    let read = |json: &str| State::read(json.as_bytes());
    assert_eq!(read(r#"{"format_version":"2.0"}"#), Err(Error::Format(Some("2.0".into()))));
    assert!(matches!(read("tok-acme-123"), Err(Error::NotJson { .. })));
    let empty = read(r#"{"format_version":"1.0"}"#).unwrap();
    assert!(empty.resources.is_empty() && empty.outputs.is_empty());
    assert_eq!(agent::outputs(&empty.for_agent(), "x"), "x has no outputs in its state.");

    let silent = json!({ "format_version": "1.0", "values": { "outputs": { "x": { "value": SECRETS[0] } } } });
    let silent = state(&silent);
    assert!(silent.outputs[0].is_sensitive, "one that doesn't say is sensitive");
    assert_eq!((&*silent.outputs[0].kind, &silent.outputs[0].value), ("?", &None));

    for odd in [json!(7), json!({ "root_module": { "resources": [{ "address": SECRETS[0] }] } })] {
        let whole = json!({ "format_version": "1.0", "values": odd }).to_string();
        let error = read(&whole).unwrap_err();
        assert_eq!(error, Error::Part("values"), "{whole}");
        assert_kept_back(&error.to_string(), &SECRETS);
    }
    let mut module = json!({ "resources": [] });
    for _ in 0..40 {
        module = json!({ "child_modules": [module] });
    }
    let whole = json!({ "format_version": "1.0", "values": { "root_module": module } });
    assert_eq!(read(&whole.to_string()), Err(Error::Part("values")), "deeper than any is");
}

#[test]
fn the_object_in_use_is_found_before_the_one_left() {
    let resource = |deposed: Option<&str>| json!({ "address": "a.b", "type": "a", "name": "b", "deposed_key": deposed, "values": {} });
    let whole = |all: &[serde_json::Value]| json!({ "format_version": "1.0", "values": { "root_module": { "resources": all } } });
    let both = state(&whole(&[resource(Some("abcd1234")), resource(None)]));
    assert_eq!(both.resource("a.b").unwrap().deposed, None);
    assert_eq!(both.addresses(), ["a.b"]);
    let left = state(&whole(&[resource(Some("abcd1234"))])).for_agent();
    let said = agent::resource(&left, "a.b", "x").unwrap();
    assert!(said.contains("Deposed object abcd1234:") && said.contains("No attributes"), "{said}");
}

#[test]
fn a_list_of_addresses() {
    let printed = "terraform_data.acme_api\nterraform_data.acme_list[0]\r\n\n\
                   module.acme_net.terraform_data.inner\nmodule.a[\"x.y\"].module.b.aws_x.y[0]\n\
                   -flag\n-\u{301}target=a.b\nNo state file was found!\n";
    let listed = Listed::read(printed);
    assert_eq!((listed.addresses.len(), listed.others), (4, 3));
    let all = || listed.addresses.iter().map(|address| &**address);
    let modules = |filter| -> Vec<Option<String>> {
        grouped(all(), filter).iter().map(|group| group.module.map(Into::into)).collect()
    };
    let (net, nested) = (Some("module.acme_net".into()), Some("module.a[\"x.y\"].module.b".into()));
    assert_eq!(modules(""), [None, nested, net.clone()]);
    assert_eq!(modules(" INNER"), [net]);
    assert!(modules("nowhere").is_empty());
    // A line's end in a key is no end of the line.
    let odd = Listed::read("a.b[\"x\u{2028}aws_iam_user.c\"]\na.b[\"\u{202E}\"]\n");
    assert_eq!(odd.addresses.len(), 2);
    let said = agent::addresses("envs/dev", all().take(2), 1);
    let expected = "State of envs/dev: 2 resources.\n\nroot module:\n  terraform_data.acme_api\n… 1 more left out";
    assert_eq!(said, expected);
}

#[test]
fn a_state_is_whole_when_it_has_an_end() {
    use overterm_terraform::state::{Head, is_printed};
    let is_whole = |json: &[u8]| Head::read(json).is_some();
    let state = r#"{"version": 4, "terraform_version": "1.17.3", "serial": 7,
        "lineage": "0b1c", "outputs": {}, "resources": [{"a": [1, {"b": "}"}]}]}"#;
    assert!(is_whole(state.as_bytes()));
    assert!(is_whole(format!("{state}\n").as_bytes()));
    let head = Head::read(state.as_bytes()).unwrap();
    assert_eq!(head.to_string(), "lineage 0b1c, serial 7, 1 resource");
    for end in [0, 1, 40, state.len() - 1] {
        assert!(!is_whole(&state.as_bytes()[..end]), "{end}");
    }
    for no_state in ["{}", r#"{"version":4,"serial":1,"lineage":""}"#, r#"{"serial":1}"#, "[]"] {
        assert!(!is_whole(no_state.as_bytes()), "{no_state}");
    }
    assert!(!is_whole(format!("{state}{state}").as_bytes()));

    let line = |state: &str| {
        let state = state.replace('\n', " ");
        format!("{{\"@message\":\"Emergency state dump\",\"type\":\"log\",\"state\":{state}}}\n")
    };
    let whole = line(state);
    assert_eq!(is_printed(whole.as_bytes()), Some(true));
    assert_eq!(is_printed(&whole.as_bytes()[..whole.len() - 9]), Some(false), "the disk was full");
    assert_eq!(is_printed(line("{}").as_bytes()), Some(false));
    assert_eq!(is_printed(br#"{"@message":"Releasing state lock"}"#), None);
}
