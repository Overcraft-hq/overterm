//! Tabs that go from one window to another.

use std::time::Duration;

use gpui::{TestAppContext, VisualContext as _};
use overterm_layout::{Goes, TabColor};

use super::support::{Scripted, Stage, note};
use crate::commands::{MoveGroupOut, MoveTabOut};

/// A window that opens for what another gives up, as the app opens one.
fn opened(from: &Stage, cx: &mut TestAppContext) -> Stage {
    let takes = from.host.takes.borrow_mut().pop().expect("something wants a window");
    let mut stage = Stage::with(Scripted::colored(true), cx, 0);
    assert!(stage.update(|it, window, cx| takes.put_into(it, window, cx)));
    stage
}

fn typed(stage: &mut Stage, tab: overterm_layout::TabId, keys: &'static str) -> bool {
    stage.cx.simulate_keystrokes(keys);
    let pane = stage.pane(tab);
    stage.cx.update(|_, cx| pane.read(cx).written().ends_with(keys.as_bytes()))
}

#[gpui::test]
fn a_tab_gets_a_window_of_its_own(cx: &mut TestAppContext) {
    let mut first = Stage::new(cx, 2);
    let [one, two] = first.ids()[..] else { panic!() };
    first.feed(two, "what was printed");
    first.update(|it, window, cx| {
        it.change(two, |tab| tab.color = Some(TabColor::Purple), window, cx);
        let pane = it.tabs.get(two).unwrap().focused;
        it.split(pane, None, window, cx);
    });
    first.title(two, "tab 2");
    let pane = first.pane(two);
    first.cx.dispatch_action(MoveTabOut);
    assert_eq!(first.titles(), ["tab 1", "tab 2"], "it is here until the other is there");
    let mut second = opened(&first, cx);
    assert_eq!((first.titles(), second.titles()), (vec!["tab 1".into()], vec!["tab 2".into()]));
    second.read(|it, _| {
        let tab = it.tabs.selected().unwrap();
        assert_eq!((tab.id, tab.color), (two, Some(TabColor::Purple)));
        assert_eq!((tab.panes.leaves().len(), it.panes.len()), (2, 2));
    });
    // The very same terminals, and the keyboard is where it was.
    assert_eq!(second.pane(two), pane);
    second.cx.run_until_parked();
    assert!(typed(&mut second, two, "x"));
    second.title(two, "make");
    assert_eq!((second.titles(), first.titles()), (vec!["make".into()], vec!["tab 1".into()]));
    // The first window goes on with what it has, and hears nothing of it.
    assert_eq!(first.read(|it, _| it.panes.len()), 1);
    assert_eq!(first.selected(), "tab 1");
    assert!(typed(&mut first, one, "y"));
}

#[gpui::test]
fn an_island_goes_with_all_its_tabs(cx: &mut TestAppContext) {
    let mut first = Stage::new(cx, 4);
    let ids = first.ids();
    let group = first.update(|it, window, cx| {
        let group = it.tabs.add_to_new_group(&[ids[1], ids[3]], Some("shop".into()), None);
        it.go_to(ids[1], window, cx);
        it.toggle_focus(group.unwrap(), window, cx);
        group.unwrap()
    });
    first.cx.dispatch_action(MoveGroupOut);
    let mut second = opened(&first, cx);
    assert_eq!(first.titles(), ["tab 1", "tab 3"]);
    assert_eq!(second.titles(), ["tab 2", "tab 4"]);
    second.read(|it, _| {
        assert_eq!(it.tabs.group(group).unwrap().name, "shop");
        assert_eq!(it.tabs.in_group(group).count(), 2);
    });
    assert!(first.read(|it, _| it.tabs.groups().is_empty() && it.tabs.focused_group().is_none()));
    // It is all the second has.
    second.cx.dispatch_action(MoveGroupOut);
    assert!(second.host.takes.borrow().is_empty());
}

/// The lines of a tab's menu that send it elsewhere, the greyed in brackets.
fn lines(stage: &mut Stage) -> Vec<String> {
    stage.update(|it, window, cx| {
        let tab = it.tabs.selected_id().unwrap();
        it.tab_menu(tab, gpui::Point::default(), window, cx);
    });
    let says = |it: &String| it.contains("Move Tab") || it.contains("move:");
    stage.menu().into_iter().filter(says).collect()
}

/// Sends the tab in front there by its menu.
fn send(stage: &mut Stage, to: &str) {
    lines(stage);
    stage.choose("Move Tab to Window");
    stage.choose(to);
}

#[gpui::test]
fn the_last_tab_takes_its_window_with_it(cx: &mut TestAppContext) {
    let mut first = Stage::new(cx, 2);
    let mut second = Stage::new(cx, 1);
    let other = second.ids()[0];
    second.title(other, "other");
    let two = first.ids()[1];
    // One closed a moment ago, and still running.
    let runs = first.pane(two).entity_id();
    first.host.busy.borrow_mut().push(runs);
    first.close(two);
    first.answer("Close Tab");
    assert_eq!(first.read(|it, _| it.tabs.closing().len()), 1);
    let window = first.cx.window_handle();
    send(&mut first, "other");
    assert!(!cx.windows().contains(&window), "nobody was asked");
    assert_eq!(*first.host.gone.borrow(), [0]);
    assert_eq!(second.titles(), ["other", "tab 1"]);
    assert_eq!(second.selected(), "tab 1");
    // It still counts down there, and comes back as the same.
    assert_eq!(second.read(|it, _| it.tabs.closing().len()), 1);
    let again = if cfg!(target_os = "macos") { "cmd-shift-t" } else { "ctrl-shift-r" };
    second.cx.simulate_keystrokes(again);
    assert_eq!(
        (second.titles(), second.selected()),
        (vec!["other".into(), "tab 1".into(), "tab 2".into()], "tab 2".into())
    );
    assert_eq!(second.pane(two).entity_id(), runs);
}

