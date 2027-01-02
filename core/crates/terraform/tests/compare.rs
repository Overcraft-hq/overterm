//! One resource of a plan and two plans side by side, as an agent reads them.

mod common;

use common::*;
use overterm_terraform::agent::{self, MOST_LINES};
use overterm_terraform::compare::{Comparison, Difference};
use overterm_terraform::plan::Plan;
use serde_json::{Value, json};

fn object(address: &str, actions: &[&str], after: Value) -> Value {
    let (kind, name) = address.split_once('.').unwrap();
    let before = json!({"size": 1, "name": "a", "password": "acme-hunter2"});
    json!({
        "address": address, "mode": "managed", "type": kind, "name": name,
        "provider_name": "registry.terraform.io/acme/acme",
        "change": {
            "actions": actions, "before": before, "after": after,
            "before_sensitive": {"password": true}, "after_sensitive": {"password": true}
        }
    })
}

fn plan(changes: Value, outputs: Value) -> Plan {
    let expression = |read: &str| json!({"references": [format!("{read}.id"), read]});
    let resource = |address: &str, expressions: Value| {
        let (kind, name) = address.split_once('.').unwrap();
        json!({"address": address, "mode": "managed", "type": kind, "name": name,
            "provider_config_key": "acme", "expressions": expressions})
    };
    let json = json!({
        "format_version": "1.2", "terraform_version": "1.17.1", "applyable": true,
        "complete": true, "errored": false, "resource_changes": changes,
        "output_changes": outputs, "prior_state": {"format_version": "1.0"},
        "configuration": {"root_module": {
            "resources": [
                resource("acme_net.a", json!({})),
                resource("acme_disk.b", json!({"net": expression("acme_net.a")})),
                resource("acme_disk.c", json!({"net": expression("acme_net.ab")})),
            ],
            "outputs": {"net": {"expression": expression("acme_net.a")}}
        }}
    });
    Plan::read(json.to_string().as_bytes()).unwrap()
}

fn after(size: u32) -> Value {
    json!({"size": size, "name": "a", "password": "acme-hunter3"})
}

#[test]
fn what_the_newer_plan_does_otherwise() {
    let output = |after: &str| json!({"actions": ["update"], "before": "a", "after": after});
    let older = plan(
        json!([
            object("acme_net.a", &["update"], after(2)),
            object("acme_net.b", &["update"], after(2)),
            object("acme_net.same", &["update"], after(2)),
            object("acme_net.gone", &["delete"], Value::Null),
            object("acme_net.quiet", &["no-op"], after(1)),
        ]),
        json!({"same": output("b"), "other": output("b")}),
    );
    let newer = plan(
        json!([
            object("acme_net.a", &["update"], after(3)),
            object("acme_net.b", &["delete", "create"], after(2)),
            object("acme_net.same", &["update"], after(2)),
            object("acme_net.new", &["create"], after(2)),
            object("acme_net.quiet", &["no-op"], after(1)),
        ]),
        json!({"same": output("b"), "other": output("c")}),
    );
    let comparison = Comparison::of(&older, &newer);
    let found: Vec<_> = comparison.resources.iter().map(|one| (&*one.address, one.what)).collect();
    assert_eq!(
        found,
        [
            ("acme_net.b", Difference::Action),
            ("acme_net.new", Difference::New),
            ("acme_net.a", Difference::Values),
            ("acme_net.gone", Difference::Gone),
        ],
        "what is riskier now is first"
    );
    assert_eq!((comparison.same, comparison.outputs.len()), (1, 1));
    let a = &comparison.resources[2];
    assert_eq!(a.values[0].0.to_string(), "size");
    assert_eq!(a.not_compared[0].to_string(), "password");
    assert!(Comparison::of(&older, &older).is_same());

    let said = agent::comparison(
        ("the plan before", &older.for_agent()),
        ("the last", &newer.for_agent()),
        MOST_LINES,
    );
    for line in [
        "the plan before → the last: 1 new, 1 gone, 1 with another action, 1 with other values, \
         1 output.",
        "another action: acme_net.b  update → replace (riskier)",
        "    size: 2 → 3",
        "    sensitive in both, not compared: password",
        "other update = \"b\" → other update = \"c\"",
    ] {
        assert!(said.contains(line), "{line}\nin\n{said}");
    }
    assert_kept_back(&format!("{said}{comparison:?}"), &["acme-hunter2", "acme-hunter3"]);
}

