//! What deploys a checkout: the objects that were read, and the apps that only marks tell
//! of. The checkout is a folder of the test's own, and every name is made up.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use common::apps::{all, by_row, found as finding, kind, marked as with_marks, tracked_in, with};
use common::{application, flux, read};
use overterm_kube_gitops::app::{App, MemberKey};
use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::checkout::marked::{self, Answer, Compared, Of, without_rollouts};
use overterm_kube_gitops::checkout::{
    Asked, Bound, Checkout, Found, Remote, Why, asked_for, found, owners,
};
use overterm_kube_gitops::detail::manages;
use overterm_kube_gitops::health::{Health, Kind};
use overterm_kube_gitops::ladder::{Peers, State};
use overterm_kube_gitops::manifests::{Limits, Manifests};
use overterm_kube_gitops::object::{Object, Role};
use overterm_kube_gitops::owner::{Mark, Owner};
use overterm_kube_gitops::repository::Repository;
use overterm_kube_rows::scope::Scope;
use serde_json::{Value, json};
use tempfile::TempDir;

/// A checkout of `git.acme.example/acme/<repository>`, on a branch of its own.
fn checkout_of(folder: &Path, repository: &str) -> Checkout {
    let address = format!("git@git.acme.example:acme/{repository}.git");
    let remote = |name: &str, address: &str, default: Option<&str>| Remote {
        name: name.into(),
        repository: Repository::of(address).unwrap(),
        default_branch: default.map(Into::into),
    };
    Checkout {
        root: folder.into(),
        remotes: vec![
            remote("fork", "https://git.acme.example/someone/else", Some("develop")),
            remote("origin", &address, Some("main")),
        ],
        branch: Some("fix/orders".into()),
    }
}

fn shop() -> (TempDir, Checkout) {
    let folder = tempfile::tempdir().unwrap();
    for path in ["deploy/fake-dev", "charts/shop", "apps"] {
        fs::create_dir_all(folder.path().join(path)).unwrap();
    }
    let checkout = checkout_of(folder.path(), "shop");
    (folder, checkout)
}

const SHOP: &str = "https://bot:ghp_fake@git.acme.example/acme/shop.git";

fn of_source(source: Value) -> Object {
    let to = json!({ "namespace": "shop" });
    read(&application("acme-shop", json!({ "source": source, "destination": to }), json!({})))
}

fn deployment(name: &str) -> MemberKey {
    MemberKey { kind: Kind::Deployment, namespace: Some("shop".into()), name: name.into() }
}

fn bound(name: &str, owners: Vec<Owner>, images: &[&str]) -> Bound {
    let images = images.iter().map(|image| (*image).into()).collect();
    Bound { key: deployment(name), owners, images }
}

/// Without anything that is bound.
fn by_source(checkout: &Checkout, objects: &[Object]) -> Vec<Found> {
    found(checkout, &[], &[], &Peers::of(objects), "kind-fake")
}

/// Why the one that is found is, and what it tracks.
#[track_caller]
fn only(checkout: &Checkout, objects: &[Object]) -> (String, Option<String>) {
    let found = by_source(checkout, objects);
    let [Found { whys, tracks, .. }] = &found[..] else { panic!("{found:?}") };
    let [why] = &whys[..] else { panic!("{whys:?}") };
    (why.to_string(), tracks.clone())
}

#[test]
fn an_application_is_from_here_by_its_repository_and_path() {
    let (_folder, checkout) = shop();
    let main = Some("tracks main; this branch is fix/orders".to_owned());
    for (path, said) in [
        (json!("./deploy/fake-dev/"), "deploy/fake-dev"),
        (json!("."), "the repository's root"),
        (Value::Null, "the repository's root"),
        (json!("apps/web"), "path apps/web is not on this branch"),
        (json!("../outside"), "outside the checkout: ../outside"),
        (json!("/etc"), "an absolute path: /etc"),
    ] {
        let source = json!({ "repoURL": SHOP, "path": path, "targetRevision": "HEAD" });
        assert_eq!(only(&checkout, &[of_source(source)]), (said.into(), main.clone()));
    }
    for (repository, revision, tracks) in [
        (
            "ssh://git@git.acme.example:22/acme/shop",
            json!("v1.4"),
            "tracks v1.4; this branch is fix/orders",
        ),
        (SHOP, json!("fix/orders"), "tracks fix/orders"),
        (SHOP, Value::Null, "tracks main; this branch is fix/orders"),
    ] {
        let source = json!({ "repoURL": repository, "path": "apps", "targetRevision": revision });
        assert_eq!(only(&checkout, &[of_source(source)]).1.as_deref(), Some(tracks));
    }
    // Another repository; a chart's address is no git repository.
    for source in [
        json!({ "repoURL": "https://git.acme.example/acme/fleet.git", "path": "apps" }),
        json!({ "repoURL": "oci://git.acme.example/acme/shop", "chart": "shop" }),
        json!({ "repoURL": SHOP, "chart": "shop", "targetRevision": "1.0.0" }),
    ] {
        assert_eq!(by_source(&checkout, &[of_source(source)]), []);
    }
    // The same repository under two names, and only one says its default branch.
    let mut twice = checkout.clone();
    twice.remotes.insert(0, Remote { default_branch: None, ..checkout.remotes[1].clone() });
    let source = json!({ "repoURL": SHOP, "path": "apps" });
    let (_, tracks) = only(&twice, &[of_source(source)]);
    assert_eq!(tracks.as_deref(), Some("tracks main; this branch is fix/orders"));
    // Whose remote has no default branch that anybody knows.
    let mut unknown = checkout;
    unknown.remotes.iter_mut().for_each(|remote| remote.default_branch = None);
    unknown.branch = None;
    let source = json!({ "repoURL": SHOP, "path": "apps" });
    let (_, tracks) = only(&unknown, &[of_source(source)]);
    assert_eq!(tracks.as_deref(), Some("tracks the default branch"));
}

