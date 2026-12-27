//! Plans as Terraform writes them, and as nobody should.

mod common;

use common::*;
use overterm_terraform::agent::{self, MOST_LINES, Of};
use overterm_terraform::plan::{Action, Error, Import, Plan, folded};
use overterm_terraform::value::Value;
use serde_json::json;

fn of(root: &str) -> Of<'_> {
    Of { root, ..Of::default() }
}

fn said(plan: &Plan) -> String {
    agent::plan(&plan.for_agent(), &of("envs/dev"), MOST_LINES)
}

fn text(text: &str) -> Option<Value> {
    Some(Value::Text(text.into()))
}

#[test]
fn no_secret_is_left_in_what_is_read() {
    for json in [REAL, PLANTED] {
        let whole = std::str::from_utf8(json).unwrap();
        assert!(SECRETS.iter().all(|secret| whole.contains(secret)), "each is there to be found");
        let plan = Plan::read(json).unwrap();
        let of = Of { root: "envs/dev", file: Some("envs/dev/acme.tfplan"), ..Of::default() };
        assert_kept_back(&format!("{plan:?}"), &SECRETS);
        assert_kept_back(&format!("{:#?}", plan.for_agent()), &SECRETS);
        assert_kept_back(&agent::plan(&plan.for_agent(), &of, MOST_LINES), &SECRETS);
        for address in plan.changes.iter().chain(&plan.drift).map(|change| &change.address) {
            assert!(!address.is_empty());
        }
    }
}

#[test]
fn a_plan_of_terraforms_own() {
    let plan = Plan::read(REAL).unwrap();
    let counts = plan.counts();
    assert_eq!(
        counts.sentence(),
        "Plan: 1 to import, 1 to add, 4 to change, 2 to destroy. 1 to forget. Actions: 1 to invoke."
    );
    assert_eq!(counts.bar(), "+0 ~4 -1 ±1 ⊘1 →1 ⇣1 ⚠1 ⚡1");
    assert_eq!(counts.reads, 1);

    let of = |address: &str| {
        plan.changes.iter().find(|change| change.address == address).unwrap_or_else(|| {
            panic!("no {address}");
        })
    };
    let api = of("terraform_data.acme_api");
    assert_eq!(api.action, Action::DeleteThenCreate);
    assert_eq!(api.replace_paths[0].to_string(), "triggers_replace");
    assert_eq!(api.reason.as_deref(), Some("replace_because_cannot_update"));
    assert_eq!(plan.references[&api.block]["triggers_replace"], ["var.acme_name"]);
    let moved = plan.changes.iter().find(|change| change.is_move()).unwrap();
    assert_eq!(moved.previous_address.as_deref(), Some("terraform_data.acme_before"));
    assert_eq!((moved.action, &moved.before), (Action::None, &None), "what stays has no values");
    assert_eq!(of("terraform_data.acme_imported").import, Some(Import::Id("p-9hUg".into())));
    assert!(of("data.terraform_remote_state.globex").is_data);
    assert_eq!(of("terraform_data.acme_tags[1]").index.as_deref(), Some("1"));
    assert_eq!(of("terraform_data.acme_tags[1]").block, "terraform_data.acme_tags");

    assert_eq!(plan.not_understood, ["acme_future"]);
    assert_eq!(plan.prior_state.as_ref().unwrap().terraform_version.as_deref(), Some("1.17.1"));
    let variables: Vec<_> =
        plan.variables.iter().map(|one| (&*one.name, one.is_sensitive)).collect();
    assert_eq!(variables, [("acme_db_password", true), ("acme_name", false)]);
    assert_eq!(plan.is_applyable, Some(true));
}

