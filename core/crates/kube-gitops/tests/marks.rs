//! What a row and an object keep of Argo CD's marks, and how an object is by its
//! rules. The names are made up; the answers are the Mac app's own.

mod common;

use common::*;
use overterm_kube_gitops::health::{Finding, Health, Kind, Since, Told};
use overterm_kube_gitops::marked::{Installation, Link, Marked, Tracking};
use overterm_kube_gitops::tracking::{Identity, Instance, TrackingId};
use overterm_kube_gitops::workload::Workload;
use overterm_kube_rows::kind::Kind as Listed;
use overterm_kube_rows::table::{Reader, Table};
use overterm_kube_rows::time;
use proptest::prelude::*;
use serde_json::value::to_raw_value;
use serde_json::{Value, json};

const API: Identity =
    Identity { group: "apps", kind: "Deployment", namespace: Some("shop"), name: "api" };

fn deployment() -> Kind {
    Kind::of("apps", "Deployment")
}

/// A list of one row, of whatever kind.
fn list(columns: &[&str], cells: Value, metadata: Value) -> Table {
    let definition = |name: &&str| json!({ "name": name, "type": "string", "format": if *name == "Name" { "name" } else { "" } });
    let answer = json!({
        "kind": "Table", "apiVersion": "meta.k8s.io/v1",
        "columnDefinitions": columns.iter().map(definition).collect::<Vec<_>>(),
        "rows": [{ "cells": cells, "object": { "kind": "PartialObjectMetadata", "metadata": metadata } }],
    });
    let listed = Listed::new("apps", "v1", "deployments", true);
    let reader = Reader::new(&listed, None).keeping(Some(Marked::keep));
    reader.read(answer.to_string().as_bytes(), None).unwrap()
}

fn row_of(metadata: Value, kind: &Kind) -> Marked {
    let table = list(&["Name", "Ready"], json!(["api", "2/2"]), metadata);
    Marked::of_row(&table.rows[0], kind).unwrap()
}

/// The marks in `metadata`, as an object has them and as a row does.
fn marked(metadata: Value) -> Marked {
    let of_object = Marked::of_metadata(&to_raw_value(&metadata).unwrap(), &API);
    let of_row = row_of(with(metadata, json!({ "namespace": "shop" })), &deployment());
    assert_eq!(of_object, of_row);
    of_object
}

fn annotated(annotations: Value) -> Marked {
    marked(json!({ "annotations": annotations }))
}

