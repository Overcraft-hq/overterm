//! What is said of an object on its own page, and what an agent is told that is asked why
//! something isn't well. The objects are made up; what their pages say is the Mac app's.

mod common;

use std::collections::HashMap;

use common::apps::{all as apps_of, by_row, kind, marked, tracked_in, unread, with};
use common::{NOW, SECRET, TOKEN, all, flux, read, wholes};
use overterm_kube_gitops::about::About;
use overterm_kube_gitops::app::{Member, MemberKey};
use overterm_kube_gitops::beside::{Marks, Reason};
use overterm_kube_gitops::brief::{Brief, Read};
use overterm_kube_gitops::children::{Child, What};
use overterm_kube_gitops::detail::Detail;
use overterm_kube_gitops::events::Event;
use overterm_kube_gitops::facts::Facts;
use overterm_kube_gitops::health::{Finding, Health};
use overterm_kube_gitops::ladder::Peers;
use overterm_kube_gitops::object::{Key, Object, Role};
use overterm_kube_gitops::workload::Workload;
use serde_json::{Value, json};

/// Every object and its page's own part.
fn cluster() -> Vec<(Object, Detail)> {
    let detail = |whole: &Value| Detail::read(whole.to_string().as_bytes()).unwrap();
    all().into_iter().zip(wholes().iter().map(detail)).collect()
}

fn with_facts<T>(role: Role, name: &str, of: impl FnOnce(&Facts) -> T) -> T {
    let cluster = cluster();
    let peers = Peers::of(cluster.iter().map(|(object, _)| object));
    let is_it =
        |(object, _): &&(Object, Detail)| object.key.role == role && object.key.name == name;
    let (object, detail) = cluster.iter().find(is_it).unwrap();
    of(&Facts { object, detail, peers: &peers, now: NOW })
}

fn page(role: Role, name: &str) -> Vec<String> {
    with_facts(role, name, |facts| {
        let sources = facts.sources().into_iter().map(|source| format!("Source: {source}"));
        let others = facts.revisions().into_iter().chain(facts.settings()).chain(facts.operation());
        sources.chain(others.map(|fact| fact.to_string())).collect()
    })
}

#[test]
fn an_applications_page() {
    let mut lines = page(Role::Application, "acme-web");
    let message = lines.pop();
    assert_eq!(
        lines,
        [
            "Source: git.acme.example/acme/fleet apps/web @main",
            "Applied: 5d0c1e2 (deployed 120m ago)",
            "Wanted: 77e1a02",
            "Last sync: 77e1a02 (failed 12m ago)",
            "Into: shop · this cluster",
            "Auto-sync: on — prune, self-heal",
            "Phase: Failed (started 13m ago)",
        ]
    );
    let said = "Message: one or more synchronization tasks completed unsuccessfully";
    assert_eq!(message.unwrap(), said);
    assert_eq!(
        page(Role::Application, "acme-api")[..2],
        [
            "Source: api@1.5.0 from oci://ghcr.io/acme/charts",
            "Source: git.acme.example/acme/shop @main — values from this repository",
        ]
    );
    let well = page(Role::Application, "acme-shop-prod");
    assert!(!well.iter().any(|line| line.starts_with("Last sync")), "it is what is applied");
    let into = |name: &str| {
        page(Role::Application, name).into_iter().find(|line| line.starts_with("Into"))
    };
    assert_eq!(
        into("acme-remote").unwrap(),
        "Into: ⇢ https://fake-prod.example:6443 — another cluster, not followed"
    );
    assert!(
        page(Role::Application, "acme-admin").contains(&"Auto-sync: off: synced by hand".into())
    );
    let running = page(Role::Application, "globex-batch");
    assert!(running.contains(&"Phase: Running (for 26m)".into()), "{running:?}");
}

