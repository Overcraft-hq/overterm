//! When a prompt that waits is sent, and when it isn't.

use std::time::{Duration, Instant};

use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use overterm_agents::answer::{Next, Reply};
use overterm_agents::attention::Mark;
use overterm_agents::hooks::{Agent, Phase};
use overterm_agents::queue::{Held, LONGEST, MOST, Now, Pane, Queue, when};
use overterm_agents::screen::Screen;

fn zone() -> TimeZone {
    TimeZone::get("Europe/Berlin").unwrap()
}

/// A moment of December 2026 there.
fn on(day: i8, hour: i8, minute: i8) -> Timestamp {
    at(12, day, hour, minute)
}

fn at(month: i8, day: i8, hour: i8, minute: i8) -> Timestamp {
    date(2026, month, day).at(hour, minute, 0, 0).to_zoned_datetime(zone()).unwrap().timestamp()
}

struct Clock(Instant);

impl Clock {
    /// The two clocks go alike from the first of December on.
    fn now(&self, clock: Timestamp) -> Now {
        let seconds = clock.as_second() - on(1, 0, 0).as_second();
        Now { clock, at: self.0 + Duration::from_secs(seconds as u64) }
    }
}

fn agent(phase: Phase, since: Now) -> Agent {
    Agent { phase, tool: None, words: None, since: since.at }
}

fn texts(queue: &Queue) -> Vec<&str> {
    queue.prompts().iter().map(|it| it.text.as_str()).collect()
}

fn queue(texts: &[&str]) -> Queue {
    let mut queue = Queue::default();
    assert!(texts.iter().all(|it| queue.add(it)));
    queue
}

#[test]
fn it_holds_one_line_each_and_no_more_than_so_many() {
    let mut queue = Queue::default();
    assert!(!queue.add("   \n\t "));
    assert!(queue.add("fix the tests\nthen commit\u{1b}[31m"));
    assert_eq!(texts(&queue), ["fix the tests then commit[31m"]);
    assert!(queue.add(&"é".repeat(LONGEST + 9)));
    assert_eq!(queue.prompts()[1].text.chars().count(), LONGEST);
    assert!(queue.add_lines(" one\r\n\ttwo\u{1b}\rthree\n"));
    assert_eq!(queue.prompts()[2].text, "one\n\ttwo\nthree");
    assert!((3..MOST).all(|_| queue.add("more")));
    assert!(!queue.add("one too many"));
}

#[test]
fn it_is_put_in_order() {
    let mut queue = queue(&["a", "b", "c"]);
    let c = queue.prompts()[2].id;
    queue.go(c, -1);
    assert_eq!(texts(&queue), ["a", "c", "b"]);
    queue.go(c, -5);
    assert_eq!(texts(&queue), ["c", "a", "b"]);
    queue.go(c, 5);
    assert_eq!(texts(&queue), ["a", "b", "c"]);
    queue.remove(c);
    queue.go(c, 1);
    assert_eq!(texts(&queue), ["a", "b"]);
    queue.clear();
    assert!(queue.prompts().is_empty());
}

#[test]
fn it_goes_when_the_hooks_say_that_the_turn_is_over() {
    let clock = Clock(Instant::now());
    let (began, now) = (clock.now(on(6, 8, 0)), clock.now(on(6, 8, 10)));
    let mut queue = queue(&["next"]);
    let idle = agent(Phase::Idle, began);
    let held = |queue: &Queue, agent: Option<&Agent>, change: fn(&mut Pane)| {
        let mut pane = Pane { agent, ..Pane::default() };
        change(&mut pane);
        queue.held(&pane, now)
    };
    assert_eq!(held(&queue, Some(&idle), |_| ()), None);
    assert_eq!(held(&queue, None, |_| ()), Some(Held::NoHooks));
    for (phase, why) in [(Phase::Working, Held::Working), (Phase::Asking, Held::Asking)] {
        assert_eq!(held(&queue, Some(&agent(phase, began)), |_| ()), Some(why));
    }
    let just_now = Agent { since: now.at - Duration::from_millis(500), ..idle.clone() };
    assert_eq!(held(&queue, Some(&just_now), |_| ()), Some(Held::Settles));
    for (change, why) in [
        ((|it| it.mark = Mark::Waiting) as fn(&mut Pane), Held::Waiting),
        (|it| it.mark = Mark::Failed, Held::Failed),
        (|it| it.asks_terraform = true, Held::Terraform),
        (|it| it.is_locked = true, Held::Locked),
        (|it| it.is_production = true, Held::Production),
    ] {
        assert_eq!(held(&queue, Some(&idle), change), Some(why));
    }
    assert_eq!(held(&queue, Some(&idle), |it| it.mark = Mark::Done), None);
    queue.is_paused = true;
    assert_eq!(held(&queue, Some(&idle), |_| ()), Some(Held::Paused));
    assert_eq!(held(&queue, Some(&idle), |it| it.is_production = true), Some(Held::Production));
    assert_eq!(held(&Queue::default(), Some(&idle), |_| ()), Some(Held::Empty));
}