#[test]
fn of_several_sources_the_one_that_is_here_counts() {
    let (_folder, checkout) = shop();
    let of = |sources: Value| {
        let app = read(&application("acme-api", json!({ "sources": sources }), json!({})));
        let found = by_source(&checkout, &[app]);
        (found[0].whys.clone(), found[0].tracks.clone())
    };
    let chart = json!({ "repoURL": "oci://ghcr.io/acme/charts", "chart": "api" });
    let values = json!({ "repoURL": SHOP, "targetRevision": "release", "ref": "values" });
    let (whys, tracks) = of(json!([chart, values]));
    let why = "values from this repository".into();
    assert_eq!(whys, [Why::Repository { why, source: Some(1) }]);
    assert_eq!(tracks.unwrap(), "tracks release; this branch is fix/orders");
    let missing = json!({ "repoURL": SHOP, "path": "nowhere", "targetRevision": "release" });
    let here = json!({ "repoURL": SHOP, "path": "apps", "targetRevision": "fix/orders" });
    let (whys, tracks) = of(json!([chart, values, missing, here]));
    assert!(matches!(&whys[..], [Why::Here { at, source: Some(3) }] if at.path() == "apps"));
    assert_eq!(tracks.unwrap(), "tracks fix/orders");
}

fn of_flux(role: Role, name: &str, spec: Value) -> Object {
    read(&flux(role, name, spec, json!({})))
}

#[test]
fn fluxs_objects_are_from_here_through_their_source() {
    let (_folder, checkout) = shop();
    let mut source = flux(
        Role::GitRepository,
        "acme-shop",
        json!({ "url": SHOP, "ref": { "branch": "fix/orders" } }),
        json!({}),
    );
    source["metadata"]["namespace"] = "sources".into();
    let source = read(&source);
    let of = |namespace: Value| {
        let reference =
            json!({ "kind": "GitRepository", "name": "acme-shop", "namespace": namespace });
        of_flux(
            Role::Kustomization,
            "acme-apps",
            json!({ "path": "./deploy/fake-dev", "sourceRef": reference }),
        )
    };
    let found = only(&checkout, &[source.clone(), of(json!("sources"))]);
    assert_eq!(found, ("deploy/fake-dev".into(), Some("tracks fix/orders".into())));
    // In its own namespace there is none of the name.
    assert_eq!(by_source(&checkout, &[source, of(Value::Null)]), []);

    // Flux's own default branch.
    let git = of_flux(Role::GitRepository, "acme-shop", json!({ "url": SHOP }));
    let reference = json!({ "kind": "GitRepository", "name": "acme-shop" });
    let release = |spec: Value| of_flux(Role::HelmRelease, "shop", spec);
    let by_template = release(
        json!({ "chart": { "spec": { "chart": "./charts/shop", "sourceRef": reference } } }),
    );
    let master = Some("tracks master; this branch is fix/orders".to_owned());
    let expected = ("charts/shop".to_owned(), master);
    assert_eq!(only(&checkout, &[git.clone(), by_template]), expected);
    let chart = of_flux(
        Role::HelmChart,
        "shop-chart",
        json!({ "chart": "charts/shop", "sourceRef": reference }),
    );
    let by_chart = release(json!({ "chartRef": { "kind": "HelmChart", "name": "shop-chart" } }));
    assert_eq!(only(&checkout, &[git, chart.clone(), by_chart.clone()]), expected);
    assert_eq!(by_source(&checkout, &[chart, by_chart]), [], "its source wasn't read");
}

#[test]
fn an_artifact_says_what_it_was_built_from() {
    let (_folder, checkout) = shop();
    let from = json!({ "org.opencontainers.image.source": "https://git.acme.example/acme/shop" });
    let oci = |metadata: Value| {
        read(&flux(
            Role::OciRepository,
            "acme-manifests",
            json!({ "url": "oci://git.acme.example/acme/shop", "ref": { "tag": "latest" } }),
            json!({ "artifact": { "revision": "latest@sha256:abc", "metadata": metadata } }),
        ))
    };
    let reference = json!({ "kind": "OCIRepository", "name": "acme-manifests" });
    let apps =
        of_flux(Role::Kustomization, "acme-oci", json!({ "path": "./", "sourceRef": reference }));
    assert_eq!(
        only(&checkout, &[oci(from), apps.clone()]),
        ("an OCI artifact built from this repository".into(), Some("tracks latest".into())),
        "a tag is no other branch"
    );
    assert_eq!(by_source(&checkout, &[oci(json!({})), apps]), []);
}

fn owner(role: Role, namespace: Option<&str>, name: &str, mark: Mark) -> Owner {
    Owner { role, namespace: namespace.map(Into::into), name: name.into(), mark }
}

