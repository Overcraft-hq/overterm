//! When a tab needs the person, and when that is over.

use std::time::{Duration, Instant};

use overterm_agents::attention::{Attention, Counts, Event, Listening, Mark, Source, waited};
use overterm_agents::screen::Screen;

/// A tab nobody looks at, and a clock that goes on by a minute a step.
struct Tab {
    attention: Attention,
    now: Instant,
}

impl Tab {
    fn new() -> Self {
        Self { attention: Attention::default(), now: Instant::now() }
    }

    fn hear(&mut self, event: Event) -> bool {
        self.now += Duration::from_secs(60);
        self.attention.hear(event, Listening::new(false), self.now)
    }

    fn tell(&mut self, from: Source, mark: Mark, words: &str) -> bool {
        self.now += Duration::from_secs(60);
        self.attention.tell(from, mark, words, false, self.now)
    }

    fn says(&self) -> (Mark, Option<&str>) {
        (self.attention.mark(), self.attention.words())
    }
}

fn notification(body: &str) -> Event {
    Event::Notification { title: "Claude".into(), body: body.into() }
}

fn ended(exit_code: i32) -> Event {
    Event::CommandEnded { exit_code: Some(exit_code), ran: Duration::from_secs(60) }
}

#[test]
fn an_answered_question_uncovers_what_nobody_has_seen() {
    let mut tab = Tab::new();
    assert!(tab.tell(Source::Checks, Mark::Failed, "checks failed"));
    assert!(tab.tell(Source::Hook, Mark::Waiting, "Claude asks to run Bash: make"));
    assert_eq!(tab.says(), (Mark::Waiting, Some("Claude asks to run Bash: make")));
    assert!(tab.attention.over(Source::Hook), "it was the tab's word");
    assert_eq!(tab.says(), (Mark::Failed, Some("checks failed")));
    assert!(tab.attention.over(Source::Checks));
    assert!(!tab.attention.needs_you());
    assert!(!tab.attention.over(Source::Checks), "nothing to take back");
}

/// Both are the terminal's: what failed in one pane, and the agent's question in another.
#[test]
fn an_answered_notification_uncovers_a_failure_too() {
    let mut tab = Tab::new();
    assert!(tab.hear(ended(2)));
    assert!(tab.hear(notification("needs your permission")));
    assert_eq!(tab.attention.mark(), Mark::Waiting);
    assert!(!tab.hear(Event::Working(None)), "no news: it was told");
    assert_eq!(tab.says(), (Mark::Failed, Some("Command failed (exit 2)")));
    assert_eq!(tab.attention.waiting_since(), None);
    tab.attention.look();
    assert!(!tab.attention.needs_you());
}

#[test]
fn an_agent_that_goes_on_was_answered() {
    let mut tab = Tab::new();
    tab.hear(notification("needs your permission"));
    tab.tell(Source::Hook, Mark::Waiting, "Claude asks to run Bash: make");
    tab.hear(Event::Working(None));
    assert!(!tab.attention.needs_you());
    assert!(tab.attention.is_working());
}

/// It called a tool of ours, and works until the tool has its answer.
#[test]
fn a_write_waits_while_its_agent_works() {
    for from in [Source::Tool, Source::Terraform, Source::Clipboard] {
        let mut tab = Tab::new();
        assert!(tab.tell(from, Mark::Waiting, "scale api to 0"));
        tab.hear(Event::Working(None));
        assert_eq!(tab.says(), (Mark::Waiting, Some("scale api to 0")), "{from:?}");
        assert!(tab.attention.over(from));
        assert!(!tab.attention.needs_you());
    }
}

#[test]
fn who_looks_at_the_tab_sees_most_of_it() {
    let now = Instant::now();
    for (from, is_marked) in [
        (Source::Terraform, true),
        (Source::Tool, true),
        (Source::Budget, true),
        (Source::LeftBehind, true),
        (Source::Screen, false),
        (Source::Hook, false),
        (Source::Checks, false),
        (Source::Container, false),
        (Source::Run, false),
    ] {
        let mut tab = Attention::default();
        assert!(!tab.tell(from, Mark::Failed, "words", true, now), "{from:?}: he is there");
        assert_eq!(tab.needs_you(), is_marked, "{from:?}");
    }
}

