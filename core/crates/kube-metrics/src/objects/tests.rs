use serde_json::json;

use super::*;

const SECRET: &str = "s3cr3t-sentinel";

fn bytes(value: serde_json::Value) -> Vec<u8> {
    value.to_string().into()
}

fn said(numbers: &Numbers) -> Vec<(&str, f64)> {
    numbers.iter().map(|(what, number)| (&**what, *number)).collect()
}

#[test]
fn replicas_are_counted_as_each_kind_does() {
    let of = |kind, whole| replicas(&bytes(whole), kind).unwrap();
    let whole = json!({ "spec": { "replicas": 3 }, "status": { "availableReplicas": 2 } });
    let expected = [("desired", 3.0), ("available", 2.0), ("unavailable", 1.0)];
    assert_eq!(said(&of("Deployment", whole)), expected);
    let whole = json!({
        "spec": { "replicas": 3 }, "status": { "availableReplicas": 4, "unavailableReplicas": 2 },
    });
    assert_eq!(said(&of("Deployment", whole))[2], ("unavailable", 2.0));
    let nothing = [("desired", 1.0), ("available", 0.0), ("unavailable", 1.0)];
    assert_eq!(said(&of("StatefulSet", json!({}))), nothing);
    let whole = json!({ "status": {
        "desiredNumberScheduled": 5, "numberAvailable": 4, "numberUnavailable": "odd",
    } });
    let expected = [("desired", 5.0), ("available", 4.0), ("unavailable", 0.0)];
    assert_eq!(said(&of("DaemonSet", whole)), expected);
    let whole = json!({ "status": { "succeeded": 1 } });
    let expected = [("active", 0.0), ("succeeded", 1.0), ("failed", 0.0)];
    assert_eq!(said(&of("Job", whole)), expected);
    assert!(replicas(b"no", "Job").is_err());
}

#[test]
fn an_autoscaler_says_where_it_is_and_where_to() {
    let resource = |name: &str, side: &str, value: serde_json::Value| json!({ "type": "Resource", "resource": { "name": name, side: value } });
    let whole = json!({
        "metadata": { "name": "api" },
        "spec": { "minReplicas": 2, "maxReplicas": 10, "metrics": [
            resource("cpu", "target", json!({ "type": "Utilization", "averageUtilization": 80 })),
            resource("memory", "target", json!({ "type": "AverageValue", "averageValue": "500Mi" })),
            { "type": "Pods", "pods": {
                "metric": { "name": "requests" }, "target": { "averageValue": "1k" },
            } },
            { "type": "External", "external": {
                "metric": { "name": "queue" }, "target": { "value": "30" },
            } },
            { "type": "Odd" }, 7,
        ] },
        "status": {
            "currentReplicas": 3, "desiredReplicas": 4,
            "currentMetrics": [
                resource("cpu", "current", json!({ "averageUtilization": 95, "averageValue": "95m" })),
                { "type": "Pods", "pods": {
                    "metric": { "name": "requests" }, "current": { "averageValue": "1200" },
                } },
            ],
            "conditions": [{ "type": "ScalingLimited", "status": "True" }],
        },
    });
    let scaler = scaler(&bytes(whole)).unwrap();
    let Scaler { current, desired, least, most, is_limited, .. } = scaler;
    assert_eq!((current, desired, least, most, is_limited), (3, 4, 2, 10, true));
    let metrics: Vec<_> = scaler
        .metrics
        .iter()
        .map(|it| (&*it.name, it.current.as_deref(), it.target.as_deref(), it.unit))
        .collect();
    assert_eq!(
        metrics,
        [
            ("cpu", Some("95%"), Some("80%"), Unit::Share),
            ("memory", None, Some("500Mi"), Unit::Bytes),
            ("requests", Some("1200"), Some("1k"), Unit::Count),
            ("queue", None, Some("30"), Unit::Count),
        ]
    );
    let numbers = scaler.numbers();
    assert_eq!(
        said(&numbers)[4..],
        [
            ("limited", 1.0),
            ("cpu is", 0.95),
            ("cpu goal", 0.8),
            ("memory goal", 524_288_000.0),
            ("requests is", 1_200.0),
            ("requests goal", 1_000.0),
            ("queue goal", 30.0),
        ]
    );
}

