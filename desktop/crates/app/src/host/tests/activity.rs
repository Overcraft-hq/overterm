//! The Activity page in a window of the app, over what really runs.

use gpui::{Context, TestAppContext, VisualTestContext, Window};
use overterm_activity_page::Link;
use overterm_window::{AskPanel, Host as _, ShowPanel, Workspace};

use super::open_of;
use crate::editing::Editing;

/// The computer is read while the page shows, and not a moment longer.
#[gpui::test]
fn the_page_reads_while_it_shows(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    let readings = editing.panes.read_with(cx, |it, _| it.readings().clone());
    let latest = |cx: &mut TestAppContext| {
        readings.read_with(cx, |it, _| it.sampler().latest().map(|it| it.number))
    };
    assert_eq!(latest(cx), None, "nobody looked");

    let show = |cx: &mut TestAppContext| {
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.dispatch_action(ShowPanel("activity"));
        inside.run_until_parked();
    };
    show(cx);
    let begun = std::time::Instant::now();
    while latest(cx).is_none() {
        assert!(begun.elapsed().as_secs() < 30, "nothing is read");
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    // Its key again, and with that nobody looks.
    show(cx);
    let last = latest(cx);
    std::thread::sleep(std::time::Duration::from_millis(2_500));
    cx.run_until_parked();
    assert!(latest(cx) <= last.map(|it| it + 1));
}

/// From a tab's menu and by the page's own command: it is opened, and stays.
#[gpui::test]
fn it_is_led_to(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    let tab = window.update(cx, |it, _, _| it.tabs().selected_id().unwrap()).unwrap();
    assert_eq!(cx.update(|cx| editing.tab_lines(tab, &[], cx).len()), 1);
    let is_there = |cx: &mut TestAppContext| {
        let shown = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
            it.shown_page().map(|it| it.about().id)
        };
        window.update(cx, shown).unwrap() == Some("activity")
    };
    assert!(!is_there(cx));
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    let link = Link::Tab(overterm_activity::context::TabId(tab.number()));
    inside.update(|window, cx| overterm_activity_page::show(link, window, cx));
    inside.dispatch_action(AskPanel("activity.listening"));
    inside.run_until_parked();
    assert!(is_there(cx));
}

/// Nothing is suspended from the page: quitting asks nothing of it.
#[gpui::test]
fn quitting_without_anything_held(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let editing = cx.update(Editing::isolated);
    open_of(&editing, file, cx);
    cx.update(|cx| editing.reads.asks_before_a_quit(cx));
    cx.update(overterm_window::quit);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
}
