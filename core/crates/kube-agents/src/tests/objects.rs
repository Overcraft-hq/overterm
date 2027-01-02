use super::*;

fn pod() -> Value {
    json!({"kind": "Pod", "apiVersion": "v1",
        "metadata": {"name": "web-1", "namespace": "shop", "uid": "u-1",
            "creationTimestamp": "2026-09-21T14:03:20Z"},
        "spec": {"nodeName": "node-a", "containers": [{"name": "app", "image": "acme/web:1",
            "env": [{"name": "DB_PASSWORD", "value": "s3cr3t-horse"}]}]},
        "status": {"phase": "Running"}})
}

fn event(kind: &str, reason: &str, name: &str, at: &str, message: &str) -> Value {
    json!({"type": kind, "reason": reason, "message": message, "count": 3, "lastTimestamp": at,
        "source": {"component": "kubelet"}, "metadata": {"name": "e", "namespace": "shop"},
        "involvedObject": {"kind": "Pod", "name": name, "namespace": "shop"}})
}

#[test]
fn a_pod_is_described_with_its_events_and_without_its_passwords() {
    let world = World::new();
    world.says("/api/v1/namespaces/shop/pods/web-1", pod());
    let failed = event(
        "Warning",
        "BackOff",
        "web-1",
        "2026-09-21T14:12:20Z",
        "back-off with s3cr3t-horse\nagain",
    );
    world.says("/api/v1/namespaces/shop/events", json!({"items": [failed]}));
    let said = world.call("k8s_describe", json!({"kind": "pod", "name": "web-1"}));
    assert!(said.starts_with("Context dev, namespace shop.\nPod shop/web-1\n"), "{said}");
    assert!(said.contains("Events of pod/web-1, newest first:\n"), "{said}");
    assert!(said.contains("Warning BackOff ×3 (60s ago) [kubelet]: back-off with "), "{said}");
    assert!(!said.contains("s3cr3t-horse"), "{said}");
}

/// Its template is one deeper than a Deployment's.
#[test]
fn a_cron_jobs_passwords_are_known_too() {
    let world = World::new();
    let mut api = api();
    let batch = api.group("batch");
    batch.versions[0].resources.push(resource("cronjobs", "CronJob", &["cj"]));
    world.fake.serves(api);
    let job = json!({"kind": "CronJob", "apiVersion": "batch/v1",
        "metadata": {"name": "tidy", "namespace": "shop", "uid": "c-1"},
        "spec": {"schedule": "0 3 * * *", "jobTemplate": {"spec": {"template": {"spec":
            pod()["spec"]}}}}});
    world.says("/apis/batch/v1/namespaces/shop/cronjobs/tidy", job);
    let event = event("Warning", "Failed", "tidy", "2026-09-21T14:12:20Z", "no s3cr3t-horse");
    world.says("/api/v1/namespaces/shop/events", json!({"items": [event]}));
    let said = world.call("k8s_describe", json!({"kind": "cj", "name": "tidy"}));
    assert!(said.contains("Warning Failed") && !said.contains("s3cr3t-horse"), "{said}");
}

#[test]
fn a_secret_and_a_config_map_are_told_by_their_rows() {
    let world = World::new();
    let secret =
        rows::table(&["Name", "Type", "Data", "Age"], &[("shop", &["db", "Opaque", "2", "5d"])]);
    world.says("/api/v1/namespaces/shop/secrets", secret);
    let map = rows::table(&["Name", "Data", "Age"], &[("shop", &["conf", "1", "5d"])]);
    world.says("/api/v1/namespaces/shop/configmaps", map);
    let said = world.call("k8s_describe", json!({"kind": "secret", "name": "db"}));
    assert!(said.contains("Secret shop/db: type Opaque, 2 keys, made 5d ago."), "{said}");
    let said = world.call("k8s_describe", json!({"kind": "cm", "name": "conf"}));
    assert!(said.contains("ConfigMap shop/conf: 1 key, made 5d ago."), "{said}");
    for path in world.asked() {
        assert!(!path.contains("secrets/") && !path.contains("configmaps/"), "{path}");
    }
}

