//! What agents read of something that fails, and of what is deployed by others.

use super::*;

fn failing() -> Value {
    json!({"kind": "Pod", "apiVersion": "v1",
        "metadata": {"name": "web-1", "namespace": "shop", "uid": "p-1",
            "creationTimestamp": "2026-09-21T14:03:20Z"},
        "spec": {"nodeName": "node-a", "containers": [{"name": "app", "image": "acme/web:2",
            "env": [{"name": "DB_PASSWORD", "value": "s3cr3t-horse"}]}]},
        "status": {"phase": "Running", "containerStatuses": [{"name": "app", "ready": false,
            "restartCount": 7, "image": "acme/web:2",
            "state": {"waiting": {"reason": "CrashLoopBackOff", "message": "back-off 5m0s"}},
            "lastState": {"terminated": {"exitCode": 1, "reason": "Error",
                "finishedAt": "2026-09-21T14:12:20Z"}}}]}})
}

fn deployment(replicas: u32, available: u32) -> Value {
    json!({"kind": "Deployment", "apiVersion": "apps/v1",
        "metadata": {"name": "web", "namespace": "shop", "uid": "d-1", "generation": 2,
            "annotations": {"deployment.kubernetes.io/revision": "2"}},
        "spec": {"replicas": replicas, "selector": {"matchLabels": {"app": "web"}},
            "template": {"spec": {"containers": [{"name": "app", "image": "acme/web:2"}]}}},
        "status": {"observedGeneration": 2, "replicas": replicas, "updatedReplicas": replicas,
            "readyReplicas": available, "availableReplicas": available,
            "unavailableReplicas": replicas - available}})
}

fn sets() -> Value {
    let set = |revision: u32| {
        json!({"metadata": {"name": format!("web-{revision}"), "namespace": "shop",
            "uid": format!("r-{revision}"), "ownerReferences": [{"uid": "d-1"}],
            "labels": {"app": "web", "pod-template-hash": format!("h{revision}")},
            "annotations": {"deployment.kubernetes.io/revision": revision.to_string()}},
        "spec": {"replicas": 1, "template": {"spec": {"containers":
            [{"name": "app", "image": format!("acme/web:{revision}")}]}}}})
    };
    json!({"items": [set(1), set(2)]})
}

/// With a log that says the password, too.
fn world() -> World {
    let world = World::new();
    world.says("/api/v1/namespaces/shop/pods/web-1", failing());
    let log = "2026-09-21T14:12:19Z error: s3cr3t-horse is wrong\n";
    world.fake.says("/api/v1/namespaces/shop/pods/web-1/log", Some(Reply::words(200, log)));
    world.says("/api/v1/namespaces/shop/events", json!({"items": []}));
    world
}

#[test]
fn a_failing_pod_is_told_with_its_log_and_without_its_passwords() {
    let world = world();
    let said = world.call("k8s_why", json!({"name": "web-1"}));
    assert!(said.starts_with("Question: "), "{said}");
    assert!(said.contains("pod shop/web-1"), "{said}");
    assert!(said.contains("CrashLoopBackOff"), "{said}");
    assert!(said.contains("\n## previous log of app\n"), "{said}");
    assert!(said.contains("error: ") && !said.contains("s3cr3t"), "{said}");
    assert!(world.asked().iter().any(|it| it.contains("previous=true")), "{:?}", world.asked());
}

/// What can't be read is said, and the rest is told all the same.
#[test]
fn a_brief_goes_on_without_what_is_refused() {
    let world = world();
    world.refuses("/api/v1/namespaces/shop/events", 403, "events is forbidden");
    let said = world.call("k8s_why", json!({"name": "web-1"}));
    assert!(said.contains("Not in this brief, couldn't be read: its events ("), "{said}");
    assert!(said.contains("\n## previous log of app\n"), "{said}");
}

