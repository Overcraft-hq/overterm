//! The checkouts that tabs are in, told by a host that waits for its cue.

use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use overterm_layout::TabId;

use super::support::Stage;
use crate::Checkout;
use crate::strip::Card;

/// A folder as this system writes one.
fn at(path: &str) -> PathBuf {
    Path::new(if cfg!(windows) { "C:/work" } else { "/work" }).join(path)
}

impl Stage {
    fn goes_to(&mut self, tab: TabId, path: &str) {
        let root = if cfg!(windows) { "/C:/work" } else { "/work" };
        self.feed(tab, &format!("\x1b]7;file://localhost{root}/{path}\x07"));
    }

    /// The folders asked about since the last time.
    fn asked(&mut self) -> Vec<PathBuf> {
        let asked = self.host.asked.borrow();
        let since = asked.iter().filter(|it| !it.1.is_closed());
        since.map(|it| it.0.clone()).collect()
    }

    fn knows(&mut self, tab: TabId) -> bool {
        self.read(|it, _| it.knows_checkout(it.tabs.get(tab).unwrap()))
    }

    fn is_in(&mut self, tab: TabId) -> Option<(PathBuf, Option<String>)> {
        self.read(|it, _| {
            let checkout = it.checkout(it.tabs.get(tab).unwrap())?;
            Some((checkout.top.clone(), checkout.branch.clone()))
        })
    }

    /// Whoever listens now is told.
    fn hears(&mut self, top: &str, branch: Option<&str>) {
        let branch = branch.map(Into::into);
        let checkout = Checkout { top: at(top), branch, repository: Some("shop".into()) };
        let last = self.host.asked.borrow().last().unwrap().1.clone();
        last.unbounded_send(Some(checkout)).unwrap();
        self.cx.run_until_parked();
    }

    fn selects(&mut self, tab: TabId) {
        let name = self.name_of(tab);
        self.click(name);
    }

    /// The branch a tab says.
    fn says(&mut self, tab: TabId) -> String {
        self.read(|it, cx| Card::of(it.tabs.get(tab).unwrap(), it, cx).branch().to_owned())
    }
}

#[gpui::test]
fn every_tabs_checkout_is_known_and_only_the_one_in_front_says_its_branch(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    stage.goes_to(ids[0], "shop");
    assert_eq!(stage.asked(), [at("shop")]);
    assert!(!stage.knows(ids[0]), "it isn't known yet, which isn't none");
    stage.hears("shop", Some("feature/tabs"));
    stage.goes_to(ids[1], "site/src");
    assert_eq!(stage.asked(), [at("shop"), at("site/src")]);
    assert_eq!(stage.says(ids[1]), "");
    stage.hears("site", Some("main"));
    assert_eq!(stage.says(ids[1]), "main");
    assert_eq!(stage.is_in(ids[0]), Some((at("shop"), Some("feature/tabs".into()))));
    assert_eq!(stage.says(ids[0]), "", "it is in the back");

    // From tab to tab nothing is asked again.
    let before = stage.host.asked.borrow().len();
    stage.selects(ids[0]);
    assert_eq!((stage.says(ids[0]).as_str(), stage.says(ids[1]).as_str()), ("feature/tabs", ""));
    stage.hears("site", Some("fix/cart"));
    stage.selects(ids[1]);
    assert_eq!(stage.says(ids[1]), "fix/cart");
    stage.hears("site", None);
    assert_eq!(stage.says(ids[1]), "");
    assert_eq!(stage.is_in(ids[1]), Some((at("site"), None)));
    assert_eq!(stage.host.asked.borrow().len(), before);
}

#[gpui::test]
fn a_folder_that_two_tabs_are_in_is_asked_about_once(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    stage.goes_to(ids[0], "shop");
    stage.hears("shop", Some("main"));
    stage.goes_to(ids[1], "shop");
    assert_eq!(stage.asked(), [at("shop")]);
    assert_eq!(stage.is_in(ids[1]), stage.is_in(ids[0]));
    // It is let go of with the last of them.
    stage.goes_to(ids[0], "site");
    assert_eq!(stage.asked(), [at("shop"), at("site")]);
    stage.goes_to(ids[1], "site");
    assert_eq!(stage.asked(), [at("site")]);
}

#[gpui::test]
fn in_no_checkout_is_known_too(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    assert!(!stage.knows(tab), "its shell hasn't said where it is");
    stage.goes_to(tab, "plain");
    assert!(!stage.knows(tab));
    let last = stage.host.asked.borrow().last().unwrap().1.clone();
    last.unbounded_send(None).unwrap();
    stage.cx.run_until_parked();
    assert!(stage.knows(tab));
    assert_eq!(stage.is_in(tab), None);
}

#[gpui::test]
fn in_another_folder_it_never_says_the_last_ones_branch(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    stage.goes_to(tab, "site");
    stage.hears("site", Some("main"));
    // Not gone and back again at every step inside of it.
    stage.goes_to(tab, "site/src");
    assert_eq!(stage.asked(), [at("site/src")]);
    assert_eq!(stage.says(tab), "main");
    stage.goes_to(tab, "site-two");
    assert_eq!(stage.says(tab), "");
    stage.hears("site-two", Some("next"));
    assert_eq!(stage.says(tab), "next");
    // A pinned tab is an icon in the strip, and in a checkout all the same.
    stage.update(|it, window, cx| {
        it.tabs.set_pinned(tab, true);
        it.settle(window, cx);
    });
    assert_eq!(stage.asked(), [at("site-two")]);
}

#[gpui::test]
fn where_nobody_tells_any_more_a_command_may_have_changed_it(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let runs = |stage: &mut Stage, line: &str| {
        stage.feed(tab, &format!("\x1b]133;C;cmdline_url={line}\x07\x1b]133;D;0\x07"));
    };
    stage.goes_to(tab, "new");
    stage.hears("new", Some("main"));
    let count = |stage: &Stage| stage.host.asked.borrow().len();
    let before = count(&stage);
    runs(&mut stage, "ls");
    assert_eq!(count(&stage), before, "it is followed already");
    // In no checkout: nothing more is told of it.
    let last = stage.host.asked.borrow().last().unwrap().1.clone();
    last.unbounded_send(None).unwrap();
    drop(last);
    stage.host.asked.borrow_mut().clear();
    stage.cx.run_until_parked();
    assert_eq!(stage.says(tab), "");
    runs(&mut stage, "git%20init");
    assert_eq!(stage.asked(), [at("new")]);
    stage.hears("new", Some("trunk"));
    assert_eq!(stage.says(tab), "trunk");
}
