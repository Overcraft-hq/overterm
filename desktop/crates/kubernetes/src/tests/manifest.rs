//! A file of a bound checkout, compared with its cluster and applied after a question.

use gpui::{AppContext as _, Entity, ParentElement as _, Styled as _, point};
use overterm_editor::{EditorPane, Look, Options as Editor};
use overterm_kube_fake::{Asked, Reply};
use overterm_kube_gitops::binding::{Binding, Bindings};
use overterm_window::{ChromeTheme, Confirmation};

use super::changing::allows;
use super::editing::cart;
use super::*;
use crate::manifest::{Begins, Manifest};
use crate::remembered;

const CART: &str = "/apis/apps/v1/namespaces/shop/deployments/cart";
const DESK: &str = "/apis/apps/v1/namespaces/shop/deployments/desk";
const TWO: &str = "\
apiVersion: apps/v1
kind: Deployment
metadata: {name: cart}
spec: {replicas: 5}
---
apiVersion: apps/v1
kind: Deployment
metadata: {name: desk, namespace: shop}
";

/// The way most write it: what is within braces isn't looked at field by field.
const BLOCK: &str = "\
apiVersion: apps/v1
kind: Deployment
metadata:
  name: cart
spec:
  replicas: 5
";

/// A file in its tab.
struct Written {
    stage: Stage,
    file: std::path::PathBuf,
    manifest: Entity<Manifest>,
    pane: Entity<EditorPane>,
}

impl Written {
    /// `name` with `text` in a checkout that is bound to `context`, if to any.
    fn new(
        context: Option<&str>,
        name: &str,
        text: &str,
        options: Options,
        cx: &mut TestAppContext,
    ) -> Self {
        cx.update(overterm_editor::init);
        let mut stage = Stage::with(options, cx);
        let platform = stage.clusters.read_with(&stage.cx, |it, _| it.platform().clone());
        let top = platform.folders().make(Folder::Home).unwrap().join("fleet");
        std::fs::create_dir_all(top.join(".git")).unwrap();
        std::fs::create_dir_all(top.join("deploy")).unwrap();
        let file = top.join("deploy").join(name);
        std::fs::write(&file, text).unwrap();
        if let Some(context) = context {
            let mut all = Bindings::default();
            all.bind(Binding {
                checkout: overterm_platform::real_path(&top).unwrap().to_string_lossy().into(),
                context: context.into(),
                namespace: "shop".into(),
                ..Binding::default()
            });
            remembered::keep_bindings(&platform, &all, false).unwrap();
        }
        stage.fake.says(CART, Some(cart("41", 3)));
        allows(&stage.fake, true);
        stage.fake.takes("PATCH", CART, |_| Some(cart("41", 5)));
        stage.fake.takes("PATCH", DESK, |_| {
            let made = "{\"kind\": \"Deployment\", \"metadata\": {\"name\": \"desk\", \"uid\": \
                        \"u-2\"}}";
            Some(Reply::json(200, made))
        });
        let begins = Begins::of(&file, &stage.clusters).unwrap();
        let options = Editor { knower: Some(begins.knower.clone()), ..Editor::default() };
        let look = Look::of_terminal(gpui::black(), gpui::white(), [gpui::white(); 8]);
        let path = file.clone();
        let (pane, manifest) = stage.cx.update(|window, cx| {
            let pane = cx.new(|cx| EditorPane::open(path, &platform, options, look, window, cx));
            (pane.clone(), begins.with(&pane, ChromeTheme::default(), cx))
        });
        stage.until("the file is read", |it| {
            it.cx.read_entity(&pane, |it, _| !it.is_reading() && it.text().to_string() == text)
        });
        Self { stage, file, manifest, pane }
    }

    fn tries(&mut self, asks: bool) {
        let manifest = self.manifest.clone();
        self.stage.cx.update(|window, cx| {
            manifest.update(cx, |it, cx| it.tries(asks, window, cx));
        });
        self.stage
            .until("it is over", |it| it.cx.read_entity(&manifest, |it, _| it.stays().is_none()));
    }

    fn said(&mut self) -> String {
        self.stage.cx.read_entity(&self.manifest, |it, _| it.says.clone().unwrap_or_default())
    }

