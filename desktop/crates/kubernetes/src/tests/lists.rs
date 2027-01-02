//! What a person keeps in lists: filters with a name, and the findings they accepted.

use overterm_kube_rows::saved::Saved;

use super::*;
use crate::remembered::{self, FILTERS};

fn filter(stage: &mut Stage) -> (String, String) {
    stage.update(|it, _, cx| (it.kind.clone(), it.filters.read(cx).text().to_owned()))
}

#[gpui::test]
fn a_filter_is_kept_and_used_again(cx: &mut TestAppContext) {
    let platform = platform();
    let start = |cx: &mut TestAppContext| {
        let mut stage = Stage::of(&platform, None, options(), cx);
        stage.toggle();
        stage.until("its pods are there", |it| !it.names().is_empty());
        stage
    };
    let mut stage = start(cx);
    stage.update(|it, window, cx| it.ask_filters_name(window, cx));
    assert_eq!(stage.says(), "There is no filter to keep.");
    stage.update(|it, window, cx| {
        it.set_filter("cart", cx);
        it.ask_filters_name(window, cx);
    });
    stage.keys("enter");
    let is_asked =
        |it: &mut Stage| it.update(|it, _, _| matches!(it.over, Some(Over::Asks { .. })));
    assert!(is_asked(&mut stage), "it needs a name");
    stage.types("Carts");
    stage.keys("enter");
    assert!(!is_asked(&mut stage));
    let kept = || remembered::list::<Saved>(&platform, FILTERS).unwrap();
    stage.until("it is written", |_| kept().len() == 1);

    // The next start has it, in the menu and in the list of everything.
    let mut stage = start(cx);
    stage.update(|it, _, cx| {
        it.show_kind("services", cx);
        it.show_namespaces(Scope::all(), cx);
    });
    let rows = stage.update(|it, _, cx| it.filters_at_hand(cx));
    assert_eq!(&*rows[0].title, "Kubernetes Filter: Carts");
    stage.cx.update(|window, cx| rows[0].run(window, cx));
    stage.until("it holds", |it| filter(it) == ("pods".into(), "cart".into()));
    stage.until("its list", |it| it.names() == ["cart-7f9"]);
    assert_eq!(
        stage.update(|it, _, _| it.looks.as_ref().unwrap().scope.clone()),
        Scope::of(["shop"])
    );
    let id = kept()[0].id.clone();
    stage.clusters.update(&mut stage.cx, |it, cx| it.forget_filter(&id, cx));
    stage.until("it is gone", |_| kept().is_empty());
}

/// What couldn't be read is somebody's: it is laid aside, never written over.
#[gpui::test]
fn a_list_that_cant_be_read_is_laid_aside(cx: &mut TestAppContext) {
    let platform = platform();
    let folder = platform.folders().make(Folder::Support).unwrap().join("Kubernetes");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(FILTERS), "[{\"mine\"").unwrap();
    let mut stage = Stage::of(&platform, None, options(), cx);
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    let why = |it: &mut Stage| it.clusters.read_with(&it.cx, |it, _| it.filters.unkept.clone());
    assert!(why(&mut stage).unwrap().contains("couldn't be read"));
    stage.update(|it, _, cx| assert!(it.save_filter("Mine", "app", cx)));
    let kept = || remembered::list::<Saved>(&platform, FILTERS).is_ok_and(|it| it.len() == 1);
    stage.until("it is written", |_| kept());
    let there = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(|it| it.ok()?.file_name().into_string().ok());
    assert!(there.filter(|it| it.starts_with("filters")).count() == 2);
    assert_eq!(why(&mut stage), None);
}
