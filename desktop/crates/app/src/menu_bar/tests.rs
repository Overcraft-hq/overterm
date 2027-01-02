use std::path::PathBuf;

use gpui::{OwnedMenu, OwnedMenuItem, TestAppContext, VisualTestContext, WindowHandle};
use overterm_editor::EditorPane;
use overterm_terminal::TerminalSettings;
use overterm_window::Workspace;

use super::*;
use crate::editing::Editing;
use crate::host::{First, document_of, workspace};

/// Every line, under the menus it is in.
fn lines() -> Vec<(String, Box<dyn gpui::Action>)> {
    fn of(menu: OwnedMenu, over: &str, all: &mut Vec<(String, Box<dyn gpui::Action>)>) {
        let over = format!("{over}{} > ", menu.name);
        for item in menu.items {
            match item {
                OwnedMenuItem::Action { name, action, .. } => {
                    all.push((format!("{over}{name}"), action));
                }
                OwnedMenuItem::Submenu(menu) => of(menu, &over, all),
                OwnedMenuItem::Separator | OwnedMenuItem::SystemMenu(_) => {}
            }
        }
    }
    let mut all = Vec::new();
    for menu in menus() {
        of(menu.owned(), "", &mut all);
    }
    all
}

/// The key GPUI writes beside a line.
fn key(action: &dyn gpui::Action, cx: &App) -> Option<String> {
    let keys = cx.key_bindings();
    let keys = keys.borrow();
    let mut all = keys.bindings_for_action(action).collect::<Vec<_>>();
    all.sort_by_key(|it| it.predicate().is_some());
    let [key] = all.first()?.keystrokes() else { return None };
    Some(key.inner().unparse(gpui::OperatingSystem::Mac))
}

fn bind(theirs: &[&str], cx: &mut App) {
    let theirs = TerminalSettings::keys().with(theirs);
    cx.clear_key_bindings();
    bind_keys(&theirs, cx);
    overterm_window::bind_keys(&theirs, &PANELS, cx);
    overterm_editor::bind_keys(cx);
    overterm_preview::bind_keys(cx);
    overterm_notes_view::bind_keys(cx);
}

#[cfg(target_os = "macos")]
fn key_of(name: &str, cx: &App) -> Option<String> {
    let all = lines();
    let line = all.iter().find(|it| it.0.ends_with(&format!("> {name}")));
    key(&*line.unwrap_or_else(|| panic!("no {name}")).1, cx)
}

#[gpui::test]
fn no_line_is_there_twice(cx: &mut TestAppContext) {
    cx.update(|cx| bind(&[], cx));
    // A Mac has three more, to hide apps and for its secure keyboard entry.
    let count = if cfg!(target_os = "macos") { 169 } else { 166 };
    let mut names: Vec<String> = lines().into_iter().map(|it| it.0).collect();
    assert_eq!(names.len(), count);
    names.sort();
    names.dedup();
    assert_eq!(names.len(), count);
    let all = lines();
    for (at, (name, action)) in all.iter().enumerate() {
        assert!(all[..at].iter().all(|it| !it.1.partial_eq(&**action)), "{name}");
    }
    // Of all that has a key, no two have the same.
    let mut keys: Vec<_> =
        cx.update(|cx| lines().iter().filter_map(|it| key(&*it.1, cx)).collect());
    let count = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), count);
}

