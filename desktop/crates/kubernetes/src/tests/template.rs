//! A new object from a template: a text on the page, which goes the way of every text that is
//! applied.

use overterm_kube_fake::{Asked, Reply};

use crate::picker::Item;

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
        self.takes_first();
    }

    /// The one that is chosen as the choice opens.
    fn takes_first(&mut self) {
        self.until("the templates are offered", |it| !it.offers().is_empty());
        self.keys("enter");
        self.until("its text is there", |it| it.is_new());
    }

    /// What there is to choose from.
    fn offers(&mut self) -> Vec<Item> {
        self.update(|it, _, _| match &it.over {
            Some(Over::Picker { picker, .. }) if picker.of == Of::Templates => picker.results(),
            _ => Vec::new(),
        })
    }

    fn templates(&self) -> PathBuf {
        let platform = self.clusters.read_with(&self.cx, |it, _| it.platform().clone());
        platform.folders().path(Folder::Support).join("Kubernetes").join("Templates")
    }

    fn has_template(&self, name: &str, text: &str) {
        std::fs::create_dir_all(self.templates()).unwrap();
        std::fs::write(self.templates().join(name), text).unwrap();
    }
}

fn titles(all: &[Item]) -> Vec<&str> {
    all.iter().map(|it| &*it.title).collect()
}

