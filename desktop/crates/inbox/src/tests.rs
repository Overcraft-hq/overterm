//! Windows whose terminals have no programs: the agents are what is fed.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ghostty_config::Action;
use gpui::{
    App, Context, Entity, Focusable as _, Modifiers, MouseButton, TestAppContext,
    VisualTestContext, Window, WindowHandle, point, px, size,
};
use overterm_agents::attention::{Mark, Source};
use overterm_agents::inbox::Answer;
use overterm_layout::TabId;
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace};

use crate::list::{INBOX, List};
use crate::{Inbox, list};

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

/// What the window asks of the app, with nothing of it but the list.
pub struct Scripted {
    pub settings: TerminalSettings,
    pub list: std::cell::RefCell<Option<Entity<List>>>,
    /// The tabs whose leftovers were to be shown.
    shown: Rc<std::cell::RefCell<Vec<TabId>>>,
    /// Those of whose failure an agent was to be asked.
    asked: Rc<std::cell::RefCell<Vec<TabId>>>,
    /// Those whose CI's log was to be shown, or mended by an agent.
    mended: Rc<std::cell::RefCell<Vec<(&'static str, TabId)>>>,
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        TerminalPane::scripted(self.settings.clone(), window, cx).map_err(|it| it.to_string())
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, _: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let shown = self.shown.clone();
        let asked = self.asked.clone();
        let (logs, fixes) = (self.mended.clone(), self.mended.clone());
        let inbox = Inbox::showing(move |tab, _, _| shown.borrow_mut().push(tab), cx)
            .asking(move |tab, _, _| asked.borrow_mut().push(tab), cx)
            .mending(
                move |tab, _, _| logs.borrow_mut().push(("log", tab)),
                move |tab, _, _| fixes.borrow_mut().push(("fix", tab)),
                cx,
            );
        self.list.replace(Some(inbox.0.clone()));
        vec![Rc::new(inbox)]
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

pub fn claude_asks(about: &[&str], marked: usize, columns: usize) -> String {
    const CHOICES: [&str; 3] =
        ["Yes", "Yes, and don't ask again for this", "No, tell Claude what to do instead"];
    let line = |(at, it): (usize, &&str)| {
        let mark = if at + 1 == marked { "❯" } else { " " };
        format!(" {mark} {}. {it}\r\n", at + 1)
    };
    let choices: String = CHOICES.iter().enumerate().map(line).collect();
    let about: String = about.iter().map(|it| format!("   {it}\r\n")).collect();
    let across = "─".repeat(columns);
    format!(
        "\x1b[2J\x1b[H{across}\r\n Bash command\r\n\r\n{about}\r\n Do you want to proceed?\r\n\
         {choices}\r\n Esc to cancel"
    )
}

const SIZE: f32 = 13.;

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    host: Rc<Scripted>,
}

impl Stage {
    fn new(cx: &mut TestAppContext, tabs: usize) -> Self {
        let host = Rc::new(Scripted {
            // One size everywhere: the systems' own differ, and with it how many lines fit.
            settings: TerminalSettings { font_size: SIZE, ..TerminalSettings::default() },
            list: std::cell::RefCell::default(),
            shown: Rc::default(),
            asked: Rc::default(),
            mended: Rc::default(),
        });
        let made = host.clone();
        let window = cx.open_window(size(px(1_300.), px(700.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&INBOX], cx);
            window.activate_window();
        });
        let mut stage = Self { cx, window, host };
        for at in 1..=tabs {
            let id = stage.update(|it, window, cx| it.new_tab(window, cx));
            stage.feed(id, &format!("\x1b]0;tab {at}\x07"));
        }
        stage.cx.run_until_parked();
        stage
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        self.window.update(&mut self.cx, update).unwrap()
    }

    fn list(&self) -> Entity<List> {
        self.host.list.borrow().clone().unwrap()
    }

    fn ids(&mut self) -> Vec<TabId> {
        self.update(|it, _, _| it.tabs().iter().map(|it| it.id).collect())
    }

    fn terminal(&mut self, tab: TabId) -> Entity<TerminalPane> {
        self.update(|it, _, _| {
            it.terminals().find(|it| it.0 == tab).map(|it| it.1.clone()).unwrap()
        })
    }

    fn feed(&mut self, tab: TabId, bytes: &str) {
        let terminal = self.terminal(tab);
        self.update(|_, window, cx| {
            terminal.update(cx, |it, cx| it.feed(bytes.as_bytes(), window, cx));
        });
        self.cx.run_until_parked();
    }

    fn keys(&mut self, tab: TabId) -> String {
        let terminal = self.terminal(tab);
        self.update(|_, _, cx| String::from_utf8(terminal.read(cx).written()).unwrap())
    }