    /// Whether its bar has what compares and applies.
    fn is_bound(&mut self) -> bool {
        let manifest = self.manifest.clone();
        self.stage.cx.draw(point(px(0.), px(0.)), size(px(900.), px(600.)), |_, _| {
            gpui::div().size_full().child(manifest)
        });
        self.stage.cx.debug_bounds("manifest Apply…").is_some()
    }

    fn asks_it(&mut self) -> Option<Confirmation> {
        let window = self.stage.window;
        window.update(&mut self.stage.cx, |it, _, cx| it.confirmation(cx).cloned()).unwrap()
    }

    fn patches(&self) -> Vec<Asked> {
        self.stage.fake.requests().into_iter().filter(|it| it.method == "PATCH").collect()
    }

    fn knows_contexts(&mut self) {
        let clusters = self.stage.clusters.clone();
        self.stage
            .until("its contexts are known", |it| it.cx.read_entity(&clusters, |it, _| it.is_read));
        self.stage.cx.run_until_parked();
    }
}

#[gpui::test]
fn a_file_is_compared_asked_about_and_applied(cx: &mut TestAppContext) {
    let mut it = Written::new(Some("fake-dev"), "shop.yaml", TWO, options(), cx);
    it.knows_contexts();
    assert!(it.is_bound());
    // Opening it asked the cluster nothing.
    assert!(it.stage.all_asked().is_empty() && it.stage.doors.lock().unwrap().opened.is_empty());

    it.tries(false);
    assert_eq!((it.said(), it.asks_it()), (String::new(), None));
    let tried = it.patches();
    assert!(tried.len() == 2 && tried.iter().all(|it| it.path.contains("dryRun=All")));
    assert!(it.is_bound());

    it.tries(true);
    let asks = it.asks_it().unwrap();
    assert_eq!(asks.title, "Apply 2 objects of shop.yaml?");
    assert_eq!((asks.button.as_ref(), asks.typed.as_ref()), ("Apply", None));
    let lines = asks.lines.join("\n");
    assert!(lines.contains("  deployment shop/cart +1 −1"), "{lines}");
    assert!(lines.contains("  deployment shop/desk is made"), "{lines}");
    assert!(lines.contains("Application shop-cart"), "{lines}");
    assert!(lines.contains("apply --server-side --field-manager=overterm -f shop.yaml"), "{lines}");
    assert!(it.patches().iter().all(|it| it.path.contains("dryRun=All")));

    it.stage.keys("enter");
    let manifest = it.manifest.clone();
    it.stage.until("it is applied", |it| {
        it.cx.read_entity(&manifest, |it, _| {
            it.says.as_ref().is_some_and(|it| it.starts_with("Applied"))
        })
    });
    assert_eq!(it.said(), "Applied 2 deployments in fake-dev.");
    let sent = it.patches();
    assert_eq!(sent[4].path, format!("{CART}?fieldManager=overterm"));
    assert_eq!(sent[5].path, format!("{DESK}?fieldManager=overterm"));
    assert_eq!(sent.len(), 6);
    // The file is the person's: it isn't written.
    assert_eq!(std::fs::read_to_string(&it.file).unwrap(), TWO);
}

#[gpui::test]
fn on_production_it_is_typed(cx: &mut TestAppContext) {
    let one = TWO.split("---").next().unwrap();
    for (text, typed) in [(one, "cart"), (TWO, "2")] {
        let mut it = Written::new(Some("fake-prod"), "shop.yaml", text, options(), cx);
        it.knows_contexts();
        it.tries(true);
        let asks = it.asks_it().unwrap();
        assert_eq!(asks.typed.as_deref(), Some(typed));
        assert!(asks.is_grave && asks.scope.unwrap().starts_with("PRODUCTION · "));
        // A yes without it is none.
        it.stage.keys("enter");
        assert!(it.patches().iter().all(|it| it.path.contains("dryRun=All")));
        assert!(it.asks_it().is_some());
    }
}

