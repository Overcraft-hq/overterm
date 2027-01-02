use std::time::{Duration, Instant};

use super::*;

const SEEN: bool = true;
const AWAY: bool = false;

struct Heard(Activity);

impl Heard {
    fn new() -> Self {
        Self(Activity::default())
    }

    fn handle(&mut self, event: Event, visible: bool) -> bool {
        self.0.handle(event, Listening::new(visible), Instant::now())
    }
}

fn told(title: &str, body: &str) -> Event {
    Event::Notification { title: title.into(), body: body.into() }
}

fn ended(code: i32, seconds: u64) -> Event {
    Event::CommandEnded { exit_code: Some(code), ran: Duration::from_secs(seconds) }
}

#[test]
fn a_bell_in_the_background_marks_once() {
    let mut tab = Heard::new();
    assert!(tab.handle(Event::Bell, AWAY));
    assert_eq!(tab.0.mark(), Mark::Waiting);
    assert!(!tab.handle(Event::Bell, AWAY), "it waits already");
}

#[test]
fn nothing_is_marked_while_you_look() {
    let mut tab = Heard::new();
    assert!(!tab.handle(Event::Bell, SEEN));
    assert!(!tab.handle(told("Agent", "waiting"), SEEN));
    assert_eq!(tab.0.mark(), Mark::None);
}

#[test]
fn work_is_followed_while_you_look_too() {
    let mut tab = Heard::new();
    tab.handle(Event::Working(None), SEEN);
    assert!(tab.0.is_working());
    tab.handle(Event::Stopped, SEEN);
    assert!(!tab.0.is_working());
    assert_eq!(tab.0.mark(), Mark::None, "you saw it finish");
}

#[test]
fn a_notification_carries_its_text() {
    let mut tab = Heard::new();
    tab.handle(told("Agent", "needs your permission"), AWAY);
    assert_eq!(tab.0.note(), Some("Agent — needs your permission"));
}

#[test]
fn finishing_out_of_sight_marks_done() {
    let mut tab = Heard::new();
    tab.handle(Event::Working(None), AWAY);
    assert_eq!(tab.0.mark(), Mark::None, "starting isn't news");
    assert!(tab.handle(Event::Stopped, AWAY));
    assert_eq!(tab.0.mark(), Mark::Done);
    assert!(!Heard::new().handle(Event::Stopped, AWAY), "it wasn't at work");
    assert!(Heard::new().handle(Event::Finished, AWAY), "but one that says so finished");
}

#[test]
fn failures() {
    let mut progress = Heard::new();
    assert!(progress.handle(Event::Failed, AWAY));
    assert_eq!(progress.0.mark(), Mark::Failed);
    let mut command = Heard::new();
    assert!(!command.handle(ended(0, 2), AWAY), "a short command isn't news");
    assert!(command.handle(ended(1, 42), AWAY));
    assert_eq!(command.0.mark(), Mark::Failed);
    assert_eq!(command.0.note(), Some("Command failed (exit 1)"));
    let mut fine = Heard::new();
    fine.handle(ended(0, 42), AWAY);
    assert_eq!(fine.0.mark(), Mark::Done);
}

#[test]
fn marks_only_go_up_until_seen() {
    let mut tab = Heard::new();
    tab.handle(told("Agent", "?"), AWAY);
    tab.handle(Event::Working(None), AWAY);
    assert_eq!(tab.0.mark(), Mark::None, "it went on: the question was answered");
    tab.handle(Event::Bell, AWAY);
    tab.handle(Event::Stopped, AWAY);
    assert_eq!(tab.0.mark(), Mark::Waiting, "done doesn't hide that it wants you");
    tab.handle(Event::Failed, AWAY);
    assert_eq!(tab.0.mark(), Mark::Waiting, "nor does failed");
    tab.0.seen();
    assert_eq!((tab.0.mark(), tab.0.note()), (Mark::None, None));
    assert!(tab.handle(Event::Bell, AWAY), "marked again after being seen");
}

/// The question is more urgent than the failure, and says nothing of it.
#[test]
fn an_answered_question_leaves_a_failure_nobody_has_seen() {
    let failed = (Mark::Failed, Some("Command failed (exit 2)".to_owned()), None);
    let says = |tab: &Heard| {
        let (mark, since) = (tab.0.mark(), tab.0.waiting_since());
        (mark, tab.0.note().map(str::to_owned), since)
    };
    // Before the question, and while it waits.
    for events in [[ended(2, 60), Event::Bell], [Event::Bell, ended(2, 60)]] {
        let mut tab = Heard::new();
        for event in events {
            tab.handle(event, AWAY);
        }
        assert_eq!(tab.0.mark(), Mark::Waiting);
        tab.handle(Event::Working(None), AWAY);
        assert_eq!(says(&tab), failed);
        // Asked once more, and looked at: both are seen.
        tab.handle(Event::Bell, AWAY);
        tab.0.seen();
        tab.handle(Event::Bell, AWAY);
        tab.handle(Event::Working(None), AWAY);
        assert_eq!(tab.0.mark(), Mark::None);
    }
    // What is only done goes with the question.
    let mut tab = Heard::new();
    tab.handle(ended(0, 60), AWAY);
    tab.handle(Event::Bell, AWAY);
    tab.handle(Event::Working(None), AWAY);
    assert_eq!(tab.0.mark(), Mark::None);
}

