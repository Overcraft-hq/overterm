//! What an answer becomes, and what of it never does.

mod common;

use common::*;
use overterm_kube_gitops::detail::{Deployed, Detail, Failure, Resource};
use overterm_kube_gitops::ladder::{Peers, Verdict};
use overterm_kube_gitops::message::LINE;
use overterm_kube_gitops::object::{
    Artifact, AutoSync, Destination, Key, Managed, Object, Page, Release, Role,
};
use overterm_kube_gitops::owner::Mark;
use overterm_kube_gitops::repository::Repository;
use overterm_kube_rows::kind::Kind;
use proptest::prelude::*;
use serde_json::{Value, json};

/// The names under which something secret may be.
fn forbidden() -> impl Iterator<Item = &'static str> {
    include_str!("common/forbidden.txt").split_whitespace()
}

fn find(name: &str, role: Role) -> Object {
    let mut all = all().into_iter();
    all.find(|one| one.key.role == role && one.key.name == name).unwrap()
}

fn application_with(spec: Value, status: Value) -> Object {
    read(&application("acme-shop", spec, status))
}

/// All that anybody can see of an object.
fn everything(whole: &Value) -> String {
    let object = read(whole);
    let verdict = Verdict::of(&object, NOW, &Peers::of([&object]));
    let tags: Vec<String> = verdict.tags.iter().map(|tag| tag.said(NOW)).collect();
    let sources: Vec<String> = object.sources.iter().map(ToString::to_string).collect();
    let detail = Detail::read(whole.to_string().as_bytes()).unwrap();
    format!("{object:#?}{verdict:#?}{tags:?}{sources:?}{}{detail:#?}", object.revision())
}

#[test]
fn a_secret_is_never_read() {
    let wholes = wholes();
    let raw = Value::from(wholes.clone()).to_string();
    // They are full of it.
    for carrier in [
        "comparedTo",
        "manifests",
        "valuesObject",
        "extVars",
        "tlas",
        "postBuild",
        "elements",
        "last-applied-configuration",
        "kind: Secret",
        SECRET,
        TOKEN,
    ] {
        assert!(raw.contains(carrier), "{carrier}");
    }
    for whole in &wholes {
        let seen = everything(whole);
        assert!(!seen.contains(SECRET) && !seen.contains(TOKEN), "{seen}");
    }
}

/// Puts what is secret under every forbidden name, in every object there is in
/// `value`: a version of Argo CD or Flux that is yet to come may do so.
fn plant(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.values_mut().for_each(plant);
            for name in forbidden() {
                map.insert(name.into(), json!({ "password": SECRET, "list": [SECRET] }));
            }
        }
        Value::Array(list) => list.iter_mut().for_each(plant),
        _ => {}
    }
}

#[test]
fn a_secret_is_never_read_wherever_it_is() {
    for mut whole in wholes() {
        let before = everything(&whole);
        plant(&mut whole);
        assert!(whole.to_string().matches(SECRET).count() > 100);
        assert_eq!(everything(&whole), before);
    }
}

#[test]
fn a_secret_or_a_config_map_is_no_object_of_these() {
    for kind in ["Secret", "ConfigMap"] {
        let whole = json!({
            "apiVersion": "v1", "kind": kind, "metadata": { "name": "acme", "namespace": "shop" },
            "data": { "password": SECRET }, "stringData": { "password": SECRET },
        });
        assert_eq!(Object::read(whole.to_string().as_bytes(), NOW).unwrap(), None);
        // Nor where a list says it is one.
        let list = json!({ "items": [whole] }).to_string();
        let page = Page::read(list.as_bytes(), &applications(), NOW).unwrap();
        assert!(page.objects.is_empty());
        let detail = Detail::read(whole.to_string().as_bytes()).unwrap();
        assert_eq!(detail, Detail::default());
    }
    let whole = application("x", json!({}), json!({}));
    let of = |key: &str, value: Value| with(whole.clone(), json!({ key: value })).to_string();
    for other in [
        of("kind", json!("AppProject")),
        of("apiVersion", json!("argoproj.io.example/v1alpha1")),
        of("apiVersion", json!("v1")),
        of("metadata", json!({ "namespace": "argocd" })),
        of("metadata", json!({ "name": "" })),
        of("metadata", Value::Null),
        "null".into(),
        "[]".into(),
        "7".into(),
    ] {
        assert_eq!(Object::read(other.as_bytes(), NOW).unwrap(), None, "{other}");
    }
}