#[test]
fn a_value_is_masked_by_its_mark_and_by_its_name() {
    let plan = Plan::read(REAL).unwrap();
    let db = plan.changes.iter().find(|one| one.address == "terraform_data.acme_db").unwrap();
    let after = db.after.as_ref().unwrap();
    let input = |name| after.field("input").unwrap().field(name);
    assert_eq!(input("password"), Some(&Value::Sensitive), "marked");
    assert_eq!(input("client_secret"), Some(&Value::Sensitive), "by its name");
    assert_eq!(input("key_name").cloned(), text("acme-key-2"), "a key's name is there to be read");
    assert_eq!(input("kms_key_id").cloned(), text("acme-kms-1"));
    assert_eq!(after.field("output"), Some(&Value::Unknown));
    let changed: Vec<String> = db.changed.iter().map(ToString::to_string).collect();
    assert_eq!(changed, ["input.key_name", "output"], "its password stays as it is");

    let output = |name| plan.outputs.iter().find(|output| output.name == name).unwrap();
    assert!(output("db_password").is_sensitive);
    assert_eq!((&output("db_password").before, &output("db_password").after), (&None, &None));
    assert_eq!(output("api_name").after, Some(Value::Unknown));
    let config = plan.actions[0].config.as_ref().unwrap();
    assert_eq!(config.field("command"), Some(&Value::Sensitive));
    assert_eq!(config.field("note").cloned(), text("acme"));
    let of = "after_create of terraform_data.acme_api";
    assert_eq!(plan.actions[0].trigger.as_deref(), Some(of));
    assert_eq!(plan.drift[0].changed[0].to_string(), "input.password", "a path and no value");
}

#[test]
fn an_agent_reads_what_goes_first() {
    let said = said(&Plan::read(REAL).unwrap());
    for line in [
        "Plan of envs/dev, made by Terraform 1.17.1 at 2026-11-08T11:42:46Z.",
        "Partly understood: Overterm doesn't read acme_future — left out.",
        "Destroys, replaces and forgets first:\n± terraform_data.acme_api  replace (delete, then create) — replace_because_cannot_update; forced by triggers_replace ← var.acme_name\n- terraform_data.acme_old  delete — delete_because_no_resource_config\n⊘ terraform_data.acme_forgotten",
        "⚡ action.local_command.acme_notify (local_command) — after_create of terraform_data.acme_api; config {command = (sensitive), note = \"acme\"}",
        "~ terraform_data.acme_tags[0] ×3 (terraform_data.acme_tags[0], terraform_data.acme_tags[1], terraform_data.acme_tags[2]) — input.rev",
        "→ terraform_data.acme_moved ← terraform_data.acme_before",
        "⇣ terraform_data.acme_imported ← p-9hUg",
        "⚠ terraform_data.acme_db update — input.password",
        "Data sources read during apply: 1.",
        "Outputs: api_name update = (known after apply); db_password no-op (sensitive)",
        "Variables (names only): acme_db_password (sensitive), acme_name",
        "Checks: 1 pass.",
    ] {
        assert!(said.contains(line), "{line}\nin\n{said}");
    }
}

#[test]
fn what_there_is_no_room_for_is_counted() {
    let plan = Plan::read(REAL).unwrap().for_agent();
    let short = agent::plan(&plan, &of("x"), 2);
    let (risky, rest) = short.split_once("Creates and updates:").unwrap();
    assert!(risky.contains("\n± ") && risky.contains("\n- "), "{short}");
    assert!(risky.contains("… 2 more left out"), "{short}");
    for section in rest.split("\n\n").take(4) {
        assert!(section.contains("more left out"), "{section} in {short}");
    }
}

