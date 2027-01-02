//! The switcher, over any tab.

use overterm_kube_rows::export::Format;
use overterm_window::About;

use super::*;
use crate::panel::Typed;
use crate::switcher::Switcher;

fn run(stage: &mut Stage, command: &str) {
    let about: &About = &KUBERNETES;
    let command = about.commands.iter().find(|it| it.id == command).unwrap().id;
    let page = stage.page();
    stage.cx.update(|window, cx| Kubernetes(page).run(command, window, cx));
    stage.cx.run_until_parked();
}

fn switcher(stage: &mut Stage) -> Option<Entity<Switcher>> {
    let laid = stage.window.read_with(&stage.cx, |it, _| it.laid_over().cloned()).unwrap();
    laid.and_then(|it| it.downcast().ok())
}

fn lines(stage: &mut Stage) -> Vec<String> {
    let switcher = switcher(stage);
    switcher.map(|it| it.read_with(&stage.cx, |it, _| it.lines())).unwrap_or_default()
}

fn has(stage: &mut Stage, start: &str) -> bool {
    lines(stage).iter().any(|it| it.trim_start_matches("> ").starts_with(start))
}

fn is_shown(stage: &mut Stage) -> bool {
    stage.update(|it, _, _| it.is_shown)
}

#[gpui::test]
fn it_goes_to_a_row_of_a_page_that_isnt_there(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    run(&mut stage, "kubernetes.switch");
    stage.until("a pod, a namespace and a kind", |it| {
        has(it, "desk-2b1 — Pod · CrashLoopBackOff · shop · fake-dev")
            && has(it, "payments — Namespace in fake-dev")
            && has(it, "Go to Deployments — Kind · Workloads · :deploy")
    });
    assert!(!is_shown(&mut stage) && has(&mut stage, "fake-prod — Context · Production"));
    stage.types("desk");
    assert!(lines(&mut stage)[0].starts_with("> desk-2b1"));
    stage.keys("enter");
    stage.until("it is chosen on the page", |it| {
        is_shown(it) && it.update(|it, _, _| overterm_resource_list::chosen_names(it).len() == 1)
    });
    assert!(switcher(&mut stage).is_none());
    // The namespaces were the switcher's.
    stage.until("the pods alone are followed", |it| it.fake.watches() == 2);
    assert_eq!(stage.asked("/pods?limit"), 1, "the page goes on with what was read");
}

#[gpui::test]
fn it_asks_for_nothing_once_it_is_gone(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    run(&mut stage, "kubernetes.switch");
    stage.until("a pod", |it| has(it, "desk-2b1"));
    stage.until("all is followed", |it| it.fake.watches() == 3);
    stage.keys("escape");
    assert!(switcher(&mut stage).is_none());
    stage.until("nothing is open", |it| it.fake.watches() == 0);
    let asked = stage.all_asked().len();
    stage.cx.executor().advance_clock(Duration::from_secs(300));
    stage.cx.run_until_parked();
    assert_eq!(stage.all_asked().len(), asked);
    assert!(!is_shown(&mut stage));
    // Its key again puts it away as well.
    run(&mut stage, "kubernetes.switch");
    assert!(switcher(&mut stage).is_some());
    run(&mut stage, "kubernetes.switch");
    assert!(switcher(&mut stage).is_none());
}