#[test]
fn a_deployment_is_told_by_the_first_of_its_pods_that_fails() {
    let world = world();
    world.says("/apis/apps/v1/namespaces/shop/deployments/web", deployment(1, 0));
    world.says("/apis/apps/v1/namespaces/shop/replicasets", sets());
    let rows = rows::table(
        &["Name", "Ready", "Status", "Restarts", "Age"],
        &[("shop", &["web-1", "0/1", "CrashLoopBackOff", "7", "10m"])],
    );
    world.says("/api/v1/namespaces/shop/pods?", rows);
    let said = world.call("k8s_why", json!({"kind": "deploy", "name": "web"}));
    for part in ["pods", "pod/web-1", "log of web-1", "pod template", "template diff"] {
        assert!(said.contains(&format!("\n## {part}\n")), "{part}: {said}");
    }
    assert!(said.contains("acme/web:1") && said.contains("acme/web:2"), "{said}");
    assert!(!said.contains("s3cr3t"), "{said}");
}

#[test]
fn nothing_is_told_of_what_is_well() {
    let world = World::new();
    world.says("/apis/apps/v1/namespaces/shop/deployments/web", deployment(1, 1));
    let said = world.call("k8s_why", json!({"kind": "deployment", "name": "web"}));
    let fine = "deploy/web is rolled out and available: nothing to ask about.";
    assert!(said.ends_with(fine), "{said}");
    let why = world.fails("k8s_why", json!({"kind": "secret", "name": "web"}));
    assert!(why.starts_with("k8s_why is a pod's, a Deployment's"), "{why}");
}

const APPLICATIONS: &str = "/apis/argoproj.io/v1alpha1/namespaces/shop/applications";

fn application(name: &str, sync: &str, health: &str) -> Value {
    json!({"kind": "Application", "apiVersion": "argoproj.io/v1alpha1",
        "metadata": {"name": name, "namespace": "shop", "uid": name, "resourceVersion": "1",
            "creationTimestamp": "2026-09-01T00:00:00Z"},
        "spec": {"project": "default",
            "source": {"repoURL": "https://joe:hunter2@git.acme.example/deploy.git",
                "path": "web", "targetRevision": "main"},
            "destination": {"server": "https://kubernetes.default.svc", "namespace": "shop"}},
        "status": {"sync": {"status": sync, "revision": "0123456789abcdef"},
            "health": {"status": health}}})
}

fn argo() -> World {
    argo_with(Given { selected: Some("dev"), ..Given::default() })
}

fn argo_with(given: Given) -> World {
    let world = World::with(given);
    let mut api = api();
    let applications = resource("applications", "Application", &["app", "apps"]);
    let versions = vec![version("v1alpha1", vec![applications])];
    api.groups.push(Group { name: "argoproj.io", versions });
    world.fake.serves(api);
    world
}

#[test]
fn what_argo_deploys_is_listed_the_failing_first() {
    let world = argo();
    let items =
        [application("fine", "Synced", "Healthy"), application("bad", "Synced", "Degraded")];
    let list = json!({"kind": "ApplicationList", "metadata": {}, "items": items});
    world.says("/apis/argoproj.io/v1alpha1/applications", list.clone());
    world.says(APPLICATIONS, list);
    let said = world.call("k8s_gitops", json!({"kind": "application", "state": "all"}));
    let at = |name: &str| said.find(name).unwrap_or_else(|| panic!("no {name}: {said}"));
    assert!(at("bad") < at("fine"), "{said}");
    assert!(!said.contains("hunter2"), "{said}");
    let said = world.call("k8s_gitops", json!({"kind": "application", "failing_only": true}));
    assert!(said.contains("bad") && !said.contains("fine"), "{said}");
    let why = world.fails("k8s_gitops", json!({"kind": "nope"}));
    assert!(why.starts_with("“kind” is application, "), "{why}");
}

