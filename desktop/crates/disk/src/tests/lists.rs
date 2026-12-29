use std::rc::Rc;

use gpui::TestAppContext;
use overterm_disk::checkouts::Grouping;
use overterm_disk::kept;

use super::*;

#[gpui::test]
fn a_repositorys_worktrees_are_listed_with_the_tabs_own(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    assert_eq!(it.names(), ["- shop", "  main", "  fix/prices"], "by what they free");
    let made = it.read(|it| it.known.to_vec());
    let [prices, shop] = &made[..] else { panic!("{made:#?}") };
    assert_eq!((prices.is_main, shop.is_main), (false, true));
    assert_eq!((prices.place(), shop.place()), ("no tab".into(), "“web”".into()));
    assert_eq!(prices.repository, shop.repository);
    let sizes = it.read(|it| {
        let made = it.made().unwrap();
        made.counts.values().map(|it| it.figures.size).collect::<Vec<_>>()
    });
    assert!(sizes.iter().all(|it| *it >= 200_000), "{sizes:?}");
}

#[gpui::test]
fn it_reads_only_while_it_shows_and_only_what_is_in_sight(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    assert_eq!(wanted(&mut it), [it.home.real("code/shop"), it.home.real("code/prices")].into());
    it.press("2");
    assert_eq!(section(&mut it), Section::Tools);
    assert!(wanted(&mut it).is_empty());
    assert!(it.read(|it| it.looks_at()) == (true, false, true));
    it.press("1");
    it.press("[");
    assert_eq!(wanted(&mut it), [it.home.real("code/shop")].into());
    it.page.update(it.cx, |it, cx| it.set_shown(false, cx));
    it.cx.run_until_parked();
    assert!(wanted(&mut it).is_empty());
    assert!(it.read(|it| it.looks_at()) == (false, false, false));
    assert!(it.read(|it| it.shown.is_none()));
}

#[gpui::test]
fn off_in_the_settings_it_reads_nothing_and_says_so(cx: &mut TestAppContext) {
    let home = Home::new();
    let tabs = Tabs { all: vec![home.tab("web", "code/shop", "main")], is_waiting: false };
    let off = Rc::new(|_: &gpui::App| Wishes { is_on: false, ..Wishes::default() });
    let mut it = open_with(home, tabs, None, off, cx);
    assert!(wanted(&mut it).is_empty());
    assert!(it.read(|it| it.looks_at()) == (false, false, false));
    assert!(it.read(|it| it.made().is_none()));
}

#[gpui::test]
fn the_ladder_goes_from_the_computer_to_the_checkout_to_the_tab(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    let shop = it.home.real("code/shop");
    it.press("]");
    assert!(it.said().unwrap().starts_with("Already the whole"));
    it.press("[");
    assert_eq!(scope(&mut it), Scope::Checkout(shop.clone()));
    it.until(|it| it.names() == ["  main"]);
    it.press("G");
    assert_eq!(it.said().as_deref(), Some("One checkout alone has no groups: ] goes wider"));
    it.press("[");
    assert_eq!(scope(&mut it), Scope::Tab);
    it.press("[");
    assert!(it.said().unwrap().starts_with("Already at the tab"));

    // The tab in front is another: the rung follows it.
    let tabs = Tabs {
        all: vec![
            it.home.tab("web", "code/shop", "main"),
            it.home.tab("prices", "code/prices", "fix/prices"),
        ],
        is_waiting: false,
    };
    it.tell(tabs.clone(), Some("code/prices"));
    it.until(|it| it.names() == ["  fix/prices"]);
    // And one that is in none has none.
    it.tell(tabs, None);
    it.until(|it| it.read(|it| it.made().is_some_and(|it| it.rows.is_empty())));
    assert_eq!(it.read(|it| it.scope_title()), "Tab: not in a checkout");
    it.press("]");
    assert_eq!(scope(&mut it), Scope::Computer);
    it.press("[");
    assert!(it.said().unwrap().starts_with("This tab isn’t in a checkout"));
}

