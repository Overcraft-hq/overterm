//! What can be done now, and what a key does that can't.

use gpui::{TestAppContext, actions};

use super::support::{BOARDS, Scripted, Stage, note};
use crate::commands::{self, *};

fn can(stage: &mut Stage) -> Vec<&'static str> {
    stage.cx.run_until_parked();
    stage.cx.update(|window, cx| {
        let all = commands::all().iter();
        all.filter(|it| window.is_action_available(&*it.action(), cx)).map(|it| it.id).collect()
    })
}

fn does<A: gpui::Action + Default>(stage: &mut Stage) {
    let id = command::<A>().id;
    assert!(can(stage).contains(&id), "{id} can't be done");
    stage.cx.dispatch_action(A::default());
    stage.cx.run_until_parked();
}

#[gpui::test]
fn each_is_there_while_there_is_something_to_do_it_for(cx: &mut TestAppContext) {
    let host = Scripted::colored(true);
    host.boards.set(&BOARDS);
    let mut stage = Stage::with(host, cx, 1);
    let alone = can(&mut stage);
    let ids = ["groups.stash", "splits.zoom", "tabs.next", "tabs.back", "tabs.reopenClosed"];
    assert!(ids.iter().all(|it| !alone.contains(it)), "{alone:?}");
    // One that failed, one closed, two in an island and two panes.
    let first = stage.ids()[0];
    let other = stage.update(|it, window, cx| it.new_tab(window, cx));
    let gone = stage.update(|it, window, cx| it.new_tab(window, cx));
    stage.feed(first, "\x07");
    stage.close(gone);
    stage.answer("Close Tab");
    does::<GroupTabs>(&mut stage);
    stage.cx.simulate_keystrokes("enter");
    does::<SplitRight>(&mut stage);
    let now = can(&mut stage);
    let missing: Vec<_> =
        commands::all().iter().map(|it| it.id).filter(|it| !now.contains(it)).collect();
    let numbered = (2..=9).map(|it| format!("groups.goto{it}"));
    let expected: Vec<String> =
        ["agents.queuePrompt".into(), "tabs.copyLink".into(), "file.saveAll".into()]
            .into_iter()
            .chain(numbered)
            .chain(["tabs.forward".into()])
            .collect();
    assert_eq!(missing, expected);
    // Back there is nothing to group by its number, or to step to.
    assert_eq!(stage.read(|it, _| it.tabs.selected_id()), Some(other));
    does::<GoBack>(&mut stage);
    assert!(can(&mut stage).contains(&"tabs.forward"));
}

#[gpui::test]
fn those_only_a_menu_has(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let id = stage.ids()[1];
    let is = |stage: &mut Stage| {
        stage.read(|it, _| {
            let tab = it.tabs.get(id).unwrap();
            (tab.is_pinned(), tab.muted, tab.activity.needs_attention())
        })
    };
    does::<PinTab>(&mut stage);
    does::<MuteTab>(&mut stage);
    does::<MarkUnread>(&mut stage);
    assert_eq!(is(&mut stage), (true, true, true));
    assert!(!can(&mut stage).contains(&"tabs.markUnread"), "it is already");
    does::<PinTab>(&mut stage);
    does::<MuteTab>(&mut stage);
    let (pinned, muted, _) = is(&mut stage);
    assert!(!pinned && !muted);
    // Of the panes: the one with the keyboard.
    does::<SplitDown>(&mut stage);
    let panes = |stage: &mut Stage| {
        stage.read(|it, _| (it.front().unwrap(), it.tabs.get(id).unwrap().panes.leaves()))
    };
    let (front, before) = panes(&mut stage);
    does::<SwapPanes>(&mut stage);
    let (still, after) = panes(&mut stage);
    assert_eq!((still, &after), (front, &before.iter().rev().copied().collect()));
    does::<RenamePane>(&mut stage);
    stage.cx.simulate_input("mine");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.read(|it, _| it.panes[&front].name.clone()).as_deref(), Some("mine"));
    does::<MovePaneOut>(&mut stage);
    assert_eq!(stage.ids().len(), 3);
    assert!(!can(&mut stage).contains(&"splits.moveToNewTab"));
}

/// In the window and in any other.
#[gpui::test]
fn all_that_is_unsaved_is_saved(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let (first, second) = (stage.note("/w/a.rs"), stage.note("/w/b.rs"));
    let set = |stage: &mut Stage, is: bool| {
        note(&first).unsaved.set(is);
        note(&second).unsaved.set(is);
        stage.update(|it, window, cx| it.item_changed(window, cx));
    };
    assert!(!can(&mut stage).contains(&"file.saveAll"));
    set(&mut stage, true);
    // The one in front alone.
    stage.cx.dispatch_action(overterm_field::edit::Save);
    assert_eq!((note(&first).unsaved.get(), note(&second).unsaved.get()), (true, false));
    set(&mut stage, true);
    does::<SaveAll>(&mut stage);
    assert_eq!((note(&first).unsaved.get(), note(&second).unsaved.get()), (false, false));
}