/// No kind of either is served, which is no failure.
#[test]
fn a_cluster_without_either_is_said() {
    let world = World::new();
    for kind in ["deployments", "statefulsets", "daemonsets", "replicasets"] {
        world.says(&format!("/apis/apps/v1/namespaces/shop/{kind}"), json!({"items": []}));
    }
    let said = world.call("k8s_gitops", json!({}));
    assert!(said.contains("No Argo CD Application is served by dev."), "{said}");
    assert!(said.contains("dev serves no Flux kind."), "{said}");
    let why = World::new().fails("k8s_why", json!({"kind": "application", "name": "web"}));
    assert_eq!(why, "dev serves no Application.");
}

/// Whose head is two commits past what is applied.
fn worktree(top: &str) -> Worktree {
    use overterm_kube_gitops::git;
    let git = |words: Vec<String>| {
        let of = |it: &str| it.repeat(40);
        let has = |it: &str| words.iter().any(|word| word.contains(it));
        Ok(match () {
            () if words == git::refs() => "refs".into(),
            () if words == git::branch() => "work\n".into(),
            () if words == git::head() => of("b") + "\n",
            () if has("--left-right") => "0\t2\n".into(),
            () if has("0123456") => "0123456789abcdef".repeat(3)[..40].to_owned() + "\n",
            () => return Err(format!("fatal: nothing of {words:?}")),
        })
    };
    let remotes = "origin\thttps://git.acme.example/deploy.git (fetch)\n";
    let stands = Stands::read(&git);
    Worktree {
        checkout: git::checkout(std::path::Path::new(top), remotes, "", Some("work")),
        manifests: Manifests::default(),
        stands,
        unlisted: None,
        git: Box::new(git),
    }
}

/// `web`, which Argo CD says is its Application's.
fn tracked() -> Value {
    let metadata = json!({"name": "web", "namespace": "shop", "uid": "web",
        "creationTimestamp": "2026-09-20T14:03:20Z",
        "annotations": {"argocd.argoproj.io/tracking-id": "web:apps/Deployment:shop/web"}});
    let columns = ["Name", "Ready", "Up-to-date", "Available", "Age"];
    json!({"kind": "Table", "metadata": {"resourceVersion": "42"},
        "columnDefinitions": overterm_kube_fake::table::definitions(&columns),
        "rows": [{"cells": ["web", "1/1", "1", "1", "24h"],
            "object": {"kind": "PartialObjectMetadata", "metadata": metadata}}]})
}

#[test]
fn what_deploys_the_agents_own_checkout_is_told_with_how_far_it_got() {
    let given = Given {
        binding: Some(binding("dev", "shop")),
        worktree: Some(worktree),
        ..Given::default()
    };
    let world = argo_with(given);
    world.says("/apis/apps/v1/namespaces/shop/deployments", tracked());
    world.says("/apis/apps/v1/namespaces/shop/statefulsets", rows::table(&["Name"], &[]));
    let mut its = application("web", "OutOfSync", "Healthy");
    its["status"]["operationState"] = json!({"phase": "Succeeded",
        "syncResult": {"revision": "0123456789abcdef".repeat(3)[..40]}});
    let mut other = application("other", "Synced", "Healthy");
    other["spec"]["source"]["repoURL"] = json!("https://git.acme.example/other.git");
    let list = json!({"kind": "ApplicationList", "metadata": {}, "items": [its, other]});
    world.says("/apis/argoproj.io/v1alpha1/applications", list);
    let said = world.call("k8s_gitops", json!({"checkout": true}));
    assert!(said.contains("What deploys this checkout (shop), bound to dev · shop:"), "{said}");
    assert!(said.contains("\nApplication shop/web  Drift"), "{said}");
    assert!(said.contains("this branch is 2 commits ahead"), "{said}");
    assert!(!said.contains("other") && !said.contains("hunter2"), "{said}");
    let said = world.call("k8s_gitops", json!({"checkout": true, "kind": "kustomization"}));
    assert!(said.contains("Nothing was found that deploys this checkout."), "{said}");
    let why = world.fails("k8s_gitops", json!({"checkout": true, "context": "prod"}));
    assert!(why.contains("only on the checkout's own context, dev — not “prod”"), "{why}");
}

