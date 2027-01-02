//! A window kept, and opened from that.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui::{Context, TestAppContext, Window};
use overterm_layout::{Direction, PaneId, SavedPin, Session, Tab, TabColor, TabId};

use super::support::{Scripted, Stage};
use crate::{Recalled, Workspace};

fn text(stage: &mut Stage, pane: PaneId) -> String {
    stage.read(|it, cx| {
        let printed = it.panes[&pane].terminal().unwrap().read(cx).printed(100);
        overterm_layout::trimmed(&printed().unwrap(), 100)
    })
}

/// The window's session, and what its panes printed by the names it has.
fn kept(stage: &mut Stage) -> (Session, HashMap<String, String>) {
    stage.read(|it, cx| {
        let name = |pane: PaneId| pane.number().to_string();
        let session = it.session(|pane| Some(name(pane)), |_| None, |_| None, cx);
        let texts = it.shells().map(|(id, it)| (name(id), it.read(cx).printed(100)().unwrap()));
        (session, texts.collect())
    })
}

fn opened(session: &Session, texts: &HashMap<String, String>, cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::with(Scripted::colored(true), cx, 0);
    let recalled = |_: PaneId, name: &str, _: &mut gpui::App| {
        let text = texts.get(name)?.clone();
        Some(Recalled { text, note: "restored".into() })
    };
    stage.update(|it, window, cx| it.restore(session, recalled, window, cx));
    stage
}

#[gpui::test]
fn a_window_comes_back(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    stage.feed(ids[0], "one\r\n\x1b[31mtwo\x1b[0m\r\n");
    stage.note("/work/a.rs");
    let split = stage.update(|it, window, cx| {
        it.tabs.set_pinned(ids[1], true);
        it.tabs.get_mut(ids[3]).unwrap().custom_title = Some("mine".into());
        it.tabs.get_mut(ids[3]).unwrap().color = Some(TabColor::Purple);
        it.tabs.add_to_new_group(&[ids[2], ids[3]], Some("shop".into()), None);
        let group = it.tabs.get(ids[3]).unwrap().group().unwrap();
        it.tabs.group_mut(group).unwrap().folder = Some("/shop".into());
        it.go_to(ids[3], window, cx);
        let pane = it.tabs.get(ids[3]).unwrap().focused;
        it.split(pane, Some(Direction::Right), window, cx);
        it.tabs.get(ids[3]).unwrap().focused
    });
    stage.update(|it, _, _| it.panes.get_mut(&split).unwrap().name = Some("logs".into()));
    let (session, texts) = kept(&mut stage);
    let folders = |stage: &Stage| stage.host.opened.borrow().len();
    assert_eq!(folders(&stage), 5);

    let mut again = opened(&session, &texts, cx);
    assert_eq!(folders(&again), 5, "a terminal for each, and none for the file");
    assert_eq!(again.titles()[3..], ["mine", "a.rs"]);
    assert_eq!(again.selected(), "mine");
    let new = again.ids();
    again.read(|it, cx| {
        let mine = it.tabs.selected().unwrap();
        assert_eq!((mine.color, mine.panes.leaves().len()), (Some(TabColor::Purple), 2));
        assert_eq!(it.panes[&mine.focused].name.as_deref(), Some("logs"));
        let group = it.tabs.group(mine.group().unwrap()).unwrap();
        assert_eq!((group.name.as_str(), &group.folder), ("shop", &Some(PathBuf::from("/shop"))));
        assert!(it.tabs.iter().next().unwrap().is_pinned());
        let files: Vec<PathBuf> = it.items().map(|it| it.1.file(cx)).collect();
        assert_eq!(files, [PathBuf::from("/work/a.rs")]);
    });
    // The pinned one was moved before it.
    let first = again.pane_id(new[1]);
    let text = text(&mut again, first);
    assert!(text.starts_with("one\n\x1b[") && text.contains("two"), "{text:?}");
    assert!(text.contains("── restored ──"), "{text:?}");
}

/// What a saved text ends in doesn't go on in the next program's.
#[gpui::test]
fn a_text_keeps_its_colours_to_itself(cx: &mut TestAppContext) {
    let session = Session {
        tabs: vec![overterm_layout::SavedTab {
            scrollback: Some("a".into()),
            ..Default::default()
        }],
        ..Session::default()
    };
    let texts = HashMap::from([("a".to_owned(), "\x1b[1;31mred".to_owned())]);
    let mut stage = opened(&session, &texts, cx);
    let tab = stage.ids()[0];
    stage.feed(tab, "plain");
    let pane = stage.pane_id(tab);
    let text = text(&mut stage, pane);
    let last = text.lines().last().unwrap();
    assert_eq!(last, "plain\x1b[0m", "{text:?}");
}

