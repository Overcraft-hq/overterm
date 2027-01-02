//! An object's text while somebody edits it: followed, asked about, tried, and applied once.

use gpui::{AppContext as _, Entity};
use overterm_editor::EditorPane;
use overterm_kube_detail::tab::Tab;
use overterm_kube_detail::yaml::edit::Now;
use overterm_kube_fake::{Asked, Reply};
use overterm_window::Confirmation;

use super::changing::allows;
use super::*;

const CART: &str = "/apis/apps/v1/namespaces/shop/deployments/cart";

pub fn cart(version: &str, replicas: u32) -> Reply {
    let text = format!(
        "{{\"apiVersion\": \"apps/v1\", \"kind\": \"Deployment\", \"metadata\": {{\"name\": \
         \"cart\", \"namespace\": \"shop\", \"uid\": \"u-1\", \"resourceVersion\": \"{version}\", \
         \"annotations\": {{\"argocd.argoproj.io/tracking-id\": \
         \"shop-cart:apps/Deployment:shop/cart\"}}}}, \"spec\": {{\"replicas\": {replicas}, \
         \"template\": {{\"spec\": {{\"containers\": [{{\"name\": \"app\", \"env\": [{{\"name\": \
         \"DB_PASSWORD\", \"value\": \"hunter22\"}}]}}]}}}}}}}}"
    );
    Reply::json(200, text)
}

impl Stage {
    /// The deployment `shop/cart` of `context`, with its text being edited.
    pub fn editing(context: &str, options: Options, cx: &mut TestAppContext) -> Self {
        cx.update(overterm_editor::init);
        let mut stage = Self::with(options, cx);
        stage.serves("41", 3);
        allows(&stage.fake, true);
        stage.fake.takes("PATCH", CART, |_| Some(cart("41", 5)));
        stage.toggle();
        stage.until("its contexts are read", |it| it.update(|it, _, _| it.looks.is_some()));
        let context = context.to_owned();
        stage.update(|it, _, cx| {
            it.pick_context(&context, cx);
            it.show_namespaces(Scope::of(["shop"]), cx);
            it.show_kind("deployments.apps", cx);
        });
        stage.until("it is there", |it| it.names() == ["cart"]);
        stage.keys("down");
        stage.types("y");
        stage.until("its text is there", |it| it.edits());
        stage
    }

    fn serves(&self, version: &str, replicas: u32) {
        self.fake.says(CART, Some(cart(version, replicas)));
    }

    fn edits(&mut self) -> bool {
        self.update(|it, _, _| it.edit_here().is_some())
    }

    pub fn pane(&mut self) -> Entity<EditorPane> {
        self.update(|it, _, _| it.edit.as_ref().unwrap().pane.clone())
    }

    pub fn text(&mut self) -> String {
        let pane = self.pane();
        self.cx.read_entity(&pane, |it, _| it.text().to_string())
    }

    pub fn replaces(&mut self, from: &str, to: &str) {
        let text = self.text();
        assert!(text.contains(from), "{text}");
        let (pane, text) = (self.pane(), text.replacen(from, to, 1));
        self.cx.update(|window, cx| pane.update(cx, |it, cx| it.set_text(text, window, cx)));
        self.cx.run_until_parked();
    }

    fn now(&mut self) -> Now {
        self.update(|it, _, _| it.edit.as_ref().unwrap().buffer.now.clone())
    }

    fn is_changed(&mut self) -> bool {
        self.update(|it, _, _| it.edit.as_ref().unwrap().is_changed)
    }

    fn applies(&mut self) {
        self.update(|it, window, cx| it.try_edit(true, window, cx));
    }

    fn why(&mut self) -> String {
        self.until("it is over", |it| it.update(|it, _, _| it.changing.is_none()));
        self.update(|it, _, _| it.edit.as_ref().unwrap().why.clone().unwrap_or_default())
    }

    pub fn asks_it(&mut self) -> Option<Confirmation> {
        let window = self.window;
        window.update(&mut self.cx, |it, _, cx| it.confirmation(cx).cloned()).unwrap()
    }

    fn patches(&self) -> Vec<Asked> {
        self.fake.requests().into_iter().filter(|it| it.method == "PATCH").collect()
    }

