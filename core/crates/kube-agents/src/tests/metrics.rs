//! What is used, by a made-up Prometheus behind the API server or by metrics-server.

use overterm_kube::settings::Metrics;

use super::*;

const POD: &str = "/api/v1/namespaces/shop/pods/web";
const NUMBERS: &str = "/apis/metrics.k8s.io/v1beta1";
const PROMETHEUS: &str = "/api/v1/namespaces/monitoring/services/prometheus:9090/proxy/api/v1/";

fn world(is_asked: bool) -> World {
    let settings = ContextSettings {
        metrics: is_asked.then_some(Metrics::Prometheus),
        prometheus: is_asked.then(|| "monitoring/prometheus:9090".into()),
        ..Default::default()
    };
    let settings = [("dev".to_owned(), settings)].into();
    let world = World::with(Given { selected: Some("dev"), settings, ..Given::default() });
    let container = json!({"name": "app", "image": "acme/web:1", "env": [
        {"name": "DB_PASSWORD", "value": "s3cr3t-horse"}],
        "resources": {"requests": {"cpu": "200m", "memory": "128Mi"}, "limits": {"cpu": "400m"}}});
    let pod = json!({"kind": "Pod", "apiVersion": "v1",
        "metadata": {"name": "web", "namespace": "shop", "uid": "p-1",
            "creationTimestamp": "2026-09-20T14:03:20Z"},
        "spec": {"containers": [container]}, "status": {"phase": "Running"}});
    world.says(POD, pod);
    world.says("/api/v1/namespaces/shop/events", json!({"items": []}));
    let sample = json!({"metadata": {"name": "web", "namespace": "shop"},
        "timestamp": "2026-09-21T14:13:00Z", "window": "15s",
        "containers": [{"name": "app", "usage": {"cpu": "100m", "memory": "64Mi"}}]});
    let list = json!({"items": [sample.clone()]});
    world.says(&format!("{NUMBERS}/namespaces/shop/pods"), list);
    world.says(&format!("{NUMBERS}/namespaces/shop/pods/web"), sample);
    world
}

/// All that it has is flat, and what it is of is the pod's.
fn queried(world: &World) {
    world.fake.makes(PROMETHEUS, |path| {
        let (path, asked) = path.split_once('?').unwrap();
        let of = |name: &str| {
            let mut parts = asked.split('&').filter_map(|it| it.split_once('='));
            parts.find(|it| it.0 == name).map(|it| it.1.to_owned())
        };
        let query = of("query").unwrap_or_default();
        let data = if path.ends_with("_range") {
            let number = |name| of(name).unwrap().parse::<i64>().unwrap();
            let values: Vec<_> = (number("start")..=number("end"))
                .step_by(60)
                .map(|at| json!([at, "0.1"]))
                .collect();
            let named = query.split("%22overterm_s%22%2C").skip(1);
            let mut parts: Vec<_> =
                named.filter_map(|it| it.strip_prefix("%22")?.split("%22").next()).collect();
            if parts.is_empty() {
                parts.push("");
            }
            let of = |part: &&str| {
                json!({"metric": {"container": "app", "pod": "web", "namespace": "shop",
                    "overterm_s": part}, "values": values})
            };
            json!({"resultType": "matrix", "result": parts.iter().map(of).collect::<Vec<_>>()})
        } else {
            let names = ["container_cpu_usage_seconds_total", "container_memory_working_set_bytes"];
            let row = |labels: Value| json!({"metric": labels, "value": [1, "30"]});
            let rows = if query.starts_with("count") && query.contains("__name__") {
                names.iter().map(|it| row(json!({"__name__": it}))).collect()
            } else {
                vec![row(json!({"pod": "web"}))]
            };
            json!({"resultType": "vector", "result": rows})
        };
        Reply::json(200, json!({"status": "success", "data": data}).to_string())
    });
}

fn queries(world: &World) -> usize {
    world.asked().iter().filter(|it| it.starts_with(PROMETHEUS)).count()
}

#[test]
fn an_hour_of_a_pod_is_told_by_prometheus() {
    let world = world(true);
    queried(&world);
    let said = world.call("k8s_metrics", json!({"name": "web"}));
    assert!(said.starts_with("Context dev, namespace shop.\n"), "{said}");
    assert!(said.contains("pod shop/web, 1h"), "{said}");
    assert!(said.contains("CPU") && said.to_lowercase().contains("memory"), "{said}");
    assert!(!said.contains("now only") && !said.contains("s3cr3t"), "{said}");
    assert!(queries(&world) > 0);
}

/// Which is asked for by nobody but the person: without it there is what is used now.
#[test]
fn without_prometheus_there_is_what_is_used_now() {
    let world = world(false);
    let said = world.call("k8s_metrics", json!({"name": "web"}));
    let all = "Context dev, namespace shop.
pod shop/web, now only: no history without Prometheus.
app: CPU 100m (50% of request 200m, 25% of limit 400m), memory 64Mi (50% of request 128Mi)
Sampled by metrics-server 20s ago over 15s.";
    assert_eq!(said, all);
    let said = world.call("k8s_metrics", json!({"kind": "namespace", "name": "shop"}));
    assert!(said.contains("\n1 pod: CPU 100m, memory 64Mi\n  web: CPU 100m"), "{said}");
    assert_eq!(queries(&world), 0);
}

/// One that doesn't answer is said, and what is used now is told.
#[test]
fn a_prometheus_that_fails_is_said() {
    let world = world(true);
    world.refuses(PROMETHEUS, 403, "services \"prometheus\" is forbidden");
    let said = world.call("k8s_metrics", json!({"name": "web", "sizing": true}));
    assert!(said.contains("\nNote: “Prometheus couldn't be asked: "), "{said}");
    assert!(said.contains("app: CPU 100m"), "{said}");
    assert!(said.contains("Sizing needs Prometheus"), "{said}");
}

#[test]
fn a_question_that_is_none_is_refused_before_anything_is_asked() {
    let world = world(false);
    for (arguments, says) in [
        (json!({"kind": "nope", "name": "web"}), "“kind” is pod, container, workload, "),
        (json!({"kind": "workload", "workload_kind": "pod", "name": "web"}), "“workload_kind” is"),
        (json!({"kind": "container", "name": "web"}), "k8s_metrics of a container needs"),
        (json!({"kind": "node", "name": "a", "container": "app"}), "“container” is a pod's"),
        (json!({"name": "web", "range": "2h"}), "“range” is 15m, 1h, 6h, 24h or 7d."),
        (json!({"name": "web", "measures": ["cpu", "gpu"]}), "“gpu” isn't a measure: cpu, "),
        (json!({"kind": "node", "name": "a", "sizing": true}), "“sizing” is a container's"),
        (json!({"name": "web", "top_pods": true}), "“top_pods” is a node's."),
        (json!({}), "the pod's name, from k8s_get"),
    ] {
        let why = world.fails("k8s_metrics", arguments);
        assert!(why.contains(says), "{why}");
    }
    assert_eq!(world.asked(), [""; 0]);
    let why = world.fails("k8s_metrics", json!({"name": "web", "container": "nope"}));
    assert_eq!(why, "Pod web has no container “nope”: it has app.");
}
