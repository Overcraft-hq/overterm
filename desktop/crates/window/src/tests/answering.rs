//! An answer from outside a pane: which keys the agent gets of it. The agent is
//! what the test feeds; one that is a program is in the app's tests.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Task, TestAppContext};
use overterm_agents::card::Agent;
use overterm_agents::question::{Asks, Question};
use overterm_agents::screen::Screen;
use overterm_layout::TabId;

use super::support::Stage;
use crate::{Answered, Moment};

const WORKS: &str = "\x1b[2J\x1b[HWorking on it\r\n";

struct Bench {
    stage: Stage,
    tab: TabId,
}

impl Bench {
    fn new(command: &str, cx: &mut TestAppContext) -> Self {
        let mut stage = Stage::new(cx, 2);
        let tab = stage.ids()[0];
        stage.feed(tab, &format!("\x1b]133;C;cmdline_url={command}\x07"));
        let mut bench = Self { stage, tab };
        bench.pass(1_000);
        bench
    }

    fn columns(&mut self) -> usize {
        let pane = self.stage.pane(self.tab);
        self.stage.cx.update(|_, cx| pane.read(cx).grid().cols.into())
    }

    /// Claude Code's dialog about a command, with that choice marked.
    fn asks(&mut self, command: &str, marked: usize) -> String {
        const CHOICES: [&str; 3] =
            ["Yes", "Yes, and don't ask again for this", "No, tell Claude what to do instead"];
        let line = |(at, it): (usize, &&str)| {
            let mark = if at + 1 == marked { "❯" } else { " " };
            format!(" {mark} {}. {it}\r\n", at + 1)
        };
        let choices: String = CHOICES.iter().enumerate().map(line).collect();
        // By the line across the pane it is known where it begins.
        let across = "─".repeat(self.columns());
        format!(
            "\x1b[2J\x1b[H{across}\r\n Bash command\r\n\r\n   {command}\r\n\r\n \
             Do you want to proceed?\r\n{choices}\r\n Esc to cancel"
        )
    }

    /// What somebody has read off that screen.
    fn question(&mut self, screen: &str) -> Question {
        let text = screen.replace("\x1b[2J\x1b[H", "");
        match Screen::new(&text, self.columns()).asks() {
            Asks::Question(question) => question,
            other => panic!("{other:?}"),
        }
    }

    fn pass(&mut self, milliseconds: u64) {
        self.stage.cx.executor().advance_clock(Duration::from_millis(milliseconds));
        self.stage.cx.run_until_parked();
    }

    fn shows(&mut self, screen: &str) {
        self.stage.feed(self.tab, screen);
    }

    /// What came of it, once something did.
    fn told(&mut self, task: Task<Answered>) -> Rc<RefCell<Option<Answered>>> {
        let told = Rc::new(RefCell::new(None));
        let tell = told.clone();
        let hears = async move |_: &mut gpui::AsyncApp| {
            tell.replace(Some(task.await));
        };
        self.stage.cx.update(|_, cx| cx.spawn(hears).detach());
        self.stage.cx.run_until_parked();
        told
    }

    fn answer(&mut self, question: &Question, number: u8) -> Rc<RefCell<Option<Answered>>> {
        let pane = self.stage.pane_id(self.tab);
        let task = self.stage.update(|it, _, cx| it.answer_agent(pane, question, number, 100, cx));
        self.told(task)
    }

    fn reply(&mut self, words: &str) -> Rc<RefCell<Option<Answered>>> {
        let pane = self.stage.pane_id(self.tab);
        let task = self.stage.update(|it, _, cx| it.reply(pane, words, cx));
        self.told(task)
    }

    fn tell(&mut self, words: &str) -> Rc<RefCell<Option<Answered>>> {
        let pane = self.stage.pane_id(self.tab);
        let task = self.stage.update(|it, _, cx| it.reply_with_lines(pane, words, cx));
        self.told(task)
    }

    /// All that was written to the agent.
    fn keys(&mut self) -> String {
        let pane = self.stage.pane(self.tab);
        self.stage.cx.update(|_, cx| String::from_utf8(pane.read(cx).written()).unwrap())
    }
}

/// Another question may open the moment the first is answered.
#[gpui::test]
fn one_key_for_one_question(cx: &mut TestAppContext) {
    let mut bench = Bench::new("claude", cx);
    let test = bench.asks("make test", 1);
    let known = bench.question(&test);
    bench.shows(&test);
    let told = bench.answer(&known, 3);
    assert_eq!((bench.keys().as_str(), *told.borrow()), ("3", None));
    // The next stands there at once, with a yes marked.
    let next = bench.asks("rm -rf build", 1);
    bench.shows(&next);
    bench.pass(500);
    assert_eq!((bench.keys().as_str(), *told.borrow()), ("3", Some(Answered::Done)));
    bench.pass(5_000);
    assert_eq!(bench.keys(), "3");
}