#[gpui::test]
fn a_new_deployment_is_a_text_that_is_tried_asked_and_applied_once(cx: &mut TestAppContext) {
    let mut stage = Stage::on_new("fake-dev", options(), cx);
    stage.press("new");
    stage.takes_first();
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
    stage.update(|it, _, cx| it.show_section(Section::Overview, cx));
    stage.types("T");
    assert_eq!(stage.says(), "A new object begins over a list of objects.");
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

#[gpui::test]
fn the_shown_kinds_template_is_first_and_only_what_is_served_is_offered(cx: &mut TestAppContext) {
    let mut stage = Stage::on_new("fake-dev", options(), cx);
    stage.types("T");
    stage.until("the templates are offered", |it| !it.offers().is_empty());
    // No Secret, though it is served there.
    assert_eq!(titles(&stage.offers()), ["Deployment", "ConfigMap", "Service"]);
    stage.keys("escape");
    stage.update(|it, _, cx| it.show_kind("services", cx));
    stage.cx.run_until_parked();
    let posts =
        |stage: &Stage| stage.fake.requests().iter().filter(|it| it.method != "GET").count();
    let before = posts(&stage);
    stage.types("T");
    stage.until("the templates are offered", |it| !it.offers().is_empty());
    assert_eq!(titles(&stage.offers()), ["Service", "ConfigMap", "Deployment"]);
    // Another kind than the one that shows, found by its name.
    stage.types("deploy");
    stage.keys("enter");
    stage.until("its text is there", |it| it.is_new());
    assert!(stage.text().contains("kind: Deployment\n"));
    stage.rests();
    assert_eq!(posts(&stage), before, "nothing is sent, and nothing reviewed");
    assert_eq!(stage.asked("/my-app"), 0, "nor looked for");
}

#[gpui::test]
fn a_persons_own_template_takes_the_place_of_the_apps(cx: &mut TestAppContext) {
    let mut stage = Stage::on_new("fake-dev", options(), cx);
    let node = "apiVersion: v1\r\nkind: Node\r\nmetadata:\r\n  name: spare\r\n  namespace: x\r\n";
    stage.has_template("spare.yml", node);
    let service = "apiVersion: v1\nkind: Service\nmetadata:\n  name: ours\n  \
                   namespace: ${namespace}\n";
    stage.has_template("service.yaml", service);
    let secret = "---\napiVersion: v1\nkind: Secret\nmetadata: {name: key}\n";
    stage.has_template("with-key.yaml", &format!("{service}{secret}"));
    stage.has_template("words.yaml", "apiVersion: v1\nkind: ConfigMap\nmetadata: {name: a}\n");
    stage.has_template("oven.yaml", "apiVersion: acme.io/v9\nkind: Oven\nmetadata: {name: a}\n");
    stage.types("T");
    stage.until("the templates are offered", |it| !it.offers().is_empty());
    let offers = stage.offers();
    let wanted = [
        "Deployment",
        "ConfigMap — words",
        "ConfigMap",
        "Node — spare",
        "Service — service",
        "with-key.yaml",
        "oven",
    ];
    assert_eq!(titles(&offers), wanted);
    assert_eq!(offers[6].detail, "This cluster serves no Oven.");
    // One that can't be used says why, and nothing begins.
    stage.types("with-key");
    stage.keys("enter");
    assert!(stage.says().starts_with("with-key.yaml can't be used. It has a Secret in it"));
    assert!(!stage.is_new() && stage.asks_it().is_none());
    stage.types("T");
    stage.until("the templates are offered", |it| !it.offers().is_empty());
    stage.types("spare");
    stage.keys("enter");
    stage.until("its text is there", |it| it.is_new());
    let text = stage.text();
    assert!(text.starts_with("# A new Node — fake-dev · in no namespace\n"), "{text}");
    assert!(!text.contains('\r'), "{text}");
    let place = stage.update(|it, _, _| it.edit.as_ref().unwrap().place.clone());
    assert_eq!(place.namespace, None);
    // What is typed into it is no way around: it stays a Node.
    stage.replaces("kind: Node", "kind: Secret");
    stage.press("Apply…");
    stage.until("it is said", |it| {
        it.update(|it, _, _| it.edit.as_ref().is_some_and(|it| it.why.is_some()))
    });
    let why = stage.update(|it, _, _| it.edit.as_ref().unwrap().why.clone()).unwrap();
    assert_eq!(why, "The text is a Secret: only a Node is made here.");
    assert!(stage.sent().is_empty());
}

/// All that its text says is the person's own. One of its name that is there is its values:
/// those aren't read to make one. Once it is made it is opened, as any other.
#[gpui::test]
fn a_new_config_map_is_made_without_reading_another(cx: &mut TestAppContext) {
    const MAP: &str = "/api/v1/namespaces/shop/configmaps/my-config";
    let mut stage = Stage::on_new("fake-dev", options(), cx);
    let made = serde_json::json!({
        "apiVersion": "v1", "kind": "ConfigMap",
        "metadata": { "name": "my-config", "namespace": "shop", "uid": "m-1" },
        "data": { "LOG_LEVEL": "info" },
    });
    stage.fake.says(MAP, Some(Reply::json(200, made.to_string())));
    stage.fake.takes("PATCH", MAP, move |_| Some(Reply::json(201, made.to_string())));
    stage.update(|it, _, cx| it.show_kind("configmaps", cx));
    stage.cx.run_until_parked();
    stage.opens_new();
    assert!(stage.text().contains("kind: ConfigMap\n"), "{}", stage.text());
    stage.press("Apply…");
    stage.until("it is said", |it| {
        it.update(|it, _, _| it.edit.as_ref().is_some_and(|it| it.why.is_some()))
    });
    let why = stage.update(|it, _, _| it.edit.as_ref().unwrap().why.clone()).unwrap();
    assert!(why.starts_with("configmap shop/my-config is there already"), "{why}");
    assert!(stage.sent().is_empty(), "not even tried");

    stage.fake.says(MAP, Some(Reply::json(404, "{}")));
    stage.press("Apply…");
    stage.until("it asks", |it| it.asks_it().is_some());
    assert_eq!(stage.asks_it().unwrap().title, "Make configmap shop/my-config?");
    stage.keys("enter");
    assert_eq!(stage.ends(), "Made configmap shop/my-config in fake-dev.");
    let asked = stage.fake.requests();
    let of_it: Vec<_> = asked.iter().filter(|it| it.path.contains("/my-config")).collect();
    let made = |it: &&Asked| it.method == "PATCH" && !it.path.contains("dryRun");
    let made = of_it.iter().position(made).expect("it is made");
    let reads: Vec<_> = of_it[..made].iter().filter(|it| it.method == "GET").collect();
    assert!(reads.len() >= 3, "for the one that is there, before the trial and after the yes");
    for it in reads {
        let accept = &it.headers["accept"];
        assert!(accept.contains("PartialObjectMetadata"), "{}: {accept}", it.path);
        assert!(!accept.contains("application/json,") && !accept.ends_with("application/json"));
    }
}

/// The rows of the list of everything that are the templates'.
fn rows(stage: &mut Stage) -> Vec<Row> {
    let page = stage.page();
    stage.cx.update(|_, cx| crate::template::rows(&page, cx))
}

impl Stage {
    fn runs_row(&mut self, title: &str) {
        let all = rows(self);
        let row = all.iter().find(|it| &*it.title == title).expect("it is a row");
        self.cx.update(|window, cx| row.run(window, cx));
        self.cx.run_until_parked();
    }

    fn new_text(&mut self) -> String {
        self.until("its text is there", |it| it.is_new());
        self.text()
    }
}

#[gpui::test]
fn each_template_is_in_the_list_of_everything(cx: &mut TestAppContext) {
    cx.update(overterm_editor::init);
    let mut stage = Stage::new(cx);
    let all = rows(&mut stage);
    let titles: Vec<_> = all.iter().map(|it| it.title.to_string()).collect();
    assert_eq!(titles.len(), 15);
    assert_eq!(titles[..2], ["New Kubernetes ConfigMap", "New Kubernetes CronJob"]);
    assert_eq!(titles[14], "Open Kubernetes Templates Folder");
    assert!(!titles.iter().any(|it| it.contains("Secret")));
    // Nothing was read for them, and nothing looked at.
    assert!(!stage.clusters.read_with(&stage.cx, |it, _| it.is_read));
    assert!(stage.all_asked().is_empty());

    // The page isn't open and has read nothing yet: it goes there by itself.
    stage.runs_row("New Kubernetes Service");
    let text = stage.new_text();
    assert!(text.starts_with("# A new Service — fake-dev · namespace shop\n"), "{text}");
    assert!(stage.sent().is_empty());
    // What was typed isn't lost by another.
    stage.replaces("kind: Service", "kind: Service # mine");
    stage.runs_row("New Kubernetes Deployment");
    stage.until("it asks", |it| it.asks_it().is_some());
    assert_eq!(stage.asks_it().unwrap().title, "Discard the text of a new Service?");
    assert!(stage.text().contains("# mine"));
    stage.press("say yes");
    stage.until("the other is there", |it| it.is_new() && it.text().contains("kind: Deployment"));

    let off = Options { is_on: false, ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(off, cx));
    assert!(rows(&mut stage).is_empty());
}

#[gpui::test]
fn a_template_of_the_list_goes_through_the_same_checks(cx: &mut TestAppContext) {
    let mut set = options();
    set.contexts.entry("kind-shop".into()).or_default().writable = Some(false);
    let mut stage = Stage::on_new("fake-prod", set, cx);
    stage.runs_row("New Kubernetes Ingress");
    stage.until("it is said", |it| it.says() == "This cluster serves no Ingress.");
    assert!(!stage.is_new());

    // The person's own takes its place. From the Overview the list shows first.
    let service = "apiVersion: v1\nkind: Service\nmetadata:\n  name: ours\n";
    stage.has_template("service.yaml", service);
    stage.has_template("deployment.yaml", "a: [1");
    stage.update(|it, _, cx| it.show_section(Section::Overview, cx));
    stage.runs_row("New Kubernetes Service");
    let text = stage.new_text();
    assert!(text.contains("PRODUCTION · ") && text.contains("name: ours"), "{text}");
    // One that can't is said, and the app's own begins.
    stage.runs_row("New Kubernetes Deployment");
    stage.until("the other is there", |it| it.is_new() && it.text().contains("kind: Deployment"));
    let says = stage.says();
    assert!(says.starts_with("Overterm's: your deployment.yaml can't be used. Line "), "{says}");
    stage.press("Stop Editing");
    stage.until("it is gone", |it| !it.is_new());

    stage.update(|it, _, cx| it.pick_context("kind-shop", cx));
    stage.runs_row("New Kubernetes Service");
    let says = stage.says();
    assert!(says.starts_with("This context is read-only"), "{says}");
    assert!(!stage.is_new() && stage.sent().is_empty());
}

#[gpui::test]
fn a_template_of_the_list_says_why_it_waits_or_cant_begin(cx: &mut TestAppContext) {
    cx.update(overterm_editor::init);
    let mut stage = Stage::new(cx);
    stage.doors.lock().unwrap().fails = Some(Problem::AwsSignIn { profile: Some("acme".into()) });
    stage.runs_row("New Kubernetes Service");
    stage.until("the page heard that it failed", |it| {
        it.update(|it, _, _| it.looks.as_ref().is_some_and(|it| it.problem.is_some()))
    });
    assert_eq!(stage.says(), "The new object begins once it is known what this cluster serves.");
    assert!(!stage.is_new());
    stage.doors.lock().unwrap().fails = None;
    stage.update(|it, _, cx| it.try_again(cx));
    assert!(stage.new_text().contains("kind: Service"));
}

#[gpui::test]
fn the_templates_folder_is_made_and_shown(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let (folder, platform) =
        (stage.templates(), stage.clusters.read_with(&stage.cx, |it, _| it.platform().clone()));
    assert!(!folder.exists());
    stage.runs_row("Open Kubernetes Templates Folder");
    stage.until("it is shown", |_| !platform.openers().revealed().is_empty());
    assert!(folder.is_dir());
    assert_eq!(platform.openers().revealed(), std::slice::from_ref(&folder));
    assert!(!stage.update(|it, _, _| it.is_shown), "the page stays away");
    // A file is in its place: nothing is shown, and the window says so.
    std::fs::remove_dir(&folder).unwrap();
    std::fs::write(&folder, "").unwrap();
    stage.runs_row("Open Kubernetes Templates Folder");
    stage.until("it is said", |it| {
        let window = it.window;
        window.read_with(&it.cx, |it, _| it.corner_words().is_some()).unwrap()
    });
    assert_eq!(platform.openers().revealed().len(), 1);
}
