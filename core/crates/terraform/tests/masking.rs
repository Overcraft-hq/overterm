//! What is marked in one place is masked in every other, whatever the place.

mod common;

use common::*;
use overterm_terraform::agent::{self, MOST_LINES, Of};
use overterm_terraform::plan::Plan;
use overterm_terraform::value::Value;
use proptest::prelude::*;
use serde_json::json;

fn after(change: serde_json::Value) -> Value {
    plan(&common::change(change)).changes[0].after.clone().unwrap()
}

#[test]
fn numbers_and_short_ones_are_known_by_their_value() {
    let input = json!({ "pin": 73911, "code": "q7Z", "port": 8443, "label": "q7Z-not-alone" });
    let whole = with(
        change(json!({
            "actions": ["create"],
            "after": { "input": input, "output": { "pin": 73911, "code": "q7Z", "big": 12345678901234567890123_u128.to_string() } },
            "after_sensitive": { "input": { "pin": true, "code": true } },
        })),
        json!({
            "variables": { "acme_pin": { "value": 73911 }, "acme_code": { "value": "q7Z" } },
            "configuration": { "root_module": { "variables": {
                "acme_pin": { "sensitive": true }, "acme_code": { "sensitive": true },
            } } },
        }),
    );
    let plan = plan(&whole);
    let after = plan.changes[0].after.as_ref().unwrap();
    let of = |part: &str, name: &str| after.field(part).unwrap().field(name).unwrap().said(99);
    assert_eq!(of("output", "pin"), "(sensitive)");
    assert_eq!(of("output", "code"), "(sensitive)");
    assert_eq!(of("input", "port"), "8443");
    assert_eq!(of("input", "label"), "\"q7Z-not-alone\"", "too short to be looked for in others");
    let said = agent::plan(&plan.for_agent(), &Of::default(), MOST_LINES);
    for said in [format!("{plan:?}"), said] {
        assert_kept_back(&said, &["73911", "\"q7Z\""]);
    }
}

#[test]
fn a_number_is_kept_digit_by_digit() {
    let whole = r#"{"format_version":"1.2","resource_changes":[{"address":"a.b","type":"a","name":"b",
        "change":{"actions":["create"],"after":{"n":12345678901234567890123,"m":12345678901234567890123,"f":1.50},
        "after_sensitive":{"n":true}}}]}"#;
    let plan = Plan::read(whole.as_bytes()).unwrap();
    let after = plan.changes[0].after.as_ref().unwrap();
    assert_eq!(after.said(99), "{f = 1.50, m = (sensitive), n = (sensitive)}");
}

#[test]
fn nothing_is_said_of_what_is_in_a_sensitive_value() {
    let whole = change(json!({
        "actions": ["update"],
        "before": { "users": { "alice": "a", "bob": "b" }, "list": ["x"], "tags": { "a": 1 } },
        "after": { "users": { "bob": "b" }, "list": ["x", "y"], "tags": { "a": 2 } },
        "before_sensitive": { "users": true, "list": true },
        "after_sensitive": { "users": true, "list": true },
    }));
    let plan = plan(&whole);
    let changed: Vec<String> = plan.changes[0].changed.iter().map(ToString::to_string).collect();
    assert_eq!(changed, ["list", "tags.a", "users"], "no key of it, and not how many there are");
    assert_kept_back(&format!("{plan:?}"), &["alice", "bob"]);
}

#[test]
fn a_mark_that_does_not_fit_marks_all() {
    let of = |value: serde_json::Value, mirror: serde_json::Value| {
        let change = json!({
            "actions": ["update"], "after": { "x": value }, "after_sensitive": { "x": mirror },
        });
        after(change).field("x").unwrap().said(99)
    };
    assert_eq!(of(json!(["s3cr3t"]), json!({ "0": true })), "(sensitive)");
    assert_eq!(of(json!(["s3cr3t"]), json!([false, true])), "(sensitive)");
    assert_eq!(of(json!("s3cr3t"), json!([[{ "a": true }]])), "(sensitive)");
    assert_eq!(of(json!(["plain"]), json!({})), "[\"plain\"]");
    assert_eq!(of(json!(["plain", "s3cr3t"]), json!([false, true])), "[\"plain\", (sensitive)]");
    assert_eq!(of(json!(null), json!(true)), "(sensitive)", "nor that there is none");
}

