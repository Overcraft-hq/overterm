use std::time::Duration;

use ghostty_config::Action;
use gpui::TestAppContext;

use super::support::{Stage, note};
use crate::Wishes;

#[gpui::test]
fn closing_a_tab_asks(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.close(ids[1]);
    let (asks, says) = stage.question().unwrap();
    assert_eq!((asks.as_str(), says.as_str()), ("Close “tab 2”?", "Its shell is idle."));
    // What it asks about is in front.
    assert_eq!(stage.selected(), "tab 2");
    stage.answer("Cancel");
    assert_eq!(stage.titles().len(), 3);
    stage.close(ids[1]);
    stage.answer("Close Tab");
    assert_eq!(stage.titles(), ["tab 1", "tab 3"]);
    // Nothing ran in it: there is nothing to wait for.
    assert!(stage.read(|it, _| it.tabs.closing().is_empty()));
}

#[gpui::test]
fn one_question_at_a_time(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    stage.close(ids[0]);
    stage.close(ids[1]);
    stage.update(|it, window, cx| it.close_window(window, cx));
    stage.answer("Cancel");
    assert_eq!(stage.question(), None);
    // And the next one is asked again.
    stage.close(ids[1]);
    assert!(stage.question().is_some());
}

#[gpui::test]
fn what_runs_goes_on_for_half_a_minute(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    stage.runs(ids[0]);
    stage.close(ids[0]);
    let (_, says) = stage.question().unwrap();
    assert!(says.starts_with("Still running: “tab 1”. It keeps running for 30 seconds"), "{says}");
    stage.answer("Close Tab");
    assert_eq!(stage.titles(), ["tab 2"]);
    // What it says meanwhile is heard.
    let pane = stage.read(|it, _| it.tabs.closing()[0].tab.focused);
    stage.update(|it, window, cx| {
        let pane = it.panes[&pane].terminal().unwrap().clone();
        pane.update(cx, |pane, cx| pane.feed(b"\x1b]2;still here\x07", window, cx));
    });
    stage.cx.executor().advance_clock(Duration::from_secs(20));
    stage.cx.run_until_parked();
    stage.update(|it, window, cx| it.reopen(window, cx));
    assert_eq!(stage.titles(), ["still here", "tab 2"]);
    assert_eq!(stage.selected(), "still here");
    assert_eq!(stage.ids()[0], ids[0]);
    // Closed again, and not taken back in time.
    stage.close(ids[0]);
    stage.answer("Close Tab");
    stage.cx.executor().advance_clock(Duration::from_secs(32));
    stage.cx.run_until_parked();
    assert!(stage.read(|it, _| it.tabs.closing().is_empty()));
    assert_eq!(stage.read(|it, _| it.panes.len()), 1);
}

#[gpui::test]
fn a_tab_can_end_at_once(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    stage.runs(ids[0]);
    stage.close(ids[0]);
    stage.answer("End Now");
    assert_eq!(stage.titles(), ["tab 2"]);
    assert!(stage.read(|it, _| it.tabs.closing().is_empty()));
}

#[gpui::test]
fn closing_the_others_asks_once(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 5);
    let ids = stage.ids();
    stage.update(|it, window, cx| {
        it.tabs.set_pinned(ids[0], true);
        it.settle(window, cx);
    });
    stage.runs(ids[2]);
    let others = stage.read(|it, _| it.closable(ids[1], false));
    assert_eq!(others, (ids[2..].to_vec(), vec![]));
    assert_eq!(stage.read(|it, _| it.closable(ids[3], true)).0, ids[4..]);
    stage.update(|it, window, cx| it.close_others(ids[1], false, window, cx));
    let (asks, says) = stage.question().unwrap();
    assert_eq!(asks, "Close 3 tabs?");
    assert!(says.starts_with("Still running: “tab 3”."), "{says}");
    stage.answer("Close 3 Tabs");
    assert_eq!(stage.titles(), ["tab 1", "tab 2"]);
    assert_eq!(stage.read(|it, _| it.tabs.closing().len()), 1);
}

