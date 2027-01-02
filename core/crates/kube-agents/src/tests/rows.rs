use super::*;

/// A Table of pods and the like, with each row's namespace.
pub(super) fn table(columns: &[&str], rows: &[(&str, &[&str])]) -> Value {
    let row = |(namespace, cells): &(&str, &[&str])| {
        json!({"cells": cells, "object": {"kind": "PartialObjectMetadata",
            "apiVersion": "meta.k8s.io/v1",
            "metadata": {"name": cells[0], "namespace": namespace}}})
    };
    json!({"kind": "Table", "metadata": {"resourceVersion": "42"},
        "columnDefinitions": overterm_kube_fake::table::definitions(columns),
        "rows": rows.iter().map(row).collect::<Vec<_>>()})
}

#[test]
fn a_kinds_rows_are_the_servers_own() {
    let world = World::new();
    let pods = table(
        &["Name", "Ready", "Status"],
        &[("shop", &["web-1", "1/1", "Running"]), ("shop", &["db-1", "0/1", "Pending"])],
    );
    world.says("/api/v1/namespaces/shop/pods", pods);
    let said = world.call("k8s_get", json!({"kind": "po"}));
    let all = "Context dev, namespace shop.
NAME    READY   STATUS
web-1   1/1     Running
db-1    0/1     Pending";
    assert_eq!(said, all);
    let said = world.call("k8s_get", json!({"kind": "pods", "filter": "PENDING"}));
    assert!(!said.contains("web-1") && said.contains("db-1"), "{said}");
    let said = world
        .call("k8s_get", json!({"kind": "pods", "filter": "nothing", "label_selector": "app=web"}));
    assert!(said.ends_with("No pods matching app=web with “nothing”."), "{said}");
    let asked = world.asked();
    assert!(asked.last().unwrap().contains("labelSelector=app%3Dweb"), "{asked:?}");
}

#[test]
fn a_namespace_that_refuses_is_left_out_among_several() {
    let world = World::new();
    world.says("/api/v1/namespaces/a/pods", table(&["Name"], &[("a", &["one"])]));
    world.refuses("/api/v1/namespaces/b/pods", 403, "pods is forbidden");
    let said = world.call("k8s_get", json!({"kind": "pods", "namespace": "a, b"}));
    assert!(said.ends_with("NAMESPACE   NAME\na           one"), "{said}");
    let why = world.fails("k8s_get", json!({"kind": "pods", "namespace": "b"}));
    assert_eq!(why, "Not allowed: pods is forbidden");
}

/// A list across namespaces carries each one's metadata, and with it what was applied.
#[test]
fn secrets_are_listed_one_namespace_after_the_other() {
    let world = World::new();
    world.says("/api/v1/namespaces?", table(&["Name"], &[("", &["shop"]), ("", &["web"])]));
    let columns = ["Name", "Type", "Data"];
    let of = |namespace, name| table(&columns, &[(namespace, &[name, "Opaque", "2"])]);
    world.says("/api/v1/namespaces/shop/secrets", of("shop", "db"));
    world.says("/api/v1/namespaces/web/secrets", of("web", "tls"));
    let said = world.call("k8s_get", json!({"kind": "secrets", "namespace": "all"}));
    assert!(said.contains("shop        db     Opaque   2"), "{said}");
    assert!(said.contains("web         tls    Opaque   2"), "{said}");
    assert!(said.contains("A Secret's keys and values are never read for an agent"), "{said}");
    let asked = world.asked();
    assert!(!asked.iter().any(|it| it.starts_with("/api/v1/secrets")), "{asked:?}");
}