#[gpui::test]
fn it_goes_to_another_context_namespace_and_kind(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let goes = |stage: &mut Stage, to: &str| {
        run(stage, "kubernetes.switch");
        stage.until("it is offered", |it| has(it, to));
        stage.types(to);
        stage.keys("enter");
    };
    goes(&mut stage, "payments");
    stage.until("its pods", |it| it.names() == ["till-0"]);
    goes(&mut stage, "All namespaces");
    stage.until("all pods", |it| it.names().len() == 3);
    goes(&mut stage, "Go to Deployments");
    stage.until("the kind", |it| it.names() == ["cart"]);
    goes(&mut stage, "fake-prod");
    stage.until("the context", |it| {
        it.update(|it, _, _| it.looks.as_ref().unwrap().context.name == "fake-prod")
    });
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn a_terminal_goes_to_a_context_by_a_file_with_no_credential(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    run(&mut stage, "kubernetes.terminal");
    stage.until("the contexts", |it| has(it, "Terminal in kind-shop"));
    assert!(lines(&mut stage).iter().all(|it| it.contains("Terminal in ")));
    stage.types("kind");
    stage.keys("enter");
    stage.until("it is opened", |it| it.host.typed.borrow().len() == 1);
    let typed = stage.host.typed.borrow()[0].clone();
    let Typed::Kubeconfig { value, folder: None, does: None, .. } = typed else {
        panic!("{typed:?}")
    };
    let first = std::env::split_paths(&value).next().unwrap();
    let text = std::fs::read_to_string(first).unwrap();
    assert!(text.contains("\"current-context\": \"kind-shop\"") && !text.contains("ghp_fake"));
    assert!(!is_shown(&mut stage));
}

#[gpui::test]
fn the_page_opens_one_in_the_context_it_looks_at(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.press("terminal here");
    stage.until("it is opened", |it| it.host.typed.borrow().len() == 1);
    let typed = stage.host.typed.borrow()[0].clone();
    let Typed::Kubeconfig { value, .. } = typed else { panic!("{typed:?}") };
    let text = std::fs::read_to_string(std::env::split_paths(&value).next().unwrap()).unwrap();
    assert!(text.contains("\"current-context\": \"fake-dev\""));
}

#[gpui::test]
fn production_is_asked_about_before_a_terminal_opens(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let asks = |stage: &mut Stage| {
        run(stage, "kubernetes.terminal");
        stage.until("the contexts", |it| has(it, "Terminal in fake-prod"));
        stage.types("prod");
        stage.keys("enter");
        stage.until("it asks", |it| {
            let window = it.window;
            window.read_with(&it.cx, |it, cx| it.confirmation(cx).is_some()).unwrap()
        });
        let window = stage.window;
        window.read_with(&stage.cx, |it, cx| it.confirmation(cx).unwrap().clone()).unwrap()
    };
    let question = asks(&mut stage);
    assert_eq!(question.title, "Open a terminal pinned to production?");
    assert!(
        question.is_grave && question.lines[0].contains("goes to fake-prod, namespace payments")
    );
    stage.keys("escape");
    stage.cx.executor().advance_clock(Duration::from_secs(5));
    stage.cx.run_until_parked();
    assert!(stage.host.typed.borrow().is_empty());
    asks(&mut stage);
    stage.keys("enter");
    stage.until("it is opened", |it| it.host.typed.borrow().len() == 1);
}

#[gpui::test]
fn a_list_is_exported_only_where_one_is(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    run(&mut stage, "kubernetes.exportCSV");
    assert!(is_shown(&mut stage));
    assert_eq!(stage.says(), "There is nothing to export yet.");
}

#[gpui::test]
fn rows_are_copied_as_a_table(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.until("its pods are there", |it| !it.names().is_empty());
    let copied = |stage: &mut Stage, format| {
        stage.update(|it, _, cx| {
            let id = it.row(0, |row, _| row.id().to_owned()).unwrap();
            (id.as_ref().name.to_owned(), it.rows_as(format, &[id], cx).unwrap())
        })
    };
    for (format, between) in [(Format::Tabs, '\t'), (Format::Commas, ',')] {
        let (name, text) = copied(&mut stage, format);
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 2, "the titles and the one: {text}");
        assert!(lines[1].split(between).any(|it| it == name), "{text}");
    }
}

/// `⌘K` has what the row's menu has, of what is selected and only while the page shows.
#[gpui::test]
fn the_selected_rows_verbs_are_at_hand(cx: &mut TestAppContext) {
    let mut stage = Stage::on_pods("fake-dev", 2, cx);
    let verbs = |stage: &mut Stage| stage.update(|it, _, cx| it.verbs_at_hand(cx));
    let all = verbs(&mut stage);
    let delete = all.iter().find(|it| &*it.title == "Delete…").expect("it is there");
    assert_eq!(delete.detail.as_ref().unwrap(), "3 pods");
    stage.cx.update(|window, cx| delete.run(window, cx));
    stage.until("it asks", |it| it.question_of().is_some());
    stage.update(|it, _, cx| it.set_shown(false, cx));
    assert!(verbs(&mut stage).is_empty());
    let mut stage = Stage::shown(cx);
    stage.until("its pods are there", |it| !it.names().is_empty());
    assert!(verbs(&mut stage).is_empty(), "nothing is selected");
}

#[gpui::test]
fn its_places_are_in_the_list_of_everything_while_it_shows(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.until("its pods", |it| it.names().len() == 2);
    let places = |stage: &mut Stage| stage.update(|it, _, cx| it.places_at_hand(cx));
    let all = places(&mut stage);
    let of = |name: &str| all.iter().find(|it| &*it.title == name);
    let pod = of("cart-7f9").expect("a row of its list");
    assert!(pod.detail.as_ref().unwrap().contains("shop"));
    assert!(of("fake-prod").unwrap().detail.as_ref().unwrap().contains("production"));
    assert!(!all.iter().any(|it| it.title.starts_with("Terminal in")));
    let kind = of("Go to Deployments").unwrap();
    stage.cx.update(|window, cx| kind.run(window, cx));
    stage.until("the kind", |it| it.names() == ["cart"]);
    stage.cx.update(|window, cx| of("cart-7f9").unwrap().run(window, cx));
    stage.until("the pod is chosen", |it| {
        it.update(|it, _, cx| it.target(cx)).is_ok_and(|it| it[0].name == "cart-7f9")
    });
    stage.toggle();
    assert!(places(&mut stage).is_empty(), "elsewhere they are in the way");
}
