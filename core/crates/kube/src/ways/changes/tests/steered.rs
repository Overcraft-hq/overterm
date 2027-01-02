//! What Argo CD and Flux are told by their objects.

use serde_json::{Value, json};

use super::*;
use crate::change::{FORCED, Hold, REFRESH, REQUESTED, Steer};

pub const SHOP: &str =
    "/apis/kustomize.toolkit.fluxcd.io/v1/namespaces/flux-system/kustomizations/shop";
const FLEET: &str =
    "/apis/source.toolkit.fluxcd.io/v1/namespaces/flux-system/gitrepositories/fleet";
pub const STORE: &str = "/apis/argoproj.io/v1alpha1/namespaces/argocd/applications/store";
const OLD: &str = "main@sha1:5d0c1e2000000000000000000000000000000000";
const NEW: &str = "main@sha1:a77b0d1000000000000000000000000000000000";

fn kind(group: &str, version: &str, resource: &str, title: &str) -> Served {
    let mut it = served("deployments");
    it.kind = Kind::new(group, version, resource, true);
    it.name = title.into();
    it
}

pub fn kustomizations() -> Served {
    kind("kustomize.toolkit.fluxcd.io", "v1", "kustomizations", "Kustomization")
}

pub fn repositories() -> Served {
    kind("source.toolkit.fluxcd.io", "v1", "gitrepositories", "GitRepository")
}

fn releases() -> Served {
    kind("helm.toolkit.fluxcd.io", "v2", "helmreleases", "HelmRelease")
}

pub fn applications() -> Served {
    kind("argoproj.io", "v1alpha1", "applications", "Application")
}

pub fn kustomization(version: &str, is_suspended: bool) -> Value {
    json!({
        "apiVersion": "kustomize.toolkit.fluxcd.io/v1", "kind": "Kustomization",
        "metadata": { "name": "shop", "namespace": "flux-system", "uid": "k-1", "generation": 3,
            "resourceVersion": version },
        "spec": { "suspend": is_suspended, "prune": true,
            "sourceRef": { "kind": "GitRepository", "name": "fleet" } },
        "status": { "lastAppliedRevision": OLD, "lastAttemptedRevision": OLD },
    })
}

pub fn application(more: impl Fn(&mut Value)) -> Value {
    let mut it = json!({
        "apiVersion": "argoproj.io/v1alpha1", "kind": "Application",
        "metadata": { "name": "store", "namespace": "argocd", "uid": "a-1", "generation": 90,
            "resourceVersion": "7" },
        "spec": { "syncPolicy": { "automated": { "prune": true, "selfHeal": true } } },
        "status": { "operationState": { "phase": "Running",
            "startedAt": "2026-12-01T10:00:00Z" } },
    });
    more(&mut it);
    it
}

impl Shop {
    pub fn steered() -> Self {
        let shop = Self::new();
        for path in [SHOP, STORE, FLEET] {
            shop.0.fake.takes("PATCH", path, |_| Some(Reply::json(200, "{}")));
        }
        shop.is(SHOP, &kustomization("5", false));
        shop.is(STORE, &application(|_| {}));
        shop.is_at(NEW);
        shop
    }

    pub fn is(&self, path: &str, object: &Value) {
        self.0.fake.says(path, Some(Reply::json(200, object.to_string())));
    }

    /// What the repository was fetched at last.
    fn is_at(&self, revision: &str) {
        let fleet = json!({
            "apiVersion": "source.toolkit.fluxcd.io/v1", "kind": "GitRepository",
            "metadata": { "name": "fleet", "namespace": "flux-system", "uid": "g-1" },
            "spec": { "url": "https://example.com/fleet" },
            "status": { "artifact": { "revision": revision } },
        });
        self.is(FLEET, &fleet);
    }

    fn told(&self, path: &str, wish: Wish) -> Result<Asked, String> {
        let served = match path {
            SHOP => kustomizations(),
            FLEET => repositories(),
            _ => applications(),
        };
        let parts: Vec<&str> = path.split('/').collect();
        let place = Place::new(served.kind.clone(), &served.name, Some(parts[5]), parts[7]);
        let context = self.0.context("shop");
        block_on(self.0.ways.asks_among(context, wish, &served, &place, &[repositories()]))
    }

    /// The one patch, and what it is.
    fn patch(&self) -> (Value, String) {
        let patches: Vec<_> = self.patches();
        let [it] = &patches[..] else { panic!("{patches:?}") };
        (serde_json::from_slice(&it.body).unwrap(), it.headers["content-type"].clone())
    }
}

