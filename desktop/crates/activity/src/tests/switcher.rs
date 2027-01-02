//! The switcher over a tab. Nothing here is a real process.

use overterm_activity::list::Scope;
use overterm_activity::made::Done;
use overterm_activity::signal::Signal;
use overterm_window::AskPanel;

use super::verbs::{Desk, OPENS, desk};
use super::*;
use crate::switcher::Switcher;

const KEY: &str = if cfg!(target_os = "macos") { "ctrl-cmd-a" } else { "ctrl-shift-g a" };

impl Desk {
    fn switcher(&mut self) -> Option<Entity<Switcher>> {
        let view = self.window.read_with(&self.cx, |it, _| it.laid_over().cloned()).unwrap();
        view.and_then(|it| it.downcast().ok())
    }

    /// Its lines as they stand, the marked one with a sign.
    fn lines(&mut self) -> Vec<String> {
        self.switcher().map_or_else(Vec::new, |it| it.read_with(&self.cx, |it, cx| it.lines(cx)))
    }

    fn page_shows(&self) -> bool {
        self.page.read_with(&self.cx, |it, _| it.is_shown)
    }
}

/// In front is a tab, and the switcher over it.
fn over_a_tab(cx: &mut TestAppContext) -> Desk {
    let mut it = desk(cx);
    it.cx.simulate_keystrokes(OPENS);
    assert!(!it.page_shows());
    it.cx.simulate_keystrokes(KEY);
    it.until(|it| it.lines().len() > 1);
    it
}

#[gpui::test]
fn it_goes_to_a_port_and_to_a_process(cx: &mut TestAppContext) {
    let mut it = over_a_tab(cx);
    let lines = it.lines();
    assert_eq!(lines[..2], ["> :5173 node", ":8080 worker"]);
    it.cx.simulate_input("80");
    assert_eq!(it.lines(), ["> :8080 worker"]);
    it.cx.simulate_keystrokes("enter");
    it.until(|it| {
        it.read(|it| {
            let at = it.part().listing.chosen.single();
            at.and_then(|at| it.port(at)).is_some_and(|it| it.port == 8_080)
        })
    });
    assert!(it.page_shows() && it.switcher().is_none());
    // Over the page as well; and what it lists is there once there are rates.
    it.cx.simulate_keystrokes(KEY);
    it.until(|it| {
        // All the time: any two readings are to see it at work.
        it.computer.work(1_102, Duration::from_millis(4));
        it.computer.advance(Duration::from_millis(5));
        it.lines().iter().any(|it| it == "node")
    });
    it.cx.simulate_input("pid 1102");
    it.cx.simulate_keystrokes("enter");
    it.until(|it| it.read(|it| it.chosen().iter().any(|it| it.pid == 1_102)));
    assert!(matches!(it.read(|it| it.part().scope.clone()), Scope::Tab(_)));
}

#[gpui::test]
fn escape_empties_and_then_closes_it(cx: &mut TestAppContext) {
    let mut it = over_a_tab(cx);
    it.cx.simulate_input("5173");
    it.cx.simulate_keystrokes("escape");
    assert_eq!(it.lines()[1], ":8080 worker");
    it.cx.simulate_keystrokes("down up down");
    assert_eq!(it.lines()[1], "> :8080 worker");
    it.cx.simulate_keystrokes("escape");
    assert!(it.switcher().is_none() && !it.page_shows());
    it.cx.simulate_keystrokes(KEY);
    assert!(it.switcher().is_some());
    it.cx.simulate_keystrokes(KEY);
    assert!(it.switcher().is_none());
    assert_eq!(it.sent(), []);
}

/// It is asked about over the tab, as on the page, and refused there too.
#[gpui::test]
fn a_port_is_freed_without_the_page(cx: &mut TestAppContext) {
    let mut it = over_a_tab(cx);
    it.computer.end_when_asked(false);
    it.cx.simulate_input("8080");
    it.cx.simulate_keystrokes("shift-enter");
    let title = it.question();
    assert!(title.contains("worker"), "{title}");
    assert_eq!(it.sent(), []);
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    assert_eq!(it.sent()[0], Done::Sent(1_300, Signal::Terminate));
    it.until(|it| {
        it.cx.executor().advance_clock(Duration::from_secs(1));
        it.cx.has_pending_prompt()
    });
    let (title, why) = it.told();
    assert_eq!(title, "It was asked to stop");
    assert!(why.contains("8080"), "{why}");
    it.cx.simulate_prompt_answer("OK");
    assert!(!it.page_shows());

    // What isn't done is said in a box: the page isn't there to say it.
    let daemon = Program::new(300, 1, "acme-daemon");
    it.computer.add(daemon.listens("0.0.0.0", 7_000));
    it.cx.dispatch_action(AskPanel("activity.freePort"));
    it.until(|it| it.lines().iter().any(|it| it.contains(":7000")));
    assert!(it.lines().iter().all(|it| it.contains(':')), "only ports");
    it.cx.simulate_input("7000");
    it.computer.remove(300);
    it.cx.simulate_keystrokes("enter");
    let (title, why) = it.told();
    assert_eq!(title, "It wasn’t done");
    assert!(why.contains("7000"), "{why}");
    assert!(!it.page_shows());
}

/// The ports for a list of everything, with the page never shown: each leads to its row.
#[gpui::test]
fn the_ports_are_said_when_asked(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.cx.simulate_keystrokes(OPENS);
    assert!(!it.page_shows());
    let mut rows = it.window.update(&mut it.cx, |it, window, cx| it.ask_rows(window, cx)).unwrap();
    let reading = rows.reading.pop().unwrap();
    let ports = it.cx.foreground_executor().block_test(reading);
    let titles: Vec<&str> = ports.iter().map(|it| &*it.title).collect();
    assert_eq!(titles[..2], [":5173 node", ":8080 worker"]);
    assert!(ports.iter().all(|it| it.kind == overterm_window::RowKind::Port));
    assert!(!it.page_shows());
    it.cx.update(|window, cx| ports[1].run(window, cx));
    it.until(|it| {
        it.read(|it| {
            let at = it.part().listing.chosen.single();
            at.and_then(|at| it.port(at)).is_some_and(|it| it.port == 8_080)
        })
    });
}
