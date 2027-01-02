//! "Tell me when". Nothing here is a real process.

use overterm_activity::sockets::Protocol;
use overterm_activity::watch::Wait;
use overterm_agents::attention::Mark;
use overterm_window::AskPanel;

use super::verbs::{Desk, OPENS, desk};
use super::*;

/// Of the tabs that were told of.
type News = Rc<RefCell<Vec<crate::Said>>>;

impl Desk {
    fn tells(&mut self, is_on: Rc<std::cell::Cell<bool>>) -> News {
        let news = News::default();
        let (reads, hears) = (self.reads.clone(), news.clone());
        self.cx.update(|_, cx| {
            let told = move |it: crate::Said, _: &mut gpui::App| hears.borrow_mut().push(it);
            reads.tells_what_came_true(move |_| is_on.get(), told, cx);
        });
        news
    }

    fn waits_for(&mut self) -> Vec<String> {
        let watching = self.reads.watching.clone();
        watching.read_with(&self.cx, |it, _| it.all().iter().map(|it| it.wait.said()).collect())
    }

    fn corner_says(&mut self) -> Option<String> {
        let read = |it: &Workspace, _: &gpui::App| it.corner_words().map(|it| it.to_string());
        self.window.read_with(&self.cx, read).unwrap()
    }

    fn goes_to_tab(&mut self, at: usize) {
        let go = |it: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<_>| {
            let tab = it.tabs().iter().nth(at).unwrap().id;
            it.go_to(tab, window, cx);
        };
        self.window.update(&mut self.cx, go).unwrap();
        self.cx.run_until_parked();
    }

    fn commands(&mut self, id: &'static str) {
        self.cx.dispatch_action(AskPanel(id));
        self.cx.run_until_parked();
    }
}

fn on() -> Rc<std::cell::Cell<bool>> {
    Rc::new(std::cell::Cell::new(true))
}

/// Said once, on the tab it was asked in, also while nobody looks at the page.
#[gpui::test]
fn a_process_that_ends_is_said_on_its_tab(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let news = it.tells(on());
    let wait = it.read(|page| {
        let row = page.census().unwrap().row(page.census_id(1_202)).unwrap();
        let name = Title::masked(row.name(), &Bullets);
        (Wait::Ends { id: row.id(), name }, row.tab)
    });
    it.page.update(&mut it.cx, |it, cx| it.wait_for(wait.0.clone(), wait.1, cx));
    it.until(|it| it.waits_for().len() == 1);
    it.until(|it| it.done().starts_with("Waiting for “cargo” (pid 1202) to end"));
    // The same again isn't watched twice, and that is said.
    it.page.update(&mut it.cx, |it, cx| it.wait_for(wait.0, wait.1, cx));
    it.until(|it| it.said().is_some_and(|it| it == "Already watched."));
    it.cx.simulate_keystrokes(OPENS);
    it.goes_to_tab(0);
    it.passes(16);
    assert!(news.borrow().is_empty());
    it.computer.remove(1_202);
    it.passes(16);
    it.until(|it| it.waits_for().is_empty());
    assert_eq!(news.borrow().len(), 1);
    let (mark, words) = it.mark().unwrap();
    assert_eq!(mark, Mark::Done);
    assert!(words.contains("(pid 1202) ended"), "{words}");
    // Nobody waits any more, so nothing is read.
    it.passes(2);
    let read = |it: &mut Desk| {
        let readings = it.reads.readings.clone();
        readings.read_with(&it.cx, |it, _| it.sampler().latest().map(|it| it.number))
    };
    let last = read(&mut it);
    it.passes(20);
    assert_eq!(read(&mut it), last);
    assert_eq!(it.sent(), []);
}

/// A port that is typed, from a tab: said in the corner there, and opened.
#[gpui::test]
fn a_port_that_listens_is_opened(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.tells(on());
    it.cx.simulate_keystrokes(OPENS);
    it.commands("activity.watchOpens");
    it.cx.simulate_input("acme");
    it.cx.simulate_keystrokes("enter");
    it.until(|it| it.why().is_some());
    assert!(it.why().unwrap().starts_with("“acme” isn’t a port"));
    it.cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    it.cx.simulate_input("3000");
    it.cx.simulate_keystrokes("enter");
    it.until(|it| it.typed().is_none());
    assert_eq!(it.waits_for(), [":3000 to listen, then open it"]);
    assert_eq!(it.corner_says().unwrap(), "For :3000 to listen, then open it");
    assert!(it.cx.opened_url().is_none());
    it.computer.add(Program::new(1_500, 1_100, "acme-api").listens("127.0.0.1", 3_000));
    it.passes(16);
    it.until(|it| it.cx.opened_url().is_some());
    assert_eq!(it.cx.opened_url().unwrap(), "http://localhost:3000");
    assert!(it.waits_for().is_empty());
}

/// One that is free already isn't waited for: another user's holder isn't seen.
#[gpui::test]
fn why_nothing_is_waited_for_is_said(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.commands("activity.watchFrees");
    it.cx.simulate_input("4999");
    it.cx.simulate_keystrokes("enter");
    it.until(|it| it.why().is_some());
    assert!(it.why().unwrap().starts_with("Nothing of yours listens on :4999 now."));
    it.cx.simulate_keystrokes("escape");
    assert!(it.typed().is_none() && it.waits_for().is_empty());
}

#[gpui::test]
fn with_activity_off_nothing_is_waited_for(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let is_on = on();
    let news = it.tells(is_on.clone());
    let wait = Wait::Frees { port: 5_173, protocol: Protocol::Tcp };
    it.page.update(&mut it.cx, |it, cx| it.wait_for(wait, None, cx));
    it.until(|it| it.waits_for() == [":5173 to be free"]);
    is_on.set(false);
    it.passes(6);
    it.until(|it| it.waits_for().is_empty());
    it.computer.remove(1_102);
    it.passes(16);
    assert!(news.borrow().is_empty() && it.corner_says().is_none());
}
