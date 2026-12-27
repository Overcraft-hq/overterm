//! How each object is, rule by rule: the Mac app's cases with its answers.

mod common;

use common::*;
use overterm_kube_gitops::ladder::{Peers, State, Tag, Verdict};
use overterm_kube_gitops::message::LINE;
use overterm_kube_gitops::object::{Key, Object, Role, Suspension, Tool};
use overterm_kube_gitops::summary::{Judged, counts, judged};
use serde_json::{Value, json};

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;

fn find<'a>(all: &'a [Judged], role: Role, name: &str) -> &'a Judged<'a> {
    let found = all.iter().find(|one| one.object.key.role == role && one.object.key.name == name);
    found.unwrap_or_else(|| panic!("{role:?} {name}"))
}

/// An Application in `argocd` that deploys to `shop`.
fn app(spec: Value, status: Value) -> Value {
    application("acme-shop", with(json!({ "destination": { "namespace": "shop" } }), spec), status)
}

fn kustomization(name: &str, spec: Value, status: Value) -> Value {
    let whole = json!({
        "interval": "5m", "path": "./apps",
        "sourceRef": { "kind": "GitRepository", "name": "acme-fleet" },
    });
    flux(Role::Kustomization, name, with(whole, spec), status)
}

fn at(object: &Value, now: i64, peers: &[Value]) -> Verdict {
    let (object, peers) = (read(object), peers.iter().map(read).collect::<Vec<_>>());
    Verdict::of(&object, now, &Peers::of(peers.iter().chain([&object])))
}

fn now(object: &Value) -> Verdict {
    at(object, NOW, &[])
}

#[track_caller]
fn is(verdict: &Verdict, state: State, why: &str) {
    assert_eq!((verdict.state, &*verdict.why), (state, why));
}

fn synced(health: &str) -> Value {
    json!({ "sync": { "status": "Synced" }, "health": { "status": health } })
}

fn out_of_sync(operation: Value) -> Value {
    json!({
        "sync": { "status": "OutOfSync", "revision": TARGET }, "health": { "status": "Healthy" },
        "operationState": operation,
    })
}

fn prune_off() -> Value {
    json!({ "syncPolicy": { "automated": { "prune": false } } })
}

#[test]
fn every_made_up_object_is_as_it_should_be() {
    use Role::*;
    use State::*;
    let objects = all();
    let judged = judged(&objects, NOW, &[]);
    for (role, name, state, why) in [
        (Application, "acme-shop-prod", Ready, "Synced, Healthy"),
        (Application, "acme-api", Failed, "Degraded"),
        (
            Application,
            "acme-web",
            Failed,
            "auto-sync failed for 77e1a02 and won't retry it: one or more synchronization tasks \
             completed unsuccessfully",
        ),
        (Application, "acme-new", Progressing, "syncing 77e1a02 40s"),
        (
            Application,
            "globex-batch",
            Stuck,
            "syncing 26m: waiting for completion of hook batch/Job/migrate",
        ),
        (Application, "acme-admin", Drift, "OutOfSync, auto-sync off"),
        (Application, "acme-old-fail", Ready, "Synced, Healthy"),
        (Application, "acme-remote", Ready, "Synced, Healthy"),
        (ApplicationSet, "acme-envs", Ready, "its Applications are up to date"),
        (
            ApplicationSet,
            "globex-broken-set",
            Failed,
            "failed to get params for generator: repo not found",
        ),
        (GitRepository, "acme-fleet", Ready, "fetched main@a77b0d1"),
        (
            GitRepository,
            "acme-broken",
            Failed,
            "AuthenticationFailed: failed to checkout and determine revision: unable to clone \
             'https://git.acme.example/acme/broken.git': authentication required",
        ),
        (Kustomization, "acme-apps", Ready, "applied main@a77b0d1"),
        (
            Kustomization,
            "acme-cron",
            Failed,
            "main@c03f9aa failed (BuildFailed); main@a77b0d1 still applied",
        ),
        (
            Kustomization,
            "acme-infra",
            Failed,
            "HealthCheckFailed: health check failed after 5m: Deployment/shop/acme-db not ready",
        ),
        (Kustomization, "acme-web", Blocked, "dependency acme-infra: HealthCheckFailed"),
        (Kustomization, "acme-api", Blocked, "source acme-broken: AuthenticationFailed"),
        (Kustomization, "acme-jobs", Paused, "suspended 12d ago by overterm"),
        (Kustomization, "globex-remote", Ready, "applied main@a77b0d1"),
        (
            HelmRelease,
            "globex-redis",
            Failed,
            "InstallFailed: Helm install failed for release shop/globex-redis: context deadline \
             exceeded",
        ),
        (HelmRelease, "acme-payments", Failed, "upgrade to 1.5.0 failed; rolled back to 1.4.2"),
        (HelmChart, "flux-system-acme-payments", Ready, "fetched 1.5.0"),
        (HelmRepository, "acme-charts", Ready, "Ready"),
        (OciRepository, "acme-manifests", Ready, "fetched sha256:1f2e3d4"),
    ] {
        is(&find(&judged, role, name).verdict, state, why);
    }

    // What needs a person first.
    let states: Vec<State> = judged.iter().map(|one| one.verdict.state).collect();
    assert!(states.is_sorted(), "{states:?}");
    assert_eq!(states[0], Failed);
    let counts = counts(&judged);
    assert_eq!((counts[&Blocked], counts[&Paused], counts[&Drift]), (2, 1, 1));
    assert_eq!(counts.values().sum::<usize>(), objects.len());
}