#[test]
fn it_is_looked_for_wherever_it_may_be_marked() {
    let secret = SECRETS[0];
    let unmarked = json!({
        "actions": ["update"], "before": { "user_data": "a" },
        "after": { "user_data": format!("run --with {secret}"), "list": [secret] },
    });
    let read = |more: serde_json::Value| {
        let plan = plan(&with(change(unmarked.clone()), more));
        format!("{plan:?}")
    };
    assert!(read(json!({})).contains(secret), "nobody says it is one");
    let data = json!({ "prior_state": { "values": { "root_module": { "child_modules": [{
        "resources": [{
            "address": "data.vault_x.y", "type": "vault_x", "name": "y",
            "values": { "secret": [secret] }, "sensitive_values": { "secret": [true] },
        }],
    }] } } } });
    let drifted = json!({
        "actions": ["update"], "before": { "x": secret }, "before_sensitive": { "x": true },
    });
    let stays = json!({
        "actions": ["no-op"], "after": { "x": secret }, "after_sensitive": { "x": true },
    });
    for (more, place) in [
        (data, "what a data source read"),
        (json!({ "resource_drift": [resource("a.b", drifted)] }), "what drifted"),
        (json!({ "resource_drift": [resource("a.b", stays)] }), "what stays as it is"),
        (
            json!({ "output_changes": { "x": { "actions": ["no-op"], "after": { "a": secret }, "after_sensitive": true } } }),
            "an output",
        ),
        (
            json!({ "action_invocations": [{ "address": "action.a.b", "config_values": { "c": secret }, "config_sensitive": { "c": true } }] }),
            "an action",
        ),
        (
            json!({ "variables": { "x": { "value": { "a": [secret] } } }, "configuration": { "root_module": { "variables": { "x": { "sensitive": true } } } } }),
            "a variable",
        ),
        (
            json!({ "variables": { "x": { "value": secret } }, "configuration": 7 }),
            "a variable, where nothing says which are",
        ),
    ] {
        assert_kept_back(&read(more), &[secret]);
        assert!(!place.is_empty());
    }
}

#[test]
fn names_keys_and_addresses_hold_none() {
    let secret = SECRETS[0];
    let whole = json!({
        "format_version": "1.2",
        "terraform_version": secret,
        "resource_changes": [with(
            resource("a.b", json!({
                "actions": ["create", "delete"],
                "before": { "p": { secret: 1 }, "s": secret }, "after": { "p": { secret: 2 }, "s": secret },
                "before_sensitive": { "s": true }, "after_sensitive": { "s": true },
                "after_unknown": { "p": { format!("{secret}-2"): true } },
                "replace_paths": [["p", secret]], "importing": { "id": secret },
            })),
            json!({
                "address": format!("a.b[\"{secret}\"]"), "index": secret, "previous_address": format!("a.c[\"{secret}\"]"),
                "module_address": secret, "deposed": secret, "action_reason": secret, "provider_name": secret,
            }),
        )],
        "configuration": { "root_module": {
            "resources": [{ "address": secret, "expressions": { secret: { "references": [secret] } } }],
            "outputs": { secret: { "expression": { "references": [secret] } } },
        } },
        "checks": [{ "address": { "to_display": secret }, "status": secret }],
        "action_invocations": [{ "address": secret, "type": secret, "lifecycle_action_trigger": { "action_trigger_event": secret } }],
        "output_changes": { secret: { "actions": ["create"], "after": 1 } },
        secret: 1,
    });
    let plan = plan(&whole);
    let said = agent::plan(&plan.for_agent(), &Of::default(), MOST_LINES);
    assert!(said.contains("? ") || said.contains("a.b[\"••••••\"]"), "{said}");
    assert_kept_back(&format!("{plan:?}{said}"), &[secret]);
}

/// A key Terraform doesn't have yet, in every object there is.
#[test]
fn a_key_nobody_named_shows_nothing() {
    /// Those that hold names of somebody's own, each with what it must be, and
    /// what is a value.
    const LEFT: [&str; 14] = [
        "before",
        "after",
        "after_unknown",
        "before_sensitive",
        "after_sensitive",
        "values",
        "sensitive_values",
        "config_values",
        "config_sensitive",
        "output_changes",
        "variables",
        "outputs",
        "module_calls",
        "expressions",
    ];
    const PLANTED_SECRET: &str = "planted-SECRET";
    fn plant(whole: &mut serde_json::Value, planted: &mut usize) {
        match whole {
            serde_json::Value::Object(fields) => {
                for (_, field) in fields.iter_mut().filter(|(name, _)| !LEFT.contains(&&***name)) {
                    plant(field, planted);
                }
                fields.insert("zz_new".into(), json!({ "is": PLANTED_SECRET }));
                *planted += 1;
            }
            serde_json::Value::Array(items) => {
                items.iter_mut().for_each(|item| plant(item, planted));
            }
            _ => {}
        }
    }
    for whole in [REAL, PLANTED] {
        let mut whole = serde_json::from_slice(whole).unwrap();
        let mut planted = 0;
        plant(&mut whole, &mut planted);
        assert!(planted > 25, "{planted}");
        let plan = plan(&whole);
        assert_kept_back(&format!("{plan:?}"), &[PLANTED_SECRET]);
        assert!(plan.not_understood.contains(&"zz_new".into()));
    }
    let mut whole: serde_json::Value = serde_json::from_slice(STATE).unwrap();
    let mut planted = 0;
    plant(&mut whole, &mut planted);
    plant(&mut whole["values"]["root_module"], &mut planted);
    assert!(planted > 6, "{planted}");
    assert_kept_back(&format!("{:?}", state(&whole)), &[PLANTED_SECRET]);
}