#[test]
fn how_often_a_sync_is_tried_again_is_said() {
    for (limit, said) in [(-1, "on, no limit"), (0, "off"), (1, "once"), (5, "up to 5 times")] {
        let policy = json!({ "retry": { "limit": limit } });
        let status = json!({ "operationState": {
            "phase": "Running", "retryCount": 2, "startedAt": common::ago(60),
            "operation": { "initiatedBy": { "username": "ada" } },
        } });
        let app = read(&common::application("acme-shop", json!({ "syncPolicy": policy }), status));
        let (detail, peers) = (Detail::default(), Peers::default());
        let facts = Facts { object: &app, detail: &detail, peers: &peers, now: NOW };
        let retry = facts.settings().into_iter().find(|fact| fact.label == "Retry").unwrap();
        assert_eq!(retry.value, said);
        let operation: Vec<_> = facts.operation().iter().map(ToString::to_string).collect();
        let of = if limit < 0 { String::new() } else { format!(" of {limit}") };
        let expected = ["Phase: Running (for 60s)", "Started by: ada", &format!("Retries: 2{of}")];
        assert_eq!(operation, expected);
    }
}

#[test]
fn the_page_of_one_of_fluxs_objects() {
    assert_eq!(
        page(Role::Kustomization, "acme-cron"),
        [
            "Source: git.acme.example/acme/shop ./apps/cron @main",
            "Applied: main@a77b0d1",
            "Attempted: main@c03f9aa (failed 8m ago: BuildFailed)",
            "Fetched: main@a77b0d1 (by GitRepository acme-fleet 60m ago)",
            "Into: shop",
            "Interval: 10m",
            "Prune: on: what leaves git is deleted",
        ]
    );
    let paused = page(Role::Kustomization, "acme-jobs");
    assert!(paused.contains(&"Suspended: yes, 12d ago by overterm".into()), "{paused:?}");
    assert_eq!(
        page(Role::HelmRelease, "acme-payments")[..4],
        [
            "Source: payments@1.5.0 from https://charts.acme.example",
            "Release: 1.4.2 (deployed 4m ago)",
            "Attempted: 1.5.0 (failed 4m ago: RollbackSucceeded)",
            "Fetched: 1.5.0 (by HelmChart flux-system-acme-payments 10m ago)",
        ]
    );
    assert_eq!(
        page(Role::HelmRelease, "globex-redis")[..2],
        [
            "Source: OCIRepository flux-system/globex-charts — oci://ghcr.io/globex/charts/redis",
            "Attempted: 18.2.0 @ sha256:9a8b7c6 (failed 15m ago: InstallFailed)",
        ]
    );
    let of_source = |role, name| page(role, name).remove(0);
    let git = of_source(Role::GitRepository, "acme-fleet");
    assert_eq!(git, "Source: git.acme.example/acme/shop @main");
    let chart = of_source(Role::HelmChart, "flux-system-acme-payments");
    assert_eq!(chart, "Source: payments from https://charts.acme.example");
    // Whose source wasn't read.
    let reference = json!({ "kind": "GitRepository", "name": "acme-fleet" });
    let spec =
        json!({ "path": "./x", "sourceRef": reference, "retryInterval": "2m", "interval": "1h" });
    let alone = read(&flux(Role::Kustomization, "acme-x", spec, json!({})));
    let (detail, peers) = (Detail::default(), Peers::default());
    let facts = Facts { object: &alone, detail: &detail, peers: &peers, now: NOW };
    assert_eq!(facts.sources(), ["GitRepository flux-system/acme-fleet ./x"]);
    let settings: Vec<_> = facts.settings().iter().map(ToString::to_string).collect();
    assert_eq!(settings, ["Interval: 60m, retried every 2m", "Prune: off"]);
}

fn flux_key(role: Role, name: &str) -> Key {
    Key::new(role, Some("flux-system"), name)
}

