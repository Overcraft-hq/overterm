//! The same object at two places.

use overterm_kube_fake::Reply;
use serde_json::json;

use super::*;

/// The cart runs an older version in `payments`, by itself.
pub fn carts(fake: &Fake) {
    let cart = |namespace: &str, version: &str, replicas: u32| {
        json!({ "apiVersion": "apps/v1", "kind": "Deployment",
            "metadata": { "name": "cart", "namespace": namespace, "uid": namespace,
                "labels": { "app": "cart", "team": "shop" } },
            "spec": { "replicas": replicas, "selector": { "matchLabels": { "app": "cart" } },
                "template": { "metadata": { "labels": { "app": "cart" } }, "spec": {
                    "containers": [{ "name": "cart", "image": format!("acme/cart:{version}"),
                        "env": [{ "name": "DB_PASSWORD", "value": format!("hunter22{version}") }],
                        "ports": [{ "containerPort": 8080 }] }] } } },
            "status": { "readyReplicas": replicas } })
    };
    for (namespace, version, replicas) in [("shop", "1.4.0", 3), ("payments", "1.3.2", 1)] {
        let path = format!("/apis/apps/v1/namespaces/{namespace}/deployments/cart");
        let object = cart(namespace, version, replicas).to_string();
        fake.says(&path, Some(Reply::json(200, object)));
    }
}

/// What is said of both, once they were read.
pub fn compared(page: &Page) -> Option<(String, Result<Vec<String>, String>)> {
    let Some(Over::Compared(it)) = &page.over else { return None };
    let lines = |it: &Rc<Vec<overterm_kube_detail::history::compare::Line>>| {
        it.iter().map(|it| it.text.trim().to_owned()).collect()
    };
    Some((it.title.clone(), it.came.clone()?.as_ref().map(lines).map_err(Clone::clone)))
}

#[gpui::test]
fn the_same_object_in_another_namespace_and_context(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    carts(&stage.fake);
    let of = |it: &mut Stage| it.update(|it, _, _| compared(it));
    stage.update(|it, _, cx| it.show_kind("deployments.apps", cx));
    stage.until("its deployments", |it| it.names() == ["cart"]);
    stage.types("C");
    assert!(stage.update(|it, _, _| it.over.is_none()), "nothing is chosen");
    stage.keys("down");
    stage.types("C");
    stage.types("payments");
    stage.keys("enter");
    stage.until("both were read", |it| of(it).is_some());
    let (title, lines) = of(&mut stage).unwrap();
    assert_eq!(title, "deployment/cart: shop ↔ payments");
    let lines = lines.unwrap();
    for line in ["replicas: 3", "replicas: 1", "- image: acme/cart:1.3.2"] {
        let is_there = lines.iter().any(|it| it.contains(line.trim_start_matches("- ")));
        assert!(is_there, "{line}: {lines:?}");
    }
    assert!(!lines.iter().any(|it| it.contains("hunter22") || it.contains("uid")), "{lines:?}");
    stage.until("drawn", |it| it.cx.debug_bounds("compared").is_some());
    stage.keys("x");
    assert_eq!(of(&mut stage), None, "any key closes it");

    // The made-up server is that of every context: there both are one.
    stage.types("C");
    stage.types("prod");
    stage.keys("enter");
    stage.until("both were read again", |it| of(it).is_some());
    let expected = ("deployment/cart: fake-dev/shop ↔ fake-prod/shop".to_owned(), Ok(Vec::new()));
    assert_eq!(of(&mut stage), Some(expected));
    assert_eq!(stage.doors.lock().unwrap().opened, ["fake-dev", "fake-prod"]);
    stage.keys("x");
    stage.types("C");
    stage.types("nowhere");
    stage.keys("enter");
    stage.until("and one that isn't there", |it| of(it).is_some());
    let said = of(&mut stage).unwrap().1.unwrap_err();
    assert_eq!(said, "fake-dev/nowhere has no deployment/cart.");
}
