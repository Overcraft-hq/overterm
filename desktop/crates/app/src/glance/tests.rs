//! With a shell in the tabs, and a menu bar of the test's own.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{TestAppContext, VisualTestContext, WindowHandle};
use overterm_layout::Opening;

use super::*;
use crate::editing::Editing;
use crate::host::tests::moving::until;
use crate::host::{First, workspace};

const ALWAYS: &str = "{ \"general.menuBarItem\": \"always\" }";

#[derive(Default)]
struct Seen {
    /// Beside its picture. None while it isn't in the menu bar.
    figures: Option<String>,
    menu: Vec<Rows>,
    tell: Option<UnboundedSender<Heard>>,
}

struct Made(Rc<RefCell<Seen>>);

impl Bar for Made {
    fn say(&self, _: &str, figures: &[Figure], _: &str, _: &str) {
        let figures: Vec<&str> = figures.iter().map(|it| it.text.as_str()).collect();
        self.0.borrow_mut().figures = Some(figures.join(" "));
    }

    fn set_menu(&mut self, menu: Vec<Rows>) {
        self.0.borrow_mut().menu = menu;
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        self.0.borrow_mut().figures = None;
    }
}

struct Stage {
    seen: Rc<RefCell<Seen>>,
    glance: Entity<Glance>,
    window: WindowHandle<Workspace>,
    settings: Entity<Settings>,
}

impl Stage {
    /// With what the person set.
    fn new(settings: &str, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut editing = cx.update(|cx| Editing::isolated_with(Some(settings), cx));
        editing.launch.shell = Some("/bin/sh".into());
        let seen = Rc::new(RefCell::new(Seen::default()));
        let there = seen.clone();
        let make = move |tell| -> Make {
            there.borrow_mut().tell = Some(tell);
            Box::new(move || Some(Box::new(Made(there.clone()))))
        };
        let readings = cx.update(|cx| editing.panes.read(cx).readings().clone());
        let home = editing.launch.platform.folders().path(Folder::Home).to_owned();
        let glance = cx.update(|cx| Glance::with(make, &editing.settings, home, readings, cx));
        editing.glance = glance.clone();
        let window =
            cx.add_window(|window, cx| workspace(&editing, First::Terminal(None), window, cx));
        cx.run_until_parked();
        window.update(cx, |_, window, _| window.activate_window()).unwrap();
        Self { seen, glance, window, settings: editing.settings }
    }

    fn figures(&self) -> Option<String> {
        self.seen.borrow().figures.clone()
    }

    fn titles(&self, part: usize) -> Vec<String> {
        self.seen.borrow().menu[part].rows.iter().map(|it| it.title.clone()).collect()
    }

    fn hears(&self, heard: Heard, cx: &mut TestAppContext) {
        self.seen.borrow().tell.as_ref().unwrap().unbounded_send(heard).unwrap();
        cx.run_until_parked();
    }

    /// What its shell runs, once the tab isn't looked at any more.
    fn asks(&self, words: &str, cx: &mut TestAppContext) {
        let mut inside = VisualTestContext::from_window(self.window.into(), cx);
        inside.simulate_input(&format!("sleep 0.5; printf '\\033]9;{words}\\007'"));
        inside.simulate_keystrokes("enter");
        let opens = |it: &mut Workspace, window: &mut gpui::Window, cx: &mut Context<Workspace>| {
            it.open_terminal(None, Opening::Here, None, window, cx);
        };
        self.window.update(cx, opens).unwrap();
    }

    fn selected(&self, cx: &mut TestAppContext) -> Option<TabId> {
        self.window.update(cx, |it, _, _| it.tabs().selected_id()).unwrap()
    }

    fn is_read(&self, cx: &mut TestAppContext) -> bool {
        self.glance.read_with(cx, |it, _| it.want.is_some() || it.disk.is_some())
    }
}