#[test]
fn a_chain_is_followed_to_what_is_not_well() {
    let chain = |role, name| {
        with_facts(role, name, |facts| {
            let said = |link: overterm_kube_gitops::facts::Link| {
                format!(
                    "{}: {} {:?}",
                    link.how,
                    link.key,
                    link.verdict.map(|verdict| verdict.state)
                )
            };
            facts.chain().into_iter().map(said).collect::<Vec<_>>()
        })
    };
    assert_eq!(
        chain(Role::Kustomization, "acme-web"),
        [
            "Source: GitRepository flux-system/acme-fleet Some(Ready)",
            "Depends on: Kustomization flux-system/acme-infra Some(Failed)",
        ]
    );
    assert_eq!(
        chain(Role::HelmRelease, "acme-payments"),
        [
            "Chart: HelmChart flux-system/flux-system-acme-payments Some(Ready)",
            "Source: HelmRepository flux-system/acme-charts Some(Ready)",
        ]
    );
    let generated = ["Generated by: ApplicationSet argocd/acme-envs Some(Ready)"];
    assert_eq!(chain(Role::Application, "acme-envs-dev"), generated);
    let cause = |role, name| {
        with_facts(role, name, |facts| facts.root_cause().map(|(object, _)| object.key.clone()))
    };
    let infra = flux_key(Role::Kustomization, "acme-infra");
    assert_eq!(cause(Role::Kustomization, "acme-web"), Some(infra));
    assert_eq!(cause(Role::Kustomization, "acme-apps"), None);
}

#[test]
fn an_application_that_deploys_it_is_found_by_its_name_where_there_is_one() {
    let annotations = json!({ "argocd.argoproj.io/tracking-id": "acme-root:argoproj.io/Application:argocd/acme-web" });
    let mut child = common::application("acme-web", json!({}), json!({}));
    child["metadata"]["annotations"] = annotations;
    let child = read(&child);
    let root = |namespace: &str| {
        let mut root = common::application("acme-root", json!({}), json!({}));
        root["metadata"]["namespace"] = namespace.into();
        read(&root)
    };
    let managed_by = |others: &[Object]| {
        let (detail, peers) = (Detail::default(), Peers::of(others));
        let facts = Facts { object: &child, detail: &detail, peers: &peers, now: NOW };
        let [link] = &facts.chain()[..] else { panic!() };
        (link.key.to_string(), link.verdict.is_some())
    };
    assert_eq!(managed_by(&[root("team-a")]), ("Application team-a/acme-root".into(), true));
    let unknown = ("Application acme-root".to_owned(), false);
    assert_eq!(managed_by(&[]), unknown);
    assert_eq!(managed_by(&[root("team-a"), root("team-b")]), unknown, "which of them nobody says");
}

/// `count` Kustomizations, each waiting for the next; the last failed.
fn waiting(count: usize) -> Vec<Object> {
    let of = |at: usize| {
        let name = format!("acme-{at}");
        let next = format!("acme-{}", at + 1);
        let (spec, ready) = match at + 1 < count {
            true => (
                json!({ "dependsOn": [{ "name": "acme-other" }, { "name": next }] }),
                format!("dependency 'flux-system/{next}' is not ready"),
            ),
            false => (json!({}), "no such file".into()),
        };
        let reason = if at + 1 < count { "DependencyNotReady" } else { "BuildFailed" };
        let status = json!({ "conditions": [common::ready("False", reason, &ready, 60)] });
        read(&flux(Role::Kustomization, &name, spec, status))
    };
    (0..count).map(of).collect()
}

#[test]
fn what_is_missing_to_find_the_cause_is_said_one_by_one() {
    let all = waiting(4);
    let mut known = vec![all[0].clone()];
    let detail = Detail::default();
    let next = |known: &[Object], given_up: &[Key]| {
        let peers = Peers::of(known);
        let facts = Facts { object: &all[0], detail: &detail, peers: &peers, now: NOW };
        facts.missing(|key| given_up.contains(key))
    };
    for object in &all[1..] {
        // First the one that its message names, and not the one that may be well.
        assert_eq!(next(&known, &[]).as_ref(), Some(&object.key));
        known.push(object.clone());
    }
    assert_eq!(next(&known, &[]), None, "the last of them waits for nothing");
    let given_up = [all[1].key.clone()];
    let other = flux_key(Role::Kustomization, "acme-other");
    assert_eq!(next(&all[..1], &given_up), Some(other.clone()));
    assert_eq!(next(&all[..1], &[given_up[0].clone(), other]), None);
    // However long, it isn't followed for ever: nor is a circle.
    let long = waiting(9);
    let peers = Peers::of(&long);
    let facts = Facts { object: &long[0], detail: &detail, peers: &peers, now: NOW };
    assert_eq!(facts.root_cause().unwrap().0.key.name, "acme-5");
    let mut circle = waiting(5);
    circle[3] = read(&flux(
        Role::Kustomization,
        "acme-3",
        json!({ "dependsOn": [{ "name": "acme-0" }] }),
        json!({ "conditions": [common::ready("False", "DependencyNotReady", "acme-0", 60)] }),
    ));
    let peers = Peers::of(&circle[..4]);
    let facts = Facts { object: &circle[0], detail: &detail, peers: &peers, now: NOW };
    assert_eq!(facts.root_cause().unwrap().0.key.name, "acme-3");
}

