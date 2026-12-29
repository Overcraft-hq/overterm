use serde_json::json;

use super::*;
use crate::history::compare::Change;

fn live(version: &str, replicas: u32) -> Value {
    json!({ "apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": { "name": "cart", "namespace": "shop", "uid": "u-1", "generation": 3,
            "resourceVersion": version, "creationTimestamp": "2026-12-01T00:00:00Z",
            "labels": { "app": "cart", "team": "till" },
            "annotations": { "kubectl.kubernetes.io/last-applied-configuration": "{}" },
            "managedFields": [{ "manager": "helm" }] },
        "spec": { "replicas": replicas, "template": { "spec": { "containers": [
            { "name": "app", "image": "acme/cart:1", "env": [
                { "name": "DB_PASSWORD", "value": "hunter22" },
                { "name": "LEVEL", "value": "info" } ] },
            { "name": "side", "env": [{ "name": "DB_PASSWORD", "value": "swordfish" }] } ] } } },
        "status": { "replicas": replicas } })
}

fn object(json: &Value) -> Object {
    Object::of(json.clone()).unwrap()
}

#[test]
fn the_text_has_nothing_of_the_servers_and_no_password() {
    let text = text(&live("41", 3)).unwrap();
    for word in ["status", "uid", "41", "generation", "managedFields", "last-applied", "2026"] {
        assert!(!text.contains(word), "{word} in {text}");
    }
    assert!(!text.contains("hunter22") && !text.contains("swordfish"), "{text}");
    assert!(text.contains("replicas: 3") && text.contains(MASK) && text.contains("info"));
}

#[test]
fn what_is_typed_is_that_object_at_that_version() {
    let live = live("41", 3);
    let typed = text(&live).unwrap().replace("replicas: 3", "replicas: 5");
    let object = manifest(&typed, &live).unwrap();
    assert_eq!(object["metadata"]["uid"], "u-1");
    assert_eq!(object["metadata"]["resourceVersion"], "41");
    assert_eq!(object["spec"]["replicas"], 5);
    assert!(object.get("status").is_none() && object["metadata"].get("managedFields").is_none());
    // Each has its own back, though both have one name.
    let env = |at: usize| &object["spec"]["template"]["spec"]["containers"][at]["env"][0]["value"];
    assert_eq!((env(0), env(1)), (&json!("hunter22"), &json!("swordfish")));

    // The same with no line for the namespace; with another there is nothing to guess.
    let without = typed.replace("  namespace: shop\n", "");
    assert_eq!(manifest(&without, &live).unwrap()["metadata"]["namespace"], "shop");
    for (from, to) in [
        ("namespace: shop", "namespace: payments"),
        ("  name: cart\n", "  name: cart-2\n"),
        ("kind: Deployment", "kind: StatefulSet"),
        ("apps/v1", "apps/v1beta1"),
    ] {
        let why = manifest(&typed.replacen(from, to, 1), &live).unwrap_err();
        assert!(why.contains("isn't changed here"), "{why}");
    }
}

#[test]
fn a_mask_is_never_sent() {
    let live = live("41", 3);
    let typed = text(&live).unwrap();
    // Under another name, or in another container, nobody knows what it stands for.
    let moved = typed.replacen("name: DB_PASSWORD", "name: API_TOKEN", 1);
    let why = manifest(&moved, &live).unwrap_err();
    assert!(why.starts_with("API_TOKEN has"), "{why}");
    let half = typed.replacen(MASK, &format!("{MASK}x"), 1);
    assert!(manifest(&half, &live).is_err());
    // One that is typed is what is typed.
    let own = typed.replacen(MASK, "tr0ub4dor", 1);
    let object = manifest(&own, &live).unwrap();
    assert!(object.to_string().contains("tr0ub4dor") && object.to_string().contains("swordfish"));
    // Twice in one environment: whose is it?
    let mut twice = live.clone();
    let env = &mut twice["spec"]["template"]["spec"]["containers"][1]["env"];
    let again = json!({ "name": "DB_PASSWORD", "value": "other" });
    env.as_array_mut().unwrap().push(again);
    assert!(manifest(&text(&twice).unwrap(), &twice).is_err());
}

#[test]
fn what_isnt_yaml_is_said_with_its_line() {
    let live = live("41", 3);
    let why = manifest("kind: Deployment\nspec: [1, 2\nmore: {", &live).unwrap_err();
    assert!(why.starts_with("Line ") && why.contains("no YAML"), "{why}");
    let two = text(&live).unwrap() + "---\nkind: Pod\n";
    assert!(manifest(&two, &live).unwrap_err().contains("no more than one"));
    assert!(manifest("", &live).is_err() && manifest("[]", &live).is_err());
}