#[test]
fn what_is_long_and_what_a_bell_does_are_the_settings() {
    let how = Listening { long_command: Duration::from_secs(60), ..Listening::new(AWAY) };
    let mut slow = Activity::default();
    assert!(!slow.handle(ended(0, 42), how, Instant::now()));
    assert!(slow.handle(ended(0, 61), how, Instant::now()));
    let how = Listening { bell_marks: false, ..Listening::new(AWAY) };
    let mut quiet = Activity::default();
    assert!(!quiet.handle(Event::Bell, how, Instant::now()));
    assert!(quiet.handle(told("Agent", "waits"), how, Instant::now()), "still marks");
}

#[test]
fn a_percentage_comes_and_goes_with_the_work() {
    let mut tab = Heard::new();
    tab.handle(Event::Working(Some(40)), AWAY);
    assert_eq!(tab.0.percent(), Some(40));
    tab.handle(Event::Working(Some(140)), AWAY);
    assert_eq!(tab.0.percent(), Some(100), "never past the end");
    tab.handle(Event::Working(None), AWAY);
    assert_eq!((tab.0.percent(), tab.0.is_working()), (None, true));
    tab.handle(Event::Working(Some(80)), AWAY);
    tab.handle(Event::Stopped, AWAY);
    assert_eq!((tab.0.percent(), tab.0.mark()), (None, Mark::Done));
}

#[test]
fn mark_as_unread_puts_back_what_you_looked_at() {
    let mut tab = Heard::new();
    tab.handle(told("Agent", "needs your permission"), AWAY);
    let since = tab.0.waiting_since();
    tab.0.seen();
    tab.0.seen();
    assert_eq!(tab.0.mark(), Mark::None, "a second look forgets nothing");
    tab.0.mark_unread();
    assert_eq!(tab.0.mark(), Mark::Waiting);
    assert_eq!(tab.0.note(), Some("Agent — needs your permission"));
    assert_eq!(tab.0.waiting_since(), since, "it has waited since it asked");
    tab.0.seen();
    assert_eq!(tab.0.mark(), Mark::None);
}

#[test]
fn mark_as_unread_is_a_plain_mark_once_the_tab_moved_on() {
    let mut plain = Heard::new();
    plain.0.mark_unread();
    assert_eq!((plain.0.mark(), plain.0.note()), (Mark::Done, Some("Marked as unread")));
    let mut moved = Heard::new();
    moved.handle(told("", "Run it?"), AWAY);
    moved.0.seen();
    moved.handle(Event::Working(None), SEEN);
    moved.0.mark_unread();
    assert_eq!(moved.0.mark(), Mark::Done, "answered: it isn't asked again");
    let mut failed = Heard::new();
    failed.handle(ended(2, 60), AWAY);
    failed.0.mark_unread();
    assert_eq!(failed.0.mark(), Mark::Failed, "a mark is left alone");
}

#[test]
fn a_state_in_words() {
    let mut tab = Heard::new();
    assert_eq!(tab.0.words(), "Idle");
    tab.handle(Event::Working(None), AWAY);
    assert_eq!(tab.0.words(), "Working");
    tab.handle(Event::Bell, AWAY);
    assert_eq!(tab.0.words(), "Waiting for you", "the mark before the work");
}

/// The strip shows what a program asks until it is answered.
#[test]
fn a_waiting_tab_shows_its_question() {
    let asked = |title: &str, body: &str| {
        let mut activity = Activity::default();
        let said = Event::Notification { title: title.into(), body: body.into() };
        activity.handle(said, Listening::new(false), Instant::now());
        activity.question()
    };
    assert_eq!(asked("Claude Code", "needs your\n permission").unwrap(), "Needs your permission");
    assert_eq!(asked("Codex", "").unwrap(), "Codex");
    assert_eq!(asked("deploy", "done?").unwrap(), "deploy — done?");
    assert_eq!(asked("", "x".repeat(200).as_str()).unwrap().chars().count(), 120);
    assert_eq!(asked("", ""), None);
    let mut bell = Activity::default();
    bell.handle(Event::Bell, Listening::new(false), Instant::now());
    assert_eq!(bell.question(), None);
}

#[test]
fn a_turn_ends_where_the_agent_says_so() {
    let said = Event::Notification { title: String::new(), body: "May I?".into() };
    for was_working in [false, true] {
        assert!(said.ends_a_turn(was_working) && Event::Finished.ends_a_turn(was_working));
        assert!(!Event::Bell.ends_a_turn(was_working));
        assert!(!Event::Working(None).ends_a_turn(was_working));
        // One that says it again has ended nothing.
        assert_eq!(Event::Stopped.ends_a_turn(was_working), was_working);
        assert_eq!(Event::Failed.ends_a_turn(was_working), was_working);
    }
}