#[test]
fn each_owner_is_asked_for_once_the_sure_ones_first() {
    let label = owner(Role::Application, None, "acme-web", Mark::AppInstance);
    let flux = owner(Role::Kustomization, Some("flux-system"), "acme-apps", Mark::FluxLabels);
    let argo = owner(Role::Application, Some("team-a"), "acme-web", Mark::TrackingId);
    let web = bound("web", vec![flux.clone(), argo.clone()], &[]);
    let api = bound("api", vec![label.clone(), flux.clone()], &[]);
    let asked = owners(&[web.clone(), api.clone(), web.clone()]);
    let keys = [web.key, api.key];
    assert_eq!(
        asked,
        [(argo, keys[..1].to_vec()), (flux, keys.to_vec()), (label, keys[1..].to_vec())]
    );
    let places: Vec<_> = asked.iter().map(|(owner, _)| asked_for(owner).to_string()).collect();
    let expected = [
        "Application team-a/acme-web",
        "Kustomization flux-system/acme-apps",
        "Application argocd/acme-web",
    ];
    assert_eq!(places, expected);
    let why = Why::Owns(keys.to_vec());
    assert_eq!(why.to_string(), "owns Deployment web, Deployment api");
}

#[test]
fn what_is_not_there_is_said_only_where_that_is_known() {
    let (_folder, checkout) = shop();
    let sure = owner(Role::Application, None, "acme-shop", Mark::TrackingId);
    let label = owner(Role::Application, None, "acme-web", Mark::AppInstance);
    let web = [bound("web", vec![sure.clone(), label.clone()], &[])];
    let of = |owner: &Owner, asked| {
        let owned = [(owner.clone(), vec![deployment("web")], asked)];
        found(&checkout, &web, &owned, &Peers::default(), "kind-fake")
    };
    let gone = of(&sure, Asked::NotThere);
    assert_eq!(gone.len(), 1);
    let said = "managed by Argo CD Application acme-shop (not in kind-fake)";
    assert_eq!(gone[0].whys[0].to_string(), said);
    for (owner, asked) in
        [(&label, Asked::NotThere), (&sure, Asked::Unread), (&label, Asked::Unread)]
    {
        assert_eq!(of(owner, asked), []);
    }
    // Asked for, and gone by the time it was to be shown.
    assert_eq!(of(&sure, Asked::There), []);
}

#[test]
fn an_object_is_there_once_with_every_reason() {
    let (_folder, checkout) = shop();
    let git = of_flux(
        Role::GitRepository,
        "acme-fleet",
        json!({ "url": SHOP, "ref": { "branch": "main" } }),
    );
    let of = |name: &str, path: &str| {
        let reference = json!({ "kind": "GitRepository", "name": "acme-fleet" });
        of_flux(Role::Kustomization, name, json!({ "path": path, "sourceRef": reference }))
    };
    let objects = [git, of("acme-apps", "./deploy/fake-dev"), of("acme-cron", "./apps/cron")];
    let owner = owner(Role::Kustomization, Some("flux-system"), "acme-cron", Mark::FluxLabels);
    let web = [bound("web", vec![owner.clone()], &[])];
    let owned = [(owner, vec![deployment("web")], Asked::There)];
    let found = found(&checkout, &web, &owned, &Peers::of(&objects), "kind-fake");
    let said = |found: &Found| {
        let whys: Vec<_> = found.whys.iter().map(ToString::to_string).collect();
        format!("{}: {}", found.key.name, whys.join("; "))
    };
    assert_eq!(
        found.iter().map(said).collect::<Vec<_>>(),
        [
            "acme-cron: owns Deployment web; path apps/cron is not on this branch",
            "acme-apps: deploy/fake-dev",
        ]
    );
    assert_eq!(found[0].tracks.as_deref(), Some("tracks main; this branch is fix/orders"));
}

#[test]
fn the_same_image_counts_where_it_is_deployed_to() {
    let (_folder, checkout) = shop();
    const IMAGE: &str = "ghcr.io/acme/shop-api:a77b0d1";
    let of = |to: Value, status: Value| {
        let source = json!({ "repoURL": "https://git.acme.example/acme/fleet", "path": "x" });
        let status = common::with(json!({ "summary": { "images": [IMAGE] } }), status);
        read(&application("acme-other", json!({ "source": source, "destination": to }), status))
    };
    let images = |app: Object, bound: Bound| {
        let found = found(&checkout, &[bound], &[], &Peers::of([&app]), "kind-fake");
        found.iter().map(|it| it.whys[0].to_string()).collect::<Vec<_>>()
    };
    let api = || bound("shop-api", vec![], &[IMAGE]);
    let same = ["probably deploys shop-api (same image)"];
    assert_eq!(images(of(json!({ "namespace": "shop" }), json!({})), api()), same);
    assert_eq!(images(of(json!({}), json!({})), api()), same, "it doesn't say where to");
    let managed = json!({ "resources": [{ "kind": "Service", "namespace": "shop", "name": "x" }] });
    assert_eq!(images(of(json!({ "namespace": "web" }), managed), api()), same);
    // What it deploys says another namespace than its destination, and that one counts.
    let elsewhere =
        json!({ "resources": [{ "kind": "Service", "namespace": "web", "name": "x" }] });
    assert_eq!(images(of(json!({ "namespace": "shop" }), elsewhere), api()), [""; 0]);
    // Of so many namespaces not all are kept: this one may be among the others.
    let many = |count: usize| {
        let one = |at| json!({ "kind": "Service", "namespace": format!("a-{at:03}"), "name": "x" });
        json!({ "resources": (0..count).map(one).collect::<Vec<_>>() })
    };
    assert_eq!(images(of(json!({ "namespace": "web" }), many(65)), api()), same);
    assert_eq!(images(of(json!({ "namespace": "web" }), many(64)), api()), [""; 0]);
    let is_in = |count| {
        let app = of(json!({ "namespace": "web" }), many(count));
        overterm_kube_gitops::summary::is_in(&app, &Scope::of(["shop"]))
    };
    assert!(is_in(65) && !is_in(64));
    // A database that everybody has says nothing.
    let nowhere = [""; 0];
    assert_eq!(images(of(json!({ "namespace": "web" }), json!({})), api()), nowhere);
    let other = json!({ "server": "https://other.acme.example", "namespace": "shop" });
    assert_eq!(images(of(other, json!({})), api()), nowhere);
    let to = || json!({ "namespace": "shop" });
    assert_eq!(images(of(to(), json!({})), bound("shop-api", vec![], &["acme/x"])), nowhere);
    // One that something marks is somebody's.
    let owner = owner(Role::Application, None, "acme-x", Mark::TrackingId);
    let marked = bound("shop-api", vec![owner.clone()], &[IMAGE]);
    let owned = [(owner, vec![marked.key.clone()], Asked::Unread)];
    let app = of(to(), json!({}));
    assert_eq!(found(&checkout, &[marked], &owned, &Peers::of([&app]), "kind-fake"), []);
}

