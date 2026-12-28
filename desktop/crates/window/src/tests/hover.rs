//! The card under a tab the pointer rests on.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{Modifiers, TestAppContext, point, px};
use overterm_layout::{Direction, Event, Listening, TabId};

use super::support::Stage;
use crate::hover::HoverCard;
use crate::{Checkout, Says, Shade, Word, WordIs};

fn waits(stage: &mut Stage, milliseconds: u64) {
    stage.cx.executor().advance_clock(Duration::from_millis(milliseconds));
    stage.cx.run_until_parked();
}

/// The card that is there.
fn card(stage: &mut Stage) -> Option<HoverCard> {
    stage.read(|it, cx| it.strip.read(cx).card_shown(it, cx))
}

fn title(stage: &mut Stage) -> Option<String> {
    card(stage).map(|it| it.title)
}

fn rest_on(stage: &mut Stage, tab: TabId) {
    let at = stage.name_of(tab);
    stage.move_to(at);
}

#[gpui::test]
fn it_comes_when_the_pointer_rests(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    rest_on(&mut stage, ids[0]);
    waits(&mut stage, 500);
    assert_eq!(title(&mut stage), None);
    waits(&mut stage, 150);
    assert_eq!(title(&mut stage).as_deref(), Some("tab 1"));
    // The next one's soon, and none of a tab it only passes.
    rest_on(&mut stage, ids[1]);
    assert_eq!(title(&mut stage), None);
    rest_on(&mut stage, ids[2]);
    waits(&mut stage, 120);
    assert_eq!(title(&mut stage).as_deref(), Some("tab 3"));
    // Off the strip it is gone, and has to be waited for again.
    stage.move_to(point(px(500.0), px(400.0)));
    assert_eq!(title(&mut stage), None);
    waits(&mut stage, 1000);
    rest_on(&mut stage, ids[1]);
    waits(&mut stage, 500);
    assert_eq!(title(&mut stage), None);
    waits(&mut stage, 150);
    assert!(card(&mut stage).is_some());
}

/// Whatever is done takes it away, or lets none come; and it is done.
#[gpui::test]
fn it_is_in_nobodys_way(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    rest_on(&mut stage, ids[0]);
    waits(&mut stage, 650);
    let at = stage.name_of(ids[0]);
    stage.click(at);
    assert_eq!((stage.selected(), title(&mut stage)), ("tab 1".into(), None));
    waits(&mut stage, 1000);
    assert_eq!(title(&mut stage), None, "not again where it was pressed");
    // Pressed before it was there.
    rest_on(&mut stage, ids[1]);
    let at = stage.name_of(ids[1]);
    stage.click(at);
    waits(&mut stage, 1000);
    assert_eq!((stage.selected(), title(&mut stage)), ("tab 2".into(), None));
    // A key is the terminal's.
    rest_on(&mut stage, ids[2]);
    waits(&mut stage, 650);
    assert!(card(&mut stage).is_some());
    let front = stage.pane(ids[1]);
    stage.cx.simulate_keystrokes("x");
    assert_eq!(title(&mut stage), None);
    assert!(stage.cx.update(|_, cx| front.read(cx).written().ends_with(b"x")));
    // The pointer goes through it to what lies below.
    rest_on(&mut stage, ids[0]);
    waits(&mut stage, 1000);
    assert!(card(&mut stage).is_some());
    let below = stage.place(ids[0]).bottom_left() + point(px(30.0), px(40.0));
    stage.click(below);
    assert_eq!((stage.selected(), title(&mut stage)), ("tab 2".into(), None));
}

#[gpui::test]
fn each_pane_with_what_runs_and_where(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let root = if cfg!(windows) { "/C:/work" } else { "/work" };
    stage.feed(tab, &format!("\x1b]7;file://localhost{root}/shop\x07"));
    stage.feed(tab, "\x1b]133;C;cmdline_url=frobnicate%20--watch\x07");
    waits(&mut stage, 120_000);
    let first = stage.pane_id(tab);
    stage.update(|it, window, cx| {
        it.split(first, Some(Direction::Right), window, cx);
        it.change(
            tab,
            |tab| (tab.custom_title, tab.muted) = (Some("payments".into()), true),
            window,
            cx,
        );
        it.go_to_pane(first, window, cx);
    });
    stage.host.asked.borrow_mut().clear();
    rest_on(&mut stage, tab);
    waits(&mut stage, 650);
    let said = card(&mut stage).unwrap();
    assert_eq!((said.title.as_str(), said.question.as_deref()), ("payments", None));
    let panes: Vec<_> = said.panes.iter().map(|it| (it.name.as_str(), it.state.as_str())).collect();
    // One the table of programs doesn't know is called by its own name.
    assert_eq!(panes, [("frobnicate", "Running · 2 min"), ("Shell", "Idle")]);
    // As the system writes it, which a shell on Windows may not.
    let shop = PathBuf::from(if cfg!(windows) { r"C:\work\shop" } else { "/work/shop" });
    assert_eq!(said.panes[0].folder, Some(shop.display().to_string()));
    assert_eq!(said.panes[0].branch, None);
    assert!(said.notes.iter().any(|it| it.starts_with("Muted")), "{:?}", said.notes);
    // Both are in one folder, which is asked about once; it says so as it hears.
    let asked =
        |stage: &Stage| stage.host.asked.borrow().iter().map(|it| it.0.clone()).collect::<Vec<_>>();
    assert_eq!(asked(&stage), vec![shop.clone()]);
    let tell = stage.host.asked.borrow()[0].1.clone();
    tell.unbounded_send(Some(Checkout {
        repository: Some("shop".into()),
        top: shop,
        branch: Some("fix/cart".into()),
    }))
    .unwrap();
    stage.cx.run_until_parked();
    let branches: Vec<_> =
        card(&mut stage).unwrap().panes.into_iter().map(|it| it.branch).collect();
    assert_eq!(branches, [Some("fix/cart".into()), Some("fix/cart".into())]);
    // With the card gone nobody listens.
    stage.move_to(point(px(500.0), px(400.0)));
    assert!(tell.is_closed());
}

