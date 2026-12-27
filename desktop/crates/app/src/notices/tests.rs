//! The windows' news on their way to a desktop of the tests' own, and a press on its
//! way back.

mod asking;

use std::cell::RefCell;
use std::rc::Rc;

use futures::channel::mpsc::UnboundedSender;
use ghostty_vt::Event;
use gpui::{Action, TestAppContext, VisualTestContext};
use overterm_notify::{Notice, Press};
use overterm_terminal::{PaneEvent, TerminalPane};
use overterm_window::commands::{FocusGroup, GroupTabs, MoveGroupOut, MuteTab, NewTab, ReopenTab};

use super::*;
use crate::editing::Editing;
use crate::host::{First, workspace};

#[derive(Default)]
struct Seen {
    shown: Vec<Notice>,
    taken_back: Vec<String>,
    is_finished: bool,
}

struct Fake(Rc<RefCell<Seen>>);

impl Desktop for Fake {
    fn show(&mut self, notice: Notice, _: &mut App) {
        self.0.borrow_mut().shown.push(notice);
    }

    fn take_back(&mut self, tags: Vec<String>, _: &mut App) {
        self.0.borrow_mut().taken_back.extend(tags);
    }

    fn finish(&mut self, _: Duration) {
        self.0.borrow_mut().is_finished = true;
    }
}

/// An app with one window, and a second tab in front of the first.
struct Stage {
    editing: Editing,
    window: WindowHandle<Workspace>,
    first: (TabId, Entity<TerminalPane>),
    seen: Rc<RefCell<Seen>>,
    heard: UnboundedSender<Heard>,
}

impl Stage {
    fn new(cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut editing = cx.update(Editing::isolated);
        editing.launch.shell = Some("/bin/sh".into());
        let seen = Rc::<RefCell<Seen>>::default();
        let (heard, hears) = unbounded();
        let fake = Box::new(Fake(seen.clone()));
        editing.told = cx.update(|cx| Told::with(fake, hears, false, &editing.settings, cx));
        let first = First::Terminal(None);
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        cx.run_until_parked();
        let first = Self::front(window, cx);
        let mut stage = Self { editing, window, first, seen, heard };
        stage.does(NewTab, cx);
        assert_ne!(Self::front(window, cx).0, stage.first.0);
        stage
    }

    fn front(
        window: WindowHandle<Workspace>,
        cx: &mut TestAppContext,
    ) -> (TabId, Entity<TerminalPane>) {
        let front = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
            (it.tabs().selected_id().unwrap(), it.front_terminal().unwrap().clone())
        };
        window.update(cx, front).unwrap()
    }

    fn does(&mut self, action: impl Action, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.window.into(), cx).dispatch_action(action);
        cx.run_until_parked();
    }

    fn comes_to_the_front(&self, cx: &mut TestAppContext) {
        self.window.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
    }

    fn goes_behind(&self, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.window.into(), cx).deactivate_window();
        cx.run_until_parked();
    }

    /// A program in the first tab wants the person.
    fn asks(&self, words: &str, cx: &mut TestAppContext) {
        let said = Event::Notification { title: "Claude Code".into(), body: words.into() };
        self.first.1.update(cx, |_, cx| cx.emit(PaneEvent::Said(said)));
        cx.run_until_parked();
    }

    fn goes_to_the_first(&self, cx: &mut TestAppContext) {
        let first = self.first.0;
        self.window.update(cx, |it, window, cx| it.go_to(first, window, cx)).unwrap();
        cx.run_until_parked();
    }

    /// Until the program in the first tab has said that it is.
    fn until_ready(&self, cx: &mut TestAppContext) {
        let begun = std::time::Instant::now();
        while !self.first.1.read_with(cx, |it, _| it.text().contains("ready")) {
            assert!(begun.elapsed() < Duration::from_secs(30), "the shell never answered");
            std::thread::sleep(Duration::from_millis(5));
            cx.executor().advance_clock(Duration::from_millis(20));
            cx.run_until_parked();
        }
    }

    /// The person's file says this now, and `key` something else than before.
    fn sets(&self, key: &str, text: &str, cx: &mut TestAppContext) {
        let settings = self.editing.settings.clone();
        std::fs::write(settings.read_with(cx, |it, _| it.file().to_owned()), text).unwrap();
        let before = settings.read_with(cx, |it, _| it.value(key));
        settings.update(cx, crate::settings::Settings::reload);
        let begun = std::time::Instant::now();
        while settings.read_with(cx, |it, _| it.value(key)) == before {
            assert!(begun.elapsed() < Duration::from_secs(30), "it is never read");
            std::thread::sleep(Duration::from_millis(5));
            cx.run_until_parked();
        }
        cx.run_until_parked();
    }

    fn shown(&self) -> Vec<Notice> {
        std::mem::take(&mut self.seen.borrow_mut().shown)
    }

    fn taken_back(&self) -> Vec<String> {
        std::mem::take(&mut self.seen.borrow_mut().taken_back)
    }

    /// What the app's picture says.
    fn count(&self, cx: &mut TestAppContext) -> usize {
        self.editing.told.read_with(cx, |it, _| it.count)
    }

    fn corner(&self, cx: &mut TestAppContext) -> Option<TabId> {
        self.editing.told.read_with(cx, |it, _| it.corner.map(|it| it.0))
    }
}