#[test]
fn tags_are_beside_a_state_and_none_in_place_of_it() {
    let objects = all();
    let judged = judged(&objects, NOW, &[]);
    let tags = |role, name| &find(&judged, role, name).verdict.tags;
    assert_eq!(
        *tags(Role::Kustomization, "acme-jobs"),
        [Tag::Last("HealthCheckFailed".into())],
        "what it was when it was paused"
    );
    assert_eq!(*tags(Role::Application, "acme-admin"), [Tag::Manual]);
    let old = tags(Role::Application, "acme-old-fail");
    assert_eq!(*old, [Tag::LastSyncFailed(Some(NOW - 2 * DAY))]);
    assert_eq!(old[0].said(NOW), "last sync failed 2d ago");
    assert_eq!(
        *tags(Role::Application, "acme-api"),
        [Tag::SeveralSources, Tag::ValuesFromRepository],
        "nothing of the sync that failed: it is Degraded"
    );
    assert!(tags(Role::Application, "acme-shop-prod").is_empty());
}

#[test]
fn what_a_controller_that_is_down_says_may_be_old() {
    let objects: Vec<Object> = wholes()
        .iter()
        .filter(|whole| whole["metadata"]["name"] == "acme-apps")
        .map(read)
        .collect();
    let stale = judged(&objects, NOW, &[Tool::Flux]);
    assert_eq!(
        (stale[0].verdict.state, &*stale[0].verdict.tags),
        (State::Ready, &[Tag::MayBeStale][..])
    );
    assert!(judged(&objects, NOW, &[Tool::ArgoCd])[0].verdict.tags.is_empty());

    let seen = |seconds| with(synced("Healthy"), json!({ "reconciledAt": ago(seconds) }));
    let unseen = now(&app(json!({ "syncPolicy": automated() }), seen(2_400)));
    assert_eq!(unseen.tags, [Tag::NotReconciledFor(2_400)]);
    assert_eq!(unseen.tags[0].said(NOW), "not reconciled for 40m");
    assert!(now(&app(json!({ "syncPolicy": automated() }), seen(540))).tags.is_empty());
}

