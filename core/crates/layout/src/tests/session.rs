use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;

fn read(json: &str) -> Session {
    serde_json::from_str(json).unwrap()
}

/// Opened, with the panes in the order they were made.
fn opened(session: &Session) -> (Tabs, Vec<(PaneId, SavedPane)>) {
    let (mut tabs, mut panes) = (Tabs::new(), Vec::new());
    let made = |pane| {
        let id = PaneId::new();
        panes.push((id, pane));
        id
    };
    session.open(&mut tabs, made, UNIX_EPOCH);
    (tabs, panes)
}

/// The tabs that were opened, saved again.
fn again(session: &Session) -> Session {
    let (tabs, panes) = opened(session);
    let pane = |id| panes.iter().find(|it| it.0 == id).unwrap().1.clone();
    Session::of(&tabs, pane)
}

/// As the Swift app writes it, with what isn't here yet.
const SWIFTS: &str = r#"{
  "editor" : { "files" : [{ "caret" : 4, "path" : "/repo/a.rs" }] },
  "groups" : [
    { "boundFolder" : "/repo", "color" : "purple", "isCollapsed" : false, "isStashed" : false,
      "name" : "repo", "restoresOnLaunch" : true, "takesNewTabs" : true, "theme" : "Nord" },
    { "color" : "green", "isCollapsed" : true, "isStashed" : true, "name" : "later",
      "restoresOnLaunch" : true }
  ],
  "otherWindows" : [{ "selectedIndex" : 0, "tabs" : [{ "isPinned" : false }] }],
  "scrollbackSavedAt" : 721692800,
  "selectedIndex" : 2,
  "tabs" : [
    { "color" : "blue", "customTitle" : "home", "isMuted" : true, "isPinned" : true,
      "scrollback" : "home.txt", "workingDirectory" : "/home" },
    { "agent" : "claude", "browserURL" : "http://localhost:3000/", "group" : 0, "isPinned" : false,
      "paneAgents" : [{ "agent" : "claude" }], "workingDirectory" : "/repo" },
    { "focusedPane" : 1, "group" : 0, "isPinned" : false, "paneNames" : [null, "server"],
      "panes" : { "split" : { "axis" : "vertical", "first" : { "pane" : { "directory" : "/repo" } },
        "ratio" : 0.25, "second" : { "pane" : { "directory" : "/repo/web", "scrollback" : "web.txt" } } } },
      "workingDirectory" : "/repo/web" },
    { "group" : 1, "isPinned" : false, "workingDirectory" : "/later" }
  ]
}"#;

#[test]
fn a_session_of_the_swift_app_is_read() {
    let session = read(SWIFTS);
    assert_eq!(session.scrollbacks(), ["home.txt", "web.txt"]);
    let (tabs, panes) = opened(&session);
    let titles: Vec<&str> = tabs.iter().map(Tab::title).collect();
    assert_eq!(titles, ["home", "repo", "web", "later"]);
    let home = tabs.iter().next().unwrap();
    assert!(home.is_pinned() && home.muted && home.color == Some(TabColor::Blue));
    let split = tabs.selected().unwrap();
    assert_eq!(split.title(), "web");
    let SplitTree::Split { axis, ratio, .. } = split.panes else { panic!("one pane") };
    assert_eq!((axis, ratio), (Axis::Vertical, 0.25));
    let focused = &panes.iter().find(|it| it.0 == split.focused).unwrap().1;
    assert_eq!(focused.name.as_deref(), Some("server"));
    assert_eq!(focused.scrollback.as_deref(), Some("web.txt"));
    let repo = tabs.group(split.group().unwrap()).unwrap();
    assert_eq!((repo.name.as_str(), repo.color), ("repo", TabColor::Purple));
    assert_eq!((repo.folder.clone(), repo.takes_new_tabs), (Some("/repo".into()), Some(true)));
    assert_eq!(tabs.stashed().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["later"]);
    // Written, it is as it was read, but for what isn't here yet.
    let mut kept = again(&session);
    kept.scrollback_saved_at = session.scrollback_saved_at;
    kept.other_windows = session.other_windows.clone();
    // The tab's agent of a file from before panes had their own: its panes say it now.
    for (kept, read) in kept.tabs.iter_mut().zip(&session.tabs) {
        kept.agent.clone_from(&read.agent);
    }
    assert_eq!(kept, session);
    assert_eq!(read(&serde_json::to_string(&kept).unwrap()), session);
}