#[gpui::test]
fn a_tab_that_asks_while_he_is_away_is_told_of_until_he_looks(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.goes_behind(cx);
    stage.asks("Do you want to proceed?", cx);
    let shown = stage.shown();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].body.contains("Do you want to proceed?"), "{shown:?}");
    // Whatever else changes: it is no news again.
    stage.asks("Do you want to proceed?", cx);
    assert!(stage.shown().is_empty());
    assert!(stage.taken_back().is_empty());
    // He is back, and another tab is in front.
    stage.comes_to_the_front(cx);
    assert!(stage.taken_back().is_empty());
    stage.goes_to_the_first(cx);
    assert_eq!(stage.taken_back(), [shown[0].tag.clone()]);
    // It can ask again, and that is news.
    let mut stage = stage;
    stage.does(NewTab, cx);
    stage.goes_behind(cx);
    stage.asks("And now?", cx);
    assert_eq!(stage.shown().len(), 1);
}

/// The tab is the one in front, and he only went to another app.
#[gpui::test]
fn the_tab_in_front_is_told_of_until_he_is_back(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.goes_to_the_first(cx);
    stage.goes_behind(cx);
    stage.asks("May I?", cx);
    let tag = stage.shown().remove(0).tag;
    assert_eq!(stage.count(cx), 1);
    stage.comes_to_the_front(cx);
    assert_eq!((stage.taken_back(), stage.count(cx)), (vec![tag], 0));
}

#[gpui::test]
fn a_press_leads_to_the_tab(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.goes_behind(cx);
    stage.asks("May I?", cx);
    let id = stage.shown()[0].id.clone();
    stage.heard.unbounded_send(Heard::Pressed(id, Press::Open)).unwrap();
    cx.run_until_parked();
    assert_eq!(Stage::front(stage.window, cx).0, stage.first.0);
    assert_eq!(cx.update(|cx| cx.active_window()), Some(stage.window.into()));
    // The system took it down itself.
    assert!(stage.taken_back().is_empty());
}

/// Overterm is in front, and shows another tab.
#[gpui::test]
fn in_front_the_window_says_it_itself(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.comes_to_the_front(cx);
    stage.asks("May I?", cx);
    assert!(stage.shown().is_empty());
    assert_eq!(stage.corner(cx), Some(stage.first.0));
    stage.goes_to_the_first(cx);
    assert_eq!(stage.corner(cx), None);
    // What he sees himself isn't told him.
    stage.asks("May I?", cx);
    assert_eq!((stage.shown().len(), stage.corner(cx)), (0, None));
}

#[gpui::test]
fn a_muted_tab_and_a_closed_one_say_nothing(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.goes_to_the_first(cx);
    stage.does(MuteTab, cx);
    stage.does(NewTab, cx);
    stage.goes_behind(cx);
    stage.asks("May I?", cx);
    assert_eq!((stage.shown().len(), stage.count(cx)), (0, 0));
    // No longer muted, its mark is an old one.
    let first = stage.first.0;
    stage.goes_to_the_first(cx);
    stage.does(MuteTab, cx);
    stage.does(NewTab, cx);
    stage.asks("May I?", cx);
    let tag = stage.shown().remove(0).tag;
    assert_eq!(stage.count(cx), 1);
    let closes = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        it.close_tabs(vec![first], window, cx);
    };
    stage.window.update(cx, closes).unwrap();
    cx.run_until_parked();
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer("Close Tab");
        cx.run_until_parked();
    }
    assert_eq!((stage.taken_back(), stage.count(cx)), (vec![tag], 0));
}