/// A Mac's: the others have no bar.
#[cfg(target_os = "macos")]
#[gpui::test]
fn a_line_shows_the_key_the_person_chose(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bind(&[], cx);
        for (name, is) in [
            ("Hide Overterm", "cmd-h"),
            ("Quit Overterm", "cmd-q"),
            ("New Tab", "cmd-t"),
            ("Save", "cmd-s"),
            ("Save As…", "shift-cmd-s"),
            ("Save All", "alt-cmd-s"),
            ("Fold", "alt-cmd-["),
            ("Reopen Closed Tab", "shift-cmd-t"),
            ("Undo", "cmd-z"),
            ("Redo", "shift-cmd-z"),
            ("Cut", "cmd-x"),
            ("Copy", "cmd-c"),
            ("Paste", "cmd-v"),
            ("Select All", "cmd-a"),
            ("Find…", "cmd-f"),
            ("Minimize", "cmd-m"),
            ("Zoom Pane", "shift-cmd-↩"),
            ("Go to Group 3", "ctrl-cmd-3"),
        ] {
            let key = key_of(name, cx).unwrap_or_default();
            let held = |key: &str| {
                let mut all: Vec<String> = key.split('-').map(str::to_owned).collect();
                all.sort();
                all
            };
            assert_eq!(held(&key), held(is), "{name}");
        }
        assert_eq!(key_of("Mute / Unmute Tab", cx), None);
        bind(&["cmd+e=start_search", "cmd+h=new_tab", "cmd+c=unbind", "cmd+q=unbind"], cx);
        assert_eq!(key_of("Find…", cx).as_deref(), Some("cmd-e"));
        assert_eq!(key_of("New Tab", cx).as_deref(), Some("cmd-h"));
        assert_eq!(key_of("Hide Overterm", cx), None);
        assert_eq!(key_of("Quit Overterm", cx), None);
        // In a file it is there whatever a terminal has.
        assert_eq!(key_of("Copy", cx).as_deref(), Some("cmd-c"));
    });
}

struct Stage {
    window: WindowHandle<Workspace>,
    _folder: tempfile::TempDir,
}

impl Stage {
    /// A window with a file in it, read already.
    fn new(cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(|cx| {
            overterm_editor::init(cx);
            answer(true, cx);
        });
        let folder = tempfile::tempdir().unwrap();
        let file: PathBuf = folder.path().join("a.txt");
        std::fs::write(&file, "one two\n").unwrap();
        let editing = cx.update(Editing::isolated);
        let window = cx.add_window(|window, cx| workspace(&editing, First::File(file), window, cx));
        let stage = Self { window, _folder: folder };
        let begun = std::time::Instant::now();
        while stage.editor(cx).read_with(cx, |it, _| it.is_reading()) {
            assert!(begun.elapsed().as_secs() < 20);
            cx.run_until_parked();
        }
        stage
    }

    fn editor(&self, cx: &mut TestAppContext) -> gpui::Entity<EditorPane> {
        cx.run_until_parked();
        let document = self.window.update(cx, |it, _, _| document_of(it.front_item().unwrap()));
        document.unwrap().unwrap().read_with(cx, |it, _| it.editor().cloned().unwrap())
    }

    fn text(&self, cx: &mut TestAppContext) -> String {
        self.editor(cx).read_with(cx, |it, _| it.text().to_string())
    }

    fn inside(&self, cx: &TestAppContext) -> VisualTestContext {
        VisualTestContext::from_window(self.window.into(), cx)
    }

    /// The lines that can be done now, in the menus of these names.
    fn can(&self, of: &str, cx: &mut TestAppContext) -> Vec<String> {
        cx.run_until_parked();
        self.inside(cx).update(|window, cx| {
            let all = lines().into_iter().filter(|it| it.0.starts_with(of));
            let can = all.filter(|it| window.is_action_available(&*it.1, cx));
            can.map(|it| it.0.rsplit(" > ").next().unwrap().to_owned()).collect()
        })
    }

    /// Chooses a line, as a press on it does.
    fn choose(&self, name: &str, cx: &mut TestAppContext) {
        assert!(self.can("", cx).iter().any(|it| it == name), "{name} is grey");
        let line = lines().into_iter().find(|it| it.0.ends_with(&format!("> {name}"))).unwrap();
        self.inside(cx).update(|window, cx| window.dispatch_action(line.1, cx));
        cx.run_until_parked();
    }
}