#[test]
fn an_untouched_text_follows_the_object() {
    let mut buffer = Buffer::new(&object(&live("41", 3))).unwrap();
    let typed = buffer.base().to_owned();
    // Its state alone moves its version.
    let mut other = live("42", 3);
    other["status"]["replicas"] = json!(2);
    assert_eq!(buffer.served(&object(&other), &typed), None);
    let text = buffer.served(&object(&live("43", 4)), &typed).unwrap();
    assert!(text.contains("replicas: 4") && buffer.base() == text && buffer.now == Now::Same);
}

#[test]
fn edits_are_never_taken_away() {
    let mut buffer = Buffer::new(&object(&live("41", 3))).unwrap();
    let typed = buffer.base().replace("team: till", "team: desk");
    assert_eq!(buffer.served(&object(&live("42", 3)), &typed), None);
    assert_eq!(buffer.now, Now::Same, "only its state");
    assert_eq!(buffer.served(&object(&live("43", 4)), &typed), None);
    assert!(matches!(&buffer.now, Now::Moved(text) if text.contains("replicas: 4")));
    // Back as it was: there is nothing to say any more.
    buffer.served(&object(&live("44", 3)), &typed);
    assert_eq!(buffer.now, Now::Same);
    buffer.served(&object(&live("45", 4)), &typed);
    buffer.keep();
    assert!(buffer.now == Now::Same && buffer.base().contains("replicas: 4"));

    buffer.gone();
    assert_eq!(buffer.now, Now::Gone);
    let mut other = live("50", 4);
    other["metadata"]["uid"] = json!("u-2");
    assert_eq!(buffer.served(&object(&other), &typed), None);
    assert_eq!(buffer.now, Now::Replaced);
}

#[test]
fn what_was_applied_is_followed_again() {
    let begun = Buffer::new(&object(&live("41", 3))).unwrap();
    let typed = begun.base().replace("replicas: 3", "replicas: 5");
    // The answer first, then the object.
    let mut buffer = begun.clone();
    assert_eq!(buffer.applied(&typed, &typed), None);
    assert!(buffer.awaits() && buffer.base() == typed);
    // The one from before comes once more.
    assert_eq!(buffer.served(&object(&live("41", 3)), &typed), None);
    assert!(buffer.awaits());
    assert_eq!(buffer.served(&object(&live("42", 5)), &typed), None);
    assert!(!buffer.awaits() && buffer.now == Now::Same);
    // The other way round, with what the server made of it.
    let mut buffer = begun.clone();
    let mut made = live("42", 5);
    made["spec"]["paused"] = json!(false);
    buffer.served(&object(&made), &typed);
    assert!(matches!(buffer.now, Now::Moved(_)));
    let text = buffer.applied(&typed, &typed).unwrap();
    assert!(text.contains("paused: false") && buffer.now == Now::Same && buffer.base() == text);
    // Somebody typed on meanwhile: that stays.
    let mut buffer = begun;
    let more = typed.replace("team: till", "team: desk");
    assert_eq!(buffer.applied(&typed, &more), None);
    assert_ne!(buffer.base(), more);
}

#[test]
fn what_would_change_is_shown_without_a_password() {
    let (before, mut after) = (live("41", 3), live("42", 5));
    after["spec"]["template"]["spec"]["containers"][0]["env"][0]["value"] = json!("tr0ub4dor");
    let lines = difference(&before, &after);
    let of = |change| {
        let all = lines.iter().filter(move |it| it.change == change);
        all.map(|it| it.text.trim().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(of(Change::Removed), ["replicas: 3", &format!("value: {MASK} (before)")]);
    assert_eq!(of(Change::Added), ["replicas: 5", &format!("value: {MASK} (after)")]);
    assert!(difference(&before, &live("43", 3)).iter().all(|it| it.change != Change::Added));
}

#[test]
fn what_another_keeps_is_named() {
    let live = live("41", 3);
    let text = text(&live).unwrap().replace("    team: till\n", "");
    let typed = manifest(&text, &live).unwrap();
    assert_eq!(stays(&live, &typed, &live), ["metadata.labels.team"]);
    let mut then = live.clone();
    then["metadata"]["labels"].as_object_mut().unwrap().remove("team");
    assert!(stays(&live, &typed, &then).is_empty());
}
