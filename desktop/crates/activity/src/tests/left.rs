//! What an agent leaves running when it ends is said on its tab. Nothing here is
//! a real process.

use overterm_agents::attention::Mark;

use super::verbs::{Desk, OPENS, desk};
use super::*;
use crate::Minds;

/// Of the tabs that were told of: whether the mark was another.
type News = Rc<RefCell<Vec<bool>>>;

/// An agent began in “prices”, and nobody looks at the page.
fn followed(cx: &mut TestAppContext, minds: Minds) -> (Desk, News) {
    let mut it = desk(cx);
    it.cx.simulate_keystrokes(OPENS);
    it.cx.run_until_parked();
    assert!(!it.read(|it| it.is_shown));
    let news = News::default();
    let (reads, hears) = (it.reads.clone(), news.clone());
    let pane = it.pane("pane-b");
    it.cx.update(|_, cx| {
        let told = move |it: crate::Said, _: &mut gpui::App| {
            hears.borrow_mut().push(it.is_marked);
        };
        reads.tells_what_agents_left(move |_| minds, told, cx);
        reads.follows(&pane, "pane-b".into(), move |_| minds, cx);
    });
    it.feed("\x1b]133;C;cmdline_url=claude\x07");
    it.passes(4);
    (it, news)
}

impl Desk {
    pub fn pane(&mut self, tag: &str) -> Entity<TerminalPane> {
        let id = self.hands.tags.borrow().iter().find(|it| &**it.1 == tag).map(|it| *it.0).unwrap();
        let find = |it: &mut Workspace, _: &mut gpui::Window, _: &mut gpui::Context<_>| {
            it.terminals().find(|it| it.1.entity_id() == id).unwrap().1.clone()
        };
        self.window.update(&mut self.cx, find).unwrap()
    }

    pub fn feed(&mut self, bytes: &str) {
        let pane = self.pane("pane-b");
        let feed = |_: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<_>| {
            pane.update(cx, |it, cx| it.feed(bytes.as_bytes(), window, cx));
        };
        self.window.update(&mut self.cx, feed).unwrap();
        self.cx.run_until_parked();
    }

    /// Seconds, with the readings that are due in them.
    pub fn passes(&mut self, seconds: u64) {
        self.computer.advance(Duration::from_secs(seconds));
        for _ in 0..seconds * 4 {
            self.cx.executor().advance_clock(Duration::from_millis(250));
            std::thread::sleep(Duration::from_millis(10));
            self.cx.run_until_parked();
        }
    }

    /// The agent is gone, and its shell has the terminal again.
    fn agent_ends(&mut self) {
        self.computer.remove(1_202);
        self.computer.remove(1_201);
        self.computer.update(1_200, |it| it.process.terminal_group = Some(1_200));
        self.feed("\x1b]133;D;0\x07");
    }

    /// The mark of “prices”, and what is said there.
    pub fn mark(&mut self) -> Option<(Mark, String)> {
        let pane = self.pane("pane-b");
        let read = |it: &mut Workspace, _: &mut gpui::Window, _: &mut gpui::Context<_>| {
            let tab = it.terminals().find(|it| *it.1 == pane).unwrap().0;
            let said = it.attention(tab)?;
            Some((said.mark(), format!("{said:?}")))
        };
        self.window.update(&mut self.cx, read).unwrap()
    }
}

const TELLS: Minds = Minds { looks: true, tells: true };

#[gpui::test]
fn what_an_agent_left_is_said_until_it_ends(cx: &mut TestAppContext) {
    let (mut it, news) = followed(cx, TELLS);
    let begun = it.computer.add(Program::new(1_205, 1, "node").tag("pane-b"));
    assert!(begun.start > 0);
    it.agent_ends();
    it.passes(5);
    let (mark, words) = it.mark().unwrap();
    assert_eq!(mark, Mark::Done);
    assert!(words.contains("Claude finished — left"), "{words}");
    // Who looks at the tab has it before him.
    assert!(news.borrow().is_empty());
    // Nothing was done to them.
    assert_eq!(it.sent(), []);
}

/// Of a tab that isn't in front it is news, until all of it has ended.
#[gpui::test]
fn what_was_left_elsewhere_is_news(cx: &mut TestAppContext) {
    let (mut it, news) = followed(cx, TELLS);
    let first = |it: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<_>| {
        let tab = it.terminals().next().unwrap().0;
        it.go_to(tab, window, cx);
    };
    it.window.update(&mut it.cx, first).unwrap();
    it.agent_ends();
    it.passes(5);
    assert_eq!(news.borrow().len(), 1);
    assert_eq!(it.mark().unwrap().0, Mark::Done);
    // The page is opened, which reads, and the worker is there no more.
    it.computer.remove(1_300);
    it.cx.simulate_keystrokes(OPENS);
    it.until(|it| !it.mark().unwrap().1.contains("Claude finished"));
}

#[gpui::test]
fn nobody_is_told_who_doesnt_want_it(cx: &mut TestAppContext) {
    let (mut it, news) = followed(cx, Minds { looks: true, tells: false });
    it.agent_ends();
    it.passes(5);
    assert_eq!(it.mark().map(|it| it.0).unwrap_or_default(), Mark::default());
    assert!(news.borrow().is_empty());
}

/// It has ended with all that it began.
#[gpui::test]
fn an_agent_that_left_nothing_says_nothing(cx: &mut TestAppContext) {
    let (mut it, news) = followed(cx, TELLS);
    it.computer.remove(1_300);
    it.agent_ends();
    it.passes(5);
    assert!(news.borrow().is_empty());
}
