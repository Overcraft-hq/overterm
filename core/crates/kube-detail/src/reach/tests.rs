use serde_json::json;

use super::*;

fn policy(name: &str, spec: Value) -> Value {
    json!({ "metadata": { "name": name, "namespace": "shop" }, "spec": spec })
}

fn pod(name: &str, app: &str, ip: &str) -> Value {
    json!({ "metadata": { "name": name, "namespace": "shop", "labels": { "app": app } },
        "status": { "podIP": ip } })
}

fn read(policies: &[Value], pods: &[Value], labels: Option<Value>) -> Reads {
    let list = |items: &[Value]| json!({ "items": items }).to_string();
    let mut reads = Reads::default();
    reads.came(List::Policies, Ok(list(policies).as_bytes()));
    reads.came(List::Pods, Ok(list(pods).as_bytes()));
    if let Some(labels) = labels {
        let of = json!({ "metadata": { "name": "shop", "labels": labels } }).to_string();
        reads.came(List::Namespace, Ok(of.as_bytes()));
    }
    reads
}

/// All that is said of the pod `cart`.
fn said(policies: &[Value], labels: Option<Value>) -> String {
    let pods = [
        pod("cart", "cart", "10.0.0.1"),
        pod("till", "till", "10.0.0.2"),
        pod("desk", "desk", "10.1.0.3"),
    ];
    read(policies, &pods, labels).reach(&pods[0], false).unwrap().said()
}

#[test]
fn a_pod_that_no_policy_selects_is_open() {
    let other = policy("other", json!({ "podSelector": { "matchLabels": { "app": "till" } } }));
    let said = said(&[other], None);
    assert!(said.starts_with(SCOPE));
    assert!(said.contains("for ingress: any pod or address may reach it."), "{said}");
    assert!(said.contains("for egress: it may reach any pod or address."), "{said}");
}

#[test]
fn a_policy_without_a_rule_closes_it() {
    let said = said(&[policy("deny", json!({ "podSelector": {} }))], None);
    let nothing = "Isolated for ingress by deny, and no policy allows any: nothing may reach it.";
    assert!(said.contains(nothing), "{said}");
    assert!(said.contains("Pods here that no policy allows: till, desk"), "{said}");
    assert!(said.contains("No NetworkPolicy selects it for egress"), "{said}");
    let both = json!({ "podSelector": {}, "policyTypes": ["Ingress", "Egress"] });
    let said = self::said(&[policy("deny", both)], None);
    assert!(said.contains("it may reach nothing (DNS included)"), "{said}");
}

#[test]
fn each_that_allows_is_named() {
    let of = |from: Value, port: Value| {
        json!({ "podSelector": { "matchLabels": { "app": "cart" } },
            "ingress": [{ "from": [from], "ports": [port] }] })
    };
    let till = json!({ "podSelector": { "matchExpressions": [
        { "key": "app", "operator": "In", "values": ["till", "mail"] }] } });
    let block = json!({ "ipBlock": { "cidr": "10.0.0.0/8", "except": ["10.1.0.0/16"] } });
    let said = said(
        &[
            policy("by-name", of(till, json!({ "port": 80 }))),
            policy("by-address", of(block, json!({ "protocol": "UDP", "port": 53 }))),
        ],
        None,
    );
    assert!(said.contains("Isolated for ingress by by-address, by-name; allowed only:"), "{said}");
    assert!(said.contains("by-name allows from pods app in (mail,till) in shop on TCP 80"));
    // One that allows only UDP allows something all the same.
    let may = "Pods here that may reach it: till (by-name: TCP 80; by-address: UDP 53)";
    assert!(said.contains(may), "{said}");
    assert!(said.contains("Pods here that no policy allows: desk"), "{said}");
}

#[test]
fn a_namespace_that_wasnt_read_is_undecided() {
    let rule = json!({ "podSelector": {}, "ingress": [{ "from": [{
        "namespaceSelector": { "matchLabels": { "team": "shop" } },
        "podSelector": { "matchLabels": { "app": "till" } } }] }] });
    let of = |labels| said(&[policy("team", rule.clone())], labels);
    let unread = of(None);
    assert!(unread.contains("Undecided: till"), "{unread}");
    assert!(unread.contains("Namespace shop couldn't be read"), "{unread}");
    assert!(of(Some(json!({ "team": "shop" }))).contains("may reach it: till (team: every port)"));
    assert!(of(Some(json!({ "team": "mail" }))).contains("no policy allows: till, desk"));
}

#[test]
fn what_cant_be_read_allows_nothing() {
    let odd = [
        json!({ "podSelector": { "matchExpressions": [{ "key": "app", "operator": "Gt" }] } }),
        json!({ "podSelector": { "matchLabels": { "app": 7 } } }),
        json!({ "ipBlock": { "cidr": "10.0.0.0/99" } }),
        json!({ "ipBlock": {} }),
        json!(null),
        json!("till"),
    ];
    let said =
        said(&[policy("odd", json!({ "podSelector": {}, "ingress": [{ "from": odd }] }))], None);
    assert!(said.contains("Pods here that no policy allows: till, desk"), "{said}");
    let mut reads = Reads::default();
    let cart = pod("cart", "cart", "x");
    assert!(reads.reach(&cart, false).is_err());
    reads.came(List::Policies, Ok(b"{}"));
    assert!(reads.reach(&cart, false).unwrap_err().ends_with("the answer is no list"));
    reads.came(List::Policies, Err("forbidden"));
    assert!(reads.reach(&cart, false).unwrap_err().contains("in shop: forbidden"));
}

#[test]
fn a_service_answers_by_its_pods() {
    let pods = [pod("cart-1", "cart", "10.0.0.1"), pod("cart-2", "cart", "10.0.0.2")];
    let reads = read(&[], &pods, None);
    let of = |spec| {
        let service = json!({ "metadata": { "name": "cart", "namespace": "shop" }, "spec": spec });
        reads.reach(&service, true).unwrap().said()
    };
    let said = of(json!({ "selector": { "app": "cart" } }));
    assert!(said.contains("Service shop/cart selects 2 pods;"), "{said}");
    assert_eq!(said.matches("Ingress to").count(), 1, "both have the same labels: {said}");
    assert!(said.ends_with("No NetworkPolicy in this namespace."), "{said}");
    assert!(of(json!({})).contains("has no selector"));
    assert!(of(json!({ "selector": { "app": "x" } })).contains("selects no listed pod (app=x)"));
}

#[test]
fn addresses_are_held_to_their_block() {
    let is = |ip: &str, block| is_within(ip.parse().unwrap(), block);
    assert!(is("10.2.3.4", "10.0.0.0/8") && !is("11.2.3.4", "10.0.0.0/8"));
    assert!(is("1.2.3.4", "0.0.0.0/0") && is("1.2.3.4", "1.2.3.4/32"));
    assert!(is("fd00::1", "fd00::/8") && !is("fe00::1", "fd00::/8") && is("::1", "::/0"));
    assert!(!is("::1", "0.0.0.0/0") && !is("1.2.3.4", "1.2.3.4/33") && !is("1.2.3.4", "1.2.3.4"));
}
