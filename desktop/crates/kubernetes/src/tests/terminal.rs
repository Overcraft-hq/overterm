//! Into a pod: what is asked before, and the words that the terminal gets.

use gpui::{AppContext as _, TestAppContext};
use overterm_kube_fake::Reply;
use overterm_kube_gitops::binding::Binding;
use overterm_layout::SavedPin;
use overterm_window::{Confirmation, WordIs};
use serde_json::{Value, json};

use super::changing::allows;
use super::*;

const TILL: &str = "/api/v1/namespaces/payments/pods/till-0";
const CART: &str = "/api/v1/namespaces/shop/pods/cart-7f9";

fn pod(name: &str, containers: &[&str]) -> Value {
    let containers: Vec<_> = containers.iter().map(|it| json!({"name": it})).collect();
    json!({
        "metadata": {"name": name, "uid": "u-1", "annotations": {
            "kubectl.kubernetes.io/default-container": "web",
        }},
        "spec": {"containers": containers, "initContainers": [{"name": "migrate"}]},
    })
}

fn went(context: &str) -> SavedPin {
    SavedPin { context: context.into(), ..SavedPin::default() }
}

impl Stage {
    /// On the first pod of `context`, which has those containers.
    fn on_pod(
        context: &str,
        options: Options,
        containers: &[&str],
        cx: &mut TestAppContext,
    ) -> Self {
        let mut stage = Self::with(options, cx);
        allows(&stage.fake, true);
        for (path, name) in [(CART, "cart-7f9"), (TILL, "till-0")] {
            let pod = pod(name, containers).to_string();
            stage.fake.says(path, Some(Reply::json(200, pod)));
        }
        stage.toggle();
        stage.until("its pods are there", |it| !it.names().is_empty());
        let (name, first) =
            (context.to_owned(), ["till-0", "cart-7f9"][usize::from(context == "fake-dev")]);
        stage.update(|it, _, cx| it.pick_context(&name, cx));
        stage.until("its pods", |it| it.names().first().is_some_and(|it| it == first));
        stage.keys("down");
        stage
    }

    pub fn question_of(&mut self) -> Option<Confirmation> {
        let window = self.window;
        window.read_with(&self.cx, |it, cx| it.confirmation(cx).cloned()).unwrap()
    }

    fn settles(&mut self) {
        self.until("it is looked at", |it| it.update(|it, _, _| it.changing.is_none()));
        self.cx.run_until_parked();
    }

    /// What the terminal that opened last runs: the context, and the words.
    fn enters(&mut self, many: usize) -> (String, String) {
        self.until("a terminal opens", |it| it.host.typed.borrow().len() == many);
        let typed = self.host.typed.borrow().last().unwrap().clone();
        let Typed::Kubeconfig { value, pin, kubectl, .. } = typed else { panic!("{typed:?}") };
        let context = pin.context;
        let first = std::env::split_paths(&value).next().unwrap();
        let first = std::fs::read_to_string(first).unwrap();
        assert!(first.contains(&context) && !first.contains("ghp_fake"), "{first}");
        (context, kubectl.unwrap().join(" "))
    }
}

#[gpui::test]
fn a_shell_goes_where_the_page_looks(cx: &mut TestAppContext) {
    let mut stage = Stage::on_pod("fake-dev", options(), &["web"], cx);
    stage.types("e");
    let (context, line) = stage.enters(1);
    assert_eq!(context, "fake-dev");
    let wanted = "exec -it cart-7f9 -c web --context fake-dev -n shop -- sh -c command -v bash";
    assert!(line.starts_with(wanted), "{line}");
    assert!(stage.question_of().is_none(), "it isn't production");
    stage.types("A");
    assert_eq!(stage.enters(2).1, "attach -it cart-7f9 -c web --context fake-dev -n shop");
    stage.types("t");
    stage.settles();
    let (_, line) = {
        // The container that ran first has a log too.
        stage.keys("enter");
        stage.enters(3)
    };
    assert_eq!(line, "logs -f --tail=200 cart-7f9 -c web --context fake-dev -n shop");
    // The review and nothing else is no GET.
    let sent = stage.fake.requests();
    assert!(sent.iter().all(|it| it.method == "GET" || it.path.ends_with("accessreviews")));
    let body = String::from_utf8(sent.iter().find(|it| it.method == "POST").unwrap().body.clone());
    let body = body.unwrap();
    assert!(body.contains("\"create\"") && body.contains("\"exec\""), "{body}");
}