    fn read_anew(&mut self) {
        self.update(|it, _, cx| it.read_again(cx));
    }
}

#[gpui::test]
fn edits_are_tried_asked_and_applied_once(cx: &mut TestAppContext) {
    let mut stage = Stage::editing("fake-dev", options(), cx);
    assert!(!stage.text().contains("hunter22") && !stage.text().contains("resourceVersion"));
    assert!(!stage.is_changed());
    // With nothing typed there is nothing to try.
    stage.applies();
    assert_eq!(stage.says(), "Nothing is changed in the text.");
    stage.replaces("replicas: 3", "replicas: 5");
    assert!(stage.is_changed());

    stage.update(|it, window, cx| it.try_edit(false, window, cx));
    stage
        .until("it is tried", |it| it.update(|it, _, _| it.edit.as_ref().unwrap().tried.is_some()));
    assert_eq!(stage.asks_it(), None, "it was only to be seen");
    let tried = stage.patches();
    assert!(tried.len() == 1 && tried[0].path.contains("dryRun=All"));

    stage.applies();
    stage.until("it asks", |it| it.asks_it().is_some());
    let asks = stage.asks_it().unwrap();
    assert_eq!(asks.title, "Apply the edits to deployment shop/cart?");
    assert_eq!((asks.button.as_ref(), asks.typed.is_none()), ("Apply", true));
    let lines = asks.lines.join("\n");
    assert!(lines.starts_with("Its lines change by +1 −1,"), "{lines}");
    assert!(lines.contains("Application shop-cart") && lines.contains("selfHeal"), "{lines}");
    assert!(lines.contains("apply --server-side --field-manager=overterm -f -"), "{lines}");
    assert!(stage.patches().iter().all(|it| it.path.contains("dryRun=All")));

    stage.keys("enter");
    stage.until("it is over", |it| {
        it.update(|it, _, _| it.changing.is_none()) && it.patches().len() == 3
    });
    stage.until("it is said", |it| it.says().starts_with("Applied"));
    let sent = stage.patches();
    assert_eq!(sent[2].path, format!("{CART}?fieldManager=overterm"));
    let body = String::from_utf8_lossy(&sent[2].body).into_owned();
    assert!(body.contains("\"replicas\":5") && body.contains("hunter22"), "{body}");
    assert!(!stage.is_changed(), "it is the cluster's now");
    // How the server has it from then on.
    stage.serves("42", 6);
    stage.read_anew();
    stage.until("it follows", |it| it.text().contains("replicas: 6"));
    assert_eq!(stage.patches().len(), 3);
}

#[gpui::test]
fn a_text_follows_until_somebody_types(cx: &mut TestAppContext) {
    let mut stage = Stage::editing("fake-dev", options(), cx);
    stage.serves("42", 4);
    stage.read_anew();
    stage.until("it follows", |it| it.text().contains("replicas: 4"));
    assert!(!stage.is_changed());
    stage.replaces("replicas: 4", "replicas: 9");
    stage.serves("43", 7);
    stage.read_anew();
    stage.until("it is said", |it| matches!(it.now(), Now::Moved(_)));
    assert!(stage.text().contains("replicas: 9"), "what was typed stays");
    stage.applies();
    assert!(stage.says().contains("say first whose text"));
    // Mine, over what is there now; then theirs.
    stage.update(|it, _, cx| it.keep_mine(cx));
    assert!(stage.now() == Now::Same && stage.is_changed());
    stage.serves("44", 8);
    stage.read_anew();
    stage.until("it is said", |it| matches!(it.now(), Now::Moved(_)));
    stage.update(|it, _, cx| it.take_theirs(cx));
    stage.cx.run_until_parked();
    assert!(stage.text().contains("replicas: 8") && !stage.is_changed());
    // And the object goes: the text is still there.
    stage.replaces("replicas: 8", "replicas: 9");
    stage.fake.says(CART, None);
    stage.read_anew();
    stage.until("it is gone", |it| it.now() == Now::Gone);
    assert!(stage.text().contains("replicas: 9"));
    stage.applies();
    assert!(stage.says().contains("isn't there any more"));
    assert!(stage.patches().is_empty());
}

