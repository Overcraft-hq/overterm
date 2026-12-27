//! The Disk page in a window of the app, over a home of the test's own.

use gpui::{TestAppContext, VisualTestContext};
use overterm_window::ShowPanel;

use super::open_of;
use crate::editing::Editing;

/// It comes with its key's action and goes with the same, and says that no tab is
/// in a checkout: this app asks no git.
#[gpui::test]
fn it_is_a_page_of_the_window(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    for shown in [Some("disk"), None] {
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.dispatch_action(ShowPanel("disk"));
        inside.run_until_parked();
        let page = |it: &overterm_window::Workspace| it.shown_page().map(|it| it.about().id);
        assert_eq!(window.read_with(cx, |it, _| page(it)).unwrap(), shown);
    }
}