#[test]
fn argo_cds_rules_in_their_order() {
    let of = |spec, status| now(&app(spec, status));
    let error = json!({
        "sync": { "status": "OutOfSync" }, "health": { "status": "Healthy" },
        "conditions": [{ "type": "ComparisonError", "message": "rpc error: repository not accessible" }],
    });
    is(
        &of(json!({}), error),
        State::Failed,
        "ComparisonError: rpc error: repository not accessible",
    );
    is(&of(json!({}), synced("Missing")), State::Failed, "Missing while Synced");
    // A new one that has nothing yet hasn't failed.
    let started = json!({
        "phase": "Running", "startedAt": ago(30), "syncResult": { "revision": TARGET },
    });
    let new = with(out_of_sync(started), json!({ "health": { "status": "Missing" } }));
    is(&of(prune_off(), new), State::Progressing, "syncing 77e1a02 30s");
    let again = json!({
        "phase": "Running", "startedAt": ago(120), "retryCount": 2,
        "message": "retrying: one or more objects failed",
    });
    is(
        &of(prune_off(), out_of_sync(again)),
        State::Failed,
        "retrying (attempt 3): retrying: one or more objects failed",
    );

    let failed = out_of_sync(json!({
        "phase": "Failed", "finishedAt": ago(300), "message": "hook failed",
        "syncResult": { "revision": TARGET },
    }));
    let verdict = of(prune_off(), failed.clone());
    is(&verdict, State::Failed, "auto-sync failed for 77e1a02 and won't retry it: hook failed");
    assert_eq!(verdict.since, Some(NOW - 5 * MINUTE));
    let retried = json!({ "syncPolicy": { "automated": {}, "retry": { "limit": 5 } } });
    is(&of(retried, failed.clone()), State::Failed, "sync failed for 77e1a02: hook failed");
    is(&of(json!({}), failed), State::Failed, "sync failed for 77e1a02: hook failed");

    let ending = with(
        synced("Healthy"),
        json!({ "operationState": { "phase": "Terminating", "startedAt": ago(900) } }),
    );
    is(&of(json!({}), ending), State::Stuck, "terminating 15m");

    // It did sync what git has, and the cluster is still another.
    let done = out_of_sync(json!({
        "phase": "Succeeded", "finishedAt": ago(60), "syncResult": { "revision": TARGET },
    }));
    is(
        &of(prune_off(), done.clone()),
        State::Drift,
        "OutOfSync after syncing 77e1a02: self-heal is off, or a difference isn't ignored",
    );
    is(
        &of(json!({ "syncPolicy": automated() }), done),
        State::Drift,
        "OutOfSync after syncing 77e1a02: a difference Argo CD doesn't ignore",
    );
    let pruned = |count: usize| {
        let one = json!({
            "kind": "ConfigMap", "name": "a", "namespace": "shop", "status": "OutOfSync",
            "requiresPruning": true,
        });
        let kept = json!({ "kind": "Deployment", "name": "web", "namespace": "shop" });
        let resources: Vec<Value> = std::iter::repeat_n(one, count).chain([kept]).collect();
        with(out_of_sync(Value::Null), json!({ "resources": resources }))
    };
    is(&of(prune_off(), pruned(2)), State::Drift, "2 resources need pruning; prune is off");
    is(&of(prune_off(), pruned(1)), State::Drift, "1 resource needs pruning; prune is off");
    let off = json!({ "syncPolicy": { "automated": { "enabled": false } } });
    is(&of(off, out_of_sync(Value::Null)), State::Drift, "OutOfSync, auto-sync off");

    is(&of(json!({}), synced("Suspended")), State::Ready, "Synced, Suspended");
    let progressing = json!({
        "sync": { "status": "Synced" },
        "health": { "status": "Progressing", "message": "waiting for rollout" },
    });
    is(&of(json!({}), progressing), State::Progressing, "Progressing: waiting for rollout");
    let unknown = json!({ "sync": { "status": "Unknown" }, "health": { "status": "Healthy" } });
    is(
        &of(json!({}), unknown),
        State::Unknown,
        "Argo CD can't compare it with its source (sync Unknown)",
    );
    is(&of(json!({}), json!({})), State::Unknown, "Argo CD says nothing of it yet");
    is(&of(json!({}), synced("Odd")), State::Unknown, "Synced, Odd");
}

