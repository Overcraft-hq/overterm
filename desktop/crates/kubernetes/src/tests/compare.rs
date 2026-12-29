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

/// A list of rows as a server gives them.
fn rows(columns: &[&str], rows: &[&[&str]]) -> Reply {
    let columns = columns.iter().map(|it| json!({ "name": it, "type": "string", "priority": 0 }));
    let columns: Vec<_> = columns.collect();
    let rows: Vec<_> = rows.iter().map(|it| json!({ "cells": it, "object": null })).collect();
    let table = json!({ "kind": "Table", "apiVersion": "meta.k8s.io/v1", "metadata": {},
        "columnDefinitions": columns, "rows": rows });
    Reply::json(200, table.to_string())
}

#[gpui::test]
fn all_of_a_namespace_against_another_one(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    carts(&stage.fake);
    let of = |name: &str, image: &str| json!({ "metadata": { "name": name }, "spec": { "template": { "image": image } } });
    for (namespace, items) in [
        ("shop", json!([of("cart", "a:1"), of("web", "w:1"), of("mine", "m")])),
        ("payments", json!([of("cart", "a:2"), of("web", "w:1")])),
    ] {
        let list = json!({ "metadata": {}, "items": items }).to_string();
        let path = format!("/apis/apps/v1/namespaces/{namespace}/deployments?limit");
        stage.fake.says(&path, Some(Reply::json(200, list)));
        for kind in ["secrets", "configmaps"] {
            let path = format!("/api/v1/namespaces/{namespace}/{kind}?limit");
            let keys = if namespace == "shop" { "2" } else { "3" };
            let all = rows(&["Name", "Data"], &[&["db", keys], &["tls", "1"]]);
            stage.fake.says(&path, Some(all));
        }
    }
    let path = "/apis/apps/v1/namespaces/payments/daemonsets";
    stage.fake.says(path, Some(Reply::json(403, "{}")));
    let of = |it: &mut Stage| {
        it.update(|it, _, _| {
            let Some(Over::Namespaces(it)) = &it.over else { return None };
            let row = |(at, item): (usize, &overterm_kube_detail::namespaces::Item)| {
                let kind = it.parts[at].compares.title;
                format!("{kind} {} {}", item.name, item.stands.said())
            };
            let rows: Vec<_> = it.shown().into_iter().map(row).collect();
            (!it.is_reading).then(|| (it.title(), rows))
        })
    };
    stage.update(|it, _, cx| it.show_kind("namespaces", cx));
    stage.until("its namespaces", |it| it.names().contains(&"shop".to_owned()));
    let at = stage.names().iter().position(|it| it == "shop").unwrap();
    (0..=at).for_each(|_| stage.keys("down"));
    stage.types("C");
    stage.types("payments");
    stage.keys("enter");
    stage.until("both were read", |it| of(it).is_some());
    let (title, lines) = of(&mut stage).unwrap();
    assert_eq!(title, "fake-dev/shop ↔ fake-dev/payments");
    let wanted = [
        "Deployments cart differs",
        "Deployments mine only here",
        "ConfigMaps db differs",
        "Secrets db differs",
    ];
    assert_eq!(lines, wanted);
    let notes = stage.update(|it, _, _| {
        let Some(Over::Namespaces(it)) = &it.over else { return Vec::new() };
        it.parts.iter().flat_map(|it| it.notes.clone()).collect::<Vec<_>>()
    });
    assert!(notes.iter().any(|it| it.starts_with("fake-dev/payments: ")), "{notes:?}");
    // Neither was asked for by itself, nor with anything of what it holds.
    let asked = stage.fake.asked();
    let held = asked.iter().filter(|it| it.contains("/secrets") || it.contains("/configmaps"));
    assert!(held.clone().count() == 4 && held.clone().all(|it| it.contains("includeObject=None")));

    stage.keys("s");
    assert_eq!(of(&mut stage).unwrap().1.len(), 7);
    stage.keys("s");
    // One of them line by line, and back.
    stage.keys("enter");
    stage.until("line by line", |it| it.update(|it, _, _| compared(it)).is_some());
    let (title, _) = stage.update(|it, _, _| compared(it)).unwrap();
    assert_eq!(title, "deployment/cart: shop ↔ payments");
    stage.keys("x");
    assert_eq!(of(&mut stage).unwrap().1, wanted);
    for _ in 0..3 {
        stage.keys("down");
    }
    stage.keys("enter");
    assert!(of(&mut stage).is_some(), "a Secret isn't opened");
    stage.keys("escape");
    assert!(stage.update(|it, _, _| it.over.is_none()));

    // Production is asked about first.
    stage.types("C");
    stage.types("prod");
    stage.keys("enter");
    let question = stage.question_of().unwrap();
    assert_eq!(question.scope.as_deref(), Some("fake-prod/shop"));
    let before = stage.fake.asked().len();
    assert!(stage.update(|it, _, _| it.over.is_none()));
    stage.keys("enter");
    stage.until("they were read", |it| of(it).is_some());
    assert!(stage.fake.asked().len() > before);
    assert_eq!(of(&mut stage).unwrap().1, [""; 0], "the made-up server is that of both");
}