/// What the strip hides is said, and goes by an answer of its own.
#[gpui::test]
fn closing_the_others_leaves_what_nobody_sees(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 5);
    let ids = stage.ids();
    let island = stage.island(&ids[2..4], "shop");
    stage.update(|it, window, cx| it.stash(island, window, cx));
    stage.runs(ids[2]);
    let ask = |stage: &mut Stage| {
        stage.update(|it, window, cx| it.close_others(ids[0], false, window, cx));
        stage.question().unwrap()
    };
    let (asks, says) = ask(&mut stage);
    assert_eq!(asks, "Close 2 tabs?");
    let known = "Their shells are idle.\n\nThe strip hides 2 more tabs: “shop” (stashed), 1 still running. They stay unless you close all.";
    assert_eq!(says, known);
    stage.answer("Cancel");
    assert_eq!(stage.ids().len(), 5);
    ask(&mut stage);
    stage.answer("Close 2 Tabs");
    assert_eq!(stage.ids().len(), 3);
    // Those that are left have no other in the strip.
    let left = stage.read(|it, _| it.closable(ids[0], false));
    assert_eq!(left, (vec![], ids[2..4].to_vec()));
    stage.update(|it, window, cx| it.new_tab(window, cx));
    ask(&mut stage);
    stage.answer("Close All 3 Tabs");
    assert_eq!(stage.titles(), ["tab 1"]);
    // What ran in them runs on, as with any other.
    assert_eq!(stage.read(|it, _| it.tabs.closing().len()), 1);
}

#[gpui::test]
fn a_pinned_tab_says_how_it_closes(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    stage.update(|it, window, cx| {
        it.tabs.set_pinned(ids[1], true);
        it.settle(window, cx);
        it.perform(&Action::CloseSurface, window, cx);
    });
    assert_eq!(stage.question(), None);
    assert_eq!(stage.menu(), ["(Pinned: unpin to close)", "-", "Unpin Tab"]);
    stage.choose("Unpin Tab");
    stage.update(|it, window, cx| it.perform(&Action::CloseSurface, window, cx));
    assert!(stage.question().is_some());
}

#[gpui::test]
fn a_shells_own_end_asks_nothing(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    let ended = stage.pane(ids[1]);
    stage.cx.update(|_, cx| {
        ended.update(cx, |_, cx| cx.emit(overterm_terminal::PaneEvent::Closed));
    });
    stage.cx.run_until_parked();
    assert_eq!(stage.question(), None);
    assert_eq!(stage.titles(), ["tab 1"]);
    // The last one takes the window with it.
    let last = stage.pane(ids[0]);
    stage.cx.update(|_, cx| {
        last.update(cx, |_, cx| cx.emit(overterm_terminal::PaneEvent::Closed));
    });
    stage.cx.run_until_parked();
    assert!(stage.is_closed());
}

#[gpui::test]
fn the_window_goes_with_its_last_tab(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let ids = stage.ids();
    stage.runs(ids[0]);
    stage.close(ids[0]);
    let (_, says) = stage.question().unwrap();
    // It has nowhere to come back to.
    assert_eq!(says, "Still running: “tab 1”. Closing kills it.");
    stage.answer("Close Tab");
    assert!(stage.is_closed());
}

#[gpui::test]
fn closing_the_window_asks(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.runs(ids[1]);
    stage.close(ids[1]);
    stage.answer("Close Tab");
    assert!(!stage.cx.simulate_close());
    stage.cx.run_until_parked();
    let (asks, says) = stage.question().unwrap();
    assert_eq!(asks, "Close the window and its 2 tabs?");
    // What is closed and still runs ends with it.
    assert!(says.contains("“tab 2”"), "{says}");
    stage.answer("Cancel");
    assert_eq!(stage.titles().len(), 2);
    stage.update(|it, window, cx| it.close_window(window, cx));
    stage.answer("Close Window");
    assert!(stage.is_closed());
}

#[gpui::test]
fn what_is_unsaved_is_asked_about(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let file = stage.note("/work/a.rs");
    let id = stage.ids()[1];
    note(&file).unsaved.set(true);
    stage.close(id);
    // The file asks for itself, and was told no.
    assert_eq!(stage.question(), None);
    assert_eq!(note(&file).asked.get(), 1);
    assert_eq!(stage.titles().len(), 2);
    note(&file).may_close.set(true);
    stage.close(id);
    assert_eq!(stage.titles(), ["tab 1"]);
    // One with nothing unsaved goes without a word.
    let file = stage.note("/work/b.rs");
    let id = stage.ids()[1];
    stage.close(id);
    assert_eq!((stage.question(), note(&file).asked.get()), (None, 0));
    assert_eq!(stage.titles(), ["tab 1"]);
}

#[gpui::test]
fn an_unsaved_file_keeps_the_window(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let file = stage.note("/work/a.rs");
    note(&file).unsaved.set(true);
    stage.update(|it, window, cx| it.close_window(window, cx));
    stage.answer("Close Window");
    assert_eq!(note(&file).asked.get(), 1);
    assert_eq!(stage.titles().len(), 2);
}