#[test]
fn a_log_is_masked_before_it_is_searched() {
    let world = World::new();
    world.says("/api/v1/namespaces/shop/pods/web-1", pod());
    let log = "2026-09-21T14:12:20Z started\n2026-09-21T14:12:21Z error: s3cr3t-horse is wrong\n";
    world.fake.says("/api/v1/namespaces/shop/pods/web-1/log", Some(Reply::words(200, log)));
    let said = world.call("k8s_logs", json!({"pod": "web-1", "since": "10m", "tail": 50}));
    assert!(
        said.contains("Log of pod shop/web-1, container app: the last 50 lines of the last 10m:\n"),
        "{said}"
    );
    assert!(said.contains("2026-09-21T14:12:20Z started\n"), "{said}");
    assert!(!said.contains("s3cr3t"), "{said}");
    let asked = world.asked();
    let asked = asked.last().unwrap();
    assert!(asked.contains("tailLines=50&"), "{asked}");
    assert!(asked.contains("sinceTime=2026-09-21T14%3A03%3A20Z"), "{asked}");
    // Neither the password is found nor the digits of a time.
    for grep in ["s3cr3t", "14:12"] {
        let said = world.call("k8s_logs", json!({"pod": "web-1", "grep": grep}));
        assert!(said.ends_with("(no lines)"), "{said}");
    }
    let said = world.call("k8s_logs", json!({"pod": "web-1", "grep": "ERROR"}));
    assert!(said.contains("error: ") && !said.contains("started"), "{said}");
    let why = world.fails("k8s_logs", json!({"pod": "web-1", "container": "x"}));
    assert_eq!(why, "pod/web-1 has no container “x”. It has: app.");
    assert!(world.fails("k8s_logs", json!({"pod": "../x"})).contains("isn't an object's name"));
}

#[test]
fn the_newest_events_come_first() {
    let world = World::new();
    let items = [
        event("Normal", "Pulled", "web-1", "2026-09-21T14:00:20Z", "old"),
        event("Warning", "Failed", "web-2", "2026-09-21T14:13:10Z", "new"),
    ];
    world.says("/api/v1/namespaces/shop/events", json!({"items": items}));
    let said = world.call("k8s_events", json!({}));
    let all = "Context dev, namespace shop.
Events, newest first:
10s ago Warning Failed pod/web-2 ×3: new
13m ago Normal Pulled pod/web-1 ×3: old";
    assert_eq!(said, all);
    let said = world.call("k8s_events", json!({"limit": 1}));
    assert!(said.ends_with("… 1 older left out"), "{said}");
    world.says("/api/v1/namespaces/shop/events", json!({"items": []}));
    let said = world.call("k8s_events", json!({"warnings_only": true}));
    assert!(said.ends_with("No warnings in namespace shop."), "{said}");
    assert!(world.asked().last().unwrap().contains("fieldSelector=type%3DWarning"));
}

#[test]
fn a_rollout_has_its_history() {
    let world = World::new();
    let template = |tag: &str| {
        json!({"spec": {"containers":
        [{"name": "app", "image": format!("acme/web:{tag}")}]}})
    };
    let deployment = json!({"kind": "Deployment", "apiVersion": "apps/v1",
        "metadata": {"name": "web", "namespace": "shop", "uid": "d-1", "generation": 2,
            "annotations": {"deployment.kubernetes.io/revision": "2"}},
        "spec": {"replicas": 2, "selector": {"matchLabels": {"app": "web"}},
            "template": template("2")},
        "status": {"observedGeneration": 2, "replicas": 2, "updatedReplicas": 2,
            "readyReplicas": 2, "availableReplicas": 2}});
    world.says("/apis/apps/v1/namespaces/shop/deployments/web", deployment);
    let set = |revision: &str, owner: &str, wanted: u32| {
        json!({
        "metadata": {"name": format!("web-{revision}"), "ownerReferences": [{"uid": owner}],
            "creationTimestamp": "2026-09-21T13:13:20Z",
            "annotations": {"deployment.kubernetes.io/revision": revision,
                "kubernetes.io/change-cause": "a new image"}},
        "spec": {"replicas": wanted, "template": template(revision)},
        "status": {"readyReplicas": wanted}})
    };
    let sets = [set("1", "d-1", 0), set("2", "d-1", 2), set("9", "other", 1)];
    world.says("/apis/apps/v1/namespaces/shop/replicasets", json!({"items": sets}));
    let said = world.call("k8s_rollout", json!({"name": "web"}));
    assert!(said.contains("\nRollout of deployment/web: "), "{said}");
    assert!(said.contains("\nReplicas: 2 wanted, 2 updated, 2 ready, 2 available.\n"), "{said}");
    let ends = "History, newest first:
  revision 2 web-2 (current): acme/web:2; 2/2 ready; made 60m ago; change-cause: a new image
  revision 1 web-1: acme/web:1; 0/0 ready; made 60m ago; change-cause: a new image";
    assert!(said.ends_with(ends), "{said}");
    let why = world.fails("k8s_rollout", json!({"name": "web", "kind": "pods"}));
    assert!(why.contains("is a Deployment's"), "{why}");
}

#[test]
fn an_object_that_is_not_there_is_said() {
    let world = World::new();
    world.refuses("/api/v1/namespaces/shop/pods/nope", 404, "pods \"nope\" not found");
    let why = world.fails("k8s_describe", json!({"kind": "pod", "name": "nope"}));
    assert_eq!(why, "pods \"nope\" not found");
    let arguments = json!({"kind": "pod", "name": "nope", "namespace": "all"});
    let why = world.fails("k8s_describe", arguments);
    assert!(why.contains("k8s_describe needs “namespace”: the Kubernetes page shows "), "{why}");
}
