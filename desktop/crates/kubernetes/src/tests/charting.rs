//! The checkout's chart against the release that it is bound to, and the upgrade by it.

use gpui::TestAppContext;
use overterm_kube::change::READ_ONLY;
use overterm_kube_gitops::binding::Binding;
use overterm_window::Confirmation;

use super::changing::allows;
use super::helm::{records, releases};
use super::rail::Checkout;
use super::*;
use crate::helm::Part;

const CHART: &str = "charts/till/Chart.yaml";
const FILES: [(&str, &str); 2] = [
    (CHART, "apiVersion: v2\nname: till\nversion: 1.5.0\n"),
    ("charts/till/templates/till.yaml", "replicas: {{ .Values.replicas }}\n"),
];
/// One has another number, its Secret another password, and one is new.
const RENDERED: &str = "---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: till\n\
    spec:\n  replicas: 5\n---\napiVersion: v1\nkind: Secret\nmetadata:\n  name: till\n\
    stringData:\n  pin: hunter23\n---\napiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: more\n";

/// A checkout with the chart, bound to `till`, and its panel.
fn bound(settings: ContextSettings, cx: &mut TestAppContext) -> Option<(Stage, Checkout)> {
    let (mut stage, checkout) = Stage::railed(&FILES, cx)?;
    releases(&stage.fake);
    records(&stage.fake);
    allows(&stage.fake, true);
    {
        let mut doors = stage.doors.lock().unwrap();
        doors.tools = vec!["helm"];
        doors.renders = Some(Ok(RENDERED.into()));
    }
    let options = Options { contexts: [("fake-dev".into(), settings)].into(), ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(options, cx));
    let binding = Binding {
        checkout: checkout.top.to_string_lossy().into_owned(),
        context: "fake-dev".into(),
        namespace: "shop".into(),
        release: Some("till".into()),
        ..Binding::default()
    };
    stage.clusters.update(&mut stage.cx, |it, cx| it.bind(binding, cx));
    stage.until("its buttons", |it| it.cx.debug_bounds("diff chart").is_some());
    Some((stage, checkout))
}

impl Stage {
    fn compared(&mut self) -> (String, String) {
        let read = |page: &Page| {
            let Some(crate::page::Over::Compared(it)) = &page.over else { return None };
            let lines = it.came.as_ref()?.as_ref().unwrap_or_else(|why| panic!("{why}"));
            let lines: Vec<_> = lines.iter().map(|it| it.text.clone()).collect();
            Some((it.note.to_string(), lines.join("\n")))
        };
        self.until("it is compared", |it| it.update(|it, _, _| read(it).is_some()));
        self.update(|it, _, _| read(it)).unwrap()
    }

    fn question_comes(&mut self) -> Confirmation {
        self.until("it asks", |it| it.asks().is_some());
        self.asks().unwrap()
    }

    fn run(&self) -> usize {
        self.host.typed.borrow().len()
    }
}

#[gpui::test]
fn the_chart_is_compared_masked(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = bound(ContextSettings::default(), cx) else { return };
    assert_eq!(stage.asked("sh.helm.release.v1."), 0, "nothing is read before a press");
    stage.press("diff chart");
    let (note, text) = stage.compared();
    assert!(note.starts_with("3 of 3 objects would change (+"), "{note}");
    assert!(note.contains("helm template of till-1.5.0 with revision 2's values"), "{note}");
    assert!(text.contains("replicas: 5") && text.contains("# ConfigMap more"), "{text}");
    assert!(!text.contains("hunter") && !text.contains("ghp_fake"), "{text}");
    assert_eq!(stage.asked("sh.helm.release.v1."), 1, "the newest record, once");

    // The values go by its stdin, and never as a word.
    let (words, input) = stage.doors.lock().unwrap().rendered[0].clone();
    let folder = checkout.top.join("charts").join("till");
    let begins = ["template", "till", folder.to_str().unwrap(), "--namespace", "shop"];
    assert_eq!(words[..5], begins);
    assert!(
        words[5..].starts_with(&["--values", "-", "--is-upgrade", "--no-hooks"].map(Into::into))
    );
    assert!(words.iter().any(|it| it.contains("apps/v1/Deployment")), "{words:?}");
    assert!(!words.join(" ").contains("ghp_fake"));
    assert!(String::from_utf8(input).unwrap().contains("ghp_fake"));
    assert!(stage.sent().is_empty() && stage.run() == 0);
}

