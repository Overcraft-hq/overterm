use std::time::{Duration, Instant};

use super::*;

#[test]
fn how_long_in_words() {
    let said = |minutes: u64| lasting(Duration::from_secs(minutes * 60 + 59));
    let words = [0, 4, 59, 60, 125, 24 * 60 - 1, 24 * 60, 80 * 60].map(said);
    let known =
        ["<1 min", "4 min", "59 min", "1 h 0 min", "2 h 5 min", "23 h 59 min", "1 d", "3 d"];
    assert_eq!(words, known);
}

#[test]
fn how_a_pane_is() {
    let begun = Instant::now();
    let now = begun + Duration::from_secs(120);
    let after = |event| {
        let mut activity = Activity::default();
        activity.handle(event, Listening::new(false), begun);
        activity
    };
    assert_eq!(pane_state(None, None, now), "Idle");
    assert_eq!(pane_state(None, Some(begun), now), "Running · 2 min");
    assert_eq!(pane_state(Some(&Activity::default()), Some(now), now), "Running · <1 min");
    let failed = Event::CommandEnded { exit_code: Some(1), ran: Duration::from_secs(60) };
    assert_eq!(pane_state(Some(&after(failed)), None, now), "Failed");
    assert_eq!(pane_state(Some(&after(Event::Bell)), Some(begun), now), "Waiting for you · 2 min");
    // From when it began, not from its last word.
    let mut working = after(Event::Working(None));
    working.handle(Event::Working(Some(40)), Listening::new(false), now);
    assert_eq!(pane_state(Some(&working), Some(begun), now), "Working 40% · 2 min");
}

/// The card has room for more of it than the tab.
#[test]
fn a_question_is_cut_where_there_is_no_room() {
    let mut activity = Activity::default();
    let body = "Allow the deploy? ".repeat(20);
    let event = Event::Notification { title: "Claude Code".into(), body };
    activity.handle(event, Listening::new(false), Instant::now());
    let long = activity.asked(240).unwrap();
    assert_eq!((long.chars().count(), activity.question().unwrap().chars().count()), (240, 120));
    assert!(long.starts_with("Allow the deploy? Allow") && long.ends_with('…'));
}
