//! A quit that waits until the agents have finished.

use std::time::Duration;

use gpui::TestAppContext;
use overterm_layout::TabId;

use super::support::{Stage, note};
use crate::workspace::Workspace;
use crate::{Losing, Then};

const WORKS: &str = "\x1b]9;4;3;0\x07";
const RESTS: &str = "\x1b]9;4;0;0\x07";

fn pass(seconds: u64, stage: &mut Stage) {
    for _ in 0..seconds * 2 {
        stage.cx.executor().advance_clock(Duration::from_millis(500));
        stage.cx.run_until_parked();
    }
}

/// Claude Code in the middle of a turn.
fn works(tab: TabId, stage: &mut Stage) {
    stage.feed(tab, "\x1b]133;C;cmdline_url=claude\x07");
    pass(1, stage);
    stage.feed(tab, WORKS);
    stage.runs(tab);
}

fn quits(stage: &mut Stage) {
    stage.cx.update(|_, cx| crate::quit(cx));
    stage.cx.run_until_parked();
}

fn says(stage: &mut Stage) -> Option<String> {
    stage.cx.update(|_, cx| Workspace::waits_to_quit(cx)).map(|it| it.0.to_string())
}

/// `cx.quit()` in a test closes nothing, but says so to who listens.
fn listens(stage: &mut Stage) -> std::rc::Rc<std::cell::Cell<usize>> {
    let ended = std::rc::Rc::new(std::cell::Cell::new(0));
    let counts = ended.clone();
    stage.cx.update(|_, cx| crate::quitting::on_quit(move || counts.set(counts.get() + 1), cx));
    ended
}

#[gpui::test]
fn it_waits_for_a_turn_and_then_ends(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ended = listens(&mut stage);
    let tab = stage.ids()[0];
    works(tab, &mut stage);
    quits(&mut stage);
    let (asks, detail) = stage.question().unwrap();
    assert_eq!(asks, "Quit Overterm and close 2 tabs?");
    let turn = "Claude Code in “tab 1” is in the middle of a turn. Quitting now cuts it off.";
    assert!(detail.starts_with(turn), "{detail}");
    stage.answer("Quit When Agents Finish");
    assert_eq!(says(&mut stage).as_deref(), Some("Quits when 1 agent finishes"));
    pass(60, &mut stage);
    assert_eq!((says(&mut stage).is_some(), ended.get()), (true, 0));
    // A rest between two of its commands isn't the end.
    stage.feed(tab, RESTS);
    pass(3, &mut stage);
    assert!(says(&mut stage).unwrap().starts_with("Quitting in "));
    stage.feed(tab, WORKS);
    pass(1, &mut stage);
    assert_eq!(says(&mut stage).as_deref(), Some("Quits when 1 agent finishes"));
    stage.feed(tab, RESTS);
    pass(4, &mut stage);
    assert_eq!(ended.get(), 0);
    pass(3, &mut stage);
    assert_eq!((ended.get(), stage.question()), (1, None));
}

/// Asked by a key, from inside the work of the very window that asks already.
#[gpui::test]
fn a_second_quit_asks_nothing(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ended = listens(&mut stage);
    let tab = stage.ids()[0];
    stage.runs(tab);
    quits(&mut stage);
    quits(&mut stage);
    stage.answer("Cancel");
    assert_eq!((stage.question(), ended.get()), (None, 0));
}

#[gpui::test]
fn one_goes_at_once_or_stays(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ended = listens(&mut stage);
    let tab = stage.ids()[0];
    // Nobody works: a quit like any other.
    stage.cx.update(|_, cx| crate::quit_when_done(cx));
    stage.cx.run_until_parked();
    assert_eq!(stage.question().unwrap().0, "Quit Overterm and close 2 tabs?");
    stage.answer("Cancel");
    assert_eq!((says(&mut stage), ended.get()), (None, 0));
    works(tab, &mut stage);
    // Asked for by name nothing is asked.
    stage.cx.update(|_, cx| crate::quit_when_done(cx));
    stage.cx.run_until_parked();
    assert!(says(&mut stage).is_some() && stage.question().is_none());
    // The strip's chip: who is waited for, and the ways out.
    let place = stage.cx.debug_bounds("quitting").expect("a chip in the strip");
    stage.click(place.center());
    stage.cx.run_until_parked();
    let menu = stage.menu();
    assert!(menu.contains(&"Claude Code in “tab 1”: working".to_owned()), "{menu:?}");
    stage.choose("Quit Now…");
    let (asks, detail) = stage.question().unwrap();
    assert_eq!(asks, "Quit now?");
    assert!(detail.contains("this cuts it off"), "{detail}");
    // While that is asked nothing ends by itself.
    stage.feed(tab, RESTS);
    pass(20, &mut stage);
    assert_eq!(ended.get(), 0);
    stage.feed(tab, WORKS);
    stage.answer("Cancel");
    assert!(says(&mut stage).is_some(), "it goes on waiting");
    // By the same name again nobody waits.
    stage.cx.update(|_, cx| crate::quit_when_done(cx));
    stage.cx.run_until_parked();
    assert_eq!(says(&mut stage), None);
    stage.feed(tab, RESTS);
    pass(20, &mut stage);
    assert_eq!(ended.get(), 0);
    // And at once where one says so.
    stage.feed(tab, WORKS);
    quits(&mut stage);
    stage.answer("Quit Now");
    assert_eq!(ended.get(), 1);
}

