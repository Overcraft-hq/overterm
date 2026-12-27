use serde_json::json;

use super::compare::elsewhere;
use super::*;

fn object(kind: &str) -> Object {
    Object::of(json!({ "kind": kind, "apiVersion": "apps/v1",
        "metadata": { "name": "web", "namespace": "shop", "uid": "u" },
        "spec": { "selector": { "matchLabels": { "app": "web" } } } }))
    .unwrap()
}

fn set(number: &str, minute: u8, image: &str, more: Value) -> Value {
    json!({ "metadata": { "name": format!("web-{number}"), "ownerReferences": [{ "uid": "u" }],
            "creationTimestamp": format!("2026-01-01T00:{minute:02}:00Z"),
            "annotations": { "deployment.kubernetes.io/revision": number,
                "deployment.kubernetes.io/revision-history": more["was"] } },
        "spec": { "template": {
            "metadata": { "labels": { "app": "web", "pod-template-hash": number },
                "annotations": { "kubectl.kubernetes.io/restartedAt": more["at"] } },
            "spec": { "containers": [{ "name": "web", "image": image, "env": more["env"] }] } } } })
}

fn history(kind: &str, sets: Value, events: Value) -> History {
    let (object, mut reads) = (object(kind), Reads::default());
    let source = Source::ReplicaSets;
    let list = json!({ "items": sets }).to_string();
    reads.revisions(source, &object, Ok(list.as_bytes()));
    let list = json!({ "items": events }).to_string();
    reads.warnings("Pod", &object, Ok(list.as_bytes()));
    reads.events(Err("forbidden"));
    reads.history(source, &object)
}

fn said(history: &History) -> Vec<(&str, &str)> {
    history.entries.iter().map(|it| (&*it.title, it.detail.as_deref().unwrap_or(""))).collect()
}

#[test]
fn a_revision_says_what_is_new_in_it() {
    let env = |value: &str| json!([{ "name": "LOG", "value": value }]);
    let sets = json!([
        set("4", 1, "web:1", json!({ "was": "1", "at": "t", "env": env("a") })),
        set("2", 2, "web:1", json!({ "at": "t", "env": env("a") })),
        set("3", 3, "web:2", json!({ "at": "t", "env": env("b") })),
        set("1", 1, "web:1", json!({ "env": env("a") })),
        { "metadata": { "name": "other-1", "ownerReferences": [{ "uid": "x" }],
            "annotations": { "deployment.kubernetes.io/revision": "9" } } },
    ]);
    let history = history("Deployment", sets, json!([]));
    let entries = said(&history);
    assert_eq!(
        entries,
        [
            ("Rolled back: revision 4", "The template of revision 1 again · web: web:1"),
            (
                "Revision 3: image changed",
                "web: web:1 → web:2 · also spec.containers[web].env[LOG].value"
            ),
            ("Restarted: revision 2", "kubectl rollout restart (restartedAt t)"),
            ("Revision 1", "web: web:1"),
        ]
    );
    // The ReplicaSet was there before what came between.
    assert!(history.entries[0].is_about && !history.entries[1].is_about);
    assert_eq!(history.entries[0].time, history.entries[1].time);
    assert_eq!(history.notes, ["Its events couldn't be read: forbidden"]);
}

#[test]
fn warnings_are_of_its_own_pods_only() {
    let event = |name: &str| {
        json!({ "metadata": { "uid": name }, "type": "Warning", "reason": "BackOff", "message": "m",
            "involvedObject": { "kind": "Pod", "name": name } })
    };
    let names = ["web-1-abcde", "web-1-abcdef", "web-2-abcde", "web-abcde", "web-1"];
    let events: Vec<_> = names.iter().map(|it| event(it)).collect();
    let sets = json!([set("1", 1, "web:1", json!({}))]);
    let history = history("Deployment", sets, events.into());
    assert_eq!(said(&history)[1..], [("BackOff", "pod/web-1-abcde: m")]);
    let none = HashSet::new();
    let event = |name: &str| Event { kind: "Pod".into(), name: name.into(), ..Event::default() };
    assert!(owns("StatefulSet", "db", &none, &event("db-10")));
    assert!(!owns("StatefulSet", "db", &none, &event("db-a")));
    assert!(owns("DaemonSet", "db", &none, &event("db-a2b3c")));
}