#[test]
fn the_next_goes_after_the_turn_of_the_last() {
    let clock = Clock(Instant::now());
    let mut queue = queue(&["first", "second"]);
    let before = agent(Phase::Idle, clock.now(on(6, 8, 0)));
    let now = clock.now(on(6, 8, 10));
    assert_eq!(queue.take(now, &zone()), Some(("first".into(), None)));
    let pane = Pane { agent: Some(&before), ..Pane::default() };
    let later = clock.now(on(6, 8, 11));
    assert_eq!(queue.held(&pane, later), Some(Held::Sent), "it hasn't begun yet");
    let ended = agent(Phase::Idle, later);
    let pane = Pane { agent: Some(&ended), ..Pane::default() };
    assert_eq!(queue.held(&pane, clock.now(on(6, 8, 12))), None);
    assert_eq!(queue.take(later, &zone()).unwrap().0, "second");
    assert_eq!(queue.take(later, &zone()), None);
}

#[test]
fn one_that_was_not_typed_is_where_it_was() {
    let clock = Clock(Instant::now());
    let (zone, now) = (zone(), clock.now(on(6, 8, 0)));
    let mut queue = queue(&["later", "b", "daily"]);
    let ids: Vec<u64> = queue.prompts().iter().map(|it| it.id).collect();
    queue.due(ids[0], Some(on(6, 12, 0)), false, now, &zone);
    queue.due(ids[2], Some(on(6, 7, 0)), true, clock.now(on(6, 6, 0)), &zone);
    let before = queue.prompts().to_vec();
    assert_eq!(queue.take(now, &zone).unwrap().0, "b");
    queue.put_back();
    assert_eq!(queue.prompts(), before);
    queue.take(now, &zone);
    let after_b = queue.prompts().to_vec();
    assert_eq!(queue.take(now, &zone).unwrap().0, "daily");
    assert_eq!(queue.prompts()[1].due.unwrap().at, on(7, 7, 0).as_second());
    queue.put_back();
    assert_eq!(queue.prompts(), after_b, "with its own time");
    // It may go again at once.
    let idle = agent(Phase::Idle, clock.now(on(6, 7, 0)));
    assert_eq!(queue.held(&Pane { agent: Some(&idle), ..Pane::default() }, now), None);
    // The person took it out in the meantime.
    queue.take(now, &zone);
    queue.clear();
    queue.put_back();
    assert_eq!(texts(&queue), ["daily"]);
    queue.put_back();
    assert_eq!(queue.prompts().len(), 1);
}

#[test]
fn a_time_is_waited_for_and_others_go_past_it() {
    let clock = Clock(Instant::now());
    let (zone, now) = (zone(), clock.now(on(6, 8, 0)));
    let mut queue = queue(&["later", "now"]);
    let id = queue.prompts()[0].id;
    queue.due(id, Some(on(6, 9, 0)), false, now, &zone);
    let idle = agent(Phase::Idle, clock.now(on(6, 7, 0)));
    let pane = Pane { agent: Some(&idle), ..Pane::default() };
    assert_eq!(queue.held(&pane, now), None);
    assert_eq!(queue.take(now, &zone).unwrap().0, "now");
    assert_eq!(queue.held(&pane, now), Some(Held::Until(on(6, 9, 0))));
    assert_eq!(queue.take(now, &zone), None);
    let idle = agent(Phase::Idle, clock.now(on(6, 8, 30)));
    let nine = clock.now(on(6, 9, 0));
    assert_eq!(queue.held(&Pane { agent: Some(&idle), ..Pane::default() }, nine), None);
    assert_eq!(queue.held(&Pane { mark: Mark::Failed, ..pane }, nine), Some(Held::Sent));
    // Overterm was closed, or the computer slept.
    let six = Some(Duration::from_secs(5 * 60));
    assert_eq!(queue.take(clock.now(on(6, 9, 5)), &zone), Some(("later".into(), six)));
    // A minute isn't late.
    let mut queue = self::queue(&["a"]);
    let id = queue.prompts()[0].id;
    queue.due(id, Some(on(6, 9, 0)), false, now, &zone);
    assert_eq!(queue.take(clock.now(on(6, 9, 1)), &zone), Some(("a".into(), None)));
    // No time any more.
    let mut queue = self::queue(&["a"]);
    let id = queue.prompts()[0].id;
    queue.due(id, Some(on(9, 9, 0)), true, now, &zone);
    queue.due(id, None, false, now, &zone);
    assert_eq!(queue.take(now, &zone), Some(("a".into(), None)));
}