#[gpui::test]
fn a_file_is_asked_about_again_only_if_it_changed(cx: &mut TestAppContext) {
    for changes in [false, true] {
        let mut stage = Stage::new(cx, 1);
        let ended = listens(&mut stage);
        let tab = stage.ids()[0];
        works(tab, &mut stage);
        let file = stage.note("work/shop/notes.md");
        note(&file).unsaved.set(true);
        note(&file).may_close.set(true);
        quits(&mut stage);
        stage.answer("Quit When Agents Finish");
        assert_eq!(note(&file).asked.get(), 1);
        if changes {
            note(&file).text.set(7);
            note(&file).may_close.set(false);
        }
        stage.feed(tab, RESTS);
        pass(8, &mut stage);
        // One that is to stay open keeps the app, and nobody waits any more.
        assert_eq!(note(&file).asked.get(), 1 + usize::from(changes));
        assert_eq!(ended.get(), usize::from(!changes));
        assert!(!changes || says(&mut stage).is_none());
        stage.cx.update(|_, cx| crate::quitting::stay(cx));
    }
}

/// Codex, whose question is read off its screen: it says nothing of its work, so it is
/// never waited for, but what it asks is.
#[gpui::test]
fn a_question_holds_it(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ended = listens(&mut stage);
    let [tab, asks, _] = stage.ids()[..] else { panic!() };
    works(tab, &mut stage);
    stage.feed(asks, "\x1b]133;C;cmdline_url=codex\x07");
    stage.feed(asks, super::attending::ASKS);
    pass(5, &mut stage);
    quits(&mut stage);
    let detail = stage.question().unwrap().1;
    assert!(detail.contains("Codex in “tab 2” asks you something"), "{detail}");
    stage.answer("Quit When Agents Finish");
    stage.feed(tab, RESTS);
    pass(30, &mut stage);
    assert_eq!(says(&mut stage).as_deref(), Some("Waiting: Codex in “tab 2” needs you"));
    assert_eq!(ended.get(), 0);
    stage.feed(asks, super::attending::CLEAR);
    pass(12, &mut stage);
    assert_eq!(ended.get(), 1);
}

/// Has a feature say that these would be lost, and counts how often it is asked.
fn loses(what: &std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>, stage: &mut Stage) {
    let what = what.clone();
    let looks = move |going: &crate::Going, _: &mut gpui::App| {
        let there = what.borrow().iter().map(|it| ((*it).to_owned(), 0)).collect();
        let closes = going.closes;
        let asks = move |new: &std::collections::BTreeSet<String>| {
            let title =
                format!("{closes:?}: {}", new.iter().cloned().collect::<Vec<_>>().join(", "));
            let ends: crate::Ends = Box::new(|cx| {
                let timer = cx.background_executor().timer(Duration::from_secs(5));
                cx.spawn(async move |_| {
                    timer.await;
                    let answers = vec![("Now".into(), Then::Goes), ("Cancel".into(), Then::Stays)];
                    Some(Losing {
                        title: "It has ended".into(),
                        detail: String::new(),
                        answers,
                        is_destructive: false,
                    })
                })
            });
            let answers = vec![
                ("Interrupt".into(), Then::Ends(ends)),
                ("Anyway".into(), Then::Goes),
                ("Cancel".into(), Then::Stays),
            ];
            Some(Losing { title, detail: String::new(), answers, is_destructive: false })
        };
        gpui::Task::ready(Some(crate::Losses { there, asks: Box::new(asks) }))
    };
    stage.cx.update(|_, cx| crate::would_lose(looks, cx));
}

fn title(stage: &mut Stage) -> Option<String> {
    stage.cx.run_until_parked();
    stage.question().map(|it| it.0)
}

