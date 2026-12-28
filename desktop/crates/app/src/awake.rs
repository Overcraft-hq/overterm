//! The computer doesn't fall asleep in the middle of an agent's turn (`agents.keepAwake`).
//! Which tabs are in one is counted anew in every window whenever one changed: a turn
//! that ends, an agent that asks, a tab and a window that close all come out the same.

use gpui::{App, AppContext as _, Context, Entity, Subscription};
use overterm_platform::awake::Awake;
use overterm_window::{Workspace, windows};

use crate::settings::{Changed, Settings};

const KEY: &str = "agents.keepAwake";

/// One for the app.
pub struct Turns {
    /// None: the system has nothing for it, or the run is isolated.
    awake: Option<Awake>,
    settings: Entity<Settings>,
    /// The windows are counted once this update is over.
    is_due: bool,
    _setting: Subscription,
}

impl Turns {
    pub fn new(awake: Option<Awake>, settings: &Entity<Settings>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            awake,
            settings: settings.clone(),
            is_due: false,
            _setting: cx.subscribe(settings, |this: &mut Self, _, Changed(keys), cx| {
                if keys.contains(KEY) {
                    this.changed(cx);
                }
            }),
        })
    }

    /// A window opened.
    pub fn follow(&mut self, workspace: &Entity<Workspace>, cx: &mut Context<Self>) {
        cx.observe(workspace, |this, _, cx| this.changed(cx)).detach();
        cx.observe_release(workspace, |this, _, cx| this.changed(cx)).detach();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.awake.is_none() || std::mem::replace(&mut self.is_due, true) {
            return;
        }
        // Not yet: the window that changed can't be read before it is done.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.count(cx));
        });
    }

    fn count(&mut self, cx: &App) {
        self.is_due = false;
        let is_wanted = self.settings.read(cx).is_on(KEY)
            && windows(cx).iter().any(|it| it.read(cx).is_ok_and(|it| it.turns() > 0));
        if let Some(awake) = &mut self.awake {
            awake.set(is_wanted);
        }
    }

    /// The app ends.
    pub fn quits(&mut self) {
        self.awake = None;
    }
}

// With a shell in the tab, which on Windows takes its time.
#[cfg(all(test, unix))]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui::{TestAppContext, WindowHandle};
    use overterm_terminal::PaneEvent;

    use super::*;
    use crate::editing::Editing;
    use crate::host::{First, workspace};

    type Told = Rc<RefCell<Vec<bool>>>;

    /// A window with a pane, in an app that writes down what it tells the system.
    fn window(
        settings: Option<&str>,
        cx: &mut TestAppContext,
    ) -> (Editing, WindowHandle<Workspace>, Told) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let told = Told::default();
        let record = told.clone();
        let awake = Awake::with(move |on| {
            record.borrow_mut().push(on);
            true
        });
        let editing = cx.update(|cx| {
            let mut editing = Editing::isolated_with(settings, cx);
            // It says nothing of what it runs: the test does.
            editing.launch.shell = Some("/bin/sh".into());
            editing.turns.update(cx, |it, _| it.awake = Some(awake));
            editing
        });
        let first = First::Terminal(None);
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        cx.run_until_parked();
        (editing, window, told)
    }

    fn says(window: WindowHandle<Workspace>, bytes: &str, cx: &mut TestAppContext) {
        window
            .update(cx, |it, window, cx| {
                let pane = it.front_terminal().unwrap().clone();
                pane.update(cx, |pane, cx| pane.feed(bytes.as_bytes(), window, cx));
            })
            .unwrap();
        cx.run_until_parked();
    }

    fn begins(window: WindowHandle<Workspace>, command: &str, cx: &mut TestAppContext) {
        says(window, &format!("\x1b]133;C;cmdline_url={command}\x07"), cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }

    const WORKS: &str = "\x1b]9;4;3;0\x07";
    const RESTS: &str = "\x1b]9;4;0;0\x07";

    #[gpui::test]
    fn it_is_held_for_a_turn_and_no_longer(cx: &mut TestAppContext) {
        let (_editing, window, told) = window(None, cx);
        // A build that says how far it is.
        begins(window, "make", cx);
        says(window, WORKS, cx);
        says(window, RESTS, cx);
        assert!(told.borrow().is_empty());
        begins(window, "claude", cx);
        assert!(told.borrow().is_empty());
        says(window, WORKS, cx);
        assert_eq!(*told.borrow(), [true]);
        says(window, RESTS, cx);
        assert_eq!(*told.borrow(), [true, false]);
        // Its program ends in the middle of one.
        says(window, WORKS, cx);
        says(window, "\x1b]133;D;1\x07", cx);
        assert_eq!(*told.borrow(), [true, false, true, false]);
    }

    #[gpui::test]
    fn one_that_asks_holds_nothing(cx: &mut TestAppContext) {
        let (_editing, window, told) = window(None, cx);
        begins(window, "claude", cx);
        says(window, WORKS, cx);
        says(window, "\x1b]9;May I?\x07", cx);
        assert_eq!(*told.borrow(), [true, false]);
    }

    #[gpui::test]
    fn the_tab_the_app_and_the_switch_end_it(cx: &mut TestAppContext) {
        let (editing, window, told) = window(None, cx);
        begins(window, "claude", cx);
        says(window, WORKS, cx);
        let set = |on: bool, cx: &mut TestAppContext| {
            editing.settings.update(cx, |it, cx| {
                it.set(KEY, Some(overterm_settings::value::Value::Bool(on)), cx)
            });
            cx.run_until_parked();
        };
        set(false, cx);
        assert_eq!(*told.borrow(), [true, false]);
        set(true, cx);
        assert_eq!(*told.borrow(), [true, false, true]);
        editing.turns.update(cx, |it, _| it.quits());
        assert_eq!(*told.borrow(), [true, false, true, false]);
    }

    #[gpui::test]
    fn a_tab_that_goes_ends_it(cx: &mut TestAppContext) {
        let (_editing, window, told) = window(None, cx);
        begins(window, "claude", cx);
        says(window, WORKS, cx);
        window
            .update(cx, |it, _, cx| {
                let pane = it.front_terminal().unwrap().clone();
                pane.update(cx, |_, cx| cx.emit(PaneEvent::Closed));
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(*told.borrow(), [true, false]);
    }

    #[gpui::test]
    fn off_it_is_never_held(cx: &mut TestAppContext) {
        let (_editing, window, told) = window(Some(r#"{"agents.keepAwake": false}"#), cx);
        begins(window, "claude", cx);
        says(window, WORKS, cx);
        assert!(told.borrow().is_empty());
    }
}
