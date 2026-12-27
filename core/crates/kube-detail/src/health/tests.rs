use std::time::Duration;

use overterm_kube_fake::api::{Api, Group, acme, resource, version};
use overterm_kube_rows::cluster::Cluster;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::wire::{Heard, Now, Step};
use proptest::prelude::*;
use serde_json::{Value, json};

use super::report::{Checkup, Report};
use super::*;

/// 2026-11-03T12:00:00Z.
const CLOCK: i64 = 1_793_707_200_000;

fn now() -> Now {
    Now { since: Duration::from_secs(1), clock: CLOCK }
}

fn found(object: &Value) -> Vec<(&'static str, String)> {
    of(object, CLOCK).into_iter().map(|it| (it.check.code(), it.sentence)).collect()
}

fn codes(object: &Value) -> Vec<&'static str> {
    found(object).into_iter().map(|it| it.0).collect()
}

/// A container that nothing is wrong with.
fn good() -> Value {
    json!({ "name": "web", "image": "acme/web:1.2", "readinessProbe": {}, "livenessProbe": {},
        "resources": { "requests": { "cpu": "1" }, "limits": { "memory": "1Gi" } } })
}

fn object(version: &str, kind: &str, name: &str, more: Value) -> Value {
    let mut all = json!({ "apiVersion": version, "kind": kind,
        "metadata": { "name": name, "namespace": "shop", "uid": format!("{kind}-{name}") } });
    for (key, value) in more.as_object().unwrap() {
        if key == "metadata" {
            for (key, value) in value.as_object().unwrap() {
                all["metadata"][key] = value.clone();
            }
        } else {
            all[key] = value.clone();
        }
    }
    all
}

fn workload(kind: &str, container: Value) -> Value {
    object(
        "apps/v1",
        kind,
        "web",
        json!({ "spec": { "template": { "spec": {
        "containers": [container] } } } }),
    )
}

#[test]
fn a_container_is_told_what_it_lacks() {
    assert_eq!(codes(&workload("Deployment", good())), [""; 0]);
    let bare = json!({ "name": "web", "image": "registry.acme.example:5000/web" });
    let deployment = workload("Deployment", bare.clone());
    assert_eq!(codes(&deployment), ["K101", "K102", "K103", "K104", "K105"]);
    assert!(found(&deployment)[4].1.contains("runs registry.acme.example:5000/web: not a version"));
    // What ends by itself needs no probe.
    let job = object(
        "batch/v1",
        "Job",
        "sum",
        json!({ "spec": { "template": { "spec": {
        "containers": [bare] } } } }),
    );
    assert_eq!(codes(&job), ["K103", "K104", "K105"]);
    for (image, is) in [
        ("web", true),
        ("web:latest", true),
        ("web:1", false),
        ("web@sha256:0", false),
        ("web:latest@sha256:0", false),
    ] {
        assert_eq!(is_latest(image), is, "{image}");
    }
}

#[test]
fn a_pods_containers_are_its_makers_to_answer_for() {
    let pod = |owner: Value| {
        object(
            "v1",
            "Pod",
            "web-1",
            json!({
            "metadata": { "ownerReferences": [owner] },
            "spec": { "containers": [{ "name": "web", "image": "web:1" }] } }),
        )
    };
    let owner = |version: &str, kind: &str| json!({ "apiVersion": version, "kind": kind, "name": "web", "controller": true });
    assert_eq!(codes(&pod(owner("apps/v1", "ReplicaSet"))), [""; 0]);
    let own = codes(&pod(owner("argoproj.io/v1alpha1", "Rollout")));
    assert_eq!(own, ["K101", "K102", "K103", "K104"]);
}