#[test]
fn an_application_that_manages_a_workload_says_so() {
    let whole = json!({ "kind": "Application", "status": { "resources": [
        { "group": "apps", "kind": "Deployment", "namespace": "shop", "name": "web" },
        { "kind": "Service", "namespace": "shop", "name": "api", "health": { "message": common::SECRET } },
    ] } });
    let answer = whole.to_string();
    let is_managed = |kind: Kind, namespace: &str, name: &str| {
        let key = MemberKey { kind, namespace: Some(namespace.into()), name: name.into() };
        manages(answer.as_bytes(), &key).unwrap()
    };
    assert!(is_managed(Kind::Deployment, "shop", "web"));
    assert!(is_managed(Kind::Service, "shop", "api"));
    assert!(!is_managed(Kind::Deployment, "web", "web"));
    assert!(!is_managed(Kind::StatefulSet, "shop", "web"));
    assert!(!manages(b"{}", &deployment("web")).unwrap());
    assert!(manages(b"no", &deployment("web")).is_err());
}

// Apps that only marks tell of.

/// `prod-<namespace>-<name>-service`, as many call theirs, of one Deployment.
fn app_in(namespace: &str, app: &str, workload: &str) -> overterm_kube_gitops::app::Member {
    tracked_in(namespace, workload, "Deployment", app)
}

struct World {
    folder: TempDir,
    checkout: Checkout,
    manifests: Manifests,
}

/// A checkout of `acme/<repository>` with these manifests.
fn world(repository: &str, manifests: &[(&str, &str)]) -> World {
    let folder = tempfile::tempdir().unwrap();
    for (path, text) in manifests {
        fs::create_dir_all(folder.path().join(path).parent().unwrap()).unwrap();
        fs::write(folder.path().join(path), text).unwrap();
    }
    let paths = manifests.iter().map(|(path, _)| *path);
    let manifests = Manifests::read(folder.path(), paths, Limits::default());
    World { checkout: checkout_of(folder.path(), repository), folder, manifests }
}

fn manifest(kind: &str, namespace: Option<&str>, name: &str) -> String {
    let version = if kind == "Service" { "v1" } else { "apps/v1" };
    let namespace = namespace.map(|it| format!("  namespace: {it}\n")).unwrap_or_default();
    format!("apiVersion: {version}\nkind: {kind}\nmetadata:\n  name: {name}\n{namespace}")
}

impl World {
    fn compared<'a>(&'a self, namespace: &'a str, apps: &'a Apps) -> Compared<'a> {
        let World { checkout, manifests, folder } = self;
        assert!(folder.path().exists());
        Compared { checkout, namespace, manifests, apps, unread: &[] }
    }

    fn found(&self, namespace: &str, apps: &Apps) -> Answer {
        marked::found(&[], Some(&self.compared(namespace, apps)))
    }
}

fn names(found: &[marked::Found]) -> Vec<String> {
    found.iter().map(|it| it.app.key.to_string()).collect()
}

const CHECKOUT_API: &str = "prod-payments-checkout-api-service";

#[test]
fn manifests_describe_an_app_and_never_own_it() {
    let apps = all([
        app_in("payments", CHECKOUT_API, "checkout-api"),
        app_in("payments", CHECKOUT_API, "checkout-worker"),
        app_in("ledger", "prod-ledger-ledger-service", "ledger"),
    ]);
    let named = manifest("Deployment", Some("payments"), "checkout-api");
    let twice = format!("{named}---\n{named}");
    let other = manifest("Deployment", Some("payments"), "other");
    let world = world("fleet", &[("api.yaml", &twice), ("again.yaml", &named), ("x.yaml", &other)]);
    let answer = world.found("shop", &apps);
    assert_eq!(names(&answer.found), [CHECKOUT_API]);
    assert_eq!(answer.found[0].whys, [Why::Describes { count: 1, of: 2 }]);
    let said = "this checkout's manifests name 1 of its 2 objects read here";
    assert_eq!(answer.found[0].whys[0].to_string(), said);
    assert!(answer.probably.is_empty() && answer.nothing.is_none());
}

