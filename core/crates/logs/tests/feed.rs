//! A log left open for hours on a busy pod: what it keeps is bounded, and so
//! is what each piece costs; pieces close together go in together.

use std::time::{Duration, Instant};

use overterm_logs::feed::{KEEP, KEEP_BYTES, PACE};
use overterm_logs::{LogFeed, LogIntake, LogLine};

fn line(number: usize, message: Option<String>, source: Option<&str>) -> LogLine {
    LogLine {
        timestamp: Some(format!("2026-12-25T10:00:00.{number:09}Z")),
        message: message.unwrap_or_else(|| format!("line {number}")),
        source: source.map(str::to_owned),
        ..LogLine::default()
    }
}

fn messages(feed: &LogFeed) -> Vec<String> {
    feed.lines().iter().map(|line| line.message.clone()).collect()
}

#[test]
fn a_full_feed_says_nothing_is_another_text() {
    let mut feed = LogFeed::new();
    feed.append((0..KEEP).map(|n| line(n, None, None)).collect());
    let revision = feed.revision();
    feed.append((0..30).map(|n| line(KEEP + n, None, None)).collect());
    assert_eq!(feed.lines().len(), KEEP);
    assert_eq!(feed.revision(), revision, "the oldest gone: no reason to draw the rest again");
    assert_eq!(feed.ids()[0], 30);
    assert_eq!(feed.ids().len(), feed.lines().len());
}

#[test]
fn an_intake_nobody_takes_from_is_bounded() {
    let intake = LogIntake::new();
    for start in (0..60_000).step_by(100) {
        intake.put((start..start + 100).map(|n| line(n, None, None)).collect());
    }
    let taken = intake.take();
    assert!(taken.len() <= 2 * KEEP);
    assert!(taken.len() >= KEEP, "all the feed would show");
    assert_eq!(taken.last().expect("a line").message, "line 59999");
    assert!(intake.take().is_empty());
    for n in 0..100 {
        intake.put(vec![line(n, Some("b".repeat(1 << 20)), None)]);
    }
    assert!(intake.take().iter().map(LogLine::bytes).sum::<usize>() <= 2 * KEEP_BYTES);
}

#[test]
fn pieces_go_in_together() {
    let mut feed = LogFeed::new();
    let start = Instant::now();
    assert_eq!(feed.take(vec![line(0, None, None)], false, start), None, "the first at once");
    assert_eq!(feed.lines().len(), 1);
    let later = start + Duration::from_millis(30);
    assert_eq!(
        feed.take(vec![line(1, None, None)], false, later),
        Some(PACE - Duration::from_millis(30))
    );
    for n in 2..200 {
        assert_eq!(feed.take(vec![line(n, None, None)], false, later), None, "one flush asked for");
    }
    assert_eq!(feed.lines().len(), 1);
    feed.flush(start + PACE);
    assert_eq!(messages(&feed), (0..200).map(|n| format!("line {n}")).collect::<Vec<_>>());
    assert!(!feed.is_pending());
    assert_eq!(
        feed.take(vec![line(200, None, None)], false, start + PACE * 3),
        None,
        "a quiet moment: at once"
    );
    assert_eq!(feed.lines().len(), 201);
}

#[test]
fn pieces_of_several_streams_go_in_by_time() {
    let mut feed = LogFeed::new();
    let now = Instant::now();
    feed.take(vec![line(5, None, Some("a"))], true, now);
    assert!(
        feed.take(vec![line(8, None, Some("a")), line(9, None, Some("a"))], true, now).is_some()
    );
    feed.take(vec![line(3, None, Some("b")), line(7, None, Some("b"))], true, now);
    feed.flush(now + PACE);
    assert_eq!(messages(&feed), ["line 3", "line 5", "line 7", "line 8", "line 9"]);
    feed.take(vec![line(10, None, Some("a"))], true, now + PACE);
    feed.clear();
    feed.flush(now + PACE * 2);
    assert!(feed.lines().is_empty(), "cleared: nor what was on its way");
}

#[test]
fn a_prepend_takes_in_what_was_waiting_first() {
    let mut feed = LogFeed::new();
    let now = Instant::now();
    feed.take(vec![line(10, None, None)], false, now);
    feed.take(vec![line(11, None, None)], false, now);
    feed.prepend(vec![line(1, None, None)], now);
    assert_eq!(messages(&feed), ["line 1", "line 10", "line 11"]);
    assert_eq!(feed.prepended(), 1);
}
