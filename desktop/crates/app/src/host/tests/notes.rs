//! The vault in a window of the app: a folder of the test's own.

use std::path::Path;
use std::time::{Duration, Instant};

use gpui::{TestAppContext, VisualTestContext};
use overterm_window::{AskPanel, ShowPanel};

use super::open_of;
use crate::editing::Editing;

/// The settings name what was chosen, and the panel's commands are the window's.
#[gpui::test]
fn a_chosen_vault_is_kept_and_its_daily_note_is_a_tab(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let vault = folder.path().join("vault");
    std::fs::create_dir(&vault).unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(ShowPanel("notes"));
    inside.run_until_parked();
    let shown = window.read_with(cx, |it, _| it.shown_panel().map(|it| it.about().id)).unwrap();
    assert_eq!(shown, Some("notes"));
    // Chosen by nobody: none is.
    assert!(inside.debug_bounds("choose vault").is_some());

    editing.notes.update(cx, |it, cx| it.choose(&vault, cx));
    let named = |cx: &mut TestAppContext| {
        editing.settings.read_with(cx, |it, _| it.value("notes.vaultPath"))
    };
    until(cx, |cx| named(cx).and_then(|it| Some(it.as_str()? == vault.to_str()?)) == Some(true));
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(AskPanel("notes.daily"));
    let front = |cx: &mut TestAppContext| {
        window.read_with(cx, |it, cx| it.front_item().map(|it| it.file(cx))).unwrap()
    };
    until(cx, |cx| front(cx).is_some_and(|it| it.parent().is_some_and(|it| is_same(it, &vault))));
    let made: Vec<_> = std::fs::read_dir(&vault).unwrap().map(|it| it.unwrap().path()).collect();
    assert_eq!(made.len(), 1, "{made:?}");
}

fn is_same(one: &Path, other: &Path) -> bool {
    one.canonicalize().ok() == other.canonicalize().ok()
}

fn until(cx: &mut TestAppContext, mut is_so: impl FnMut(&mut TestAppContext) -> bool) {
    let begun = Instant::now();
    loop {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        if is_so(cx) {
            return;
        }
        assert!(begun.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(5));
    }
}