/// Of production nothing is listed across the cluster: that is a person's to press for.
#[test]
fn of_a_checkout_on_production_only_the_owners_are_asked_for() {
    let given = Given {
        binding: Some(binding("prod", "shop")),
        worktree: Some(worktree),
        ..Given::default()
    };
    let world = argo_with(given);
    world.says("/apis/apps/v1/namespaces/shop/deployments", tracked());
    world.says("/apis/apps/v1/namespaces/shop/statefulsets", rows::table(&["Name"], &[]));
    let path = "/apis/argoproj.io/v1alpha1/namespaces/argocd/applications/web";
    let mut its = application("web", "Synced", "Healthy");
    its["metadata"]["namespace"] = json!("argocd");
    world.says(path, its);
    let said = world.call("k8s_gitops", json!({"checkout": true}));
    assert!(said.starts_with("PRODUCTION context prod"), "{said}");
    assert!(said.contains("\nApplication argocd/web  Ready"), "{said}");
    assert!(said.contains("Find What Deploys This"), "{said}");
    let asked = world.asked();
    let gitops: Vec<_> = asked.iter().filter(|it| it.contains("argoproj.io/v1")).collect();
    assert!(gitops.iter().all(|it| it.contains("/applications/web")), "{asked:?}");
}

#[test]
fn a_checkout_that_is_bound_to_nothing_is_said_to_be() {
    let world = World::new();
    let why = world.fails("k8s_gitops", json!({"checkout": true}));
    assert!(why.contains("it isn't bound to a context"), "{why}");
    assert_eq!(world.asked(), [""; 0]);
}

/// Where Argo CD runs in another cluster, what it deploys is told by its marks.
#[test]
fn apps_are_told_by_their_marks_where_no_application_is() {
    let world = World::new();
    for kind in ["statefulsets", "daemonsets", "replicasets"] {
        world.says(&format!("/apis/apps/v1/namespaces/shop/{kind}"), json!({"items": []}));
    }
    let deployment = |name: &str, ready: u32| {
        json!({"kind": "Deployment", "apiVersion": "apps/v1",
            "metadata": {"name": name, "namespace": "shop", "uid": name, "generation": 1,
                "creationTimestamp": "2026-09-20T14:03:20Z",
                "annotations": {"argocd.argoproj.io/tracking-id":
                    format!("{name}-app:apps/Deployment:shop/{name}")}},
            "spec": {"replicas": 2, "selector": {"matchLabels": {"app": name}}},
            "status": {"observedGeneration": 1, "replicas": 2, "updatedReplicas": 2,
                "readyReplicas": ready, "availableReplicas": ready}})
    };
    let ready = [("web", 2), ("api", 0)];
    let row = |(name, ready): &(&str, u32)| {
        let cells = json!([name, format!("{ready}/2"), "2", ready.to_string(), "24h"]);
        json!({"cells": cells, "object": {"kind": "PartialObjectMetadata",
            "metadata": deployment(name, *ready)["metadata"]}})
    };
    let columns = ["Name", "Ready", "Up-to-date", "Available", "Age"];
    let table = json!({"kind": "Table", "metadata": {"resourceVersion": "42"},
        "columnDefinitions": overterm_kube_fake::table::definitions(&columns),
        "rows": ready.iter().map(row).collect::<Vec<_>>()});
    world.says("/apis/apps/v1/namespaces/shop/deployments", table);
    for (name, ready) in ready {
        let path = format!("/apis/apps/v1/namespaces/shop/deployments/{name}");
        world.says(&path, deployment(name, ready));
    }
    let said = world.call("k8s_gitops", json!({"kind": "marks"}));
    for says in [
        "Argo CD runs in another cluster (not in the kubeconfig); apps read from the marks",
        "\nmarks  Progressing  api-app  ns=shop  1 Deploy  0/2 available: Deployment api\n",
        "\n1 Ready app counted, not listed: ",
    ] {
        assert!(said.contains(says), "{said}");
    }
    let said = world.call("k8s_gitops", json!({"kind": "marks", "state": "all"}));
    assert!(said.contains("\nmarks  Ready"), "{said}");
    // Rows, and by itself only the one that isn't well.
    let asked = world.asked();
    let web = asked.iter().filter(|it| it.contains("/deployments/web"));
    assert_eq!(web.count(), 0, "{asked:?}");
}