#[gpui::test]
fn it_opens_in_the_checkout_that_is_bound_to_its_context(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let home = stage.clusters.read_with(&stage.cx, |it, _| {
        it.platform().folders().path(Folder::Home).canonicalize().unwrap()
    });
    let folder = |name: &str| {
        let folder = home.join(name);
        std::fs::create_dir_all(folder.join("deep")).unwrap();
        folder
    };
    let binds = |stage: &mut Stage, checkout: &Path, context: &str| {
        let binding = Binding {
            checkout: checkout.to_str().unwrap().into(),
            context: context.into(),
            namespace: "shop".into(),
            ..Binding::default()
        };
        stage.clusters.update(&mut stage.cx, |it, cx| it.bind(binding, cx));
    };
    let mut many = 0;
    let mut opens = |stage: &mut Stage| {
        many += 1;
        let window = stage.window;
        let page = stage.page();
        let ask = |_: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            window.defer(cx, move |window, cx| {
                page.update(cx, |it, cx| it.ask_for_terminal("fake-dev", window, cx));
            });
        };
        window.update(&mut stage.cx, ask).unwrap();
        stage.until("it is opened", |it| it.host.typed.borrow().len() == many);
        let typed = stage.host.typed.borrow().last().unwrap().clone();
        let Typed::Kubeconfig { folder, .. } = typed else { panic!("{typed:?}") };
        folder
    };
    let (other, first, second) = (folder("a-other"), folder("b-first"), folder("c-second"));
    binds(&mut stage, &other, "kind-shop");
    assert_eq!(opens(&mut stage), None, "home, where none is bound to it");
    binds(&mut stage, &home.join("a-gone"), "fake-dev");
    binds(&mut stage, &first, "fake-dev");
    binds(&mut stage, &second, "fake-dev");
    assert_eq!(opens(&mut stage), Some(first), "the first that is there");
    let deep = second.join("deep");
    let front = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        it.open_terminal(Some(deep), overterm_layout::Opening::Here, None, window, cx);
    };
    stage.window.update(&mut stage.cx, front).unwrap();
    assert_eq!(opens(&mut stage), Some(second), "that of the tab in front");
    // What the person set for the context is before all of them.
    let set = ContextSettings {
        terminal_directory: Some(other.to_str().unwrap().into()),
        ..Default::default()
    };
    let with = Options { contexts: [("fake-dev".to_owned(), set)].into(), ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(with, cx));
    assert_eq!(opens(&mut stage), Some(other));
}