#[test]
fn a_rollouts_steps_are_told_from_scaling() {
    let event = |id: &str, set: &str, at: i64| Event {
        id: id.into(),
        reason: "ScalingReplicaSet".into(),
        message: format!("Scaled up replica set {set} from 0 to 1"),
        last: Some(at),
        ..Event::default()
    };
    let hour = 3_600_000;
    let events =
        [event("1", "web-2", hour), event("2", "web-1", hour + 1), event("3", "web-2", 9 * hour)];
    let mut entries = Vec::new();
    told("Deployment", &events, Some("web-2"), &mut entries);
    let titles: Vec<_> = entries.iter().map(|it| &*it.title).collect();
    assert_eq!(titles, ["Rollout step", "Rollout step", "Scaled"]);
}

#[test]
fn any_other_kind_tells_who_wrote_it() {
    let object = Object::of(json!({ "kind": "ConfigMap", "apiVersion": "v1", "metadata": {
        "name": "web", "creationTimestamp": "2026-01-01T00:00:00Z", "managedFields": [
            { "manager": "helm", "operation": "Apply", "time": "2026-01-02T00:00:00Z",
              "fieldsV1": { "f:data": { "f:URL": {} } } },
            { "manager": "kubelet", "operation": "Update", "subresource": "status" },
        ] }, "data": { "URL": "hunter22" } }))
    .unwrap();
    let history = Reads::default().history(Source::Writers, &object);
    assert_eq!(
        said(&history),
        [
            ("Applied by helm", "Its fields: data.URL"),
            ("Created", "configmap/web"),
            ("Status updated by kubelet", ""),
        ]
    );
    assert!(!format!("{history:?}").contains("hunter22"));
}

#[test]
fn a_password_that_changed_says_so_and_not_what_it_is() {
    let env = |value: &str| {
        json!({ "env": [
        { "name": "DB_PASSWORD", "value": value }, { "name": "API_TOKEN", "value": "ghp_fake" },
        { "name": "LOG", "value": value.len().to_string() } ] })
    };
    let list = json!({ "items": [
        set("1", 1, "web:1", env("hunter22")), set("2", 2, "web:1", env("hunter2222")) ] });
    let all = Revision::all(Source::ReplicaSets, &list, Some("u"));
    let lines = compare(Some(&all[0]), &all[1]);
    let changed: Vec<_> = lines
        .iter()
        .filter(|it| matches!(it.change, Change::Added | Change::Removed))
        .map(|it| it.text.trim())
        .collect();
    assert_eq!(
        changed,
        ["value: •••••• (before)", "value: •••••• (after)", "value: \"8\"", "value: \"10\""]
    );
    let all_added = compare(None, &all[0]);
    let text = format!("{lines:?}{all_added:?}");
    assert!(!text.contains("hunter") && !text.contains("ghp_fake"), "{text}");
}

#[test]
fn the_same_object_elsewhere_differs_in_what_is_meant_only() {
    let of = |namespace: &str, replicas: u32, password: &str| {
        Object::of(json!({ "apiVersion": "apps/v1", "kind": "Deployment",
            "metadata": { "name": "web", "namespace": namespace, "uid": namespace,
                "resourceVersion": namespace, "generation": replicas,
                "ownerReferences": [{ "name": "shop", "uid": namespace }] },
            "spec": { "replicas": replicas, "template": { "spec": { "containers": [{ "name": "web",
                "env": [{ "name": "DB_PASSWORD", "value": password }] }] } } },
            "status": { "readyReplicas": replicas } }))
        .unwrap()
    };
    let lines = elsewhere(&of("shop", 2, "hunter22"), &of("tools", 2, "hunter22"));
    assert!(lines.is_empty(), "{lines:?}");
    let lines = elsewhere(&of("shop", 2, "hunter22"), &of("tools", 3, "ghp_fake"));
    let changed = lines.iter().filter(|it| matches!(it.change, Change::Added | Change::Removed));
    let changed: Vec<_> = changed.map(|it| it.text.trim()).collect();
    assert_eq!(changed.len(), 4, "{changed:?}");
    assert!(changed.contains(&"replicas: 2") && changed.contains(&"replicas: 3"));
    let all = format!("{lines:?}");
    assert!(!all.contains("hunter22") && !all.contains("ghp_fake"), "{all}");
}
