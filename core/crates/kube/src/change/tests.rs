use overterm_kube_rows::kind::Kind;

use super::*;
use crate::ways::tests::contexts;

fn place(group: &str, resource: &str, title: &str, namespace: Option<&str>, name: &str) -> Place {
    let kind = Kind {
        group: group.into(),
        version: "v1".into(),
        resource: resource.into(),
        namespaced: namespace.is_some(),
    };
    Place::new(kind, title, namespace, name)
}

fn cart() -> Place {
    place("apps", "deployments", "Deployment", Some("shop"), "cart")
}

fn asked(change: Change) -> Asked {
    let text = "contexts: [{name: shop, context: {cluster: shop, user: nobody}}]\n";
    let context = contexts(text).get("shop").unwrap().clone();
    let object = Object { uid: "u-1".into(), generation: Some(3), ..Object::default() };
    Asked { context, since: None, place: cart(), change, object, note: None }
}

#[test]
fn a_moment_is_said_as_the_server_reads_it() {
    for text in [
        "1970-01-01T00:00:00Z",
        "1999-12-31T23:59:59Z",
        "2000-02-29T12:00:00Z",
        "2026-12-28T04:24:10Z",
        "2100-03-01T00:00:00Z",
    ] {
        let at = overterm_kube_rows::time::parse(text).unwrap();
        assert_eq!(stamp(at), text);
        assert_eq!(stamp(at + 999), text);
    }
}

#[test]
fn a_restart_is_what_kubectl_makes_of_it_with_the_uid() {
    let request = asked(Change::Restart).request(1_790_000_000_000);
    assert_eq!(request.method, Method::PATCH);
    assert_eq!(request.path, "/apis/apps/v1/namespaces/shop/deployments/cart");
    assert_eq!(request.query, "fieldManager=overterm");
    assert_eq!(request.content_type, "application/strategic-merge-patch+json");
    let body: Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(
        body,
        json!({
            "metadata": { "uid": "u-1" },
            "spec": { "template": { "metadata": { "annotations": {
                "kubectl.kubernetes.io/restartedAt": "2026-09-21T14:13:20Z",
            } } } },
        })
    );
}

#[test]
fn a_review_says_who_may_not_do_what_where() {
    let access = Act::Restart.access(&cart());
    let request = access.review(&cart());
    let body: Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!((request.method, &*request.path), (Method::POST, REVIEWS));
    assert_eq!(
        body["spec"]["resourceAttributes"],
        json!({
            "verb": "patch", "group": "apps", "version": "v1", "resource": "deployments",
            "namespace": "shop", "name": "cart",
        })
    );
    assert_eq!(
        access.refused(&cart(), Some("no such role")),
        "The cluster's access review says you may not patch deployments.apps in shop: no such role"
    );
    let node = place("", "nodes", "Node", None, "one");
    let access = Access { verb: "patch", ..Act::Restart.access(&node) };
    assert_eq!(
        access.refused(&node, None),
        "The cluster's access review says you may not patch nodes cluster-wide."
    );
}

#[test]
fn only_a_no_is_a_no() {
    let read = |status: Value| May::read(json!({ "status": status }).to_string().as_bytes());
    assert_eq!(read(json!({ "allowed": true })), May::Yes);
    assert_eq!(read(json!({ "allowed": false })), May::No(None));
    let why =
        json!({ "allowed": false, "denied": true, "reason": "ask acme", "evaluationError": "x" });
    assert_eq!(read(why), May::No(Some("ask acme".into())));
    let half = json!({ "allowed": false, "evaluationError": "no such role" });
    assert_eq!(read(half), May::Unsaid("no such role".into()));
    for nothing in [&b"{}"[..], b"", b"[1]", b"{\"status\": 3}", b"{\"status\": {\"allowed\": 1}}"]
    {
        assert!(matches!(May::read(nothing), May::Unsaid(_)), "{nothing:?}");
    }
}

