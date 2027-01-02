//! A preview that goes from one window to another: the same one, where one was
//! in it.

use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext, px, size};

use super::{Shown, can_read, documents, open, tables};
use crate::PreviewPane;

/// Shows it in a second window, as an app that moves its tab does.
fn go(
    pane: &Entity<PreviewPane>,
    from: &mut VisualTestContext,
    cx: &mut TestAppContext,
) -> VisualTestContext {
    let mut other = cx.add_empty_window().clone();
    other.simulate_resize(size(px(1000.), px(700.)));
    from.update(|window, cx| {
        pane.update(cx, |pane, cx| pane.leave_window(window, cx));
        window.remove_window();
    });
    let root = pane.clone();
    other.update(|window, cx| {
        window.replace_root(cx, |_, _| Shown(root));
        pane.update(cx, |pane, cx| pane.enter_window(window, cx));
        window.focus(&pane.focus_handle(cx), cx);
    });
    other.run_until_parked();
    other
}

#[gpui::test]
fn a_table_stays_at_its_row_and_follows_its_file(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("long.csv");
    std::fs::write(&path, tables::numbers(5_000)).unwrap();
    let (pane, inside) = open(&path, cx);
    let mut first = inside.clone();
    tables::settle(&pane, &mut first);
    first.simulate_keystrokes("end");
    let before = tables::settle(&pane, &mut first);
    let mut second = go(&pane, &mut first, cx);
    let after = tables::settle(&pane, &mut second);
    assert_eq!((after.chosen, after.rows.start), (before.chosen, before.rows.start));
    second.simulate_keystrokes("home");
    assert_eq!(tables::settle(&pane, &mut second).rows.start, 0);
    tables::write(&path, &tables::numbers(10));
    super::until(&mut second, "the file is read again", |cx| {
        pane.read_with(cx, |pane, cx| pane.rows(cx)) == Some(10)
    });
}

#[gpui::test]
fn a_document_stays_at_its_page(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = documents::write(&folder, &documents::paper());
    let (pane, inside) = open(&path, cx);
    let mut first = inside.clone();
    documents::settle(&pane, &mut first);
    for _ in 0..4 {
        first.simulate_keystrokes("pagedown");
    }
    let before = documents::settle(&pane, &mut first).pages.start;
    assert!(before > 0);
    let find = if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" };
    first.simulate_keystrokes(find);
    let mut second = go(&pane, &mut first, cx);
    assert_eq!(documents::settle(&pane, &mut second).pages.start, before);
    // The bar is closed: the keys are the pages' again.
    second.simulate_keystrokes("home");
    assert_eq!(documents::settle(&pane, &mut second).pages.start, 0);
}