#[test]
fn an_older_session_is_read_too() {
    let session = read(
        r#"{"selectedIndex":0,"tabs":[{"workingDirectory":"/repo","isPinned":false,"group":0}],
        "groups":[{"name":"shop","color":"purple","isCollapsed":false,"isStashed":false,
        "folder":"/repo","restoresOnLaunch":true}]}"#,
    );
    // An island bound its folder by itself then, which nobody had decided.
    let group = &session.groups[0];
    assert_eq!((group.bound_folder.as_ref(), group.takes_new_tabs), (None, None));
    assert_eq!(opened(&session).0.groups().len(), 1);
    assert_eq!(session.scrollback_saved_at, None);
    let bare = r#"{"tabs":[{"panes":{"split":{"axis":"horizontal","ratio":0.5,
        "first":{"pane":{"directory":"/a"}},"second":{"pane":{}}}}}]}"#;
    let (_, panes) = opened(&read(bare));
    let folders: Vec<_> = panes.into_iter().map(|it| it.1.directory).collect();
    assert_eq!(folders, [Some(PathBuf::from("/a")), None]);
}

#[test]
fn nonsense_is_put_right_where_it_can_be() {
    let session = read(
        r#"{"selectedIndex":9,"tabs":[
        {"group":7,"color":"plaid","focusedPane":4,"zoomedPane":0},
        {"focusedPane":5,"zoomedPane":8,"paneNames":["one","two","three"],
         "panes":{"split":{"axis":"aslant","ratio":4,"first":{"pane":{}},"second":{"pane":{}}}}}]}"#,
    );
    let (tabs, _) = opened(&session);
    let last = tabs.selected().unwrap();
    assert_eq!(tabs.index(last.id), Some(1));
    let SplitTree::Split { axis, ratio, .. } = last.panes else { panic!("one pane") };
    assert_eq!((axis, ratio, last.zoomed), (Axis::Horizontal, 0.95, None));
    let first = tabs.iter().next().unwrap();
    assert_eq!((first.group(), first.color, first.zoomed), (None, None, None));
}

#[test]
fn an_island_may_stay_away() {
    let session = read(
        r#"{"selectedIndex":1,"tabs":[{"workingDirectory":"/a"},{"workingDirectory":"/b","group":0},
        {"workingDirectory":"/c"}],
        "groups":[{"name":"b","color":"red","restoresOnLaunch":false}]}"#,
    );
    let (tabs, _) = opened(&session);
    let titles: Vec<&str> = tabs.iter().map(Tab::title).collect();
    assert_eq!((titles, tabs.groups().len()), (vec!["a", "c"], 0));
    assert_eq!(tabs.selected().unwrap().title(), "a", "the one before it");
    assert!(session.opens_any());
    let only = Session { tabs: session.tabs[1..2].to_vec(), ..session };
    assert!(!only.opens_any());
}

#[test]
fn windows_are_one_file() {
    let window = |name: &str| Session {
        tabs: vec![SavedTab { scrollback: Some(name.into()), ..SavedTab::default() }],
        ..Session::default()
    };
    let all = Session::combining([window("a"), window("b"), window("c")]);
    assert_eq!(all.scrollbacks(), ["a", "b", "c"]);
    assert_eq!((all.tabs.len(), all.other_windows.len()), (1, 2));
    assert_eq!(all.windows(), [window("a"), window("b"), window("c")]);
    assert_eq!(Session::combining([]), Session::default());
    let alone = serde_json::to_value(Session::combining([window("a")])).unwrap();
    assert!(alone.get("otherWindows").is_none());
}

#[test]
fn a_time_is_swifts() {
    let time = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    assert_eq!(serde_json::to_string(&Moment::from(time)).unwrap(), "721692800.0");
    assert_eq!(SystemTime::from(Moment::from(time)), time);
    assert_eq!(SystemTime::from(serde_json::from_str::<Moment>("-1e300").unwrap()), UNIX_EPOCH);
}

