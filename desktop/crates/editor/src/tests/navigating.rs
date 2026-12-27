//! Ways through files without a language server: back and forward.

use std::fs;

use gpui::{
    AppContext as _, Entity, Modifiers, MouseButton, NavigationDirection, TestAppContext,
    VisualTestContext,
};
use overterm_platform::Platform;

use super::going::{gone_to, rows, said};
use super::{APP, select, shown, with};
use crate::{EditorPane, History, Look, Options, Target, VimMemory};

const BACK: &str = if cfg!(target_os = "macos") { "ctrl--" } else { "alt-left" };
const FORWARD: &str = if cfg!(target_os = "macos") { "ctrl-_" } else { "alt-right" };

/// As something that takes the person elsewhere does it.
fn jump(pane: &Entity<EditorPane>, to: usize, cx: &mut VisualTestContext) {
    pane.update(cx, |pane, cx| pane.leave_place(cx));
    select(pane, &[to..to], cx);
}

fn read(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    super::serving::until("it is read", cx, |cx| !pane.read_with(cx, |pane, _| pane.is_reading()));
}

#[gpui::test]
fn back_to_where_one_was(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    fs::write(&file, "one two three\n").unwrap();
    let platform = Platform::isolated(APP).unwrap();
    let (pane, cx) = with(cx, |window, cx| {
        EditorPane::open(file, &platform, Options::default(), Look::default(), window, cx)
    });
    read(&pane, cx);
    cx.simulate_keystrokes(BACK);
    assert_eq!(said(&pane, cx).as_deref(), Some("Nowhere to go back to"));
    jump(&pane, 8, cx);
    jump(&pane, 4, cx);
    cx.simulate_keystrokes(BACK);
    assert_eq!((shown(&pane, cx), said(&pane, cx)), ("one two |three\n".into(), None));
    // The places go with the text.
    select(&pane, &[0..4], cx);
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes(FORWARD);
    assert_eq!(shown(&pane, cx), "|two three\n");
    cx.simulate_keystrokes(FORWARD);
    assert_eq!(said(&pane, cx).as_deref(), Some("Nowhere to go forward to"));
    jump(&pane, 9, cx);
    // The buttons at a mouse's side.
    let middle = cx.update(|window, _| window.viewport_size().center());
    let press = |direction, cx: &mut VisualTestContext| {
        cx.simulate_mouse_down(middle, MouseButton::Navigate(direction), Modifiers::default());
        cx.simulate_mouse_up(middle, MouseButton::Navigate(direction), Modifiers::default());
        cx.run_until_parked();
    };
    press(NavigationDirection::Back, cx);
    assert_eq!(shown(&pane, cx), "|two three\n");
    press(NavigationDirection::Forward, cx);
    assert_eq!(shown(&pane, cx), "two three|\n");
    // And in Vim's normal mode, whose keys these aren't.
    pane.update_in(cx, |pane, window, cx| pane.set_vim(Some(VimMemory::default()), window, cx));
    cx.simulate_keystrokes(BACK);
    assert_eq!(shown(&pane, cx), "|two three\n");
}

#[gpui::test]
fn back_to_another_file(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let files = ["a.txt", "b.txt"].map(|name| folder.path().join(name));
    files.iter().for_each(|file| fs::write(file, "one two\n").unwrap());
    let platform = Platform::isolated(APP).unwrap();
    let options = Options { history: History::default(), ..Options::default() };
    let make = |window: &mut gpui::Window, cx: &mut gpui::App| {
        files.clone().map(|file| {
            let (options, platform) = (options.clone(), &platform);
            cx.new(|cx| EditorPane::open(file, platform, options, Look::default(), window, cx))
        })
    };
    let (_, cx) = super::of_text("", Options::default(), cx);
    let [one, other] = cx.update(make);
    read(&one, cx);
    read(&other, cx);
    let (from_one, from_other) = (gone_to(&one, cx), gone_to(&other, cx));
    select(&one, &[4..4], cx);
    one.update(cx, |pane, cx| pane.leave_place(cx));
    select(&other, &[2..2], cx);
    other.update(cx, |pane, cx| pane.go_through(true, cx));
    let there = |file: usize, at: usize| Target::Place { file: files[file].clone(), place: at..at };
    assert_eq!(*from_other.borrow(), [there(0, 4)]);
    // The app does as it is told.
    one.update(cx, |pane, cx| pane.go_to(&from_other.borrow()[0], cx));
    one.update(cx, |pane, cx| pane.go_through(false, cx));
    assert_eq!(*from_one.borrow(), [there(1, 2)]);
}

#[gpui::test]
fn to_a_line(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    fs::write(&file, "one\n  two şey\nthree").unwrap();
    let (pane, cx) = super::of_file(&file, &Platform::isolated(APP).unwrap(), cx);
    read(&pane, cx);
    let go = |typed: &str, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("ctrl-g");
        cx.simulate_input(typed);
        cx.run_until_parked();
        let rows = rows(&pane, cx).unwrap();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let is_open = pane.read_with(cx, |pane, _| pane.picker.is_some());
        (rows, is_open, shown(&pane, cx))
    };
    let is_at = |row: &str, text: &str| (vec![row.to_owned()], false, text.to_owned());
    assert_eq!(go("2", cx), is_at("|Line 2|two şey", "one\n«  two şey»\nthree"));
    assert_eq!(go("2:8", cx), is_at("|Line 2, column 8|two şey", "one\n  two ş|ey\nthree"));
    // The most there is, and the least.
    assert_eq!(go("2:99", cx), is_at("|Line 2, column 10|two şey", "one\n  two şey|\nthree"));
    assert_eq!(go(" 70 : ", cx), is_at("|Line 3|three", "one\n  two şey\n«three»"));
    assert_eq!(go("0:0", cx), is_at("|Line 1, column 1|one", "|one\n  two şey\nthree"));
    let huge = go("99999999999999999999999", cx);
    assert_eq!(huge, (Vec::new(), true, "|one\n  two şey\nthree".to_owned()));
    // Without a line it says where one is, and Return is no way out.
    cx.simulate_keystrokes("escape");
    let nothing = go("x", cx);
    assert_eq!((nothing.0, nothing.1), (Vec::new(), true));
    let empty = pane.read_with(cx, |pane, _| pane.picker.as_ref().unwrap().empty());
    assert_eq!(empty, "Line 1 of 3");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(BACK);
    assert_eq!(shown(&pane, cx), "one\n  two şey\n|three");
    // To Vim what is selected is its visual mode, which nobody asked for.
    pane.update_in(cx, |pane, window, cx| pane.set_vim(Some(VimMemory::default()), window, cx));
    assert_eq!(go("2", cx).2, "one\n|  two şey\nthree");
}
