use serde_json::json;

use super::*;

const NOW: i64 = 1_767_225_600_000; // 2026-01-01T00:00:00Z

fn of(object: Value) -> Overview {
    Overview::of(&Object::of(object).unwrap(), NOW)
}

/// Every line, as `label: value (detail)`.
fn lines(items: &[Item]) -> Vec<String> {
    let line = |it: &Item| {
        let detail = it.detail.as_ref().map(|it| format!(" ({it})")).unwrap_or_default();
        format!("{}: {}{detail}", it.label, it.value)
    };
    items.iter().map(line).collect()
}

impl Overview {
    fn lines(&self, title: &str) -> Vec<String> {
        lines(&self.section(title).unwrap_or_else(|| panic!("no {title}")).items)
    }

    fn all(&self) -> String {
        let all = self.sections.iter().flat_map(|it| lines(&it.items));
        lines(&self.facts).into_iter().chain(all).collect::<Vec<_>>().join("\n")
    }

    fn item(&self, label: &str) -> &Item {
        let mut all = self.facts.iter().chain(self.sections.iter().flat_map(|it| &it.items));
        all.find(|it| it.label == label).unwrap_or_else(|| panic!("no {label}"))
    }
}

#[test]
fn a_pod_that_crashes() {
    let crashing = json!({
        "name": "app", "ready": false, "restartCount": 4,
        "state": { "waiting": { "reason": "CrashLoopBackOff" } },
        "lastState": { "terminated": { "reason": "Error", "exitCode": 1 } },
    });
    let pod = of(json!({
        "apiVersion": "v1", "kind": "Pod",
        "metadata": {
            "name": "web", "namespace": "shop", "creationTimestamp": "2025-12-31T22:00:00Z",
            "ownerReferences": [
                { "apiVersion": "apps/v1", "kind": "ReplicaSet", "name": "web-1", "controller": true },
            ],
        },
        "spec": {
            "nodeName": "node-a",
            "containers": [{ "name": "app", "image": "acme/web:1" }, { "name": "side" }],
        },
        "status": {
            "phase": "Running", "podIP": "10.0.0.7", "containerStatuses": [crashing],
            "conditions": [{ "type": "Ready", "status": "False", "reason": "ContainersNotReady" }],
        },
    }));
    let facts = ["Phase: Running", "Node: node-a", "Pod IP: 10.0.0.7"];
    assert_eq!(lines(&pod.facts), facts);
    assert_eq!(pod.item("Node").link, Some(Link::new("v1", "Node", None, "node-a")));
    let containers = [
        "app: CrashLoopBackOff · 4 restarts · last: Error (exit 1) (acme/web:1)",
        "side: no status yet ()",
    ];
    assert_eq!(pod.lines("Containers"), containers);
    assert_eq!(pod.item("app").tone, Tone::Bad);
    assert_eq!(pod.lines("Object")[1], "Created: 120m ago (2025-12-31T22:00:00Z)");
    let owner = Link::new("apps/v1", "ReplicaSet", Some("shop"), "web-1");
    assert_eq!(pod.item("ReplicaSet").link, Some(owner));
    assert_eq!(pod.lines("Conditions"), ["Ready: False · ContainersNotReady"]);
}