#[test]
fn restarts_of_the_last_hour_and_a_long_wait() {
    let pod = object(
        "v1",
        "Pod",
        "web-1",
        json!({
        "metadata": { "creationTimestamp": "2026-11-03T11:30:00Z" },
        "spec": { "containers": [good()] },
        "status": { "phase": "Pending",
            "conditions": [{ "type": "PodScheduled", "status": "False",
                "message": "0/3 nodes are available: insufficient cpu" }],
            "containerStatuses": [
                { "name": "web", "restartCount": 3, "lastState": { "terminated": {
                    "reason": "OOMKilled", "finishedAt": "2026-11-03T11:50:00Z" } } },
                { "name": "old", "restartCount": 9, "lastState": { "terminated": {
                    "reason": "Error", "finishedAt": "2026-11-03T09:50:00Z" } } }] } }),
    );
    let all = found(&pod);
    assert_eq!(all.iter().map(|it| it.0).collect::<Vec<_>>(), ["K501", "K502"]);
    let restarted = &all[0].1;
    assert!(restarted.starts_with("container web restarted 3 times, last OOMKilled, the last "));
    assert_eq!(all[1].1, "Pending for 30m: 0/3 nodes are available: insufficient cpu");
}

#[test]
fn budgets_quotas_and_autoscalers() {
    let budget = |allowed: i64, expected: i64| {
        object(
            "policy/v1",
            "PodDisruptionBudget",
            "web",
            json!({ "status": {
            "disruptionsAllowed": allowed, "expectedPods": expected, "currentHealthy": 2 } }),
        )
    };
    assert_eq!(
        found(&budget(0, 3)),
        [("K401", "allows no disruption, 2 of 3 pods healthy: a node can't be drained".into())]
    );
    assert_eq!(codes(&budget(0, 0)), [""; 0], "a budget of no pod holds nobody up");
    let quota = object(
        "v1",
        "ResourceQuota",
        "all",
        json!({ "status": {
        "hard": { "requests.cpu": "2", "pods": "10", "odd": "x" },
        "used": { "requests.cpu": "2000m", "pods": "9" } } }),
    );
    assert_eq!(
        found(&quota),
        [("K403", "exhausted: requests.cpu 2000m of 2 — what needs more is refused".into())]
    );
    let autoscaler = |now: i64| {
        object(
            "autoscaling/v2",
            "HorizontalPodAutoscaler",
            "web",
            json!({
            "spec": { "maxReplicas": 5 }, "status": { "currentReplicas": now } }),
        )
    };
    assert_eq!(codes(&autoscaler(5)), ["K402"]);
    assert_eq!(codes(&autoscaler(4)), [""; 0]);
}

#[test]
fn what_flux_and_others_say_without_a_password() {
    let status = |message: &str| {
        json!({ "observedGeneration": 2, "conditions": [{ "type": "Ready", "status": "False",
            "reason": "BuildFailed", "message": message }] })
    };
    let version = "kustomize.toolkit.fluxcd.io/v1";
    let failing = |generation: i64, message: &str| {
        object(
            version,
            "Kustomization",
            "shop",
            json!({
            "metadata": { "generation": generation }, "status": status(message) }),
        )
    };
    let said = found(&failing(2, "clone https://bot:hunter22@git.acme.example/shop failed"));
    assert_eq!(said[0].0, "K601");
    assert!(said[0].1.starts_with("its Ready condition is False: BuildFailed — clone "));
    assert!(!said[0].1.contains("hunter22"), "{said:?}");
    let said = found(&failing(3, "no such path"));
    assert_eq!(
        said[0].1,
        "Flux hasn't looked at its latest change yet (generation 3, last looked at 2); its last \
         Ready was False: BuildFailed — no such path"
    );
    // A pod that isn't ready is no finding of its own.
    let pod = object(
        "v1",
        "Pod",
        "web",
        json!({ "spec": { "containers": [good()] },
        "status": status("x") }),
    );
    assert_eq!(codes(&pod), [""; 0]);
    let of_others = object(
        "gateway.networking.k8s.io/v1",
        "Gateway",
        "g",
        json!({
        "status": status("no address") }),
    );
    assert_eq!(codes(&of_others), ["K601"]);
    // Of those only one is Flux's own failure: what waits for another isn't.
    let is_failing = |it: &Value| of(it, CLOCK).iter().any(|it| it.is_flux_failing);
    assert!(is_failing(&failing(2, "no such path")) && !is_failing(&failing(3, "no such path")));
    assert!(!is_failing(&of_others));
    let mut waits = failing(2, "of another");
    waits["status"]["conditions"][0]["reason"] = json!("DependencyNotReady");
    assert!(!is_failing(&waits) && codes(&waits) == ["K601"]);
}