#[gpui::test]
fn whatever_would_lose_them_asks(cx: &mut TestAppContext) {
    let mut stage = Stage::editing("fake-dev", options(), cx);
    // Untouched there is nothing to lose.
    stage.update(|it, window, cx| it.close_detail(window, cx));
    assert!(stage.asks_it().is_none() && stage.update(|it, _, _| it.edit.is_none()));

    stage.keys("down");
    stage.types("y");
    stage.until("its text is there", |it| it.edits());
    // The keys are the text's: none of them does what it does on the page.
    stage.types("0");
    assert!(stage.is_changed() && stage.asks_it().is_none());
    type Leaves = fn(&mut Page, &mut Window, &mut Context<Page>);
    let ways: [Leaves; 5] = [
        |it, window, cx| {
            it.close_detail(window, cx);
        },
        |it, _, cx| it.stop_editing(cx),
        |it, _, cx| it.show_section(Section::Helm, cx),
        |it, _, cx| it.pick_context("fake-prod", cx),
        |it, _, cx| {
            let mut other = it.opened_detail().unwrap().place.clone();
            other.name = "desk".into();
            it.open_place(other, crate::detail::From::Link, cx);
        },
    ];
    for leaves in ways {
        stage.update(leaves);
        stage.cx.run_until_parked();
        let asks = stage.asks_it().expect("it asks");
        assert_eq!(asks.title, "Discard the edits to deployment shop/cart?");
        stage.keys("escape");
        assert!(stage.asks_it().is_none() && stage.edits() && stage.is_changed());
    }
    // Another tab of it, and the page put away, lose nothing.
    stage.update(|it, _, cx| it.show_tab(Tab::Events, cx));
    stage.toggle();
    stage.toggle();
    assert!(stage.asks_it().is_none() && stage.is_changed());
    // The window.
    let window = stage.window;
    window.update(&mut stage.cx, |it, window, cx| it.close_window(window, cx)).unwrap();
    stage.cx.run_until_parked();
    if stage.cx.has_pending_prompt() {
        stage.cx.simulate_prompt_answer("Close Window");
        stage.cx.run_until_parked();
    }
    let asks = stage.asks_it().expect("it asks");
    assert!(asks.title.contains("deployment shop/cart in fake-dev"), "{}", asks.title);
    stage.keys("escape");
    assert!(stage.is_changed());
    // And a yes goes on with what was to be done.
    stage.update(|it, window, cx| it.close_detail(window, cx));
    stage.cx.run_until_parked();
    let discards = stage.asks_it().unwrap();
    assert_eq!(discards.button, "Discard");
    let yes = stage.cx.debug_bounds("say yes").expect("it is drawn").center();
    stage.cx.simulate_click(yes, gpui::Modifiers::default());
    stage.cx.run_until_parked();
    let (edit, opened) = stage.update(|it, _, _| (it.edit.is_some(), it.opened_detail().is_some()));
    assert!(!edit && !opened);
    assert!(stage.patches().is_empty());
}

#[gpui::test]
fn on_production_the_name_is_typed_and_nothing_taken_over(cx: &mut TestAppContext) {
    let mut stage = Stage::editing("fake-prod", options(), cx);
    stage.replaces("replicas: 3", "replicas: 5");
    stage.applies();
    stage.until("it asks", |it| it.asks_it().is_some());
    let asks = stage.asks_it().unwrap();
    assert!(asks.is_grave && asks.title.contains("shop/cart"));
    assert_eq!(asks.typed.unwrap(), "cart");
    // Not by Return alone.
    stage.keys("enter");
    assert!(stage.asks_it().is_some());
    assert!(stage.patches().iter().all(|it| it.path.contains("dryRun=All")));
    stage.keys("escape");
    let conflict = "{\"message\": \"Apply failed\", \"details\": {\"causes\": [{\"reason\": \
                    \"FieldManagerConflict\", \"message\": \"conflict with \\\"helm\\\"\", \
                    \"field\": \".spec.replicas\"}]}}";
    stage.fake.takes("PATCH", CART, move |_| Some(Reply::json(409, conflict)));
    stage.applies();
    let why = stage.why();
    assert!(why.contains(".spec.replicas (helm)") && why.contains("production"), "{why}");
    assert!(stage.asks_it().is_none());
    assert!(stage.patches().iter().all(|it| it.path.contains("dryRun=All")));

    let mut stage = Stage::editing("fake-prod", options(), cx);
    stage.replaces("replicas: 3", "replicas: 5");
    stage.applies();
    stage.until("it asks", |it| it.asks_it().is_some());
    stage.types("cart");
    stage.keys("enter");
    stage.until("it is said", |it| it.says().starts_with("Applied"));
    let sent = stage.patches();
    assert_eq!(sent.last().unwrap().path, format!("{CART}?fieldManager=overterm"));
}