    fn pass(&mut self, milliseconds: u64) {
        for _ in 0..milliseconds.div_ceil(250) {
            self.cx.executor().advance_clock(Duration::from_millis(250));
            self.cx.run_until_parked();
        }
    }

    /// An agent that asks about these lines.
    fn asks(&mut self, tab: TabId, about: &[&str]) {
        self.feed(tab, "\x1b]133;C;cmdline_url=claude\x07");
        self.pass(1_000);
        self.ask_again(tab, about);
        let pane = self.update(|it, _, _| it.tabs().get(tab).unwrap().focused);
        self.update(|it, window, cx| {
            it.tell(pane, Source::Hook, Mark::Waiting, "Bash: make test", window, cx);
        });
        self.cx.run_until_parked();
    }

    fn ask_again(&mut self, tab: TabId, about: &[&str]) {
        let terminal = self.terminal(tab);
        let columns = self.update(|_, _, cx| terminal.read(cx).grid().cols);
        self.feed(tab, &claude_asks(about, 1, columns.into()));
    }

    fn show(&mut self) {
        self.cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-i"
        } else {
            "ctrl-shift-x i"
        });
        self.pass(500);
    }

    /// Each card by its headline.
    fn cards(&mut self) -> Vec<String> {
        self.cx.run_until_parked();
        let list = self.list();
        self.cx
            .read(|cx| list.read(cx).cards.cards().iter().map(|it| it.headline.clone()).collect())
    }

    fn says(&mut self, tab: TabId) -> Option<&'static str> {
        let list = self.list();
        self.cx.read(|cx| {
            let beside = list.read(cx).beside.get(&tab)?;
            beside.asked.as_ref().map_or(beside.says, |it| it.0.read(cx).says())
        })
    }

    fn has_keyboard(&mut self) -> bool {
        let list = self.list();
        self.cx.update(|window, cx| list.read(cx).focus.contains_focused(window, cx))
    }

    fn click(&mut self, name: String) {
        // GPUI knows an element by a word that stays.
        let name: &'static str = name.leak();
        let at = self.cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}")).center();
        self.cx.simulate_mouse_move(at, None::<MouseButton>, Modifiers::none());
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn what_waits_first_and_answered_by_its_keys(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    stage.asks(ids[0], &["make test"]);
    stage.pass(5_000);
    stage.asks(ids[1], &["make deploy"]);
    stage.feed(ids[2], "\x1b]9;4;2;0\x07");
    // Nobody looks: nothing is read, and no window is followed.
    let list = stage.list();
    assert!(stage.cx.read(|cx| list.read(cx).cards.cards().is_empty()));
    stage.show();
    assert!(stage.has_keyboard());
    assert_eq!(
        stage.cards(),
        ["tab 1 wants to proceed", "tab 2 wants to proceed", "tab 3 — Failed"]
    );
    // The first is highlighted; no by its key.
    stage.cx.simulate_keystrokes("backspace");
    stage.pass(500);
    assert_eq!((stage.keys(ids[0]), stage.keys(ids[1])), ("3".into(), "".into()));
    stage.feed(ids[0], "\x1b[2J\x1b[H\x1b]9;4;3;0\x07");
    stage.pass(500);
    assert_eq!(stage.cards(), ["tab 2 wants to proceed", "tab 3 — Failed"]);
    // Another waits still: the keys stay here. Then the tab has them.
    assert!(stage.has_keyboard());
    stage.cx.simulate_keystrokes("a");
    stage.pass(500);
    assert_eq!(stage.keys(ids[1]), "2");
    // Its mark hasn't moved: the agent may not have read the key yet.
    assert!(stage.has_keyboard());
    stage.feed(ids[1], "\x1b[2J\x1b[H\x1b]9;4;3;0\x07");
    stage.pass(500);
    assert!(!stage.has_keyboard());
    // What is over is let go of.
    stage.show();
    assert_eq!(stage.cards(), ["tab 3 — Failed"]);
    stage.cx.simulate_keystrokes("x");
    stage.pass(500);
    assert!(stage.cards().is_empty());
    let needs = |it: &mut Workspace| it.tabs().iter().any(|it| it.activity.needs_attention());
    assert!(!stage.update(|it, _, _| needs(it)));
    // Put away, it reads nothing.
    stage.cx.simulate_keystrokes("escape");
    stage.cx.run_until_parked();
    assert!(!stage.update(|it, _, _| it.shown_aside().is_some()));
    stage.ask_again(ids[0], &["make clean"]);
    stage.pass(5_000);
    assert!(stage.cards().is_empty());
}