#[test]
fn the_last_lines_are_kept_without_the_blank_ones() {
    assert_eq!(trimmed("a\nb\n   \n\n", 100), "a\nb");
    let many: Vec<String> = (1..=150).map(|it| it.to_string()).collect();
    let kept = trimmed(&many.join("\r\n"), 100);
    assert_eq!((kept.lines().count(), kept.lines().next()), (100, Some("51")));
    assert_eq!(trimmed("  \n\n  ", 100), "");
    let styled = "\x1b[31mred\x1b[0m line   \n\x1b[1mbold\x1b[0m\n\x1b[0m   \n\x1b[0m\n";
    assert_eq!(trimmed(styled, 100), "\x1b[31mred\x1b[0m line\n\x1b[1mbold\x1b[0m");
    // The palette, a title, a link, the clipboard, a character set.
    let said = "\x1b]4;0;rgb:1d/1f/21\x1b\\a\x1b]2;title\x07b\x1b]8;;https://a.b/\x1b\\c\x1b]8;;\x1b\\\
        \x1b]52;c;aGk=\x07\x1b(B\x1b[2J\x1b[1md\x1b[0m\x1bİe";
    assert_eq!(trimmed(said, 100), "abc\x1b[1md\x1b[0me");
    for unfinished in ["a\x1b", "a\x1b[3", "a\x1b]2;title", "a\x1b]"] {
        assert_eq!(trimmed(unfinished, 100), "a", "{unfinished:?}");
    }
    assert!(is_blank("\x1b[0m \x1b[38;5;12m  "));
    assert!(!is_blank("\x1b[0mx"));
}

/// Whatever a window came to, it comes back the same.
#[test]
fn any_window_comes_back() {
    let mut strip = Strip::of("a b c d e f");
    let ids = strip.tabs.iter().map(|it| it.id).collect::<Vec<_>>();
    strip.tabs.set_pinned(ids[5], true);
    let one = strip.tabs.add_to_new_group(&ids[1..3], Some("one".into()), None).unwrap();
    strip.tabs.add_to_new_group(&ids[3..5], Some("two".into()), None).unwrap();
    strip.tabs.select(ids[0]);
    strip.tabs.stash(one, UNIX_EPOCH);
    let split = strip.tabs.get_mut(ids[3]).unwrap();
    let new = PaneId::new();
    split.split(split.focused, new, Direction::Down);
    split.toggle_zoom(new);
    let session = Session::of(&strip.tabs, |_| SavedPane::default());
    assert_eq!(again(&session), session);
    assert_eq!(
        session.groups.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(),
        ["two", "one"]
    );
}

/// A file is opened where it was left, alone in its tab and in a split.
#[test]
fn where_one_was_in_a_file_is_kept() {
    let one = r#""place":{"from":[12,1],"to":[12,8],"top":3}"#;
    let session = read(&format!(
        r#"{{ "tabs": [
            {{ "isPinned": false, "file": "/repo/a.rs", {one} }},
            {{ "isPinned": false, "focusedPane": 0, "panes": {{ "split": {{ "axis": "vertical", "ratio": 0.5,
                "first": {{ "pane": {{ "file": "/repo/b.rs", {one} }} }},
                "second": {{ "pane": {{ "file": "/repo/c.rs" }} }} }} }} }}
        ] }}"#
    ));
    let place = FilePlace { from: [12, 1], to: [12, 8], top: 3 };
    let (_, panes) = opened(&session);
    let places: Vec<_> = panes.iter().map(|it| it.1.place).collect();
    assert_eq!(places, [Some(place), Some(place), None]);
    assert_eq!(again(&session).tabs, session.tabs);
    let written = serde_json::to_string(&again(&session)).unwrap();
    assert_eq!(written.matches(one).count(), 2, "{written}");
}