#[test]
fn an_object_that_isnt_the_one_asked_for_is_none() {
    let read = |metadata: Value| {
        Object::read(json!({ "metadata": metadata }).to_string().as_bytes(), &cart())
    };
    let whole = json!({
        "name": "cart", "namespace": "shop", "uid": "u-1", "generation": 3,
        "annotations": {
            "argocd.argoproj.io/tracking-id": "shop:apps/Deployment:shop/cart",
            "kubectl.kubernetes.io/last-applied-configuration": "hunter22",
        },
    });
    let object = read(whole).unwrap();
    assert_eq!((&*object.uid, object.generation, object.is_going), ("u-1", Some(3), false));
    assert!(object.marked.is_argos());
    assert!(!format!("{object:?}").contains("hunter22"));
    let going = json!({
        "name": "cart", "namespace": "shop", "uid": "u-1", "deletionTimestamp": "2026-12-28T04:24:10Z",
    });
    assert!(read(going).unwrap().is_going);
    for other in [
        json!({ "name": "cart", "namespace": "shop" }),
        json!({ "name": "cart", "namespace": "shop", "uid": "" }),
        json!({ "name": "till", "namespace": "shop", "uid": "u-1" }),
        json!({ "name": "cart", "namespace": "payments", "uid": "u-1" }),
        json!({ "name": "cart", "uid": "u-1" }),
        json!([]),
    ] {
        assert_eq!(read(other.clone()), None, "{other}");
    }
    assert_eq!(Object::read(b"", &cart()), None);
}

#[test]
fn a_refusal_says_whether_anything_was_done() {
    let asked = asked(Change::Restart);
    let says = |code: u16, body: Value| {
        asked.refused(&Status::of_answer(code, None, body.to_string().as_bytes()))
    };
    let replaced = json!({
        "kind": "Status", "message": "metadata.uid: Invalid value", "reason": "Invalid",
        "details": { "causes": [{ "field": "metadata.uid", "message": "is immutable" }] },
    });
    assert!(says(422, replaced).contains("was replaced meanwhile by another of its name"));
    let changed = json!({ "kind": "Status", "message": "the object has been modified" });
    assert!(says(409, changed).contains("changed meanwhile, and nothing was done"));
    let no = json!({ "kind": "Status", "message": "with password=hunter22 forbidden" });
    let no = says(403, no);
    assert!(no.starts_with("shop refused it — you may not restart deployment shop/cart: "), "{no}");
    assert!(!no.contains("hunter22"), "{no}");
    assert!(says(404, json!({})).ends_with("isn't there any more: nothing to restart."));
}

#[test]
fn what_nobody_answered_is_never_said_to_be_done_or_not() {
    let asked = asked(Change::Restart);
    let now = |uid: &str, generation| Object {
        uid: uid.into(),
        generation: Some(generation),
        ..Object::default()
    };
    let say = |now: Result<Option<&Object>, &str>| asked.unknown("the connection broke", now);
    for (is, says) in [
        (Err("nobody is there."), "It couldn't be read again: nobody is there."),
        (Ok(None), "It isn't there any more."),
        (Ok(Some(&now("u-2", 1))), "Another object has its name by now."),
        (Ok(Some(&now("u-1", 3))), "So far it is as it was."),
        (Ok(Some(&now("u-1", 4))), "It was changed since the question, by this or by another."),
    ] {
        let whole = say(is);
        assert_eq!(
            whole,
            format!(
                "It isn't known whether deployment shop/cart was restarted (the connection \
                 broke). {says} It isn't sent again."
            )
        );
    }
}

#[test]
fn a_delete_names_the_object_by_its_uid() {
    let asked = asked(Change::Delete);
    let request = asked.request(0);
    assert_eq!((request.method, request.query), (Method::DELETE, ""));
    let body: Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(
        body,
        json!({
            "apiVersion": "v1", "kind": "DeleteOptions", "propagationPolicy": "Background",
            "preconditions": { "uid": "u-1" },
        })
    );
}

#[test]
fn what_takes_others_with_it_isnt_deleted() {
    let of = |group: &str, resource: &str| {
        takes_others(&place(group, resource, "", Some("shop"), "x").kind)
    };
    assert!(of("", "namespaces") && of("argoproj.io", "applications"));
    assert!(of("argoproj.io", "applicationsets") && of("helm.toolkit.fluxcd.io", "helmreleases"));
    assert!(of("kustomize.toolkit.fluxcd.io", "kustomizations"));
    assert!(of("apiextensions.k8s.io", "customresourcedefinitions"));
    assert!(!of("", "pods") && !of("acme.example", "namespaces") && !of("argoproj.io", "rollouts"));
}
