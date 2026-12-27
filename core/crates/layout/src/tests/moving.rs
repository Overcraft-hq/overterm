use std::time::{Duration, Instant, SystemTime};

use super::*;

fn go(from: &mut Strip, goes: Goes, to: &mut Strip) -> Vec<Tab> {
    to.tabs.arrive(from.tabs.leave_with(goes))
}

#[test]
fn a_tab_goes_to_another_window() {
    let (mut here, mut there) = (Strip::of("a b c"), Strip::of("x"));
    here.group("b c", "work");
    let b = here.id("b");
    here.tabs.get_mut(b).unwrap().color = Some(TabColor::Purple);
    assert!(here.tabs.can_have_its_own(Goes::Tab(b)));
    assert!(go(&mut here, Goes::Tab(b), &mut there).is_empty());
    assert_eq!((here.islands().as_str(), there.islands().as_str()), ("a [work: c]", "x b"));
    // The same one, without its island, and in front.
    assert_eq!((there.selected(), there.id("b")), ("b", b));
    let moved = there.tabs.get(b).unwrap();
    assert_eq!((moved.color, moved.group()), (Some(TabColor::Purple), None));
    // The last of an island takes that with it.
    let c = here.id("c");
    go(&mut here, Goes::Tab(c), &mut there);
    assert_eq!((here.islands().as_str(), here.tabs.groups().len()), ("a", 0));
    assert!(!here.tabs.can_have_its_own(Goes::Tab(here.id("a"))), "there is nothing else here");
    assert!(!here.tabs.can_have_its_own(Goes::Tab(c)), "it isn't here");
    assert!(here.tabs.leave_with(Goes::Tab(c)).is_empty());
}

#[test]
fn a_pinned_tab_stays_pinned() {
    let (mut here, mut there) = (Strip::of("a b"), Strip::of("x y"));
    let (a, x) = (here.id("a"), there.id("x"));
    here.tabs.set_pinned(a, true);
    there.tabs.set_pinned(x, true);
    go(&mut here, Goes::Tab(a), &mut there);
    assert_eq!((there.order().as_str(), there.selected()), ("x a y", "a"));
    assert!(there.tabs.get(a).unwrap().is_pinned());
}

#[test]
fn an_island_goes_whole_and_opens() {
    let (mut here, mut there) = (Strip::of("a b c d"), Strip::of("x"));
    let work = here.group("b d", "work");
    here.tabs.group_mut(work).unwrap().folder = Some("/work".into());
    here.tabs.set_focused(Some(work));
    here.tabs.set_collapsed(work, true);
    assert!(here.tabs.can_have_its_own(Goes::Group(work)));
    go(&mut here, Goes::Group(work), &mut there);
    assert_eq!((here.islands().as_str(), there.islands().as_str()), ("a c", "x [work: b d]"));
    let there_now = there.tabs.group(work).unwrap();
    assert!(!there_now.is_collapsed() && there_now.folder.is_some());
    assert_eq!((there.selected(), here.tabs.focused_group().is_none()), ("d", true));
    // One on the shelf is brought back first.
    there.tabs.stash(work, SystemTime::now());
    assert!(there.tabs.going(Goes::Group(work)).is_empty());
    assert!(!there.tabs.can_have_its_own(Goes::Group(work)));
    assert!(there.tabs.leave_with(Goes::Group(work)).is_empty());
    assert_eq!(there.tabs.len(), 3);
}

/// To a window that shows one island alone: that is over, or what arrived
/// would be seen nowhere.
#[test]
fn what_arrives_is_seen() {
    let (mut here, mut there) = (Strip::of("a b"), Strip::of("x y"));
    let shop = there.group("x", "shop");
    there.tabs.set_focused(Some(shop));
    let a = here.id("a");
    go(&mut here, Goes::Tab(a), &mut there);
    assert_eq!((there.selected(), there.drawn().as_str()), ("a", "x y a"));
}

#[test]
fn tabs_closed_a_moment_ago_go_with_the_last() {
    let (mut here, mut there) = (Strip::of("a b c"), Strip::of("x"));
    let now = Instant::now();
    let (a, b, c) = (here.id("a"), here.id("b"), here.id("c"));
    here.tabs.withdraw(b, now + Duration::from_secs(20));
    go(&mut here, Goes::Tab(a), &mut there);
    assert!(there.tabs.closing().is_empty(), "there is a window to come back to");
    go(&mut here, Goes::Tab(c), &mut there);
    assert!(here.tabs.is_empty() && here.tabs.closing().is_empty());
    assert_eq!(there.tabs.closing().len(), 1);
    assert!(there.tabs.bring_back(b));
    assert_eq!(there.order(), "x a b c", "next to the one it was next to");
    // No more of them than one window has.
    for count in 0..4u64 {
        let id = there.add(&format!("t{count}"));
        there.tabs.withdraw(id, now + Duration::from_secs(count));
    }
    let mut last = Strip::of("p q r");
    for (name, left) in [("p", 9), ("q", 1)] {
        last.tabs.withdraw(last.id(name), now + Duration::from_millis(left * 1000 + 500));
    }
    let r = last.id("r");
    let over = go(&mut last, Goes::Tab(r), &mut there);
    assert_eq!(over.iter().map(Tab::title).collect::<Vec<_>>(), ["t0"], "the oldest ends");
    let left = there.tabs.closing().iter().map(|it| it.tab.title()).collect::<Vec<_>>();
    assert_eq!(left, ["t1", "q", "t2", "t3", "p"]);
}