#[test]
fn an_agent_is_told_why_and_what_from() {
    let brief = |role, name, notes: &[String]| {
        with_facts(role, name, |facts| Brief::of_object(facts, "context kind-fake", notes))
    };
    let notes = ["GitRepository flux-system/acme-x (forbidden)".to_owned()];
    let blocked = brief(Role::Kustomization, "acme-web", &notes).unwrap();
    assert_eq!(
        blocked.question,
        "Why is Flux Kustomization flux-system/acme-web blocked, and what would unblock it?"
    );
    assert_eq!(blocked.subject, "Kustomization/acme-web Blocked");
    let lines: Vec<_> = blocked.text.lines().collect();
    assert_eq!(
        (lines[0], lines[1]),
        (
            "Kubernetes Flux Kustomization flux-system/acme-web, in context kind-fake.",
            "State: Blocked: dependency acme-infra: HealthCheckFailed (2m).",
        )
    );
    assert_eq!(
        lines[lines.len() - 2..],
        [
            "Root cause, along its chain: Kustomization flux-system/acme-infra is Failed: \
             HealthCheckFailed: health check failed after 5m: Deployment/shop/acme-db not ready",
            "Not in this brief, couldn't be read: GitRepository flux-system/acme-x (forbidden).",
        ]
    );
    let titles = |brief: &Brief| brief.parts.iter().map(|part| part.title).collect::<Vec<_>>();
    assert_eq!(titles(&blocked), ["conditions", "chain"]);

    let failed = brief(Role::Application, "acme-web", &[]).unwrap();
    assert_eq!(titles(&failed), ["operation", "history"]);
    let operation = &failed.parts[0].text;
    let said = "Resources that failed to sync:\n- Deployment shop/acme-web: admission webhook \
                denied the request";
    assert!(operation.ends_with(said), "{operation}");
    assert_eq!(failed.parts[1].text, "Newest first:\n- 5d0c1e2, deployed 120m ago");
    let unsynced = brief(Role::Application, "acme-api", &[]).unwrap();
    assert_eq!(unsynced.parts[1].text, "- Deployment shop/api: OutOfSync");

    let stuck = brief(Role::Application, "globex-batch", &[]).unwrap();
    assert_eq!(stuck.question, "Why is Argo CD Application argocd/globex-batch stuck?");
    let source = brief(Role::GitRepository, "acme-broken", &[]).unwrap();
    let asks = "Why does Flux GitRepository flux-system/acme-broken fail to fetch, and what \
                should change?";
    assert_eq!(source.question, asks);
    assert_eq!(
        brief(Role::Application, "acme-shop-prod", &[]).unwrap_err(),
        "Application argocd/acme-shop-prod is Ready (Synced, Healthy): Ask Why is for one that is \
         Failed, Blocked or Stuck."
    );
}

