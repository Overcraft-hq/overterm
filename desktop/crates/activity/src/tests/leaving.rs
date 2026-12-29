//! What a close leaves running: named, and stopped or kept as the person says.

use overterm_activity::made::Done;
use overterm_activity::signal::Signal;

use super::verbs::{Desk, desk};
use super::*;

const ENDS: Done = Done::Sent(1_300, Signal::Terminate);

fn asks(cx: &mut TestAppContext, is_on: bool) -> Desk {
    let it = desk(cx);
    let reads = it.reads.clone();
    cx.update(|cx| reads.asks_what_goes_on(move |_| is_on, cx));
    it
}

/// Quits, up to what is asked after the quit itself.
fn quits(it: &mut Desk) {
    it.cx.update(|_, cx| cx.defer(overterm_window::quit));
    assert_eq!(it.told().0, "Quit Overterm and close 2 tabs?");
    it.cx.simulate_prompt_answer("Quit");
}

fn keeps(it: &mut Desk) -> Vec<u32> {
    let kept = it.holding.read_with(&it.cx, |it, _| it.record().kept);
    kept.into_iter().map(|it| it.pid).collect()
}

fn is_over(it: &mut Desk) {
    it.until(|it| it.asked().is_none() && !it.cx.has_pending_prompt());
    it.cx.run_until_parked();
}

#[gpui::test]
fn what_goes_on_is_named_before_a_quit(cx: &mut TestAppContext) {
    let mut it = asks(cx, true);
    quits(&mut it);
    assert_eq!(it.question(), "A program goes on without Overterm");
    let asked = it.asked().unwrap();
    assert_eq!(asked.ticks, ["Also stop worker (pid 1300) :8080"]);
    assert!(asked.lines[0].contains("Will keep running: worker (pid 1300) :8080"), "{asked:?}");
    // A no leaves everything as it was.
    it.answer("say no");
    is_over(&mut it);
    assert_eq!((it.sent(), keeps(&mut it)), (vec![], vec![]));
}

/// What isn't ticked is the person's to keep, and never offered for a bulk stop.
#[gpui::test]
fn what_isnt_ticked_is_kept(cx: &mut TestAppContext) {
    let mut it = asks(cx, true);
    quits(&mut it);
    it.question();
    it.answer("say yes");
    is_over(&mut it);
    assert_eq!((it.sent(), keeps(&mut it)), (vec![], vec![1_300]));
    // And isn't asked about again.
    quits(&mut it);
    it.cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(300));
    is_over(&mut it);
}

#[gpui::test]
fn what_is_ticked_is_stopped_with_it(cx: &mut TestAppContext) {
    let mut it = asks(cx, true);
    quits(&mut it);
    it.question();
    it.answer("tick 0");
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    is_over(&mut it);
    assert_eq!((it.sent(), keeps(&mut it)), (vec![ENDS], vec![]));
}

/// Another program has its number by then: that one is left alone, and what was wanted is
/// so without a word.
#[gpui::test]
fn who_took_its_number_isnt_stopped(cx: &mut TestAppContext) {
    let mut it = asks(cx, true);
    quits(&mut it);
    it.question();
    it.answer("tick 0");
    it.computer.remove(1_300);
    let mut other = Program::new(1_300, 1, "backup");
    other.process.id.start += 7_000;
    it.computer.add(other);
    it.answer("say yes");
    is_over(&mut it);
    assert_eq!(it.sent(), []);
}

/// It became root's meanwhile: that is said before anything goes.
#[gpui::test]
fn what_couldnt_be_stopped_is_said(cx: &mut TestAppContext) {
    let mut it = asks(cx, true);
    quits(&mut it);
    it.question();
    it.answer("tick 0");
    it.computer.update(1_300, |it| {
        it.process.users =
            overterm_activity::process::Users::all(overterm_activity::process::User::ROOT)
    });
    it.answer("say yes");
    let (title, detail) = it.told();
    assert_eq!(title, "It wasn’t stopped");
    assert!(detail.contains("1300"), "{detail}");
    it.cx.simulate_prompt_answer("Cancel");
    is_over(&mut it);
    assert_eq!(it.sent(), []);
}

/// Terraform's is named, with nothing to tick: a stop could leave its state locked.
#[gpui::test]
fn a_write_of_terraforms_is_only_named(cx: &mut TestAppContext) {
    let mut it = asks(cx, true);
    it.computer.remove(1_300);
    it.add(Program::new(1_310, 1, "terraform").words("terraform apply").tag("pane-b"));
    quits(&mut it);
    it.question();
    let asked = it.asked().unwrap();
    assert!(asked.ticks.is_empty() && asked.lines[0].starts_with("Terraform goes on"), "{asked:?}");
    it.answer("say no");
}

/// Its tab alone asks, and nobody does who doesn't want Activity.
#[gpui::test]
fn only_the_tab_that_leaves_something_asks(cx: &mut TestAppContext) {
    let mut it = asks(cx, true);
    let closes = |it: &mut Desk, tag: &str| {
        let id = it.hands.tags.borrow().iter().find(|it| &**it.1 == tag).map(|it| *it.0).unwrap();
        it.window
            .update(&mut it.cx, |it, window, cx| {
                let tab = it.terminals().find(|it| it.1.entity_id() == id).unwrap().0;
                it.close_tabs(vec![tab], window, cx);
            })
            .unwrap();
        it.told();
        it.cx.simulate_prompt_answer("Close Tab");
    };
    closes(&mut it, "pane-a");
    it.until(|it| it.tabs() == 1);
    assert!(it.asked().is_none());
    it.window
        .update(&mut it.cx, |it, window, cx| {
            it.new_tab(window, cx);
        })
        .unwrap();
    closes(&mut it, "pane-b");
    assert_eq!(it.question(), "A program goes on without the tab");
    assert!(it.asked().unwrap().lines.iter().any(|it| it.contains("Left Behind")));
    it.answer("say yes");
    it.until(|it| it.tabs() == 1);
    assert_eq!(keeps(&mut it), [1_300]);
}

#[gpui::test]
fn nothing_is_asked_where_activity_is_off(cx: &mut TestAppContext) {
    let mut it = asks(cx, false);
    quits(&mut it);
    it.cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(300));
    is_over(&mut it);
    assert_eq!(it.sent(), []);
}
