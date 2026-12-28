use super::*;

/// Every list there is, empty, but for what is said of one afterwards.
fn empty(world: &World) {
    world.says("/api", json!({"items": []}));
}

fn web(ready: bool) -> Value {
    json!({"kind": "Pod", "apiVersion": "v1",
        "metadata": {"name": "web-1", "namespace": "shop", "uid": "p-1",
            "labels": {"app": "web"}, "creationTimestamp": "2026-09-21T14:03:20Z"},
        "spec": {"containers": [{"name": "app", "image": "acme/web:latest"}],
            "volumes": [{"name": "v", "secret": {"secretName": "tls"}}]},
        "status": {"phase": if ready { "Running" } else { "Pending" }}})
}

/// A world whose lists are empty: what is served is asked before, for `/api` begins it all.
fn world() -> World {
    let world = World::new();
    world.says("/api/v1/namespaces/shop/pods", rows::table(&["Name"], &[]));
    world.call("k8s_get", json!({"kind": "pods"}));
    empty(&world);
    world
}

#[test]
fn the_checks_say_what_they_found_and_what_they_looked_at() {
    let world = world();
    world.says("/api/v1/namespaces/shop/pods", json!({"items": [web(false)]}));
    let said = world.call("k8s_health", json!({}));
    assert!(said.contains("(1 object checked)."), "{said}");
    assert!(said.contains(" pod/web-1 in shop: "), "{said}");
    assert!(said.contains("\nPassed, over lists read whole: "), "{said}");
    assert!(said.contains("\nNot checked (a list not served, refused or cut short): "), "{said}");
    let why = world.fails("k8s_health", json!({"check": "nope"}));
    assert!(why.starts_with("“check” is a code: "), "{why}");
    for path in world.asked() {
        assert!(!path.contains("/secrets") && !path.contains("/configmaps"), "{path}");
    }
}

#[test]
fn a_tree_is_read_once_and_followed_by_nobody() {
    let world = world();
    world.says("/api/v1/namespaces/shop/pods/web-1", web(true));
    let said = world.call("k8s_tree", json!({"kind": "pod", "name": "web-1"}));
    assert!(said.contains("\nThe tree of pod/web-1: "), "{said}");
    assert!(said.contains("\n- pod/web-1"), "{said}");
    assert!(said.contains("secret/tls (uses: "), "{said}");
    let asked = world.fake.requests();
    assert!(!asked.iter().any(|it| it.path.contains("watch=1")), "{asked:?}");
    // Of Secrets there are names, and never one by itself.
    let secrets = asked.iter().filter(|it| it.path.contains("/secrets"));
    for asked in secrets {
        assert!(asked.headers["accept"].contains("as=Table"), "{asked:?}");
        assert!(asked.path.ends_with("&includeObject=None"), "{asked:?}");
    }
    let why = world.fails("k8s_tree", json!({"kind": "secret", "name": "tls"}));
    assert!(why.starts_with("k8s_tree is a pod's"), "{why}");
}

fn record(release: &str, revision: u32, status: &str) -> Value {
    json!({"metadata": {"name": format!("sh.helm.release.v1.{release}.v{revision}"),
        "namespace": "shop", "creationTimestamp": "2026-09-21T14:03:20Z",
        "labels": {"owner": "helm", "name": release, "version": revision.to_string(),
            "status": status}}})
}

#[test]
fn releases_are_listed_by_their_labels_the_failing_first() {
    let world = World::new();
    let items =
        [record("api", 1, "deployed"), record("web", 1, "superseded"), record("web", 2, "failed")];
    world.says("/api/v1/namespaces/shop/secrets", json!({"items": items}));
    world.says("/api/v1/namespaces/shop/configmaps", json!({"items": []}));
    let said = world.call("k8s_helm", json!({}));
    assert!(said.contains("\n2 Helm releases, failing first:\n- web in shop: revision 2, failed"));
    assert!(said.contains("\n- api in shop: revision 1, deployed"), "{said}");
    for asked in world.fake.requests().iter().filter(|it| it.path.contains("owner%3Dhelm")) {
        assert!(asked.headers["accept"].contains("PartialObjectMetadata"), "{asked:?}");
    }
    let said = world.call("k8s_helm", json!({"release": "nope"}));
    assert!(said.ends_with("No release “nope” listed here."), "{said}");
}

/// It is a Secret, with all that the release was installed with.
#[test]
fn no_release_is_opened_whatever_is_asked() {
    for context in ["dev", "prod"] {
        let world = World::new();
        let items =
            json!({"items": [record("web", 1, "superseded"), record("web", 2, "deployed")]});
        world.says("/api/v1/namespaces/shop/secrets", items);
        world.says("/api/v1/namespaces/shop/configmaps", json!({"items": []}));
        let ask = json!({"release": "web", "context": context, "namespace": "shop",
            "revision": 1, "computed": true});
        let said = world.call("k8s_helm", ask);
        assert!(said.contains("Release web in shop: revision 2, deployed."), "{said}");
        assert!(said.contains("What it was installed with isn't read"), "{said}");
        assert!(said.contains("\n- v2 deployed") && said.contains("\n- v1 superseded"), "{said}");
        for asked in world.fake.requests().iter().filter(|it| it.path.contains("/secrets")) {
            assert!(asked.headers["accept"].contains("PartialObjectMetadata"), "{asked:?}");
            assert!(!asked.path.contains("sh.helm"), "{asked:?}");
        }
    }
}
