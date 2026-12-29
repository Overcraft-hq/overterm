use std::path::{Path, PathBuf};

use ghostty_config::{Action, CloseTab};
use gpui::{Focusable as _, TestAppContext, point, px};
use overterm_agents::card::Agent;
use overterm_layout::{TabColor, TabId};

use super::support::{Stage, note};
use crate::REVEAL;

#[gpui::test]
fn a_new_tab_lies_beside_the_one_in_front(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    assert_eq!(stage.titles(), ["tab 1", "tab 2", "tab 3"]);
    assert_eq!(stage.selected(), "tab 3");
    let first = stage.ids()[0];
    stage.update(|it, window, cx| it.go_to(first, window, cx));
    let new = stage.update(|it, window, cx| it.new_tab(window, cx));
    stage.title(new, "new");
    assert_eq!(stage.titles(), ["tab 1", "new", "tab 2", "tab 3"]);
    assert_eq!(stage.selected(), "new");
}

#[gpui::test]
fn a_new_tab_is_in_the_folder_of_the_one_in_front(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let first = stage.ids()[0];
    let folder = if cfg!(windows) { "/C:/work/shop" } else { "/work/shop" };
    stage.feed(first, &format!("\x1b]7;file://localhost{folder}\x07"));
    stage.update(|it, window, cx| it.new_tab(window, cx));
    let opened = stage.host.opened.borrow().last().cloned().unwrap();
    let wanted = folder.trim_start_matches(if cfg!(windows) { "/" } else { "" });
    assert_eq!(opened.as_deref(), Some(Path::new(wanted)));
    // One on another machine is no folder of ours.
    stage.feed(first, "\x1b]7;file://elsewhere/srv/www\x07");
    let directory = stage.read(|it, _| it.tabs.get(first).unwrap().directory.clone());
    assert_eq!(directory.as_deref(), Some(Path::new(wanted)));
}

/// Saved under a name in another folder, it is of that one from then on.
#[gpui::test]
fn a_file_saved_elsewhere_is_of_the_folder_it_is_in(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let item = stage.note("/work/shop/a.rs");
    let id = stage.update(|it, _, _| it.tabs.selected_id().unwrap());
    let directory =
        |stage: &mut Stage| stage.read(|it, _| it.tabs.get(id).unwrap().directory.clone().unwrap());
    assert_eq!(directory(&mut stage), Path::new("/work/shop"));
    *note(&item).path.borrow_mut() = "/work/site/b.rs".into();
    stage.update(|it, window, cx| it.item_changed(window, cx));
    assert_eq!(stage.selected(), "b.rs");
    assert_eq!(directory(&mut stage), Path::new("/work/site"));
    stage.update(|it, window, cx| it.new_tab(window, cx));
    let opened = stage.host.opened.borrow().last().cloned().unwrap();
    assert_eq!(opened.as_deref(), Some(Path::new("/work/site")));
    // One that has no file any more, or none yet, keeps the folder.
    *note(&item).path.borrow_mut() = "new".into();
    stage.update(|it, window, cx| it.item_changed(window, cx));
    assert_eq!(directory(&mut stage), Path::new("/work/site"));
}

#[gpui::test]
fn only_the_pane_in_front_is_shown_and_has_the_keyboard(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    for id in [ids[0], ids[2], ids[1]] {
        stage.update(|it, window, cx| it.go_to(id, window, cx));
        let pane = stage.pane(id);
        let focused = stage.cx.update(|window, cx| pane.focus_handle(cx).is_focused(window));
        assert!(focused);
    }
    // What isn't shown is never drawn, however much comes for it.
    let behind = stage.pane(ids[0]);
    let before = stage.cx.update(|_, cx| behind.read(cx).stats().frames);
    stage.feed(ids[0], "text for a tab behind\r\n");
    let after = stage.cx.update(|_, cx| behind.read(cx).stats().frames);
    assert_eq!(before, after);
    assert!(stage.cx.update(|_, cx| behind.read(cx).text()).contains("behind"));
}