#[test]
fn an_answer_that_is_none_is_a_fault_that_quotes_nothing() {
    let whole = application("x", json!({}), json!({ "health": { "message": SECRET } })).to_string();
    let cut = &whole.as_bytes()[..whole.len() - 3];
    for broken in [cut, b"", b"{\"a\":}", b"\xff\xfe", b"{} {}"] {
        let error = Object::read(broken, NOW).unwrap_err();
        assert!(!format!("{error} {error:?}").contains(SECRET), "{error}");
    }
}

#[test]
fn what_is_said_in_place_of_a_secret() {
    let api = find("acme-api", Role::Application);
    let operation = api.application().unwrap().operation.clone().unwrap();
    assert_eq!(
        operation.message.unwrap(),
        "one or more objects failed to apply, reason: fetching \
         https://git.acme.example/acme/shop.git failed: … manifest omitted"
    );
    assert_eq!(
        find("acme-cron", Role::Kustomization).last_error.unwrap(),
        "BuildFailed: kustomize build failed: accumulating resources: … manifest omitted"
    );
    let fleet = find("acme-fleet", Role::GitRepository);
    assert_eq!(fleet.sources[0].url, "https://git.acme.example/acme/shop.git");
}

#[test]
fn an_address_loses_what_signs_in() {
    let to = |server: &str| {
        let spec = json!({ "destination": { "server": server, "namespace": "shop" } });
        application_with(spec, json!({}))
    };
    let object = to("https://deploy:ghp_fake@kube.acme.example:6443");
    assert_eq!(object.elsewhere(), Some("https://kube.acme.example:6443"));
    assert!(!format!("{object:?}").contains(TOKEN));
    let queried = to("https://kube.acme.example:6443/?token=hunter22&x=1");
    assert!(!format!("{queried:?}").contains("hunter22"), "{queried:?}");

    // In whatever stands where a name should.
    let path = format!("https://u:{TOKEN}@git.acme.example/x");
    let object = application_with(
        json!({ "source": { "path": path } }),
        json!({ "summary": { "images": [path] } }),
    );
    assert_eq!(object.sources[0].path.as_deref(), Some("https://git.acme.example/x"));
    assert!(!format!("{object:?}").contains(TOKEN));

    let bucket = flux(
        Role::Bucket,
        "acme-bucket",
        json!({ "endpoint": "https://acme:hunter22@minio.acme.example", "bucketName": "x" }),
        json!({}),
    );
    assert_eq!(read(&bucket).sources[0].url, "https://minio.acme.example");
}

#[test]
fn an_application_as_it_is_read() {
    let shop = find("acme-shop-prod", Role::Application);
    let app = shop.application().unwrap();
    assert_eq!(app.auto_sync, Some(AutoSync { is_on: true, prunes: true, heals: true }));
    assert_eq!(app.images, ["registry.acme.example/shop-api:a77b0d1"]);
    assert_eq!(app.reconciled, Some(NOW - 60_000));
    assert_eq!((app.sync.as_deref(), app.health.as_deref()), (Some("Synced"), Some("Healthy")));
    assert_eq!(shop.sources[0].to_string(), "acme/shop deploy/fake-prod @main");
    assert_eq!(
        shop.destination,
        Some(Destination { elsewhere: None, namespace: Some("shop".into()) })
    );
    let managed =
        Managed { count: 1, namespaces: ["shop".into()].into(), has_more: false, to_prune: 0 };
    assert_eq!(shop.managed, Some(managed));
    assert_eq!(shop.revisions.applied, [APPLIED]);
    assert_eq!((shop.last_error, shop.parent, shop.made_by), (None, None, None));

    let api = find("acme-api", Role::Application);
    assert_eq!(api.key, Key::new(Role::Application, Some("team-a"), "acme-api"));
    assert!(api.application().unwrap().is_health_elsewhere);
    assert_eq!(api.revisions.wanted, ["1.5.0", TARGET], "one for each source");
    assert_eq!(api.revision(), "→ 1.5.0 · 77e1a02", "nothing was deployed yet");
    assert_eq!(find("acme-web", Role::Application).revision(), "5d0c1e2 → 77e1a02");
    let same = json!({
        "sync": { "status": "OutOfSync", "revision": TARGET }, "history": [{ "revision": TARGET }],
    });
    assert_eq!(application_with(json!({}), same).revision(), "77e1a02", "somebody changed it here");
    let values: Vec<_> = api.sources.iter().map(|source| source.values_for.as_deref()).collect();
    assert_eq!(values, [None, Some("values")]);

    let remote = find("acme-remote", Role::Application);
    assert_eq!(remote.elsewhere(), Some("https://fake-prod.example:6443"));
    let dev = find("acme-envs-dev", Role::Application);
    let set = Key::new(Role::ApplicationSet, Some("argocd"), "acme-envs");
    assert_eq!(dev.made_by, Some(set));
}