fn pod() -> serde_json::Value {
    json!({
        "metadata": { "name": "api-1", "namespace": "shop", "annotations": { "x": SECRET } },
        "spec": {
            "containers": [
                {
                    "name": "api", "env": [{ "name": "PW", "value": SECRET }], "args": [SECRET],
                    "resources": {
                        "requests": { "cpu": "250m", "memory": "128Mi" }, "limits": { "memory": "256Mi" },
                    },
                },
                { "name": "side", "resources": { "requests": { "cpu": 1 } } },
            ],
            "initContainers": [
                { "name": "migrate", "resources": { "requests": { "cpu": "4" } } },
                {
                    "name": "mesh", "restartPolicy": "Always",
                    "resources": { "requests": { "cpu": "100m", "memory": "64Mi" } },
                },
            ],
        },
        "status": {
            "phase": "Running",
            "containerStatuses": [{
                "name": "api", "restartCount": 3, "lastState": { "terminated": {
                    "reason": "OOMKilled", "exitCode": 137, "finishedAt": "2027-01-15T08:00:00Z",
                } },
            }],
            "initContainerStatuses": [{ "name": "mesh", "restartCount": 1 }],
        },
    })
}

#[test]
fn a_pods_containers_are_those_that_go_on() {
    let containers = containers(&bytes(pod())).unwrap();
    let names: Vec<_> = containers.iter().map(|container| &*container.name).collect();
    assert_eq!(names, ["api", "side", "mesh"], "a migration is over before they begin");
    let api = &containers[0];
    assert_eq!(api.asks, Share { cpu: Some(0.25), memory: Some(134_217_728.0) });
    assert_eq!(api.may, Share { cpu: None, memory: Some(268_435_456.0) });
    let ended = Ended { reason: "OOMKilled".into(), code: Some(137), at: Some(1_800_000_000_000) };
    assert_eq!((api.restarts, &api.ended), (3, &Some(ended)));
    assert_eq!((containers[1].asks.cpu, containers[2].restarts), (Some(1.0), 1));
    assert_eq!(together(&containers, |it| it.asks.cpu), Some(1.35));
    assert_eq!(together(&containers, |it| it.asks.memory), None, "one of them doesn't say");
    assert_eq!(together(&[], |it| it.asks.cpu), None);
    assert!(!format!("{containers:?}").contains(SECRET));
}

#[test]
fn a_nodes_pods_are_what_they_ask_for() {
    let over = |name: &str, phase: &str| {
        let mut pod = pod();
        pod["metadata"]["name"] = name.into();
        pod["status"]["phase"] = phase.into();
        pod
    };
    let list = json!({
        "metadata": { "continue": "more" },
        "items": [pod(), over("job-1", "Succeeded"), over("api-0", "Pending"), { "metadata": {} }, 7],
    });
    let (placed, is_cut) = placed(&bytes(list)).unwrap();
    assert!(is_cut);
    assert_eq!(placed.len(), 3);
    assert_eq!(placed[0].asks, Usage { cpu: 1.35, memory: 201_326_592.0 });
    let largest = |count| -> Vec<_> {
        super::largest(&placed, count).iter().map(|pod| pod.id.as_ref().name.to_owned()).collect()
    };
    assert_eq!(largest(5), ["api-0", "api-1"], "what is over holds nothing");
    assert_eq!(largest(1), ["api-0"]);
}

#[test]
fn a_node_says_how_much_room_it_has() {
    let list = json!({ "metadata": { "continue": "" }, "items": [
        { "metadata": { "name": "node-1" }, "status": {
            "allocatable": { "cpu": "3920m", "memory": "7Gi", "pods": "58" },
            "capacity": { "cpu": "4", "memory": "8Gi" },
        } },
        { "metadata": { "name": "node-2" } },
    ] });
    let Page { items: rooms, next } = rooms(&bytes(list)).unwrap();
    assert_eq!(next, None);
    assert_eq!(rooms[0].1.allocatable.unwrap().cpu, 3.92);
    assert_eq!(rooms[0].1.capacity.unwrap().memory, 8_589_934_592.0);
    assert_eq!(rooms[1], ("node-2".into(), Room::default()));
}

#[test]
fn a_namespaces_pods_belong_to_what_made_them() {
    let row = |name: &str, status: &str, metadata: serde_json::Value| {
        let mut whole = json!({ "name": name, "namespace": "shop" });
        whole.as_object_mut().unwrap().extend(metadata.as_object().unwrap().clone());
        json!({ "cells": [name, "1/1", status], "object": { "metadata": whole } })
    };
    let by = |kind: &str, name: &str| {
        json!({ "ownerReferences": [
            { "kind": "Node", "name": "other" }, { "kind": kind, "name": name, "controller": true },
        ], "labels": { "pod-template-hash": "7d9f8", "app": SECRET } })
    };
    let answer = json!({
        "kind": "Table", "metadata": { "continue": "next" },
        "columnDefinitions": [{ "name": "Name" }, { "name": "Ready" }, { "name": "Status" }],
        "rows": [
            row("api-7d9f8-x", "Running", by("ReplicaSet", "api-7d9f8")),
            row("odd-1", "CrashLoopBackOff", by("ReplicaSet", "odd")),
            row("db-0", "Init:0/1", by("StatefulSet", "db")),
            row("sync-1", "Completed", by("Job", "sync")),
            row("alone", "Error", json!({})),
        ],
    });
    let Page { items: pods, next } = owned(&bytes(answer), "shop").unwrap();
    assert_eq!(next.as_deref(), Some("next"));
    let owners: Vec<_> = pods.iter().map(|pod| &*pod.owner).collect();
    assert_eq!(
        owners,
        ["Deployment/api", "ReplicaSet/odd", "StatefulSet/db", "Job/sync", "Pod/alone"]
    );
    assert_eq!(
        said(&phases(&pods)),
        [("Running", 2.0), ("Pending", 1.0), ("Succeeded", 1.0), ("Failed", 1.0), ("Unknown", 0.0)]
    );
    assert!(!format!("{pods:?}").contains(SECRET));
}