#[gpui::test]
fn the_keys_step_over_the_tabs(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let mut press = |action: Action| {
        assert!(stage.update(|it, window, cx| it.perform(&action, window, cx)));
        stage.selected()
    };
    assert_eq!(press(Action::NextTab), "tab 1");
    assert_eq!(press(Action::PreviousTab), "tab 4");
    assert_eq!(press(Action::GotoTab(2)), "tab 2");
    assert_eq!(press(Action::GotoTab(40)), "tab 4");
    assert_eq!(press(Action::GotoTab(1)), "tab 1");
    assert_eq!(press(Action::LastTab), "tab 4");
    press(Action::MoveTab(-2));
    assert_eq!(stage.titles(), ["tab 1", "tab 4", "tab 2", "tab 3"]);
}

#[gpui::test]
fn a_key_that_has_nothing_to_do_is_left_to_the_program(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let can = |stage: &mut Stage, action: Action| stage.read(|it, _| it.can(&action));
    for action in [Action::NextTab, Action::PreviousTab, Action::GotoTab(1), Action::MoveTab(1)] {
        assert!(!can(&mut stage, action));
    }
    stage.update(|it, window, cx| it.new_tab(window, cx));
    assert!(can(&mut stage, Action::NextTab));
    assert!(can(&mut stage, Action::GotoTab(2)));
    assert!(!can(&mut stage, Action::GotoTab(3)));
}

#[gpui::test]
fn back_and_forward_over_the_tabs(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.update(|it, window, cx| it.go_to(ids[0], window, cx));
    let back = if cfg!(target_os = "macos") { "ctrl-cmd-[" } else { "ctrl-{" };
    let forward = if cfg!(target_os = "macos") { "ctrl-cmd-]" } else { "ctrl-}" };
    stage.cx.simulate_keystrokes(back);
    assert_eq!(stage.selected(), "tab 3");
    stage.cx.simulate_keystrokes(back);
    assert_eq!(stage.selected(), "tab 2");
    stage.cx.simulate_keystrokes(forward);
    assert_eq!(stage.selected(), "tab 3");
    // A tab that is gone is passed over.
    stage.close(ids[1]);
    stage.answer("Close Tab");
    stage.cx.simulate_keystrokes(back);
    assert_eq!(stage.selected(), "tab 1");
}

#[gpui::test]
fn a_file_is_opened_once(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    stage.note("/work/a.rs");
    stage.note("/work/b.rs");
    assert_eq!(stage.titles(), ["tab 1", "a.rs", "b.rs"]);
    stage.note("/work/a.rs");
    assert_eq!(stage.titles(), ["tab 1", "a.rs", "b.rs"]);
    assert_eq!(stage.selected(), "a.rs");
}

#[gpui::test]
fn a_terminal_that_cannot_start_says_why(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    stage.host.fails.set(true);
    let id = stage.update(|it, window, cx| it.new_tab(window, cx));
    assert_eq!(stage.titles().len(), 2);
    let pane = stage.pane_id(id);
    assert!(stage.read(|it, _| it.panes[&pane].terminal().is_none()));
}

#[gpui::test]
fn a_tab_that_works_behind_another_marks_itself(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    let activity =
        |stage: &mut Stage| stage.read(|it, _| it.tabs.get(ids[0]).unwrap().activity.clone());
    stage.feed(ids[0], "\x1b]9;4;1;40\x07");
    assert_eq!(activity(&mut stage).percent(), Some(40));
    stage.feed(ids[0], "\x1b]9;4;0;0\x07");
    assert!(!activity(&mut stage).is_working());
    stage.feed(ids[0], "\x1b]9;Ready for you\x07");
    assert!(activity(&mut stage).needs_attention());
    // To it by the key, and it has said what it had to say.
    let next = if cfg!(target_os = "macos") { "alt-cmd-down" } else { "ctrl-shift-y" };
    stage.cx.simulate_keystrokes(next);
    assert_eq!(stage.selected(), "tab 1");
    assert!(!activity(&mut stage).needs_attention());
}

#[gpui::test]
fn what_a_tab_runs_is_its_icon(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let first = stage.ids()[0];
    let tiles = |stage: &mut Stage| {
        let tiles = stage.read(|it, _| it.tiles(it.tabs.get(first).unwrap()));
        tiles.into_iter().map(|it| it.name).collect::<Vec<_>>()
    };
    let at_rest = tiles(&mut stage);
    stage.feed(
        first,
        "\x1b]133;A\x07$ \x1b]133;B\x07vim notes\r\n\x1b]133;C;cmdline_url=vim%20notes\x07",
    );
    // What is over at once isn't shown.
    assert_eq!(tiles(&mut stage), at_rest);
    stage.cx.executor().advance_clock(std::time::Duration::from_millis(500));
    stage.cx.run_until_parked();
    assert_ne!(tiles(&mut stage), at_rest);
    stage.feed(first, "\x1b]133;D;0\x07");
    assert_eq!(tiles(&mut stage), at_rest);
}