#[test]
fn what_an_application_says_of_itself_in_other_ways() {
    let by_name = |name| application_with(json!({ "destination": { "name": name } }), json!({}));
    assert_eq!(by_name("in-cluster").elsewhere(), None);
    assert_eq!(by_name("acme-edge").elsewhere(), Some("acme-edge"));

    let policy = |policy| {
        let object = application_with(json!({ "syncPolicy": policy }), json!({}));
        let app = object.application().unwrap();
        (app.auto_sync, app.retry_limit)
    };
    let off = AutoSync { is_on: false, prunes: false, heals: false };
    assert_eq!(policy(json!({ "automated": { "enabled": false } })), (Some(off), None));
    assert_eq!(policy(json!({ "automated": {} })), (Some(AutoSync { is_on: true, ..off }), None));
    assert_eq!(policy(json!({ "automated": null, "retry": { "limit": -1 } })), (None, Some(-1)));
    assert_eq!(policy(json!({ "retry": {} })), (None, Some(0)), "Go's own, where none is said");

    // `sources` counts where there is any.
    let one = json!({ "repoURL": "https://git.acme.example/acme/a" });
    let other = json!({ "repoURL": "https://git.acme.example/acme/b" });
    let sources = |many: Value| {
        application_with(json!({ "source": one, "sources": many }), json!({})).sources
    };
    assert_eq!(sources(json!([other]))[0].url, "https://git.acme.example/acme/b");
    assert_eq!(sources(json!([]))[0].url, "https://git.acme.example/acme/a");

    // Its last sync says what is deployed, where it has no history.
    let applied = |phase: &str| {
        let operation = json!({ "phase": phase, "syncResult": { "revision": TARGET } });
        application_with(json!({}), json!({ "operationState": operation })).revisions.applied
    };
    assert_eq!(applied("Succeeded"), [TARGET]);
    assert!(applied("Failed").is_empty());

    let by = json!({ "operationState": {
        "phase": "Running", "retryCount": 3,
        "operation": { "initiatedBy": { "username": "ada", "automated": true } },
    } });
    let operation =
        application_with(json!({}), by).application().unwrap().operation.clone().unwrap();
    assert_eq!((operation.by.as_deref(), operation.is_automated), (Some("ada"), true));
    assert_eq!(operation.retries, 3);

    let paths = "argocd.argoproj.io/manifest-generate-paths";
    let whole = application("x", json!({}), json!({}));
    let whole = with_metadata(whole, json!({ "annotations": { paths: ".; ../shared ;;/base" } }));
    assert_eq!(read(&whole).application().unwrap().manifest_paths, [".", "../shared", "/base"]);
}