#[test]
fn a_pods_name_says_something_of_what_made_it() {
    for (pod, owner) in [
        ("api-7d9f8c6b5-x2x4z", "Deployment/api"),
        ("checkout-api-7d9f8c6b5-x2x4z", "Deployment/checkout-api"),
        ("db-0", "StatefulSet/db"),
        ("db-12", "StatefulSet/db"),
        ("agent-x2x4z", "agent"),
        ("checkout-api-x2x4z", "checkout-api"),
        ("shell", "Pod/shell"),
        ("my-shell", "Pod/my-shell"),
        ("a-", "Pod/a-"),
        ("", "Pod/"),
    ] {
        assert_eq!(guessed(pod), owner, "{pod}");
    }
}

#[test]
fn the_tightest_quota_holds() {
    let of = |hard: serde_json::Value, used: serde_json::Value| json!({ "status": { "hard": hard, "used": used } });
    let list = json!({ "items": [
        of(json!({ "requests.cpu": "10", "memory": "20Gi" }), json!({ "requests.cpu": "4" })),
        of(json!({ "cpu": "8" }), json!({ "cpu": "3" })),
        { "spec": { "hard": { "requests.memory": "1Gi" } } },
        of(json!({ "pods": "10", "cpu": "odd" }), json!({})),
    ] });
    let quota = quota(&bytes(list)).unwrap();
    assert_eq!(quota.cpu, Some(Held { may: 8.0, has: Some(3.0) }));
    assert_eq!(quota.memory, Some(Held { may: 1_073_741_824.0, has: None }));
    assert_eq!(super::quota(b"{}").unwrap(), Quota::default());
}

#[test]
fn a_machine_says_what_is_wrong_with_it() {
    let node = json!({
        "spec": { "unschedulable": true, "taints": [
            7, { "key": "node.kubernetes.io/unschedulable", "timeAdded": "2027-01-15T07:00:00Z" },
        ] },
        "status": {
            "allocatable": { "cpu": "3920m", "memory": "8Gi", "pods": "58" },
            "capacity": { "cpu": 4, "memory": "9Gi", "pods": "58" },
            "conditions": [
                { "type": "Ready", "status": "True" }, "odd",
                { "type": "DiskPressure", "status": "True", "lastTransitionTime": 7 },
                { "type": "MemoryPressure", "status": "False" },
            ],
        },
    });
    let read = machine(&bytes(node)).unwrap();
    assert_eq!(read.room.allocatable, Some(Usage { cpu: 3.92, memory: 8_589_934_592.0 }));
    assert_eq!((read.room.capacity.map(|it| it.cpu), read.pods), (Some(4.0), Some(58)));
    let cordoned = Spell { title: "Cordoned", since: Some(1_799_996_400_000) };
    assert_eq!(read.spells, [Spell { title: "DiskPressure", since: None }, cordoned]);
    assert_eq!(machine(b"{}").unwrap(), Machine::default());
    assert!(machine(b"no").is_err());
}

#[test]
fn a_template_is_one_of_its_pods() {
    let object = json!({
        "spec": { "replicas": 9, "template": { "spec": pod()["spec"] } },
        "status": { "replicas": 3, "active": 2, "currentNumberScheduled": 5 },
    });
    let object = bytes(object);
    let of = |kind| template(&object, kind).unwrap();
    let names: Vec<_> = of("Deployment").containers.into_iter().map(|it| it.name).collect();
    let pods: Vec<_> =
        containers(&bytes(pod())).unwrap().into_iter().map(|container| container.name).collect();
    assert_eq!(names, pods);
    let counts = ["Deployment", "DaemonSet", "Job"].map(|kind| of(kind).replicas);
    assert_eq!(counts, [3, 5, 2]);
    assert_eq!(template(b"{}", "Job").unwrap(), Template::default());
}