#[test]
fn a_credential_nobody_marked_is_known_by_its_look() {
    let value = after(json!({ "actions": ["create"], "after": {
        "url": "postgres://acme:hunter22@db.acme.example/app",
        "environment": "PASSWORD=hunter22 REGION=eu-west-1",
        "policy": "{\"password\":\"hunter22\"}",
        "arn": "arn:aws:iam::123456789012:role/acme",
        "manifest": {
            "kind": "Secret", "metadata": { "name": "db" },
            "data": { "x": "aHVudGVyMjI=" }, "stringData": { "y": "hunter22" }, "type": "Opaque",
        },
        "config_map": { "kind": "ConfigMap", "data": { "x": "shown" } },
    } }));
    let said = format!("{value:?}");
    assert_kept_back(&said, &["hunter22", "aHVudGVyMjI="]);
    for shown in ["db.acme.example/app", "REGION=eu-west-1", "role/acme", "Opaque", "shown"] {
        assert!(said.contains(shown), "{shown} in {said}");
    }
}

/// A value, the mirror of it, and whether something in it is marked. Every text
/// and number in it is one of its own.
fn marked() -> impl Strategy<Value = (serde_json::Value, serde_json::Value)> {
    let leaf =
        (0..1_000_000_u32, any::<bool>(), any::<bool>()).prop_map(|(id, is_marked, is_text)| {
            let word = if is_marked { "hide" } else { "show" };
            let value = match (is_text, is_marked) {
                (true, _) => json!(format!("{word}-{id:06}")),
                (false, true) => json!(7_000_000_000_u64 + u64::from(id)),
                (false, false) => json!(id),
            };
            (value, json!(is_marked))
        });
    leaf.prop_recursive(4, 40, 5, |inner| {
        let list = prop::collection::vec(inner.clone(), 0..5).prop_map(|all| {
            let (values, marks): (Vec<_>, Vec<_>) = all.into_iter().unzip();
            (json!(values), json!(marks))
        });
        let object = prop::collection::btree_map("[a-e]", inner, 0..5).prop_map(|all| {
            let mut value = json!({});
            let mut marks = json!({});
            for (name, (field, mark)) in all {
                value[&name] = field;
                // Terraform leaves out what isn't marked.
                if mark != json!(false) {
                    marks[&name] = mark;
                }
            }
            (value, marks)
        });
        prop_oneof![list, object]
    })
}

/// The texts in `value` that begin with `hide`, and the numbers that stand for
/// one.
fn hidden(value: &serde_json::Value, found: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) if text.starts_with("hide") => found.push(text.clone()),
        serde_json::Value::Number(number) if number.as_u64() >= Some(7_000_000_000) => {
            found.push(number.to_string());
        }
        serde_json::Value::Array(items) => items.iter().for_each(|item| hidden(item, found)),
        serde_json::Value::Object(fields) => fields.values().for_each(|field| hidden(field, found)),
        _ => {}
    }
}

proptest! {
    #[test]
    fn no_marked_value_is_ever_left((value, mirror) in marked(), other in marked()) {
        let mut secrets = Vec::new();
        hidden(&value, &mut secrets);
        let copies = json!({ "copy": value, "text": secrets.join(" and "), "keys": secrets });
        let whole = change(json!({
            "actions": ["update"], "before": { "x": value, "y": other.0 },
            "after": { "x": other.0, "y": copies }, "before_sensitive": { "x": mirror, "y": other.1 },
            "after_sensitive": { "x": other.1 },
        }));
        let plan = plan(&whole);
        let said = agent::plan(&plan.for_agent(), &Of::default(), MOST_LINES);
        let said = format!("{plan:?}{:?}{said}", plan.for_agent());
        hidden(&other.0, &mut secrets);
        for secret in &secrets {
            prop_assert!(!said.contains(&**secret), "{} in {}", secret, said);
        }
        // And what isn't marked is there.
        let shown = serde_json::to_string(&other.0).unwrap();
        for word in shown.split('"').filter(|word| word.starts_with("show")) {
            prop_assert!(said.contains(word), "{} not in {}", word, said);
        }
    }

    #[test]
    fn no_bytes_are_too_odd(bytes in prop::collection::vec(any::<u8>(), 0..200), at in 0..20_000_usize) {
        let _ = Plan::read(&bytes);
        // One byte of a whole plan is another.
        let mut whole = PLANTED.to_vec();
        let at = at % whole.len();
        whole[at] = bytes.first().copied().unwrap_or(b'"');
        if let Err(error) = Plan::read(&whole) {
            assert_kept_back(&format!("{error}{error:?}"), &["acme", "globex"]);
        }
    }
}