#[test]
fn fluxs_objects_as_they_are_read() {
    let apps = find("acme-apps", Role::Kustomization);
    let flux_of = |object: &Object| object.flux().unwrap().clone();
    let own = flux_of(&apps);
    assert_eq!((own.interval, own.retry_interval, own.prunes), (Some(600_000), None, true));
    let fleet = Key::new(Role::GitRepository, Some("flux-system"), "acme-fleet");
    assert_eq!(own.source, Some(fleet.clone()), "in its own namespace, where none is said");
    let managed =
        Managed { count: 2, namespaces: ["shop".into()].into(), has_more: false, to_prune: 0 };
    assert_eq!((apps.managed.clone(), apps.revision()), (Some(managed), "main@a77b0d1".into()));
    assert_eq!(apps.sources[0].to_string(), "./deploy/fake-dev");
    assert_eq!((apps.generation, apps.observed_generation), (Some(1), Some(1)));

    let web = flux_of(&find("acme-web", Role::Kustomization));
    let on: Vec<String> = web.depends_on.iter().map(ToString::to_string).collect();
    assert_eq!(on, ["Kustomization flux-system/acme-infra"]);
    let remote = find("globex-remote", Role::Kustomization);
    assert_eq!(remote.elsewhere(), Some("spec.kubeConfig.secretRef globex-edge-kubeconfig"));

    let payments = find("acme-payments", Role::HelmRelease);
    let release = Release {
        chart_version: Some("1.4.2".into()),
        status: Some("deployed".into()),
        deployed: Some(NOW - 240_000),
    };
    assert_eq!(
        (payments.revision(), payments.revisions.release.clone()),
        ("1.4.2".into(), Some(release))
    );
    assert_eq!(payments.sources[0].to_string(), "payments@1.5.0");
    assert_eq!(payments.destination.clone().unwrap().namespace.as_deref(), Some("shop"));
    let charts = Key::new(Role::HelmRepository, Some("flux-system"), "acme-charts");
    assert_eq!(flux_of(&payments).source, Some(charts.clone()));
    let redis = flux_of(&find("globex-redis", Role::HelmRelease));
    let chart = Key::new(Role::OciRepository, Some("flux-system"), "globex-charts");
    assert_eq!((redis.chart, redis.source), (Some(chart), None));

    assert_eq!(flux_of(&find("acme-fleet", Role::GitRepository)).follows.as_deref(), Some("main"));
    let made = find("flux-system-acme-payments", Role::HelmChart);
    assert_eq!(made.sources[0].to_string(), "payments");
    assert_eq!((flux_of(&made).source, made.revision()), (Some(charts), "1.5.0".into()));
    let from = Repository::of("https://git.acme.example/acme/shop").unwrap();
    let manifests = Artifact {
        revision: Some(format!("latest@sha256:{}", "1f2e3d4c".repeat(8))),
        updated: Some(NOW - 600_000),
        made_from: Some((from, Some(format!("main@sha1:{APPLIED}")))),
    };
    assert_eq!(flux_of(&find("acme-manifests", Role::OciRepository)).artifact, Some(manifests));
}

#[test]
fn what_fluxs_objects_say_in_other_ways() {
    let own = |role, spec, status| read(&flux(role, "x", spec, status));
    // A release goes to its own namespace where it names none.
    let release = own(Role::HelmRelease, json!({}), json!({}));
    let here = Destination { elsewhere: None, namespace: Some("flux-system".into()) };
    assert_eq!(release.destination, Some(here));
    let config = json!({ "kubeConfig": { "configMapRef": { "name": "edge" } } });
    let remote = own(Role::Kustomization, config, json!({}));
    assert_eq!(remote.elsewhere(), Some("spec.kubeConfig.configMapRef edge"));
    let odd = own(Role::HelmRelease, json!({ "kubeConfig": {} }), json!({}));
    assert_eq!(odd.elsewhere(), Some("spec.kubeConfig"), "elsewhere all the same");

    let followed = own(Role::OciRepository, json!({ "url": "oci://ghcr.io/acme/x" }), json!({}));
    assert_eq!(followed.flux().unwrap().follows, None);
    let going = own(Role::Kustomization, json!({ "suspend": false }), json!({}));
    assert_eq!(going.flux().unwrap().suspended, None);
    let unsaid = json!({ "conditions": [{ "type": "Ready", "message": "x" }] });
    let unsaid = own(Role::Kustomization, json!({}), unsaid);
    assert_eq!(unsaid.condition("Ready").unwrap().status, "Unknown");
}

