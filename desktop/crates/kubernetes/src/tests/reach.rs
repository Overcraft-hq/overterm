//! Who may reach a pod.

use overterm_kube_detail::object::Link;
use overterm_kube_detail::tab::Tab;
use overterm_kube_fake::Reply;
use serde_json::json;

use super::*;

pub fn closed(fake: &Fake) -> Link {
    let core = "/api/v1/namespaces/shop";
    let pod = |name: &str, app: &str, ip: &str| {
        json!({ "kind": "Pod", "metadata": { "name": name, "namespace": "shop",
            "labels": { "app": app } }, "status": { "podIP": ip } })
    };
    let policies = [
        json!({ "metadata": { "name": "deny-all" }, "spec": { "podSelector": {},
            "policyTypes": ["Ingress", "Egress"] } }),
        json!({ "metadata": { "name": "to-the-cart" }, "spec": {
            "podSelector": { "matchLabels": { "app": "cart" } },
            "ingress": [{ "from": [{ "podSelector": { "matchLabels": { "app": "till" } } }],
                "ports": [{ "port": 8080 }] }] } }),
    ];
    let cart = pod("cart-7f9", "cart", "10.0.0.1");
    let pods = [cart.clone(), pod("till-1", "till", "10.0.0.2"), pod("desk-2", "desk", "10.0.0.3")];
    let shop = json!({ "kind": "Namespace", "metadata": { "name": "shop" } });
    // The last that is said of a path counts, and this is where the others begin.
    fake.says(core, Some(Reply::json(200, shop.to_string())));
    fake.says(&format!("{core}/pods/cart-7f9"), Some(Reply::json(200, cart.to_string())));
    for (path, items) in [
        (format!("{core}/pods?limit=500"), json!(pods)),
        ("/apis/networking.k8s.io/v1/namespaces/shop/networkpolicies".into(), json!(policies)),
    ] {
        fake.says(&path, Some(Reply::json(200, json!({ "items": items }).to_string())));
    }
    Link::new("v1", "Pod", Some("shop"), "cart-7f9")
}

#[gpui::test]
fn who_may_reach_a_pod_is_said_with_what_isnt_known(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let cart = closed(&stage.fake);
    stage.update(|it, _, cx| {
        it.tab = Tab::Network;
        it.follow_link(&cart, cx);
    });
    let said = |it: &mut Stage| {
        it.update(|it, _, _| {
            let opened = it.opened_detail()?;
            opened.kept.read(|it| Some(it.reach()?.unwrap().said()))
        })
    };
    stage.until("it is known", |it| said(it).is_some());
    let said = said(&mut stage).unwrap();
    assert!(said.starts_with("Only standard NetworkPolicies"), "{said}");
    assert!(said.contains("may reach it: till-1 (to-the-cart: TCP 8080)"), "{said}");
    stage.until("it is drawn", |it| it.cx.debug_bounds("reach").is_some());
}