#[test]
fn a_manifest_names_one_object_and_no_other() {
    let one = [app_in("payments", CHECKOUT_API, "checkout-api")];
    let only_labelled = with_marks(
        kind("Deployment"),
        (Some("payments"), "checkout-api"),
        &[],
        &[(common::apps::ARGO, CHECKOUT_API)],
    );
    let here = manifest("Deployment", Some("payments"), "checkout-api");
    for (apps, text) in [
        (all(one.clone()), manifest("Deployment", Some("payments-staging"), "checkout-api")),
        (all(one.clone()), here.replace("apps/v1", "extensions/v1beta1")),
        (all(one), here.replace("Deployment", "StatefulSet")),
        // A label may be anybody's.
        (all([only_labelled]), here),
    ] {
        let world = world("fleet", &[("api.yaml", &text)]);
        assert_eq!(world.found("shop", &apps).found, [], "{text}");
    }
}

#[test]
fn a_manifest_without_a_namespace_is_taken_for_the_bound_ones() {
    let apps = all((0..40)
        .map(|at| app_in(&format!("team-{at}"), &format!("prod-team-{at}-api-service"), "api")));
    let world = world("fleet", &[("api.yaml", &manifest("Deployment", None, "api"))]);
    let answer = world.found("team-3", &apps);
    assert_eq!(answer.found, []);
    assert_eq!(names(&answer.probably), ["prod-team-3-api-service"]);
    assert_eq!(
        answer.probably[0].whys[0].to_string(),
        "probably: a manifest names Deployment api without a namespace; this app's is in team-3, \
         the bound one"
    );
    assert_eq!((answer.too_many, answer.elsewhere.len()), (None, 0));
}

#[test]
fn a_name_or_an_image_makes_an_app_probable() {
    let mut web = app_in("shop", "prod-shop-storefront-service", "web");
    web.images = vec!["registry.acme.example/acme/shop:2.0.1".into()];
    let apps = all([
        app_in("payments", CHECKOUT_API, "acme-checkout"),
        web,
        app_in("ledger", "prod-ledger-ledger-service", "ledger"),
    ]);
    let service = |namespace| manifest("Service", namespace, "checkout-api");
    for (repository, namespace, files, app, why) in [
        (
            "checkout-api",
            "payments",
            vec![],
            Some(CHECKOUT_API),
            "its name, read as checkout-api, is the repository's",
        ),
        (
            "shop",
            "shop",
            vec![],
            Some("prod-shop-storefront-service"),
            "its image …/shop:2.0.1 is named as this repository",
        ),
        (
            "fleet",
            "payments",
            vec![("apps/checkout-api/values.yaml", "a: 1".to_owned())],
            Some(CHECKOUT_API),
            "its name, read as checkout-api, is a folder's under apps/, deploy/, k8s/, charts/ or \
             manifests/",
        ),
        (
            "fleet",
            "shop",
            vec![("x.yaml", service(Some("payments")))],
            Some(CHECKOUT_API),
            "its name, read as checkout-api, is in a manifest here",
        ),
        (
            "fleet",
            "payments",
            vec![("x.yaml", service(None))],
            Some(CHECKOUT_API),
            "its name, read as checkout-api, is in a manifest here",
        ),
        ("fleet", "shop", vec![("x.yaml", service(Some("ledger")))], None, ""),
        ("fleet", "shop", vec![("x.yaml", service(None))], None, ""),
    ] {
        let files: Vec<_> = files.iter().map(|(path, text)| (*path, &**text)).collect();
        let answer = world(repository, &files).found(namespace, &apps);
        assert_eq!(names(&answer.probably), app.into_iter().collect::<Vec<_>>(), "{repository}");
        if let Some(found) = answer.probably.first() {
            assert_eq!(found.whys, [Why::Probably(why.into())]);
        }
        assert_eq!(answer.nothing.is_some(), app.is_none());
    }
}

#[test]
fn an_apps_name_is_read_as_its_repository_would_call_it() {
    for (app, namespace, repository) in [
        ("prod-team-3-acme-svc-003-service", "team-3", "acme-svc-003"),
        ("prod-team-3-acme-svc-006", "team-3", "ACME-svc-006"),
        ("prod-acme-svc-009", "team-3", "prod-acme-svc-009"),
        ("team-3_prod-team-3-checkout-api-service", "team-3", "checkout-api"),
        // Nothing before the namespace, or nothing after it.
        ("team-3-api", "team-3", "team-3-api"),
        ("prod-team-3-", "team-3", ""),
        ("prod-team-3-service", "team-3", "service"),
    ] {
        if overterm_kube_gitops::tracking::Instance::of(app).is_none() {
            continue;
        }
        let apps = all([app_in(namespace, app, "x")]);
        let answer = world(repository, &[]).found(namespace, &apps);
        assert_eq!(names(&answer.probably), [common::apps::key(app).to_string()], "{app}");
        assert_eq!(world("other", &[]).found(namespace, &apps).probably, [], "{app}");
    }
}

#[test]
fn a_name_is_read_by_the_longest_of_an_apps_namespaces() {
    const APP: &str = "prod-team-a-checkout";
    let apps = all([app_in("team", APP, "x"), app_in("team-a", APP, "x")]);
    assert_eq!(names(&world("checkout", &[]).found("team", &apps).probably), [APP]);
    // One letter says nothing.
    let apps = all([app_in("team", "prod-team-x", "x")]);
    assert_eq!(world("x", &[]).found("team", &apps).probably, []);
}

/// One service deployed to each of these.
fn shared(namespaces: &[&str]) -> Apps {
    all(namespaces.iter().map(|namespace| {
        app_in(namespace, &format!("prod-{namespace}-checkout-service"), "checkout-api")
    }))
}

