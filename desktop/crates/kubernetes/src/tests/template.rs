//! A new Deployment: a text on the page, which goes the way of every text that is applied.

use overterm_kube_fake::Reply;

use super::changing::allows;
use super::*;

const MADE: &str = "/apis/apps/v1/namespaces/shop/deployments/my-app";

fn made(name: &str) -> Reply {
    let deployment = serde_json::json!({
        "apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": { "name": name, "namespace": "shop", "uid": "n-1", "resourceVersion": "1" },
        "spec": { "replicas": 1 },
    });
    Reply::json(201, deployment.to_string())
}

impl Stage {
    /// On the Deployments of `shop` in `context`, where `my-app` isn't there.
    fn on_new(context: &str, options: Options, cx: &mut TestAppContext) -> Self {
        cx.update(overterm_editor::init);
        let mut stage = Self::with(options, cx);
        stage.fake.says(MADE, Some(Reply::json(404, "{}")));
        allows(&stage.fake, true);
        stage.fake.takes("PATCH", MADE, |_| Some(made("my-app")));
        stage.toggle();
        stage.until("its contexts are read", |it| it.update(|it, _, _| it.looks.is_some()));
        let context = context.to_owned();
        stage.update(|it, _, cx| {
            it.pick_context(&context, cx);
            it.show_namespaces(Scope::of(["shop"]), cx);
            it.show_kind("deployments.apps", cx);
        });
        stage.until("they are listed", |it| !it.names().is_empty());
        stage
    }

    fn is_new(&mut self) -> bool {
        self.update(|it, _, _| it.new_here().is_some())
    }

    fn opens_new(&mut self) {
        self.types("T");
        self.until("its text is there", |it| it.is_new());
    }
}

#[gpui::test]
fn a_new_deployment_is_a_text_that_is_tried_asked_and_applied_once(cx: &mut TestAppContext) {
    let mut stage = Stage::on_new("fake-dev", options(), cx);
    stage.press("new");
    stage.until("its text is there", |it| it.is_new());
    let text = stage.text();
    assert!(text.starts_with("# A new Deployment — fake-dev · namespace shop\n"), "{text}");
    assert!(text.contains("  namespace: \"shop\"\n") && !text.contains("${"), "{text}");
    assert!(stage.sent().is_empty());
    // Only to be seen.
    stage.press("Diff");
    stage
        .until("it is tried", |it| it.update(|it, _, _| it.edit.as_ref().unwrap().tried.is_some()));
    assert!(stage.asks_it().is_none());
    stage.press("Apply…");
    stage.until("it asks", |it| it.asks_it().is_some());
    let asks = stage.asks_it().unwrap();
    assert_eq!((&*asks.title, &*asks.button), ("Make deployment shop/my-app?", "Make"));
    assert!(asks.typed.is_none() && !asks.is_destructive);
    let equals = "Equals: kubectl --context fake-dev -n shop apply --server-side \
                  --field-manager=overterm -f -";
    assert_eq!(asks.lines.last().unwrap(), equals);
    let real = |stage: &Stage| stage.sent().iter().filter(|it| !it.path.contains("dryRun")).count();
    assert_eq!(real(&stage), 0);
    stage.fake.says(MADE, Some(Reply::json(404, "{}")));
    stage.keys("enter");
    assert_eq!(stage.ends(), "Made deployment shop/my-app in fake-dev.");
    assert_eq!(real(&stage), 1);
    assert!(!stage.is_new());
    let opened = stage.update(|it, _, _| it.opened_detail().map(|it| it.place.name.clone()));
    assert_eq!(opened.as_deref(), Some("my-app"), "it is shown itself");
}

#[gpui::test]
fn a_new_deployment_never_takes_the_place_of_another(cx: &mut TestAppContext) {
    let mut stage = Stage::on_new("fake-dev", options(), cx);
    stage.fake.says(MADE, Some(made("my-app")));
    stage.opens_new();
    stage.press("Apply…");
    stage.until("it is said", |it| {
        it.update(|it, _, _| it.edit.as_ref().is_some_and(|it| it.why.is_some()))
    });
    let why = stage.update(|it, _, _| it.edit.as_ref().unwrap().why.clone()).unwrap();
    assert!(why.starts_with("deployment shop/my-app is there already, and isn't touched"), "{why}");
    assert!(stage.sent().is_empty() && stage.asks_it().is_none());
    // What was typed is asked about before it goes.
    stage.replaces("my-app", "mine");
    stage.press("Stop Editing");
    stage.until("it asks", |it| it.asks_it().is_some());
    assert_eq!(stage.asks_it().unwrap().title, "Discard the text of a new Deployment?");
    stage.press("say yes");
    stage.until("it is gone", |it| !it.is_new());
}

#[gpui::test]
fn a_new_deployment_on_production_wants_its_name(cx: &mut TestAppContext) {
    let mut stage = Stage::on_new("fake-prod", options(), cx);
    stage.update(|it, _, cx| it.show_kind("pods", cx));
    stage.types("T");
    assert_eq!(stage.says(), "A new Deployment begins over the list of Deployments.");
    stage.update(|it, _, cx| it.show_kind("deployments.apps", cx));
    stage.opens_new();
    assert!(stage.text().contains("PRODUCTION · "));
    stage.press("Apply…");
    stage.until("it asks", |it| it.asks_it().is_some());
    let asks = stage.asks_it().unwrap();
    assert_eq!((asks.is_grave, asks.typed.as_deref()), (true, Some("my-app")));
    // Nobody typed anything into it: it goes without a question.
    stage.keys("escape");
    stage.press("Stop Editing");
    stage.until("it is gone", |it| !it.is_new());
    assert!(stage.asks_it().is_none());
}

#[gpui::test]
fn nothing_new_begins_on_a_read_only_context(cx: &mut TestAppContext) {
    let mut set = options();
    set.contexts.entry("fake-dev".into()).or_default().writable = Some(false);
    let mut stage = Stage::on_new("fake-dev", set, cx);
    stage.types("T");
    let says = stage.says();
    assert!(says.starts_with("This context is read-only"), "{says}");
    assert!(!stage.is_new());
}