#[test]
fn what_looks_like_a_password_is_masked_before_the_filter_looks() {
    let world = World::new();
    let rows = table(&["Name", "Url"], &[("shop", &["web", "https://joe:hunter2@acme.dev/x"])]);
    world.says("/api/v1/namespaces/shop/pods", rows);
    let said = world.call("k8s_get", json!({"kind": "pods"}));
    assert!(said.contains("acme.dev") && !said.contains("hunter2"), "{said}");
    let said = world.call("k8s_get", json!({"kind": "pods", "filter": "hunter"}));
    assert!(said.contains("No pods with"), "{said}");
}

#[test]
fn an_answer_has_an_end() {
    assert_eq!(text::beginning("abcdef", 3), "abc\n… (3 more characters left out)");
    assert_eq!(text::end("abcdef", 2), "… (the first 4 characters left out)\nef");
    assert_eq!(text::short("a\n  b\n", 10), "a b");
    assert_eq!(text::short("a\nbcdef", 3), "a b …");
    assert_eq!(text::duration("10m"), Some(600));
    assert_eq!(text::duration("90"), Some(90));
    for wrong in ["", "0s", "-3m", "9999999999999999d", "é"] {
        assert_eq!(text::duration(wrong), None, "{wrong}");
    }
    assert_eq!(text::stamp(NOW), "2026-09-21T14:13:20Z");
}

const NUMBERS: &str = "/apis/metrics.k8s.io/v1beta1";

fn sample(name: &str, containers: &[(&str, &str, &str)]) -> Value {
    let one = |(name, cpu, memory): &(&str, &str, &str)| json!({"name": name, "usage": {"cpu": cpu, "memory": memory}});
    json!({"metadata": {"name": name, "namespace": "shop"},
        "timestamp": "2026-09-21T14:13:00Z", "window": "15s",
        "containers": containers.iter().map(one).collect::<Vec<_>>()})
}

#[test]
fn what_pods_use_is_said_as_kubectl_says_it() {
    let world = World::new();
    let items = json!([
        sample("web", &[("app", "100m", "64Mi"), ("proxy", "50m", "64Mi")]),
        sample("db", &[("db", "900m", "1Gi")]),
    ]);
    world.says(&format!("{NUMBERS}/namespaces/shop/pods"), json!({"items": items}));
    let said = world.call("k8s_top", json!({}));
    let all = "Context dev, namespace shop.
NAME   CPU(cores)   MEMORY(bytes)
db     900m         1024Mi
web    150m         128Mi
Sampled by metrics-server 20s ago over 15s.
Shares of request and limit need the pods' specs: name a pod, or turn Prometheus on for this \
               context (its kube-state-metrics has them).";
    assert_eq!(said, all);

    let container = |name: &str, cpu: &str| {
        json!({"name": name, "resources":
        {"requests": {"cpu": cpu, "memory": "128Mi"}}})
    };
    let pod = json!({"kind": "Pod", "apiVersion": "v1",
        "metadata": {"name": "web", "namespace": "shop"},
        "spec": {"containers": [container("app", "200m"), container("proxy", "100m")]}});
    world.says("/api/v1/namespaces/shop/pods/web", pod);
    let said = world.call("k8s_top", json!({"name": "web"}));
    let rows: Vec<Vec<_>> = said.lines().map(|it| it.split_whitespace().collect()).collect();
    assert_eq!(rows[2], ["web", "(pod)", "150m", "128Mi", "50%", "-", "50%", "-"], "{said}");
    assert_eq!(rows[3], ["web", "app", "100m", "64Mi", "50%", "-", "50%", "-"], "{said}");
}

#[test]
fn a_context_without_metrics_is_asked_for_none() {
    use overterm_kube::settings::Metrics;
    let off = ContextSettings { metrics: Some(Metrics::Nothing), ..Default::default() };
    let settings = [("dev".to_owned(), off)].into();
    let world = World::with(Given { selected: Some("dev"), settings, ..Given::default() });
    let said = world.call("k8s_top", json!({}));
    assert!(said.ends_with("Metrics are off for this context (its metrics setting is none)."));
    assert_eq!(world.fake.asked(), [""; 0]);
}