#[test]
fn those_in_the_bound_namespace_are_said_and_the_others_counted() {
    let world = world("checkout", &[]);
    let five = ["acme-books", "acme-food", "acme-games", "acme-market", "acme-water"];
    let eight = [&five[..], &["acme-pets", "acme-tools", "acme-toys"]].concat();
    for (namespaces, more) in [
        (&["acme-food"][..], None),
        (
            &["acme-food", "acme-market"],
            Some("1 more by name or image in another namespace: acme-market"),
        ),
        (
            &five,
            Some(
                "4 more by name or image in other namespaces: acme-books, acme-games, \
                 acme-market, acme-water",
            ),
        ),
        (
            &eight,
            Some(
                "7 more by name or image in other namespaces: acme-books, acme-games, \
                 acme-market, acme-pets, acme-tools, …",
            ),
        ),
    ] {
        let answer = world.found("acme-food", &shared(namespaces));
        assert_eq!(names(&answer.probably), ["prod-acme-food-checkout-service"]);
        assert_eq!(answer.more().as_deref(), more);
        assert_eq!((answer.too_many, answer.nothing), (None, None));
    }
    // None of them in the bound one: all are, unless they are too many to tell anything.
    let three = world.found("acme-shop", &shared(&["acme-food", "acme-market", "acme-water"]));
    assert_eq!((three.probably.len(), three.more()), (3, None));
    let four = world.found("acme-shop", &shared(&five[..4]));
    assert_eq!(four.probably, []);
    assert_eq!(four.too_many.as_deref(), Some("4 apps by name or image: too many to tell"));
    assert_eq!((four.more(), four.nothing), (None, None));
    // And so in the bound one.
    let apps = [
        "prod-acme-food-checkout",
        "x-acme-food-checkout",
        "y-acme-food-checkout",
        "z-acme-food-checkout",
    ];
    let mut members: Vec<_> = apps.iter().map(|app| app_in("acme-food", app, app)).collect();
    members.push(app_in("acme-market", "prod-acme-market-checkout-service", "checkout-api"));
    let answer = world.found("acme-food", &all(members));
    assert_eq!(answer.too_many.as_deref(), Some("4 apps by name or image: too many to tell"));
    let more = "1 more by name or image in another namespace: acme-market";
    assert_eq!(answer.more().as_deref(), Some(more));
}

#[test]
fn a_better_reason_leaves_the_guesses_out() {
    let apps = shared(&["acme-food", "acme-market", "acme-water"]);
    let described = manifest("Deployment", Some("acme-market"), "checkout-api");
    let world = world("checkout", &[("api.yaml", &described)]);
    let answer = world.found("acme-food", &apps);
    assert_eq!(names(&answer.found), ["prod-acme-market-checkout-service"]);
    assert!(answer.probably.is_empty() && answer.elsewhere.is_empty());

    let of_bound = all([app_in("acme-food", "prod-acme-food-checkout-service", "checkout-api")]);
    let own: Vec<(Arc<App>, Vec<MemberKey>)> =
        of_bound.iter().map(|app| (app.clone(), vec![app.members[0].key.clone()])).collect();
    let answer = marked::found(&own, Some(&world.compared("acme-food", &apps)));
    let two = ["prod-acme-food-checkout-service", "prod-acme-market-checkout-service"];
    assert_eq!(names(&answer.found), two);
    assert!(answer.probably.is_empty() && answer.elsewhere.is_empty());
    // Both of the same app.
    let answer = marked::found(&own, None);
    assert_eq!(names(&answer.found), two[..1]);
    assert_eq!((answer.nothing, answer.besides.len()), (None, 0));
    let food = manifest("Deployment", Some("acme-food"), "checkout-api");
    let world = self::world("checkout", &[("api.yaml", &food)]);
    let answer = marked::found(&own, Some(&world.compared("acme-food", &apps)));
    let whys: Vec<_> = answer.found[0].whys.iter().map(ToString::to_string).collect();
    assert_eq!(
        whys,
        [
            "owns Deployment checkout-api",
            "this checkout's manifests name 1 of its 1 object read here",
        ]
    );
}

#[test]
fn nothing_found_is_not_said_to_be_nothing() {
    let apps = all([app_in("ledger", "prod-ledger-ledger-service", "ledger")]);
    let template = "metadata:\n  name: {{ .Release.Name }}-x\n";
    let world = world(
        "fleet",
        &[("a.yaml", &manifest("Service", Some("shop"), "api")), ("b.yaml", template)],
    );
    let unread = ["Deployments refused in 3 namespaces (a, b, c)".to_owned()];
    let compared = Compared { unread: &unread, ..world.compared("shop", &apps) };
    let answer = marked::found(&[], Some(&compared));
    assert_eq!(
        answer.nothing.as_deref(),
        Some(
            "No marked app matched: 1 manifest compared, 1 Helm template not rendered, \
             Deployments refused in 3 namespaces (a, b, c)"
        )
    );
    assert_eq!(answer.besides, [""; 0], "it is said once");
    assert_eq!(marked::found(&[], None), Answer::default());
    let nothing = self::world("fleet", &[]).found("shop", &apps).nothing;
    let said = "No marked app matched: no manifest in this checkout";
    assert_eq!(nothing.as_deref(), Some(said));
}