/// With a program in it, a tab that was closed can come back for a while. Closed with
/// another, it isn't shown before that.
#[gpui::test]
fn a_tab_on_its_way_out_says_nothing_and_is_no_news_when_it_is_back(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let first = stage.first.0;
    let second = Stage::front(stage.window, cx).0;
    stage.goes_to_the_first(cx);
    stage.comes_to_the_front(cx);
    let mut inside = VisualTestContext::from_window(stage.window.into(), cx);
    inside.simulate_input("echo rea''dy; sleep 60");
    inside.simulate_keystrokes("enter");
    stage.until_ready(cx);
    stage.does(NewTab, cx);
    stage.goes_behind(cx);
    stage.asks("May I?", cx);
    let tag = stage.shown().remove(0).tag;
    let closes = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        it.close_tabs(vec![first, second], window, cx);
    };
    stage.window.update(cx, closes).unwrap();
    cx.run_until_parked();
    cx.simulate_prompt_answer("Close 2 Tabs");
    cx.run_until_parked();
    let is_closing = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
        it.tabs().closing().iter().any(|it| it.tab.id == first)
    };
    assert!(stage.window.update(cx, is_closing).unwrap());
    assert_eq!((stage.taken_back(), stage.count(cx)), (vec![tag], 0));
    stage.does(ReopenTab, cx);
    assert!(!stage.window.update(cx, is_closing).unwrap());
    assert!(stage.shown().is_empty());
}

/// Gone from one window and new in another, it is the same tab. Its island goes, with
/// another of its tabs in front: he hasn't seen it there either.
#[gpui::test]
fn a_tab_that_moves_says_nothing_again(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.goes_to_the_first(cx);
    stage.does(GroupTabs, cx);
    // Into the island, which is all the window shows for that moment.
    stage.does(FocusGroup, cx);
    stage.does(NewTab, cx);
    stage.does(FocusGroup, cx);
    stage.goes_behind(cx);
    stage.asks("May I?", cx);
    let id = stage.shown().remove(0).id;
    let before = cx.windows();
    stage.does(MoveGroupOut, cx);
    let new: Vec<_> = cx.windows().into_iter().filter(|it| !before.contains(it)).collect();
    let [new] = new[..] else { panic!("a window for the island") };
    let new: WindowHandle<Workspace> = new.downcast().unwrap();
    let first = stage.first.0;
    let mark = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
        it.tabs().get(first).map(|it| it.activity.mark())
    };
    assert_eq!(new.update(cx, mark).unwrap(), Some(Mark::Waiting));
    assert_eq!((stage.shown().len(), stage.taken_back()), (0, vec![]));
    // The notice leads to where the tab is now.
    stage.heard.unbounded_send(Heard::Pressed(id, Press::Open)).unwrap();
    cx.run_until_parked();
    assert_eq!(Stage::front(new, cx).0, first);
    assert_eq!(cx.update(|cx| cx.active_window()), Some(new.into()));
}

#[gpui::test]
fn that_no_notice_can_be_shown_waits_until_he_is_back(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.goes_behind(cx);
    stage.heard.unbounded_send(Heard::Unable(Unable::Refused)).unwrap();
    cx.run_until_parked();
    let waits = |cx: &mut TestAppContext| stage.editing.told.read_with(cx, |it, _| it.unable);
    assert_eq!(waits(cx), Some(Unable::Refused));
    stage.comes_to_the_front(cx);
    assert_eq!(waits(cx), None, "the window has said it");
}

#[gpui::test]
fn who_is_told_what_is_the_persons_to_set(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    const KEY: &str = "notifications.waiting";
    stage.sets(KEY, r#"{ "notifications.waiting": false }"#, cx);
    stage.goes_behind(cx);
    stage.asks("May I?", cx);
    assert!(stage.shown().is_empty());
    assert_eq!(stage.count(cx), 1, "it is marked all the same");
    stage.goes_to_the_first(cx);
    stage.comes_to_the_front(cx);
    stage.sets(KEY, "{}", cx);
    stage.goes_behind(cx);
    stage.asks("And now?", cx);
    assert_eq!(stage.shown().len(), 1);
}

#[gpui::test]
fn nothing_stands_when_the_app_has_gone(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.goes_behind(cx);
    stage.asks("May I?", cx);
    let tag = stage.shown().remove(0).tag;
    cx.update(|cx| stage.editing.told.update(cx, |it, cx| it.quits(cx)));
    assert_eq!(stage.taken_back(), [tag]);
    assert!(stage.seen.borrow().is_finished);
}