/// A mark that turns the direction shows a name's end as its beginning, and one of
/// no width makes two names look the same.
#[test]
fn nothing_is_kept_that_is_not_seen() {
    let status = json!({
        "sync": { "status": "OutOfSync", "revision": "\u{2066}main\u{2069}" },
        "conditions": [{
            "type": "ComparisonError", "status": "True", "lastTransitionTime": ago(5),
            "message": "one\u{1b}[31m\n\ttwo\u{202e} pass\u{200b}word=hunter22",
        }],
    });
    let spec = json!({
        "source": {
            "repoURL": "https://git.acme.example/ac\u{200b}me/shop.git\n",
            "path": "deploy/\u{202e}prod", "targetRevision": "ma\u{0}in",
        },
        "destination": { "name": "a\u{e000}cme\tprod" },
    });
    let whole = application("acme-shop", spec, status);
    let object = application_with(whole["spec"].clone(), whole["status"].clone());
    let source = &object.sources[0];
    assert_eq!(source.path.as_deref(), Some("deploy/prod"));
    assert_eq!(object.destination.as_ref().unwrap().elsewhere.as_deref(), Some("acme prod"));
    assert!(object.conditions[0].message.as_ref().unwrap().starts_with("one[31m\n two password="));
    let seen = everything(&whole);
    assert!(seen.contains("https://git.acme.example/acme/shop.git\""), "{seen}");
    for unseen in ["\\u{", "\\0", "\\t", "hunter22"] {
        assert!(!seen.contains(unseen), "{unseen} in {seen}");
    }
    // Argo CD reads its mark as it is written, and the second is none.
    let parent = |name: &str| {
        let mark = format!("acme-apps:argoproj.io/Application:argocd/{name}");
        let marked = json!({ "annotations": { "argocd.argoproj.io/tracking-id": mark } });
        read(&with_metadata(whole.clone(), marked)).parent.map(|parent| parent.name)
    };
    assert_eq!(parent("acme-shop").as_deref(), Some("acme-apps"));
    assert_eq!(parent("acme-sh\u{200b}op"), None);
}

#[test]
fn who_changed_an_object_last() {
    let entry = |manager: &str, since, fields: Value| json!({ "manager": manager, "time": ago(since), "fieldsV1": { "f:spec": fields } });
    let suspend = || json!({ "f:suspend": {} });
    let fields = [
        entry("ada", 500, suspend()),
        entry("grace", 100, suspend()),
        entry("flux", 50, json!({ "f:path": {} })),
        entry("kubectl", 300, suspend()),
    ];
    let whole = flux(Role::Kustomization, "x", json!({ "suspend": true }), json!({}));
    let object = read(&with_metadata(whole.clone(), json!({ "managedFields": fields })));
    let suspended = object.flux().unwrap().suspended.clone().unwrap();
    assert_eq!((suspended.at, suspended.by.as_deref()), (Some(NOW - 100_000), Some("grace")));
    assert_eq!(object.spec_changed, Some(NOW - 50_000));
    // Nobody remembers.
    assert_eq!(read(&whole).flux().unwrap().suspended, Some(Default::default()));

    let deleted = |at: Value| {
        read(&with_metadata(whole.clone(), json!({ "deletionTimestamp": at }))).is_deleting
    };
    assert!(deleted(json!(ago(5))) && !deleted(Value::Null));
}

#[test]
fn each_source_keeps_its_place_among_the_revisions() {
    let wanted =
        |sync: Value| application_with(json!({}), json!({ "sync": sync })).revisions.wanted;
    assert_eq!(wanted(json!({ "revisions": ["1.5.0", 7, TARGET] })), ["1.5.0", "", TARGET]);
    assert_eq!(wanted(json!({ "revisions": [], "revision": TARGET })), [TARGET]);
    assert!(wanted(json!({ "revision": "" })).is_empty());
}

#[test]
fn a_git_repository_follows_the_first_that_is_said() {
    let follows = |reference: Value| {
        let spec = json!({ "url": "https://git.acme.example/acme/shop", "ref": reference });
        let object = read(&flux(Role::GitRepository, "x", spec, json!({})));
        object.flux().unwrap().follows.clone().unwrap()
    };
    let all = json!({ "branch": "b", "tag": "t", "semver": "s", "name": "n", "commit": "c" });
    for (missing, first) in
        [("", "c"), ("commit", "n"), ("name", "s"), ("semver", "t"), ("tag", "b")]
    {
        let mut some = all.clone();
        let order = ["commit", "name", "semver", "tag", "branch"];
        let gone = order.iter().position(|key| *key == missing).map_or(0, |at| at + 1);
        order[..gone].iter().for_each(|key| {
            some.as_object_mut().unwrap().remove(*key);
        });
        assert_eq!(follows(some), first);
    }
    assert_eq!(follows(Value::Null), "master", "Flux's own");
}