#[test]
fn what_a_health_is_of_is_said() {
    let elsewhere = |of: &[(&str, usize)]| {
        Some(
            of.iter().map(|(name, count)| ((*name).to_owned(), *count)).collect::<BTreeMap<_, _>>(),
        )
    };
    let of = |count, rollouts, elsewhere, is_whole| {
        Of::Bound { count, rollouts, elsewhere, is_whole }.to_string()
    };
    let none = || elsewhere(&[]);
    assert_eq!(
        of(2, 0, None, true),
        "health of the 2 objects bound here; other namespaces not read"
    );
    assert_eq!(of(1, 0, none(), true), "health of the 1 object bound here");
    assert_eq!(
        of(1, 0, elsewhere(&[("shop", 1), ("jobs", 2), ("web", 3)]), true),
        "health of the 1 object bound here; 2 more in jobs, 1 in shop and 3 in web not counted"
    );
    assert_eq!(
        of(1, 1, none(), true),
        "health of the 1 object bound here with its app's Argo Rollout"
    );
    assert_eq!(
        of(2, 2, elsewhere(&[("jobs", 1)]), false),
        "health of the 2 objects bound here with its app's 2 Argo Rollouts; 1 more in jobs not \
         counted; other namespaces not all read"
    );
    assert_eq!(Of::Rows(3).to_string(), "health of its 3 workloads, from their rows");
    assert_eq!(Of::Rows(1).to_string(), "health of its 1 workload, from its row");
}

#[test]
fn a_deployment_at_nothing_may_be_a_rollouts() {
    let mut idle = by_row(app_in("shop", "acme-shop", "web"));
    idle.finding = finding(Health::Healthy, "scaled to 0");
    idle.finding.as_mut().unwrap().is_scaled_to_zero = true;
    let api = app_in("shop", "acme-shop", "api");
    let in_doubt = |members: Vec<_>| {
        let apps = all(members);
        let app = apps.iter().next().unwrap();
        (app.health.health, without_rollouts(app, "rollouts refused"))
    };
    let (before, app) = in_doubt(vec![idle.clone(), api.clone()]);
    assert_eq!((before, app.health.health), (Health::Healthy, Health::Unknown));
    let why = "scaled to 0; an Argo Rollout may run it (rollouts refused) · Deployment web";
    assert_eq!(app.health.why, why);
    // What is known to be wrong is said first all the same.
    let (_, app) = in_doubt(vec![idle.clone(), with(api.clone(), Health::Degraded, "stalled")]);
    assert_eq!((app.health.state, &*app.health.causes[0].why), (State::Failed, "stalled"));
    // Its Rollout is there, so that was read.
    let rollout = tracked_in("shop", "web", "Rollout", "acme-shop");
    let (_, app) = in_doubt(vec![idle, rollout]);
    assert_eq!(app.health.health, Health::Healthy);
}

mod lines {
    use overterm_kube_gitops::checkout::bound::Seen;
    use overterm_kube_gitops::checkout::deploys::{Across, Answered, Goes, Read, deploys, wanted};
    use overterm_kube_gitops::object::Key;

    use super::*;

    fn seen(name: &str, owner: Owner) -> Seen {
        let app = owner.name.clone();
        Seen { member: tracked_in("shop", name, "Deployment", &app), owners: vec![owner] }
    }

    fn argos(name: &str, mark: Mark) -> Owner {
        Owner { role: Role::Application, namespace: None, name: name.into(), mark }
    }

    fn answered(asked: Asked, object: Option<Object>) -> Answered {
        let key = Key::new(Role::Application, Some("argocd"), "acme-shop");
        Answered { key, asked, object, manages: Vec::new() }
    }

    fn application_at(namespace: &str, name: &str) -> Object {
        let mut whole = application(name, json!({}), json!({}));
        whole["metadata"]["namespace"] = json!(namespace);
        common::read(&whole)
    }

    #[test]
    fn an_owner_is_said_with_how_it_is() {
        let (_folder, checkout) = shop();
        let bound = [seen("web", argos("acme-shop", Mark::TrackingId))];
        assert_eq!(wanted(&bound, true).len(), 1);
        assert!(wanted(&bound, false).is_empty(), "its marks say it all");
        let (manifests, there) = (Manifests::default(), application_at("argocd", "acme-shop"));
        let owners = [answered(Asked::There, Some(there))];
        let read = Read {
            checkout: &checkout,
            manifests: &manifests,
            context: "kind-fake",
            namespace: "shop",
            bound: &bound,
            owners: &owners,
            has_applications: true,
            across: None,
            now: 0,
        };
        let said = deploys(&read);
        let [line] = &said.lines[..] else { panic!("{said:?}") };
        assert_eq!(line.whys, "owns Deployment web");
        assert!(matches!(&line.goes, Some(Goes::Object(key)) if key.name == "acme-shop"));
        assert!(line.state.is_some() && said.notes.is_empty());

        // It may not be read: that isn't to say that it isn't there.
        let owners = [answered(Asked::Unread, None)];
        let said = deploys(&Read { owners: &owners, ..read });
        assert!(said.lines.is_empty(), "{said:?}");
        assert_eq!(said.notes, ["Application argocd/acme-shop couldn't be read"]);
    }