#[test]
fn a_part_may_be_missing_but_not_the_format() {
    let empty = json!({ "format_version": "1.2" });
    let read = plan(&empty);
    assert_eq!((read.changes.len(), &read.prior_state, read.is_applyable), (0, &None, None));
    assert!(read.is_complete && !read.has_errored && read.not_understood.is_empty());
    assert!(said(&read).contains("No prior state"));
    let nulls = json!({ "format_version": "1.0", "resource_changes": null, "configuration": null });
    assert_eq!(plan(&nulls).not_understood, [""; 0]);

    let of = |json: &str| Plan::read(json.as_bytes()).unwrap_err();
    assert_eq!(of(r#"{"format_version":"2.0"}"#), Error::Format(Some("2.0".into())));
    for format in [r#""0.1\n""#, "\"tok-acme-123\"", "\"\"", "1.2", "\"1.\"", "null"] {
        let error = of(&format!("{{\"format_version\":{format}}}"));
        assert_eq!(error, Error::Format(None), "{format}");
    }
    assert_eq!(of("{}"), Error::Format(None));
    assert_eq!(of("not json").to_string(), "not Terraform's JSON (line 1, column 2)");
}

#[test]
fn what_cannot_be_read_is_never_taken_for_nothing() {
    let delete = resource("terraform_data.acme", json!({ "actions": ["delete"] }));
    for odd in [
        json!([delete, 7]),
        json!([delete, { "address": "a.b" }]),
        json!([with(delete.clone(), json!({ "address": null }))]),
        json!([with(delete.clone(), json!({ "change": { "actions": "delete" } }))]),
        json!({ "a": delete }),
        json!("tok-acme-123"),
    ] {
        let whole = json!({ "format_version": "1.2", "resource_changes": odd }).to_string();
        let error = Plan::read(whole.as_bytes()).unwrap_err();
        assert_eq!(error, Error::Part("resource_changes"), "{whole}");
        assert_kept_back(&format!("{error} {error:?}"), &["acme"]);
    }
    let deep = format!("{}{}", "[".repeat(100), "]".repeat(100));
    let whole = format!(
        r#"{{"format_version":"1.2","resource_changes":[{{"address":"a.b","type":"a","name":"b",
            "change":{{"actions":["update"],"after":{{"x":{deep}}}}}}}]}}"#
    );
    assert_eq!(Plan::read(whole.as_bytes()).unwrap_err(), Error::Part("resource_changes"));

    let with_odd = |odd| with(change(json!({ "actions": ["delete"] })), odd);
    // A mark that can't be read would leave a value to be seen.
    for part in
        ["prior_state", "variables", "action_invocations", "resource_drift", "output_changes"]
    {
        let whole = with_odd(json!({ part: [[SECRETS[0]]] })).to_string();
        let error = Plan::read(whole.as_bytes()).unwrap_err();
        assert_eq!(error, Error::Part(part));
        assert_eq!(error.to_string(), format!("Overterm can't read its {part}"));
    }
    // What takes nothing from the changes is said to be missing.
    let read = plan(&with_odd(json!({ "checks": [7], "configuration": 7 })));
    assert_eq!(read.counts().delete, 1);
    assert_eq!(read.not_understood, ["configuration", "checks"]);
}

#[test]
fn an_action_nobody_knows_is_the_first_of_the_risky() {
    let of = |actions: serde_json::Value| plan(&change(json!({ "actions": actions })));
    let unknown = of(json!(["obliterate"]));
    assert_eq!(unknown.changes[0].action, Action::Unknown);
    assert_eq!(unknown.not_understood, ["an action"]);
    let said = said(&unknown);
    assert!(said.contains("? terraform_data.acme  an action Overterm doesn't know"), "{said}");
    assert!(said.contains("0 to destroy. 1 by an action Overterm doesn't know."), "{said}");
    assert_eq!(of(json!([])).changes[0].action, Action::Unknown);
    assert_eq!(of(json!(["create", "delete"])).changes[0].action, Action::CreateThenDelete);

    for order in [json!(["create", "forget"]), json!(["forget", "create"])] {
        let left = of(order);
        assert!(left.changes[0].action.is_replace() && left.not_understood.is_empty());
        let sentence = "Plan: 1 to add, 0 to change, 0 to destroy. 1 to forget.";
        assert_eq!(left.counts().sentence(), sentence, "its old one is destroyed by nobody");
        let line = "± terraform_data.acme  replaced, the old one left behind";
        assert!(self::said(&left).contains(line));
    }
}

#[test]
fn a_change_says_which_object_it_is_of() {
    let module = json!({
        "address": "module.net[\"a].b\"].terraform_data.acme[\"x]y\"]", "module_address": "module.net[\"a].b\"]",
        "index": "x]y", "deposed": "abcd1234", "action_reason": null,
    });
    let changed =
        json!({ "actions": ["delete", "create"], "replace_paths": [["disk", 0, "kms_key_id"]] });
    let reads = |name: &str| json!({ "references": [name] });
    let configuration = json!({ "root_module": { "module_calls": { "net": { "module": { "resources": [{
        "address": "terraform_data.acme",
        "expressions": {
            "disk": [{ "kms_key_id": reads("var.key"), "size": { "constant_value": { "references": ["tok-acme-123"] } } }],
            "count": reads("var.count"),
        },
    }] } } } } });
    let whole = json!({
        "format_version": "1.2", "configuration": configuration,
        "resource_changes": [with(resource("terraform_data.acme", changed), module)],
    });
    let plan = plan(&whole);
    let change = &plan.changes[0];
    assert_eq!(change.block, "module.net.terraform_data.acme");
    assert_eq!(change.index.as_deref(), Some("\"x]y\""));
    assert_eq!(plan.references[&change.block]["disk"], ["var.key"], "read in a block in a module");
    let said = said(&plan);
    assert!(said.contains("(deposed object abcd1234, left by a replacement)"), "{said}");
    assert!(said.contains("forced by disk[0].kms_key_id ← var.key"), "{said}");
}

