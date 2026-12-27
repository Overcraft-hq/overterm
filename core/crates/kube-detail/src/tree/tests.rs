use overterm_kube_rows::ask::Ask;
use serde_json::{Value, json};

use super::reads::What;
use super::*;

fn list(items: Value) -> Vec<u8> {
    json!({ "items": items }).to_string().into_bytes()
}

fn table(columns: &[&str], rows: &[&[&str]]) -> Vec<u8> {
    let columns: Vec<_> =
        columns.iter().map(|it| json!({ "name": it, "type": "string" })).collect();
    let row = |it: &&[&str]| json!({ "cells": it, "object": { "metadata": { "name": it[0], "namespace": "shop" } } });
    let rows: Vec<_> = rows.iter().map(row).collect();
    json!({ "kind": "Table", "apiVersion": "meta.k8s.io/v1", "columnDefinitions": columns, "rows": rows })
        .to_string()
        .into_bytes()
}

/// Reads `object`'s tree with the answers there are; everything else is empty.
fn tree(root: Root, object: &Value, answers: &[(What, Vec<u8>)]) -> (Tree, Vec<Ask>) {
    let mut reads = Reads::default();
    let mut asked = Vec::new();
    let mut read = |all: Vec<Read>, reads: &mut Reads| {
        for read in all {
            asked.push(read.ask());
            let answer = answers.iter().find(|it| it.0 == read.what);
            reads.came(&read, answer.map_or(&*list(json!([])), |it| &it.1));
        }
    };
    read(first(root, object, None), &mut reads);
    let second = reads.second(root, object, None);
    read(second, &mut reads);
    (build(root, object, &reads), asked)
}

fn said(tree: &Tree) -> Vec<String> {
    let line = |(depth, it): (usize, &Node)| {
        let how = it.how.as_ref().map(|it| format!(" [{it}]")).unwrap_or_default();
        let status = it.status.as_deref().unwrap_or("");
        format!("{}{} {}{how}: {:?} {status}", "  ".repeat(depth), it.kind, it.name, it.health)
    };
    tree.lines().into_iter().map(line).collect()
}

fn pod(name: &str, owner: &str, app: &str) -> Value {
    json!({ "metadata": { "name": name, "ownerReferences": [{ "uid": owner }], "labels": { "app": app } },
        "spec": { "containers": [{ "name": "app", "image": "web:1" }] },
        "status": { "phase": "Running", "containerStatuses": [
            { "name": "app", "ready": true, "restartCount": 0, "state": { "running": {} } }] } })
}

fn service(selector: Value) -> Value {
    json!({ "kind": "Service", "metadata": { "name": "web", "namespace": "shop" },
        "spec": { "selector": selector, "ports": [{ "name": "http", "port": 80 }] } })
}

fn deployment() -> Value {
    json!({ "kind": "Deployment", "apiVersion": "apps/v1",
        "metadata": { "name": "web", "namespace": "shop", "uid": "d", "generation": 1 },
        "spec": { "replicas": 1, "selector": { "matchLabels": { "app": "web" } }, "template": {
            "metadata": { "labels": { "app": "web" } },
            "spec": { "containers": [{ "name": "app", "env": [
                { "name": "KEY", "valueFrom": { "secretKeyRef": { "name": "keys", "key": "k" } } }],
                "envFrom": [{ "configMapRef": { "name": "settings", "optional": true } }] }] } } },
        "status": { "observedGeneration": 1, "replicas": 1, "updatedReplicas": 1,
            "readyReplicas": 1, "availableReplicas": 1 } })
}

#[test]
fn a_deployment_down_to_its_containers_and_out_to_what_reaches_it() {
    let set = |name: &str, revision: &str, replicas: u8| {
        json!({ "metadata": { "name": name, "uid": name, "ownerReferences": [{ "uid": "d" }],
                "annotations": { "deployment.kubernetes.io/revision": revision } },
            "spec": { "replicas": replicas }, "status": { "readyReplicas": replicas } })
    };
    let ingress = json!([{ "metadata": { "name": "shop", "namespace": "shop" }, "spec": { "rules": [
        { "host": "shop.acme.example", "http": { "paths": [{ "path": "/api", "backend": {
            "service": { "name": "web", "port": { "number": 81 } } } }] } }] } }]);
    let answers = [
        (What::ReplicaSets, list(json!([set("web-1", "1", 0), set("web-2", "2", 1)]))),
        (What::Pods, list(json!([pod("web-2-a", "web-2", "web"), pod("other", "x", "web")]))),
        (What::Secrets, table(&["Name", "Type"], &[&["keys", "Opaque"]])),
        (What::ConfigMaps, table(&["Name"], &[])),
        (What::Accounts, table(&["Name"], &[])),
        (What::Services, list(json!([service(json!({ "app": "web" }))]))),
        (What::Ingresses, list(ingress)),
    ];
    let (tree, asked) = tree(Root::Deployment, &deployment(), &answers);
    assert_eq!(
        said(&tree),
        [
            "Deployment web: Good 1/1 ready",
            "  ReplicaSet web-2 [revision 2]: Good 1/1 ready",
            "    Pod web-2-a: Good Running",
            "      Container app [web:1]: Good Running, ready",
            "  ConfigMap settings [envFrom]: Dim not found (optional)",
            "  Secret keys [env KEY]: Good Opaque",
            "  ServiceAccount default [serviceAccount]: Missing not found",
            "  Service web [80/TCP]: Good selects 1 of its pod",
            "    Ingress shop [shop.acme.example/api → 81]: Bad sends to port 81, which web hasn't",
        ]
    );
    assert_eq!(tree.notes, ["1 older ReplicaSet, scaled to 0, left out."]);
    assert_eq!(tree.problems(), 2);
    // Of a Secret, its name and its type.
    let secrets = asked.iter().find(|it| it.path.contains("/secrets")).unwrap();
    assert!(secrets.path.contains("includeObject=None"), "{}", secrets.path);
    assert!(secrets.accept.contains("as=Table") && !secrets.accept.ends_with("application/json"));
}

