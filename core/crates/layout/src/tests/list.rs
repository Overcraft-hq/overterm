use std::time::Instant;

use super::*;

#[test]
fn sections_follow_the_strip() {
    let mut strip = Strip::of("a b c d e");
    let shop = strip.group("c d", "shop");
    strip.group("e", "infra");
    let sections = |strip: &Strip| {
        let said = strip.tabs.sections().into_iter().map(|section| {
            let group = section.group.map(|it| strip.tabs.group(it).unwrap().name.clone());
            let tabs: Vec<_> = section.tabs.iter().map(|it| strip.title(*it)).collect();
            format!("{}: {}", group.unwrap_or_default(), tabs.join(" "))
        });
        said.collect::<Vec<_>>().join(", ")
    };
    assert_eq!(sections(&strip), ": a b, shop: c d, infra: e");
    strip.tabs.set_collapsed(shop, true);
    strip.tabs.set_focused(strip.tabs.group_of(strip.id("e")).map(|it| it.id));
    assert_eq!(sections(&strip), ": a b, shop: c d, infra: e", "what the strip hides too");
    assert!(Strip::default().tabs.sections().is_empty());
    // Loose tabs either side of an island are two, as the strip draws them.
    let mut split = Strip::of("a c b");
    split.group("c", "shop");
    assert_eq!(sections(&split), ": a, shop: c, : b");
}

#[test]
fn a_rows_state_and_what_was_last_said() {
    let mut activity = Activity::default();
    let away = Listening::new(false);
    assert_eq!(activity.state(None), "Idle");
    assert_eq!(activity.state(Some(Agent::Claude)), "Claude · Idle");
    activity.handle(Event::Working(Some(40)), away, Instant::now());
    assert_eq!(activity.state(Some(Agent::Claude)), "Claude · Working 40%");
    assert_eq!(activity.notice(), None);
    let body = "Claude needs your permission\nto use Bash".to_owned();
    let asks = Event::Notification { title: "Claude Code".into(), body };
    activity.handle(asks, away, Instant::now());
    assert_eq!(activity.state(Some(Agent::Claude)), "Claude · Waiting for you");
    let said = "Claude Code — Claude needs your permission to use Bash";
    assert_eq!(activity.notice().as_deref(), Some(said), "on one line");

    let mut long = Activity::default();
    let long_words = Event::Notification { title: String::new(), body: "ş".repeat(300) };
    long.handle(long_words, away, Instant::now());
    assert_eq!(long.notice().unwrap().chars().count(), 120, "cut");
    let mut blank = Activity::default();
    let nothing = Event::Notification { title: String::new(), body: "  \n ".into() };
    blank.handle(nothing, away, Instant::now());
    assert_eq!(blank.notice(), None);
}