#[gpui::test]
fn which_version_runs_in_the_pinned_contexts(cx: &mut TestAppContext) {
    use crate::detail::versions::State;
    use overterm_kube_detail::tab::Tab;

    let mut stage = Stage::shown(cx);
    carts(&stage.fake);
    let pinned = ["fake-dev", "fake-prod", "kind-shop", "gone"].map(ToOwned::to_owned).into();
    let options = Options { pinned, ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(options, cx));
    let path = "/apis/apps/v1/namespaces/shop/deployments/cart";
    stage.update(|it, _, cx| it.show_kind("deployments.apps", cx));
    stage.until("its deployments", |it| it.names() == ["cart"]);
    stage.keys("down");
    stage.update(|it, _, cx| it.open_tab(Tab::Overview, cx));
    let of = |stage: &mut Stage| {
        stage.update(|it, _, _| {
            let cells = &it.opened_detail().unwrap().versions.cells;
            cells.iter().map(|it| format!("{} {}", it.context, it.said())).collect::<Vec<_>>()
        })
    };
    let wanted = ["fake-prod is production, read when it is pressed", "kind-shop cart:1.4.0"];
    stage.until("the one that isn't production", |it| of(it) == wanted);
    // Nothing is asked again while it shows, nor when it shows again.
    let count = |stage: &Stage| stage.fake.asked().iter().filter(|it| it.contains(path)).count();
    let before = count(&stage);
    stage.update(|it, _, cx| it.show_tab(Tab::Events, cx));
    stage.update(|it, _, cx| it.show_tab(Tab::Overview, cx));
    stage.cx.run_until_parked();
    assert_eq!(count(&stage), before);

    let older = json!({ "apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": { "name": "cart", "namespace": "shop" },
        "spec": { "template": { "spec": { "containers": [{ "image": "acme/cart:1.3.9" }] } } } });
    stage.fake.says(path, Some(Reply::json(200, older.to_string())));
    let down = |stage: &mut Stage, to: &'static str| {
        stage.cx.run_until_parked();
        let at = stage.cx.debug_bounds(to).unwrap().top();
        stage.update(|it, _, cx| {
            let scroll = &it.opened_detail().unwrap().scroll;
            let had = scroll.offset();
            scroll.set_offset(gpui::point(had.x, had.y + scroll.bounds().top() - at));
            cx.notify();
        });
        stage.cx.run_until_parked();
    };
    down(&mut stage, "version in fake-prod");
    stage.press("version in fake-prod");
    stage.until("it was read", |it| of(it)[0] == "fake-prod cart:1.3.9");
    let is_read = |it: &crate::detail::versions::Cell| matches!(it.state, State::Runs(_));
    stage.update(|it, _, _| {
        assert!(it.opened_detail().unwrap().versions.cells.iter().all(is_read));
    });
    // Pressed again it is gone to.
    down(&mut stage, "version in kind-shop");
    stage.press("version in kind-shop");
    stage.until("it is there", |it| {
        it.update(|it, _, _| {
            let is_there = it.looks.as_ref().is_some_and(|it| it.context.name == "kind-shop");
            is_there && it.opened_detail().is_some_and(|it| it.place.name == "cart")
        })
    });
}
