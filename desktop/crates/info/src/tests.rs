//! A tab of a made-up computer.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Entity, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
use overterm_activity::context::{Context, Pane, Tab, TabId, Title};
use overterm_activity::made::{Bullets, Computer, Program};
use overterm_activity::process::{Id, Os};
use overterm_activity::sampler::Sampler;
use overterm_window::{ChromeTheme, Tone};

use super::*;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

pub const HOME: &str = "/home/ann";

pub fn theme(dark: bool) -> ChromeTheme {
    let (ground, text) = (Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
    if dark { ChromeTheme::of(ground, text) } else { ChromeTheme::of(Tone::WHITE, ground) }
}

/// Overterm with a tab in two panes: a development server in one, and in the
/// other a shell that something was started from and left.
pub fn computer() -> (Computer, Context) {
    let computer = Computer::new(Os::Mac);
    computer.add(Program::new(1, 0, "init").root());
    computer.add(Program::new(1_000, 1, "Overterm"));
    let shell = |pid| Program::new(pid, 1_000, "zsh").memory(6 << 20);
    let one = computer.add(shell(1_100).on(3));
    let two = computer.add(shell(1_200).on(4));
    let folder = format!("{HOME}/work/shop");
    let npm = Program::new(1_101, 1_100, "npm").on(3).words("npm run dev --token s3cret");
    computer.add(npm.folder(&folder).memory(70 << 20));
    let server = Program::new(1_102, 1_101, "node").on(3).words("node vite.js --host 127.0.0.1");
    computer.add(server.folder(&folder).memory(310 << 20).listens("127.0.0.1", 5_173));
    let worker = Program::new(1_300, 1, "worker").tag("pane-b").memory(24 << 20);
    computer.add(worker.listens("0.0.0.0", 8_080));
    let mut context = Context::new(1_000);
    context.tabs.push(Tab::new(TabId(7), Title::masked("shop", &Bullets)));
    let pane = |tag: &str, root: Id| Pane {
        tag: tag.into(),
        tab: TabId(7),
        root: Some(root),
        terminal: None,
    };
    context.panes = vec![pane("pane-a", one), pane("pane-b", two)];
    (computer, context)
}

pub fn seen(dark: bool) -> Seen {
    Seen {
        title: "shop".into(),
        folder: Some("~/work/shop".into()),
        branch: Some("fix/prices".into()),
        panes: vec![("pane-a".into(), "npm".into()), ("pane-b".into(), "Shell".into())],
        home: Some(HOME.into()),
        theme: Some(theme(dark)),
    }
}

/// The view, and what it reads.
fn open(
    cx: &mut TestAppContext,
) -> (Entity<TabInfo>, Entity<Readings>, Computer, &mut VisualTestContext) {
    // A reading is a thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    let (computer, context) = computer();
    let readings = cx.update(|cx| Readings::made(cx, |wake| Sampler::made(&computer, wake)));
    readings.read_with(cx, |it, _| it.sampler().set_context(context));
    let reads = readings.clone();
    let (view, cx) = cx.add_window_view(|_, cx| TabInfo::new(TabId(7), &reads, |_| seen(true), cx));
    (view, readings, computer, cx)
}

fn until(cx: &mut VisualTestContext, mut is_so: impl FnMut(&mut VisualTestContext) -> bool) {
    let begun = std::time::Instant::now();
    while !is_so(cx) {
        assert!(begun.elapsed().as_secs() < 20, "in vain");
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn its_tab_is_read_while_it_is_there(cx: &mut TestAppContext) {
    let (view, readings, _computer, cx) = open(cx);
    let is_read = |cx: &mut VisualTestContext| view.read_with(cx, |it, _| it.runs().is_some());
    until(cx, |cx| is_read(cx));
    let said = view.read_with(cx, |it, _| {
        let runs = it.runs().unwrap();
        let names = runs.panes.iter().map(|it| it.lines.iter().map(|it| it.name.clone()).collect());
        let ports: Vec<u16> = runs.ports.iter().map(|it| it.port).collect();
        (names.collect::<Vec<Vec<String>>>(), ports)
    });
    assert_eq!(said.0, [vec!["zsh", "npm", "node"], vec!["zsh", "worker"]]);
    assert_eq!(said.1, [5_173, 8_080]);
    // Then closely: the folders come with one of the next.
    let folder = |cx: &mut VisualTestContext| {
        view.read_with(cx, |it, _| it.runs().unwrap().panes[0].lines[2].folder.clone())
    };
    until(cx, |cx| folder(cx).is_some());
    let says = view.read_with(cx, |it, _| {
        let line = &it.runs().unwrap().panes[0].lines[1];
        it.says(line, &seen(true))
    });
    assert!(says.starts_with("npm run dev --token ") && !says.contains("s3cret"), "{says}");
    assert!(says.contains("\n~/work/shop\nStarted ") && says.contains("Real memory"), "{says}");
    // Gone, nobody reads any more.
    let number = |cx: &VisualTestContext| {
        readings.read_with(cx, |it, _| it.sampler().latest().unwrap().number)
    };
    let gone = view.downgrade();
    drop(view);
    cx.update(|window, _| window.remove_window());
    cx.cx.update(|_| {});
    assert!(gone.upgrade().is_none());
    let last = number(cx);
    std::thread::sleep(std::time::Duration::from_millis(2_300));
    assert!(number(cx) <= last + 1, "it is read on and on");
}

/// What was read for somebody else isn't taken for its tab's.
#[gpui::test]
fn anothers_reading_says_nothing_of_it(cx: &mut TestAppContext) {
    use overterm_activity::snapshot::{Demand, Level};
    let (view, readings, _computer, cx) = open(cx);
    until(cx, |cx| view.read_with(cx, |it, _| it.runs().is_some()));
    let told = Rc::new(RefCell::new(0));
    let hears = told.clone();
    let _hearing = cx.update(|_, cx| cx.observe(&readings, move |_, _| *hears.borrow_mut() += 1));
    // A question about the computer as a whole, between two of its own.
    let sampler = readings.read_with(cx, |it, _| it.sampler().clone());
    let meters = sampler.want(Demand::of(&[Level::Meters]), std::time::Duration::from_millis(250));
    until(cx, |_| *told.borrow() > 2);
    drop(meters);
    assert_eq!(view.read_with(cx, |it, _| it.runs().unwrap().panes.len()), 2);
}

/// Its buttons, by the keyboard: a port's address is copied.
#[gpui::test]
fn a_ports_address_is_copied(cx: &mut TestAppContext) {
    let (view, _readings, _computer, cx) = open(cx);
    until(cx, |cx| view.read_with(cx, |it, _| it.runs().is_some()));
    cx.update(|window, cx| {
        window.focus_next(cx);
        window.focus_next(cx);
    });
    cx.simulate_keystrokes("enter");
    // A button is pressed as the key is let go of.
    cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse("enter").unwrap() });
    let copied = cx.read_from_clipboard().and_then(|it| it.text());
    assert_eq!(copied.as_deref(), Some("http://127.0.0.1:5173"));
}
