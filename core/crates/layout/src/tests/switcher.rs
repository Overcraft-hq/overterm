use std::time::SystemTime;

use super::*;

#[test]
fn letters_are_found_in_their_order() {
    assert!(found("ncl", "New Claude Tab").is_some());
    assert_eq!(found("xyz", "New Claude Tab"), None);
    assert_eq!(found("", "anything"), Some(0));
    assert!(found("nct", "New Claude Tab") > found("nct", "announce it"), "words' first ones");
    assert!(found("dep", "Deploy a service") > found("dep", "Toggle dxexp"), "in a row");
    assert!(found("işler", "Günlük İŞLER").is_some());
    assert!(found("günlük", "GÜNLÜK işler").is_some());
}

#[test]
fn islands_are_found_by_their_name_or_a_tabs() {
    let mut strip = Strip::of("server tests loose vite billing-page");
    let api = strip.group("server tests", "shop-api");
    let web = strip.group("vite billing-page", "web");
    let shown = |strip: &Strip, query: &str| {
        let found = strip.tabs.found_groups(query);
        let names = found.iter().map(|it| strip.tabs.group(*it).unwrap().name.as_str());
        names.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(shown(&strip, ""), "shop-api web");
    assert_eq!(shown(&strip, "shop"), "shop-api");
    assert_eq!(shown(&strip, "vite"), "web", "by a tab's title");
    assert_eq!(shown(&strip, "SAPI"), "shop-api", "letters with others between them, any case");
    assert_eq!(shown(&strip, "zzz"), "");
    // All of an island found by its name, else those of its tabs.
    let tabs = |strip: &Strip, group, query: &str| {
        let found = strip.tabs.found_in(group, query);
        found.into_iter().map(|it| strip.title(it)).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(tabs(&strip, api, "shop"), "server tests");
    assert_eq!(tabs(&strip, web, "bill"), "billing-page");
    strip.tabs.stash(api, SystemTime::now());
    assert_eq!(shown(&strip, ""), "web shop-api", "a stashed one is last");
}