/// What a file can do now, and nothing else.
#[gpui::test]
fn the_edit_menu_is_the_files(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    assert_eq!(
        stage.can("Edit", cx),
        ["Paste", "Select All", "Find…", "Search Terminal & Files…", "Clipboard History"]
    );
    let saves = |cx: &mut TestAppContext| {
        let can = stage.can("File", cx);
        ["Save", "Save All"].map(|it| can.iter().any(|can| can == it))
    };
    assert_eq!(saves(cx), [false, false]);
    stage.inside(cx).simulate_input("new ");
    assert_eq!(saves(cx), [true, true]);
    assert_eq!(stage.text(cx), "new one two\n");
    assert_eq!(
        stage.can("Edit", cx),
        ["Undo", "Paste", "Select All", "Find…", "Search Terminal & Files…", "Clipboard History"]
    );
    stage.choose("Undo", cx);
    assert_eq!(stage.text(cx), "one two\n");
    assert_eq!(
        stage.can("Edit", cx),
        ["Redo", "Paste", "Select All", "Find…", "Search Terminal & Files…", "Clipboard History"]
    );
    stage.choose("Redo", cx);
    assert_eq!(stage.text(cx), "new one two\n");
    stage.choose("Select All", cx);
    let all = [
        "Undo",
        "Cut",
        "Copy",
        "Paste",
        "Select All",
        "Find…",
        "Search Terminal & Files…",
        "Clipboard History",
    ];
    assert_eq!(stage.can("Edit", cx), all);
    stage.choose("Cut", cx);
    assert_eq!(stage.text(cx), "");
    stage.choose("Paste", cx);
    assert_eq!(stage.text(cx), "new one two\n");
    stage.choose("Save", cx);
    let begun = std::time::Instant::now();
    while saves(cx) != [false, false] {
        assert!(begun.elapsed().as_secs() < 20);
    }
}

/// What can be opened again is what is folded, where the caret is.
#[gpui::test]
fn the_folding_menu_is_the_files(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    let menu = "View > Folding";
    let always = ["Fold", "Fold All", "Fold Level 1", "Fold Level 2", "Fold Level 3"];
    let editor = stage.editor(cx);
    stage.inside(cx).update(|window, cx| {
        editor.update(cx, |it, cx| {
            it.set_text("a {\n  b\n}\nc\n", window, cx);
            it.select(std::slice::from_ref(&(0..0)), cx);
        });
    });
    assert_eq!(stage.can(menu, cx), always);
    stage.choose("Fold All", cx);
    let can = stage.can(menu, cx);
    assert!(can.contains(&"Unfold".into()) && can.contains(&"Unfold All".into()), "{can:?}");
    // On another line only all of them can be.
    stage.inside(cx).simulate_keystrokes("down down");
    let can = stage.can(menu, cx);
    assert!(!can.contains(&"Unfold".into()) && can.contains(&"Unfold All".into()), "{can:?}");
    stage.choose("Unfold All", cx);
    assert_eq!(stage.can(menu, cx), always);
}

/// A line of text has the keyboard, over the file or in the window: it is asked
/// then, and the file is left alone.
#[gpui::test]
fn the_edit_menu_is_a_fields(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    // The editor's own: what can be done there it doesn't say.
    stage.choose("Find…", cx);
    let all = [
        "Undo",
        "Redo",
        "Cut",
        "Copy",
        "Paste",
        "Select All",
        "Find…",
        "Search Terminal & Files…",
        "Clipboard History",
    ];
    assert_eq!(stage.can("Edit", cx), all);
    stage.inside(cx).simulate_input("two");
    stage.choose("Select All", cx);
    stage.choose("Cut", cx);
    assert_eq!(stage.text(cx), "one two\n");
    assert_eq!(cx.read_from_clipboard().and_then(|it| it.text()).as_deref(), Some("two"));
    stage.inside(cx).simulate_keystrokes("escape");
    // The window's.
    stage.choose("Rename Pane…", cx);
    assert_eq!(stage.can("Edit", cx), ["Paste", "Search Terminal & Files…", "Clipboard History"]);
    stage.inside(cx).simulate_input("mine");
    stage.choose("Select All", cx);
    let all = [
        "Undo",
        "Cut",
        "Copy",
        "Paste",
        "Select All",
        "Search Terminal & Files…",
        "Clipboard History",
    ];
    assert_eq!(stage.can("Edit", cx), all);
    stage.choose("Undo", cx);
    assert_eq!(
        stage.can("Edit", cx),
        ["Redo", "Paste", "Search Terminal & Files…", "Clipboard History"]
    );
    assert_eq!(stage.text(cx), "one two\n");
}