/// Files are open once: the second of a session that says otherwise is a
/// terminal in no folder, not a second text of the same file.
#[gpui::test]
fn a_file_is_open_once(cx: &mut TestAppContext) {
    let tab = overterm_layout::SavedTab { file: Some("/work/a.rs".into()), ..Default::default() };
    let session = Session { tabs: vec![tab.clone(), tab], ..Session::default() };
    let mut stage = opened(&session, &HashMap::new(), cx);
    assert_eq!(stage.read(|it, _| (it.items().count(), it.tabs.iter().count())), (1, 2));
}

#[gpui::test]
fn a_closed_tab_opens_again_with_its_panes(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.feed(ids[1], "before\r\n");
    stage.update(|it, window, cx| {
        it.go_to(ids[1], window, cx);
        let pane = it.tabs.get(ids[1]).unwrap().focused;
        it.split(pane, Some(Direction::Down), window, cx);
        it.tabs.get_mut(ids[1]).unwrap().custom_title = Some("mine".into());
    });
    stage.runs(ids[1]);
    stage.close(ids[1]);
    stage.answer("End Now");
    assert_eq!(stage.titles(), ["tab 1", "tab 3"]);
    stage.update(|it, window, cx| it.reopen(window, cx));
    assert_eq!(stage.titles(), ["tab 1", "mine", "tab 3"]);
    assert_eq!(stage.selected(), "mine");
    let leaves = stage.read(|it, _| it.tabs.selected().map(|it| it.panes.leaves())).unwrap();
    assert_eq!(leaves.len(), 2);
    let text = text(&mut stage, leaves[0]);
    assert!(text.starts_with("before\n") && text.contains("── reopened: "), "{text:?}");
}

/// Its text is in no session, and not in the tab opened again either: from
/// there it would be in the next one.
#[gpui::test]
fn a_pane_with_terraforms_secrets_has_no_text(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 5);
    let ids = stage.ids();
    let said = [
        "\x1b]133;C;cmdline_url=cd%20infra%20%26%26%20terraform%20output%20-raw%20key\x07",
        "\x1b]2;tofu state pull\x07",
        "\x1b]133;C;cmdline_url=terraform%20plan\x07",
        "\x1b]2;about terraform output\x07",
    ];
    for (id, said) in ids.iter().zip(said) {
        stage.feed(*id, &format!("{said}sesame\r\n\x1b]133;D;0\x07"));
    }
    let shells =
        |stage: &mut Stage| stage.read(|it, _| it.shells().map(|it| it.0).collect::<Vec<_>>());
    let kept = shells(&mut stage);
    let is_kept: Vec<bool> = ids.iter().map(|it| kept.contains(&stage.pane_id(*it))).collect();
    assert_eq!(is_kept, [false, false, true, true, true]);
    stage.close(ids[0]);
    stage.answer("Close Tab");
    stage.update(|it, window, cx| it.reopen(window, cx));
    let again = stage.read(|it, _| it.tabs.selected().unwrap().focused);
    let text = text(&mut stage, again);
    assert!(!text.contains("sesame"), "{text:?}");
}

/// An editor has the screen for itself: what was printed before it is kept.
#[gpui::test]
fn a_program_with_the_whole_screen_has_no_text(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let pane = stage.pane(tab);
    let printed = |stage: &mut Stage| stage.cx.update(|_, cx| pane.read(cx).printed(100)());
    let prints = |stage: &mut Stage| stage.cx.update(|_, cx| pane.read(cx).prints());
    let before = prints(&mut stage);
    stage.feed(tab, "a line\r\n\x1b[?1049h\x1b[2Jan editor");
    assert_ne!(prints(&mut stage), before);
    assert_eq!(printed(&mut stage), None);
    stage.feed(tab, "\x1b[?1049l");
    assert!(printed(&mut stage).unwrap().contains("a line"));
}

/// The last lines of a long text, however many are asked for.
#[gpui::test]
fn the_last_lines_are_read(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let lines: String = (1..=500).map(|it| format!("line {it}\r\n")).collect();
    stage.feed(tab, &lines);
    let pane = stage.pane(tab);
    let text = stage.cx.update(|_, cx| pane.read(cx).printed(10)()).unwrap();
    let text = overterm_layout::trimmed(&text, 10);
    assert_eq!(text.lines().last(), Some("line 500\x1b[0m"));
    assert!(text.lines().count() <= 10, "{text:?}");
}