#[test]
fn an_application_by_the_ladder_of_its_section() {
    let application = |health: &str, sync: &str| {
        object(
            "argoproj.io/v1alpha1",
            "Application",
            "shop",
            json!({
            "spec": { "source": { "repoURL": "https://git.acme.example/shop", "path": "deploy" },
                "destination": { "namespace": "shop" }, "syncPolicy": { "automated": {} } },
            "status": { "health": { "status": health }, "sync": { "status": sync } } }),
        )
    };
    assert_eq!(codes(&application("Healthy", "Synced")), [""; 0]);
    let said = found(&application("Degraded", "Synced"));
    assert_eq!(said[0].0, "K602", "{said:?}");
}

fn service(name: &str, app: &str) -> Value {
    object(
        "v1",
        "Service",
        name,
        json!({ "spec": {
        "selector": { "app": app }, "ports": [{ "name": "http", "port": 80 }] } }),
    )
}

fn pod(name: &str, app: &str) -> Value {
    object(
        "v1",
        "Pod",
        name,
        json!({
        "metadata": { "labels": { "app": app } }, "spec": { "containers": [good()] } }),
    )
}

fn ingress(to: &[(&str, i64)]) -> Value {
    let paths: Vec<_> = to
        .iter()
        .map(|(name, port)| {
            json!({ "path": format!("/{name}"),
                "backend": { "service": { "name": name, "port": { "number": port } } } })
        })
        .collect();
    object(
        "networking.k8s.io/v1",
        "Ingress",
        "shop",
        json!({ "spec": { "rules": [
        { "host": "shop.acme.example", "http": { "paths": paths } }] } }),
    )
}

fn job(name: &str, hour: u32, condition: &str) -> Value {
    let time = format!("2026-11-03T{hour:02}:00:00Z");
    object(
        "batch/v1",
        "Job",
        name,
        json!({
        "metadata": { "creationTimestamp": time,
            "ownerReferences": [{ "uid": "CronJob-sum", "kind": "CronJob", "name": "sum",
                "apiVersion": "batch/v1", "controller": true }] },
        "spec": { "template": { "spec": { "containers": [good()] } } },
        "status": { "conditions": [
            { "type": condition, "status": "True", "reason": "BackoffLimitExceeded" }] } }),
    )
}

fn cron() -> Value {
    object(
        "batch/v1",
        "CronJob",
        "sum",
        json!({ "spec": { "jobTemplate": { "spec": {
        "template": { "spec": { "containers": [good()] } } } } } }),
    )
}

#[test]
fn a_cron_jobs_runs_that_fail_one_after_the_other() {
    let jobs = [job("a", 8, "Complete"), job("b", 9, "Failed"), job("c", 10, "Failed")];
    let runs = runs::of(&cron(), &jobs);
    assert_eq!(runs.iter().map(|it| &*it.name).collect::<Vec<_>>(), ["c", "b", "a"]);
    assert_eq!(runs::failed_in_a_row(&runs), 2);
    let said = failed_runs(&link(&cron()), &runs).unwrap().sentence;
    assert_eq!(said, "its last 2 runs failed; the latest, job/c: BackoffLimitExceeded");
    let one = failed_runs(&link(&cron()), &runs[1..]).unwrap().sentence;
    assert_eq!(one, "its last run, job/b, failed: BackoffLimitExceeded");
    // One that was since well is no finding.
    assert_eq!(failed_runs(&link(&cron()), &runs[2..]), None);
}