/// The same made-up secrets wherever a cluster may have them, and every tool asked.
#[test]
fn no_tool_lets_a_secret_through() {
    const TOKEN: &str = "ghp_0123456789abcdefghijklmnopqrstuvwxyz";
    const HIDDEN: [&str; 4] = ["s3cr3t-horse", "hunter2", TOKEN, "c2VjcmV0"];
    let world = argo();
    let url = "https://joe:hunter2@git.acme.example/x";
    let wrong = format!("failed with {url}, {TOKEN} and password=s3cr3t-horse");
    let mut pod = failing();
    let of_a_secret = r#"{"kind":"Secret","data":{"password":"c2VjcmV0"}}"#;
    pod["metadata"]["annotations"] = json!({"acme.example/note": wrong,
        "kubectl.kubernetes.io/last-applied-configuration": of_a_secret});
    pod["status"]["containerStatuses"][0]["state"]["waiting"]["message"] = json!(wrong);
    world.says("/api/v1/namespaces/shop/pods/web-1", pod);
    let log = format!("2026-09-21T14:12:19Z error: {wrong}\n");
    world.fake.says("/api/v1/namespaces/shop/pods/web-1/log", Some(Reply::words(200, &log)));
    let event = json!({"type": "Warning", "reason": "Failed", "message": wrong, "count": 1,
        "lastTimestamp": "2026-09-21T14:12:20Z", "source": {"component": "kubelet"},
        "metadata": {"name": "e", "namespace": "shop"},
        "involvedObject": {"kind": "Pod", "name": "web-1", "namespace": "shop"}});
    world.says("/api/v1/namespaces/shop/events", json!({"items": [event]}));
    let cells = ["web-1", "0/1", &wrong, "7", "10m"];
    let pods = rows::table(&["Name", "Ready", "Status", "Restarts", "Age"], &[("shop", &cells)]);
    world.says("/api/v1/namespaces/shop/pods?", pods);
    let mut web = deployment(1, 0);
    web["status"]["conditions"] = json!([{"type": "Progressing", "status": "False",
        "reason": "ProgressDeadlineExceeded", "message": wrong}]);
    world.says("/apis/apps/v1/namespaces/shop/deployments/web", web);
    world.says("/apis/apps/v1/namespaces/shop/replicasets", sets());
    let mut bad = application("bad", "Synced", "Degraded");
    bad["status"]["conditions"] = json!([{"type": "SyncError", "message": wrong}]);
    world.says(&format!("{APPLICATIONS}/bad"), bad.clone());
    world.says(APPLICATIONS, json!({"items": [bad]}));

    let mut said = String::new();
    let mut tell = |tool: &str, arguments: Value| {
        let told = world.trial.call(tool, arguments).unwrap_or_else(|why| why);
        for hidden in HIDDEN {
            assert!(!told.contains(hidden), "{tool}: {hidden} in {told}");
        }
        said += &told;
    };
    for (tool, _) in ANSWERS {
        tell(tool, json!({"kind": "pods", "name": "web-1", "pod": "web-1"}));
        tell(tool, json!({"kind": "deployment", "name": "web", "release": "web"}));
        tell(tool, json!({"kind": "application", "name": "bad"}));
        tell(tool, json!({"kind": "secrets", "name": "db"}));
        tell(tool, json!({"kind": "configmaps", "name": "conf"}));
    }
    // It was there to be told.
    for part in ["failed with ", "git.acme.example", "error: "] {
        assert!(said.contains(part), "no {part}");
    }
    for path in world.asked() {
        let path = path.split('?').next().unwrap();
        assert!(!path.contains("/secrets/") && !path.contains("/configmaps/"), "{path}");
    }
}