#[gpui::test]
fn the_app_hears_of_a_window_that_goes(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    stage.update(|it, window, cx| it.close_window(window, cx));
    assert!(stage.host.gone.borrow().is_empty());
    stage.answer("Close Window");
    assert!(stage.is_closed());
    assert_eq!(*stage.host.gone.borrow(), [2], "with the tabs it still had");

    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    stage.close(tab);
    stage.answer("Close Tab");
    assert_eq!(*stage.host.gone.borrow(), [0]);
}

/// Whatever is opened again is a tab like any other.
#[gpui::test]
fn a_stashed_island_comes_back_stashed(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.update(|it, window, cx| {
        let group = it.tabs.add_to_new_group(&ids[..2], Some("away".into()), None).unwrap();
        it.tabs.stash(group, std::time::SystemTime::now());
        it.settle(window, cx);
    });
    let (session, texts) = kept(&mut stage);
    let mut again = opened(&session, &texts, cx);
    let (stashed, selected) = again.read(|it, _| {
        (it.tabs.stashed().count(), it.tabs.selected().and_then(Tab::group).is_some())
    });
    assert_eq!((stashed, selected), (1, false));
}

#[gpui::test]
fn a_pane_that_went_to_a_cluster_goes_there_again(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    let pin = SavedPin { context: "dev".into(), ..SavedPin::default() };
    let terminal = stage.read(|it, _| {
        let pane = it.tabs.get(ids[1]).unwrap().focused;
        it.panes[&pane].terminal().unwrap().entity_id()
    });
    stage.host.pins.borrow_mut().push((terminal, pin.clone()));
    let (session, texts) = kept(&mut stage);
    assert_eq!(session.tabs[1].kube_context, Some(pin.clone()));
    let again = opened(&session, &texts, cx);
    let pins = |stage: &Stage| -> Vec<SavedPin> {
        stage.host.pins.borrow().iter().map(|it| it.1.clone()).collect()
    };
    assert_eq!(pins(&again), std::slice::from_ref(&pin), "and the other one is a plain one");
    // A tab that is closed and comes back, too.
    let again = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
        let tab = it.tabs.get(ids[1]).unwrap().clone();
        it.closed(&tab, None, cx).tab.kube_context
    };
    assert_eq!(stage.update(again), Some(pin));
}

/// A layout's tabs beside a task's: one island of them all, and what is in front stays there.
#[gpui::test]
fn a_sessions_tabs_open_beside_one(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.update(|it, window, cx| {
        // The one that they open beside is somebody's island's by now, and another is in front.
        it.tabs.add_to_new_group(&[ids[0], ids[1]], Some("shop".into()), None);
        it.go_to(ids[2], window, cx);
    });
    let tab = |title: &str| overterm_layout::SavedTab {
        custom_title: Some(title.into()),
        working_directory: Some("/work".into()),
        group: Some(0),
        ..Default::default()
    };
    let mut session = Session { tabs: vec![tab("one"), tab("two")], ..Session::default() };
    session.groups = vec![overterm_layout::SavedGroup {
        name: "Morning".into(),
        color: "green".into(),
        is_collapsed: false,
        is_stashed: false,
        bound_folder: None,
        restores_on_launch: true,
        takes_new_tabs: None,
    }];
    let none = |_: PaneId, _: &str, _: &mut gpui::App| None;
    let opened =
        stage.update(|it, window, cx| it.open_beside(&session, (ids[1], "fix"), none, window, cx));
    assert_eq!(stage.ids(), [ids[0], ids[1], opened[0], opened[1], ids[2]]);
    stage.read(|it, _| {
        assert_eq!(it.tabs.selected_id(), Some(ids[2]));
        let group = it.tabs.group_of(opened[1]).unwrap();
        assert_eq!((group.name.as_str(), group.color), ("fix", TabColor::Green));
        assert_eq!(it.tabs.in_group(group.id).count(), 3);
        assert_eq!(it.tabs.group_of(ids[0]).unwrap().name, "shop");
    });
    let gone = TabId::new();
    let opened =
        stage.update(|it, window, cx| it.open_beside(&session, (gone, "fix"), none, window, cx));
    assert!(opened.is_empty());
    assert_eq!(stage.ids().len(), 5);
}
