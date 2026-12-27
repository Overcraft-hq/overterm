//! Made-up objects of Argo CD and Flux, as a GET answers them: one for each way
//! one can be, and something secret wherever a real one may have it. They are the
//! Mac app's own.
#![allow(dead_code, reason = "each test takes what it needs")]

pub mod apps;
pub mod lists;
pub mod page;

use std::time::Duration;

use overterm_kube_gitops::object::{Object, Role};
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::walk::Walk;
use overterm_kube_rows::wire::{Heard, Now, Step};
use serde_json::{Value, json};

/// The time in every test: 2027-01-15T08:00:00Z, in milliseconds since 1970.
pub const NOW: i64 = 1_800_000_000_000;
/// In every place that is never read.
pub const SECRET: &str = "s3cr3t-sentinel";
/// In every address that signs in.
pub const TOKEN: &str = "ghp_fake";

pub const APPLIED: &str = "a77b0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c";
pub const ATTEMPTED: &str = "c03f9aa1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7";
pub const TARGET: &str = "77e1a02b3c4d5e6f7a8b9c0d1e2f3a4b5c6d7e8f";
pub const OLDER: &str = "5d0c1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8d";

pub const SOURCE: &str = "source.toolkit.fluxcd.io/v1";
pub const HERE: &str = "https://kubernetes.default.svc";