pub(crate) fn discovery(api: &Api) -> Discovery {
    let now = Now { since: Duration::ZERO, clock: 0 };
    let mut cluster = Cluster::new(1);
    cluster.look(true, now);
    while cluster.discovery().is_none() {
        let Some(Step::Ask { request, ask, .. }) = cluster.next(now) else { panic!() };
        let (code, body) = api.answer(&ask.path, ask.accept);
        let body = body.to_string();
        let heard = Heard::Answer { code, retry_after: None, body: body.as_bytes() };
        cluster.heard(request, heard, now);
    }
    cluster.discovery().unwrap().clone()
}

fn served() -> Api {
    let mut api = acme();
    let more = vec![
        resource("services", "Service", &[]),
        resource("resourcequotas", "ResourceQuota", &[]),
    ];
    api.group("").versions[0].resources.extend(more);
    let sets = ["StatefulSet", "DaemonSet", "ReplicaSet"];
    let sets = [("statefulsets", sets[0]), ("daemonsets", sets[1]), ("replicasets", sets[2])];
    let sets = sets.map(|(name, kind)| resource(name, kind, &[]));
    api.group("apps").versions[0].resources.extend(sets);
    let mut add = |name, of, resources| {
        api.groups.push(Group { name, versions: vec![version(of, resources)] });
    };
    let jobs = vec![resource("cronjobs", "CronJob", &[]), resource("jobs", "Job", &[])];
    add("batch", "v1", jobs);
    add("networking.k8s.io", "v1", vec![resource("ingresses", "Ingress", &[])]);
    add("policy", "v1", vec![resource("poddisruptionbudgets", "PodDisruptionBudget", &[])]);
    let autoscaler = resource("horizontalpodautoscalers", "HorizontalPodAutoscaler", &[]);
    add("autoscaling", "v2", vec![autoscaler]);
    add("argoproj.io", "v1alpha1", vec![resource("applications", "Application", &[])]);
    api
}

/// The report of a server that answers so, and what it was asked.
fn report(scope: Scope, answers: &dyn Fn(&str) -> (u16, Value)) -> (Report, Vec<String>) {
    let mut checkup = Checkup::new(scope, &discovery(&served()));
    let (mut out, mut asked) = (Vec::new(), Vec::new());
    loop {
        while let Some(Step::Ask { request, ask, .. }) = checkup.next(now()) {
            asked.push(ask.path.clone());
            out.push((request, ask.path));
        }
        assert!(out.len() <= 4, "four at once");
        let Some((request, path)) = out.pop() else { break };
        let (code, body) = answers(&path);
        let body = body.to_string();
        let heard = Heard::Answer { code, retry_after: None, body: body.as_bytes() };
        checkup.heard(request, heard, now());
    }
    (checkup.report().unwrap().clone(), asked)
}

fn list(items: &[Value]) -> (u16, Value) {
    // A list's items don't say what they are.
    let items: Vec<_> = items
        .iter()
        .map(|it| {
            let mut it = it.clone();
            it.as_object_mut().unwrap().retain(|key, _| key != "kind" && key != "apiVersion");
            it
        })
        .collect();
    (200, json!({ "metadata": {}, "items": items }))
}

fn shop(path: &str) -> (u16, Value) {
    let of = |resource: &str| path.contains(&format!("/{resource}?"));
    if of("pods") {
        let mut made = pod("web-1", "web");
        made["metadata"]["ownerReferences"] = json!([{ "apiVersion": "apps/v1",
            "kind": "ReplicaSet", "name": "web-7d9", "controller": true }]);
        made["spec"]["containers"][0]["image"] = json!("web");
        return list(&[made]);
    }
    if of("services") {
        return list(&[service("web", "web"), service("till", "till")]);
    }
    if of("ingresses") {
        return list(&[ingress(&[("web", 80), ("web", 81), ("gone", 80)])]);
    }
    if of("cronjobs") {
        return list(&[cron()]);
    }
    if of("jobs") {
        return list(&[job("c", 10, "Failed")]);
    }
    list(&[])
}

