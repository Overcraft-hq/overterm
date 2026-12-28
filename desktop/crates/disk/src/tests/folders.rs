use gpui::TestAppContext;

use super::*;

/// The page over `shop`, in Folders.
fn shop(cx: &mut TestAppContext) -> Stage<'_> {
    let mut it = open(cx);
    it.until_read();
    it.press("3");
    it.until(|it| !it.names().is_empty());
    it
}

#[gpui::test]
fn a_checkout_is_opened_and_gone_through(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.until_read();
    it.choose("fix/prices");
    it.press("enter");
    it.until(|it| it.names().first().is_some_and(|it| it == "target"));
    assert_eq!(section(&mut it), Section::Folders);
    assert_eq!(wanted(&mut it), [it.home.real("code/prices")].into());
    it.choose("target");
    it.press("enter");
    assert_eq!(it.names().first().map(String::as_str), Some("debug"));
    // Up, with the one it came from chosen; and no further than the checkout.
    it.press("escape");
    let names = |it: &DiskPage| -> Vec<String> {
        it.chosen_folders().iter().map(|it| it.row.name.clone()).collect()
    };
    assert_eq!(it.read(names), ["target"]);
    let shown = it.read(|it| it.open.clone().unwrap());
    assert_eq!(shown.shown, shown.root);
}

#[gpui::test]
fn it_begins_with_the_checkout_in_front(cx: &mut TestAppContext) {
    let mut it = shop(cx);
    let open = it.read(|it| it.open.clone().unwrap().root);
    assert_eq!(open, it.home.real("code/shop"));
    assert_eq!(it.names()[..2], ["target", "node_modules"], "the largest first");
    let classes = it.read(|it| {
        let of = |it: &Row| match it {
            Row::Folder(it) => it.row.class.map(|it| it.title().to_owned()),
            _ => None,
        };
        it.made().unwrap().rows.iter().take(2).map(of).collect::<Vec<_>>()
    });
    assert!(classes.iter().all(Option::is_some), "{classes:?}");
}

#[gpui::test]
fn without_a_checkout_it_says_how_to_open_one(cx: &mut TestAppContext) {
    let tabs = Tabs { all: Vec::new(), is_waiting: false };
    let mut it = open_with(Home::new(), tabs, None, wishes(), cx);
    it.press("3");
    assert!(it.names().is_empty());
    assert!(wanted(&mut it).is_empty());
}

#[gpui::test]
fn a_folder_that_went_is_left_for_the_one_above(cx: &mut TestAppContext) {
    let mut it = shop(cx);
    it.choose("target");
    it.press("enter");
    std::fs::remove_dir_all(it.home.path("code/shop/target")).unwrap();
    it.press("r");
    it.until(|it| it.names().first().is_some_and(|it| it == "node_modules"));
    let open = it.read(|it| it.open.clone().unwrap());
    assert_eq!(open.shown, open.root);
}

/// Where nothing is cleaned up, no row can be ticked either.
#[cfg(target_os = "macos")]
#[gpui::test]
fn what_is_ticked_is_counted_once(cx: &mut TestAppContext) {
    let mut it = shop(cx);
    let ticked = |it: &mut Stage<'_>| {
        let name = |it: &overterm_disk::review::Row| it.item.name();
        it.read(|it| it.ticked.rows.iter().map(name).collect::<Vec<_>>())
    };
    it.choose("src");
    it.press("x");
    assert!(ticked(&mut it).is_empty());
    assert!(it.said().is_some_and(|it| it.contains("src")), "it says why");
    for name in ["target", "node_modules"] {
        it.choose(name);
        it.press("x");
    }
    assert_eq!(ticked(&mut it), ["target", "node_modules"]);
    let about = it.read(|it| it.about_ticked()).unwrap();
    assert!(about.starts_with("2 ticked · 3.7 MB · frees about 3.7 MB"), "{about}");
    // Inside one that goes already.
    it.choose("target");
    it.press("enter");
    it.choose("debug");
    it.press("x");
    assert_eq!(ticked(&mut it).len(), 2);
    assert!(it.said().is_some());
    it.press("escape");
    it.choose("target");
    it.press("x");
    assert_eq!(ticked(&mut it), ["node_modules"]);
    // It is gone, by somebody else: nothing is ticked any more.
    std::fs::remove_dir_all(it.home.path("code/shop/node_modules")).unwrap();
    it.press("r");
    it.until(|it| ticked(it).is_empty());
}