#[test]
fn what_auto_sync_does_by_itself_is_no_drift() {
    let auto = || json!({ "syncPolicy": automated() });
    let resource = json!({
        "kind": "ConfigMap", "name": "a", "status": "OutOfSync", "requiresPruning": true,
    });
    let pruning = with(out_of_sync(Value::Null), json!({ "resources": [resource] }));
    let pruning = with_metadata(app(auto(), pruning), json!({ "creationTimestamp": ago(60) }));
    is(&now(&pruning), State::Progressing, "auto-sync on, syncing 77e1a02 soon");
    let ending = out_of_sync(json!({
        "phase": "Terminating", "startedAt": ago(60), "syncResult": { "revision": TARGET },
    }));
    is(&now(&app(auto(), ending)), State::Progressing, "auto-sync on, syncing 77e1a02 soon");

    // One that was never synced: since it was made.
    let made = |since| {
        let whole = app(auto(), out_of_sync(Value::Null));
        now(&with_metadata(whole, json!({ "creationTimestamp": ago(since) })))
    };
    is(&made(180), State::Progressing, "auto-sync on, syncing 77e1a02 soon");
    let late = made(181);
    is(&late, State::Drift, "auto-sync on, not started for 77e1a02");
    assert_eq!(late.since, Some(NOW - 181_000));
}

#[test]
fn argo_cds_edges_pass_with_time_alone() {
    // The last sync was of an older revision, 170 seconds ago.
    let not_started = app(
        prune_off(),
        out_of_sync(json!({
            "phase": "Succeeded", "finishedAt": ago(170), "syncResult": { "revision": OLDER },
        })),
    );
    is(&now(&not_started), State::Progressing, "auto-sync on, syncing 77e1a02 soon");
    let after = at(&not_started, NOW + 20_000, &[]);
    is(&after, State::Drift, "auto-sync on, not started for 77e1a02");
    assert_eq!(after.since, Some(NOW - 170_000));

    let running = app(
        prune_off(),
        out_of_sync(json!({
            "phase": "Running", "startedAt": ago(590), "syncResult": { "revision": TARGET },
        })),
    );
    is(&now(&running), State::Progressing, "syncing 77e1a02 9m50s");
    let stuck = at(&running, NOW + 20_000, &[]);
    is(&stuck, State::Stuck, "syncing 10m");
    assert_eq!(stuck.since, Some(NOW - 590_000));
}

#[test]
fn fluxs_rules_in_their_order() {
    let one = |spec, conditions: Value| {
        now(&kustomization("acme-apps", spec, json!({ "conditions": conditions })))
    };
    let unknown = || ready("Unknown", "Progressing", "", 60);
    let paused = one(json!({ "suspend": true }), json!([ready("False", "BuildFailed", "", 60)]));
    is(&paused, State::Paused, "suspended");
    assert_eq!(paused.tags, [Tag::Last("BuildFailed".into())]);

    let stalled = condition("Stalled", "True", "InvalidPath", "path not found", 0);
    is(
        &one(json!({}), json!([unknown(), stalled])),
        State::Failed,
        "stalled: InvalidPath: path not found",
    );
    let retrying = condition("Reconciling", "True", "ProgressingWithRetry", "timeout waiting", 0);
    is(
        &one(json!({}), json!([unknown(), retrying])),
        State::Failed,
        "retrying after: timeout waiting",
    );
    // Whatever its reason.
    is(
        &one(json!({}), json!([ready("False", "SomethingNew", "eh", 60)])),
        State::Failed,
        "SomethingNew: eh",
    );
    let release = flux(
        Role::HelmRelease,
        "acme-web",
        json!({ "chart": { "spec": {
            "chart": "web", "sourceRef": { "kind": "HelmRepository", "name": "acme" },
        } } }),
        json!({
            "conditions": [ready("True", "UpgradeSucceeded", "", 60)],
            "history": [{ "chartVersion": "2.0.0", "status": "failed" }],
        }),
    );
    is(&now(&release), State::Failed, "2.0.0 failed");
    is(&one(json!({}), json!([])), State::Unknown, "no Ready condition yet");
}