#[test]
fn who_deploys_one_of_these_itself() {
    let labelled = |labels: Value| {
        let whole = application("acme-shop", json!({}), json!({}));
        read(&with_metadata(whole, json!({ "labels": labels }))).parent
    };
    let root = labelled(json!({ "argocd.argoproj.io/instance": "acme-root" })).unwrap();
    assert_eq!(
        (&*root.name, root.role, root.mark),
        ("acme-root", Role::Application, Mark::ArgoInstance)
    );
    assert_eq!(
        labelled(json!({ "argocd.argoproj.io/instance": "acme-shop" })),
        None,
        "it isn't its own"
    );
    let flux = labelled(json!({
        "kustomize.toolkit.fluxcd.io/name": "acme-shop",
        "kustomize.toolkit.fluxcd.io/namespace": "flux-system",
    }));
    assert_eq!(flux.unwrap().to_string(), "Kustomization flux-system/acme-shop");
}

#[test]
fn the_error_that_says_most_is_the_last_error() {
    let of = |status| application_with(json!({}), status).last_error;
    let health = json!({ "status": "Degraded", "message": "health says" });
    let error = json!({
        "health": health,
        "conditions": [
            { "type": "SharedResourceWarning", "message": "shared" },
            { "type": "SyncError", "message": "the error" },
        ],
        "operationState": { "phase": "Failed", "message": "the operation" },
    });
    assert_eq!(of(error).as_deref(), Some("the error"));
    let operation = json!({
        "health": health,
        "operationState": {
            "phase": "Error", "message": "the operation",
            "syncResult": { "resources": [
                { "kind": "Deployment", "name": "ok", "status": "Synced" },
                { "kind": "Deployment", "name": "acme-web", "status": "SyncFailed", "message": "denied" },
            ] },
        },
    });
    assert_eq!(of(operation).as_deref(), Some("the operation — Deployment/acme-web: denied"));
    assert_eq!(of(json!({ "health": health })).as_deref(), Some("health says"));
    let orphans =
        json!({ "conditions": [{ "type": "OrphanedResourceWarning", "message": "3 orphans" }] });
    assert_eq!(of(orphans).as_deref(), Some("OrphanedResourceWarning: 3 orphans"));

    let of = |conditions: Value| {
        read(&flux(Role::Kustomization, "x", json!({}), json!({ "conditions": conditions })))
            .last_error
    };
    let stalled = condition("Stalled", "True", "InvalidPath", "no path", 0);
    let retrying = condition("Reconciling", "True", "ProgressingWithRetry", "again", 0);
    let failed = ready("False", "BuildFailed", "the build", 60);
    assert_eq!(of(json!([retrying, stalled, failed])).as_deref(), Some("BuildFailed: the build"));
    assert_eq!(of(json!([retrying, stalled])).as_deref(), Some("InvalidPath: no path"));
    assert_eq!(of(json!([retrying])).as_deref(), Some("ProgressingWithRetry: again"));
    let released = condition("Released", "False", "UpgradeFailed", "the release", 0);
    let remediated = condition("Remediated", "False", "RollbackFailed", "the rollback", 0);
    assert_eq!(of(json!([remediated, released])).as_deref(), Some("UpgradeFailed: the release"));
    assert_eq!(of(json!([remediated])).as_deref(), Some("RollbackFailed: the rollback"));
    let long = of(json!([ready("False", "BuildFailed", &"x".repeat(1_000), 60)])).unwrap();
    assert_eq!(long.chars().count(), LINE);
}