/// The marked one by Return, and one that its digit only marked by a Return
/// after it.
#[gpui::test]
fn the_return_that_a_list_needs(cx: &mut TestAppContext) {
    let mut bench = Bench::new("claude", cx);
    let test = bench.asks("make test", 1);
    let known = bench.question(&test);
    bench.shows(&test);
    let told = bench.answer(&known, 1);
    assert_eq!(bench.keys(), "\r");
    bench.shows(WORKS);
    bench.pass(500);
    assert_eq!((bench.keys().as_str(), *told.borrow()), ("\r", Some(Answered::Done)));

    bench.shows(&test);
    let told = bench.answer(&known, 3);
    let next = bench.asks("make test", 3);
    bench.shows(&next);
    bench.pass(450);
    assert_eq!((bench.keys().as_str(), *told.borrow()), ("\r3", None), "it may be drawing still");
    bench.pass(450);
    assert_eq!((bench.keys().as_str(), *told.borrow()), ("\r3\r", Some(Answered::Done)));
}

#[gpui::test]
fn nothing_is_pressed_that_wasnt_meant(cx: &mut TestAppContext) {
    let mut bench = Bench::new("claude", cx);
    let test = bench.asks("make test", 1);
    let known = bench.question(&test);
    let says = |told: Rc<RefCell<Option<Answered>>>| told.borrow().unwrap();
    // It asks nothing yet; something else; the same about another command.
    assert_eq!(says(bench.answer(&known, 1)), Answered::Changed);
    let next = bench.asks("make deploy", 1);
    bench.shows(&next);
    assert_eq!(says(bench.answer(&known, 1)), Answered::Changed);
    bench.shows(&test);
    assert_eq!(says(bench.answer(&known, 7)), Answered::Changed);
    // One after the other.
    let first = bench.answer(&known, 3);
    assert_eq!(says(bench.answer(&known, 1)), Answered::Busy);
    assert_eq!((bench.keys().as_str(), *first.borrow()), ("3", None));
    bench.shows(WORKS);
    bench.pass(500);
    assert_eq!(says(first), Answered::Done);
    // Stopped, it would hear it later, whatever it asks then.
    bench.shows(&test);
    let tab = bench.tab;
    bench.stage.update(|it, window, cx| it.suspend(tab, window, cx));
    bench.stage.cx.run_until_parked();
    assert_eq!(says(bench.answer(&known, 1)), Answered::Suspended);
    bench.stage.update(|it, window, cx| it.resume(tab, window, cx));
    // The agent has ended, and its question is still to be read there.
    bench.shows("\x1b]133;D;0\x07");
    assert_eq!(says(bench.answer(&known, 1)), Answered::Gone);
    assert_eq!(says(bench.reply("rm -rf build")), Answered::Gone);
    assert_eq!(bench.keys(), "3");
    // It has its words for each of them.
    for it in [Answered::Changed, Answered::Unseen, Answered::Busy, Answered::Unsent] {
        assert!(it.says().is_some_and(|it| it.ends_with('.')));
    }
    assert_eq!(Answered::Done.says(), None);
}

/// Nobody allows what he wasn't shown.
#[gpui::test]
fn a_yes_needs_all_of_it_shown(cx: &mut TestAppContext) {
    let mut bench = Bench::new("claude", cx);
    let long: String = (0..20).map(|it| format!("echo {it}\r\n   ")).collect();
    let screen = bench.asks(&long, 1);
    bench.shows(&screen);
    let known = bench.question(&screen);
    let lines = known.about.len();
    assert!(lines >= 20);
    let may = |number, shown| known.may_take(number, shown);
    assert_eq!([may(1, 12), may(2, 12), may(3, 0)], [false, false, true]);
    assert_eq!([may(1, lines), may(2, lines)], [true, true]);
    let mut above = known.clone();
    above.begins_above = true;
    assert!(!above.may_take(1, 1_000) && above.may_take(3, 0));
    // By whichever way it comes.
    let pane = bench.stage.pane_id(bench.tab);
    let task = bench.stage.update(|it, _, cx| it.answer_agent(pane, &known, 1, lines - 1, cx));
    assert_eq!(*bench.told(task).borrow(), Some(Answered::Unseen));
    assert_eq!(bench.keys(), "");
}