#[gpui::test]
fn an_upgrade_is_asked_with_what_it_changes(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = bound(ContextSettings::default(), cx) else { return };
    stage.press("upgrade release");
    let asks = stage.question_comes();
    assert_eq!(asks.title, "Upgrade Helm release shop/till from the checkout's chart?");
    assert_eq!(asks.scope.unwrap(), "fake-dev · namespace shop");
    assert!(asks.lines[0].starts_with("helm makes revision 3 from the checkout's chart (till-1.5"));
    assert!(asks.lines[1].starts_with("3 of 3 objects would change"));
    stage.compared();
    assert_eq!(stage.run(), 0);
    stage.keys("enter");
    let (context, line) = stage.enters(1);
    assert_eq!(context, "fake-dev");
    assert!(line.contains(" HELM_DRIVER=secret helm upgrade till "), "{line}");
    let ends = " --reset-then-reuse-values --kube-context fake-dev -n shop";
    assert!(line.ends_with(ends), "{line}");
    let folder = checkout.top.join("charts").join("till");
    assert!(line.contains(folder.to_str().unwrap()), "{line}");
}

#[gpui::test]
fn a_chart_that_was_touched_meanwhile_isnt_deployed(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = bound(ContextSettings::default(), cx) else { return };
    stage.press("upgrade release");
    stage.question_comes();
    std::fs::write(checkout.top.join("charts/till/values.yaml"), "replicas: 9\n").unwrap();
    stage.keys("enter");
    let why = stage.ends();
    assert!(why.starts_with("The chart changed since its diff"), "{why}");

    // Somebody else upgraded it.
    let window = stage.window;
    window
        .update(&mut stage.cx, |it, window, cx| it.show_panel("kubernetes-panel", window, cx))
        .unwrap();
    stage.until("its buttons", |it| it.cx.debug_bounds("upgrade release").is_some());
    stage.press("upgrade release");
    stage.question_comes();
    let item = serde_json::json!({ "metadata": { "name": "sh.helm.release.v1.till.v3",
        "namespace": "shop", "labels": { "owner": "helm", "name": "till", "version": "3",
            "status": "deployed" } } });
    let list = serde_json::json!({ "metadata": {}, "items": [item] }).to_string();
    let path = "/api/v1/namespaces/shop/secrets?labelSelector=owner%3Dhelm%2Cname%3Dtill";
    stage.fake.says(path, Some(overterm_kube_fake::Reply::json(200, list)));
    stage.keys("enter");
    let why = stage.ends();
    assert!(why.starts_with("The release changed since its diff (revision 3 now)"), "{why}");
    stage.rests();
    assert_eq!(stage.run(), 0);
}

#[gpui::test]
fn what_helm_says_shows_no_secret(cx: &mut TestAppContext) {
    let Some((mut stage, _checkout)) = bound(ContextSettings::default(), cx) else { return };
    let why = "helm template failed: execution error: bad value \"ghp_fake\"".to_owned();
    stage.doors.lock().unwrap().renders = Some(Err(why));
    stage.press("upgrade release");
    let said = |page: &Page| match &page.over {
        Some(crate::page::Over::Compared(it)) => it.came.clone()?.err(),
        _ => None,
    };
    stage.until("it failed", |it| it.update(|it, _, _| said(it).is_some()));
    let why = stage.update(|it, _, _| said(it)).unwrap();
    assert!(why.starts_with("helm template failed") && !why.contains("ghp_fake"), "{why}");
    assert!(stage.asks().is_none());
}

#[gpui::test]
fn production_is_asked_before_its_values_are_read(cx: &mut TestAppContext) {
    let settings = options().contexts["fake-prod"].clone();
    let Some((mut stage, _checkout)) = bound(settings, cx) else { return };
    stage.press("upgrade release");
    let asks = stage.question_comes();
    assert_eq!(asks.title, "Read this release's values to compare its chart?");
    assert_eq!(stage.asked("sh.helm.release.v1."), 0);
    stage.press("say yes");
    stage.until("the next", |it| {
        it.asks().is_some_and(|it| it.title.starts_with("Upgrade Helm release"))
    });
    assert_eq!(stage.asks().unwrap().typed.unwrap(), "till");
    stage.keys("enter");
    stage.rests();
    assert_eq!(stage.run(), 0);
}

#[gpui::test]
fn a_context_that_is_read_only_is_only_compared(cx: &mut TestAppContext) {
    let settings = ContextSettings { writable: Some(false), ..Default::default() };
    let Some((mut stage, _checkout)) = bound(settings, cx) else { return };
    stage.press("diff chart");
    stage.compared();
    stage.press("upgrade");
    assert_eq!(stage.says(), READ_ONLY);
    assert!(stage.asks().is_none());
    assert_eq!(stage.update(|it, _, _| it.looks.as_ref().unwrap().helm.part), Part::History);
}