#[gpui::test]
fn a_tabs_menu_does_what_it_says(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    let open = |stage: &mut Stage, tab: usize| {
        let at = stage.name_of(ids[tab]);
        stage.update(|it, window, cx| it.tab_menu(ids[tab], at, window, cx));
    };
    open(&mut stage, 1);
    assert_eq!(
        stage.menu(),
        [
            "Rename Tab…",
            "Tab Info",
            "Suspend Tab",
            "Suspend Other Tabs…",
            "-",
            "Pin Tab",
            "Mute Tab",
            "Mark as Unread",
            "Color",
            "-",
            "New Tab to the Right",
            "Move Tab to New Window",
            "-",
            "Add Tab to New Group",
            "-",
            "Close Tab",
            "Close Other Tabs",
            "Close Tabs to the Right",
        ]
    );
    stage.choose("Pin Tab");
    assert_eq!(stage.titles(), ["tab 2", "tab 1", "tab 3"]);
    assert_eq!(stage.menu(), Vec::<String>::new());
    open(&mut stage, 1);
    assert!(stage.menu().contains(&"Unpin Tab".to_owned()));
    assert!(stage.menu().contains(&"(Close Tab)".to_owned()));
    stage.choose("Unpin Tab");
    open(&mut stage, 1);
    stage.choose("Color");
    assert_eq!(stage.menu().len(), 11);
    stage.choose("Cyan");
    let color = stage.read(|it, _| it.tabs.get(ids[1]).unwrap().color);
    assert_eq!(color, Some(TabColor::Cyan));
    open(&mut stage, 2);
    assert!(stage.menu().contains(&"(Close Tabs to the Right)".to_owned()));
    // Another menu in its place: the first is gone, not under it.
    open(&mut stage, 0);
    stage.choose("New Tab to the Right");
    assert_eq!(stage.ids().len(), 4);
}

#[gpui::test]
fn a_tabs_menu_says_where_it_is(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let folder = if cfg!(windows) { "/C:/work/shop" } else { "/work/shop" };
    stage.feed(tab, &format!("\x1b]7;file://localhost{folder}\x07"));
    // As the system writes it, which a shell on Windows may not.
    let folder = Path::new(if cfg!(windows) { r"C:\work\shop" } else { "/work/shop" });
    let shown = folder.display().to_string();
    let open = |stage: &mut Stage, tab: TabId| {
        let at = stage.name_of(tab);
        stage.update(|it, window, cx| it.tab_menu(tab, at, window, cx));
    };
    open(&mut stage, tab);
    let says = [format!("({shown})"), "Copy Working Directory".into(), REVEAL.into(), "-".into()];
    assert_eq!(stage.menu()[5..9], says);
    stage.choose("Copy Working Directory");
    let copied = |stage: &mut Stage| stage.read(|it, _| it.clipboard.clone().flatten());
    assert_eq!(copied(&mut stage), Some(shown));
    open(&mut stage, tab);
    stage.choose(REVEAL);
    // Of a file it is the file.
    let file = folder.join("main.rs");
    stage.note(&file.display().to_string());
    let tab = stage.read(|it, _| it.tabs.selected_id()).unwrap();
    open(&mut stage, tab);
    stage.choose("Copy Path");
    assert_eq!(copied(&mut stage), Some(file.display().to_string()));
    open(&mut stage, tab);
    stage.choose(REVEAL);
    assert_eq!(*stage.host.revealed.borrow(), [folder.to_owned(), file]);
}

#[gpui::test]
fn a_menu_by_the_keyboard(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    let at = stage.name_of(ids[0]);
    stage.update(|it, window, cx| it.tab_menu(ids[0], at, window, cx));
    // Rename, Tab Info, the two of suspending, Pin, Mute.
    stage.cx.simulate_keystrokes("down down down down down down enter");
    assert!(stage.read(|it, _| it.tabs.get(ids[0]).unwrap().muted));
    assert!(stage.read(|it, _| it.menu().is_none()));
    // The terminal has the keyboard again.
    let pane = stage.pane(ids[1]);
    assert!(stage.cx.update(|window, cx| pane.focus_handle(cx).is_focused(window)));
    stage.update(|it, window, cx| it.tab_menu(ids[0], at, window, cx));
    stage.cx.simulate_keystrokes("escape");
    assert!(stage.read(|it, _| it.menu().is_none()));
}