#[gpui::test]
fn words_are_sent_once_they_are_there(cx: &mut TestAppContext) {
    let mut bench = Bench::new("opencode", cx);
    bench.shows("Which of the two do you mean?\r\n\r\n> ");
    let told = bench.reply("the first\none");
    assert_eq!((bench.keys().as_str(), *told.borrow()), ("the first one", None));
    bench.pass(400);
    assert_eq!(bench.keys(), "the first one", "it hasn't drawn them yet");
    bench.shows("the first one");
    bench.pass(400);
    assert_eq!((bench.keys().as_str(), *told.borrow()), ("the first one\r", Some(Answered::Done)));
    // They never show: a dialog dropped them, and a Return would answer that.
    bench.shows(WORKS);
    let told = bench.reply("the second");
    for _ in 0..20 {
        bench.pass(300);
    }
    assert_eq!(*told.borrow(), Some(Answered::Unsent));
    assert_eq!(bench.keys(), "the first one\rthe second");
    // A dialog that is there already takes none.
    let next = bench.asks("make test", 1);
    bench.shows(&next);
    assert_eq!(*bench.reply("no").borrow(), Some(Answered::Changed));
    assert_eq!(*bench.reply(" \n ").borrow(), Some(Answered::Changed));
}

/// Each of its lines would be one that is sent, where a paste isn't taken as one.
#[gpui::test]
fn lines_go_only_where_a_paste_is_one(cx: &mut TestAppContext) {
    let mut bench = Bench::new("claude", cx);
    bench.shows("> ");
    let words = " the first\r\none\n\n";
    assert_eq!(*bench.tell(words).borrow(), Some(Answered::ByLines));
    assert_eq!(bench.keys(), "");
    bench.shows("\u{1b}[?2004h");
    let told = bench.tell(words);
    let pasted = "\u{1b}[200~the first\none\u{1b}[201~";
    assert_eq!((bench.keys().as_str(), *told.borrow()), (pasted, None));
    bench.shows("the first\r\n  one");
    bench.pass(400);
    assert_eq!((bench.keys(), *told.borrow()), (format!("{pasted}\r"), Some(Answered::Done)));
}

/// Its tab goes to another window while it is on its way, and nobody waits for
/// what comes of it.
#[gpui::test]
fn it_goes_on_whatever_happens_to_the_window(cx: &mut TestAppContext) {
    let mut bench = Bench::new("claude", cx);
    let test = bench.asks("make test", 1);
    bench.shows(&test);
    let (tab, pane) = (bench.tab, bench.stage.pane_id(bench.tab));
    let terminal = bench.stage.pane(tab);
    let known = bench.question(&test);
    drop(bench.stage.update(|it, _, cx| it.answer_agent(pane, &known, 3, 0, cx)));
    let next = bench.asks("make test", 3);
    bench.shows(&next);
    bench.stage.update(|it, window, cx| it.go_to(tab, window, cx));
    bench.stage.cx.dispatch_action(crate::commands::MoveTabOut);
    let takes = bench.stage.host.takes.borrow_mut().pop().unwrap();
    let mut second = Stage::with(super::support::Scripted::colored(true), cx, 0);
    assert!(second.update(|it, window, cx| takes.put_into(it, window, cx)));
    for _ in 0..3 {
        second.cx.executor().advance_clock(Duration::from_millis(450));
        second.cx.run_until_parked();
    }
    assert_eq!(second.cx.update(|_, cx| terminal.read(cx).written()), b"3\r");
    assert!(second.read(|it, _| !it.panes[&pane].is_answered()));
}

/// Told as the words go, and not where nothing is typed.
#[gpui::test]
fn who_keeps_the_checkout_hears_before_a_prompt(cx: &mut TestAppContext) {
    let mut bench = Bench::new("claude", cx);
    let root = if cfg!(windows) { "/C:" } else { "" };
    bench.shows(&format!("\x1b]7;file://localhost{root}/work/shop\x07"));
    let ask = bench.asks("make test", 1);
    bench.shows(&ask);
    let _told = bench.reply("and now the tax");
    assert!(bench.stage.host.moments.borrow().is_empty() && bench.keys().is_empty());
    bench.shows("\x1b[2J\x1b[H────\r\n❯ \r\n────\r\n");
    let _told = bench.reply("and now the tax");
    let moments = bench.stage.host.moments.take();
    let told: Vec<_> = moments.iter().map(|it| (it.0, it.1)).collect();
    let is_typed = !bench.keys().is_empty();
    assert_eq!(told, [(Moment::BeforePrompt, Agent::Claude)], "typed: {is_typed}");
}
