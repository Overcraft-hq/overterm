//! What Argo CD and Flux are told by their objects: each asked, and each once.

use gpui::TestAppContext;
use overterm_kube::change::REQUESTED;
use overterm_kube_detail::object::Link;
use overterm_kube_fake::Reply;
use overterm_kube_fake::api::{Group, resource, version};
use serde_json::{Value, json};

use super::changing::allows;
use super::gitops::{FLEET, SHOP, both, flux};
use super::*;

pub const STORE: &str = "/apis/argoproj.io/v1alpha1/namespaces/argocd/applications/store";
const NEW: &str = "main@sha1:a77b0d1000000000000000000000000000000000";

/// One that may be patched, and its source with what it has now.
pub fn told(fake: &Fake, is_suspended: bool) {
    allows(fake, true);
    let (mut fleet, mut shop) = both();
    shop["metadata"]["uid"] = json!("k-1");
    shop["spec"]["suspend"] = json!(is_suspended);
    fleet["metadata"]["uid"] = json!("g-1");
    fleet["status"]["artifact"] = json!({ "revision": NEW });
    for (path, it) in [(SHOP, shop), (FLEET, fleet)] {
        fake.says(path, Some(Reply::json(200, it.to_string())));
        fake.takes("PATCH", path, |_| Some(Reply::json(200, "{}")));
    }
}

/// On the Kustomization's row of the section.
pub fn on_shop(is_suspended: bool, options: Options, cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::with(options, cx);
    flux(&stage.fake);
    told(&stage.fake, is_suspended);
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    stage.types("g");
    stage.until("its rows", |it| it.lines().len() == 3);
    stage.keys("down down");
    stage
}

fn body(stage: &Stage) -> Value {
    let sent = stage.sent();
    assert_eq!(sent.len(), 1);
    serde_json::from_slice(&sent[0].body).unwrap()
}

#[gpui::test]
fn a_row_of_flux_is_reconciled(cx: &mut TestAppContext) {
    let mut stage = on_shop(false, options(), cx);
    let asks = stage.question("r");
    assert_eq!(asks.title, "Reconcile kustomization flux-system/shop now?");
    assert_eq!(asks.scope.unwrap(), "fake-dev · namespace flux-system");
    let line = "Equals: flux reconcile kustomization shop --context fake-dev -n flux-system";
    assert_eq!(asks.lines.last().unwrap(), line);
    assert!(stage.sent().is_empty(), "nobody has said yes");
    stage.keys("enter");
    assert!(stage.ends().starts_with("Asked Flux to reconcile kustomization flux-system/shop"));
    assert!(body(&stage)["metadata"]["annotations"][REQUESTED].is_string());
    let only = stage.doors.lock().unwrap().only.clone();
    assert_eq!(only.last().unwrap(), &format!("fake-dev PATCH {SHOP}"));

    // What goes with one isn't counted there.
    stage.keys("backspace");
    assert_eq!(stage.says(), overterm_kube::change::NOT_COUNTED);
}

#[gpui::test]
fn a_resume_says_what_is_applied_and_deleted(cx: &mut TestAppContext) {
    let mut stage = on_shop(true, options(), cx);
    let asks = stage.question("p");
    assert_eq!(asks.title, "Resume Flux's reconciliation of kustomization flux-system/shop?");
    let lines = asks.lines.join("\n");
    assert!(lines.contains("Resuming applies what gitrepository flux-system/fleet has now: main@"));
    assert!(lines.contains("spec.prune is on: whatever left the source since is deleted"));
    stage.keys("enter");
    assert!(stage.ends().starts_with("Resumed Flux's reconciliation of"), "{}", stage.says());
    assert_eq!(body(&stage)["spec"], json!({ "suspend": false }));
}

#[gpui::test]
fn on_production_the_name_is_typed(cx: &mut TestAppContext) {
    let mut options = options();
    let production = options.contexts["fake-prod"].clone();
    options.contexts.insert("fake-dev".into(), production);
    let mut stage = on_shop(false, options, cx);
    let asks = stage.question("p");
    assert_eq!(asks.title, "Suspend Flux's reconciliation of kustomization flux-system/shop?");
    assert!(asks.is_grave);
    assert_eq!(asks.typed.unwrap(), "shop");
    stage.keys("enter");
    stage.rests();
    assert!(stage.sent().is_empty());
    stage.keys("escape");
    assert_eq!(stage.says(), "Nothing was changed.");
}

#[gpui::test]
fn a_context_that_is_read_only_tells_them_nothing(cx: &mut TestAppContext) {
    let mut options = options();
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    options.contexts.insert("fake-dev".into(), read_only);
    let mut stage = on_shop(false, options, cx);
    for sign in ["r", "p"] {
        stage.types(sign);
        assert_eq!(stage.says(), overterm_kube::change::READ_ONLY);
    }
    assert!(stage.doors.lock().unwrap().only.is_empty(), "not even a review");
}

pub fn store(spec: Value, status: Value) -> Value {
    json!({ "apiVersion": "argoproj.io/v1alpha1", "kind": "Application",
        "metadata": { "name": "store", "namespace": "argocd", "uid": "a-1", "resourceVersion": "7" },
        "spec": spec, "status": status })
}

/// With the Application open.
pub fn on_store(store: Value, cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::with(options(), cx);
    let mut api = shop();
    let versions = vec![version("v1alpha1", vec![resource("applications", "Application", &[])])];
    api.groups.push(Group { name: "argoproj.io", versions });
    stage.fake.serves(api);
    allows(&stage.fake, true);
    stage.fake.says(STORE, Some(Reply::json(200, store.to_string())));
    stage.fake.takes("PATCH", STORE, |_| Some(Reply::json(200, "{}")));
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    let link = Link::new("argoproj.io/v1alpha1", "Application", Some("argocd"), "store");
    stage.update(|it, _, cx| it.follow_link(&link, cx));
    stage.until("it is open", |it| it.update(|it, _, _| it.opened_detail().is_some()));
    stage
}

#[gpui::test]
fn an_application_has_its_own(cx: &mut TestAppContext) {
    let spec = json!({ "syncPolicy": { "automated": { "prune": true, "selfHeal": true } } });
    let mut stage = on_store(store(spec, json!({})), cx);
    assert_eq!(stage.question("r").title, "Refresh application argocd/store?");
    stage.keys("escape");
    stage.until("its buttons", |it| it.cx.debug_bounds("verb Turn Auto-Sync On or Off…").is_some());
    stage.press("verb Turn Auto-Sync On or Off…");
    stage.until("it asks", |it| it.asks().is_some());
    let asks = stage.asks().unwrap();
    assert_eq!(asks.title, "Turn off auto-sync of application argocd/store?");
    assert!(asks.lines.join("\n").contains("Its prune and selfHeal settings go with it"));
    let line = "Equals: kubectl --context fake-dev -n argocd patch applications.argoproj.io store \
                --type=merge -p '{\"spec\":{\"syncPolicy\":{\"automated\":null}}}'";
    assert_eq!(asks.lines.last().unwrap(), line);
    stage.keys("enter");
    assert!(stage.ends().starts_with("Turned off auto-sync of"), "{}", stage.says());
    assert_eq!(body(&stage)["spec"], json!({ "syncPolicy": { "automated": null } }));
    // It isn't paused: it is said what is there for that.
    stage.types("p");
    assert!(stage.says().contains("auto-sync is turned off"), "{}", stage.says());
}