#[test]
fn what_he_has_seen_is_no_news_while_it_is_the_same() {
    let mut tab = Tab::new();
    let asks = Screen::new("Do you want to proceed?\n❯ 1. Yes\n  2. No", 80).asks();
    assert!(tab.attention.read(&asks, false, tab.now));
    assert!(!tab.attention.read(&asks, false, tab.now), "still the same");
    tab.attention.look();
    assert!(!tab.attention.read(&asks, false, tab.now), "he left it there");
    assert!(!tab.attention.needs_you());
    let other = Screen::new("Do you want to run it?\n❯ 1. Yes\n  2. No", 80).asks();
    assert!(tab.attention.read(&other, false, tab.now), "another one");
    // It went, and is asked again.
    tab.attention.look();
    tab.attention.read(&Screen::new("$ ", 80).asks(), false, tab.now);
    assert!(tab.attention.read(&other, false, tab.now));
}

/// He saw it come, and went away from it. Of the others there is nothing to see in the
/// tab, and they are in the Inbox.
#[test]
fn a_question_that_he_left_is_told_when_he_is_gone() {
    let mut tab = Tab::new();
    let asks = Screen::new("Do you want to proceed?\n❯ 1. Yes\n  2. No", 80).asks();
    assert!(!tab.attention.read(&asks, true, tab.now));
    assert!(!tab.attention.needs_you());
    assert!(tab.attention.read(&asks, false, tab.now));

    let mut tab = Tab::new();
    let failed = |tab: &mut Tab, is_visible| {
        tab.attention.tell(Source::Checks, Mark::Failed, "checks failed", is_visible, tab.now)
    };
    assert!(!failed(&mut tab, true));
    assert_eq!(tab.attention.standing(Source::Checks).map(|it| it.0), Some("checks failed"));
    assert!(!failed(&mut tab, false));
}

#[test]
fn a_thing_that_happened_twice_is_news_twice() {
    let mut tab = Tab::new();
    assert!(tab.tell(Source::Container, Mark::Failed, "api exited (1)"));
    tab.attention.look();
    assert!(tab.tell(Source::Container, Mark::Failed, "api exited (1)"));
}

#[test]
fn better_words_are_no_news() {
    for (from, mark, is_news) in [
        (Source::Hook, Mark::Waiting, false),
        (Source::Page, Mark::Failed, false),
        (Source::Disk, Mark::Failed, false),
        (Source::Checks, Mark::Failed, true),
        (Source::Terraform, Mark::Waiting, true),
    ] {
        let mut tab = Tab::new();
        assert!(tab.tell(from, mark, "one"));
        assert_eq!(tab.tell(from, mark, "two"), is_news, "{from:?}");
        assert_eq!(tab.attention.words(), Some("two"));
    }
}

#[test]
fn the_most_urgent_is_said() {
    let mut tab = Tab::new();
    tab.tell(Source::Run, Mark::Done, "plan is done");
    assert!(tab.tell(Source::Container, Mark::Failed, "api exited (1)"));
    assert!(tab.tell(Source::Page, Mark::Failed, "2 errors on the page"), "the newer failure");
    assert_eq!(tab.attention.words(), Some("2 errors on the page"));
    assert!(tab.hear(notification("needs your permission")));
    assert_eq!(tab.attention.from(), None, "its terminal says it");
    assert!(tab.tell(Source::Hook, Mark::Waiting, "Claude asks to run Bash: make"));
    assert!(tab.tell(Source::Terraform, Mark::Waiting, "asks to run terraform apply"));
    assert!(!tab.tell(Source::Hook, Mark::Waiting, "Claude asks"));
    assert_eq!(tab.attention.words(), Some("asks to run terraform apply"));
    // Under it nothing is told but what a cluster says: nobody else will see that.
    assert!(!tab.tell(Source::Checks, Mark::Failed, "checks failed"));
    assert!(tab.tell(Source::Cluster, Mark::Failed, "api: CrashLoopBackOff"));
    // A run that ends well doesn't take a failed one's place.
    let mut tab = Tab::new();
    tab.tell(Source::Run, Mark::Failed, "apply failed");
    assert!(!tab.tell(Source::Run, Mark::Done, "plan is done"));
    assert_eq!(tab.says(), (Mark::Failed, Some("apply failed")));
}

