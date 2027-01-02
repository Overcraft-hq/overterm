//! What changed in a namespace, beside the list of them.

use overterm_kube_detail::changes::Window;
use overterm_kube_detail::object::Link;
use overterm_kube_detail::tab::Tab;
use overterm_kube_fake::Reply;
use serde_json::json;

use super::metrics::stamp;
use super::*;

pub fn changes(fake: &Fake) -> Link {
    let ago = |minutes: i64| stamp(clusters::wall() / 1_000 - minutes * 60);
    let set = |number: i64, minutes| {
        let image = format!("git.acme.example/cart:1.{number}");
        json!({ "metadata": { "name": format!("cart-{number}"), "creationTimestamp": ago(minutes),
                "ownerReferences": [{ "kind": "Deployment", "name": "cart", "controller": true }],
                "annotations": { "deployment.kubernetes.io/revision": number.to_string() } },
            "spec": { "template": { "spec": { "containers": [{ "name": "app", "image": image }] } } } })
    };
    let ended = json!({ "reason": "OOMKilled", "exitCode": 137, "finishedAt": ago(8) });
    let pod = json!({ "metadata": { "name": "cart-7f9" }, "status": { "containerStatuses": [
        { "name": "app", "restartCount": 2, "lastState": { "terminated": ended } }] } });
    let event = |uid: &str, kind: &str, version: &str, name: &str, reason: &str, is_wrong| {
        json!({ "metadata": { "uid": uid }, "type": if is_wrong { "Warning" } else { "Normal" },
            "reason": reason, "message": "Readiness probe failed: statuscode 503", "count": 4,
            "lastTimestamp": ago(if is_wrong { 4 } else { 5 }),
            "involvedObject": { "apiVersion": version, "kind": kind, "name": name } })
    };
    let flux = "kustomize.toolkit.fluxcd.io/v1";
    let events = [
        event("1", "Pod", "v1", "cart-7f9", "Unhealthy", true),
        event("2", "Kustomization", flux, "apps", "ReconciliationSucceeded", false),
    ];
    let record = |revision: &str, status: &str, minutes| {
        json!({ "metadata": { "name": format!("sh.helm.release.v1.till.v{revision}"),
            "namespace": "shop", "labels": { "status": status },
            "creationTimestamp": ago(minutes) } })
    };
    let (apps, core) = ("/apis/apps/v1/namespaces/shop", "/api/v1/namespaces/shop");
    // The last that is said of a path counts, and this is where the others begin.
    let shop = json!({ "kind": "Namespace", "metadata": { "name": "shop" } });
    fake.says("/api/v1/namespaces/shop", Some(Reply::json(200, shop.to_string())));
    for (path, items) in [
        (format!("{apps}/replicasets?limit"), json!([set(3, 300), set(4, 12)])),
        (format!("{apps}/controllerrevisions"), json!([])),
        (format!("{core}/pods?limit=500"), json!([pod])),
        (format!("{core}/events"), json!(events)),
        (
            format!("{core}/secrets"),
            json!([record("1", "superseded", 90), record("2", "failed", 30)]),
        ),
    ] {
        fake.says(&path, Some(Reply::json(200, json!({ "items": items }).to_string())));
    }
    Link::new("v1", "Namespace", None, "shop")
}

#[gpui::test]
fn a_namespaces_changes_lead_to_what_changed(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let shop = changes(&stage.fake);
    stage.update(|it, _, cx| {
        it.tab = Tab::History;
        it.follow_link(&shop, cx);
    });
    let count = |it: &mut Stage| {
        it.update(|it, _, _| {
            let opened = it.opened_detail().unwrap();
            opened.kept.read(|it| {
                let (changes, read) = it.changes()?;
                Some(changes.within(opened.window, *read).0.len())
            })
        })
    };
    stage.until("they are read", |it| count(it).is_some());
    assert_eq!(count(&mut stage), Some(5));
    stage.update(|it, _, cx| it.look_back(Window::Day, cx));
    assert_eq!(count(&mut stage), Some(7));
    assert_eq!(stage.asked("/replicasets?"), 1, "it was all read at once");
    let secrets: Vec<_> =
        stage.all_asked().into_iter().filter(|it| it.contains("/secrets")).collect();
    assert!(secrets.iter().all(|it| it.contains("owner%3Dhelm")), "{secrets:?}");
    // Not before the namespace itself is read, which may come after its changes.
    stage.until("they are drawn", |it| it.cx.debug_bounds("change 0").is_some());
    stage.press("change 0");
    let name = stage.update(|it, _, _| it.opened_detail().map(|it| it.place.name.clone()));
    assert_eq!(name.as_deref(), Some("cart-7f9"));
}
