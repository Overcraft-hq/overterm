//! The branch the tab in front says, told by a host that waits for its cue.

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

    /// Whoever listens now is told.
    fn hears(&mut self, top: &str, branch: Option<&str>) {
        let checkout = Checkout { top: at(top), branch: branch.map(Into::into) };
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
fn only_the_tab_in_front_says_its_branch(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    // Not that of a tab in the back.
    stage.goes_to(ids[0], "shop");
    assert_eq!(stage.asked(), Vec::<PathBuf>::new());
    stage.goes_to(ids[1], "site/src");
    assert_eq!(stage.asked(), [at("site/src")]);
    assert_eq!(stage.says(ids[1]), "");
    stage.hears("site", Some("main"));
    assert_eq!(stage.says(ids[1]), "main");
    stage.hears("site", Some("fix/cart"));
    assert_eq!(stage.says(ids[1]), "fix/cart");

    stage.selects(ids[0]);
    assert_eq!(stage.asked(), [at("shop")]);
    assert_eq!(stage.says(ids[1]), "");
    assert_eq!(stage.says(ids[0]), "");
    // Back again it says what it did, until it is told anew.
    stage.selects(ids[1]);
    assert_eq!(stage.asked(), [at("site/src")]);
    assert_eq!(stage.says(ids[1]), "fix/cart");
    stage.hears("site", None);
    assert_eq!(stage.says(ids[1]), "");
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
    // A pinned tab is an icon.
    stage.update(|it, window, cx| {
        it.tabs.set_pinned(tab, true);
        it.settle(window, cx);
    });
    assert_eq!(stage.asked(), Vec::<PathBuf>::new());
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