#[test]
fn what_a_container_is_given_and_no_password() {
    let pod = of(json!({
        "apiVersion": "v1", "kind": "Pod", "metadata": { "name": "web", "namespace": "shop" },
        "spec": {
            "containers": [{
                "name": "app",
                "command": ["serve", "--password=hunter22"],
                "resources": { "requests": { "memory": "128Mi", "cpu": "100m" } },
                "readinessProbe": { "httpGet": { "port": 8080, "path": "/ready" }, "initialDelaySeconds": 5 },
                "env": [
                    { "name": "DB_PASSWORD", "value": "hunter22" },
                    { "name": "LEVEL", "value": "debug" },
                    { "name": "KEY", "valueFrom": { "secretKeyRef": { "name": "db", "key": "key" } } },
                ],
                "envFrom": [{ "configMapRef": { "name": "web" }, "prefix": "WEB_" }],
                "volumeMounts": [{ "name": "tls", "mountPath": "/tls", "readOnly": true }],
            }],
            "volumes": [{ "name": "tls", "secret": { "secretName": "web-tls" } }],
            "tolerations": [
                { "key": "node.kubernetes.io/not-ready", "effect": "NoExecute", "tolerationSeconds": 300 },
                { "key": "gpu", "effect": "NoSchedule" },
            ],
        },
    }));
    assert!(!pod.all().contains("hunter22"), "{}", pod.all());
    let settings = pod.lines("app · configuration");
    assert_eq!(settings[..2], ["Requests: cpu 100m, memory 128Mi", "Limits: none"]);
    let ready = "Readiness: HTTP GET :8080/ready, after 5s, every 10s, timeout 1s, 3 failures";
    assert_eq!(settings[2], ready);
    let environment = pod.lines("app · environment");
    assert_eq!(environment[0], "every key of: ConfigMap web (prefix WEB_)");
    assert_eq!(environment[2..], ["LEVEL: debug", "KEY: Secret db (key key)"]);
    assert!(pod.section("app · environment").unwrap().folds);
    assert_eq!(pod.lines("app · mounts"), ["/tls: Secret web-tls (tls · read-only)"]);
    let link = Link::new("v1", "Secret", Some("shop"), "web-tls");
    assert_eq!(pod.item("/tls").link, Some(link));
    assert_eq!(pod.lines("Scheduling"), ["Tolerates: gpu:NoSchedule"]);
}

#[test]
fn a_deployment_and_the_pods_it_picks() {
    let selector = json!({ "matchLabels": { "app": "web" } });
    let web = of(json!({
        "apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": { "name": "web", "namespace": "shop" },
        "spec": {
            "replicas": 3, "selector": selector,
            "strategy": { "type": "RollingUpdate", "rollingUpdate": { "maxSurge": "25%" } },
            "template": { "spec": { "containers": [{ "name": "app", "image": "acme/web:2" }] } },
        },
        "status": { "replicas": 3, "readyReplicas": 2, "updatedReplicas": 3, "availableReplicas": 2,
                    "unavailableReplicas": 1 },
    }));
    assert_eq!(web.facts[0].value, "2/3 ready");
    assert_eq!(web.facts[1].tone, Tone::Waiting);
    let replicas = ["Desired: 3", "Ready: 2", "Updated: 3", "Available: 2", "Unavailable: 1"];
    assert_eq!(web.lines("Replicas"), replicas);
    let spec =
        ["Strategy: RollingUpdate · maxSurge 25%", "Selector: app=web", "Image: acme/web:2 (app)"];
    assert_eq!(web.lines("Spec"), spec);
    assert_eq!(web.pods, Some(selector));
}

#[test]
fn a_network_policy_never_says_more_is_allowed_than_is() {
    let policy = |spec: Value| {
        of(json!({
            "apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
            "metadata": { "name": "web", "namespace": "shop" }, "spec": spec,
        }))
    };
    let one = policy(json!({
        "podSelector": { "matchLabels": { "app": "web" } },
        "ingress": [{
            "from": [
                { "podSelector": { "matchLabels": { "app": "api" } } },
                { "namespaceSelector": {} },
                { "ipBlock": { "cidr": "10.0.0.0/8", "except": ["10.1.0.0/16"] } },
                { "somethingNew": {} },
                7,
            ],
            "ports": [{ "port": 80 }, { "port": 1, "endPort": 9, "protocol": "UDP" }, {}],
        }],
    }));
    let ingress = one.lines("Ingress: who may reach them");
    assert_eq!(
        ingress,
        ["Rule 1: from pods app=api in shop; every pod in every namespace; \
          addresses 10.0.0.0/8 except 10.1.0.0/16; \
          a peer Overterm can't read (allows nothing here); \
          a peer Overterm can't read (allows nothing here) \
          (on TCP 80, UDP 1-9, any TCP port)"]
    );
    assert!(one.section("Egress: where they may reach").is_none());
    let none = policy(json!({ "podSelector": {}, "policyTypes": ["Egress"] }));
    assert_eq!(none.facts[0].value, "every pod in shop");
    let egress = ["No rule: these pods may reach nothing (DNS included)"];
    assert_eq!(none.lines("Egress: where they may reach"), egress);
    let every = policy(json!({ "podSelector": {}, "ingress": [{}] }));
    let ingress = every.lines("Ingress: who may reach them");
    assert_eq!(ingress, ["Rule 1: from every pod and address (on every port)"]);
}