/// What runs in the terminal has asked for every key there is.
#[gpui::test]
fn a_key_with_nothing_to_do_is_still_the_windows(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let id = stage.ids()[0];
    stage.feed(id, "\x1b[>1u");
    let pane = stage.pane(id);
    let written = |stage: &mut Stage| stage.cx.update(|_, cx| pane.read(cx).written());
    let before = written(&mut stage);
    // As this system calls them: with Shift some are another sign's.
    let pressed = |it: &Command, cx: &gpui::App| {
        let keys = cx.key_bindings();
        let keys = keys.borrow();
        let action = it.action();
        let own = keys.bindings_for_action(&*action).next()?;
        let own = own.keystrokes().iter().map(|it| it.inner().unparse(gpui::OperatingSystem::Mac));
        Some(own.collect::<Vec<_>>().join(" "))
    };
    let keys: Vec<_> = stage.cx.update(|_, cx| {
        let own = commands::all().iter().filter(|it| !it.own_keys(cx).is_empty());
        own.map(|it| (it.id, pressed(it, cx).expect("it is bound"))).collect()
    });
    let reopens = keys.iter().find(|it| it.0 == "tabs.reopenClosed").unwrap().1.clone();
    let now = can(&mut stage);
    let idle: Vec<_> = keys.into_iter().filter(|it| !now.contains(&it.0)).collect();
    assert!(idle.iter().any(|it| it.0 == "tabs.reopenClosed"));
    for (id, key) in &idle {
        stage.cx.simulate_keystrokes(key);
        assert_eq!(written(&mut stage), before, "{id}");
    }
    // Without them it would have heard.
    stage.cx.update(|_, cx| cx.clear_key_bindings());
    stage.cx.simulate_keystrokes(&reopens);
    assert_ne!(written(&mut stage), before);
}

/// The system lists the windows by it.
#[gpui::test]
fn a_window_is_called_what_is_in_front(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    assert_eq!(stage.cx.window_title().as_deref(), Some("tab 2"));
    stage.cx.dispatch_action(PreviousTab);
    stage.cx.run_until_parked();
    assert_eq!(stage.cx.window_title().as_deref(), Some("tab 1"));
    let first = stage.ids()[0];
    stage.title(first, "make");
    stage.cx.run_until_parked();
    assert_eq!(stage.cx.window_title().as_deref(), Some("make"));
    stage.update(|it, window, cx| it.begin_rename(first, window, cx));
    stage.cx.simulate_input("mine");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.cx.window_title().as_deref(), Some("mine"));
}

/// By the names that the Swift app gave them, which people's
/// `keybindings.json` have. The words are its menus', and in these its page of
/// keys says them otherwise.
#[test]
fn the_settings_have_our_commands() {
    let mut other = Vec::new();
    for one in commands::all() {
        let known = overterm_settings::keybindings::command(one.id).map(|it| it.title);
        if known != Some(one.title) {
            other.push((one.id, one.title, known));
        }
    }
    let expected = [
        ("file.saveAll", "Save All", Some("Save All (the editor)")),
        ("tabs.close", "Close", Some("Close (the pane, or the tab)")),
        ("search.files", "Search Terminal & Files…", Some("Search Terminal & Files")),
        ("splits.rename", "Rename Pane…", Some("Rename Pane")),
        // A file has a tab here, and is what is in front then.
        ("columns.terminal", "Focus the Tab", Some("Focus the Terminal")),
        // The system's own.
        ("window.zoom", "Zoom", None),
    ];
    assert_eq!(other, expected);
}

actions!(tests, [About]);

/// Some of the app's, and one of its own.
pub(super) fn menus() -> Vec<gpui::Menu> {
    use gpui::{Menu, MenuItem};
    use overterm_field::edit;
    let action = |name: &'static str, action| MenuItem::Action {
        name: name.into(),
        action,
        os_action: None,
        checked: false,
        disabled: false,
    };
    let of = |it: &'static Command| action(it.title, it.action());
    let panes = Menu::new("Panes").items([of(command::<SplitRight>()), of(command::<ZoomPane>())]);
    vec![
        Menu::new("Overterm").items([MenuItem::action("About Overterm", About)]),
        Menu::new("Edit").items([
            MenuItem::action("Undo", edit::Undo),
            MenuItem::action("Copy", edit::Copy),
            MenuItem::action("Paste", edit::Paste),
        ]),
        Menu::new("View").items([
            of(command::<ToggleSidebar>()),
            MenuItem::separator(),
            MenuItem::submenu(panes),
        ]),
    ]
}