/// A Deployment's metadata with something secret wherever nothing is read.
fn full() -> Value {
    json!({
        "name": "api", "namespace": "shop", "generation": 7, "resourceVersion": "4711",
        "uid": SECRET, "creationTimestamp": "2026-11-01T10:00:00Z",
        "labels": { "app": SECRET, "app.kubernetes.io/name": "api", "team": SECRET },
        "annotations": {
            "argocd.argoproj.io/tracking-id": "acme-shop-api:apps/Deployment:shop/api",
            "kubectl.kubernetes.io/last-applied-configuration":
                format!(r#"{{"spec":{{"env":[{{"name":"DB_PASSWORD","value":"{SECRET}"}}]}}}}"#),
            "deployment.kubernetes.io/revision": SECRET,
            "acme.example/owner": SECRET,
            "argocd.argoproj.io/sync-wave": "2",
            "argocd.argoproj.io/sync-options": "ServerSideApply=true",
            "link.argocd.argoproj.io/runbook": "https://runbooks.acme.example/checkout",
        },
        "ownerReferences": [{ "kind": SECRET, "name": SECRET }],
        "managedFields": [
            { "manager": "argocd-controller", "operation": "Apply", "time": "2026-11-10T08:00:00Z",
              "fieldsV1": { "f:spec": { "f:env": { SECRET: {} } } } },
            { "manager": "kube-controller-manager", "operation": "Update", "subresource": "status",
              "time": "2026-11-12T09:00:00Z", "fieldsV1": { SECRET: 1 } },
        ],
    })
}

#[test]
fn a_row_keeps_argo_cds_marks_and_nothing_else() {
    let marks = marked(full());
    let id = TrackingId::of("acme-shop-api:apps/Deployment:shop/api").unwrap();
    let expected = Marked {
        tracking: Tracking::Own(id),
        generation: Some(7),
        sync_wave: Some("2".into()),
        sync_options: Some("ServerSideApply=true".into()),
        links: vec![Link {
            name: "runbook".into(),
            address: "https://runbooks.acme.example/checkout".into(),
        }],
        argo_changed: time::parse("2026-11-10T08:00:00Z"),
        ..Default::default()
    };
    assert_eq!(marks, expected);
    assert!(marks.is_argo_marked());

    let table = list(&["Name", "Ready"], json!(["api", "2/2"]), full());
    let row = &table.rows[0];
    let kept: Vec<_> = row.kept().flatten().collect();
    let texts: usize = kept.iter().map(|text| text.len()).sum();
    // What there is of a row is its bytes, and these are all of them.
    let rest = "api2/2shopapp.kubernetes.io/nameapi".len();
    assert_eq!(row.size(), 16 + 4 * (2 + 1 + 2 + row.kept().len()) + rest + texts);
    assert!(!format!("{kept:?}{row:?}").contains(SECRET), "{kept:?}");
    // The version moves with every change of the status, and would move the row.
    assert!(!format!("{kept:?}").contains("4711"), "{kept:?}");
}

#[test]
fn a_list_that_was_not_asked_keeps_no_marks() {
    let answer = json!({
        "kind": "Table", "columnDefinitions": [{ "name": "Name" }],
        "rows": [{ "cells": ["api"], "object": { "metadata": full() } }],
    });
    let listed = Listed::new("apps", "v1", "deployments", true);
    let table = Reader::new(&listed, None).read(answer.to_string().as_bytes(), None).unwrap();
    assert_eq!(Marked::of_row(&table.rows[0], &deployment()), None);
}

#[test]
fn a_mark_is_held_against_what_was_listed() {
    let copied = |metadata: Value, kind: &str| match row_of(metadata, &Kind::of("apps", kind)) {
        Marked { tracking: Tracking::Copied(id), .. } => id.kind,
        other => panic!("{other:?}"),
    };
    // Its ReplicaSet has the Deployment's.
    assert_eq!(copied(full(), "ReplicaSet"), "Deployment");
    // One made from it in another namespace has it too.
    let elsewhere = with(full(), json!({ "namespace": "payments" }));
    assert_eq!(copied(elsewhere, "Deployment"), "Deployment");
    // What the object calls itself doesn't count.
    let lying = with(full(), json!({ "name": "web" }));
    assert!(matches!(row_of(lying, &deployment()).tracking, Tracking::Own(_)));
}

#[test]
fn marks_are_checked_and_have_an_end() {
    let mut annotations = json!({
        "argocd.argoproj.io/tracking-id": "acme:anything",
        "argocd.argoproj.io/installation-id": "Hub B!",
        "helm.sh/hook": "pre-install",
        "argocd.argoproj.io/ignore-healthcheck": "TRUE",
        "argocd.argoproj.io/sync-wave": "\u{202e}1-\u{200b}2\u{2028}\u{e000}",
        "argocd.argoproj.io/sync-options": format!("{}\u{7}", "x".repeat(2_000)),
        "argocd.argoproj.io/compare-options": "\u{200b}",
        "meta.helm.sh/release-name": "api",
    });
    for n in 0..8 {
        let key = format!("link.argocd.argoproj.io/l{n}");
        annotations[key] = json!(format!("https://acme.example/{n}\n"));
    }
    let marks = marked(json!({
        "labels": {
            "argocd.argoproj.io/instance": "Not_Valid_", "app.kubernetes.io/instance": "api",
        },
        "annotations": annotations,
        "deletionTimestamp": "2026-11-14T00:00:00Z",
    }));
    assert_eq!(marks.tracking, Tracking::Unreadable);
    assert_eq!(marks.installation, Installation::Unreadable);
    assert_eq!(marks.argo_instance, None, "Argo CD wouldn't write it");
    assert_eq!(marks.app_instance, Instance::of("api"));
    assert!(marks.is_helms && marks.is_health_ignored && marks.is_deleting);
    assert_eq!(marks.hook.as_deref(), Some("pre-install"));
    assert_eq!(marks.sync_wave.as_deref(), Some("1-2"), "nothing that isn't seen");
    assert_eq!(marks.compare_options, None);
    assert_eq!(marks.sync_options.unwrap().chars().count(), 256);
    let links: Vec<_> = marks.links.iter().map(|link| (&*link.name, &*link.address)).collect();
    assert_eq!(links.len(), 5);
    assert_eq!(links[0], ("l0", "https://acme.example/0"));
    assert_eq!(links[4].0, "l4");

    assert_eq!(marked(json!({})), Marked::default());
    assert!(!Marked::default().is_argo_marked());
}

/// A text that isn't what it should be may be anything, a password too.
#[test]
fn what_is_no_mark_is_not_kept() {
    for (key, value) in [
        ("argocd.argoproj.io/tracking-id", "hunter22"),
        ("argocd.argoproj.io/tracking-id", "acme:apps/Deployment:shop/api\n"),
        ("argocd.argoproj.io/tracking-id", "acme:apps/Deployment:shop/a\u{200b}pi"),
        ("argocd.argoproj.io/installation-id", "Hunter22"),
    ] {
        let kept = Marked::keep(&to_raw_value(&json!({ "annotations": { key: value } })).unwrap());
        assert_eq!(kept.iter().flatten().collect::<Vec<_>>(), [""], "{value:?}");
    }
    let labels = json!({ "labels": { "argocd.argoproj.io/instance": "Hunter22" } });
    assert!(Marked::keep(&to_raw_value(&labels).unwrap()).iter().all(Option::is_none));
}

#[test]
fn an_installation_is_which_argo_cd() {
    let said = |id: Value| annotated(json!({ "argocd.argoproj.io/installation-id": id }));
    let named = |id: &str| Installation::Named(id.into());
    assert_eq!(said(json!("acme.hub_b-2")).installation, named("acme.hub_b-2"));
    assert_eq!(said(json!("h".repeat(63))).installation, named(&"h".repeat(63)));
    for unsaid in [json!(""), json!(null), json!(5)] {
        assert_eq!(said(unsaid).installation, Installation::Unsaid);
    }
    for odd in ["Hub B", "hub\nb", &"h".repeat(64)] {
        assert_eq!(said(json!(odd)).installation, Installation::Unreadable, "{odd:?}");
    }
}

#[test]
fn an_instance_label_alone_is_argo_cds_mark() {
    let marks = marked(json!({ "labels": { "argocd.argoproj.io/instance": "team-a_shop" } }));
    let named = Instance { namespace: Some("team-a".into()), name: "shop".into() };
    assert_eq!(marks.argo_instance, Some(named));
    assert!(marks.is_argo_marked());
    let charts = json!({
        "labels": { "app.kubernetes.io/instance": "shop" },
        "annotations": { "meta.helm.sh/release-name": "shop" },
    });
    let marks = marked(charts);
    assert!(!marks.is_argo_marked() && marks.is_helms && !marks.is_health_ignored);
}

#[test]
fn only_argo_cds_own_changes_say_when_it_changed_it() {
    let changed = |fields: &[(&str, &str)]| {
        let field = |(manager, time): &(&str, &str)| json!({ "manager": manager, "time": time });
        marked(json!({ "managedFields": fields.iter().map(field).collect::<Vec<_>>() }))
            .argo_changed
    };
    let argo = time::parse("2026-11-01T00:00:00Z");
    assert_eq!(
        changed(&[
            ("argocd-controller", "2026-11-01T00:00:00Z"),
            ("argocd-controller", "2026-10-01T00:00:00Z"),
            ("kubectl-edit", "2026-11-05T00:00:00Z"),
            ("kube-controller-manager", "2026-11-06T00:00:00Z"),
            ("kubectl-client-side-apply", "2026-11-07T00:00:00Z"),
            // A person's, from Argo CD's page.
            ("argocd-server", "2026-11-08T00:00:00Z"),
            ("argocd-application-controller", "2026-11-09T00:00:00Z"),
        ]),
        argo
    );
    assert_eq!(changed(&[("argocd-server", "2026-11-05T00:00:00Z")]), None);
    assert_eq!(changed(&[("argocd-controller", "yesterday")]), None);
}

#[test]
fn a_link_loses_what_signs_in() {
    let token = concat!("abcd", "ef0123456789");
    let marks = annotated(json!({
        "link.argocd.argoproj.io/grafana":
            format!("https://fake-user:{token}@grafana.acme.example/d/checkout"),
        "link.argocd.argoproj.io/logs":
            format!("https://logs.acme.example/search?token={token}&q=checkout"),
        "link.argocd.argoproj.io/spaced": format!("https://u:my {token}@x.acme.example/"),
        // In a sentence the address would end at the space. This is no sentence.
        "link.argocd.argoproj.io/whole": format!("https://fake.example {token}@y.acme.example/"),
        "link.argocd.argoproj.io/": "https://acme.example/nameless",
        "link.argocd.argoproj.io/empty": " ",
    }));
    let mut links: Vec<_> = marks.links.iter().map(|link| (&*link.name, &*link.address)).collect();
    assert_eq!(links.pop(), Some(("whole", "https://y.acme.example/")));
    assert_eq!(links[0], ("grafana", "https://grafana.acme.example/d/checkout"));
    assert!(links[1].1.starts_with("https://logs.acme.example/search?token="), "{links:?}");
    assert!(links[1].1.ends_with("&q=checkout"), "{links:?}");
    assert_eq!(links[2..], [("spaced", "https://x.acme.example/")]);
    assert!(!format!("{links:?}").contains(token), "{links:?}");
}

// How an object is, by its cells.

fn cells(kind: &str, cells: &[(&str, &str)]) -> Option<Finding> {
    let group = match kind {
        "Rollout" => "argoproj.io",
        "CronJob" | "Job" => "batch",
        "Ingress" => "networking.k8s.io",
        "HorizontalPodAutoscaler" => "autoscaling",
        "Service" | "PersistentVolumeClaim" | "Pod" => "",
        _ => "apps",
    };
    let (table, columns) = table_of(cells);
    Finding::of_row(&Kind::of(group, kind), &table.rows[0], &columns, false)
}

fn table_of(cells: &[(&str, &str)]) -> (Table, std::sync::Arc<overterm_kube_rows::table::Columns>) {
    let columns: Vec<&str> =
        std::iter::once("Name").chain(cells.iter().map(|(name, _)| *name)).collect();
    let texts: Vec<&str> =
        std::iter::once("api").chain(cells.iter().map(|(_, text)| *text)).collect();
    let table = list(&columns, json!(texts), json!({ "namespace": "shop" }));
    let columns = table.columns.clone();
    (table, columns)
}

/// `Progressing: 2/4 updated`, with `, by its row`, `, at zero` and `, unread`.
fn said(finding: Option<Finding>) -> String {
    let Some(finding) = finding else { return "nothing".into() };
    let mut said = finding.health.map_or("unread".into(), |health| health.to_string());
    said += &format!(": {}", finding.why);
    for (is_so, what) in [(finding.is_from_row, "row"), (finding.is_scaled_to_zero, "zero")] {
        said += &if is_so { format!(", {what}") } else { String::new() };
    }
    said
}

#[test]
fn an_object_by_its_cells() {
    let deployment = |ready, updated, available| {
        let cells = cells(
            "Deployment",
            &[("Ready", ready), ("Up-to-date", updated), ("Available", available)],
        );
        said(cells)
    };
    assert_eq!(deployment("2/2", "2", "2"), "Healthy: 2/2 ready, row");
    assert_eq!(deployment("2/4", "2", "2"), "Progressing: 2/4 updated, row");
    assert_eq!(deployment("1/2", "2", "1"), "Progressing: 1/2 available, row");
    assert_eq!(deployment("1/2", "2", "2"), "Progressing: 1/2 ready, row");
    assert_eq!(deployment("0/0", "0", "0"), "Healthy: scaled to 0, zero");
    assert_eq!(deployment("1/0", "0", "1"), "Healthy: 1/0 ready, row", "it is not down yet");
    assert_eq!(deployment("0/0", "0", "1"), "Healthy: 0/0 ready, row");
    for (kind, given, expected) in [
        ("Deployment", &[][..], "nothing"),
        ("Deployment", &[("Ready", "yes")], "nothing"),
        ("Deployment", &[("Ready", "2/2")], "Healthy: 2/2 ready, row"),
        // Equal counts are those of a rollout that was stopped, too.
        (
            "Rollout",
            &[("Desired", "3"), ("Up-to-date", "3"), ("Available", "3")],
            "unread: its phase isn't read yet",
        ),
        ("StatefulSet", &[("Ready", "0/3")], "Progressing: 0/3 ready, row"),
        ("StatefulSet", &[("Ready", "3/3")], "Healthy: 3/3 ready, row"),
        ("StatefulSet", &[("Ready", "0/0")], "Healthy: scaled to 0, row, zero"),
        ("StatefulSet", &[], "nothing"),
        (
            "DaemonSet",
            &[("Desired", "5"), ("Up-to-date", "5"), ("Available", "3")],
            "Progressing: 3/5 available, row",
        ),
        (
            "DaemonSet",
            &[("Desired", "5"), ("Up-to-date", "4"), ("Available", "3")],
            "Progressing: 4/5 updated, row",
        ),
        ("DaemonSet", &[("Desired", "5")], "Healthy: 5/5 available, row"),
        ("DaemonSet", &[("Ready", "5")], "nothing"),
        ("CronJob", &[], "unread: its last run isn't read yet"),
        ("Job", &[("Status", "Failed")], "Degraded: job failed, row"),
        ("Job", &[("Status", "Complete")], "Healthy: job complete, row"),
        ("Job", &[("Status", "Suspended")], "Suspended: job suspended, row"),
        ("Job", &[("Status", "Running"), ("Completions", "0/1")], "Progressing: job running, row"),
        ("Job", &[("Completions", "1/1")], "Healthy: job complete, row"),
        ("Service", &[("Type", "ClusterIP"), ("External-IP", "<none>")], "Healthy: service"),
        (
            "Service",
            &[("Type", "LoadBalancer"), ("External-IP", "<pending>")],
            "Progressing: load balancer not assigned",
        ),
        ("Service", &[("Type", "LoadBalancer")], "Progressing: load balancer not assigned"),
        (
            "Service",
            &[("Type", "LoadBalancer"), ("External-IP", "203.0.113.7")],
            "Healthy: load balancer assigned",
        ),
        ("Ingress", &[("Address", "")], "Progressing: no address yet"),
        ("Ingress", &[("Address", "198.51.100.4")], "Healthy: address assigned"),
        ("PersistentVolumeClaim", &[("Status", "Bound")], "Healthy: volume claim Bound"),
        ("PersistentVolumeClaim", &[("Status", " Bound ")], "Healthy: volume claim Bound"),
        ("PersistentVolumeClaim", &[("Status", "Pending")], "Progressing: volume claim Pending"),
        ("PersistentVolumeClaim", &[("Status", "Lost")], "Degraded: volume claim Lost"),
        ("PersistentVolumeClaim", &[("Status", "O\u{200b}dd")], "Unknown: volume claim Odd"),
        ("PersistentVolumeClaim", &[], "Unknown: volume claim's phase not said"),
        (
            "HorizontalPodAutoscaler",
            &[("Targets", "cpu: 40%/80%")],
            "Healthy: every target read, row",
        ),
        (
            "HorizontalPodAutoscaler",
            &[("Targets", "cpu: <unknown>/80%")],
            "unread: a target reads <unknown>",
        ),
        ("ReplicaSet", &[("Desired", "1")], "nothing"),
    ] {
        assert_eq!(said(cells(kind, given)), expected, "{kind} {given:?}");
    }
    let hint = cells("Deployment", &[("Ready", "1/2"), ("Up-to-date", "2"), ("Available", "1")]);
    assert!(hint.unwrap().detail.unwrap().contains("pods may be failing"));
}

#[test]
fn what_is_being_deleted_is_never_well() {
    let (table, columns) = table_of(&[("Ready", "2/2")]);
    for kind in [deployment(), Kind::Rollout, Kind::of("acme.example", "Widget")] {
        let finding = Finding::of_row(&kind, &table.rows[0], &columns, true);
        assert_eq!(said(finding), "Progressing: pending deletion");
    }
}

#[test]
fn a_pod_and_a_replica_set_by_their_rows() {
    let pod = |ready: &str, status: &str, restarts: &str| {
        let (table, columns) =
            table_of(&[("Ready", ready), ("Status", status), ("Restarts", restarts)]);
        said(Some(Finding::of_pod(&table.rows[0], &columns)))
    };
    for status in [
        "CrashLoopBackOff",
        "ImagePullBackOff",
        "ErrImagePull",
        "CreateContainerConfigError",
        "Error",
        "OOMKilled",
        "Evicted",
    ] {
        assert_eq!(pod("0/1", status, "0"), format!("Degraded: {status}, row"));
    }
    // It is pending, as Argo CD reads it.
    for status in
        ["Init:CrashLoopBackOff", "Init:0/2", "Pending", "ContainerCreating", "PodInitializing"]
    {
        assert_eq!(pod("0/1", status, "0"), format!("Progressing: {status}, row"));
    }
    for (ready, status, restarts, expected) in [
        ("0/1", "Terminating", "0", "Progressing: terminating, row"),
        ("1/1", "Running", "0", "Healthy: 1/1 ready, row"),
        ("1/1", "Running", "5", "Healthy: 1/1 ready, row"),
        ("1/2", "Running", "0", "Progressing: 1/2 ready, row"),
        ("1/2", "Running", "3 (2m ago)", "Degraded: 1/2 ready after 3 restarts, row"),
        ("0/1", "Running", "1", "Degraded: 0/1 ready after 1 restart, row"),
        ("", "Running", "", "Progressing: not ready, row"),
        ("0/0", "Running", "", "Progressing: 0/0 ready, row"),
        ("0/1", "Completed", "0", "Healthy: completed, row"),
        ("0/1", "", "0", "Unknown: its state isn't said, row"),
        ("0/1", "Od\u{202e}d", "0", "Unknown: Odd, row"),
    ] {
        assert_eq!(pod(ready, status, restarts), expected);
    }
    let set = |cells: &[(&str, &str)]| {
        let (table, columns) = table_of(cells);
        said(Finding::of_replica_set(&table.rows[0], &columns))
    };
    assert_eq!(set(&[("Desired", "2"), ("Ready", "1")]), "Progressing: 1/2 ready, row");
    assert_eq!(set(&[("Desired", "2"), ("Ready", "2")]), "Healthy: 2/2 ready, row");
    assert_eq!(set(&[("Desired", "2")]), "Progressing: 0/2 ready, row");
    assert_eq!(set(&[("Desired", "0"), ("Ready", "0")]), "Healthy: scaled to 0, row, zero");
    assert_eq!(set(&[("Ready", "2")]), "nothing");
}

/// How long it has been so is a time to count from, never a word in a sentence
/// that nobody writes again.
#[test]
fn since_when_it_is_so() {
    let first = Since { at: NOW - 3 * 3_600_000, by: Told::FirstRead };
    let stuck = cells("StatefulSet", &[("Ready", "0/3")]).unwrap().or_since(Some(first));
    assert_eq!((&*stuck.why, stuck.since), ("0/3 ready", Some(first)));
    // Nobody asks it of what is well, nor of what isn't read.
    let well = cells("StatefulSet", &[("Ready", "3/3")]).unwrap().or_since(Some(first));
    assert_eq!(well.since, None);
    assert_eq!(cells("Rollout", &[]).unwrap().or_since(Some(first)).since, None);

    // What was read of its object says nothing of the time, and its row did.
    let object = |observed: i64, ready: i64| {
        let status = json!({ "observedGeneration": observed, "readyReplicas": ready });
        workload("StatefulSet", 2, json!({ "replicas": 3 }), status).finding.unwrap()
    };
    let settled = object(2, 0).or_since(stuck.since);
    assert_eq!((&*settled.why, settled.since), ("0/3 ready", Some(first)));
    let row = Since { at: NOW - 300_000, by: Told::Row };
    assert_eq!(object(1, 3).or_since(well.since.or(Some(row))).since, Some(row));
    // A condition's own time is the best there is.
    let stalled = rolling(2, 1, 1, true).finding.unwrap().or_since(Some(row)).since.unwrap();
    assert_eq!(stalled.by, Told::Condition);
    assert_eq!(Some(stalled.at), time::parse("2026-11-14T09:00:00Z"));
    assert_eq!(stalled.by.to_string(), "since its condition changed");
    // So has one that goes on.
    let status = json!({
        "observedGeneration": 2, "replicas": 2, "updatedReplicas": 1,
        "conditions": [{
            "type": "Progressing", "status": "True", "lastTransitionTime": "2026-11-14T09:00:00Z",
        }],
    });
    let going = workload("Deployment", 2, json!({ "replicas": 2 }), status).finding.unwrap();
    assert_eq!((&*going.why, going.since), ("1/2 updated", Some(stalled)));
}

// How an object is, by itself.

fn workload(kind: &str, generation: i64, spec: Value, status: Value) -> Workload {
    let api_version = match kind {
        "Rollout" => "argoproj.io/v1alpha1",
        "CronJob" | "Job" => "batch/v1",
        "HorizontalPodAutoscaler" => "autoscaling/v2",
        "Service" => "v1",
        _ => "apps/v1",
    };
    let metadata = json!({ "generation": generation });
    let body = json!({ "metadata": metadata, "spec": spec, "status": status });
    let whole = object(api_version, kind, "shop", "api", body);
    Workload::read(whole.to_string().as_bytes()).unwrap().unwrap()
}

fn judged(kind: &str, generation: i64, spec: Value, status: Value) -> String {
    said(workload(kind, generation, spec, status).finding)
}

/// A Deployment of one replica, whose last change was seen.
fn rolling(all: i64, updated: i64, available: i64, is_stalled: bool) -> Workload {
    let mut conditions = vec![json!({ "type": "Available", "status": "True" })];
    if is_stalled {
        conditions.push(json!({
            "type": "Progressing", "status": "False", "reason": "ProgressDeadlineExceeded",
            "lastTransitionTime": "2026-11-14T09:00:00Z",
            "message": "ReplicaSet \"api-7f\" has timed out progressing.",
        }));
    }
    let status = json!({
        "observedGeneration": 2, "replicas": all, "updatedReplicas": updated,
        "availableReplicas": available, "conditions": conditions,
    });
    workload("Deployment", 2, json!({ "replicas": 1 }), status)
}

/// One replica, and a new pod that never starts: the old one still serves, so
/// every cell of its row is well.
#[test]
fn a_rollout_that_is_stuck_is_seen_in_the_object() {
    let row = cells("Deployment", &[("Ready", "1/1"), ("Up-to-date", "1"), ("Available", "1")]);
    assert_eq!(said(row), "Healthy: 1/1 ready, row");
    let stuck = rolling(2, 1, 1, false).finding;
    assert_eq!(said(stuck), "Progressing: 1 old replica pending termination");
    let stalled = rolling(2, 1, 1, true).finding;
    assert_eq!(said(stalled.clone()), "Degraded: rollout stalled (ProgressDeadlineExceeded)");
    assert_eq!(
        stalled.unwrap().detail.unwrap(),
        "ReplicaSet \"api-7f\" has timed out progressing."
    );
}

#[test]
fn a_deployment_by_argo_cds_rule() {
    let judged = |generation, spec, status| judged("Deployment", generation, spec, status);
    let status = |observed: i64, all: i64, updated: i64, available: i64| {
        json!({
            "observedGeneration": observed, "replicas": all, "updatedReplicas": updated,
            "availableReplicas": available,
        })
    };
    let of = |replicas: i64| json!({ "replicas": replicas });
    let paused = json!({ "replicas": 1, "paused": true });
    assert_eq!(judged(3, paused, status(2, 1, 1, 1)), "Suspended: rollout paused");
    let resumed = json!({ "replicas": 1, "paused": false });
    assert_eq!(judged(2, resumed, status(2, 1, 1, 1)), "Healthy: 1/1 available");
    assert_eq!(
        judged(3, of(1), status(2, 1, 1, 1)),
        "Progressing: waiting for the rollout to be observed"
    );
    assert_eq!(judged(2, of(4), status(2, 4, 2, 2)), "Progressing: 2/4 updated");
    assert_eq!(
        judged(2, of(2), status(2, 4, 2, 2)),
        "Progressing: 2 old replicas pending termination"
    );
    assert_eq!(judged(2, of(2), status(2, 2, 2, 1)), "Progressing: 1/2 available");
    assert_eq!(judged(2, of(1), status(2, 1, 1, 1)), "Healthy: 1/1 available");
    assert_eq!(judged(2, of(0), status(2, 0, 0, 0)), "Healthy: scaled to 0, zero");
    // It is scaled down, and all it has are new ones.
    assert_eq!(judged(2, of(2), status(2, 3, 3, 3)), "Healthy: 3/2 available");
    let unseen = json!({ "replicas": 1, "updatedReplicas": 1, "availableReplicas": 1 });
    assert_eq!(
        judged(1, of(1), unseen),
        "Progressing: waiting for the rollout to be observed",
        "it never looked"
    );
    // One, where nobody says how many.
    assert_eq!(judged(0, json!({}), json!({})), "Progressing: 0/1 updated");
    assert_eq!(judged(0, json!(null), json!(null)), "Progressing: 0/1 updated");
}

#[test]
fn a_stateful_set_and_a_daemon_set_by_argo_cds_rules() {
    let set = |spec: Value, status: Value| {
        judged("StatefulSet", 1, with(json!({ "replicas": 3 }), spec), status)
    };
    let seen = |status: Value| with(json!({ "observedGeneration": 1, "readyReplicas": 3 }), status);
    let rolling = |partition: i64| {
        json!({ "updateStrategy": {
            "type": "RollingUpdate", "rollingUpdate": { "partition": partition },
        } })
    };
    let moving = json!({ "currentRevision": "a", "updateRevision": "b" });
    for (spec, status, expected) in [
        (
            json!({}),
            json!({ "observedGeneration": 0, "readyReplicas": 3 }),
            "Progressing: waiting for the update to be observed",
        ),
        (json!({}), json!({}), "Progressing: waiting for the update to be observed"),
        // As long as it may be, it is never Degraded.
        (json!({}), seen(json!({ "readyReplicas": 0 })), "Progressing: 0/3 ready"),
        (
            rolling(2),
            seen(json!({ "updatedReplicas": 1 })),
            "Healthy: partitioned roll out complete",
        ),
        (
            rolling(1),
            seen(json!({ "updatedReplicas": 1 })),
            "Progressing: 1/2 updated (partitioned)",
        ),
        // What the server writes for whoever asks for no partition.
        (rolling(0), seen(json!({ "updatedReplicas": 3 })), "Healthy: 3/3 ready"),
        (rolling(0), seen(json!({ "updatedReplicas": 2 })), "Progressing: 2/3 updated"),
        (
            with(rolling(0), json!({ "replicas": 0 })),
            seen(json!({ "readyReplicas": 0 })),
            "Healthy: scaled to 0, zero",
        ),
        (
            json!({ "updateStrategy": { "type": "OnDelete" } }),
            seen(moving.clone()),
            "Healthy: 3/3 ready (OnDelete)",
        ),
        (
            json!({ "updateStrategy": { "type": "OnDelete", "rollingUpdate": { "partition": 1 } } }),
            seen(json!({})),
            "Healthy: 3/3 ready (OnDelete)",
        ),
        (json!({}), seen(moving), "Progressing: rolling update not complete"),
        (json!({}), seen(json!({})), "Healthy: 3/3 ready"),
    ] {
        assert_eq!(set(spec.clone(), status.clone()), expected, "{spec} {status}");
    }

    let never_seen =
        judged("StatefulSet", 0, json!({ "replicas": 1 }), json!({ "readyReplicas": 1 }));
    assert_eq!(never_seen, "Progressing: waiting for the update to be observed");

    let daemon = |spec: Value, updated: i64, available: i64, observed: i64| {
        let status = json!({
            "observedGeneration": observed, "desiredNumberScheduled": 4,
            "updatedNumberScheduled": updated, "numberAvailable": available,
        });
        judged("DaemonSet", 2, spec, status)
    };
    let on_delete = json!({ "updateStrategy": { "type": "OnDelete" } });
    assert_eq!(daemon(json!({}), 4, 3, 2), "Progressing: 3/4 available");
    assert_eq!(daemon(json!({}), 2, 3, 2), "Progressing: 2/4 updated");
    assert_eq!(daemon(json!({}), 4, 4, 2), "Healthy: 4/4 available");
    assert_eq!(daemon(on_delete, 0, 0, 2), "Healthy: OnDelete");
    assert_eq!(daemon(json!({}), 4, 4, 1), "Progressing: waiting for the update to be observed");
}

#[test]
fn a_cron_job_and_a_job_by_argo_cds_rules() {
    let cron = |spec: Value, status: Value| judged("CronJob", 1, spec, status);
    let (run, before) = ("2026-11-14T06:00:00Z", "2026-11-13T06:00:00Z");
    let failed = json!({ "lastScheduleTime": run, "lastSuccessfulTime": before });
    for (status, expected) in [
        (json!(null), "Progressing: not run yet"),
        (json!({}), "Healthy: not run yet"),
        (json!({ "lastScheduleTime": run }), "Healthy: never succeeded yet"),
        // Only a person ran it.
        (json!({ "lastSuccessfulTime": run }), "Healthy: not run yet"),
        (failed.clone(), "Degraded: last run of CronJob api failed"),
        (
            json!({ "lastScheduleTime": run, "lastSuccessfulTime": run }),
            "Healthy: last run succeeded",
        ),
        (
            with(failed.clone(), json!({ "active": [{ "name": SECRET }] })),
            "Healthy: a run is going",
        ),
        (with(failed.clone(), json!({ "active": [] })), "Degraded: last run of CronJob api failed"),
    ] {
        assert_eq!(cron(json!({}), status.clone()), expected, "{status}");
    }
    assert_eq!(cron(json!({ "suspend": true }), failed.clone()), "Healthy: suspended");
    let since = workload("CronJob", 1, json!({}), failed).finding.unwrap().since;
    assert_eq!(since, Some(Since { at: time::parse(run).unwrap(), by: Told::LastRun }));

    let job = |conditions: Value| {
        judged("Job", 1, json!({}), json!({ "active": 1, "conditions": conditions }))
    };
    let is = |kind: &str| {
        json!([{ "type": "SuccessCriteriaMet", "status": "True" },
                                 { "type": kind, "status": "True" }])
    };
    assert_eq!(job(json!([])), "Progressing: job running");
    assert_eq!(job(is("Failed")), "Degraded: job failed");
    assert_eq!(job(is("Suspended")), "Suspended: job suspended");
    assert_eq!(job(is("Complete")), "Healthy: job complete");
    // It was resumed.
    assert_eq!(
        job(json!([{ "type": "Suspended", "status": "False" }])),
        "Progressing: job running"
    );
}

#[test]
fn an_autoscaler_by_argo_cds_rule() {
    let of = |conditions: &[(&str, &str, &str)]| {
        let condition = |(kind, status, reason): &(&str, &str, &str)| json!({ "type": kind, "status": status, "reason": reason });
        let conditions: Vec<_> = conditions.iter().map(condition).collect();
        judged("HorizontalPodAutoscaler", 0, json!({}), json!({ "conditions": conditions }))
    };
    let able = ("AbleToScale", "True", "ReadyForNewScale");
    assert_eq!(
        of(&[able, ("ScalingActive", "False", "FailedGetResourceMetric")]),
        "Degraded: metrics unavailable (FailedGetResourceMetric)"
    );
    assert_eq!(
        of(&[("AbleToScale", "False", "FailedGetScale")]),
        "Degraded: can't scale (FailedGetScale)"
    );
    assert_eq!(of(&[able, ("ScalingActive", "True", "ValidMetricFound")]), "Healthy: scaling");
    assert_eq!(of(&[("ScalingLimited", "True", "TooFewReplicas")]), "Healthy: scaling");
    assert_eq!(of(&[("AbleToScale", "False", "BackoffBoth")]), "Progressing: waiting to scale");
}

/// The controller's own word, for equal counts are those of a canary that was
/// stopped, too.
#[test]
fn an_argo_rollout_is_as_its_phase_says() {
    let rollout = |generation, phase: Value, observed: Value| {
        let status = json!({ "phase": phase, "observedGeneration": observed });
        judged("Rollout", generation, json!({}), status)
    };
    for (phase, expected) in [
        (json!("Healthy"), "Healthy: rollout healthy"),
        (json!("Degraded"), "Degraded: rollout degraded"),
        (json!("Paused"), "Suspended: rollout paused"),
        (json!("Progressing"), "Progressing: rollout progressing"),
        (json!("O\u{202e}dd"), "Unknown: rollout phase Odd"),
        (json!(null), "Progressing: rollout not yet reported"),
    ] {
        assert_eq!(rollout(3, phase, json!("3")), expected);
    }
    let unseen = "Progressing: waiting for the rollout to be observed";
    assert_eq!(rollout(4, json!("Healthy"), json!("3")), unseen);
    assert_eq!(rollout(4, json!("Healthy"), json!(3)), unseen);
    assert_eq!(rollout(2, json!("Healthy"), json!("3")), unseen, "nor is it this one's");
    assert_eq!(rollout(0, json!("Healthy"), json!("3")), "Healthy: rollout healthy");
    // Old versions wrote a hash there.
    assert_eq!(rollout(4, json!("Healthy"), json!("7d9f8c6b5")), "Healthy: rollout healthy");
}

#[test]
fn what_is_deleted_and_what_has_no_rule() {
    let deleted = json!({ "metadata": { "deletionTimestamp": ago(5) }, "status": {} });
    for (version, kind) in [("apps/v1", "Deployment"), ("v1", "Service")] {
        let whole = object(version, kind, "shop", "api", deleted.clone());
        let read = Workload::read(whole.to_string().as_bytes()).unwrap().unwrap();
        assert_eq!(said(read.finding), "Progressing: pending deletion");
    }
    assert_eq!(judged("Service", 0, json!({}), json!({})), "nothing");
    for none in ["{}", "null", r#"{"kind":"Deployment"}"#, r#"{"metadata":{"name":"x"}}"#] {
        assert_eq!(Workload::read(none.as_bytes()).unwrap(), None);
    }
    let fault = Workload::read(b"{\"kind\": hunter22").unwrap_err().to_string();
    assert!(!fault.contains("hunter22"), "{fault}");
}

/// A pod's template, with something secret wherever a real one may have it.
fn template(images: &[&str]) -> Value {
    let container = |image: &&str| {
        json!({
            "name": SECRET, "image": image, "args": [SECRET], "command": [SECRET],
            "env": [{ "name": "TOKEN", "value": SECRET }], "envFrom": [{ "prefix": SECRET }],
            "livenessProbe": { "exec": { "command": [SECRET] } },
        })
    };
    json!({
        "metadata": { "annotations": { "x": SECRET }, "labels": { "build": SECRET } },
        "spec": {
            "containers": images.iter().map(container).collect::<Vec<_>>(),
            "initContainers": [container(&SECRET)],
            "volumes": [{ "name": SECRET, "csi": { "volumeAttributes": { "k": SECRET } } }],
        },
    })
}

#[test]
fn a_workload_keeps_what_its_rule_reads_and_nothing_else() {
    let message = format!(
        "progress deadline exceeded token={} {}{SECRET}",
        concat!("glp", "at-abcdefghij0123456789"),
        "m ".repeat(300)
    );
    let image = "registry.acme.example/shop/api:4.12.0";
    let whole = json!({
        "apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": {
            "name": "api\u{202e}", "namespace": "shop", "generation": 3, "resourceVersion": "9",
            "annotations": { "kubectl.kubernetes.io/last-applied-configuration": SECRET },
            "labels": { "team": SECRET },
        },
        "spec": {
            "replicas": 1, "template": template(&[image, "fluent-bit:3"]),
            "strategy": { "rollingUpdate": { "maxSurge": SECRET } },
            "selector": {
                "matchLabels": { "app": "api" },
                "matchExpressions": [{ "key": "tier", "operator": "In", "values": ["api", "web"] }],
            },
        },
        "status": { "observedGeneration": 3, "conditions": [{
            "type": "Progressing", "status": "False", "reason": "ProgressDeadlineExceeded",
            "message": message,
        }] },
    });
    let read = Workload::read(whole.to_string().as_bytes()).unwrap().unwrap();
    assert_eq!((&*read.name, read.namespace.as_deref()), ("api", Some("shop")));
    assert_eq!((read.version.as_deref(), read.generation), (Some("9"), Some(3)));
    assert_eq!(read.images, [image, "fluent-bit:3"]);
    let pods = read.pods.as_ref().unwrap().label.as_deref();
    assert_eq!(pods, Some("app=api,tier in (api,web)"));
    assert_eq!(read.stands_for, None);
    let detail = read.finding.as_ref().unwrap().detail.as_deref().unwrap();
    assert!(detail.starts_with("progress deadline exceeded token="), "{detail}");
    assert!(detail.chars().count() <= 300 && !detail.contains("abcdefghij"), "{detail}");
    assert!(!format!("{read:?}").contains(SECRET), "{read:?}");
}

#[test]
fn a_cron_jobs_images_and_what_a_rollout_stands_for() {
    let spec =
        json!({ "jobTemplate": { "spec": { "template": template(&["acme/indexer:2.3.1"]) } } });
    let cron = workload("CronJob", 0, spec, json!({}));
    assert_eq!(cron.images, ["acme/indexer:2.3.1"]);
    assert!(!format!("{cron:?}").contains(SECRET), "{cron:?}");

    let stands_for = |kind: &str, of: Value| {
        workload(kind, 0, json!({ "workloadRef": of }), json!({})).stands_for
    };
    let api = || json!({ "apiVersion": "apps/v1", "kind": "Deployment", "name": "api" });
    assert_eq!(stands_for("Rollout", api()).as_deref(), Some("api"));
    assert_eq!(stands_for("Deployment", api()), None);
    // It may stand for a template, which runs nothing.
    assert_eq!(stands_for("Rollout", with(api(), json!({ "kind": "PodTemplate" }))), None);
    // It ends in a path.
    assert_eq!(stands_for("Rollout", with(api(), json!({ "name": "../secrets/x" }))), None);

    let many = vec!["acme/api:1"; 500];
    let long = format!("acme/{}", "x".repeat(600));
    let images = |images: &[&str]| {
        workload("Deployment", 0, json!({ "template": template(images) }), json!({})).images
    };
    assert_eq!(images(&many).len(), 20);
    assert_eq!(images(&[&long, "acme/api:1"]), ["acme/api:1"], "a part of it is another");
}

#[test]
fn a_kind_is_what_a_rule_is_known_for() {
    let kinds = [
        ("apps", "Deployment", "Deploy"),
        ("argoproj.io", "Rollout", "Rollout"),
        ("apps", "StatefulSet", "STS"),
        ("apps", "DaemonSet", "DS"),
        ("batch", "CronJob", "CronJob"),
        ("batch", "Job", "Job"),
        ("", "Service", "Svc"),
        ("networking.k8s.io", "Ingress", "Ing"),
        ("", "PersistentVolumeClaim", "PVC"),
        ("autoscaling", "HorizontalPodAutoscaler", "HPA"),
        ("acme.example", "Widget", "Widget"),
    ];
    let read: Vec<Kind> = kinds.iter().map(|(group, kind, _)| Kind::of(group, kind)).collect();
    assert!(read.is_sorted(), "in the order they are shown");
    for ((group, name, short), kind) in kinds.iter().zip(&read) {
        assert_eq!((kind.group(), kind.name(), kind.short()), (*group, *name, *short));
    }
    // Another's Deployment is none.
    assert!(matches!(Kind::of("acme.example", "Deployment"), Kind::Other { .. }));
    assert_eq!(read.iter().filter(|kind| kind.is_workload()).count(), 6);
    assert_eq!(read.iter().filter(|kind| kind.may_hide()).count(), 4);
    assert!(Health::ALL.is_sorted());
    let states = Health::ALL.map(|health| format!("{health} {}", health.state()));
    let listed = [
        "Healthy Ready",
        "Suspended Paused",
        "Progressing Progressing",
        "Missing Unknown",
        "Degraded Failed",
        "Unknown Unknown",
    ];
    assert_eq!(states, listed);
}

fn any_json() -> impl Strategy<Value = Value> {
    let word = prop::sample::select(vec![
        "Progressing",
        "True",
        "False",
        "Healthy",
        "In",
        "2/3",
        "-1",
        "acme:apps/Deployment:shop/api",
        "2026-11-14T09:00:00Z",
        "argocd-controller",
        "\u{202e}",
        "RollingUpdate",
        "Skip,",
        "",
    ]);
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<f64>().prop_map(Value::from),
        word.prop_map(Value::from),
        ".{0,20}".prop_map(Value::from),
    ];
    let key = prop::sample::select(vec![
        "type",
        "status",
        "reason",
        "message",
        "lastTransitionTime",
        "conditions",
        "replicas",
        "readyReplicas",
        "updatedReplicas",
        "availableReplicas",
        "observedGeneration",
        "active",
        "partition",
        "rollingUpdate",
        "updateStrategy",
        "template",
        "spec",
        "containers",
        "image",
        "selector",
        "matchLabels",
        "matchExpressions",
        "key",
        "operator",
        "values",
        "workloadRef",
        "kind",
        "name",
        "labels",
        "annotations",
        "managedFields",
        "manager",
        "time",
        "generation",
        "argocd.argoproj.io/tracking-id",
        "argocd.argoproj.io/installation-id",
        "argocd.argoproj.io/hook",
        "helm.sh/hook",
        "argocd.argoproj.io/sync-wave",
        "argocd.argoproj.io/instance",
        "app.kubernetes.io/instance",
        "link.argocd.argoproj.io/a",
        "link.argocd.argoproj.io/b",
        "phase",
        "desiredNumberScheduled",
    ]);
    leaf.prop_recursive(5, 60, 8, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Value::from),
            prop::collection::btree_map(key.clone(), inner, 0..8).prop_map(|map| map
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect()),
        ]
    })
}

proptest! {
    /// `marked` holds the two ways to read them against each other.
    #[test]
    fn a_row_and_its_object_say_the_same(metadata in any_json()) {
        if metadata.is_object() {
            marked(metadata);
        }
    }

    #[test]
    fn nothing_makes_it_panic(
        spec in any_json(), status in any_json(), generation in any::<i64>(), kind in 0usize..8,
        cell in ".{0,30}", other in "-?[0-9]{0,20}/-?[0-9]{0,20}",
    ) {
        let kinds = [
            "Deployment", "Rollout", "StatefulSet", "DaemonSet", "CronJob", "Job", "Service",
            "HorizontalPodAutoscaler",
        ];
        workload(kinds[kind], generation, spec, status);
        for text in [&*cell, &*other] {
            let given = ["Ready", "Status", "Desired", "Available", "Targets", "Restarts"];
            let given: Vec<_> = given.iter().map(|name| (*name, text)).collect();
            cells(kinds[kind], &given);
            let (table, columns) = table_of(&given);
            Finding::of_pod(&table.rows[0], &columns);
            Finding::of_replica_set(&table.rows[0], &columns);
        }
    }
}
