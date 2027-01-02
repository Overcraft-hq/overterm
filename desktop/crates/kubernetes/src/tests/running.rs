//! What `argocd`, `flux` and `helm` do in a tab: asked about, looked at once more, and typed
//! once.

use gpui::TestAppContext;
use overterm_kube::change::READ_ONLY;
use overterm_kube_fake::Reply;
use overterm_window::Confirmation;
use serde_json::json;

use super::changing::allows;
use super::helm::till;
use super::steering::{STORE, on_shop, on_store, store};
use super::*;

const ROLL_BACK: &str = "release Roll Back in a Tab…";
const UNINSTALL: &str = "release Uninstall in a Tab…";

impl Stage {
    fn has(&mut self, tools: &[&'static str]) {
        self.doors.lock().unwrap().tools = tools.to_vec();
    }

    fn until_asked(&mut self) -> Confirmation {
        self.until("it asks", |it| it.asks().is_some());
        self.asks().unwrap()
    }

    fn typed(&self) -> usize {
        self.host.typed.borrow().len()
    }
}

/// With `till` opened, where everything may be done by it.
fn on_till(cx: &mut TestAppContext) -> Stage {
    let mut stage = till(cx);
    allows(&stage.fake, true);
    stage.has(&["helm"]);
    stage.until("its buttons", |it| it.cx.debug_bounds(UNINSTALL).is_some());
    stage
}

#[gpui::test]
fn a_release_is_rolled_back_by_helm(cx: &mut TestAppContext) {
    let mut stage = on_till(cx);
    stage.press(ROLL_BACK);
    // Every revision but the newest.
    let picks = stage.update(|it, _, _| match &it.over {
        Some(crate::page::Over::Picker { picker, .. }) => {
            picker.results().iter().map(|it| it.title.clone()).collect::<Vec<_>>()
        }
        _ => Vec::new(),
    });
    assert_eq!(picks, ["Revision 1"]);
    stage.keys("enter");
    let asks = stage.until_asked();
    assert_eq!(asks.title, "Roll back Helm release shop/till to revision 1?");
    assert_eq!(asks.scope.unwrap(), "fake-dev · namespace shop");
    assert!(asks.lines[0].starts_with("helm makes revision 3 from revision 1's chart"));
    assert!(asks.typed.is_none() && !asks.is_destructive);
    assert_eq!(stage.typed(), 0, "nobody has said yes");
    stage.keys("enter");
    let (context, line) = stage.enters(1);
    assert_eq!(context, "fake-dev");
    let ends = "HELM_DRIVER=secret helm rollback till 1 --kube-context fake-dev -n shop";
    assert!(line.ends_with(ends), "{line}");
    stage.rests();
    assert_eq!(stage.typed(), 1);
    assert!(stage.sent().is_empty(), "helm does it, and nobody else");
    assert_eq!(stage.asked("sh.helm.release.v1."), 0, "no record is read for it");
}

#[gpui::test]
fn a_no_runs_nothing(cx: &mut TestAppContext) {
    let mut stage = on_till(cx);
    stage.press(UNINSTALL);
    let asks = stage.until_asked();
    assert_eq!(asks.title, "Uninstall Helm release shop/till?");
    assert!(asks.is_destructive);
    assert!(asks.lines[0].ends_with("(2 revisions): it can't be rolled back after."));
    stage.keys("escape");
    assert_eq!(stage.says(), "Nothing was run.");
    stage.rests();
    assert_eq!(stage.typed(), 0);
}

#[gpui::test]
fn a_release_that_moved_is_left_alone(cx: &mut TestAppContext) {
    let mut stage = on_till(cx);
    stage.press(UNINSTALL);
    stage.until_asked();
    stage.press("say yes");
    let (_, line) = stage.enters(1);
    assert!(line.ends_with("helm uninstall till --kube-context fake-dev -n shop"), "{line}");

    stage.press(UNINSTALL);
    stage.until_asked();
    let empty = json!({ "metadata": {}, "items": [] });
    stage.fake.says("/api/v1/namespaces/shop/secrets", Some(Reply::json(200, empty.to_string())));
    stage.press("say yes");
    let why = stage.ends();
    assert!(why.contains("isn't there any more: nothing was run"), "{why}");
    stage.rests();
    assert_eq!(stage.typed(), 1);
}

#[gpui::test]
fn without_helm_nobody_is_asked(cx: &mut TestAppContext) {
    let mut stage = on_till(cx);
    stage.has(&[]);
    stage.press(UNINSTALL);
    assert!(stage.ends().starts_with("helm isn't installed (or set kubernetes.helmPath"));
    assert!(stage.asks().is_none());
}

#[gpui::test]
fn a_kustomization_is_reconciled_with_its_source(cx: &mut TestAppContext) {
    let mut stage = on_shop(false, options(), cx);
    stage.has(&["flux"]);
    let asks = stage.question("s");
    assert_eq!(asks.title, "Reconcile kustomization flux-system/shop with its source?");
    stage.keys("enter");
    let line = "flux reconcile kustomization shop --with-source --context fake-dev -n flux-system";
    assert_eq!(stage.enters(1), ("fake-dev".into(), line.into()));
}

#[gpui::test]
fn on_production_its_name_is_typed_first(cx: &mut TestAppContext) {
    let mut options = options();
    let production = options.contexts["fake-prod"].clone();
    options.contexts.insert("fake-dev".into(), production);
    let mut stage = on_shop(false, options, cx);
    stage.has(&["flux"]);
    assert_eq!(stage.question("s").typed.unwrap(), "shop");
    stage.keys("enter");
    stage.rests();
    assert_eq!(stage.typed(), 0);
    stage.types("shop");
    stage.keys("enter");
    stage.enters(1);
}

#[gpui::test]
fn a_context_that_is_read_only_runs_none(cx: &mut TestAppContext) {
    let mut options = options();
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    options.contexts.insert("fake-dev".into(), read_only);
    let mut stage = on_shop(false, options, cx);
    stage.has(&["flux"]);
    stage.types("s");
    assert_eq!(stage.says(), READ_ONLY);
}

#[gpui::test]
fn an_application_is_synced_and_rolled_back(cx: &mut TestAppContext) {
    let entry = |id: i64| json!({ "id": id, "revision": format!("a{id}").repeat(20) });
    let status = json!({ "history": [entry(5), entry(6)] });
    let mut stage = on_store(store(json!({ "project": "default" }), status.clone()), cx);
    stage.has(&["argocd"]);
    assert_eq!(stage.question("s").title, "Sync application argocd/store?");
    stage.keys("enter");
    let line = "env -u ARGOCD_SERVER -u ARGOCD_AUTH_TOKEN -u ARGOCD_OPTS argocd app sync store \
                --app-namespace argocd --core --kube-context fake-dev";
    assert_eq!(stage.enters(1).1, line);

    let back = "verb Roll Back to History Entry in a Tab…";
    stage.until("its buttons", |it| it.cx.debug_bounds(back).is_some());
    stage.press(back);
    stage.until("its history", |it| it.update(|it, _, _| it.over.is_some()));
    stage.keys("enter");
    let title = "Roll back application argocd/store to history entry 5 (a5a5a5a)?";
    assert_eq!(stage.until_asked().title, title);
    stage.keys("escape");

    // With auto-sync on it would come straight back.
    let on = json!({ "syncPolicy": { "automated": {} } });
    stage.fake.says(STORE, Some(Reply::json(200, store(on, status).to_string())));
    stage.press(back);
    assert!(stage.ends().starts_with("Auto-sync is on"), "{}", stage.says());
    assert_eq!(stage.typed(), 1);
}