/// Where the system has no bar for them, a button at the strip's end has the
/// menus as one.
#[gpui::test]
fn the_menus_as_one(cx: &mut TestAppContext) {
    let presses_the_end = |stage: &mut Stage| {
        // The system's own buttons may be behind it.
        let own = if cfg!(windows) { 138.0 } else { 0.0 };
        let width = stage.cx.update(|window, _| window.viewport_size().width);
        stage.click(gpui::point(width - gpui::px(own + 18.0), gpui::px(26.0)));
        stage.menu()
    };
    // Without any the last button is another.
    let mut stage = Stage::new(cx, 1);
    assert_eq!(presses_the_end(&mut stage)[0], "New Tab");
    let host = Scripted::colored(true);
    host.menus.set(menus);
    let mut stage = Stage::with(host, cx, 1);
    let id = stage.ids()[0];
    let heard = std::rc::Rc::new(std::cell::Cell::new(0));
    let hears = heard.clone();
    stage.cx.update(|_, cx| {
        cx.on_action(move |_: &About, _| hears.set(hears.get() + 1));
    });
    let open = |stage: &mut Stage| {
        assert_eq!(presses_the_end(stage), ["Overterm", "Edit", "View"]);
    };
    open(&mut stage);
    stage.choose("Overterm");
    stage.choose("About Overterm");
    assert_eq!(heard.get(), 1, "the app hears of it");
    // Beside it the window is still taken hold of; on it, it isn't. On Windows
    // the system knows that by itself.
    #[cfg(not(windows))]
    for (left, moves) in [(18.0, false), (300.0, true)] {
        let width = stage.cx.update(|window, _| window.viewport_size().width);
        let at = gpui::point(width - gpui::px(left), gpui::px(26.0));
        stage.press(at, 1);
        assert_eq!(stage.read(|it, cx| it.strip.read(cx).moves_window()), moves, "{left}");
        stage.release(at, 1);
        stage.cx.simulate_keystrokes("escape");
    }
    // Grey where there is nothing to do it to, by what has the keyboard.
    open(&mut stage);
    stage.choose("Edit");
    assert_eq!(stage.menu(), ["(Undo)", "(Copy)", "Paste"]);
    let keys = stage.read(|it, cx| it.menu().unwrap().read(cx).keys());
    let ghosttys = match cfg!(target_os = "macos") {
        true => [None, Some("⌘C".to_owned()), Some("⌘V".to_owned())],
        false => [None, Some("Ctrl+Shift+C".to_owned()), Some("Ctrl+Shift+V".to_owned())],
    };
    assert_eq!(keys, ghosttys);
    stage.cx.write_to_clipboard(gpui::ClipboardItem::new_string("pasted".into()));
    stage.cx.simulate_keystrokes("escape escape");
    // A menu in a menu, and the keyboard is the terminal's again.
    open(&mut stage);
    stage.choose("View");
    stage.choose("Panes");
    assert_eq!(stage.menu(), ["Split Right", "(Zoom Pane)"]);
    stage.choose("Split Right");
    assert_eq!(stage.read(|it, _| it.tabs.get(id).unwrap().panes.leaves().len()), 2);
    assert!(can(&mut stage).contains(&"splits.zoom"));
}

/// One key: the next failure below, then the tabs, then round in the pane.
#[gpui::test]
fn from_a_failure_to_a_tab(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    let fails = |name: &str| {
        let printed = "says\r\n".repeat(90);
        format!("\x1b]133;A\x07$ \x1b]133;B\x07{name}\r\n\x1b]133;C\x07{printed}\x1b]133;D;1\x07")
    };
    let prompt = "\x1b]133;A\x07$ \x1b]133;B\x07";
    assert!(!can(&mut stage).contains(&"tabs.nextAttention"));
    stage.feed(ids[1], &(fails("one") + &fails("two") + prompt));
    assert!(can(&mut stage).contains(&"tabs.nextAttention"));
    let seen = |stage: &mut Stage| {
        let pane = stage.pane(ids[1]);
        let text = stage.cx.update(|_, cx| pane.read(cx).text());
        text.lines().next().unwrap().trim_end().to_owned()
    };
    let key = if cfg!(target_os = "macos") { "alt-cmd-down" } else { "ctrl-shift-y" };
    stage.cx.simulate_keystrokes(key);
    assert_eq!((stage.selected().as_str(), seen(&mut stage).as_str()), ("tab 2", "$ one"));
    // On the way down a tab has to wait; at the end of it, it is next.
    stage.feed(ids[0], "\x07");
    stage.cx.simulate_keystrokes(key);
    assert_eq!((stage.selected().as_str(), seen(&mut stage).as_str()), ("tab 2", "$ two"));
    stage.cx.simulate_keystrokes(key);
    assert_eq!(stage.selected(), "tab 1");
}