#[test]
fn every_day_is_at_the_same_time_on_the_wall() {
    let clock = Clock(Instant::now());
    let zone = zone();
    let mut queue = queue(&["notes"]);
    let id = queue.prompts()[0].id;
    let due = |queue: &Queue| queue.prompts()[0].due.unwrap().at;
    // Asked for at ten, for nine: tomorrow.
    queue.due(id, Some(on(6, 9, 0)), true, clock.now(on(6, 10, 0)), &zone);
    assert_eq!(due(&queue), on(7, 9, 0).as_second());
    // Three days asleep: once, and then the day after.
    let (_, late) = queue.take(clock.now(on(10, 9, 30)), &zone).unwrap();
    assert_eq!(late, Some(Duration::from_secs((3 * 24 * 60 + 30) * 60)));
    assert_eq!(due(&queue), on(11, 9, 0).as_second());

    let start = Instant::now();
    let on = |month, day, hour, minute| Now { clock: at(month, day, hour, minute), at: start };
    // The clocks go on by an hour in the night to the 29th of March, from two to three.
    queue.due(id, Some(at(3, 27, 2, 30)), true, on(3, 27, 1, 0), &zone);
    let mut days = Vec::new();
    for day in [27, 28, 29, 30] {
        queue.take(on(3, day, 12, 0), &zone).unwrap();
        days.push(due(&queue));
    }
    let expected = [at(3, 28, 2, 30), at(3, 29, 3, 30), at(3, 30, 2, 30), at(3, 31, 2, 30)];
    assert_eq!(days, expected.map(|it| it.as_second()));
}

#[test]
fn those_with_a_time_are_there_again() {
    let clock = Clock(Instant::now());
    let mut queue = queue(&["plain", "timed"]);
    assert_eq!(queue.kept(), None);
    let id = queue.prompts()[1].id;
    queue.due(id, Some(on(7, 9, 0)), true, clock.now(on(6, 8, 0)), &zone());
    let kept = queue.kept().unwrap();
    let written = serde_json::to_string(&kept).unwrap();
    assert_eq!(
        written,
        format!(
            r#"{{"prompts":[{{"id":2,"text":"timed","due":{{"at":{},"daily":32400}}}}],"is_paused":false}}"#,
            on(7, 9, 0).as_second()
        )
    );
    let read = || serde_json::from_str(&written).unwrap();
    let again = Queue::restored(read(), true);
    assert_eq!((texts(&again), again.is_paused), (vec!["timed"], false));
    assert_eq!(again.prompts()[0].due, queue.prompts()[1].due);
    assert!(Queue::restored(read(), false).is_paused, "another program may run there now");
    let mut lines = Queue::default();
    lines.add_lines("one\ntwo");
    lines.due(1, Some(on(7, 9, 0)), false, clock.now(on(6, 8, 0)), &zone());
    assert_eq!(texts(&Queue::restored(lines.kept().unwrap(), true)), ["one\ntwo"]);
}

#[test]
fn a_prompt_is_typed_with_its_lines_and_sent_when_it_is_there() {
    let before = Screen::new("> ", 80);
    let mut reply = Reply::of("one\ntwo".into(), &before).unwrap();
    assert_eq!(reply.line(), "one\ntwo");
    assert_eq!(reply.look(&before), Next::Look);
    assert_eq!(reply.look(&Screen::new("> one\n  two", 80)), Next::Return);
    let dialog = Screen::new("Do you want to proceed?\n❯ 1. Yes\n  2. No", 80);
    assert!(Reply::of("one".into(), &dialog).is_none());
}

#[test]
fn a_time_in_words() {
    let now = on(6, 8, 0);
    let said = |it| when(it, now, &zone());
    assert_eq!(said(on(6, 9, 5)), "09:05");
    assert_eq!(said(on(7, 9, 0)), "tomorrow 09:00");
    assert_eq!(said(on(9, 19, 0)), "Dec 9 19:00");
    assert_eq!(Held::Until(on(7, 9, 0)).words(now, &zone()), "next at tomorrow 09:00");
}