#[test]
fn fluxs_edges_pass_with_time_alone() {
    let reconciling = kustomization(
        "acme-apps",
        json!({}),
        json!({ "conditions": [
            ready("Unknown", "Progressing", "", 60),
            condition("Reconciling", "True", "Progressing", "applying", 590),
        ] }),
    );
    is(&now(&reconciling), State::Progressing, "reconciling: applying");
    is(&at(&reconciling, NOW + 20_000, &[]), State::Stuck, "reconciling for 10m: applying");

    // One that looks every minute isn't stuck after two.
    let often = |since| {
        let conditions = json!([condition("Reconciling", "True", "Progressing", "", since)]);
        now(&kustomization("x", json!({ "interval": "1m" }), json!({ "conditions": conditions })))
    };
    assert_eq!((often(300).state, often(301).state), (State::Progressing, State::Stuck));

    // Its source has another revision than it tried.
    let source = flux(
        Role::GitRepository,
        "acme-fleet",
        json!({ "url": "https://git.acme.example/acme/shop.git", "interval": "1m" }),
        json!({
            "conditions": [ready("True", "Succeeded", "", 60)],
            "artifact": { "revision": format!("main@sha1:{TARGET}"), "lastUpdateTime": ago(30) },
        }),
    );
    let applied = format!("main@sha1:{APPLIED}");
    let behind = kustomization(
        "acme-apps",
        json!({ "retryInterval": "1m" }),
        json!({
            "conditions": [ready("True", "ReconciliationSucceeded", "", 60)],
            "lastAppliedRevision": applied, "lastAttemptedRevision": applied,
        }),
    );
    let peers = [source];
    is(&at(&behind, NOW, &peers), State::Progressing, "fetched main@77e1a02, applying it");
    is(
        &at(&behind, NOW + 400_000, &peers),
        State::Drift,
        "fetched main@77e1a02, not applied; main@a77b0d1 applied",
    );
    // It was fetched 30 seconds ago, and has an interval and a retry's; where
    // that isn't said, two intervals.
    let after = |whole: &Value, seconds: i64| at(whole, NOW + (seconds - 30) * 1_000, &peers).state;
    let mut unsaid = behind.clone();
    unsaid["spec"]["retryInterval"] = Value::Null;
    for (whole, patience) in [(&behind, 360), (&unsaid, 600)] {
        assert_eq!(after(whole, patience), State::Progressing);
        assert_eq!(after(whole, patience + 1), State::Drift);
    }

    // Its controller hasn't looked at its last change.
    let lagging = with_metadata(
        kustomization(
            "acme-apps",
            json!({}),
            json!({
                "conditions": [ready("True", "ReconciliationSucceeded", "", 60)],
                "observedGeneration": 3,
            }),
        ),
        json!({
            "generation": 4,
            "managedFields": [
                { "manager": "kubectl", "time": ago(30), "fieldsV1": { "f:spec": { "f:path": {} } } },
                { "manager": "kustomize-controller", "time": ago(10), "fieldsV1": { "f:status": {} } },
            ],
        }),
    );
    assert_eq!(read(&lagging).spec_changed, Some(NOW - 30_000), "the newest who has its spec");
    is(&now(&lagging), State::Progressing, "Flux is looking at its latest change");
    // Flux writes -1 before it has looked at all, and a server restored from a
    // copy may be behind.
    for seen in [-1, 5] {
        let mut whole = lagging.clone();
        whole["status"]["observedGeneration"] = json!(seen);
        assert_eq!(now(&whole).state, State::Ready, "{seen}");
    }
    is(
        &at(&lagging, NOW + MINUTE, &[]),
        State::Unknown,
        "not yet looked at (generation 4, last looked at 3)",
    );
}