#[gpui::test]
fn what_isnt_edited_says_why(cx: &mut TestAppContext) {
    cx.update(overterm_editor::init);
    let mut set = options();
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    set.contexts.insert("fake-dev".into(), read_only);
    let mut stage = Stage::with(set, cx);
    stage.serves("41", 3);
    stage.toggle();
    stage.until("its pods are there", |it| it.names().len() == 2);
    stage.keys("down");
    stage.types("y");
    assert_eq!(stage.says(), overterm_kube::change::READ_ONLY);
    assert!(stage.update(|it, _, _| it.edit.is_none() && it.opened_detail().is_none()));
    assert!(stage.patches().is_empty());
}

#[gpui::test]
fn a_secret_and_a_config_map_have_no_text_to_edit(cx: &mut TestAppContext) {
    let mut stage = Stage::editing("fake-dev", options(), cx);
    stage.update(|it, _, cx| it.stop_editing(cx));
    for (plural, title) in [("configmaps", "ConfigMap"), ("secrets", "Secret")] {
        let path = format!("/api/v1/namespaces/shop/{plural}/settings");
        let kind = overterm_kube_rows::kind::Kind::new("", "v1", plural, true);
        let place = overterm_kube_detail::object::Place::new(kind, title, Some("shop"), "settings");
        stage.update(|it, _, cx| it.edit_these(vec![place], cx));
        assert_eq!(stage.says(), overterm_kube::change::HOLDS_VALUES);
        assert!(stage.update(|it, _, _| it.edit.is_none() && it.begins.is_none()));
        assert_eq!(stage.asked(&path), 0, "{plural}");
    }
    assert!(stage.patches().is_empty());
}

/// The page away, its text goes on beside a terminal: followed, asked about and applied.
#[gpui::test]
fn the_text_stands_beside_a_terminal(cx: &mut TestAppContext) {
    let mut stage = Stage::editing("fake-dev", options(), cx);
    let button = |it: &mut Stage| it.cx.debug_bounds("aside kubernetes-yaml").is_some();
    stage.press("Beside the Terminal");
    stage.until("it stands there", |it| it.cx.debug_bounds("close the text").is_some());
    assert!(button(&mut stage) && stage.cx.debug_bounds("edit it here").is_some());
    stage.toggle();
    assert!(!stage.update(|it, _, _| it.is_shown) && stage.update(|it, _, _| it.is_text_apart()));
    stage.serves("42", 4);
    stage.read_anew();
    stage.until("it follows", |it| it.text().contains("replicas: 4"));
    stage.replaces("replicas: 4", "replicas: 5");
    stage.press("Apply…");
    stage.until("it asks with the page away", |it| it.asks_it().is_some());
    stage.press("say yes");
    stage.until("it is applied", |it| it.patches().len() > 1);

    // Back on the page it is the same text; and what isn't edited any more gives the place up.
    stage.press("text in kubernetes");
    stage.until("it is on the page", |it| it.update(|it, _, _| it.is_shown && !it.is_text_apart()));
    assert!(stage.edits() && stage.cx.debug_bounds("close the text").is_none());
    stage.press("Beside the Terminal");
    stage.until("it stands there again", |it| it.update(|it, _, _| it.is_text_apart()));
    stage.serves("43", 5);
    stage.read_anew();
    stage.until("it is as the server has it", |it| !it.is_changed());
    stage.press("Stop Editing");
    stage.until("the place is given back", |it| !button(it) && !it.edits());
}