/// Each line is somebody's: what no part of the app hears of would be grey for
/// ever.
#[gpui::test]
fn whoever_does_it_says_when(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    let can = stage.can("", cx);
    let grey: Vec<String> = lines()
        .into_iter()
        .map(|it| it.0.rsplit(" > ").next().unwrap().to_owned())
        .filter(|it| !can.contains(it))
        .collect();
    let numbered = (1..=9).map(|it| format!("Go to Group {it}"));
    let known = ["Save", "Save All", "Reopen Closed Tab", "Undo", "Redo", "Cut", "Copy"];
    let known =
        known.into_iter().chain(["Unfold", "Unfold All", "Ask an Agent About the Selection"]);
    let groups = ["Focus on This Group", "Group Switcher", "Stash Group"];
    let groups = groups.into_iter().chain(["Broadcast Input to Group…"]);
    let panes = ["Next Pane", "Previous Pane", "Zoom Pane", "Equalize Panes"];
    let panes = panes.into_iter().chain(["Swap with Next Pane", "Rotate Split"]);
    let window = [
        "Copy Link to Tab",
        "Move Pane to New Tab",
        "Queue a Prompt for This Agent…",
        "Next Failure or Tab That Needs You",
        "Tab Peek",
        "Suspend / Resume Tab",
        // A terminal's, and a file is in front.
        "Copy the Last Command's Output",
        "Run the Last Command Again",
        "Commands Run in This Pane…",
        "Copy Mode",
    ];
    let steps = ["Show Next Tab", "Show Previous Tab"];
    let steps = steps.into_iter().chain([
        "Back to the Last Tab or Pane",
        "Forward to the Next Tab or Pane",
        "Move Tab to New Window",
        "Move Group to New Window",
    ]);
    // These are heard of once the app has begun.
    let secure = cfg!(target_os = "macos").then_some("Secure Keyboard Entry");
    let whats_new = format!("What’s New in {VERSION}");
    let begun = secure.into_iter().chain([taking::NAME, "Check for Updates…", whats_new.leak()]);
    let begun = begun.chain(["Getting Started", "Check Setup…", "Reset Tips"]);
    let all = known.chain(groups).chain(panes).chain(window).chain(steps).chain(begun);
    let mut all: Vec<String> = all.map(str::to_owned).chain(numbered).collect();
    let mut grey = grey;
    all.sort();
    grey.sort();
    assert_eq!(grey, all);
}

/// Where the system has no panel for it, in a question of the window's.
#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn about_says_the_version(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.choose("About Overterm", cx);
    let (title, words) = cx.pending_prompt().unwrap();
    assert_eq!(title, NAME);
    assert!(words.starts_with(&format!("Version {} (", VERSION)), "{words}");
    cx.simulate_prompt_answer("OK");
    assert!(!cx.has_pending_prompt());
}

/// What packs the app knows it by these alone.
#[test]
fn the_bundle_is_this_apps() {
    assert_eq!(overterm_bundle::APP, crate::APP);
    assert_eq!(overterm_bundle::READERS, overterm_preview::READERS);
    let said = version();
    assert_eq!(overterm_bundle::version_of(&said, crate::APP.name), Some((VERSION, COMMIT)));
}