#[test]
fn flux_is_asked_to_look_now() {
    let shop = Shop::steered();
    let asked = shop.told(SHOP, Wish::Steer(Steer::Reconcile)).unwrap();
    assert!(shop.patches().is_empty(), "nobody has said yes");
    let Outcome::Done(done) = shop.change(asked) else { panic!("it wasn't done") };
    assert!(done.starts_with("Asked Flux to reconcile kustomization flux-system/shop"), "{done}");
    let (body, content_type) = shop.patch();
    assert_eq!(content_type, "application/merge-patch+json");
    assert_eq!(body["metadata"]["uid"], "k-1");
    assert!(body["metadata"]["annotations"][REQUESTED].is_string() && body["spec"].is_null());

    // One that is suspended does nothing by it, and isn't asked about.
    shop.is(SHOP, &kustomization("5", true));
    let why = shop.told(SHOP, Wish::Steer(Steer::Reconcile)).unwrap_err();
    assert!(why.contains("is suspended"), "{why}");
}

#[test]
fn a_resume_says_what_it_applies() {
    let shop = Shop::steered();
    shop.is(SHOP, &kustomization("5", true));
    let asked = shop.told(SHOP, Wish::Pause).unwrap();
    assert_eq!(asked.change(), Change::Hold { hold: Hold::Flux, on: false });
    let said = asked.tells().join(" ");
    assert_eq!(
        said,
        "Resuming applies what gitrepository flux-system/fleet has now: main@a77b0d1; 5d0c1e2 is \
         applied. spec.prune is on: whatever left the source since is deleted from the cluster."
    );
    // Read again just before: at its version, and the answer is still the same.
    shop.is(SHOP, &kustomization("6", true));
    let Outcome::Done(done) = shop.change(asked) else { panic!("it wasn't done") };
    assert!(done.starts_with("Resumed Flux's reconciliation of"), "{done}");
    let (body, _) = shop.patch();
    assert_eq!(body["spec"], json!({ "suspend": false }));
    assert_eq!(body["metadata"]["resourceVersion"], "6");
    assert!(body["metadata"]["annotations"][REQUESTED].is_string());
}

#[test]
fn a_resume_is_of_the_revision_that_was_said() {
    let shop = Shop::steered();
    shop.is(SHOP, &kustomization("5", true));
    let asked = shop.told(SHOP, Wish::Pause).unwrap();
    shop.is_at("main@sha1:ffff00000000000000000000000000000000000f");
    let Outcome::Not(why) = shop.change(asked) else { panic!("it was done") };
    assert!(why.contains("look again"), "{why}");

    // Somebody resumed it meanwhile.
    shop.is_at(NEW);
    let asked = shop.told(SHOP, Wish::Pause).unwrap();
    shop.is(SHOP, &kustomization("6", false));
    assert!(matches!(shop.change(asked), Outcome::Not(_)));
    assert!(shop.patches().is_empty());

    // Its source can't be read: that is said, and why.
    shop.is(SHOP, &kustomization("5", true));
    shop.0.fake.says(FLEET, None);
    let said = shop.told(SHOP, Wish::Pause).unwrap().tells().join(" ");
    assert!(said.contains("has now (its revision couldn't be read: "), "{said}");
}

#[test]
fn a_suspend_is_sent_at_its_version() {
    let shop = Shop::steered();
    let asked = shop.told(SHOP, Wish::Pause).unwrap();
    assert_eq!(asked.change(), Change::Hold { hold: Hold::Flux, on: true });
    assert!(asked.tells().is_empty());
    assert!(matches!(shop.change(asked), Outcome::Done(_)));
    let (body, _) = shop.patch();
    let metadata = json!({ "uid": "k-1", "resourceVersion": "5" });
    assert_eq!(body, json!({ "metadata": metadata, "spec": { "suspend": true } }));
}

#[test]
fn argo_cd_is_asked_to_compare() {
    for (steer, word) in [(Steer::Refresh, "normal"), (Steer::HardRefresh, "hard")] {
        let shop = Shop::steered();
        let asked = shop.told(STORE, Wish::Steer(steer)).unwrap();
        // Argo CD writes to it all the time: that is no reason not to.
        shop.is(STORE, &application(|it| it["metadata"]["generation"] = json!(95)));
        assert!(matches!(shop.change(asked), Outcome::Done(_)));
        let metadata = json!({ "uid": "a-1", "annotations": { REFRESH: word } });
        assert_eq!(shop.patch().0, json!({ "metadata": metadata }));
    }
}

#[test]
fn auto_sync_is_turned_off_and_on_as_it_was_read() {
    let automated = |it: Value| json!({ "syncPolicy": { "automated": it } });
    let on = json!({ "prune": true, "selfHeal": true });
    let off = json!({ "prune": true, "enabled": false });
    for (was, is_on, sent) in [
        (on, false, automated(Value::Null)),
        (off, true, automated(json!({ "enabled": true }))),
        (Value::Null, true, automated(json!({}))),
    ] {
        let shop = Shop::steered();
        let of = |was: &Value| application(|it| it["spec"] = automated(was.clone()));
        shop.is(STORE, &of(&was));
        let asked = shop.told(STORE, Wish::Steer(Steer::AutoSync)).unwrap();
        assert_eq!(asked.change(), Change::Steer { steer: Steer::AutoSync, on: is_on });
        assert!(matches!(shop.change(asked), Outcome::Done(_)));
        let (body, _) = shop.patch();
        assert_eq!((&body["spec"], &body["metadata"]["resourceVersion"]), (&sent, &json!("7")));

        // Set otherwise since the question: it was about something else.
        let asked = shop.told(STORE, Wish::Steer(Steer::AutoSync)).unwrap();
        shop.is(STORE, &of(&json!({ "selfHeal": true })));
        assert!(matches!(shop.change(asked), Outcome::Not(_)));
        assert_eq!(shop.patches().len(), 1);
    }
}