#[test]
fn a_dependency_is_followed_as_far_as_it_was_read() {
    let waits = |name: &str, on: Value, message: &str| {
        let conditions = json!([ready("False", "DependencyNotReady", message, 60)]);
        kustomization(name, json!({ "dependsOn": on }), json!({ "conditions": conditions }))
    };
    let on = |name: &str| json!([{ "name": name }]);
    let web = waits("acme-web", on("acme-infra"), "dependency not ready");
    let infra = waits("acme-infra", on("cert-manager"), "");
    let failed = json!({ "conditions": [ready("False", "HealthCheckFailed", "", 60)] });
    let cert_manager = kustomization("cert-manager", json!({}), failed);
    is(
        &at(&web, NOW, &[infra.clone(), cert_manager]),
        State::Blocked,
        "dependency acme-infra ← cert-manager: HealthCheckFailed",
    );
    is(&at(&web, NOW, &[infra]), State::Blocked, "dependency acme-infra: not ready");
    is(&now(&web), State::Blocked, "dependency not ready: dependency not ready");

    // A circle ends, and so does a long chain.
    let round = waits("acme-infra", on("acme-web"), "");
    is(&at(&web, NOW, &[round]), State::Blocked, "dependency acme-infra: not ready");
    let links: Vec<Value> = (0..20)
        .map(|link| waits(&format!("link-{link}"), on(&format!("link-{}", link + 1)), ""))
        .collect();
    is(
        &at(&links[0], NOW, &links[1..]),
        State::Blocked,
        "dependency link-1 ← link-2 ← link-3 ← link-4 ← link-5: not ready",
    );
    let suspended = kustomization("acme-infra", json!({ "suspend": true }), json!({}));
    is(&at(&web, NOW, &[suspended]), State::Blocked, "dependency acme-infra: suspended");
}

#[test]
fn a_releases_chart_that_was_fetched_and_not_applied() {
    let release = |spec: Value, attempted: &str, digest: Option<String>| {
        flux(
            Role::HelmRelease,
            "acme-web",
            with(json!({ "interval": "5m", "retryInterval": "1m" }), spec),
            json!({
                "conditions": [ready("True", "UpgradeSucceeded", "", 60)],
                "lastAttemptedRevision": attempted, "lastAttemptedRevisionDigest": digest,
                "history": [{ "chartVersion": "2.0.0", "status": "deployed" }],
            }),
        )
    };
    let acme = json!({ "kind": "HelmRepository", "name": "acme" });
    let template = json!({ "chart": { "spec": { "chart": "web", "sourceRef": acme } } });
    let chart = [flux(
        Role::HelmChart,
        "flux-system-acme-web",
        json!({ "chart": "web", "sourceRef": acme, "interval": "5m" }),
        json!({
            "conditions": [ready("True", "ChartPullSucceeded", "", 60)],
            "artifact": { "revision": "2.1.0", "lastUpdateTime": ago(30) },
        }),
    )];
    let (later, behind) = (NOW + 400_000, release(template.clone(), "2.0.0", None));
    is(&at(&behind, NOW, &chart), State::Progressing, "fetched 2.1.0, applying it");
    is(&at(&behind, later, &chart), State::Drift, "fetched 2.1.0, not applied; 2.0.0 deployed");
    let tried = release(template, "2.1.0", None);
    is(&at(&tried, later, &chart), State::Ready, "2.0.0 deployed");

    // A tag isn't the chart's version: the digests say what was tried.
    let digest = |part: &str| format!("sha256:{}", part.repeat(8));
    let oci = [flux(
        Role::OciRepository,
        "acme-web-chart",
        json!({ "url": "oci://ghcr.io/acme/charts/web", "interval": "5m" }),
        json!({
            "conditions": [ready("True", "Succeeded", "", 60)],
            "artifact": {
                "revision": format!("latest@{}", digest("1f2e3d4c")), "lastUpdateTime": ago(30),
            },
        }),
    )];
    let named = json!({ "chartRef": { "kind": "OCIRepository", "name": "acme-web-chart" } });
    let with_digest = |digest| at(&release(named.clone(), "2.0.0", digest), later, &oci);
    is(
        &with_digest(Some(digest("9a8b7c6d"))),
        State::Drift,
        "fetched sha256:1f2e3d4, not applied; 2.0.0 deployed",
    );
    is(&with_digest(Some(digest("1f2e3d4c"))), State::Ready, "2.0.0 deployed");
    is(&with_digest(None), State::Ready, "2.0.0 deployed");
}