    #[test]
    fn one_that_isnt_at_home_is_missing_only_where_the_home_is_known() {
        let (_folder, checkout) = shop();
        let bound = [seen("web", argos("acme-shop", Mark::TrackingId))];
        let (manifests, apps) = (Manifests::default(), Apps::default());
        let owners = [answered(Asked::NotThere, None)];
        let of = |objects: &[Object]| {
            let across = Across { objects, apps: &apps, unread: &[], is_reading: false };
            deploys(&Read {
                checkout: &checkout,
                manifests: &manifests,
                context: "kind-fake",
                namespace: "shop",
                bound: &bound,
                owners: &owners,
                has_applications: true,
                across: Some(across),
                now: 0,
            })
        };
        let nobody = of(&[]);
        assert!(nobody.lines.is_empty() && nobody.notes[0].contains("isn't known"), "{nobody:?}");
        let gone = of(&[application_at("argocd", "other")]);
        assert_eq!(gone.lines[0].goes, None);
        assert!(gone.lines[0].whys.ends_with("(not in kind-fake)"), "{gone:?}");
        let moved = of(&[application_at("gitops", "acme-shop")]);
        assert_eq!(moved.lines[0].name, "Application gitops/acme-shop");
        assert_eq!(moved.lines[0].whys, "owns Deployment web");
    }

    #[test]
    fn a_charts_label_is_an_owner_only_where_it_is_managed() {
        let (_folder, checkout) = shop();
        let bound = [seen("web", argos("acme-shop", Mark::AppInstance))];
        let manifests = Manifests::default();
        let mut owners = [answered(Asked::There, Some(application_at("argocd", "acme-shop")))];
        let said = |owners: &[Answered]| {
            deploys(&Read {
                checkout: &checkout,
                manifests: &manifests,
                context: "kind-fake",
                namespace: "shop",
                bound: &bound,
                owners,
                has_applications: true,
                across: None,
                now: 0,
            })
        };
        assert!(said(&owners).lines.is_empty());
        owners[0].manages = vec![deployment("web")];
        assert_eq!(said(&owners).lines[0].whys, "owns Deployment web");
    }

    #[test]
    fn where_only_marks_tell_the_bound_workloads_own_say_it() {
        let (_folder, checkout) = shop();
        let bound = [seen("web", argos("acme-shop", Mark::TrackingId))];
        let (manifests, nothing) = (Manifests::default(), Apps::default());
        let read = Read {
            checkout: &checkout,
            manifests: &manifests,
            context: "kind-fake",
            namespace: "shop",
            bound: &bound,
            owners: &[],
            has_applications: false,
            across: None,
            now: 0,
        };
        let said = deploys(&read);
        let [line] = &said.lines[..] else { panic!("{said:?}") };
        assert_eq!((&*line.name, &*line.whys), ("Argo CD app acme-shop", "owns Deployment web"));
        assert!(line.more[0].starts_with("health of the 1 object bound here"), "{line:?}");
        // Nothing is bound that has a mark, and all was looked at.
        let across = Across { objects: &[], apps: &nothing, unread: &[], is_reading: false };
        let said = deploys(&Read { bound: &[], across: Some(across), ..read });
        assert!(said.lines.is_empty() && said.notes[0].starts_with("No marked app matched"));
    }
}

#[test]
fn a_checkout_is_as_its_git_says() {
    use overterm_kube_gitops::git;
    let remotes = "origin\thttps://bot:ghp_fake@git.acme.example/acme/shop.git (fetch)\n\
                   origin\thttps://git.acme.example/acme/shop.git (push)\nodd\t/tmp/x (fetch)\n";
    let heads = "refs/remotes/origin/HEAD refs/remotes/origin/main\n";
    let of = git::checkout(Path::new("/work/shop"), remotes, heads, Some("fix/orders\n"));
    let [remote] = &of.remotes[..] else { panic!("{of:?}") };
    assert_eq!((&*remote.name, remote.default_branch.as_deref()), ("origin", Some("main")));
    assert!(!format!("{of:?}").contains("ghp_fake"));
    assert_eq!(of.branch.as_deref(), Some("fix/orders"));
}

#[test]
fn the_files_say_where_they_go() {
    let folder = tempfile::tempdir().unwrap();
    let files = [
        ("charts/web/Chart.yaml", "apiVersion: v2\nname: web\nversion: 1.0.0\n"),
        (
            "k8s/web.yaml",
            "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n  namespace: old\n  \
             labels: {app.kubernetes.io/part-of: shop}\n",
        ),
        ("k8s/db.yaml", "apiVersion: apps/v1\nkind: StatefulSet\nmetadata: {name: db}\n"),
        ("k8s/kustomization.yaml", "namespace: shop\nresources: [web.yaml, db.yaml]\n"),
    ];
    for (path, text) in files {
        let path = folder.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let all = files.map(|it| it.0);
    let guess = |paths: &[&str]| {
        Manifests::read(folder.path(), paths.iter().copied(), Limits::default()).guess()
    };
    let read = Manifests::read(folder.path(), all.iter().copied(), Limits::default());
    // The only one, whatever the release is called.
    assert_eq!(
        (read.chart_of("web"), read.chart_of("x")),
        (Some("charts/web"), Some("charts/web"))
    );
    let whole = guess(&all);
    assert_eq!(whole.namespaces, ["shop"], "a kustomization's holds");
    assert_eq!(whole.workloads, ["deploy/web", "sts/db"]);
    // Not all of them have the label, so it picks nothing out.
    assert_eq!(whole.selector.as_deref(), Some("app.kubernetes.io/instance=web"));
    assert_eq!(whole.from, "1 chart, 1 kustomization's namespace, 2 manifests");
    let one = guess(&all[1..2]);
    assert_eq!(one.namespaces, ["old"]);
    assert_eq!(one.selector.as_deref(), Some("app.kubernetes.io/part-of=shop"));
    assert_eq!(guess(&[]), Default::default());
}