#[test]
fn each_agent_is_its_panes() {
    let agents = r#"{"tabs":[{"isPinned":false,"workingDirectory":"/a",
        "paneAgents":[{"agent":"codex"}]},
        {"isPinned":false,"workingDirectory":"/b/web",
        "panes":{"split":{"axis":"vertical","ratio":0.5,"first":{"pane":{"directory":"/b"}},
        "second":{"pane":{"directory":"/b/web"}}}},"focusedPane":1,
        "paneAgents":[null,{"agent":"claude","session":"0f1e","isolation":"sandbox","isNew":true}]},
        {"isPinned":false,"workingDirectory":"/c","group":0,"paneAgents":[{"agent":"pi"}]}],
        "groups":[{"name":"c","color":"red","restoresOnLaunch":false}]}"#;
    let mut session = read(agents);
    let agent = |of: &SavedPane| of.agent.as_ref().map(|it| it.agent.clone());
    let (_, panes) = opened(&session);
    let found: Vec<_> = panes.iter().map(|it| agent(&it.1)).collect();
    assert_eq!(found, [Some("codex".into()), None, Some("claude".into())]);
    // Written again as it was, but for the tab that stays away.
    assert_eq!(again(&session).tabs, session.tabs[..2]);
    let of = |(folder, it): (Option<PathBuf>, &mut SavedAgent)| (folder.unwrap(), it.agent.clone());
    let all: Vec<_> = session.agents_mut().map(of).collect();
    assert_eq!(all, [("/a".into(), "codex".into()), ("/b/web".into(), "claude".into())]);
}

#[test]
fn each_pane_keeps_the_cluster_it_went_to() {
    let pin = |name: &str| {
        format!(
            r#"{{"cluster":"c","context":"{name}","displayName":"{name}","isProduction":false,
            "kubeconfigs":["/home/.kube/config"],"namespace":"shop","user":"u"}}"#
        )
    };
    let split = r#""panes":{"split":{"axis":"horizontal","ratio":0.5,
        "first":{"pane":{}},"second":{"pane":{}}}}"#;
    let session = read(&format!(
        r#"{{"tabs":[
        {{"isPinned":false,"kubeContext":{one}}},
        {{"isPinned":false,{split},"paneKubeContexts":[null,{two}]}},
        {{"isPinned":false}}]}}"#,
        one = pin("one"),
        two = pin("two")
    ));
    let names = |session: &Session| -> Vec<Option<String>> {
        opened(session).1.into_iter().map(|it| it.1.pin.map(|it| it.context)).collect()
    };
    let wanted = [Some("one".to_owned()), None, Some("two".to_owned()), None];
    assert_eq!(names(&session), wanted);
    let mut kept = again(&session);
    kept.selected_index = None;
    // Which of them has the keyboard wasn't said.
    kept.tabs[1].focused_pane = None;
    assert_eq!(kept, session);
    // Of a file from before panes had their own it is the tab's, for each.
    let older = format!(r#"{{"tabs":[{{{split},"kubeContext":{}}}]}}"#, pin("one"));
    assert_eq!(names(&read(&older)), [Some("one".to_owned()), Some("one".to_owned())]);
    // The Swift app gives the whole file up where one of these isn't there.
    let written = serde_json::to_value(&kept.tabs[0].kube_context).unwrap();
    for key in ["context", "cluster", "user", "displayName", "isProduction", "kubeconfigs"] {
        assert!(written.get(key).is_some(), "{key}");
    }
}

/// As the Swift app writes it.
#[test]
fn a_pane_stays_another_agents_idea() {
    let split = r#""panes":{"split":{"axis":"horizontal","ratio":0.5,
        "first":{"pane":{}},"second":{"pane":{}}}}"#;
    let session = read(
        &r#"{"tabs":[
        {"isPinned":false,"paneStartedByAgent":[true]},
        {"isPinned":false,SPLIT,"focusedPane":0,"paneStartedByAgent":[false,true]},
        {"isPinned":false}]}"#
            .replace("SPLIT", split),
    );
    let marks: Vec<bool> = opened(&session).1.iter().map(|it| it.1.is_started_by_agent).collect();
    assert_eq!(marks, [true, false, true, false]);
    let mut kept = again(&session);
    kept.selected_index = None;
    assert_eq!(kept, session);
    assert!(!serde_json::to_string(&kept.tabs[2]).unwrap().contains("paneStartedByAgent"));
}