/// Every object has something secret wherever one may have it.
#[test]
fn no_words_hold_a_secret() {
    let cluster = cluster();
    let peers = Peers::of(cluster.iter().map(|(object, _)| object));
    let mut briefs = 0;
    for (object, detail) in &cluster {
        let facts = Facts { object, detail, peers: &peers, now: NOW };
        let page = (facts.sources(), facts.revisions(), facts.settings(), facts.operation());
        let brief = Brief::of_object(&facts, "context kind-fake", &[]);
        briefs += usize::from(brief.is_ok());
        let all = format!("{page:?} {:?} {:?} {brief:?}", facts.conditions(), facts.chain());
        for secret in [SECRET, TOKEN, "hunter22"] {
            assert!(!all.contains(secret), "{}: {all}", object.key);
        }
    }
    assert!(briefs > 8, "{briefs}");
}

// An app that only marks tell of.

const CONTEXT: &str = "kind-fake";

/// What was read for a brief.
#[derive(Default)]
struct Reads {
    objects: Vec<Workload>,
    pods: HashMap<MemberKey, Vec<Child>>,
    events: HashMap<MemberKey, Vec<Event>>,
    notes: Vec<String>,
}

fn brief_of(members: Vec<Member>, reads: &Reads, of: Option<&str>) -> Result<Brief, String> {
    let apps = apps_of(members);
    let app = apps.iter().next().unwrap();
    let marks = Marks::All(Reason::NotServed);
    let about = About { app, marks: &marks, context: CONTEXT };
    let key = |object: &Workload| MemberKey {
        kind: object.kind.clone(),
        namespace: object.namespace.clone(),
        name: object.name.clone(),
    };
    let objects = reads.objects.iter().map(|object| (key(object), object)).collect();
    let pods = reads.pods.iter().map(|(key, pods)| (key.clone(), pods.iter().collect())).collect();
    let read = Read {
        context: CONTEXT,
        of,
        objects: &objects,
        pods: &pods,
        events: &reads.events,
        notes: &reads.notes,
    };
    Brief::of_app(&about, &read, "context kind-fake", NOW)
}

fn api() -> Member {
    let mut api = tracked_in("shop", "api", "Deployment", "acme-shop");
    api.images = vec!["registry.acme.example/acme/api:1.4".into()];
    api
}