#[gpui::test]
fn of_several_containers_one_is_picked(cx: &mut TestAppContext) {
    let mut stage = Stage::on_pod("fake-dev", options(), &["proxy", "web"], cx);
    stage.types("e");
    stage.settles();
    let titles = |stage: &mut Stage| {
        stage.update(|it, _, _| match &it.over {
            Some(Over::Picker { picker, .. }) => {
                picker.results().into_iter().map(|it| it.title).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        })
    };
    assert_eq!(titles(&mut stage), ["web", "proxy"], "kubectl's own first, and none that is over");
    stage.keys("escape");
    assert!(stage.host.typed.borrow().is_empty());
    stage.types("e");
    stage.settles();
    stage.types("pro");
    stage.keys("enter");
    assert!(stage.enters(1).1.contains("-c proxy "));
}

#[gpui::test]
fn production_is_asked_about_once_a_pod(cx: &mut TestAppContext) {
    let mut stage = Stage::on_pod("fake-prod", options(), &["web"], cx);
    stage.types("e");
    stage.until("it asks", |it| it.question_of().is_some());
    let asks = stage.question_of().unwrap();
    assert!(asks.is_grave && asks.title == "Open a shell in a production pod?");
    assert_eq!(asks.scope.unwrap(), "PRODUCTION · fake-prod · namespace payments");
    assert!(asks.lines[0].contains("pod payments/till-0, container web"), "{:?}", asks.lines);
    stage.keys("escape");
    assert_eq!(stage.says(), "Nothing was opened.");
    assert!(stage.host.typed.borrow().is_empty());
    stage.types("e");
    stage.until("it asks again", |it| it.question_of().is_some());
    stage.keys("enter");
    assert!(stage.enters(1).1.contains("--context fake-prod -n payments"));
    // Once said, it holds for this pod; to attach is another thing.
    stage.types("e");
    stage.enters(2);
    assert!(stage.question_of().is_none());
    stage.types("A");
    stage.until("it asks", |it| it.question_of().is_some());
}

#[gpui::test]
fn on_production_a_log_is_asked_about_once_a_context(cx: &mut TestAppContext) {
    let mut stage = Stage::on_pod("fake-prod", options(), &["web"], cx);
    stage.fake.list(PODS, |it| it.put("payments", "till-1", "Running"));
    stage.fake.says(
        "/api/v1/namespaces/payments/pods/till-1",
        Some(Reply::json(200, pod("till-1", &["web"]).to_string())),
    );
    stage.until("another pod", |it| it.names().len() == 2);
    stage.types("t");
    stage.settles();
    stage.keys("enter");
    stage.until("it asks", |it| it.question_of().is_some());
    let asks = stage.question_of().unwrap();
    assert_eq!(asks.title, "Follow a production pod's log in a tab?");
    assert!(asks.lines[0].contains("the tab is a plain shell there"), "{:?}", asks.lines);
    assert!(asks.lines[1].contains("goes to production"), "{:?}", asks.lines);
    stage.keys("enter");
    assert!(stage.enters(1).1.starts_with("logs -f --tail=200 till-0"));
    stage.keys("down");
    stage.types("t");
    stage.settles();
    stage.keys("enter");
    assert!(stage.enters(2).1.starts_with("logs -f --tail=200 till-1"));
    assert!(stage.question_of().is_none());
    // A shell is another thing.
    stage.types("e");
    stage.until("it asks", |it| it.question_of().is_some());
}

#[gpui::test]
fn a_mark_that_cant_be_read_is_asked_about(cx: &mut TestAppContext) {
    let unclear = ContextSettings { is_class_unclear: true, ..Default::default() };
    let options = Options { contexts: [("fake-dev".to_owned(), unclear)].into(), ..options() };
    let mut stage = Stage::on_pod("fake-dev", options, &["web"], cx);
    stage.types("e");
    stage.until("it asks", |it| it.question_of().is_some());
    assert!(stage.question_of().unwrap().note.is_some());
}

#[gpui::test]
fn where_there_are_no_shells_nothing_is_asked(cx: &mut TestAppContext) {
    let off = ContextSettings { shells: Some(false), ..Default::default() };
    let of = |it: ContextSettings| Options {
        contexts: [("fake-dev".to_owned(), it)].into(),
        ..options()
    };
    let mut stage = Stage::on_pod("fake-dev", of(off), &["web"], cx);
    for key in ["e", "A"] {
        stage.types(key);
        assert_eq!(stage.says(), overterm_kube::inside::NO_SHELLS);
    }
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
    // A log is none.
    stage.types("t");
    stage.settles();
    stage.keys("enter");
    stage.enters(1);
    // It changes no object: a read-only context has it.
    let read_only = ContextSettings { writable: Some(false), ..Default::default() };
    let mut stage = Stage::on_pod("fake-dev", of(read_only), &["web"], cx);
    stage.types("e");
    stage.enters(1);
    // And who may not is told so.
    let mut stage = Stage::on_pod("fake-dev", options(), &["web"], cx);
    allows(&stage.fake, false);
    stage.types("e");
    stage.settles();
    let why = "you may not create pods/exec in shop: ask acme";
    assert!(stage.says().ends_with(why), "{}", stage.says());
    assert!(stage.host.typed.borrow().is_empty());
}

#[gpui::test]
fn only_a_pod_is_entered(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.update(|it, _, cx| it.show_kind("deployments.apps", cx));
    stage.until("it is there", |it| it.names() == ["cart"]);
    stage.keys("down");
    stage.types("e");
    assert!(stage.says().starts_with("Only a pod has a terminal"));
}

#[gpui::test]
fn a_terminals_bar_says_where_it_goes(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let terminal = stage.cx.new(|_| ());
    let id = terminal.entity_id();
    let word = |stage: &mut Stage| stage.clusters.read_with(&stage.cx, |it, _| it.word_of(id));
    assert!(word(&mut stage).is_none());
    stage.clusters.update(&mut stage.cx, |it, cx| it.pins(&terminal, went("fake-prod"), cx));
    let said = word(&mut stage).unwrap();
    assert_eq!((&*said.word, said.is), ("fake-prod · PRODUCTION", WordIs::Warns));
    // By the marks as they are now.
    let none = Options { contexts: Default::default(), ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(none, cx));
    stage.until("it is no more", |it| word(it).unwrap().is == WordIs::Quiet);
    assert_eq!(word(&mut stage).unwrap().word, "fake-prod");
    stage.cx.update(|_, _| drop(terminal));
    stage.cx.run_until_parked();
    assert!(word(&mut stage).is_none(), "it is closed");
}
