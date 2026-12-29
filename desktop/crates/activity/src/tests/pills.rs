//! The ports in a pane's bar. Nothing here is a real process.

use gpui::WindowVisibility;
use overterm_activity::signal::Signal;
use overterm_activity::sockets::Protocol;
use overterm_window::{Shade, WordIs};

use super::verbs::{Desk, OPENS, desk};
use super::*;
use crate::Link;

/// Its bars say their ports, and nobody looks at the page.
fn barred(cx: &mut TestAppContext) -> Desk {
    let mut it = desk(cx);
    it.cx.simulate_keystrokes(OPENS);
    let reads = it.reads.clone();
    let follows = |_: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<_>| {
        reads.follows_ports(window, |_| Duration::from_millis(250), cx);
    };
    it.window.update(&mut it.cx, follows).unwrap();
    it.go("pane-a");
    it
}

impl Desk {
    fn go(&mut self, tag: &str) {
        let pane = self.pane(tag);
        let go = |it: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<_>| {
            let tab = it.terminals().find(|it| *it.1 == pane).unwrap().0;
            it.go_to(tab, window, cx);
        };
        self.window.update(&mut self.cx, go).unwrap();
        self.cx.run_until_parked();
    }

    fn words(&mut self, tag: &str) -> Vec<(String, WordIs)> {
        let (pane, reads) = (self.pane(tag), self.reads.clone());
        let words = self.cx.update(|_, cx| reads.port_words(&pane, cx));
        words.into_iter().map(|it| (it.word.to_string(), it.is)).collect()
    }

    /// The menu of the last word in the bar.
    fn bar_menu(&mut self) -> Vec<String> {
        self.click(Modifiers::none());
        self.window.update(&mut self.cx, |it, _, cx| it.menu_labels(cx)).unwrap().unwrap()
    }

    fn click(&mut self, held: Modifiers) {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let at = self.cx.debug_bounds("said in the bar").unwrap().center();
        self.cx.simulate_click(at, held);
        self.cx.run_until_parked();
    }

    fn lasts(&mut self, seconds: u64) {
        self.cx.executor().advance_clock(Duration::from_secs(seconds));
        self.cx.run_until_parked();
    }
}

fn good(word: &str) -> (String, WordIs) {
    (word.to_owned(), WordIs::Pill(Shade::Good))
}

#[gpui::test]
fn the_tab_in_front_is_read_while_it_is_seen(cx: &mut TestAppContext) {
    let mut it = barred(cx);
    it.until(|it| it.words("pane-a") == [good(":5173")]);
    it.go("pane-b");
    it.until(|it| it.words("pane-b") == [good(":8080")]);
    let is_read =
        |it: &mut Desk| it.reads.readings.read_with(&it.cx, |it, _| it.sampler().is_running());
    assert!(is_read(&mut it));
    let window = it.window.into();
    it.cx.cx.simulate_window_visibility_change(window, WindowVisibility::Hidden);
    // Nobody wants a reading now; the sampler's thread sees that once it is
    // done with the one it may be in the middle of.
    it.until(|it| !is_read(it));
    it.computer.remove(1_300);
    it.cx.cx.simulate_window_visibility_change(window, WindowVisibility::Visible);
    it.until(|it| it.words("pane-b").is_empty());
}

#[gpui::test]
fn a_port_is_freed_from_its_bar(cx: &mut TestAppContext) {
    let mut it = barred(cx);
    it.until(|it| it.words("pane-a") == [good(":5173")]);
    let lines = [
        "Open 127.0.0.1:5173",
        "Copy URL",
        "New API Request to :5173",
        "Free :5173…",
        "Show in Activity",
    ];
    assert_eq!(it.bar_menu(), lines);
    it.cx.simulate_keystrokes("down down down down enter");
    // The pane's foreground job, whose terminal is asked: over the tab.
    assert_eq!(it.question(), "Interrupt “node” (pid 1102)?");
    assert!(!it.read(|it| it.is_shown));
    it.answer("say yes");
    it.until(|it| it.written("pane-a") == "\x03");
    assert_eq!(it.sent(), []);
    let freeing = (":5173 freeing…".to_owned(), WordIs::Pill(Shade::Waits));
    it.until(|it| it.words("pane-a") == [freeing.clone()]);
    it.computer.remove(1_102);
    let free = (":5173 is free".to_owned(), WordIs::Told(Shade::Good));
    it.until(|it| {
        it.computer.advance(Duration::from_millis(100));
        it.cx.executor().advance_clock(Duration::from_millis(100));
        it.words("pane-a") == [free.clone()]
    });
    it.lasts(7);
    assert_eq!(it.words("pane-a"), []);
}