#[test]
fn an_agent_is_told_of_an_app_by_its_marks() {
    let mut api = with(api(), Health::Degraded, "rollout stalled (ProgressDeadlineExceeded)");
    api.finding.as_mut().unwrap().detail = Some("it has timed out progressing".into());
    let key = api.key.clone();
    let whole = json!({
        "apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": { "name": "api", "namespace": "shop", "generation": 2, "annotations": { "x": SECRET } },
        "spec": { "replicas": 3, "template": { "spec": { "containers": [
            { "image": "acme/api:1.4", "env": [{ "name": "PW", "value": SECRET }], "args": [SECRET] },
        ] } } },
        "status": { "observedGeneration": 2, "replicas": 4, "updatedReplicas": 1, "readyReplicas": 3,
            "conditions": [
                common::condition("Available", "True", "MinimumReplicasAvailable", "", 9_000),
                common::condition(
                    "Progressing", "False", "ProgressDeadlineExceeded",
                    &format!("ReplicaSet timed out\npassword={SECRET}"), 600,
                ),
                "odd",
            ] },
    });
    let pod = |name: &str, health, why: &str| Child {
        what: What::Pod,
        namespace: "shop".into(),
        name: name.into(),
        created: None,
        owner: None,
        copied: None,
        finding: Some(Finding { health: Some(health), why: why.into(), ..Default::default() }),
    };
    let mut pods = vec![pod("api-7d-x", Health::Degraded, "CrashLoopBackOff, 12 restarts")];
    pods.extend((0..11).map(|at| pod(&format!("api-6c-{at}"), Health::Healthy, "ready")));
    let event = Event {
        is_warning: true,
        reason: "BackOff".into(),
        message: "Back-off restarting failed container".into(),
        count: 40,
        at: Some(NOW - 90_000),
        by: Some("kubelet".into()),
    };
    let reads = Reads {
        objects: vec![Workload::read(whole.to_string().as_bytes()).unwrap().unwrap()],
        pods: HashMap::from([(key.clone(), pods)]),
        events: HashMap::from([(key, vec![event])]),
        notes: vec!["Service shop/web (forbidden)".into()],
    };
    let members = vec![
        api,
        unread(tracked_in("shop", "sync", "CronJob", "acme-shop"), "its last run isn't read yet"),
        by_row(tracked_in("shop", "web", "Deployment", "acme-shop")),
        tracked_in("shop", "web", "PodDisruptionBudget", "acme-shop"),
    ];
    let brief = brief_of(members, &reads, None).unwrap();
    assert_eq!(
        brief.question,
        "Why is Argo CD app acme-shop Degraded — rollout stalled (ProgressDeadlineExceeded), \
         Deployment shop/api?"
    );
    assert_eq!(brief.subject, "acme-shop Degraded");
    let lines: Vec<_> = brief.text.lines().collect();
    for line in [
        "Kubernetes Argo CD app acme-shop, read from the marks that Argo CD leaves on its \
         objects, in context kind-fake.",
        "Argo CD runs in another cluster — not in your kubeconfig.",
        "Not known here: sync status, repository and path, target and live revision, sync policy \
         (automated, prune, selfHeal), last sync, project. That is in the Application, in Argo \
         CD's cluster.",
        "Its objects:",
        "- Deployment shop/api: Degraded — rollout stalled (ProgressDeadlineExceeded) — it has \
         timed out progressing",
        "- CronJob shop/sync: not read yet",
        "- Deployment shop/web: Healthy — ready (from its row)",
        "Images: registry.acme.example/acme/api:1.4.",
        "Read Deployment shop/api with: kubectl --context kind-fake -n shop describe \
         deployment.apps api",
        "Its Application, against your own Argo CD server (never this kubeconfig): argocd app get \
         acme-shop",
        "Not in this brief, couldn't be read: Service shop/web (forbidden).",
    ] {
        assert!(lines.contains(&line), "{line}\n\n{}", brief.text);
    }
    let parts: Vec<_> = brief.parts.iter().map(|part| (part.title, &*part.text)).collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(
        parts[0],
        (
            "conditions",
            "Deployment shop/api:\n  3 wanted, 4 current, 1 updated, 3 ready\n  Available True \
             (MinimumReplicasAvailable) — for 150m\n  Progressing False (ProgressDeadlineExceeded): \
             ReplicaSet timed out password=•••••• — for 10m"
        )
    );
    let pods: Vec<_> = parts[1].1.lines().collect();
    assert_eq!((parts[1].0, pods.len()), ("pods", 12));
    assert_eq!(pods[1], "  api-7d-x: Degraded — CrashLoopBackOff, 12 restarts");
    assert_eq!(pods[11], "  … 2 more");
    assert_eq!(
        parts[2],
        (
            "events",
            "Events of Deployment shop/api, newest first:\nWarning BackOff ×40 (90s ago) \
             [kubelet]: Back-off restarting failed container"
        )
    );
    assert!(!format!("{brief:?}").contains(SECRET));
}

#[test]
fn an_agent_is_not_told_more_than_is_known() {
    let nothing = Reads::default();
    let healthy = brief_of(vec![api()], &nothing, None).unwrap_err();
    let said = "Argo CD app acme-shop is Ready (1 object ready): Ask Why is for one that isn't.";
    assert_eq!(healthy, said);
    // By a label that charts have too.
    let labels = [(common::apps::LABEL, "acme-shop")];
    let probable = marked(kind("Deployment"), (Some("shop"), "api"), &[], &labels);
    let probable = by_row(with(probable, Health::Progressing, "1/2 ready"));
    let of = "health of the 1 object bound here; other namespaces not read";
    let brief = brief_of(vec![probable], &nothing, Some(of)).unwrap();
    let asks = "Why is app acme-shop (probably Argo CD's) still Progressing — 1/2 ready, \
                Deployment shop/api?";
    assert_eq!(brief.question, asks);
    assert!(!brief.text.contains("argocd app get"), "{}", brief.text);
    assert!(brief.text.contains("Not known here: "));
    assert!(brief.text.contains(of));
    assert!(brief.text.contains("Some of it is from rows alone"));
    assert_eq!(brief.parts, []);
}
