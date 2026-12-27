use std::time::{Duration, Instant};

use super::*;

#[test]
fn the_clock_counts_down_and_is_never_zero_while_it_runs() {
    let words = |millis| grace_words(Duration::from_millis(millis));
    assert_eq!(words(30_000), "0:30");
    assert_eq!(words(24_800), "0:25", "rounded up");
    assert_eq!(words(100), "0:01");
    assert_eq!(words(300_000), "5:00");
}

#[test]
fn the_question_says_what_is_true() {
    let words = |busy, seconds, back| close_words(busy, Duration::from_secs(seconds), back);
    assert_eq!(
        words(1, 30, "⇧⌘T"),
        "It keeps running for 30 seconds: ⇧⌘T brings it back. Then it is ended."
    );
    assert_eq!(
        words(3, 45, "Reopen Closed Tab"),
        "They keep running for 45 seconds: Reopen Closed Tab brings them back. Then they are ended."
    );
    let many = words(7, 30, "x");
    assert!(many.starts_with("The last 5 keep running") && many.ends_with("the others end now."));
}

#[test]
fn a_windows_close_names_what_still_runs() {
    assert_eq!(ending_words(&[]), "");
    assert_eq!(ending_words(&["api"]), "“api”, closed a moment ago, still runs and ends too.");
    assert_eq!(
        ending_words(&["a", "b", "c", "d"]),
        "“a”, “b”, “c” and 1 more, closed a moment ago, still run and end too."
    );
}

#[test]
fn a_closed_tab_is_out_of_the_strip_and_comes_back_where_it_was() {
    let mut strip = Strip::of("a b c");
    let b = strip.id("b");
    assert!(strip.tabs.withdraw(b, Instant::now()).is_none());
    assert_eq!(strip.order(), "a c");
    assert_eq!(strip.tabs.closing().len(), 1);
    assert!(!strip.tabs.select(b), "it is in no strip to select");
    assert!(strip.tabs.bring_back(b));
    assert_eq!((strip.order(), strip.selected()), ("a b c".into(), "b"));
    assert!(!strip.tabs.bring_back(b));
    strip.tabs.withdraw(strip.id("a"), Instant::now());
    let a = strip.tabs.closing()[0].tab.id;
    strip.tabs.bring_back(a);
    assert_eq!(strip.order(), "a b c", "the first one first");
    strip.tabs.withdraw(a, Instant::now());
    assert_eq!(strip.tabs.end_closing(a).map(|it| it.id), Some(a));
    assert!(strip.tabs.closing().is_empty() && !strip.tabs.bring_back(a));
}

#[test]
fn its_island_goes_and_comes_back_with_it() {
    let mut strip = Strip::of("x a y");
    let work = strip.group("a", "work");
    let a = strip.id("a");
    strip.tabs.withdraw(a, Instant::now());
    assert!(strip.tabs.group(work).is_none());
    strip.tabs.bring_back(a);
    assert_eq!(strip.islands(), "x [work: a] y");
    // Another tab keeps the island; put away meanwhile, the tab comes loose.
    strip.tabs.add_to_group(&strip.ids("y"), work);
    strip.tabs.withdraw(a, Instant::now());
    strip.tabs.stash(work, std::time::SystemTime::now());
    strip.tabs.bring_back(a);
    assert_eq!(strip.islands(), "x a");
}

#[test]
fn only_so_many_run_on() {
    let mut strip = Strip::of("a b c d e f g");
    let first = strip.id("a");
    let mut ended = Vec::new();
    for name in ["a", "b", "c", "d", "e", "f"] {
        ended.extend(strip.tabs.withdraw(strip.id(name), Instant::now()).map(|it| it.id));
    }
    assert_eq!(ended, [first], "the oldest makes room");
    assert_eq!(strip.tabs.closing().len(), Tabs::MOST_CLOSING);
}

#[test]
fn the_last_ten_ended_are_remembered() {
    let mut recent = Recent::default();
    (0..14).for_each(|it| recent.push(it));
    assert_eq!(recent.len(), Recent::<i32>::LIMIT);
    let back: Vec<i32> = std::iter::from_fn(|| recent.pop()).collect();
    assert_eq!(back, (4..14).rev().collect::<Vec<_>>());
    assert!(recent.is_empty());
}

mod history {
    use super::*;

    fn places(count: usize) -> Vec<Place> {
        (0..count).map(|_| Place { tab: TabId::new(), pane: PaneId::new() }).collect()
    }

    fn been(places: &[Place]) -> History {
        let mut history = History::default();
        places.iter().for_each(|it| history.visit(*it));
        history
    }

    #[test]
    fn back_and_forward() {
        let all = places(3);
        let mut history = been(&all);
        assert_eq!(history.step(-1, Some), Some(all[1]));
        history.visit(all[1]);
        assert_eq!(
            history.step(-1, Some),
            Some(all[0]),
            "arriving is a visit, and changes nothing"
        );
        assert_eq!(history.step(-1, Some), None, "nowhere before the first");
        assert_eq!(history.current(), Some(all[0]));
        assert_eq!(history.step(1, Some), Some(all[1]));
        assert_eq!(history.step(1, Some), Some(all[2]));
        assert!(!history.can_step(1, Some));
        assert!(!History::default().can_step(-1, Some) && !History::default().can_step(1, Some));
    }

    #[test]
    fn going_somewhere_new_drops_what_was_ahead() {
        let all = places(3);
        let mut history = been(&all[..2]);
        history.step(-1, Some);
        history.visit(all[2]);
        assert_eq!(history.places(), [all[0], all[2]]);
        assert!(!history.can_step(1, Some));
    }

    #[test]
    fn closed_places_are_passed_over() {
        let all = places(3);
        let without = |gone: Place| move |it: Place| (it != gone).then_some(it);
        assert_eq!(been(&all).step(-1, without(all[1])), Some(all[0]));
        let mut alone = been(&all[..2]);
        assert_eq!(alone.step(-1, without(all[0])), None);
        assert_eq!(alone.current(), Some(all[1]), "and nothing moved");
    }

    #[test]
    fn a_closed_pane_is_its_tab() {
        let other = places(1)[0];
        let left = Place { tab: TabId::new(), pane: PaneId::new() };
        let right = Place { pane: PaneId::new(), ..left };
        let mut history = been(&[other, left, right]);
        let open = |it: Place| Some(if it == left { right } else { it });
        assert_eq!(history.step(-1, open), Some(other), "where you already are is passed over");
    }

    #[test]
    fn it_is_bounded() {
        let all = places(History::LIMIT * 2);
        let history = been(&all);
        assert_eq!(history.places().len(), History::LIMIT);
        assert_eq!(history.current(), all.last().copied());
    }
}