#[test]
fn a_quota_that_is_used_up() {
    let quota = of(json!({
        "apiVersion": "v1", "kind": "ResourceQuota", "metadata": { "name": "q", "namespace": "shop" },
        "status": {
            "hard": { "cpu": "2", "memory": "4Gi", "pods": "10" },
            "used": { "cpu": "2", "memory": "3Gi" },
        },
    }));
    let used = ["cpu: 2 of 2 · 100%", "memory: 3Gi of 4Gi · 75%", "pods: not counted of 10"];
    assert_eq!(quota.lines("Used of its limits"), used);
    assert_eq!(quota.item("memory").fraction, Some(0.75));
    assert_eq!(
        (quota.facts[0].label.as_str(), quota.facts[0].value.as_str()),
        ("Exhausted", "cpu")
    );
}

#[test]
fn an_autoscaler_against_its_targets() {
    let scaler = of(json!({
        "apiVersion": "autoscaling/v2", "kind": "HorizontalPodAutoscaler",
        "metadata": { "name": "web", "namespace": "shop" },
        "spec": {
            "scaleTargetRef": { "apiVersion": "apps/v1", "kind": "Deployment", "name": "web" },
            "minReplicas": 2, "maxReplicas": 5,
            "metrics": [
                { "type": "Resource", "resource": { "name": "cpu", "target": { "averageUtilization": 80 } } },
                { "type": "Pods", "pods": { "metric": { "name": "queue" }, "target": { "averageValue": "5" } } },
            ],
        },
        "status": {
            "currentReplicas": 2, "desiredReplicas": 4,
            "currentMetrics": [
                { "type": "Resource", "resource": { "name": "cpu", "current": { "averageUtilization": 91 } } },
            ],
        },
    }));
    let facts = ["Scales: Deployment web", "Replicas: 2, going to 4 (between 2 and 5)"];
    assert_eq!(lines(&scaler.facts), facts);
    let metrics = ["cpu: 91% of 80%", "queue: not read of 5"];
    assert_eq!(scaler.lines("Metrics, now of target"), metrics);
}

#[test]
fn any_kind_as_rows_and_what_looks_secret_is_masked() {
    let gateway = of(json!({
        "apiVersion": "acme.example/v1", "kind": "Database", "metadata": { "name": "db" },
        "spec": {
            "adminPassword": "hunter22",
            "url": "postgres://shop:hunter22@db.acme.example/shop",
            "secretRef": { "name": "db-login" },
            "sizes": [1, 2], "rules": [{}], "deep": { "a": { "b": { "c": 1 } } }, "note": "",
        },
        "status": { "conditions": [{ "type": "Ready", "status": "True" }], "phase": "Up" },
    }));
    assert!(!gateway.all().contains("hunter22"), "{}", gateway.all());
    assert_eq!(gateway.lines("Status"), ["phase: Up"]);
    let spec = gateway.lines("Spec");
    for line in [
        "deep.a.b: 1 field, in the YAML tab",
        "note: empty",
        "rules: 1 item, in the YAML tab",
        "secretRef.name: db-login",
        "sizes: 1, 2",
    ] {
        assert!(spec.iter().any(|it| it == line), "{line}: {spec:?}");
    }
    let many: Value = (0..60).map(|at| (format!("f{at:02}"), json!(at))).collect();
    let wide = of(json!({ "kind": "Wide", "metadata": { "name": "w" }, "spec": many }));
    let spec = wide.lines("Spec");
    assert_eq!((spec.len(), spec.last().unwrap().as_str()), (41, ": and 20 more, in the YAML tab"));
}

#[test]
fn a_config_map_shows_its_values_and_long_ones_in_part() {
    let long = "x".repeat(5_000);
    let config = of(json!({
        "apiVersion": "v1", "kind": "ConfigMap", "metadata": { "name": "web", "namespace": "shop" },
        "data": { "LEVEL": "debug", "long": long }, "binaryData": { "logo": "AAECAw==" },
    }));
    let data = config.lines("Data");
    assert_eq!(data[0], "LEVEL: debug");
    assert!(data[1].ends_with("x… (5000 characters; the YAML tab has it all)"));
    assert_eq!(data[2], "logo: binary, 4 bytes");
}