#[test]
fn a_source_or_a_chart_that_is_unwell_blocks_what_takes_from_it() {
    let objects = all();
    let release = objects.iter().find(|one| one.key.name == "acme-payments").unwrap();
    let mut chart = read(
        wholes()
            .iter()
            .find(|whole| whole["metadata"]["name"] == "flux-system-acme-payments")
            .unwrap(),
    );
    chart.conditions[0].status = "False".into();
    chart.conditions[0].reason = Some("ChartPullError".into());
    let verdict = Verdict::of(release, NOW, &Peers::of([&chart]));
    is(&verdict, State::Blocked, "chart flux-system-acme-payments: ChartPullError");
    assert_eq!(verdict.since, Some(NOW - 10 * MINUTE));
    // One that a person stopped blocks nothing: what it fetched last is there.
    let own =
        overterm_kube_gitops::object::Own::Flux(Box::new(overterm_kube_gitops::object::Flux {
            suspended: Some(Suspension::default()),
            ..chart.flux().unwrap().clone()
        }));
    let chart = Object { own, ..chart };
    let verdict = Verdict::of(release, NOW, &Peers::of([&chart]));
    is(&verdict, State::Failed, "upgrade to 1.5.0 failed; rolled back to 1.4.2");
    let key = Key::new(Role::HelmChart, Some("flux-system"), "flux-system-acme-payments");
    assert_eq!(chart.key, key);
}

#[test]
fn why_is_one_short_line() {
    let line = "the webhook admission.acme.example denied the request for a reason that goes on";
    let long: Vec<String> = (1..=40).map(|at| format!("line {at}: {line}")).collect();
    let long = long.join("\n");
    let degraded = json!({
        "sync": { "status": "Synced" }, "health": { "status": "Degraded", "message": long },
    });
    let failed = app(
        prune_off(),
        out_of_sync(json!({
            "phase": "Failed", "finishedAt": ago(60), "message": long,
            "syncResult": { "revision": TARGET },
        })),
    );
    let kept = read(&failed).application().unwrap().operation.clone().unwrap().message.unwrap();
    assert!(kept.chars().count() > LINE && kept.contains('\n'), "all of it is still there");
    for whole in [app(json!({}), degraded), failed.clone()] {
        let verdict = now(&whole);
        assert_eq!(verdict.state, State::Failed);
        assert_eq!(verdict.why.chars().count(), LINE, "{}", verdict.why);
        assert!(!verdict.why.contains('\n') && verdict.why.ends_with('…'), "{}", verdict.why);
    }
    let start = "auto-sync failed for 77e1a02 and won't retry it: line 1: the webhook";
    assert!(now(&failed).why.starts_with(start));
}

#[test]
fn a_suspension_says_since_when_and_by_whom() {
    let objects = all();
    let judged = judged(&objects, NOW, &[]);
    let jobs = find(&judged, Role::Kustomization, "acme-jobs");
    let suspended = Suspension { at: Some(NOW - 12 * DAY), by: Some("overterm".into()) };
    assert_eq!(jobs.object.flux().unwrap().suspended, Some(suspended));
    assert_eq!(jobs.verdict.since, Some(NOW - 12 * DAY));
}

#[test]
fn a_clock_that_is_wrong_ends_nowhere_odd() {
    let running =
        app(prune_off(), out_of_sync(json!({ "phase": "Running", "startedAt": ago(-90) })));
    is(&now(&running), State::Progressing, "syncing 0s");
    for object in wholes() {
        for time in [i64::MIN, 0, i64::MAX] {
            at(&object, time, &wholes());
        }
    }
}