/// Nobody allows what he wasn't shown: Return opens what is missing, and is a yes
/// once every line was in sight.
#[gpui::test]
fn a_yes_once_all_of_it_was_in_sight(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    let lines: Vec<String> = (0..60).map(|it| format!("echo {it}")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    // More than its screen has: how it begins isn't there.
    stage.asks(tab, &lines);
    stage.show();
    let begins_above = |stage: &mut Stage| {
        let list = stage.list();
        stage.cx.read(|cx| match &list.read(cx).cards.cards()[0].answer {
            Answer::Question(it) => (it.begins_above, it.about.len()),
            other => panic!("{other:?}"),
        })
    };
    assert!(begins_above(&mut stage).0);
    stage.cx.simulate_keystrokes("enter");
    stage.pass(1_000);
    assert_eq!(stage.keys(tab), "");
    assert!(stage.says(tab).unwrap().contains("allow it in its tab"));

    // As much as the screen has, and more than the card shows at first.
    stage.ask_again(tab, &lines[..20]);
    stage.pass(2_000);
    assert_eq!(begins_above(&mut stage), (false, 20));
    let shown = |stage: &mut Stage| {
        let list = stage.list();
        stage.cx.read(|cx| {
            let asked = list.read(cx).beside[&tab].asked.as_ref();
            asked.map(|it| it.0.read(cx).shown()).unwrap()
        })
    };
    assert_eq!(shown(&mut stage), list::FIRST);
    stage.click(format!("choice {} 1", tab.number()));
    stage.pass(500);
    assert_eq!(stage.keys(tab), "");
    assert!(stage.says(tab).unwrap().starts_with("Read all of it first"));
    // That has opened it, and there is room for all of it.
    assert_eq!(shown(&mut stage), 20);
    stage.click(format!("choice {} 1", tab.number()));
    stage.pass(500);
    assert_eq!((stage.keys(tab).as_str(), stage.says(tab)), ("\r", None));
}

/// It scrolls: what is under the edge wasn't seen.
#[gpui::test]
fn what_is_scrolled_away_wasnt_seen(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    let lines: Vec<String> = (0..20).map(|it| format!("echo {it}")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    stage.asks(tab, &lines);
    stage.show();
    stage.cx.simulate_resize(size(px(1_300.), px(320.)));
    stage.pass(500);
    stage.click(format!("more {}", tab.number()));
    let shown = |stage: &mut Stage| {
        let list = stage.list();
        stage.cx.read(|cx| {
            let asked = list.read(cx).beside[&tab].asked.as_ref();
            asked.map(|it| it.0.read(cx).shown()).unwrap()
        })
    };
    let first = shown(&mut stage);
    assert!(first < 20, "{first}");
    stage.cx.simulate_keystrokes("enter");
    stage.pass(500);
    assert_eq!(stage.keys(tab), "");
    let list = stage.list();
    for _ in 0..60 {
        stage.cx.update(|_, cx| {
            list.update(cx, |it, cx| {
                let to = it.scroll.offset() - point(px(0.), px(20.));
                it.scroll.set_offset(to);
                cx.notify();
            });
        });
        stage.cx.run_until_parked();
    }
    assert_eq!(shown(&mut stage), 20);
    stage.cx.simulate_keystrokes("enter");
    stage.pass(500);
    assert_eq!(stage.keys(tab), "\r");
}

/// It was answered in its tab, and asks about something else by now.
#[gpui::test]
fn a_question_that_changed_is_said_and_shown(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    stage.asks(tab, &["make test"]);
    stage.show();
    // Before the list has looked again.
    stage.ask_again(tab, &["rm -rf build"]);
    stage.cx.simulate_keystrokes("enter");
    stage.cx.run_until_parked();
    assert_eq!(stage.keys(tab), "");
    assert!(stage.says(tab).unwrap().starts_with("It asks something else by now"));
    stage.pass(1_500);
    let list = stage.list();
    let about = stage.cx.read(|cx| match &list.read(cx).cards.cards()[0].answer {
        Answer::Question(it) => it.about.clone(),
        other => panic!("{other:?}"),
    });
    assert_eq!(about, ["rm -rf build"]);
    assert!(stage.says(tab).is_some(), "it is to be read still");
    stage.cx.simulate_keystrokes("enter");
    stage.pass(500);
    assert_eq!((stage.keys(tab).as_str(), stage.says(tab)), ("\r", None));
}

#[gpui::test]
fn words_for_an_agent_that_takes_some(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    stage.feed(tab, "\x1b]133;C;cmdline_url=codex\x07");
    stage.pass(1_000);
    stage.feed(tab, "Which of the two do you mean?\r\n\r\n> \x1b]9;Codex asks\x07");
    stage.show();
    assert_eq!(stage.cards(), ["tab 1 — Codex asks"]);
    // Return goes into the field, and there it sends.
    stage.cx.simulate_keystrokes("enter");
    stage.cx.simulate_input("jk the first");
    assert_eq!(stage.keys(tab), "");
    stage.cx.simulate_keystrokes("enter");
    stage.cx.run_until_parked();
    assert_eq!(stage.keys(tab), "jk the first");
    stage.feed(tab, "jk the first");
    stage.pass(500);
    assert_eq!(stage.keys(tab), "jk the first\r");
    let list = stage.list();
    let left = stage.cx.read(|cx| {
        list.read(cx).beside[&tab].field.as_ref().map(|it| it.0.read(cx).text().to_owned())
    });
    assert_eq!(left.as_deref(), Some(""));
}

/// What Terraform asks for, and what nobody can read for certain.
#[gpui::test]
fn some_is_answered_in_its_tab_alone(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    stage.asks(tab, &["terraform apply"]);
    stage.show();
    let list = stage.list();
    let answer =
        |stage: &mut Stage| stage.cx.read(|cx| list.read(cx).cards.cards()[0].answer.clone());
    assert_eq!(answer(&mut stage), Answer::InPane);
    for key in ["a", "backspace"] {
        stage.cx.simulate_keystrokes(key);
    }
    stage.pass(500);
    assert_eq!(stage.keys(tab), "");
    // Return goes there.
    stage.cx.simulate_keystrokes("enter");
    stage.cx.run_until_parked();
    let selected = stage.update(|it, _, _| it.tabs().selected_id());
    assert_eq!(selected, Some(tab));
    let focus = stage.terminal(tab);
    let is_there = stage.cx.update(|window, cx| focus.focus_handle(cx).is_focused(window));
    assert!(is_there);
}

/// Of every window, and answered in whichever it is.
#[gpui::test]
fn a_tab_of_another_window(cx: &mut TestAppContext) {
    let mut other = Stage::new(cx, 2);
    let tab = other.ids()[0];
    other.asks(tab, &["make test"]);
    let mut stage = Stage::new(cx, 1);
    stage.show();
    assert_eq!(stage.cards(), ["tab 1 wants to proceed"]);
    let list = stage.list();
    assert_eq!(stage.cx.read(|cx| list.read(cx).beside[&tab].window), Some(1));
    stage.cx.simulate_keystrokes("backspace");
    stage.pass(500);
    assert_eq!(other.keys(tab), "3");
    // That one says at once that its tab goes on.
    other.feed(tab, "\x1b[2J\x1b[H\x1b]9;4;3;0\x07");
    assert!(stage.cards().is_empty());
}

/// What an agent left is looked at on its page; the card has said its word then.
#[gpui::test]
fn what_an_agent_left_is_shown(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let first = stage.ids()[0];
    let pane = stage.update(|it, _, _| it.tabs().get(first).unwrap().focused);
    stage.update(|it, window, cx| {
        let words = "Claude finished — left node :3001 running";
        assert!(it.tell(pane, Source::LeftBehind, Mark::Done, words, window, cx));
    });
    stage.show();
    assert_eq!(stage.cards().len(), 1);
    stage.click(format!("left behind {}", first.number()));
    assert_eq!(*stage.host.shown.borrow(), [first]);
    assert!(stage.cards().is_empty());
}

/// It goes by itself, when what fails is over.
#[gpui::test]
fn why_something_of_a_cluster_fails_is_asked(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let first = stage.ids()[0];
    let pane = stage.update(|it, _, _| it.tabs().get(first).unwrap().focused);
    stage.update(|it, window, cx| {
        let words = "pod/web-7d9 CrashLoopBackOff";
        assert!(it.tell(pane, Source::Cluster, Mark::Failed, words, window, cx));
    });
    stage.show();
    stage.click(format!("ask why {}", first.number()));
    assert_eq!(*stage.host.asked.borrow(), [first]);
    assert_eq!(stage.cards().len(), 1);
}

/// A branch whose CI went red: the card shows the failed checks' log, or asks an agent to fix
/// it, and stays while CI is red.
#[gpui::test]
fn red_ci_shows_its_log_or_asks_an_agent_to_fix_it(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let first = stage.ids()[0];
    let pane = stage.update(|it, _, _| it.tabs().get(first).unwrap().focused);
    stage.update(|it, window, cx| {
        assert!(it.tell(pane, Source::Checks, Mark::Failed, "CI failed: Lint", window, cx));
    });
    stage.show();
    assert_eq!(stage.cards(), ["tab 1 — CI failed: Lint"]);
    assert!(stage.cx.debug_bounds("ask why 1").is_none());
    stage.click(format!("ci log {}", first.number()));
    stage.click(format!("ci fix {}", first.number()));
    assert_eq!(*stage.host.mended.borrow(), [("log", first), ("fix", first)]);
    assert_eq!(stage.cards().len(), 1, "it stays while CI is red");
}