#[test]
fn the_health_of_all_there_is() {
    let (report, asked) = report(Scope::all(), &shop);
    let said: Vec<_> = report.findings.iter().map(|it| (it.check.code(), it.object())).collect();
    let expected = [
        ("K201", "service/till"),
        ("K301", "ingress/shop"),
        ("K302", "ingress/shop"),
        ("K503", "cronjob/sum"),
        // Its ReplicaSet isn't there, so the pod answers for its image itself.
        ("K105", "pod/web-1"),
    ];
    assert_eq!(said, expected.map(|(code, of)| (code, of.to_owned())));
    assert_eq!(report.said(), "4 problems, 1 warning");
    assert_eq!(report.checked, 6);
    assert_eq!(report.notes, [""; 0]);
    assert!(report.passed > 5);
    assert_eq!(report.by_check().count(), 5);
    let never = |it: &String| it.contains("secrets") || it.contains("configmaps");
    assert!(!asked.iter().any(never), "{asked:?}");
    assert!(asked.contains(&"/api/v1/pods?limit=200".to_owned()), "{asked:?}");
}

#[test]
fn a_list_that_was_cut_or_refused_passes_nothing() {
    let (whole, _) = report(Scope::all(), &shop);
    let (cut, _) = report(Scope::all(), &|path| {
        let (code, mut body) = shop(path);
        if path.contains("/pods?") {
            body["metadata"]["continue"] = json!("more");
        }
        (code, body)
    });
    assert!(cut.passed < whole.passed);
    assert!(!cut.findings.iter().any(|it| it.check == Check::SelectsNoPod));
    assert_eq!(
        cut.notes,
        [
            "More than 200 pods in every namespace: only 200 were checked.",
            "What the Services select isn't checked: not every pod was read.",
        ]
    );
    let (refused, _) = report(Scope::of(["shop"]), &|path| {
        if path.contains("/services?") {
            let why = json!({ "kind": "Status", "code": 403, "reason": "Forbidden",
                "message": "services is forbidden" });
            return (403, why);
        }
        shop(path)
    });
    assert_eq!(
        refused.notes,
        ["The services in namespace shop couldn't be listed: services is forbidden"]
    );
    assert!(!refused.findings.iter().any(|it| it.check == Check::MissingService));
}

fn anything() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        "[a-z:/@. ]{0,12}".prop_map(Value::from),
    ];
    let key = prop::sample::select(vec![
        "spec",
        "status",
        "template",
        "containers",
        "conditions",
        "type",
        "rules",
        "http",
        "paths",
        "backend",
        "service",
        "name",
        "selector",
        "hard",
        "used",
        "restartCount",
    ]);
    leaf.prop_recursive(5, 40, 5, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::from),
            prop::collection::vec((key.clone(), inner), 0..5).prop_map(|all| {
                all.into_iter().map(|(key, it)| (key.to_owned(), it)).collect::<Value>()
            }),
        ]
    })
}

proptest! {
    #[test]
    fn an_object_of_any_shape_is_no_panic(
        spec in anything(), status in anything(), kind in 0..8_usize,
    ) {
        let (version, kind) = [
            ("v1", "Pod"), ("apps/v1", "Deployment"), ("batch/v1", "CronJob"),
            ("policy/v1", "PodDisruptionBudget"), ("v1", "ResourceQuota"),
            ("argoproj.io/v1alpha1", "Application"), ("networking.k8s.io/v1", "Ingress"),
            ("source.toolkit.fluxcd.io/v1", "GitRepository"),
        ][kind];
        let object = object(version, kind, "x", json!({ "spec": spec, "status": status }));
        of(&object, CLOCK);
        let answer = |_: &str| list(std::slice::from_ref(&object));
        report(Scope::all(), &answer);
    }
}
