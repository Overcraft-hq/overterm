//! A text too long for the view to take at once.

use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use overterm_platform::Platform;

use super::{APP, of_file, of_text};
use crate::{EditorPane, Options};

/// Some three pieces.
fn long() -> String {
    let mut text = String::new();
    while text.len() < 700_000 {
        text.push_str("a line of twenty-four b.\n");
    }
    text
}

fn is_filling(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> bool {
    pane.read_with(cx, |pane, _| pane.filling.is_some())
}

fn wait(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    for _ in 0..100 {
        if !is_filling(pane, cx) {
            break;
        }
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
    }
    pane.read_with(cx, |pane, cx| assert_eq!(pane.view.read(cx).text(), pane.text()));
}

#[gpui::test]
fn it_comes_in_pieces_and_can_be_edited_meanwhile(cx: &mut TestAppContext) {
    let files = tempfile::tempdir().unwrap();
    let file = files.path().join("a");
    let text = long();
    std::fs::write(&file, &text).unwrap();
    let platform = Platform::isolated(APP).unwrap();
    let (pane, cx) = of_file(&file, &platform, cx);
    assert!(is_filling(&pane, cx));
    cx.simulate_input("xy");
    // Saved is the whole text, not what the view has.
    let saved = cx.update(|window, cx| pane.update(cx, |pane, cx| pane.save(window, cx)));
    saved.detach();
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("xy{text}"));
    wait(&pane, cx);
    pane.read_with(cx, |pane, cx| {
        assert_eq!(pane.selections(cx), [2..2]);
        assert_eq!(*pane.text(), format!("xy{text}").as_str());
    });
}

#[gpui::test]
fn it_goes_where_it_was_asked_to_when_that_is_there(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(&long(), Options::default(), cx);
    super::select(&pane, &[600_000..600_010], cx);
    let at = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, cx| pane.selections(cx));
    assert_eq!(at(cx), [0..0]);
    wait(&pane, cx);
    assert_eq!(at(cx), [600_000..600_010]);
}

#[gpui::test]
fn everything_is_everything(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(&long(), Options::default(), cx);
    assert!(is_filling(&pane, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" });
    cx.simulate_input("x");
    assert_eq!(super::shown(&pane, cx), "x|");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" });
    wait(&pane, cx);
    pane.read_with(cx, |pane, cx| {
        assert_eq!(pane.text().len(), long().len());
        assert_eq!(pane.selections(cx), [0..pane.text().len()]);
    });
}

/// Typed at the place it is on its way to, not where the view still is.
#[gpui::test]
fn what_is_typed_meanwhile_goes_where_it_goes(cx: &mut TestAppContext) {
    let text = long();
    let (pane, cx) = of_text(&text, Options::default(), cx);
    super::select(&pane, &[600_000..600_000], cx);
    assert!(is_filling(&pane, cx));
    cx.simulate_input("xy");
    wait(&pane, cx);
    pane.read_with(cx, |pane, cx| {
        assert_eq!(pane.selections(cx), [600_002..600_002]);
        assert_eq!(pane.text().slice(599_999..600_003).to_string(), {
            let mut near = text[599_999..600_001].to_owned();
            near.insert_str(1, "xy");
            near
        });
    });
}