/// By the first letter of a line, and around.
#[gpui::test]
fn a_menus_line_by_its_letter(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let done = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut presses = |keys: &str| {
        let line = |name: &'static str| {
            let done = done.clone();
            crate::MenuItem::new(name, move |_, _| done.borrow_mut().push(name))
        };
        let entries = vec![
            line("build").enabled(false).into(),
            line("Build all").into(),
            crate::Entry::Line,
            line("test").into(),
            line("bench").into(),
        ];
        let at = gpui::point(gpui::px(50.), gpui::px(50.));
        stage.update(|it, window, cx| it.open_menu(entries, at, window, cx));
        stage.cx.simulate_keystrokes(keys);
        assert!(stage.read(|it, _| it.menu().is_none()));
        done.take()
    };
    assert_eq!(presses("b enter"), ["Build all"], "not one that can't be done");
    assert_eq!(presses("b b enter"), ["bench"]);
    assert_eq!(presses("b b b enter"), ["Build all"]);
    assert_eq!(presses("t x enter"), ["test"]);
    assert_eq!(presses("x enter escape"), [""; 0]);
}

#[gpui::test]
fn a_name_is_typed_in_its_place(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    let rename = |stage: &mut Stage| {
        stage.update(|it, window, cx| it.begin_rename(ids[0], window, cx));
    };
    rename(&mut stage);
    stage.cx.simulate_input("server");
    // A title of the program's meanwhile is no end of it.
    stage.title(ids[0], "something else");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.titles()[0], "server");
    rename(&mut stage);
    stage.cx.simulate_input("nothing");
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(stage.titles()[0], "server");
    // Emptied, it is the program's again.
    rename(&mut stage);
    stage.cx.simulate_keystrokes("backspace enter");
    assert_eq!(stage.titles()[0], "something else");
    // A press on another tab keeps what was typed.
    rename(&mut stage);
    stage.cx.simulate_input("kept");
    let other = stage.name_of(ids[1]);
    stage.click(other);
    assert_eq!(stage.titles()[0], "kept");
    assert_eq!(stage.selected(), "tab 2");
}

#[gpui::test]
fn a_pinned_tabs_name_is_asked_under_it(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    stage.update(|it, window, cx| {
        it.tabs.set_pinned(ids[0], true);
        it.settle(window, cx);
    });
    let at = stage.place(ids[0]).center();
    let rename = |stage: &mut Stage| {
        stage.press(at, 2);
        stage.release(at, 2);
    };
    let is_asked = |stage: &mut Stage| stage.read(|it, _| it.name_of(ids[0]).is_some());
    rename(&mut stage);
    stage.cx.simulate_input("server");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!((stage.titles()[0].as_str(), is_asked(&mut stage)), ("server", false));
    // The terminal has the keyboard again.
    let pane = stage.pane(ids[0]);
    assert!(stage.cx.update(|window, cx| pane.focus_handle(cx).is_focused(window)));
    rename(&mut stage);
    stage.cx.simulate_input("nothing");
    stage.cx.simulate_keystrokes("escape");
    assert_eq!((stage.titles()[0].as_str(), is_asked(&mut stage)), ("server", false));
    rename(&mut stage);
    stage.cx.simulate_keystrokes("backspace enter");
    assert_eq!(stage.titles()[0], "tab 1");
    // A press on it is no press beside it.
    rename(&mut stage);
    stage.cx.simulate_input("kept");
    let foot = stage.place(ids[0]).bottom();
    stage.click(point(at.x + px(60.0), foot + px(20.0)));
    assert!(is_asked(&mut stage));
    let other = stage.name_of(ids[1]);
    stage.click(other);
    assert_eq!((stage.titles()[0].as_str(), is_asked(&mut stage)), ("kept", false));
    assert_eq!(stage.selected(), "tab 2");
}