#[test]
fn only_the_operation_that_was_asked_about_is_terminated() {
    let shop = Shop::steered();
    let asked = shop.told(STORE, Wish::Steer(Steer::Terminate)).unwrap();
    assert!(asked.change().is_grave());
    let another = json!("2026-12-01T11:00:00Z");
    shop.is(
        STORE,
        &application(|it| it["status"]["operationState"]["startedAt"] = another.clone()),
    );
    assert!(matches!(shop.change(asked), Outcome::Not(_)));
    assert!(shop.patches().is_empty());

    let asked = shop.told(STORE, Wish::Steer(Steer::Terminate)).unwrap();
    assert!(matches!(shop.change(asked), Outcome::Done(_)));
    let (body, content_type) = shop.patch();
    assert_eq!(content_type, "application/json-patch+json");
    let phase = "/status/operationState/phase";
    let sent = json!([
        { "op": "test", "path": "/metadata/uid", "value": "a-1" },
        { "op": "test", "path": phase, "value": "Running" },
        { "op": "replace", "path": phase, "value": "Terminating" },
    ]);
    assert_eq!(body, sent);

    for (phase, says) in
        [("Succeeded", "nothing to terminate"), ("Terminating", "terminated already")]
    {
        shop.is(STORE, &application(|it| it["status"]["operationState"]["phase"] = json!(phase)));
        let why = shop.told(STORE, Wish::Steer(Steer::Terminate)).unwrap_err();
        assert!(why.contains(says), "{why}");
    }
}

#[test]
fn a_release_is_forced_once() {
    let shop = Shop::steered();
    let web = "/apis/helm.toolkit.fluxcd.io/v2/namespaces/shop/helmreleases/web";
    let release = json!({
        "apiVersion": "helm.toolkit.fluxcd.io/v2", "kind": "HelmRelease",
        "metadata": { "name": "web", "namespace": "shop", "uid": "h-1", "generation": 1 },
        "spec": { "chart": { "spec": { "chart": "web",
            "sourceRef": { "kind": "HelmRepository", "name": "charts" } } } },
    });
    shop.is(web, &release);
    shop.0.fake.takes("PATCH", web, |_| Some(Reply::json(200, "{}")));
    let place = Place::new(releases().kind, "HelmRelease", Some("shop"), "web");
    let wish = Wish::Steer(Steer::Force);
    let asked =
        block_on(shop.0.ways.asks(shop.0.context("shop"), wish, &releases(), &place)).unwrap();
    assert!(matches!(shop.change(asked), Outcome::Done(_)));
    let annotations = &shop.patch().0["metadata"]["annotations"];
    assert!(annotations[FORCED].is_string());
    assert_eq!(annotations[FORCED], annotations[REQUESTED]);
}

#[test]
fn each_kind_is_told_what_is_for_it() {
    let offered = |it: Served| {
        let of = Steer::ALL.into_iter().filter(|steer| Act::Steer(*steer).is_offered(&it));
        (of.collect::<Vec<_>>(), Act::Pause.is_offered(&it))
    };
    use Steer::*;
    assert_eq!(offered(kustomizations()), (vec![Reconcile], true));
    assert_eq!(offered(repositories()), (vec![Reconcile], true));
    assert_eq!(offered(releases()), (vec![Reconcile, Force], true));
    assert_eq!(offered(applications()), (vec![Refresh, HardRefresh, AutoSync, Terminate], false));
    assert_eq!(offered(served("deployments")), (vec![], true));
    let shop = Shop::new();
    let no = Act::Pause.refused(&applications(), shop.0.context("shop")).unwrap();
    assert!(no.contains("auto-sync"), "{no}");
}

#[test]
fn on_production_the_name_is_typed_for_each() {
    let settings = ContextSettings { class: Some(Class::Production), ..Default::default() };
    let contexts = set(settings);
    let shop = Shop::steered();
    for (path, steer) in [(SHOP, Steer::Reconcile), (STORE, Steer::Refresh)] {
        let mut asked = shop.told(path, Wish::Steer(steer)).unwrap();
        assert!(!asked.wants_the_name());
        asked.context = contexts.get("shop").unwrap().clone();
        assert!(asked.wants_the_name());
    }
}
