//! The chosen row, looked at closely.

use gpui::TestAppContext;
use overterm_activity::meters::{Core, Counters};
use overterm_activity::page::Section;
use overterm_activity::ports::{PortKind, PortRow};
use overterm_activity::process::Os;

use super::{Stage, counters, open};
use crate::closer::Closer;
use crate::detail::{Files, unknown_holder, whereabouts};
use crate::page::ActivityPage;

fn closer<R>(it: &mut Stage<'_>, read: impl FnOnce(&Closer) -> R) -> R {
    it.read(|it| read(it.closer.as_ref().expect("nothing is looked at")))
}

fn is_drawn(it: &mut Stage<'_>) -> bool {
    it.cx.run_until_parked();
    it.read(|it| it.shows_detail && it.closer.is_some())
}

#[gpui::test]
fn a_process_says_what_is_around_it(cx: &mut TestAppContext) {
    let mut it = open(cx);
    assert!(!is_drawn(&mut it), "nothing is chosen");
    it.choose("      npm");
    let names = |all: &[overterm_activity::detail::Relative]| -> Vec<String> {
        all.iter().map(|it| it.name.clone()).collect()
    };
    let (above, below) = closer(&mut it, |it| {
        let it = it.process.as_ref().unwrap();
        (names(&it.ancestors), names(&it.children))
    });
    assert_eq!(above, ["zsh", "Overterm", "init"]);
    assert_eq!(below, ["node"]);
    let place = closer(&mut it, |it| whereabouts(it.process.as_ref().unwrap()));
    assert_eq!(place, "in “web” · pane 1 · shop");
    it.choose("        cargo");
    let place = closer(&mut it, |it| whereabouts(it.process.as_ref().unwrap()));
    assert_eq!(place, "in “prices” · pane 1 · ledger · started by Claude");
    // Its folder is read because it is looked at: with a reading after.
    it.choose("      npm");
    let folder = |it: &ActivityPage| {
        let detail = it.closer.as_ref()?.process.as_ref()?;
        detail.folder().ok().map(str::to_owned)
    };
    it.until(|it| it.read(folder).as_deref() == Some("/home/ann/work/shop"));
}

#[gpui::test]
fn the_keys_show_and_hide_it(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.choose("      npm");
    assert!(is_drawn(&mut it));
    it.press("space");
    assert!(!is_drawn(&mut it));
    it.press("enter");
    assert!(is_drawn(&mut it));
    it.press("escape");
    assert!(!is_drawn(&mut it));
    assert_eq!(it.chosen(), [1_101], "the row stays chosen");
    // Of a heading there is no more to see: it folds.
    it.choose("- shop · main");
    it.press("enter");
    it.until(|it| it.names()[0] == "+ shop · main");
    it.press("enter");
    it.until(|it| it.names()[0] == "- shop · main");
}

/// Its charts stay the same views while the readings go on, and are others
/// for another process.
#[gpui::test]
fn what_it_used_is_drawn(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.choose("        node");
    let views =
        |it: &ActivityPage| -> Vec<_> { it.charts.iter().map(|it| it.view.entity_id()).collect() };
    let mut ticks = 1;
    let mut work = |it: &mut Stage<'_>| {
        ticks += 1;
        let cores = vec![Core { busy: 30 * ticks, all: 1_000 * ticks }; 4];
        it.computer.set_counters(Counters { cores, ..counters() });
        it.computer.work(1_102, std::time::Duration::from_millis(20));
        it.computer.advance(std::time::Duration::from_millis(40));
    };
    it.until(|it| {
        work(it);
        it.read(|it| it.charts.len()) >= 2
    });
    let before = it.read(views);
    let last = it.number();
    it.until(|it| {
        work(it);
        it.number() > last + 2
    });
    assert_eq!(it.read(views)[..2], before[..2]);
    it.choose("      npm");
    let after = it.read(views);
    assert!(after.iter().all(|it| !before.contains(it)));
    // The computer's own are in the side.
    it.until(|it| {
        work(it);
        it.read(|it| it.computer.len()) == 2
    });
}

#[gpui::test]
fn its_files_are_read_when_asked_for(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.press("l");
    assert_eq!(it.said().as_deref(), Some("Select a row first"));
    it.choose("      npm");
    assert!(it.read(|it| it.files.is_none()));
    // This process isn't one of this real computer's: nothing is read of it.
    it.press("l");
    it.until(|it| it.read(|it| matches!(it.files, Some(Files::Gone))));
    it.press("l");
    assert!(it.read(|it| it.files.is_none()));
    it.press("shift-g shift-g shift-g shift-g shift-g");
    it.until(|it| it.names().iter().any(|it| it.trim() == "mds_stores"));
    let name = it.names().into_iter().find(|it| it.trim() == "mds_stores").unwrap();
    it.choose(&name);
    it.press("l");
    assert_eq!(it.said().as_deref(), Some("Another user’s: its open files aren’t read"));
}

/// From a port to who has it.
#[gpui::test]
fn a_port_says_who_has_it(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.press("2");
    it.until(|it| it.read(|it| it.made().is_some()));
    it.press("down");
    let (port, holder) = closer(&mut it, |it| {
        (it.port.as_ref().unwrap().port, it.process.as_ref().unwrap().row.name().to_owned())
    });
    assert_eq!((port, holder.as_str()), (5_173, "node"));
    it.press("o");
    let opened = it.cx.opened_url();
    assert_eq!(opened.as_deref().map(|it| it.trim_end_matches('/')), Some("http://127.0.0.1:5173"));
    // Each list has its own choice, and its own detail.
    it.press("1");
    it.until(|it| it.read(|it| it.section == Section::Processes && it.made().is_some()));
    assert!(!is_drawn(&mut it));
    it.press("2");
    it.until(|it| it.read(|it| it.closer.is_some()));
}

/// Not known is said, with whose it is as far as that goes.
#[test]
fn a_holder_that_isnt_known() {
    let mut row = port();
    let says = unknown_holder(&row, Os::Linux);
    assert_eq!(says, "Another user’s: the system doesn’t say which process has it");
    row.user = Some("bea".into());
    assert_eq!(unknown_holder(&row, Os::Mac), "bea’s: which process has it isn’t known");
    row.note = Some("launchd holds it for com.example.one".into());
    assert_eq!(unknown_holder(&row, Os::Mac), "launchd holds it for com.example.one");
}

fn port() -> PortRow {
    PortRow::new(PortKind::Listener, "tcp.8080".into())
}