#[test]
fn an_odd_field_is_left_out_alone() {
    let object = read(&flux(
        Role::Kustomization,
        "k",
        json!({
            "interval": 5, "path": "./apps", "prune": "yes",
            "sourceRef": { "kind": "GitRepository", "name": "fleet" },
            "dependsOn": [7, { "name": "a" }, null, { "namespace": "x" }],
        }),
        json!({ "conditions": [{ "type": "Ready", "status": "True" }, "odd"], "inventory": [1] }),
    ));
    let own = object.flux().unwrap();
    assert_eq!((own.interval, own.prunes), (None, false));
    assert_eq!(own.source.as_ref().unwrap().name, "fleet");
    assert_eq!(own.depends_on, [Key::new(Role::Kustomization, Some("flux-system"), "a")]);
    assert!(object.condition("Ready").unwrap().is_true());
    assert_eq!((object.conditions.len(), object.managed), (1, None));

    // Every place in it holding every odd thing, one at a time.
    fn places(value: &Value, at: &str, all: &mut Vec<String>) {
        let inside = |key: &str| format!("{at}/{}", key.replace('~', "~0").replace('/', "~1"));
        match value {
            Value::Object(map) => map.iter().for_each(|(key, value)| {
                all.push(inside(key));
                places(value, &inside(key), all);
            }),
            Value::Array(list) => list.iter().enumerate().for_each(|(place, value)| {
                all.push(inside(&place.to_string()));
                places(value, &inside(&place.to_string()), all);
            }),
            _ => {}
        }
    }
    for whole in wholes() {
        let mut all = Vec::new();
        places(&whole, "", &mut all);
        for place in all {
            for odd in
                [json!(null), json!(7), json!("x"), json!([[]]), json!({ "a": {} }), json!(1e300)]
            {
                let mut whole = whole.clone();
                *whole.pointer_mut(&place).unwrap() = odd;
                let read = Object::read(whole.to_string().as_bytes(), NOW).unwrap();
                let is_named =
                    place.starts_with("/metadata") || matches!(&*place, "/kind" | "/apiVersion");
                assert!(is_named || read.is_some(), "{place}");
                Detail::read(whole.to_string().as_bytes()).unwrap();
            }
        }
    }
}

#[test]
fn an_object_has_an_end_whatever_it_says() {
    let many = |one: Value| Value::from(vec![one; 5_000]);
    let object = application_with(
        json!({ "sources": many(json!({ "repoURL": "https://git.acme.example/acme/a" })) }),
        json!({
            "conditions": many(json!({ "type": "x", "message": "y".repeat(100_000) })).as_array().unwrap()[..20],
            "resources": (0..5_000).map(|at| json!({ "kind": "Pod", "name": "x", "namespace": format!("n{at}") })).collect::<Vec<_>>(),
            "summary": { "images": many(json!("acme/shop:1")) },
        }),
    );
    assert_eq!((object.sources.len(), object.application().unwrap().images.len()), (256, 20));
    let managed = object.managed.unwrap();
    assert_eq!((managed.count, managed.namespaces.len()), (5_000, 64));
    assert!(
        object.conditions.iter().all(|one| one.message.as_ref().unwrap().chars().count() <= 4_096)
    );
    // A name that is too long is none, and no start of it.
    let object = application_with(json!({ "source": { "path": "a/".repeat(5_000) } }), json!({}));
    assert_eq!(object.sources[0].path, None);
    // As deep as anybody likes.
    let deep = format!("{}1{}", "[".repeat(200_000), "]".repeat(200_000));
    let whole = application("x", json!({}), json!({ "sync": "DEEP" })).to_string();
    for whole in [whole.replace("\"DEEP\"", &deep), deep] {
        let _ = Object::read(whole.as_bytes(), NOW);
        let _ = Detail::read(whole.as_bytes());
    }
}

fn applications() -> Kind {
    Kind::new("argoproj.io", "v1alpha1", "applications", true)
}

#[test]
fn a_page_of_a_list() {
    let list = json!({
        "metadata": { "continue": "next-token", "remainingItemCount": 3 },
        "items": [
            { "metadata": { "name": "a", "namespace": "argocd" }, "status": synced() },
            7,
            { "metadata": { "namespace": "argocd" } },
            { "metadata": { "name": "b" } },
        ],
    });
    let page = Page::read(list.to_string().as_bytes(), &applications(), NOW).unwrap();
    let names: Vec<&str> = page.objects.iter().map(|object| &*object.key.name).collect();
    assert_eq!(names, ["a", "b"]);
    let first = &page.objects[0];
    assert_eq!((first.key.role, &*first.api_version), (Role::Application, "argoproj.io/v1alpha1"));
    assert_eq!((page.next.as_deref(), page.remaining), (Some("next-token"), Some(3)));
    // The last page's token is empty.
    let last = json!({ "metadata": { "continue": "" }, "items": null });
    let last = Page::read(last.to_string().as_bytes(), &applications(), NOW).unwrap();
    assert_eq!(last, Page::default());
}

fn synced() -> Value {
    json!({ "sync": { "status": "Synced" }, "health": { "status": "Healthy" } })
}