#[gpui::test]
fn a_closed_tab_is_opened_again(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    let root = if cfg!(windows) { "/C:" } else { "" };
    stage.feed(ids[1], &format!("\x1b]7;file://localhost{root}/work/shop\x07"));
    stage.update(|it, window, cx| {
        let tab = it.tabs.get_mut(ids[1]).unwrap();
        tab.custom_title = Some("server".into());
        tab.color = Some(overterm_layout::TabColor::Green);
        it.settle(window, cx);
    });
    stage.close(ids[1]);
    stage.answer("Close Tab");
    stage.note("/work/a.rs");
    let file = *stage.ids().last().unwrap();
    stage.close(file);
    assert_eq!(stage.titles(), ["tab 1", "tab 3"]);
    let again = if cfg!(target_os = "macos") { "cmd-shift-t" } else { "ctrl-shift-r" };
    stage.cx.simulate_keystrokes(again);
    assert_eq!(stage.titles(), ["tab 1", "tab 3", "a.rs"]);
    stage.cx.simulate_keystrokes(again);
    assert_eq!(stage.titles(), ["tab 1", "server", "tab 3", "a.rs"]);
    let opened = stage.host.opened.borrow().last().cloned().unwrap().unwrap();
    assert!(opened.ends_with("work/shop"));
    // And nothing more.
    stage.cx.simulate_keystrokes(again);
    assert_eq!(stage.titles().len(), 4);
}

#[gpui::test]
fn quitting_asks_once_for_every_window(cx: &mut TestAppContext) {
    let mut first = Stage::new(cx, 2);
    let mut second = Stage::new(cx, 1);
    let ids = first.ids();
    first.runs(ids[0]);
    first.cx.update(|_, cx| crate::quit(cx));
    first.cx.run_until_parked();
    let (asks, says) = second.question().unwrap();
    assert_eq!(asks, "Quit Overterm and close 3 tabs in 2 windows?");
    assert_eq!(says, "Still running: “tab 1”. Closing kills it.");
    // No second question while this one stands.
    first.cx.update(|_, cx| crate::quit(cx));
    first.close(ids[1]);
    second.answer("Cancel");
    assert_eq!(second.question(), None);
    assert_eq!((first.titles().len(), second.titles().len()), (2, 1));
    // And it can be asked again.
    first.cx.update(|_, cx| crate::quit(cx));
    first.cx.run_until_parked();
    assert!(second.question().is_some());
}

/// What nobody needs to be asked about goes at once, and whatever runs is still
/// asked about: in a tab, in the window, in the app.
#[gpui::test]
fn asked_only_when_something_runs(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    stage.host.wishes.set(Wishes { asks_always: false, ..Wishes::default() });
    let ids = stage.ids();
    stage.close(ids[0]);
    assert_eq!((stage.question(), stage.titles().len()), (None, 3));
    stage.runs(ids[1]);
    stage.close(ids[1]);
    assert!(stage.question().unwrap().1.starts_with("Still running"));
    stage.answer("Close Tab");
    assert_eq!(stage.titles().len(), 2);
    // Nothing runs in the two that are left, but the one that was closed runs on.
    let both = ids[2..].to_vec();
    stage.update(|it, window, cx| it.close_tabs(both, window, cx));
    stage.cx.run_until_parked();
    assert!(stage.question().is_some(), "it would have ended unsaid");
    stage.answer("Cancel");
    stage.update(|it, window, cx| it.close_window(window, cx));
    stage.cx.run_until_parked();
    assert!(stage.question().is_some());
    stage.answer("Cancel");
    stage.cx.update(|_, cx| crate::quit(cx));
    stage.cx.run_until_parked();
    assert!(stage.question().is_some());
    stage.answer("Cancel");
    // Its time is out: the window goes unasked.
    stage.cx.executor().advance_clock(Duration::from_secs(31));
    stage.cx.run_until_parked();
    stage.update(|it, window, cx| it.close_window(window, cx));
    stage.cx.run_until_parked();
    assert_eq!(*stage.host.gone.borrow(), [2]);
}

#[gpui::test]
fn a_closed_tab_runs_on_for_as_long_as_one_wants(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    let wish = |stage: &Stage, seconds| {
        let grace = Duration::from_secs(seconds);
        stage.host.wishes.set(Wishes { grace, ..Wishes::default() });
    };
    let runs_on = |stage: &mut Stage| stage.read(|it, _| it.tabs.closing().len());
    wish(&stage, 5);
    stage.runs(ids[0]);
    stage.close(ids[0]);
    assert!(stage.question().unwrap().1.contains("It keeps running for 5 seconds"));
    stage.answer("Close Tab");
    assert_eq!(runs_on(&mut stage), 1);
    stage.cx.executor().advance_clock(Duration::from_secs(6));
    stage.cx.run_until_parked();
    assert_eq!(runs_on(&mut stage), 0);
    wish(&stage, 0);
    stage.runs(ids[1]);
    stage.close(ids[1]);
    assert!(stage.question().unwrap().1.ends_with("Closing kills it."));
    stage.answer("Close Tab");
    assert_eq!((runs_on(&mut stage), stage.titles().len()), (0, 1));
}