#[test]
fn an_import_counts_however_it_is_said() {
    let of = |import| {
        let read = plan(&change(json!({ "actions": ["no-op"], "importing": import })));
        assert_eq!(read.counts().imported, 1);
        read.changes[0].import.clone().unwrap()
    };
    assert_eq!(of(json!({ "id": "p-1" })), Import::Id("p-1".into()));
    assert_eq!(of(json!({ "identity": { "account": "tok-acme-123" } })), Import::Identity);
    assert_eq!(of(json!({ "unknown": true })), Import::Later);
}

#[test]
fn only_what_changes_alike_is_folded() {
    let update = |address: &str, tag: &str| {
        let changed = json!({ "actions": ["update"], "before": { tag: 1 }, "after": { tag: 2 } });
        with(resource(address, changed), json!({ "index": 0 }))
    };
    let changes = [
        update("aws_x.a[0]", "tags"),
        update("aws_x.b[0]", "tags"),
        update("aws_x.a[\"]\"]", "tags"),
        update("aws_x.a[2]", "size"),
        with(update("aws_x.a[3]", "tags"), json!({ "module_address": "module.m" })),
    ];
    let plan = plan(&json!({ "format_version": "1.2", "resource_changes": changes }));
    let groups: Vec<Vec<&str>> = folded(&plan.changes)
        .iter()
        .map(|group| group.iter().map(|change| &*change.address).collect())
        .collect();
    let expected: [&[&str]; 4] =
        [&["aws_x.a[0]", "aws_x.a[\"]\"]"], &["aws_x.b[0]"], &["aws_x.a[2]"], &["aws_x.a[3]"]];
    assert_eq!(groups, expected);
}

#[test]
fn an_output_is_said_before_and_after() {
    let output = |actions: &str, before: &str, after: &str, marked: bool| {
        json!({
            "actions": [actions], "before": before, "after": after,
            "before_sensitive": marked, "after_sensitive": false,
        })
    };
    let whole = json!({
        "format_version": "1.2",
        "variables": { "acme_db_password": { "value": SECRETS[0] } },
        "configuration": { "root_module": {
            "variables": { "acme_db_password": { "sensitive": true } },
            "outputs": { "acme_url": { "expression": { "references": ["aws_lb.acme.dns_name"] } } },
        } },
        "output_changes": {
            "acme_url": output("update", "https://old.acme.example", "https://new.acme.example", false),
            "acme_copied": output("update", SECRETS[0], "rotated", false),
            "acme_db": output("update", SECRETS[0], "x", true),
            "acme_token": output("update", SECRETS[1], "tok-acme-new", false),
            "acme_later": { "actions": ["create"], "before": null, "after_unknown": true },
        },
    });
    let plan = plan(&whole);
    assert_kept_back(&format!("{plan:?}"), &SECRETS);
    let of = |name| {
        let output = plan.outputs.iter().find(|output| output.name == name).unwrap();
        (output.before.clone(), output.after.clone())
    };
    let url = (text("https://old.acme.example"), text("https://new.acme.example"));
    assert_eq!(of("acme_url"), url);
    assert_eq!(of("acme_copied"), (Some(Value::Sensitive), text("rotated")), "marked elsewhere");
    assert_eq!(of("acme_db"), (None, None));
    assert_eq!(of("acme_token"), (Some(Value::Sensitive), Some(Value::Sensitive)));
    assert_eq!(of("acme_later"), (None, Some(Value::Unknown)));
    assert_eq!(plan.output_references["acme_url"], ["aws_lb.acme.dns_name"]);
}