#[gpui::test]
fn it_is_there_while_a_tab_wants_the_person(cx: &mut TestAppContext) {
    let stage = Stage::new("{}", cx);
    let first = stage.selected(cx).unwrap();
    assert_eq!(stage.figures(), None);
    stage.asks("May I run the tests?", cx);
    until(cx, "it says so", |_| stage.figures().as_deref() == Some("1"));
    let dock = |cx: &mut TestAppContext| stage.glance.read_with(cx, |it, _| it.dock.clone());
    let lines = dock(cx);
    assert_eq!((lines.len(), &*lines[0].title), (2, "1 needs you"));
    assert!(lines[1].title.ends_with(" — May I run the tests?"), "{}", lines[1].title);
    // Nobody looks at the figures: nothing is read for them.
    assert!(!stage.is_read(cx));
    assert_eq!(stage.titles(1), ["CPU —", "Memory —", "Disk —"]);

    stage.hears(Heard::Opened, cx);
    until(cx, "the computer is read", |_| {
        let says = stage.titles(1);
        !says.iter().any(|it| it.ends_with('—')) && says.len() == 3
    });
    assert!(stage.titles(1)[1].contains(" used of "));
    // Seen meanwhile, it stays until the menu closes.
    stage.window.update(cx, |it, window, cx| it.go_to(first, window, cx)).unwrap();
    until(cx, "the tab is seen", |cx| dock(cx).is_empty());
    assert_eq!(stage.figures().as_deref(), Some(""));
    stage.hears(Heard::Closed, cx);
    assert_eq!(stage.figures(), None);
    assert!(!stage.is_read(cx));
}

#[gpui::test]
fn a_line_goes_to_its_tab(cx: &mut TestAppContext) {
    let stage = Stage::new(ALWAYS, cx);
    let first = stage.selected(cx).unwrap();
    until(cx, "it is always there", |_| stage.figures().as_deref() == Some(""));
    for way in 0..2 {
        stage.asks("May I?", cx);
        until(cx, "it says so", |_| stage.figures().as_deref() == Some("1"));
        assert_ne!(stage.selected(cx), Some(first));
        // The item's menu, and the Dock's.
        if way == 0 {
            stage.hears(Heard::Picked(Does::GoTo(first)), cx);
        } else {
            cx.update(|cx| cx.dispatch_action(&GoToTab(first)));
        }
        until(cx, "it is in front", |cx| stage.selected(cx) == Some(first));
        until(cx, "and seen", |_| stage.figures().as_deref() == Some(""));
    }
    assert_eq!(stage.titles(0), ["Nothing needs you"]);

    // And to the list of all of them, twice: it doesn't put it away.
    for _ in 0..2 {
        stage.hears(Heard::Picked(Does::Inbox), cx);
        let has = |it: &mut Workspace, window: &mut gpui::Window, cx: &mut Context<Workspace>| {
            it.shown_aside().is_some_and(|it| it.focus_handle(cx).contains_focused(window, cx))
        };
        assert!(stage.window.update(cx, has).unwrap());
    }
}

#[gpui::test]
fn it_follows_what_the_person_sets(cx: &mut TestAppContext) {
    let stage = Stage::new(ALWAYS, cx);
    until(cx, "it is there", |_| stage.figures().as_deref() == Some(""));
    assert!(!stage.is_read(cx));
    let writes = |text: &str, cx: &mut TestAppContext| {
        let file = stage.settings.read_with(cx, |it, _| it.file().to_owned());
        std::fs::write(file, text).unwrap();
        stage.settings.update(cx, Settings::reload);
    };
    let with_memory = "{ \"general.menuBarItem\": \"always\", \"general.menuBarMemory\": true, \
         \"disk.lowSpaceGB\": 7 }";
    writes(with_memory, cx);
    until(cx, "memory is beside it", |_| stage.figures().is_some_and(|it| !it.is_empty()));
    assert!(stage.is_read(cx));
    assert_eq!(stage.glance.read_with(cx, |it, _| it.line), Line { gigabytes: 7.0 });
    writes("{ \"general.menuBarItem\": \"never\" }", cx);
    until(cx, "it is gone", |_| stage.figures().is_none());
    assert!(!stage.is_read(cx));
}