#[test]
fn the_others_say_what_they_are_for() {
    let service = of(json!({
        "apiVersion": "v1", "kind": "Service", "metadata": { "name": "web", "namespace": "shop" },
        "spec": { "type": "LoadBalancer", "clusterIP": "10.96.0.1", "selector": { "app": "web" },
                  "ports": [{ "name": "http", "port": 80, "targetPort": "web", "nodePort": 30080 }] },
    }));
    assert_eq!(lines(&service.facts)[2], "External: pending");
    assert_eq!(service.lines("Ports"), ["http: 80/TCP → web · node port 30080"]);
    assert_eq!(service.pods, Some(json!({ "app": "web" })));

    let binding = of(json!({
        "apiVersion": "rbac.authorization.k8s.io/v1", "kind": "RoleBinding",
        "metadata": { "name": "read", "namespace": "shop" },
        "roleRef": { "kind": "ClusterRole", "name": "view" },
        "subjects": [{ "kind": "ServiceAccount", "name": "ci" }, { "kind": "User", "name": "ada" }],
    }));
    assert_eq!(lines(&binding.facts), ["Gives: ClusterRole view", "Where: in shop"]);
    assert_eq!(binding.lines("To"), ["ServiceAccount: ci (in shop)", "User: ada"]);

    let role = of(json!({
        "apiVersion": "rbac.authorization.k8s.io/v1", "kind": "ClusterRole",
        "metadata": { "name": "admin" },
        "rules": [{ "verbs": ["*"], "apiGroups": ["*"], "resources": ["*"] },
                  { "verbs": ["get"], "apiGroups": [""], "resources": ["pods"], "resourceNames": ["web"] }],
    }));
    let allows = ["every verb: every resource (in every group)", "get: pods (in core · only web)"];
    assert_eq!(role.lines("Allows"), allows);

    let node = of(json!({
        "apiVersion": "v1", "kind": "Node",
        "metadata": { "name": "a", "labels": { "node-role.kubernetes.io/worker": "" } },
        "spec": { "unschedulable": true, "taints": [{ "key": "gpu", "value": "yes", "effect": "NoSchedule" }] },
        "status": {
            "conditions": [{ "type": "Ready", "status": "True" }, { "type": "DiskPressure", "status": "True" }],
            "capacity": { "pods": "110", "cpu": "4" }, "allocatable": { "cpu": "3920m", "pods": "110" },
        },
    }));
    assert_eq!(lines(&node.facts), ["Ready: True", "Scheduling: cordoned", "Roles: worker"]);
    assert_eq!(node.lines("Capacity · allocatable"), ["cpu: 4 · 3920m", "pods: 110 · 110"]);
    assert_eq!(node.lines("Taints"), ["gpu=yes: NoSchedule"]);
    assert_eq!(node.item("DiskPressure").tone, Tone::Bad);
}

#[test]
fn an_object_of_another_shape_says_less_and_breaks_nothing() {
    for kind in [
        ("v1", "Pod"),
        ("apps/v1", "Deployment"),
        ("apps/v1", "DaemonSet"),
        ("batch/v1", "Job"),
        ("batch/v1", "CronJob"),
        ("v1", "Service"),
        ("v1", "Node"),
        ("networking.k8s.io/v1", "Ingress"),
        ("networking.k8s.io/v1", "NetworkPolicy"),
        ("autoscaling/v2", "HorizontalPodAutoscaler"),
        ("v1", "PersistentVolume"),
        ("policy/v1", "PodDisruptionBudget"),
    ] {
        for odd in [json!(1), json!([1, "a", [2]]), json!("text"), json!({ "containers": 7 })] {
            let _ = of(json!({
                "apiVersion": kind.0, "kind": kind.1, "spec": odd, "status": odd,
                "metadata": { "name": "web", "labels": odd, "annotations": odd, "ownerReferences": odd },
            }));
        }
    }
}