#[gpui::test]
fn the_apps_own_are_the_hosts(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    for action in [Action::NewWindow, Action::Quit, Action::ReloadConfig] {
        assert!(stage.update(|it, window, cx| it.perform(&action, window, cx)));
    }
    let performed = stage.host.performed.borrow().clone();
    assert_eq!(performed, [Action::NewWindow, Action::Quit, Action::ReloadConfig]);
    // Every one the window says it does, it does.
    let all = [Action::NewTab, Action::CloseSurface, Action::CloseTab(CloseTab::Other)];
    assert!(all.iter().all(crate::performs));
}

/// It is there while it is looked at, and what it reads goes with it.
#[gpui::test]
fn what_is_told_of_a_tab(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    let key = if cfg!(target_os = "macos") { "ctrl-cmd-i" } else { "ctrl-shift-x t" };
    let is_there = |stage: &mut Stage| {
        stage.cx.run_until_parked();
        let shown = stage.read(|it, _| it.info.is_some());
        let view = stage.host.info.borrow().as_ref().and_then(|it| it.upgrade()).is_some();
        assert_eq!(shown, view, "one without the other");
        shown
    };
    assert!(!is_there(&mut stage));
    stage.cx.simulate_keystrokes(key);
    assert!(is_there(&mut stage));
    // The same key again; Esc. The terminal has the keyboard then.
    stage.cx.simulate_keystrokes(key);
    assert!(!is_there(&mut stage));
    stage.cx.simulate_keystrokes(key);
    stage.cx.simulate_keystrokes("escape");
    assert!(!is_there(&mut stage));
    let front = stage.pane(ids[1]);
    stage.cx.simulate_keystrokes("x");
    assert!(stage.cx.update(|_, cx| front.read(cx).written().ends_with(b"x")));
    // Of a tab that isn't in front, by its menu; and a press elsewhere.
    let at = stage.name_of(ids[0]);
    stage.update(|it, window, cx| it.tab_menu(ids[0], at, window, cx));
    stage.choose("Tab Info");
    assert!(is_there(&mut stage));
    assert_eq!(stage.selected(), "tab 2");
    stage.click(point(px(700.0), px(500.0)));
    assert!(!is_there(&mut stage));
}

/// By a key, or a line of what the + has. It works in the folder that the person is in.
#[gpui::test]
fn an_agent_has_a_tab_beside_the_one_it_came_from(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    stage.update(|it, window, cx| it.go_to(ids[0], window, cx));
    let folder = if cfg!(windows) { "C:/tmp/shop" } else { "/tmp/shop" };
    let from_the_top = folder.trim_start_matches('/');
    stage.feed(ids[0], &format!("\x1b]7;file:///{from_the_top}\x07"));
    let (claude, codex) = match cfg!(target_os = "macos") {
        true => ("alt-cmd-c", "alt-cmd-x"),
        false => ("ctrl-shift-x c", "ctrl-shift-x x"),
    };
    stage.cx.simulate_keystrokes(claude);
    let shop = || Some(PathBuf::from(folder));
    assert_eq!(stage.host.agents.take(), [(Agent::Claude, shop())]);
    let now = stage.ids();
    assert_eq!((now[0], now[2]), (ids[0], ids[1]));
    assert_eq!(stage.read(|it, _| it.tabs().selected_id()), Some(now[1]));
    stage.cx.simulate_keystrokes(codex);
    stage.update(|it, window, cx| it.new_menu(point(px(500.0), px(40.0)), window, cx));
    let agents = ["Claude", "Codex", "opencode", "pi", "Gemini"];
    let lines = agents.map(|it| format!("New {it} Tab"));
    assert_eq!(stage.menu()[2..7], lines);
    // Only those that have a sandbox are offered with it.
    let held: Vec<_> = stage.menu().into_iter().filter(|it| it.ends_with("Isolated")).collect();
    assert_eq!(held, ["New Claude Tab, Isolated", "New Codex Tab, Isolated"]);
    stage.choose("New Gemini Tab");
    let asked = stage.host.agents.take().into_iter().map(|it| it.0);
    assert_eq!(asked.collect::<Vec<_>>(), [Agent::Codex, Agent::Gemini]);
    assert_eq!(stage.ids().len(), 5);
    stage.update(|it, window, cx| it.new_menu(point(px(500.0), px(40.0)), window, cx));
    stage.choose("New Codex Tab, Isolated");
    assert_eq!(stage.host.agents.take(), [(Agent::Codex, shop())]);
    assert_eq!(stage.host.isolated.take(), [false, false, false, true]);
}