#[test]
fn secrets_that_come_whole_are_dropped() {
    let secrets = json!([{ "metadata": { "name": "keys" }, "data": { "k": "aHVudGVyMjI=" } }]);
    let answers = [(What::Secrets, list(secrets))];
    let (tree, _) = tree(Root::Deployment, &deployment(), &answers);
    let said = said(&tree);
    assert!(said.contains(&"  Secret keys [env KEY]: Unknown not checked".to_owned()), "{said:?}");
    assert!(!format!("{tree:?}").contains("aHVu"));
}

#[test]
fn a_route_to_a_service_that_isnt_there_or_selects_nothing() {
    let path = |name: &str, port: Value| json!({ "path": format!("/{name}"), "backend": { "service": { "name": name, "port": port } } });
    let ingress = json!({ "kind": "Ingress", "apiVersion": "networking.k8s.io/v1",
        "metadata": { "name": "shop", "namespace": "shop" }, "spec": {
            "tls": [{ "secretName": "cert" }], "rules": [{ "http": { "paths": [
                path("web", json!({ "name": "http" })), path("none", json!({ "number": 1 })) ] } }] } });
    let answers = [
        (What::Services, list(json!([service(json!({ "app": "web" }))]))),
        (What::Secrets, table(&["Name", "Type"], &[])),
    ];
    let (tree, asked) = tree(Root::Ingress, &ingress, &answers);
    assert_eq!(
        said(&tree)[1..],
        [
            "  Service web [*/web → http]: Bad selects no pod",
            "  Service none [*/none → 1]: Missing not found",
            "  Secret cert [tls]: Missing not found",
        ]
    );
    assert!(asked.last().unwrap().path.contains("/pods?limit=200&labelSelector=app%3Dweb"));
}

#[test]
fn no_pod_is_no_fault_where_none_is_wanted() {
    let mut object = deployment();
    object["spec"]["replicas"] = 0.into();
    let answers = [(What::Services, list(json!([service(json!({ "app": "web" }))])))];
    let (tree, _) = tree(Root::Deployment, &object, &answers);
    assert!(said(&tree).iter().any(|it| it.ends_with("Dim scaled to 0: no pod to select")));
}

#[test]
fn a_sets_claims_are_found_by_their_names() {
    let mut object = deployment();
    object["kind"] = "StatefulSet".into();
    object["spec"]["volumeClaimTemplates"] = json!([{ "metadata": { "name": "data" } }]);
    let names: &[&[&str]] =
        &[&["data-web-10", "Bound"], &["data-web-2", "Pending"], &["data-webs-0", "Bound"]];
    let answers = [(What::Claims, table(&["Name", "Status"], names))];
    let (tree, _) = tree(Root::StatefulSet, &object, &answers);
    let claims: Vec<_> = said(&tree).into_iter().filter(|it| it.contains("Claim")).collect();
    assert_eq!(
        claims,
        [
            "  PersistentVolumeClaim data-web-2 [volumeClaimTemplate data]: Waiting Pending",
            "  PersistentVolumeClaim data-web-10 [volumeClaimTemplate data]: Good Bound",
        ]
    );
}

#[test]
fn more_pods_than_are_drawn_are_counted() {
    let pods: Vec<_> = (0..60).map(|it| pod(&format!("p{it:02}"), "", "web")).collect();
    let answers = [(What::Pods, list(pods.into()))];
    let (tree, _) = tree(Root::Service, &service(json!({ "app": "web" })), &answers);
    assert_eq!(tree.root.children.len(), 50);
    assert_eq!(tree.root.status.as_deref(), Some("selects 60 pods"));
    assert_eq!(tree.notes, ["web: 10 more pods not drawn — the first 50 are."]);
}
