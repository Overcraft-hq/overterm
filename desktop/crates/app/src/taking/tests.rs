//! A made-up folder of the shipped app's, and the app started beside it.

use std::fs;

use gpui::TestAppContext;
use overterm_platform::{App as Named, Folder};
use overterm_settings::value::Value;

use super::*;
use crate::host::{First, workspace};

struct Bench {
    platform: Platform,
    editing: Editing,
    taking: Taking,
    window: WindowHandle<Workspace>,
}

fn write(platform: &Platform, folder: Folder, name: &str, text: &str) {
    let folder = platform.folders_of(Named::OVERTERM).unwrap().path(folder).to_owned();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(name), text).unwrap();
}

/// The app is started, with the person's word given as it is there.
fn started(platform: Platform, cx: &mut TestAppContext) -> Bench {
    // The disk is another thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let taking = Taking::at_start(&platform);
    let launch = overterm_terminal::Launch { platform: platform.clone(), ..crate::isolated() };
    let editing = cx.update(|cx| Editing::isolated_in(launch, cx));
    let file = platform.folders().make(Folder::Home).unwrap().join("a.txt");
    fs::write(&file, "one\n").unwrap();
    let window = cx.add_window(|window, cx| workspace(&editing, First::File(file), window, cx));
    window.update(cx, |_, window, cx| taking.tell(&editing, window, cx)).unwrap();
    cx.run_until_parked();
    Bench { platform, editing, taking, window }
}

impl Bench {
    fn corner(&self, cx: &mut TestAppContext) -> Option<String> {
        self.said(&[self.window], cx).remove(0)
    }

    /// In the corner of each of these.
    fn said(
        &self,
        windows: &[WindowHandle<Workspace>],
        cx: &mut TestAppContext,
    ) -> Vec<Option<String>> {
        let words = |it: &Workspace| it.corner_words().map(Into::into);
        windows.iter().map(|it| it.read_with(cx, |it, _| words(it)).unwrap()).collect()
    }

    fn shows(&self, cx: &mut TestAppContext) -> String {
        cx.update(|cx| self.taking.show(&self.editing, cx));
        cx.run_until_parked();
        cx.pending_prompt().expect("it is shown").1
    }