#[test]
fn what_an_applications_own_page_has() {
    let resource = |name: String, status: &str| {
        json!({
            "group": "apps", "version": "v1", "kind": "Deployment", "namespace": "shop",
            "name": name, "status": status, "health": { "status": "Healthy", "message": SECRET },
        })
    };
    let mut resources = vec![
        resource("fine".into(), "Synced"),
        json!({ "kind": "ConfigMap", "name": "old", "status": "Synced", "requiresPruning": true }),
    ];
    resources.extend((0..60).map(|at| resource(format!("web-{at}"), "OutOfSync")));
    let history: Vec<Value> = (0..14)
        .map(|at| {
            json!({
                "id": at, "revision": format!("{at:07}"), "deployedAt": ago(1_000 - at),
                "source": source_with_values(),
            })
        })
        .collect();
    let failed =
        json!({ "kind": "Job", "name": "migrate", "status": "SyncFailed", "message": "denied" });
    let whole = application(
        "acme-shop",
        json!({}),
        json!({
            "history": history, "resources": resources,
            "operationState": { "syncResult": { "resources": [failed, { "status": "SyncFailed" }] } },
        }),
    );
    let detail = Detail::read(whole.to_string().as_bytes()).unwrap();
    assert_eq!(detail.history.len(), 10);
    let newest =
        Deployed { id: Some(13), revisions: vec!["0000013".into()], at: Some(NOW - 987_000) };
    assert_eq!((&detail.history[0], detail.history[9].id), (&newest, Some(4)));
    let old = Resource {
        group: String::new(),
        version: None,
        kind: "ConfigMap".into(),
        namespace: None,
        name: "old".into(),
        status: Some("Synced".into()),
        health: None,
        needs_pruning: true,
    };
    assert_eq!((detail.unsynced.first.len(), detail.unsynced.more), (50, 11));
    assert_eq!(detail.unsynced.first[0], old);
    let web = &detail.unsynced.first[1];
    assert_eq!(
        (&*web.group, &*web.name, web.health.as_deref()),
        ("apps", "web-0", Some("Healthy"))
    );
    let migrate = Failure {
        kind: "Job".into(),
        namespace: None,
        name: "migrate".into(),
        message: Some("denied".into()),
    };
    assert_eq!((detail.failed.first, detail.failed.more), (vec![migrate], 0));
}

fn any_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<f64>().prop_map(Value::from),
        "\\PC{0,12}".prop_map(Value::from),
        Just(json!("2027-01-15T08:00:00Z")),
        Just(json!("True")),
        Just(json!("OutOfSync")),
    ];
    let keys = "(status|spec|metadata|name|type|conditions|resources|history|revision|chart|\
                source|sources|sync|health|operationState|artifact|inventory|entries|id)";
    leaf.prop_recursive(6, 64, 8, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
            prop::collection::hash_map(keys, inner, 0..6)
                .prop_map(|map| Value::Object(map.into_iter().collect())),
        ]
    })
}

proptest! {
    #[test]
    fn nothing_makes_it_panic(spec in any_json(), status in any_json(), now in any::<i64>()) {
        for role in Role::ALL {
            let version = format!("{}/v1", role.group());
            let body = json!({ "spec": spec, "status": status });
            let whole = object(&version, role.kind(), "shop", "x", body).to_string();
            let object = Object::read(whole.as_bytes(), now).unwrap().unwrap();
            let verdict = Verdict::of(&object, now, &Peers::of([&object]));
            prop_assert!(verdict.why.chars().count() <= LINE);
            verdict.tags.iter().for_each(|tag| drop(tag.said(now)));
            object.revision();
            Detail::read(whole.as_bytes()).unwrap();
        }
    }

    #[test]
    fn bytes_are_read_or_refused(bytes in prop::collection::vec(any::<u8>(), 0..200)) {
        let _ = Object::read(&bytes, NOW);
        let _ = Page::read(&bytes, &applications(), NOW);
        let _ = Detail::read(&bytes);
    }

    #[test]
    fn an_answer_that_was_cut_is_a_fault(which in 0usize..25, at in 0.0f64..1.0) {
        let whole = wholes()[which].to_string();
        let at = whole.floor_char_boundary((whole.len() as f64 * at) as usize);
        prop_assert!(Object::read(&whole.as_bytes()[..at], NOW).is_err());
    }
}