/// That one plan writes it out is no leave to show it beside the one that doesn't: it may be
/// the same secret.
#[test]
fn what_one_of_them_hides_is_shown_of_neither() {
    let of = |values: Value, hidden: Value, output: Value| {
        let mut change = object("acme_net.a", &["update"], values);
        change["change"]["after_sensitive"] = hidden;
        plan(json!([change]), json!({ "note": output }))
    };
    let output = |value: &str, hidden: bool| {
        json!({ "actions": ["update"], "before": "x", "after": value,
            "before_sensitive": hidden, "after_sensitive": hidden })
    };
    let told =
        || of(json!({"net": {"size": "acme-hunter7"}}), json!({}), output("acme-hunter7", false));
    let hides = || {
        of(
            json!({"net": {"size": "acme-hunter7"}}),
            json!({"net": true}),
            output("acme-hunter7", true),
        )
    };
    for (older, newer) in [(told(), hides()), (hides(), told())] {
        let comparison = Comparison::of(&older, &newer);
        let one = &comparison.resources[0];
        let paths: Vec<_> = one.in_one_alone.iter().map(ToString::to_string).collect();
        assert_eq!((one.what, &*paths), (Difference::Values, &["net".to_owned()][..]));
        assert!(one.values.is_empty() && one.not_compared.is_empty());
        assert_eq!(comparison.outputs.len(), 1);
        let both = [("a", &older.for_agent()), ("b", &newer.for_agent())];
        let said = agent::comparison(both[0], both[1], MOST_LINES);
        assert_kept_back(&format!("{said}{comparison:?}"), &["acme-hunter7"]);
    }
    // Hidden whole in one, and by its parts in the other.
    let parts = of(
        json!({"net": {"size": "acme-hunter7"}}),
        json!({"net": {"size": true}}),
        output("x", true),
    );
    let both = Comparison::of(&parts, &hides());
    assert!(both.resources.iter().all(|one| one.values.is_empty() && one.in_one_alone.is_empty()));
    // Where there was nothing, what is there now is news and no secret is told.
    let nothing = of(json!({"net": null}), json!({}), output("x", true));
    let now = Comparison::of(&nothing, &hides());
    assert_eq!(now.resources[0].values.len(), 1);
    assert!(now.outputs.is_empty(), "sensitive in both");
}

#[test]
fn one_resource_and_who_reads_it() {
    let plan = plan(
        json!([
            object("acme_net.a", &["update"], after(2)),
            object("acme_net.b", &["no-op"], after(1)),
        ]),
        json!({}),
    );
    let plan = plan.for_agent();
    let said = agent::change(&plan, "acme_net.a").unwrap();
    for line in [
        "~ acme_net.a  update",
        "Provider: registry.terraform.io/acme/acme",
        "  size: 1 → 2",
        "Read in its module's code by: acme_disk.b, output net",
    ] {
        assert!(said.contains(line), "{line}\nin\n{said}");
    }
    assert!(!said.contains("acme_disk.c"), "acme_net.ab is another: {said}");
    assert_kept_back(&said, &["acme-hunter2", "acme-hunter3"]);
    assert!(agent::change(&plan, "acme_net.b").unwrap().starts_with("acme_net.b stays"));
    assert_eq!(agent::change(&plan, "acme_net"), None);
    let addresses = || plan.changes.iter().map(|change| &*change.address);
    assert_eq!(agent::near(addresses(), "acme_net").count(), 2);
    assert_eq!(agent::near(addresses(), "").count(), 0);
}

#[test]
fn a_plan_of_terraforms_own_is_said_one_by_one() {
    let plan = Plan::read(REAL).unwrap().for_agent();
    for change in plan.changes.iter().chain(&plan.drift) {
        let said = agent::change(&plan, &change.address).unwrap();
        assert_kept_back(&said, &SECRETS);
    }
    let api = agent::change(&plan, "terraform_data.acme_api").unwrap();
    assert!(api.starts_with("± terraform_data.acme_api  replace (delete, then create)"), "{api}");
    assert!(api.contains("forces replacement"), "{api}");
}
