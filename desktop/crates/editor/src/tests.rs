//! The editor as a whole, in windows nobody sees.

#![allow(clippy::single_range_in_vec_init, reason = "one selection is a list of one range")]

mod aiming;
mod blamed;
mod changes;
mod commit_card;
mod completing;
mod disk;
mod elsewhere;
// The language servers' tests have it as a program; here it is this one,
// started again (`serving.rs`).
#[path = "../../../../core/crates/lsp/src/bin/overterm-lsp-fake.rs"]
mod fake;
mod filling;
mod finding;
mod folding;
mod following;
mod going;
mod helping;
mod live;
mod marks;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod measure;
mod menu;
mod merging;
mod missing;
mod moving;
mod navigating;
mod note;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;
mod preferring;
mod primary;
mod random;
mod real;
mod renaming;
mod replacing;
mod returning;
mod serving;
mod typing;
mod vim;

use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use gpui::{AppContext as _, Entity, Focusable as _, TestAppContext, VisualTestContext};
use overterm_platform::{App, Platform};

use crate::{EditorPane, Look, Options};

pub(crate) const APP: App =
    App { id: "io.github.overcraft-hq.overterm.tests", name: "Overterm Tests", folder: "tests" };

/// Commands of the text that give the keyboard to something else.
const LEAVE_THE_TEXT: [&str; 2] = ["editor.characters", "editor.showMenu"];

/// Closes the app when the test is over. `#[gpui::test]` tells it to quit, which
/// in a test does nothing: its windows would stay for as long as the tests run,
/// each with its pane, which goes on following folders, and Linux gives a user
/// 128 watchers. Only the tasks that are left are dropped then: this is one.
pub(crate) fn closes_after(cx: &TestAppContext) {
    struct Closes(TestAppContext);
    impl Drop for Closes {
        fn drop(&mut self) {
            self.0.quit();
        }
    }
    // One that a test made for itself has no name, and nobody drops its tasks:
    // the test closes it.
    if cx.test_function_name().is_none() {
        return;
    }
    let (closes, never) = (Closes(cx.clone()), Duration::from_secs(u32::MAX.into()));
    let never = cx.executor().timer(never);
    let waits = async move {
        never.await;
        // A clock that ran this far did so in the middle of the test.
        std::mem::forget(closes);
    };
    cx.foreground_executor().spawn(waits).detach();
}

/// One in a window of its own, with the keyboard.
pub(crate) fn with(
    cx: &mut TestAppContext,
    make: impl FnOnce(&mut gpui::Window, &mut gpui::Context<EditorPane>) -> EditorPane,
) -> (Entity<EditorPane>, &mut VisualTestContext) {
    closes_after(cx);
    cx.update(crate::init);
    let cx = cx.add_empty_window();
    let pane = cx.update(|window, cx| {
        let pane = cx.new(|cx| make(window, cx));
        let shown = pane.clone();
        window.replace_root(cx, |_, _| Shown(shown));
        window.focus(&pane.focus_handle(cx), cx);
        pane
    });
    cx.run_until_parked();
    (pane, cx)
}

struct Shown(Entity<EditorPane>);

impl gpui::Render for Shown {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::prelude::*;
        gpui::div().size_full().child(self.0.clone())
    }
}

pub(crate) fn of_text<'a>(
    text: &str,
    options: Options,
    cx: &'a mut TestAppContext,
) -> (Entity<EditorPane>, &'a mut VisualTestContext) {
    let text = text.to_owned();
    with(cx, |window, cx| EditorPane::with_text(text, options, Look::default(), window, cx))
}

pub(crate) fn of_file<'a>(
    path: &Path,
    platform: &Platform,
    cx: &'a mut TestAppContext,
) -> (Entity<EditorPane>, &'a mut VisualTestContext) {
    // Reading a file is a thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    let (path, platform) = (path.to_owned(), platform.clone());
    with(cx, |window, cx| {
        EditorPane::open(path, &platform, Options::default(), Look::default(), window, cx)
    })
}

/// The text with `|` where a caret is and `«…»` around what is selected; and
/// whether the view holds the same.
pub(crate) fn shown(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> String {
    pane.read_with(cx, |pane, cx| {
        assert_eq!(pane.view.read(cx).text(), pane.text(), "the view and the buffer");
        let mut text = pane.text().to_string();
        for one in pane.selections(cx).into_iter().rev() {
            if one.is_empty() {
                text.insert(one.start, '|');
            } else {
                text.insert(one.end, '»');
                text.insert(one.start, '«');
            }
        }
        text
    })
}

pub(crate) fn select(
    pane: &Entity<EditorPane>,
    places: &[Range<usize>],
    cx: &mut VisualTestContext,
) {
    pane.update(cx, |pane, cx| pane.select(places, cx));
    cx.run_until_parked();
}

/// Takes it all back, a step with each `undo`. One that does nothing is a
/// failure, not a test without an end.
#[track_caller]
pub(crate) fn take_all_back(
    pane: &Entity<EditorPane>,
    cx: &mut VisualTestContext,
    mut undo: impl FnMut(&mut VisualTestContext),
) {
    let left = |cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, _| {
            let buffer = pane.document.buffer();
            buffer.can_undo().then(|| buffer.version())
        })
    };
    while let Some(version) = left(cx) {
        undo(cx);
        assert_ne!(left(cx), Some(version), "an undo did nothing");
    }
}