#[test]
fn it_waits_since_the_first_of_them_does() {
    let mut tab = Tab::new();
    tab.tell(Source::Hook, Mark::Waiting, "one");
    let since = tab.attention.waiting_since();
    assert_eq!(since, Some(tab.now));
    tab.tell(Source::Hook, Mark::Waiting, "two");
    tab.tell(Source::Tool, Mark::Waiting, "three");
    assert_eq!(tab.attention.waiting_since(), since);
    tab.attention.over(Source::Hook);
    assert_eq!(tab.attention.waiting_since(), Some(tab.now));
}

#[test]
fn unread_is_what_was_looked_at() {
    let mut tab = Tab::new();
    tab.tell(Source::Checks, Mark::Failed, "checks failed");
    tab.hear(notification("needs you"));
    let since = tab.attention.waiting_since();
    tab.attention.look();
    tab.attention.look();
    assert!(!tab.attention.needs_you());
    tab.attention.mark_unread(tab.now);
    assert_eq!(tab.says(), (Mark::Waiting, Some("Claude — needs you")));
    assert_eq!(tab.attention.waiting_since(), since);

    // One of them was over in the meantime.
    let mut tab = Tab::new();
    tab.tell(Source::Hook, Mark::Waiting, "Claude asks to run Bash: make");
    tab.attention.look();
    tab.attention.over(Source::Hook);
    tab.attention.mark_unread(tab.now);
    assert_eq!(tab.says(), (Mark::Done, Some("Marked as unread")));

    // The tab went on.
    let mut tab = Tab::new();
    tab.tell(Source::Container, Mark::Failed, "api exited (1)");
    tab.attention.look();
    tab.hear(Event::Working(None));
    tab.attention.mark_unread(tab.now);
    assert_eq!(tab.says(), (Mark::Done, Some("Marked as unread")));
    assert!(tab.attention.is_working());

    // What it said while it worked isn't what it does now.
    let mut tab = Tab::new();
    tab.hear(Event::Working(None));
    tab.tell(Source::Container, Mark::Failed, "api exited (1)");
    tab.attention.look();
    tab.attention.hear(Event::Stopped, Listening::new(true), tab.now);
    tab.attention.mark_unread(tab.now);
    assert_eq!(tab.says(), (Mark::Failed, Some("api exited (1)")));
    assert!(!tab.attention.is_working());

    let mut tab = Tab::new();
    tab.hear(ended(2));
    tab.attention.mark_unread(tab.now);
    assert_eq!(tab.attention.mark(), Mark::Failed, "nobody has read it yet");
}

#[test]
fn a_notification_shows_no_password() {
    let mut tab = Tab::new();
    tab.hear(notification("Approval requested: mysql -pmade-up-pw shop"));
    assert_eq!(tab.attention.words(), Some("Claude — Approval requested: mysql -p•••••• shop"));
}

#[test]
fn how_long_and_how_many() {
    for (seconds, words) in [
        (0, "waiting <1 min"),
        (59, "waiting <1 min"),
        (4 * 60 + 59, "waiting 4 min"),
        (125 * 60, "waiting 2 h 5 min"),
        (24 * 3600 - 1, "waiting 23 h 59 min"),
        (3 * 24 * 3600, "waiting 3 d"),
    ] {
        assert_eq!(waited(Duration::from_secs(seconds)), words);
    }
    let counts = |marks: &[Mark]| Counts::of(marks.iter().copied()).words();
    use Mark::{Done, Failed, None, Waiting};
    assert_eq!(
        counts(&[Done, Waiting, None, Failed, Waiting]),
        "2 waiting · 1 failed · 1 finished"
    );
    assert_eq!(counts(&[Done, Done]), "2 finished");
    assert_eq!(counts(&[None]), "Nothing waiting");
}