#[gpui::test]
fn what_would_be_lost_is_asked_about_once(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ended = listens(&mut stage);
    let what = std::rc::Rc::new(std::cell::RefCell::new(vec!["a", "b"]));
    loses(&what, &mut stage);
    let tab = stage.ids()[0];
    works(tab, &mut stage);
    quits(&mut stage);
    stage.answer("Quit When Agents Finish");
    assert_eq!(title(&mut stage).as_deref(), Some("App: a, b"));
    stage.answer("Cancel");
    assert_eq!((says(&mut stage), ended.get()), (None, 0));
    stage.cx.update(|_, cx| crate::quit_when_done(cx));
    assert_eq!(title(&mut stage).as_deref(), Some("App: a, b"));
    stage.answer("Anyway");
    assert!(says(&mut stage).is_some());
    // One began while the app waited.
    what.borrow_mut().push("c");
    stage.feed(tab, RESTS);
    pass(8, &mut stage);
    assert_eq!((title(&mut stage).as_deref(), ended.get()), (Some("App: c"), 0));
    stage.answer("Cancel");
    assert_eq!((says(&mut stage), ended.get()), (None, 0));
    // It may end first: the person goes on meanwhile, and is asked again from the start.
    quits(&mut stage);
    stage.answer("Quit");
    assert_eq!(title(&mut stage).as_deref(), Some("App: a, b, c"));
    stage.answer("Interrupt");
    assert_eq!((title(&mut stage), ended.get()), (None, 0));
    what.borrow_mut().clear();
    pass(6, &mut stage);
    assert_eq!(title(&mut stage).as_deref(), Some("It has ended"));
    stage.answer("Now");
    assert_eq!(title(&mut stage).as_deref(), Some("Quit Overterm and close 2 tabs?"));
    stage.answer("Quit");
    assert_eq!((title(&mut stage), ended.get()), (None, 1));
}

/// What can't be undone is never Return's, nor Escape's: only a press ends the app.
#[gpui::test]
fn return_and_escape_stay_where_nothing_is_undone(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let ended = listens(&mut stage);
    let looks = |_: &crate::Going, _: &mut gpui::App| {
        let answers = vec![("Go".into(), Then::Goes), ("Don’t Go".into(), Then::Stays)];
        let (title, detail) = ("For good".into(), "One\nTwo".into());
        let losing = Losing { title, detail, answers, is_destructive: true };
        let there = std::iter::once(("a".to_owned(), 0)).collect();
        gpui::Task::ready(Some(crate::Losses { there, asks: Box::new(|_| Some(losing)) }))
    };
    stage.cx.update(|_, cx| crate::would_lose(looks, cx));
    for (key, ends) in [(Some("enter"), 0), (Some("escape"), 0), (None, 1)] {
        quits(&mut stage);
        stage.answer("Quit");
        stage.cx.run_until_parked();
        let asked = stage.read(|it, cx| it.confirmation(cx).cloned()).unwrap();
        assert_eq!((&*asked.title, asked.lines.len(), stage.question()), ("For good", 2, None));
        match key {
            Some(key) => stage.cx.simulate_keystrokes(key),
            None => {
                stage.cx.update(|window, _| window.refresh());
                stage.cx.run_until_parked();
                let yes = stage.cx.debug_bounds("say yes").unwrap().center();
                stage.cx.simulate_click(yes, gpui::Modifiers::none());
            }
        }
        stage.cx.run_until_parked();
        assert_eq!(
            (stage.read(|it, cx| it.confirmation(cx).is_some()), ended.get()),
            (false, ends)
        );
    }
}

/// What goes on may be stopped with it: a box for each, and the yes says which.
#[gpui::test]
fn a_yes_says_what_was_ticked(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let ended = listens(&mut stage);
    let heard: std::rc::Rc<std::cell::RefCell<Vec<Vec<usize>>>> = std::rc::Rc::default();
    let hears = heard.clone();
    let looks = move |_: &crate::Going, _: &mut gpui::App| {
        let hears = hears.clone();
        let goes = move |ticked, _: &mut gpui::App| {
            hears.borrow_mut().push(ticked);
            gpui::Task::ready(None)
        };
        let words = ["one", "two", "three"].map(str::to_owned).to_vec();
        let goes = Then::GoesWith(words, Box::new(goes));
        let answers = vec![("Quit".into(), goes), ("Cancel".into(), Then::Stays)];
        let (title, detail) = ("They go on".into(), "Three".into());
        let losing = Losing { title, detail, answers, is_destructive: false };
        let there = std::iter::once(("a".to_owned(), 0)).collect();
        gpui::Task::ready(Some(crate::Losses { there, asks: Box::new(|_| Some(losing)) }))
    };
    stage.cx.update(|_, cx| crate::would_lose(looks, cx));
    let presses = |stage: &mut Stage, what: &'static str| {
        stage.cx.update(|window, _| window.refresh());
        stage.cx.run_until_parked();
        let at = stage.cx.debug_bounds(what).unwrap().center();
        stage.cx.simulate_click(at, gpui::Modifiers::none());
        stage.cx.run_until_parked();
    };
    quits(&mut stage);
    stage.answer("Quit");
    stage.cx.run_until_parked();
    presses(&mut stage, "tick 0");
    presses(&mut stage, "say no");
    assert_eq!((heard.borrow().len(), ended.get()), (0, 0));
    quits(&mut stage);
    stage.answer("Quit");
    stage.cx.run_until_parked();
    // Nothing is ticked at first, and a second press takes one back.
    for what in ["tick 0", "tick 1", "tick 2", "tick 0", "say yes"] {
        presses(&mut stage, what);
    }
    assert_eq!((heard.borrow().as_slice(), ended.get()), ([vec![1, 2]].as_slice(), 1));
}