/// So many seconds before [`NOW`], as an object writes it.
pub fn ago(seconds: i64) -> String {
    let at = NOW / 1_000 - seconds;
    let (day, second) = (at.div_euclid(86_400), at.rem_euclid(86_400));
    // Days are counted on until the year and the month they are in.
    let (mut year, mut left) = (1970, day);
    let days_in =
        |year: i64| 365 + i64::from(year % 4 == 0 && (year % 100 != 0 || year % 400 == 0));
    while left >= days_in(year) {
        left -= days_in(year);
        year += 1;
    }
    let months = [31, days_in(year) - 337, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 0;
    while left >= months[month] {
        left -= months[month];
        month += 1;
    }
    let (hour, minute, second) = (second / 3_600, second / 60 % 60, second % 60);
    format!("{year}-{:02}-{:02}T{hour:02}:{minute:02}:{second:02}Z", month + 1, left + 1)
}

pub fn condition(kind: &str, status: &str, reason: &str, message: &str, since: i64) -> Value {
    json!({
        "type": kind, "status": status, "reason": reason, "message": message,
        "lastTransitionTime": ago(since),
    })
}

pub fn ready(status: &str, reason: &str, message: &str, since: i64) -> Value {
    condition("Ready", status, reason, message, since)
}

/// `with`'s keys in `value`, whatever it had there.
pub fn with(mut value: Value, with: Value) -> Value {
    if let (Some(to), Value::Object(from)) = (value.as_object_mut(), with) {
        to.extend(from);
    }
    value
}

pub fn object(api_version: &str, kind: &str, namespace: &str, name: &str, body: Value) -> Value {
    let metadata = json!({ "name": name, "namespace": namespace });
    let mut whole = with(json!({ "apiVersion": api_version, "kind": kind }), body);
    whole["metadata"] = with(metadata, whole["metadata"].take());
    whole
}

pub fn application(name: &str, spec: Value, status: Value) -> Value {
    let body = json!({ "spec": spec, "status": status });
    object("argoproj.io/v1alpha1", "Application", "argocd", name, body)
}

pub fn flux(role: Role, name: &str, spec: Value, status: Value) -> Value {
    let version = match role {
        Role::HelmRelease => "helm.toolkit.fluxcd.io/v2".into(),
        _ => format!("{}/v1", role.group()),
    };
    object(&version, role.kind(), "flux-system", name, json!({ "spec": spec, "status": status }))
}

pub fn read(whole: &Value) -> Object {
    let answer = serde_json::to_vec(whole).unwrap();
    Object::read(&answer, NOW).unwrap().unwrap_or_else(|| panic!("{whole}"))
}

pub fn automated() -> Value {
    json!({ "automated": { "prune": true, "selfHeal": true } })
}

/// A source, and what it is rendered with in every way there is.
pub fn source_with_values() -> Value {
    json!({
        "repoURL": "https://git.acme.example/acme/shop.git", "path": "deploy/fake-prod",
        "targetRevision": "main",
        "helm": {
            "values": format!("password: {SECRET}"), "valuesObject": { "password": SECRET },
            "parameters": [{ "name": "pw", "value": SECRET }],
            "fileParameters": [{ "name": SECRET, "path": SECRET }],
        },
        "directory": { "jsonnet": {
            "extVars": [{ "name": "pw", "value": SECRET }],
            "tlas": [{ "name": "pw", "value": SECRET }],
        } },
        "plugin": { "env": [{ "name": "PW", "value": SECRET }] },
        "kustomize": { "patches": [{ "patch": format!("value: {SECRET}") }] },
    })
}

/// Every object as the cluster has it.
pub fn wholes() -> Vec<Value> {
    let mut all = applications();
    all.extend(sources());
    all.extend(kustomizations());
    all.extend(releases());
    all
}

/// Every object, read.
pub fn all() -> Vec<Object> {
    wholes().iter().map(read).collect()
}

fn applications() -> Vec<Value> {
    let with_values = source_with_values();
    let fleet = |path: &str| {
        json!({
            "repoURL": "https://git.acme.example/acme/fleet.git", "path": path,
            "targetRevision": "main",
        })
    };
    let shop = json!({ "server": HERE, "namespace": "shop" });
    let auto = automated();
    let mut all = vec![
        with_metadata(
            application(
                "acme-shop-prod",
                json!({
                    "project": "acme", "source": with_values, "destination": shop,
                    "syncPolicy": auto,
                }),
                json!({
                    "sync": {
                        "status": "Synced", "revision": APPLIED,
                        "comparedTo": { "source": with_values },
                    },
                    "health": { "status": "Healthy" },
                    "history": [
                        { "id": 0, "revision": OLDER, "deployedAt": ago(86_400), "source": with_values },
                        { "id": 1, "revision": APPLIED, "deployedAt": ago(3_600), "source": with_values },
                    ],
                    "operationState": {
                        "phase": "Succeeded", "startedAt": ago(3_660), "finishedAt": ago(3_600),
                        "operation": { "sync": {
                            "source": with_values,
                            "manifests": [format!("kind: Secret\nstringData:\n  pw: {SECRET}")],
                        } },
                        "syncResult": { "revision": APPLIED, "source": with_values },
                    },
                    "resources": [{
                        "group": "apps", "version": "v1", "kind": "Deployment",
                        "namespace": "shop", "name": "shop-api", "status": "Synced",
                    }],
                    "summary": { "images": ["registry.acme.example/shop-api:a77b0d1"] },
                    "reconciledAt": ago(60),
                }),
            ),
            json!({ "annotations": {
                "kubectl.kubernetes.io/last-applied-configuration": format!(r#"{{"pw":"{SECRET}"}}"#),
            } }),
        ),
        with_metadata(
            application(
                "acme-api",
                json!({
                    "sources": [
                        {
                            "repoURL": "oci://ghcr.io/acme/charts", "chart": "api",
                            "targetRevision": "1.5.0", "helm": { "valuesObject": { "pw": SECRET } },
                        },
                        {
                            "repoURL": "git@git.acme.example:acme/shop", "targetRevision": "main",
                            "ref": "values",
                        },
                    ],
                    "destination": shop, "syncPolicy": auto,
                }),
                json!({
                    "sync": { "status": "OutOfSync", "revision": "", "revisions": ["1.5.0", TARGET] },
                    "health": { "status": "Degraded" },
                    "resourceHealthSource": "appTree",
                    "operationState": {
                        "phase": "Failed", "startedAt": ago(800), "finishedAt": ago(720),
                        "message": format!(
                            "one or more objects failed to apply, reason: fetching \
                             https://bot:{TOKEN}@git.acme.example/acme/shop.git failed:\n  \
                             apiVersion: v1\n  kind: Secret\n  data:\n    pw: {SECRET}"
                        ),
                        "syncResult": {
                            "revisions": ["1.5.0", TARGET],
                            "sources": [{
                                "repoURL": "oci://ghcr.io/acme/charts", "helm": { "values": SECRET },
                            }],
                        },
                    },
                    "resources": [{
                        "group": "apps", "version": "v1", "kind": "Deployment",
                        "namespace": "shop", "name": "api", "status": "OutOfSync",
                    }],
                }),
            ),
            json!({ "namespace": "team-a" }),
        ),
        application(
            "acme-web",
            json!({ "source": fleet("apps/web"), "destination": shop, "syncPolicy": auto }),
            json!({
                "sync": { "status": "OutOfSync", "revision": TARGET },
                "health": { "status": "Healthy" },
                "history": [{ "revision": OLDER, "deployedAt": ago(7_200) }],
                "operationState": {
                    "phase": "Failed", "startedAt": ago(780), "finishedAt": ago(720),
                    "message": "one or more synchronization tasks completed unsuccessfully",
                    "syncResult": {
                        "revision": TARGET,
                        "resources": [{
                            "kind": "Deployment", "name": "acme-web", "namespace": "shop",
                            "status": "SyncFailed", "message": "admission webhook denied the request",
                        }],
                    },
                },
            }),
        ),
        application(
            "acme-new",
            json!({ "source": fleet("apps/new"), "destination": shop, "syncPolicy": auto }),
            json!({
                "sync": { "status": "OutOfSync", "revision": TARGET },
                "health": { "status": "Missing" },
                "operationState": {
                    "phase": "Running", "startedAt": ago(40), "syncResult": { "revision": TARGET },
                },
            }),
        ),
        application(
            "globex-batch",
            json!({
                "source": {
                    "repoURL": "https://git.globex.example/globex/ops.git", "path": "batch",
                    "targetRevision": "v1.4",
                },
                "destination": shop, "syncPolicy": auto,
            }),
            json!({
                "sync": { "status": "OutOfSync", "revision": TARGET },
                "health": { "status": "Healthy" },
                "operationState": {
                    "phase": "Running", "startedAt": ago(26 * 60),
                    "message": "waiting for completion of hook batch/Job/migrate",
                },
            }),
        ),
        application(
            "acme-admin",
            json!({ "source": fleet("apps/admin"), "destination": shop }),
            json!({
                "sync": { "status": "OutOfSync", "revision": TARGET },
                "health": { "status": "Healthy" },
                "history": [{ "revision": OLDER, "deployedAt": ago(3_600) }],
            }),
        ),
        application(
            "acme-old-fail",
            json!({ "source": fleet("apps/old"), "destination": shop, "syncPolicy": auto }),
            json!({
                "sync": { "status": "Synced", "revision": APPLIED },
                "health": { "status": "Healthy" },
                "history": [{ "revision": APPLIED, "deployedAt": ago(86_400) }],
                "operationState": {
                    "phase": "Failed", "startedAt": ago(2 * 86_400), "finishedAt": ago(2 * 86_400),
                    "syncResult": { "revision": OLDER },
                },
            }),
        ),
        application(
            "acme-remote",
            json!({
                "source": fleet("apps/remote"), "syncPolicy": auto,
                "destination": { "server": "https://fake-prod.example:6443", "namespace": "shop" },
            }),
            json!({
                "sync": { "status": "Synced", "revision": APPLIED }, "health": { "status": "Healthy" },
            }),
        ),
        set(
            "acme-envs",
            json!({
                "generators": [{ "list": { "elements": [{ "env": "dev", "pw": SECRET }, { "env": "prod" }] } }],
                "template": { "spec": { "source": with_values } },
            }),
            condition("ResourcesUpToDate", "True", "ApplicationSetUpToDate", "", 600),
        ),
        set(
            "globex-broken-set",
            json!({ "generators": [{ "git": { "repoURL": "https://git.globex.example/globex/ops.git" } }] }),
            condition(
                "ErrorOccurred",
                "True",
                "ApplicationGenerationFromParamsError",
                "failed to get params for generator: repo not found",
                300,
            ),
        ),
    ];
    for env in ["dev", "prod"] {
        let namespace = format!("envs-{env}");
        all.push(with_metadata(
            application(
                &format!("acme-envs-{env}"),
                json!({
                    "source": fleet(&format!("envs/{env}")), "syncPolicy": auto,
                    "destination": { "server": HERE, "namespace": namespace },
                }),
                json!({
                    "sync": { "status": "Synced", "revision": APPLIED },
                    "health": { "status": "Healthy" },
                }),
            ),
            json!({ "ownerReferences": [{
                "apiVersion": "argoproj.io/v1alpha1", "kind": "ApplicationSet", "name": "acme-envs",
                "uid": "set-1", "controller": true,
            }] }),
        ));
    }
    all
}

pub fn with_metadata(mut whole: Value, metadata: Value) -> Value {
    whole["metadata"] = with(whole["metadata"].take(), metadata);
    whole
}

fn set(name: &str, spec: Value, condition: Value) -> Value {
    let body = json!({ "spec": spec, "status": { "conditions": [condition] } });
    object("argoproj.io/v1alpha1", "ApplicationSet", "argocd", name, body)
}

fn sources() -> Vec<Value> {
    let applied = format!("main@sha1:{APPLIED}");
    let stored = || ready("True", "Succeeded", "stored artifact", 600);
    vec![
        with_metadata(
            flux(
                Role::GitRepository,
                "acme-fleet",
                json!({
                    "url": format!("https://user:{TOKEN}@git.acme.example/acme/shop.git"),
                    "interval": "1m", "ref": { "branch": "main" },
                }),
                json!({
                    "observedGeneration": 1,
                    "conditions": [ready("True", "Succeeded", "stored artifact", 3_600)],
                    "artifact": { "revision": applied, "lastUpdateTime": ago(3_600) },
                }),
            ),
            json!({ "generation": 1 }),
        ),
        flux(
            Role::GitRepository,
            "acme-broken",
            json!({
                "url": "https://git.acme.example/acme/broken.git", "interval": "1m",
                "ref": { "branch": "main" },
            }),
            json!({ "conditions": [ready(
                "False",
                "AuthenticationFailed",
                &format!(
                    "failed to checkout and determine revision: unable to clone \
                     'https://bot:{TOKEN}@git.acme.example/acme/broken.git': authentication required"
                ),
                1_800,
            )] }),
        ),
        flux(
            Role::OciRepository,
            "acme-manifests",
            json!({ "url": "oci://ghcr.io/acme/manifests", "interval": "5m", "ref": { "tag": "latest" } }),
            json!({
                "conditions": [stored()],
                "artifact": {
                    "revision": format!("latest@sha256:{}", "1f2e3d4c".repeat(8)),
                    "lastUpdateTime": ago(600),
                    "metadata": {
                        "org.opencontainers.image.source": "https://git.acme.example/acme/shop",
                        "org.opencontainers.image.revision": applied,
                    },
                },
            }),
        ),
        flux(
            Role::OciRepository,
            "globex-charts",
            json!({ "url": "oci://ghcr.io/globex/charts/redis", "interval": "10m" }),
            json!({
                "conditions": [stored()],
                "artifact": {
                    "revision": format!("18.2.0@sha256:{}", "9a8b7c6d".repeat(8)),
                    "lastUpdateTime": ago(600),
                },
            }),
        ),
        flux(
            Role::HelmRepository,
            "acme-charts",
            json!({ "url": "https://charts.acme.example", "interval": "10m" }),
            json!({ "conditions": [stored()] }),
        ),
        flux(
            Role::HelmChart,
            "flux-system-acme-payments",
            json!({
                "chart": "payments", "version": "1.5.0", "interval": "10m",
                "sourceRef": { "kind": "HelmRepository", "name": "acme-charts" },
            }),
            json!({
                "conditions": [ready("True", "ChartPullSucceeded", "pulled 'payments' chart", 600)],
                "artifact": { "revision": "1.5.0", "lastUpdateTime": ago(600) },
            }),
        ),
    ]
}

fn kustomizations() -> Vec<Value> {
    let applied = format!("main@sha1:{APPLIED}");
    let in_shop = json!({ "targetNamespace": "shop" });
    let of = |name: &str, spec: Value, status: Value| {
        let whole = json!({
            "interval": "10m", "prune": true,
            "sourceRef": { "kind": "GitRepository", "name": "acme-fleet" },
        });
        let status = with(json!({ "observedGeneration": 1 }), status);
        let whole = flux(Role::Kustomization, name, with(whole, spec), status);
        with_metadata(whole, json!({ "generation": 1 }))
    };
    let done = |since| {
        json!({
            "conditions": [ready("True", "ReconciliationSucceeded", &format!("Applied revision: {applied}"), since)],
            "lastAppliedRevision": applied, "lastAttemptedRevision": applied,
        })
    };
    vec![
        of(
            "acme-apps",
            json!({
                "path": "./deploy/fake-dev", "patches": [{ "patch": format!("value: {SECRET}") }],
                "postBuild": { "substitute": { "PW": SECRET } },
            }),
            with(
                done(3_600),
                json!({ "inventory": { "entries": [
                    { "id": "shop_shop-api_apps_Deployment", "v": "v1" },
                    { "id": "shop_shop-api__Service", "v": "v1" },
                ] } }),
            ),
        ),
        of(
            "acme-cron",
            with(json!({ "path": "./apps/cron" }), in_shop.clone()),
            json!({
                "conditions": [ready(
                    "False",
                    "BuildFailed",
                    &format!(
                        "kustomize build failed: accumulating resources:\n---\napiVersion: v1\n\
                         kind: Secret\nstringData:\n  pw: {SECRET}"
                    ),
                    480,
                )],
                "lastAppliedRevision": applied,
                "lastAttemptedRevision": format!("main@sha1:{ATTEMPTED}"),
            }),
        ),
        of(
            "acme-infra",
            with(json!({ "path": "./infra" }), in_shop.clone()),
            with(
                done(0),
                json!({ "conditions": [ready(
                    "False",
                    "HealthCheckFailed",
                    "health check failed after 5m: Deployment/shop/acme-db not ready",
                    600,
                )] }),
            ),
        ),
        of(
            "acme-web",
            with(
                json!({ "path": "./apps/web", "dependsOn": [{ "name": "acme-infra" }] }),
                in_shop.clone(),
            ),
            json!({ "conditions": [ready(
                "False",
                "DependencyNotReady",
                "dependency 'flux-system/acme-infra' is not ready",
                120,
            )] }),
        ),
        of(
            "acme-api",
            with(
                json!({
                    "path": "./apps/api",
                    "sourceRef": { "kind": "GitRepository", "name": "acme-broken" },
                }),
                in_shop.clone(),
            ),
            json!({ "conditions": [ready(
                "False",
                "ArtifactFailed",
                "Source artifact not found, retrying in 30s",
                120,
            )] }),
        ),
        with_metadata(
            of(
                "acme-jobs",
                with(json!({ "path": "./apps/jobs", "suspend": true }), in_shop.clone()),
                json!({
                    "observedGeneration": 2,
                    "conditions": [ready("False", "HealthCheckFailed", "health check failed", 13 * 86_400)],
                    "lastAppliedRevision": format!("main@sha1:{OLDER}"),
                }),
            ),
            json!({
                "generation": 2,
                "managedFields": [
                    {
                        "manager": "kustomize-controller", "operation": "Update",
                        "time": ago(13 * 86_400), "fieldsType": "FieldsV1",
                        "fieldsV1": { "f:status": { "f:conditions": {} } },
                    },
                    {
                        "manager": "overterm", "operation": "Update", "time": ago(12 * 86_400),
                        "fieldsType": "FieldsV1", "fieldsV1": { "f:spec": { "f:suspend": {} } },
                    },
                ],
            }),
        ),
        of(
            "globex-remote",
            with(
                json!({
                    "path": "./edge",
                    "kubeConfig": { "secretRef": { "name": "globex-edge-kubeconfig" } },
                }),
                in_shop,
            ),
            done(600),
        ),
    ]
}

fn releases() -> Vec<Value> {
    let digest = format!("sha256:{}", "9a8b7c6d".repeat(8));
    vec![
        flux(
            Role::HelmRelease,
            "globex-redis",
            json!({
                "interval": "10m", "targetNamespace": "shop",
                "chartRef": { "kind": "OCIRepository", "name": "globex-charts" },
                "values": { "auth": { "password": SECRET } },
            }),
            json!({
                "conditions": [
                    ready(
                        "False",
                        "InstallFailed",
                        "Helm install failed for release shop/globex-redis: context deadline exceeded",
                        900,
                    ),
                    condition("Stalled", "True", "RetriesExceeded", "Failed to install after 3 attempt(s)", 900),
                ],
                "lastAttemptedRevision": "18.2.0", "lastAttemptedRevisionDigest": digest,
            }),
        ),
        flux(
            Role::HelmRelease,
            "acme-payments",
            json!({
                "interval": "10m", "targetNamespace": "shop",
                "valuesFrom": [{ "kind": "Secret", "name": "acme-payments-values" }],
                "chart": { "spec": {
                    "chart": "payments", "version": "1.5.0",
                    "sourceRef": { "kind": "HelmRepository", "name": "acme-charts" },
                } },
                "values": { "pw": SECRET },
            }),
            json!({
                "conditions": [ready(
                    "False",
                    "RollbackSucceeded",
                    "Helm rollback to previous release shop/acme-payments.v4 with chart payments@1.4.2 succeeded",
                    240,
                )],
                "lastAttemptedRevision": "1.5.0",
                "history": [
                    { "chartName": "payments", "chartVersion": "1.4.2", "status": "deployed", "version": 6, "lastDeployed": ago(240) },
                    { "chartName": "payments", "chartVersion": "1.5.0", "status": "failed", "version": 5, "lastDeployed": ago(300) },
                    { "chartName": "payments", "chartVersion": "1.4.2", "status": "superseded", "version": 4, "lastDeployed": ago(86_400) },
                ],
            }),
        ),
    ]
}

/// What a server serves that answers with `groups`, as a page reads it: whatever
/// is asked, one after another.
pub fn discovered(groups: Vec<Value>) -> Discovery {
    let answer = json!({
        "kind": "APIGroupDiscoveryList", "apiVersion": "apidiscovery.k8s.io/v2", "items": groups,
    });
    let mut walk = Walk::new(1);
    let now = Now { since: Duration::ZERO, clock: NOW };
    while let Some(step) = walk.next(now) {
        let Step::Ask { request, ask, .. } = step else { continue };
        let body = match &*ask.path {
            "/version" => json!({ "minor": "34", "gitVersion": "v1.34.2" }),
            "/apis" => answer.clone(),
            _ => json!({ "kind": "APIGroupDiscoveryList", "items": [] }),
        };
        let body = body.to_string();
        let heard = Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() };
        walk.heard(request, heard, now);
    }
    walk.outcome().unwrap().unwrap().discovery
}