#[gpui::test]
fn a_new_tab_is_beside_the_one_in_front_or_at_home(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let id = stage.ids()[0];
    let root = if cfg!(windows) { "/C:" } else { "" };
    stage.feed(id, &format!("\x1b]7;file://localhost{root}/work/shop\x07"));
    let opens = |stage: &mut Stage| {
        stage.update(|it, window, cx| {
            it.tabs.select(id);
            it.new_tab(window, cx);
        });
        stage.host.opened.borrow().last().cloned().unwrap()
    };
    assert!(opens(&mut stage).unwrap().ends_with("work/shop"));
    stage.host.wishes.set(Wishes { opens_at_home: true, ..Wishes::default() });
    assert_eq!(opens(&mut stage), None);
}

/// Files alone ask nothing, and what runs in a tab that was closed a moment ago
/// would end with them unasked.
#[gpui::test]
fn a_tab_that_runs_out_its_time_is_asked_about(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    stage.feed(tab, "\x1b]133;C;cmdline_url=npm%20run%20dev%20--token%20s3cret\x07");
    stage.cx.executor().advance_clock(Duration::from_secs(1));
    stage.runs(tab);
    let file = stage.note("/work/a.rs");
    stage.close(tab);
    stage.answer("Close Tab");
    assert_eq!(stage.titles(), ["a.rs"]);
    let says = "“tab 1: npm run dev --token ••••••”, closed a moment ago, still runs and \
                ends too.";
    let question = |asks: &str| Some((asks.to_owned(), says.to_owned()));
    // The window,
    stage.update(|it, window, cx| it.close_window(window, cx));
    stage.cx.run_until_parked();
    assert_eq!(stage.question(), question("Close the window?"));
    stage.answer("Cancel");
    // its last tab,
    let id = stage.ids()[0];
    stage.close(id);
    assert_eq!(stage.question(), question("Close “a.rs”?"));
    stage.answer("Cancel");
    // and the app.
    stage.cx.update(|_, cx| crate::quit(cx));
    stage.cx.run_until_parked();
    assert_eq!(stage.question(), question("Quit Overterm?"));
    stage.answer("Cancel");
    assert_eq!((stage.titles().len(), note(&file).asked.get()), (1, 0));
    assert_eq!(stage.read(|it, _| it.tabs.closing().len()), 1);

    // What ran there has ended by itself: there is nothing to ask.
    stage.host.busy.borrow_mut().clear();
    stage.update(|it, window, cx| it.close_window(window, cx));
    stage.cx.run_until_parked();
    assert_eq!(stage.question(), None);
    assert!(stage.is_closed());
}

/// A window with one tab that runs out its time, and the shell of the last one
/// has just ended by itself.
fn left_by_its_last_shell(cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    stage.runs(ids[0]);
    stage.close(ids[0]);
    stage.answer("Close Tab");
    let pane = stage.pane_id(ids[1]);
    stage.update(|it, window, cx| it.pane_ended(pane, window, cx));
    stage.cx.run_until_parked();
    stage
}

/// A shell's own end asks nothing for itself. Another tab's program isn't that
/// shell's to end.
#[gpui::test]
fn the_last_shells_end_asks_for_what_runs_elsewhere(cx: &mut TestAppContext) {
    let mut stage = left_by_its_last_shell(cx);
    let (asks, says) = stage.question().unwrap();
    assert_eq!(asks, "Close the window?");
    assert_eq!(says, "“tab 1”, closed a moment ago, still runs and ends too.");
    stage.answer("Bring It Back");
    assert_eq!((stage.titles(), stage.selected()), (vec!["tab 1".into()], "tab 1".into()));
    assert!(stage.read(|it, _| it.tabs.closing().is_empty() && !it.asking));
    // It is a tab like any other again.
    stage.cx.executor().advance_clock(Duration::from_secs(60));
    stage.cx.run_until_parked();
    assert_eq!(stage.titles().len(), 1);
}

#[gpui::test]
fn the_window_may_go_with_what_runs_elsewhere(cx: &mut TestAppContext) {
    let mut stage = left_by_its_last_shell(cx);
    stage.answer("Close Window");
    assert!(stage.is_closed());
}

/// Its time is out before anybody answers: there is nothing to bring back.
#[gpui::test]
fn a_question_that_nobody_answers_in_time(cx: &mut TestAppContext) {
    let mut stage = left_by_its_last_shell(cx);
    stage.cx.executor().advance_clock(Duration::from_secs(40));
    stage.cx.run_until_parked();
    stage.answer("Bring It Back");
    assert!(stage.is_closed());
}
