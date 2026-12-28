//! What a list of everything is told: at hand, still read, and by whom.

use gpui::TestAppContext;

use super::commands::menus;
use super::support::{BOARDS, Scripted, Stage};
use crate::{Row, RowKind};

fn asked(stage: &mut Stage) -> (Vec<Row>, Vec<Row>) {
    let rows = stage.update(|it, window, cx| it.ask_rows(window, cx));
    let mut read = Vec::new();
    for reading in rows.reading {
        read.extend(stage.cx.foreground_executor().block_test(reading));
    }
    (rows.at_hand, read)
}

fn of(kind: RowKind, rows: &[Row]) -> Vec<(String, String)> {
    let rows = rows.iter().filter(|it| it.kind == kind);
    rows.map(|it| (it.title.to_string(), it.detail.clone().unwrap_or_default().into())).collect()
}

fn runs(id: &str, rows: &[Row], stage: &mut Stage) {
    let row = rows.iter().find(|it| it.id == id).unwrap_or_else(|| panic!("no {id}"));
    stage.cx.update(|window, cx| row.run(window, cx));
    stage.cx.run_until_parked();
}

fn stage(cx: &mut TestAppContext, tabs: usize) -> Stage {
    let host = Scripted::colored(true);
    host.menus.set(menus);
    host.boards.set(&BOARDS);
    Stage::with(host, cx, tabs)
}

/// Those that can be chosen now, with their keys; an edit stays the menu's.
#[gpui::test]
fn the_commands_are_the_menus(cx: &mut TestAppContext) {
    let mut stage = stage(cx, 1);
    let (rows, _) = asked(&mut stage);
    let one = |title: &str, place: &str| (title.to_owned(), place.to_owned());
    // Nobody answers to About in this app, and one pane alone has nothing to zoom.
    let expected = [one("Toggle Sidebar", "View"), one("Split Right", "View ▸ Panes")];
    assert_eq!(of(RowKind::Command, &rows), expected);
    let key = rows.iter().find(|it| it.id == "sidebar.toggle").unwrap().key.clone();
    let shown = stage.read(|it, cx| it.key_of::<crate::commands::ToggleSidebar>(cx));
    assert!(key.is_some() && key == shown, "{key:?}");
    runs("splits.right", &rows, &mut stage);
    assert_eq!(stage.read(|it, _| it.terminals().count()), 2);
    let (rows, _) = asked(&mut stage);
    assert!(of(RowKind::Command, &rows).contains(&one("Zoom Pane", "View ▸ Panes")));
}

/// Of every window, and a row leads to the other one too.
#[gpui::test]
fn the_tabs_and_agents_of_all_windows(cx: &mut TestAppContext) {
    let mut other = stage(cx, 2);
    let first = other.ids()[0];
    other.feed(first, "\x1b]133;C;cmdline_url=claude\x07");
    // What ends at once isn't said to run.
    other.cx.executor().advance_clock(std::time::Duration::from_millis(500));
    other.cx.run_until_parked();
    let mut stage = stage(cx, 1);
    let (rows, _) = asked(&mut stage);
    let titles: Vec<String> = of(RowKind::Tab, &rows).into_iter().map(|it| it.0).collect();
    assert_eq!(titles.len(), 3, "{titles:?}");
    let details = of(RowKind::Tab, &rows);
    assert!(details[0].1.ends_with("Window 1") && details[2].1.ends_with("Window 2"));
    let agents = of(RowKind::Agent, &rows);
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].0, "Claude");
    assert!(agents[0].1.ends_with("Window 1"), "{agents:?}");
    assert_eq!(other.selected(), "tab 2");
    let agent = rows.iter().find(|it| it.kind == RowKind::Agent).unwrap().id.clone();
    runs(&agent, &rows, &mut stage);
    assert_eq!(other.read(|it, _| it.tabs.selected_id()), Some(first));
}

/// A panel is asked when somebody asks, shown or not, and never before.
#[gpui::test]
fn nobody_reads_before_that(cx: &mut TestAppContext) {
    let mut stage = stage(cx, 1);
    let asks = |stage: &Stage| {
        let told = stage.host.told.borrow();
        told.iter().filter(|it| it.ends_with("rows")).cloned().collect::<Vec<_>>()
    };
    assert!(asks(&stage).is_empty());
    let (_, read) = asked(&mut stage);
    assert_eq!(asks(&stage), ["one rows", "two rows", "page rows"]);
    assert_eq!(of(RowKind::Port, &read).len(), 3);
}