#[gpui::test]
fn a_tab_a_pane_and_a_window_ask_too(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    stage.host.wishes.set(crate::Wishes { asks_always: false, ..crate::Wishes::default() });
    loses(&std::rc::Rc::new(std::cell::RefCell::new(vec!["a"])), &mut stage);
    let ids = stage.ids();
    stage.close(ids[0]);
    assert_eq!(title(&mut stage).as_deref(), Some("Tab: a"));
    stage.answer("Cancel");
    assert_eq!(stage.titles().len(), 2);
    stage.close(ids[0]);
    stage.answer("Anyway");
    assert_eq!(stage.titles().len(), 1);
    // With the last the app goes.
    stage.close(ids[1]);
    assert_eq!(title(&mut stage).as_deref(), Some("App: a"));
    stage.answer("Cancel");
    stage.update(|it, window, cx| it.close_window(window, cx));
    assert_eq!(title(&mut stage).as_deref(), Some("App: a"));
    stage.answer("Anyway");
    assert!(stage.is_closed());
}

/// The app ends with its last window: that can wait too.
#[gpui::test]
fn the_last_window_offers_to_wait(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let ended = listens(&mut stage);
    let tab = stage.ids()[0];
    works(tab, &mut stage);
    stage.update(|it, window, cx| it.close_window(window, cx));
    assert_eq!(title(&mut stage).as_deref(), Some("Close the window?"));
    let (_, detail) = stage.question().unwrap();
    assert!(detail.contains("in the middle of a turn"), "{detail}");
    stage.answer("Quit When Agents Finish");
    assert!(says(&mut stage).is_some() && !stage.is_closed());
    // It waits already: to close it now is to go at once.
    stage.update(|it, window, cx| it.close_window(window, cx));
    stage.cx.run_until_parked();
    let (_, detail) = stage.question().unwrap();
    assert!(!detail.contains("in the middle of a turn"), "{detail}");
    stage.answer("Cancel");
    stage.feed(tab, RESTS);
    pass(8, &mut stage);
    assert_eq!(ended.get(), 1);
}

/// No question of its own, and in the first that there is, once.
#[gpui::test]
fn what_nobody_is_asked_for_is_said_beside(cx: &mut TestAppContext) {
    const SAYS: &str = "A plan is lost.";
    let mut stage = Stage::new(cx, 2);
    let ended = listens(&mut stage);
    stage.cx.update(|_, cx| crate::ends_with_the_app(|_| Some(SAYS.to_owned()), cx));
    let says = |stage: &mut Stage| {
        stage.cx.run_until_parked();
        stage.question().unwrap().1.contains(SAYS)
    };
    let what = std::rc::Rc::new(std::cell::RefCell::new(vec!["a"]));
    loses(&what, &mut stage);
    quits(&mut stage);
    assert!(says(&mut stage));
    stage.answer("Quit");
    assert!(!says(&mut stage), "it was said");
    stage.answer("Cancel");
    // The tab isn't the app.
    let ids = stage.ids();
    stage.close(ids[0]);
    assert!(!says(&mut stage));
    stage.answer("Cancel");
    stage.update(|it, window, cx| it.close_window(window, cx));
    assert!(says(&mut stage));
    stage.answer("Cancel");

    stage.host.wishes.set(crate::Wishes { asks_always: false, ..crate::Wishes::default() });
    quits(&mut stage);
    assert_eq!(title(&mut stage).as_deref(), Some("App: a"));
    assert!(says(&mut stage));
    stage.answer("Cancel");
    what.borrow_mut().clear();
    quits(&mut stage);
    assert_eq!((title(&mut stage), ended.get()), (None, 1), "it holds nothing up");
}