/// One closed a moment ago ends there when its time is out.
#[gpui::test]
fn a_closed_tab_ends_in_the_window_it_went_to(cx: &mut TestAppContext) {
    let mut first = Stage::new(cx, 2);
    let mut second = Stage::new(cx, 1);
    let (two, other) = (first.ids()[1], second.ids()[0]);
    second.title(other, "other");
    let runs = first.pane(two).entity_id();
    first.host.busy.borrow_mut().push(runs);
    first.close(two);
    first.answer("Close Tab");
    send(&mut first, "other");
    for _ in 0..32 {
        second.cx.executor().advance_clock(Duration::from_secs(1));
        second.cx.run_until_parked();
    }
    assert_eq!(second.read(|it, _| (it.tabs.closing().len(), it.panes.len())), (0, 2));
    assert!(second.read(|it, _| it.can_reopen()));
}

#[gpui::test]
fn the_menu_says_why_it_cant_go(cx: &mut TestAppContext) {
    let mut first = Stage::new(cx, 1);
    // The only one, and the only window: there is nowhere to go.
    assert_eq!(lines(&mut first), ["(Move Tab to New Window)"]);
    let mut second = Stage::new(cx, 1);
    let other = second.ids()[0];
    second.title(other, "other");
    assert_eq!(lines(&mut first), ["(Move Tab to New Window)", "Move Tab to Window"]);
    let item = first.note("/work/a.rs");
    assert_eq!(lines(&mut first), ["Move Tab to New Window", "Move Tab to Window"]);
    note(&item).stays.set(Some("is being saved"));
    let stays =
        ["(Can’t move: “a.rs” is being saved)", "(Move Tab to New Window)", "(Move Tab to Window)"];
    assert_eq!(lines(&mut first), stays);
    // Nor by the bar of menus, or when it began to be saved after the menu
    // was opened.
    first.cx.dispatch_action(MoveTabOut);
    assert!(first.host.takes.borrow().is_empty());
    let to = second.cx.update(|window, _| window.window_handle().downcast().unwrap());
    let go = |stage: &mut Stage| {
        stage.update(|it, window, cx| {
            let goes = Goes::Tab(it.tabs.selected_id().unwrap());
            it.move_to(goes, to, window, cx);
        });
    };
    go(&mut first);
    assert_eq!(first.titles(), ["tab 1", "a.rs"]);
    note(&item).stays.set(None);
    // The other has the file: it stays where it is.
    let there = second.note("/work/a.rs");
    lines(&mut first);
    first.choose("Move Tab to Window");
    assert_eq!(first.menu(), ["(a.rs: has “a.rs” already)"]);
    go(&mut first);
    assert_eq!(first.titles(), ["tab 1", "a.rs"]);
    assert!(note(&item).moves.borrow().is_empty() && note(&there).moves.borrow().is_empty());
    second.update(|it, window, cx| {
        let front = it.tabs.selected_id().unwrap();
        it.close_tabs(vec![front], window, cx);
    });
    note(&item).unsaved.set(true);
    send(&mut first, "other");
    assert_eq!(
        (first.titles(), second.titles()),
        (vec!["tab 1".into()], vec!["other".into(), "a.rs".into()])
    );
    assert_eq!(*note(&item).moves.borrow(), ["leaves", "enters"]);
    assert!(second.read(|it, cx| it.is_any_unsaved(cx)), "nobody was asked, and nothing is lost");
}

/// The question names the tabs there are: one that came meanwhile would end
/// with them, and nobody asked about it.
#[gpui::test]
fn a_window_that_asks_about_closing_takes_nothing(cx: &mut TestAppContext) {
    let mut first = Stage::new(cx, 2);
    let mut second = Stage::new(cx, 1);
    let other = second.ids()[0];
    second.title(other, "other");
    second.update(|it, window, cx| it.close_window(window, cx));
    assert!(second.cx.has_pending_prompt());
    lines(&mut first);
    first.choose("Move Tab to Window");
    assert_eq!(first.menu(), ["(other: asks about closing)"]);
    let to = second.cx.update(|window, _| window.window_handle().downcast().unwrap());
    first.update(|it, window, cx| {
        let goes = Goes::Tab(it.tabs.selected_id().unwrap());
        it.move_to(goes, to, window, cx);
    });
    assert_eq!((first.titles().len(), second.titles().len()), (2, 1));
    second.answer("Cancel");
    send(&mut first, "other");
    assert_eq!((first.titles().len(), second.titles().len()), (1, 2));
}

/// A program waits for an answer in this window.
#[gpui::test]
fn one_that_asks_something_stays(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let two = stage.ids()[1];
    let pane = stage.pane(two);
    stage.cx.update(|_, cx| {
        pane.update(cx, |pane, cx| pane.type_text("", cx));
    });
    stage.cx.write_to_clipboard(gpui::ClipboardItem::new_string("text".into()));
    stage.feed(two, "\x1b]52;c;dGV4dA==\x07\x1b]52;c;?\x07");
    assert!(stage.cx.has_pending_prompt());
    let lines = lines(&mut stage);
    assert_eq!(lines[0], "(Can’t move: “tab 2” asks something)");
    stage.cx.simulate_prompt_answer("Deny");
    stage.cx.run_until_parked();
    assert_eq!(self::lines(&mut stage), ["Move Tab to New Window"]);
}
