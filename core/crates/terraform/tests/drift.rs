//! What a plan that only looks has found.

mod common;

use common::*;
use overterm_terraform::drift::Drift;
use overterm_terraform::plan::Plan;
use serde_json::{Value, json};

/// Without `resource_changes`, as Terraform 1.17.1 writes one.
fn looked() -> Value {
    json!({
        "format_version": "1.2", "terraform_version": "1.17.1",
        "applyable": true, "complete": true, "errored": false,
        "resource_drift": [
            object("local_file.acme", json!({
                "actions": ["delete"], "before": {"content": "acme"}, "after": null,
                "before_sensitive": {}, "after_sensitive": false
            })),
            object("random_password.acme", json!({
                "actions": ["update"],
                "before": {"result": "acme-hunter2", "length": 24},
                "after": {"result": "acme-hunter2", "length": 32},
                "before_sensitive": {"result": true}, "after_sensitive": {"result": true}
            })),
        ],
        "output_changes": {
            "same": {"actions": ["no-op"], "before": "a", "after": "a"},
            "upper": {"actions": ["update"], "before": "ACME", "after": "acme"}
        },
        "prior_state": {"format_version": "1.0", "terraform_version": "1.17.1"}
    })
}

fn object(address: &str, change: Value) -> Value {
    let (kind, name) = address.split_once('.').unwrap();
    json!({
        "address": address, "mode": "managed", "type": kind, "name": name,
        "provider_name": "registry.terraform.io/acme/acme", "change": change
    })
}

fn with(changes: &[(&str, Value)]) -> Plan {
    let mut plan = looked();
    for (name, value) in changes {
        plan[name] = value.clone();
    }
    Plan::read(plan.to_string().as_bytes()).unwrap()
}

#[test]
fn what_it_found() {
    let plan = with(&[]);
    let drift = Drift::of(&plan).unwrap();
    assert_eq!(drift.gone[0].address, "local_file.acme");
    assert_eq!(drift.changed[0].address, "random_password.acme");
    assert_eq!(drift.outputs[0].name, "upper");
    assert!(drift.is_any() && drift.is_whole && drift.can_be_accepted());
    assert_eq!(
        drift.to_string(),
        "2 objects changed outside Terraform, 1 of them gone; 1 output changed"
    );
    assert_kept_back(&format!("{drift:?}"), &["acme-hunter2"]);
}

#[test]
fn what_moved_was_changed_by_nobody() {
    let same = json!({"actions": ["no-op"], "before": {"a": 1}, "after": {"a": 1}});
    let mut moved = object("acme_disk.new", same.clone());
    moved["previous_address"] = "acme_disk.old".into();
    let objects = json!([moved, object("acme_disk.stays", same)]);
    let plan = with(&[("resource_drift", objects), ("output_changes", json!({}))]);
    let drift = Drift::of(&plan).unwrap();
    assert_eq!((drift.changed.len(), drift.gone.len(), drift.moved.len()), (0, 0, 1));
    assert_eq!(drift.to_string(), "1 object moved to another address");
    assert!(drift.is_any() && drift.can_be_accepted());
}

#[test]
fn nothing_found_is_no_drift_only_where_all_was_looked_at() {
    let nothing = [("resource_drift", json!([])), ("output_changes", json!({}))];
    let nothing = |more: &[(&str, Value)]| with(&[&nothing[..], more].concat());
    let plan = nothing(&[("applyable", json!(false))]);
    let drift = Drift::of(&plan).unwrap();
    assert_eq!(drift.to_string(), "no drift");
    assert!(!drift.is_any() && !drift.can_be_accepted());

    for more in [("errored", json!(true)), ("complete", json!(false)), ("acme_new", json!([1]))] {
        let plan = nothing(std::slice::from_ref(&more));
        let said = Drift::of(&plan).unwrap().to_string();
        assert_eq!(said, "no drift found, but not everything was looked at", "{more:?}");
        let plan = with(&[more]);
        assert!(Drift::of(&plan).unwrap().to_string().starts_with("at least 2 objects"));
    }
    let errored = with(&[("errored", json!(true))]);
    assert!(!Drift::of(&errored).unwrap().can_be_accepted(), "whatever else it says");
    // The state may be written anew with nothing to name.
    assert!(Drift::of(&nothing(&[])).unwrap().can_be_accepted());
    // One that doesn't say whether it can be applied.
    assert!(!Drift::of(&nothing(&[("applyable", Value::Null)])).unwrap().can_be_accepted());
    assert!(Drift::of(&with(&[("applyable", Value::Null)])).unwrap().can_be_accepted());
}

/// To accept one of these would be to apply it.
#[test]
fn a_plan_that_changes_things_is_no_look() {
    assert_eq!(Drift::of(&Plan::read(REAL).unwrap()), None);
    let is_look = |change: Value| {
        let changes = json!([object("acme_disk.a", change)]);
        Drift::of(&with(&[("resource_changes", changes)])).is_some()
    };
    for (action, expected) in
        [("create", false), ("delete", false), ("acme", false), ("read", true), ("no-op", true)]
    {
        let change = json!({"actions": [action], "before": null, "after": null});
        assert_eq!(is_look(change), expected, "{action}");
    }
    let importing = json!({"id": "a-1"});
    assert!(!is_look(
        json!({"actions": ["no-op"], "before": {}, "after": {}, "importing": importing})
    ));
}