#[gpui::test]
fn what_isnt_a_bound_manifest_is_left_alone(cx: &mut TestAppContext) {
    let compose = "services:\n  web: {image: nginx}\n";
    let kustomization = "resources: [https://acme.example/base]\n";
    for (context, name, text, is_known) in [
        (None, "shop.yaml", TWO, false),
        (Some("fake-dev"), "compose.yaml", compose, false),
        (Some("fake-dev"), "kustomization.yaml", kustomization, true),
    ] {
        let mut it = Written::new(context, name, text, options(), cx);
        for _ in 0..20 {
            it.stage.cx.executor().advance_clock(Duration::from_secs(1));
            it.stage.cx.run_until_parked();
        }
        assert!(!it.is_bound(), "{name}");
        let clusters = it.stage.clusters.clone();
        assert_eq!(it.stage.cx.read_entity(&clusters, |it, _| it.is_read), is_known, "{name}");
        assert!(it.stage.all_asked().is_empty());
    }
    let clusters = Written::new(None, "a.yaml", "", options(), cx).stage.clusters;
    assert!(Begins::of(std::path::Path::new("a.json"), &clusters).is_none());
}

#[gpui::test]
fn a_context_that_is_read_only_isnt_asked(cx: &mut TestAppContext) {
    let mut options = options();
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    options.contexts.insert("fake-dev".into(), read_only);
    let mut it = Written::new(Some("fake-dev"), "shop.yaml", TWO, options, cx);
    it.knows_contexts();
    assert!(!it.is_bound(), "it has no buttons");
    it.tries(true);
    assert!(it.said().contains("read-only"), "{}", it.said());
    assert!(it.stage.all_asked().is_empty() && it.asks_it().is_none());
}

#[gpui::test]
fn a_fault_keeps_all_of_it(cx: &mut TestAppContext) {
    let mut it = Written::new(Some("fake-dev"), "shop.yaml", TWO, options(), cx);
    it.knows_contexts();
    let no = "{\"kind\": \"Status\", \"message\": \"spec.replicas: Invalid\"}";
    it.stage.fake.takes("PATCH", CART, move |_| Some(Reply::json(422, no)));
    it.tries(true);
    assert!(it.asks_it().is_none());
    assert!(it.said().contains("put right"), "{}", it.said());
    // What is typed then is another text, of which nothing is said.
    let pane = it.pane.clone();
    it.stage.cx.update(|window, cx| {
        pane.update(cx, |it, cx| it.set_text(TWO.replace('5', "4"), window, cx));
    });
    it.stage.cx.run_until_parked();
    assert_eq!(it.said(), "");
    it.stage.fake.takes("PATCH", CART, |_| Some(cart("41", 4)));
    it.tries(true);
    let lines = it.asks_it().unwrap().lines.join("\n");
    assert!(lines.contains("the file isn't saved") && !lines.contains("Equals:"), "{lines}");
}

#[gpui::test]
fn its_fields_are_its_bound_clusters(cx: &mut TestAppContext) {
    let mut it = Written::new(Some("fake-dev"), "shop.yaml", BLOCK, options(), cx);
    super::docs::says_all(&it.stage);
    it.knows_contexts();
    let (pane, at) = (it.pane.clone(), BLOCK.find("replicas").unwrap() + 2);
    let knower = Begins::of(&it.file, &it.stage.clusters).unwrap().knower;
    let asks = |it: &mut Written, knower: &overterm_editor::Knower| {
        let says = it.stage.cx.update(|_, cx| knower.0.says(&BLOCK.into(), at, true, cx));
        let mut said = None;
        let mut says = Box::pin(says);
        it.stage.until("it is said", |_| {
            said = futures::FutureExt::now_or_never(&mut says);
            said.is_some()
        });
        said.flatten().map(|it| it.markdown)
    };
    // Of a file of no known checkout nothing is said; the tab's own knows.
    assert_eq!(asks(&mut it, &knower), None);
    let knower = it.stage.cx.read_entity(&it.manifest, |it, _| it.knower());
    let said = asks(&mut it, &knower).unwrap();
    assert!(said.contains("replicas") && said.contains("fake-dev's API"), "{said}");
    // And what it doesn't know is marked from then on.
    it.stage.cx.update(|window, cx| {
        pane.update(cx, |it, cx| it.set_text(BLOCK.replace("replicas", "replica"), window, cx));
    });
    it.stage.until("it is marked", |it| {
        it.cx.read_entity(&pane, |it, _| it.problems().any(|it| it.1.contains("“replica”")))
    });
}