    /// The app ends.
    fn ends(self, cx: &mut TestAppContext) -> Platform {
        self.window.update(cx, |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
        self.platform
    }

    fn answer(&self, answer: &str, cx: &mut TestAppContext) {
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
    }
}

const SETTINGS: &str = "{ \"editor.tabSize\": 3, \"terraform.agentWriteGuard\": false }";

fn filled() -> Platform {
    let platform = Platform::isolated(crate::APP).unwrap();
    write(&platform, Folder::Settings, "settings.json", SETTINGS);
    write(&platform, Folder::Support, "layouts.json", "[]");
    platform
}

/// It is said once, holds as it is, and Show names what loosens a guard.
#[gpui::test]
fn a_first_start_has_what_the_person_has(cx: &mut TestAppContext) {
    let bench = started(filled(), cx);
    assert_eq!(bench.corner(cx).unwrap(), "Took your settings from Overterm.");
    bench.editing.settings.read_with(cx, |it, _| {
        assert_eq!(it.value("editor.tabSize").and_then(|it| it.as_number()), Some(3.0));
        assert_eq!(it.value("terraform.agentWriteGuard"), Some(Value::Bool(false)));
    });
    let nothing_is_asked = |it: &Workspace| it.question().is_none();
    assert!(bench.window.read_with(cx, |it, _| nothing_is_asked(it)).unwrap());

    bench.window.update(cx, |it, window, cx| it.open_corner(window, cx)).unwrap();
    cx.run_until_parked();
    let (title, detail) = cx.pending_prompt().unwrap();
    assert_eq!(title, "From Overterm");
    let lines: Vec<_> = detail.split("\n\n").collect();
    assert_eq!(
        lines,
        [
            "Settings and layouts are Overterm's, and follow it until you change them here.",
            WAIT,
            "What agents may do: terraform.agentWriteGuard: now false (was true)",
        ]
    );
    bench.answer("OK", cx);

    // At the next start there is nothing new.
    let platform = bench.ends(cx);
    assert_eq!(started(platform, cx).corner(cx), None);
}

/// The clipboard's only where the settings that came say that it is kept.
#[gpui::test]
fn the_histories_come_where_they_are_kept(cx: &mut TestAppContext) {
    the_histories_come(true, cx);
}

#[gpui::test]
fn no_clipboard_comes_where_its_history_is_off(cx: &mut TestAppContext) {
    the_histories_come(false, cx);
}

fn the_histories_come(is_kept: bool, cx: &mut TestAppContext) {
    use overterm_browser::history_store::{self, HistoryStore};
    use overterm_clipboard::{ClipKind, store};
    let platform = Platform::isolated(crate::APP).unwrap();
    let settings = format!("{{ \"clipboard.history\": {is_kept} }}");
    write(&platform, Folder::Settings, "settings.json", &settings);
    let theirs = platform.folders_of(Named::OVERTERM).unwrap();
    let theirs = theirs.path(Folder::Support);
    let now = std::time::UNIX_EPOCH.elapsed().unwrap();
    let pages = HistoryStore::open(theirs.join("BrowserHistory.sqlite"));
    pages.record("https://a.test/", "A", "default", false, now.as_secs_f64());
    let clips = store::ClipboardStore::open(theirs.join("Clipboard/history.sqlite"));
    assert!(clips.insert_text("a", ClipKind::Text, "", "", false, now.as_secs() as i64));

    let bench = started(platform, cx);
    let clip = if is_kept {
        ", 1 page of browser history and 1 clipboard item"
    } else {
        " and 1 page of browser history"
    };
    assert_eq!(bench.corner(cx).unwrap(), format!("Took your settings{clip} from Overterm."));
    let ours = bench.platform.folders().path(Folder::Support).to_owned();
    assert_eq!(HistoryStore::open(ours.join(history_store::FILE)).count(), 1);
    assert_eq!(ours.join(store::FILE).exists(), is_kept);

    pages.record("https://b.test/", "B", "default", false, now.as_secs_f64() + 1.0);
    let detail = bench.shows(cx);
    assert!(detail.contains("rowser history"), "{detail}");
    assert_eq!(detail.contains("lipboard history"), is_kept, "{detail}");
    bench.answer("Take Overterm's Browser History Again", cx);
    let says = "Took Overterm's browser history. What was here is still in it.";
    assert_eq!(bench.corner(cx).unwrap(), says);
    assert_eq!(HistoryStore::open(ours.join(history_store::FILE)).count(), 2);
}

/// A later loosening is somebody's change from outside: it is asked about.
#[gpui::test]
fn what_a_later_start_loosens_is_held(cx: &mut TestAppContext) {
    let platform = filled();
    write(&platform, Folder::Settings, "settings.json", "{ \"editor.tabSize\": 3 }");
    let platform = started(platform, cx).ends(cx);
    write(&platform, Folder::Settings, "settings.json", SETTINGS);
    let bench = started(platform, cx);
    assert_eq!(bench.corner(cx).unwrap(), "Took your changed settings from Overterm.");
    let guard = bench.editing.settings.read_with(cx, |it, _| it.value("terraform.agentWriteGuard"));
    assert_eq!(guard, Some(Value::Bool(true)));
    assert!(bench.window.read_with(cx, |it, _| it.question().is_some()).unwrap());
}

#[gpui::test]
fn what_was_changed_here_is_taken_again_when_asked(cx: &mut TestAppContext) {
    let bench = started(filled(), cx);
    let file = bench.editing.settings.read_with(cx, |it, _| it.file().to_owned());
    fs::write(&file, "{ \"editor.tabSize\": 7 }").unwrap();
    let detail = bench.shows(cx);
    assert!(detail.contains("Settings are your own here, and stay as they are."), "{detail}");
    bench.answer("Take Overterm's Settings Again", cx);
    assert_eq!(fs::read_to_string(&file).unwrap(), SETTINGS);
    let says = bench.corner(cx).unwrap();
    assert!(says.starts_with("Took Overterm's settings. Yours are kept"), "{says}");
    let beside = fs::read_dir(file.parent().unwrap()).unwrap();
    let beside: Vec<_> = beside.map(|it| it.unwrap().path()).filter(|it| *it != file).collect();
    let is_ours = |it: &std::path::PathBuf| {
        fs::read_to_string(it).is_ok_and(|it| it == "{ \"editor.tabSize\": 7 }")
    };
    assert!(beside.iter().any(is_ours), "{beside:?}");
}

/// In the window that the person has in front, whichever was opened first.
#[gpui::test]
fn it_is_shown_where_the_person_is(cx: &mut TestAppContext) {
    let bench = started(filled(), cx);
    let file = bench.platform.folders().path(Folder::Home).join("a.txt");
    let other =
        cx.add_window(|window, cx| workspace(&bench.editing, First::File(file), window, cx));
    for (front, tab_size) in [(other, 7), (bench.window, 8)] {
        front.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        let before = bench.said(&[other, bench.window], cx);
        let file = bench.editing.settings.read_with(cx, |it, _| it.file().to_owned());
        fs::write(&file, format!("{{ \"editor.tabSize\": {tab_size} }}")).unwrap();
        bench.shows(cx);
        bench.answer("Take Overterm's Settings Again", cx);
        let after = bench.said(&[other, bench.window], cx);
        let at = usize::from(front == bench.window);
        assert!(after[at].as_ref().unwrap().contains("Yours are kept"), "{after:?}");
        assert_eq!(before[1 - at], after[1 - at]);
    }
}

/// They come when they are asked for, each with a new shell, and stay there.
#[gpui::test]
fn its_tabs_are_opened_when_asked(cx: &mut TestAppContext) {
    let platform = filled();
    let home = platform.folders().make(Folder::Home).unwrap();
    let tab = |more: &str| format!("{{\"directory\":{:?}{more}}}", home.to_str().unwrap());
    let cluster = tab(",\"kubeContext\":\"far\"");
    let session = format!("{{\"tabs\":[{},{cluster}],\"selectedIndex\":0}}", tab(""));
    write(&platform, Folder::Support, "session.json", &session);
    let bench = started(platform, cx);
    assert_eq!(cx.windows().len(), 1);
    bench.shows(cx);
    bench.answer("Open Overterm's Tabs Here", cx);
    let all = cx.update(|cx| windows(cx));
    let other = *all.iter().find(|it| **it != bench.window).expect("another window");
    let (tabs, says) = other
        .update(cx, |it, _, _| (it.tabs().iter().count(), it.corner_words().unwrap()))
        .unwrap();
    assert_eq!(tabs, 1);
    assert_eq!(
        says,
        "Opened Overterm's 1 tab here, each with a new shell. 1 tab of a cluster stays there."
    );
    let file = bench.platform.folders_of(Named::OVERTERM).unwrap();
    assert_eq!(
        fs::read_to_string(file.path(Folder::Support).join("session.json")).unwrap(),
        session
    );
}

/// Something else is said there first: this waits for its turn.
#[gpui::test]
fn it_takes_nobodys_place_in_the_corner(cx: &mut TestAppContext) {
    let bench = started(filled(), cx);
    bench
        .window
        .update(cx, |it, window, cx| {
            let corner = Corner { title: "a".into(), words: "b".into(), open: None };
            it.show_corner(corner, |_, _, _| {}, window, cx);
            bench.taking.tell(&bench.editing, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(bench.corner(cx).unwrap(), "b");
    for _ in 0..20 {
        cx.executor().advance_clock(MOMENT);
        cx.run_until_parked();
    }
    assert_eq!(bench.corner(cx).unwrap(), "Took your settings from Overterm.");
}