#[gpui::test]
fn what_it_asks_is_said_whole(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    let asks = "Do you want to make this edit to the file that has all the prices in it, and to the one beside it that has the names of what is sold?";
    stage.feed(tab, &format!("\x1b]777;notify;Claude Code;{asks}\x07"));
    rest_on(&mut stage, tab);
    waits(&mut stage, 650);
    let said = card(&mut stage).unwrap();
    assert_eq!(said.question.as_deref(), Some(asks));
    assert_eq!(said.panes[0].state, "Waiting for you · <1 min");
    assert_eq!(said.notes, Vec::<String>::new());
    // An end says how, where there is more to it than that.
    let ends = |stage: &mut Stage, event| {
        let now = stage.cx.executor().now();
        stage.update(|it, _, cx| {
            let activity = &mut it.tabs.get_mut(tab).unwrap().activity;
            activity.seen();
            activity.handle(event, Listening::new(false), now);
            cx.notify();
        });
        let said = card(stage).unwrap();
        (said.panes[0].state.clone(), said.notes)
    };
    let failed = Event::CommandEnded { exit_code: Some(2), ran: Duration::from_secs(60) };
    let known = ("Failed".to_owned(), vec!["Command failed (exit 2)".to_owned()]);
    assert_eq!(ends(&mut stage, failed), known);
    assert_eq!(ends(&mut stage, Event::Finished), ("Finished".to_owned(), Vec::new()));
}

/// The app's own words of a pane: in its bar, and in the card under its tab.
/// They follow as soon as the window is told that they are others.
#[gpui::test]
fn what_the_app_says_of_a_pane(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[1];
    let says = |stage: &mut Stage| card(stage).unwrap().panes[0].says.clone();
    rest_on(&mut stage, tab);
    waits(&mut stage, 650);
    assert_eq!(says(&mut stage), None);
    let bar = |stage: &mut Stage| stage.cx.debug_bounds("said in the bar").is_some();
    assert!(!bar(&mut stage));
    stage.host.says.replace(Says {
        bar: vec![Word {
            word: "no tools".into(),
            says: "It started without the bridge".into(),
            is: WordIs::Quiet,
        }],
        card: Some("Claude says: fixing\nthe login test".into()),
    });
    stage.update(|_, _, cx| cx.notify());
    stage.cx.run_until_parked();
    assert_eq!(says(&mut stage).as_deref(), Some("Claude says: fixing the login test"));
    assert!(bar(&mut stage));
    // Which pane a terminal is in, for whoever has only that.
    let (terminal, pane) = (stage.pane(tab), stage.pane_id(tab));
    assert_eq!(stage.read(|it, _| it.pane_of(&terminal)), Some(pane));
    stage.update(|it, window, cx| it.pane_ended(pane, window, cx));
    assert_eq!(stage.read(|it, _| it.pane_of(&terminal)), None);
}

/// What the app can do something about is a button in the bar, and the keyboard stays
/// where it is.
#[gpui::test]
fn a_word_in_a_bar_is_pressed(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let says = |is| Word { word: "Claude Code wasn’t started".into(), says: "Why.".into(), is };
    let presses = |stage: &mut Stage, is| {
        stage.host.says.replace(Says { bar: vec![says(is)], card: None });
        stage.update(|_, _, cx| cx.notify());
        stage.cx.run_until_parked();
        let at = stage.cx.debug_bounds("said in the bar").unwrap().center();
        stage.click(at);
        stage.host.pressed.take()
    };
    let terminal = stage.pane(tab).entity_id();
    assert_eq!(presses(&mut stage, WordIs::Quiet), []);
    let pressed = presses(&mut stage, WordIs::Pressed);
    assert_eq!(pressed, [(terminal, says(WordIs::Pressed))]);
    stage.cx.simulate_input("a");
    let pane = stage.pane(tab);
    assert_eq!(stage.cx.update(|_, cx| pane.read(cx).written()), b"a");
}

/// A pill opens a menu of its own, or does its first thing at once; what became
/// of one is only read.
#[gpui::test]
fn a_pill_in_a_bar_has_a_menu(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let mut presses = |is, held| {
        let word = Word { word: ":3000".into(), says: "node".into(), is };
        stage.host.says.replace(Says { bar: vec![word], card: None });
        stage.update(|_, _, cx| cx.notify());
        stage.cx.run_until_parked();
        let at = stage.cx.debug_bounds("said in the bar").unwrap().center();
        stage.cx.simulate_click(at, held);
        stage.cx.run_until_parked();
        let menu = stage.read(|it, cx| it.menu_labels(cx));
        stage.cx.simulate_keystrokes("escape");
        (menu, stage.host.pressed.take().len())
    };
    let held = if cfg!(target_os = "macos") { Modifiers::command() } else { Modifiers::control() };
    let pill = WordIs::Pill(Shade::Good);
    assert_eq!(presses(pill, Modifiers::none()), (Some(vec!["Of :3000".into()]), 0));
    assert_eq!(presses(pill, held), (None, 1));
    assert_eq!(presses(WordIs::Told(Shade::Good), Modifiers::none()), (None, 0));
}