#[gpui::test]
fn it_is_filtered_sorted_and_grouped(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    it.press("N");
    it.until(|it| it.names() == ["- shop", "  fix/prices", "  main"]);
    it.press("G");
    assert_eq!(it.read(|it| it.grouping), Grouping::Class);
    it.until(|it| it.names().first().is_some_and(|it| it == "- Build output"));
    it.press("G");
    it.press("G");
    it.until(|it| it.names() == ["  fix/prices", "  main"]);
    it.page.update(it.cx, |it, cx| it.set_filter("name:prices", cx));
    it.until(|it| it.names() == ["  fix/prices"]);
    it.page.update(it.cx, |it, cx| it.set_filter("class:dependencies", cx));
    it.until(|it| it.names() == ["  main"]);
    // The other section's filter is its own.
    it.press("2");
    assert_eq!(it.read(|it| it.part().filter.clone()), "");
    it.press("U");
    assert_eq!(it.said().as_deref(), Some("U sorts Checkouts (1): here S and N sort"));
}

#[gpui::test]
fn a_group_is_folded_and_a_checkout_looked_at_alone(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    it.choose("- shop");
    it.press("enter");
    it.until(|it| it.names() == ["+ shop"]);
    it.press("right");
    it.until(|it| it.names().len() == 3);
    it.choose("fix/prices");
    it.press("g");
    assert_eq!(it.said().as_deref(), Some("No tab is in “fix/prices”"));
    let prices = it.home.real("code/prices");
    it.page.update(it.cx, |it, cx| it.set_scope(Scope::Checkout(prices), cx));
    it.until(|it| it.names() == ["  fix/prices"]);
}

#[gpui::test]
fn what_was_read_is_there_the_next_time_with_its_age(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    let folder = it.read(|it| it.reads.kept.clone());
    it.page.update(it.cx, |it, cx| it.set_shown(false, cx));
    it.until(|_| kept::load(&folder, jiff::Timestamp::now()).len() == 2);
    let kept = kept::load(&folder, jiff::Timestamp::now());
    assert!(kept.iter().all(|it| it.figures.kept.is_some()));
}

#[gpui::test]
fn tools_say_what_their_caches_take(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.press("2");
    it.until(|it| it.read(|it| it.made().is_some() && !it.reads.meter.is_measuring()));
    it.home.write(".npm/_cacache/content/one", &[3; 400_000]);
    it.press("r");
    if cfg!(target_os = "macos") {
        it.until(|it| it.names().iter().any(|it| it.contains("npm")));
        it.until(|it| it.read(|it| it.reads.meter.list().could_go().is_some()));
    }
    assert!(it.said().is_none(), "{:?}", it.said());
}

/// What is done with, by the repository itself; and the agent that works in a tab of it.
#[gpui::test]
fn a_merged_worktree_and_its_agent_are_said(cx: &mut TestAppContext) {
    let home = Home::new();
    let (shop, server) = (home.path("code/shop"), home.path("code/server.git"));
    let server = server.to_str().unwrap();
    home.git(&shop, &["init", "--quiet", "--bare", "--initial-branch=main", server]);
    home.git(&shop, &["remote", "add", "origin", server]);
    // Without a commit of its own it is in the main one, and that alone says nothing.
    home.git(&shop, &["worktree", "add", "--quiet", "-b", "new", "../new"]);
    home.git(&shop, &["push", "--quiet", "--set-upstream", "origin", "fix/prices"]);
    let agent = OfTab { agent: Some("Codex"), ..home.tab("web", "code/shop", "main") };
    let tabs = Tabs { all: vec![agent], is_waiting: false };
    let mut it = open_with(home, tabs, Some("code/shop"), wishes(), cx);
    it.until(|it| it.names().len() == 4);
    let known = it.read(|it| it.known.clone());
    let of = |branch: &str| known.iter().find(|it| it.branch.as_deref() == Some(branch)).unwrap();
    assert_eq!(of("fix/prices").place(), "no tab · merged");
    assert_eq!((of("new").place(), &of("new").merged), ("no tab".to_owned(), &None));
    assert_eq!(of("main").place(), "“web” · agent: Codex");
    it.page.update(it.cx, |it, cx| it.set_filter("is:merged", cx));
    it.until(|it| it.names().len() == 2);
    assert_eq!(it.names()[1], "  fix/prices");
}