/// Who took its number is nobody's who is asked about.
#[gpui::test]
fn one_that_ended_is_said_to_have(cx: &mut TestAppContext) {
    let mut it = barred(cx);
    it.go("pane-b");
    it.until(|it| it.words("pane-b") == [good(":8080")]);
    let listed = it.reads.pills.read_with(&it.cx, |it, _| it.listed("pane-b", 8_080));
    it.computer.remove(1_300);
    it.page.update_in(&mut it.cx, |it, window, cx| {
        it.free_in_pane("pane-b".into(), listed, window, cx);
    });
    let (title, why) = it.told();
    assert_eq!(title, "“worker” on :8080 has ended");
    assert_eq!(why, "Nothing was asked, nothing sent.");
    assert_eq!(it.sent(), []);
}

#[gpui::test]
fn many_are_behind_one_word(cx: &mut TestAppContext) {
    let mut it = barred(cx);
    for (at, port) in [3_000, 3_001, 3_002].into_iter().enumerate() {
        let server = Program::new(1_110 + at as u32, 1_100, "node").on(3);
        it.computer.add(server.listens("0.0.0.0", port));
    }
    let more = ("+2".to_owned(), WordIs::Pill(Shade::Quiet));
    it.until(|it| it.words("pane-a") == [good(":3000"), good(":3001"), more.clone()]);
    assert_eq!(it.bar_menu(), [":3002 node", ":5173 node"]);
    it.cx.simulate_keystrokes("escape");
    // One that is being freed is to be seen.
    it.reads.pills.update(&mut it.cx, |it, cx| {
        let words = ":5173 freeing…".to_owned();
        it.frees((5_173, Protocol::Tcp), words, Shade::Waits, Duration::ZERO, cx);
    });
    let words: Vec<_> = it.words("pane-a").into_iter().map(|it| it.0).collect();
    assert_eq!(words, [":3000", ":5173 freeing…", "+2"]);
}

/// With ⌘ or Ctrl its address opens, and no menu.
#[gpui::test]
fn its_address_opens_at_once(cx: &mut TestAppContext) {
    let mut it = barred(cx);
    it.until(|it| it.words("pane-a") == [good(":5173")]);
    let held = if cfg!(target_os = "macos") { Modifiers::command() } else { Modifiers::control() };
    it.click(held);
    assert_eq!(it.cx.opened_url().as_deref(), Some("http://127.0.0.1:5173"));
    let menu = it.window.update(&mut it.cx, |it, _, cx| it.menu_labels(cx)).unwrap();
    assert_eq!(menu, None);
}

/// From elsewhere to the port on the page, which is asked about there.
#[gpui::test]
fn a_link_asks_to_free_it(cx: &mut TestAppContext) {
    let mut it = barred(cx);
    let link = Link::Free { port: 8_080, protocol: Protocol::Tcp, tab: None };
    it.cx.update(|window, cx| crate::show(link, window, cx));
    assert!(it.question().contains("“worker” (pid 1300)"));
    assert!(it.read(|it| it.is_shown));
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    assert_eq!(it.sent(), [overterm_activity::made::Done::Sent(1_300, Signal::Terminate)]);
}

/// What a tab lists is freed over that tab, by the pane that has it.
#[gpui::test]
fn a_tabs_port_is_freed_over_it(cx: &mut TestAppContext) {
    let mut it = barred(cx);
    it.until(|it| it.words("pane-a") == [good(":5173")]);
    let context = it.reads.readings.read_with(&it.cx, |it, _| it.sampler().context());
    let tab = context.pane("pane-a").unwrap().tab;
    it.cx.update(|window, cx| crate::free(5_173, Protocol::Tcp, tab, window, cx));
    assert_eq!(it.question(), "Interrupt “node” (pid 1102)?");
    assert!(!it.read(|it| it.is_shown));
    it.answer("say no");
    it.rest();
    assert_eq!((it.written("pane-a").as_str(), it.sent()), ("", vec![]));
}
